// Ported from @mermaid-js/diagram-cynefin 13.0.0-beta.5, `src/parser/parser.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Cynefin parser: recursive descent over the lexer's significant tokens, producing a
//! [`CynefinModel`] and diagnostics. The grammar is v12's `cynefin.langium` (with
//! `common.langium`):
//!
//! ```text
//! Cynefin: NEWLINE* ("cynefin-beta" | "cynefin-beta:") NEWLINE*
//!          (TitleAndAccessibilities | DomainBlock | Transition | NEWLINE)*
//! DomainBlock: DOMAIN_NAME NEWLINE* (STRING NEWLINE*)*
//! Transition: DOMAIN_NAME "-->" DOMAIN_NAME (":" STRING)? EOL
//! TitleAndAccessibilities: ((ACC_DESCR | ACC_TITLE | TITLE) EOL)+
//! EOL: NEWLINE+ | EOF
//! ```
//!
//! so it accepts and rejects what v12's parser does. A domain name followed by `-->` starts a
//! transition, any other a block. Unlike v12 it does not stop at the first error: it reports
//! it, skips to the next line break and carries on; items right after the failed line still
//! join the block before it, so one error gives one diagnostic. Every lexer error is reported,
//! also one in the rest of a line it skips.
//!
//! Two warnings, one per parse each: `CYNEFIN_DUPLICATE_DOMAIN` names the blocks a later block
//! of the same domain replaced, `CYNEFIN_SELF_LOOP` the `x --> x` transitions the model leaves
//! out.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use (the AST ids are kept).

use std::collections::HashMap;

use naiad_core::parser_kit::{
    KindSet, LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, is_space, kind,
    significant_tokens, skip_to, source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::convert::{
    acc_descr_value, acc_title_value, is_markdown_string, label_value, title_value,
};
use crate::lexer::lex;
use crate::model::{CynefinModel, DOMAIN_NAMES, Domain, DomainName, Item, Transition};
use crate::tokens as t;

const HEADER: &str = "cynefin-beta";

/// Whether `src` is a cynefin diagram, as v12's detector saw the text
/// (`/^\s*cynefin-beta(?:[\s:]|$)/`, case-sensitive): after the front matter, with directives
/// and `%%` comments removed. A directive inside the header is cut out of it, as v12 cut it, and
/// `cynefin-beta%% c` on a line of its own is detected too.
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    // The header and the two characters after it decide.
    const NEEDED: usize = HEADER.len() + 2;
    let utf = Utf16::new(src);
    let units = &utf.units[..];
    let mut at = utf.unit(diagram_start(src, pre));
    let mut text: Vec<u16> = Vec::new();
    for d in &pre.directives {
        let (start, end) = (utf.unit(d.range.start), utf.unit(d.range.end));
        if end <= at {
            continue;
        }
        if text.len() + start.saturating_sub(at) >= NEEDED {
            break;
        }
        text.extend_from_slice(&units[at.min(start)..start]);
        at = end;
    }
    text.extend_from_slice(&units[at.min(units.len())..(at + NEEDED).min(units.len())]);
    let head: Vec<u16> = HEADER.encode_utf16().collect();
    if !text.starts_with(&head) {
        return false;
    }
    match text.get(head.len()) {
        None => true,
        Some(&c) if c == u16::from(b':') || is_space(u32::from(c)) => true,
        _ => {
            let pct = u16::from(b'%');
            text.get(head.len()..head.len() + 2) == Some(&[pct, pct][..])
                && units[at.min(units.len())..].contains(&u16::from(b'\n'))
        }
    }
}

const HEADERS: [u16; 2] = [t::HEADER, t::HEADER_COLON];
const TEXT: [u16; 3] = [t::TITLE, t::ACC_TITLE, t::ACC_DESCR];
const DOC: [u16; 6] = [
    t::DOMAIN_NAME,
    t::TITLE,
    t::ACC_TITLE,
    t::ACC_DESCR,
    kind::NEWLINE,
    kind::EOF,
];
const LINE_END: [u16; 2] = [kind::NEWLINE, kind::EOF];
/// Where recovery resumes.
const BOUNDARY: KindSet = KindSet::of(&[kind::NEWLINE, kind::EOF]);

/// The domain names quoted and joined with `or`, for messages.
const DOMAIN_LIST: &str = "`complex`, `complicated`, `clear`, `chaotic` or `confusion`";

type Table = [(&'static str, &'static [u16])];

/// Human names for what the parser expects.
const EXPECTED: &Table = &[
    ("`cynefin-beta`", &HEADERS),
    (
        "a domain (`complex`, `complicated`, `clear`, `chaotic` or `confusion`)",
        &[t::DOMAIN_NAME],
    ),
    ("an item such as `\"Probe\"`", &[t::STRING]),
    ("`title`, `accTitle:` or `accDescr`", &TEXT),
    ("`-->`", &[t::ARROW]),
    ("`:` and a label", &[t::COLON]),
    ("a line break", &[kind::NEWLINE]),
    ("the end of the text", &[kind::EOF]),
];

const ONE_PER_LINE: &str =
    "put each transition, title and accessibility statement on a line of its own";
const QUOTE_LABEL: &str =
    "a transition label is quoted, as in `complex --> clear : \"Pattern found\"`";

/// `ExpectedTable.names`: the groups of `kinds` (each kind in the first group that has it),
/// deduplicated, in table order, at most five.
fn names(kinds: &[u16]) -> Vec<&'static str> {
    let mut hit: Vec<usize> = kinds
        .iter()
        .filter_map(|k| EXPECTED.iter().position(|(_, ks)| ks.contains(k)))
        .collect();
    hit.sort_unstable();
    hit.dedup();
    hit.into_iter().take(5).map(|g| EXPECTED[g].0).collect()
}

/// JavaScript `formatExpected`: `a`, `a or b`, `a, b or c`.
fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// `a`, `a and b`, `a, b and c`.
fn list_of(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// `s.slice(0, 24)` in UTF-16 units, and whether it cut anything.
fn first_24(s: &str) -> (String, bool) {
    let units: Vec<u16> = s.encode_utf16().take(25).collect();
    if units.len() > 24 {
        (string(&units[..24]), true)
    } else {
        (s.to_owned(), false)
    }
}

/// `%`, `>`, `@` and `#` percent-encoded, as in every AST id, and so are the characters XML 1.0
/// cannot hold (C0 controls but tab, LF and CR; DEL; U+FFFE, U+FFFF). Two hex digits up to
/// U+007F, four above.
fn esc(name: &str) -> String {
    let needs = |c: char| {
        matches!(
            c,
            '%' | '>' | '@' | '#' | '\u{7f}' | '\u{fffe}' | '\u{ffff}'
        ) || (c < ' ' && !matches!(c, '\t' | '\n' | '\r'))
    };
    if !name.contains(needs) {
        return name.to_owned();
    }
    let mut out = String::with_capacity(name.len() + 8);
    for c in name.chars() {
        if needs(c) {
            let n = c as u32;
            if n < 0x80 {
                out.push_str(&format!("%{n:02X}"));
            } else {
                out.push_str(&format!("%{n:04X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Parses a cynefin diagram. Never fails: problems are error diagnostics. Without `pre`, the
/// source is preprocessed here and the preprocessor's diagnostics are among the ones returned,
/// in source order with the rest.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (CynefinModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: more items than `max_nodes` is a `NODE_LIMIT` error,
/// more transitions than `max_edges` an `EDGE_LIMIT` one.
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &naiad_core::limits::Limits,
) -> (CynefinModel, Vec<Diagnostic>) {
    let owned;
    let (pre, own) = match pre {
        Some(p) => (p, false),
        None => {
            owned = preprocess(src);
            (&owned, true)
        }
    };
    let utf = Utf16::new(src);
    let mut p = CynefinParser::new(&utf, pre);
    p.limits = *limits;
    p.statement(CynefinParser::header);
    p.document();
    p.warn_duplicates();
    p.warn_self_loops();
    let mut diagnostics: Vec<(usize, Diagnostic)> = Vec::new();
    if own {
        diagnostics.extend(
            pre.diagnostics
                .iter()
                .map(|d| (utf.unit(d.range.start), d.clone())),
        );
    }
    diagnostics.extend(p.diags.iter().map(|(code, sev, message, (s, e))| {
        (
            *s,
            Diagnostic {
                code: (*code).to_owned(),
                message: message.clone(),
                severity: *sev,
                range: utf.range(*s, *e),
            },
        )
    }));
    // In source order: the warnings are made after the parse (a stable sort).
    diagnostics.sort_by_key(|(s, _)| *s);
    let domains = p
        .order
        .iter()
        .filter_map(|(name, blocks)| {
            let last = &p.blocks[*blocks.last()?];
            Some(Domain {
                name: *name,
                ast: last.id.clone(),
                items: last.items.clone(),
            })
        })
        .collect();
    let title = if p.title.is_empty() {
        pre.front_matter.as_ref().and_then(|f| f.title.clone())
    } else {
        Some(std::mem::take(&mut p.title))
    };
    let model = CynefinModel {
        domains,
        transitions: std::mem::take(&mut p.transitions),
        title: title.filter(|t| !t.is_empty()),
        acc_title: std::mem::take(&mut p.acc_title),
        acc_descr: std::mem::take(&mut p.acc_descr),
    };
    (model, diagnostics.into_iter().map(|(_, d)| d).collect())
}

/// Thrown inside the parser after a diagnostic is recorded; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

/// One block of a domain.
struct Block {
    name: DomainName,
    id: String,
    /// The name's range, the start of the block's.
    name_range: (usize, usize),
    items: Vec<Item>,
}

/// What items after the last statement belong to.
#[derive(Clone, Copy)]
enum Open {
    /// The block the statement left open (an index into `blocks`).
    Block(usize),
    /// Items after a line that failed outside a block: skipped.
    Stray,
}

/// A self-loop the model leaves out: its domain and range.
struct SelfLoop {
    name: DomainName,
    range: (usize, usize),
}

struct CynefinParser<'a> {
    src: &'a [u16],
    view: SourceView,
    tokens: TokenStream,
    i: usize,
    diags: Vec<(&'static str, Severity, String, (usize, usize))>,
    lines: Option<LineIndex>,
    /// Mentions per AST id base (`d:complex`, `i:complex/a`, `title`, …), for the suffixes.
    mentions: HashMap<String, usize>,
    blocks: Vec<Block>,
    /// Each domain's blocks, in the order of each name's first block.
    order: Vec<(DomainName, Vec<usize>)>,
    transitions: Vec<Transition>,
    self_loops: Vec<SelfLoop>,
    /// What items after the last statement belong to; a failed line keeps it, so the items
    /// after it still join the block before, or are skipped: one error, one diagnostic.
    open: Option<Open>,
    /// The last in-text value of each (v12's Langium assignments: the last one wins).
    title: String,
    acc_title: String,
    acc_descr: String,
    limits: naiad_core::limits::Limits,
    item_count: usize,
    transition_count: usize,
}

impl<'a> CynefinParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let view = source_view(src, body, &directives, SourceViewOptions::default());
        let tokens = significant_tokens(lex(src, body, &view), t::TRIVIA);
        Self {
            src,
            view,
            tokens,
            i: 0,
            diags: Vec::new(),
            lines: None,
            mentions: HashMap::new(),
            blocks: Vec::new(),
            order: Vec::new(),
            transitions: Vec::new(),
            self_loops: Vec::new(),
            limits: naiad_core::limits::Limits::default(),
            item_count: 0,
            transition_count: 0,
            open: None,
            title: String::new(),
            acc_title: String::new(),
            acc_descr: String::new(),
        }
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn kind_at(&self, j: usize) -> u16 {
        self.tokens.kind.get(j).copied().unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.i)
    }

    fn range(&self, j: usize) -> (usize, usize) {
        (
            self.tokens.start.get(j).map_or(0, |&s| s as usize),
            self.tokens.end.get(j).map_or(0, |&s| s as usize),
        )
    }

    /// A token's text as v12's lexer read it (removed spans dropped, entities decoded).
    fn raw(&self, j: usize) -> String {
        let (s, e) = self.range(j);
        string(&cook(self.src, s, e, &self.view))
    }

    /// Consumes a token of `k` and returns its index, or fails.
    fn expect(&mut self, k: u16, hint: &'static str) -> Rule<usize> {
        if self.kind() != k {
            return self.fail(&[k], Some(hint));
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    /// The domain name token `j` holds; the lexer matches only the five.
    fn domain(&self, j: usize) -> DomainName {
        let text = self.raw(j);
        DOMAIN_NAMES
            .into_iter()
            .find(|n| n.as_str() == text)
            .unwrap_or(DomainName::Confusion)
    }

    /// `base`, then `base` and `sep` and 2, 3, … for a repeat.
    fn mention(&mut self, base: String, sep: char) -> String {
        match self.mentions.get_mut(&base) {
            Some(n) => {
                *n += 1;
                format!("{base}{sep}{n}")
            }
            None => {
                self.mentions.insert(base.clone(), 1);
                base
            }
        }
    }

    // ---- errors and recovery ----------------------------------------------------------------

    fn line_of(&mut self, at: usize) -> usize {
        let src = self.src;
        self.lines
            .get_or_insert_with(|| LineIndex::new(src))
            .line(at)
            + 1
    }

    fn error(&mut self, code: &'static str, message: String, range: (usize, usize)) {
        self.diags.push((code, Severity::Error, message, range));
    }

    /// How an error message names the current token.
    fn found(&self) -> String {
        match self.kind() {
            kind::EOF => "the end of the text".into(),
            kind::NEWLINE => "a line break".into(),
            _ => {
                let raw = self.raw(self.i);
                let text = js_trim(&raw);
                let line = text.split('\n').next().unwrap_or("");
                let (head, cut) = first_24(line);
                if cut || line != text {
                    format!("`{head}…`")
                } else {
                    format!("`{line}`")
                }
            }
        }
    }

    /// Reports what was found where one of `want` was expected, then stops the statement.
    fn fail<T>(&mut self, want: &[u16], hint: Option<&str>) -> Rule<T> {
        if self.kind() == kind::ERROR {
            self.bad_characters(self.i, hint);
            return Err(Stop);
        }
        let mut message = format!(
            "Expected {}, got {}.",
            format_expected(&names(want)),
            self.found()
        );
        if let Some(why) = hint.or_else(|| self.explain()) {
            message.pop();
            message.push_str(&format!("; {why}."));
        }
        self.error("UNEXPECTED", message, self.range(self.i));
        Err(Stop)
    }

    /// The error token `j`, text no token rule matched: an unclosed string or `accDescr {`, or
    /// stray characters.
    fn bad_characters(&mut self, j: usize, hint: Option<&str>) {
        let at = self.range(j);
        let text = self.raw(j);
        let line = self.line_of(at.0);
        if let Some(q) = text.chars().next().filter(|&c| c == '"' || c == '\'') {
            self.error(
                "UNCLOSED_STRING",
                format!(
                    "Unclosed label: the `{q}` at line {line} has no closing `{q}`. Add `{q}` \
                     after the label."
                ),
                at,
            );
            return;
        }
        let word = text.trim_start_matches([' ', '\t']);
        if word.starts_with("accDescr") {
            self.error(
                "UNCLOSED_ACC_DESCR",
                format!(
                    "Unclosed accessible description: the `accDescr {{` at line {line} has no \
                     closing `}}`, and `accDescr` without `{{` takes a `:`. Write `accDescr: …` \
                     or `accDescr {{ … }}`."
                ),
                at,
            );
            return;
        }
        if word.starts_with("accTitle") {
            self.error(
                "UNEXPECTED_CHARACTER",
                "Expected `:` after `accTitle`; write it as `accTitle: …`.".into(),
                at,
            );
            return;
        }
        let (head, cut) = first_24(&text);
        let shown = if cut { format!("{head}…") } else { head };
        let why = match hint {
            Some(h) => Some(h.to_owned()),
            None => self.explain_characters(&text, j),
        };
        let why = why.map(|w| format!("; {w}")).unwrap_or_default();
        self.error(
            "UNEXPECTED_CHARACTER",
            format!("Unexpected character `{shown}`{why}."),
            at,
        );
    }

    /// Why stray characters are not cynefin, where a likely cause shows.
    fn explain_characters(&self, text: &str, j: usize) -> Option<String> {
        if text == ";" {
            return Some(format!(
                "`;` does not end a statement in a cynefin diagram: {ONE_PER_LINE}"
            ));
        }
        if text.chars().next().is_some_and(|c| is_space(c as u32)) {
            return Some("only spaces, tabs and line breaks separate words".into());
        }
        let glued = j > 0
            && self.kind_at(j - 1) == t::DOMAIN_NAME
            && self.range(j - 1).1 == self.range(j).0;
        if glued
            && text
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return Some(format!(
                "a domain is one of {DOMAIN_LIST}, with a blank or a line break after it"
            ));
        }
        let lower = text.to_lowercase();
        if DOMAIN_NAMES
            .iter()
            .any(|n| lower.starts_with(n.as_str()) && !text.starts_with(n.as_str()))
        {
            return Some(format!(
                "domain names are written in lower case: {DOMAIN_LIST}"
            ));
        }
        if DOMAIN_NAMES.iter().any(|n| n.as_str().starts_with(text)) {
            return Some(format!("a domain is one of {DOMAIN_LIST}"));
        }
        if text.starts_with('-') {
            return Some("a transition is written `complex --> clear`, with `-->`".into());
        }
        None
    }

    fn explain(&self) -> Option<&'static str> {
        match self.kind() {
            k if HEADERS.contains(&k) => Some("a diagram has one `cynefin-beta`, at its start"),
            t::ARROW => Some("a transition starts with its domain, as in `complex --> clear`"),
            t::COLON => Some(
                "only a transition takes `:` and a label, as in `complex --> clear : \"Pattern found\"`",
            ),
            t::STRING => Some("an item goes after its domain, as in `complex \"Probe\"`"),
            _ => None,
        }
    }

    /// Skips to the next line break after an error, reporting each lexer error in the skipped
    /// text: the token that failed is reported already.
    fn recover(&mut self) {
        let end = skip_to(&self.tokens, self.i, BOUNDARY);
        for j in self.i + 1..end {
            if self.kind_at(j) == kind::ERROR {
                self.bad_characters(j, None);
            }
        }
        self.i = end;
    }

    /// Runs one statement rule; on failure, recovers.
    fn statement(&mut self, rule: impl FnOnce(&mut Self) -> Rule) {
        if rule(self).is_err() {
            self.recover();
        }
    }

    // ---- rules ------------------------------------------------------------------------------

    /// `NEWLINE* ("cynefin-beta" | "cynefin-beta:")`
    fn header(&mut self) -> Rule {
        while self.kind() == kind::NEWLINE {
            self.i += 1;
        }
        if !HEADERS.contains(&self.kind()) {
            return self.fail(&HEADERS, None);
        }
        self.i += 1;
        Ok(())
    }

    /// `(TitleAndAccessibilities | DomainBlock | Transition | NEWLINE)* EOF`
    fn document(&mut self) {
        loop {
            let k = self.kind();
            match k {
                kind::EOF => return,
                kind::NEWLINE => {
                    self.i += 1;
                    continue;
                }
                _ => {}
            }
            let open = self.open.take();
            self.statement(|p| {
                if k == t::DOMAIN_NAME && p.kind_at(p.i + 1) == t::ARROW {
                    p.transition()
                } else if k == t::DOMAIN_NAME {
                    p.block();
                    Ok(())
                } else if TEXT.contains(&k) {
                    p.text(k)
                } else if let (t::STRING, Some(open)) = (k, open) {
                    // Items after a failed line: they join the block before it, or are skipped.
                    match open {
                        Open::Stray => p.i += 1,
                        Open::Block(b) => p.items(b),
                    }
                    p.open = Some(open);
                    Ok(())
                } else {
                    p.open = Some(open.unwrap_or(Open::Stray));
                    p.fail(&DOC, None)
                }
            });
        }
    }

    /// `EOL: NEWLINE+ | EOF` (the document loop takes the line breaks after the first).
    fn eol(&mut self) -> Rule {
        let k = self.kind();
        match k {
            kind::EOF => Ok(()),
            kind::NEWLINE => {
                self.i += 1;
                Ok(())
            }
            _ => {
                let prev = self.i.wrapping_sub(1);
                let glued = self.i > 0
                    && self.kind_at(prev) == t::TITLE
                    && self.range(prev).1 == self.range(self.i).0;
                if glued {
                    return self.fail(
                        &LINE_END,
                        Some("write a blank between `title` and its text"),
                    );
                }
                let hint = (k != kind::ERROR).then_some(ONE_PER_LINE);
                self.fail(&LINE_END, hint)
            }
        }
    }

    /// `DomainBlock: DOMAIN_NAME NEWLINE* (STRING NEWLINE*)*`
    fn block(&mut self) {
        let j = self.i;
        self.i += 1;
        let name = self.domain(j);
        let name_range = self.range(j);
        let id = self.mention(format!("d:{}", name.as_str()), '@');
        let b = self.blocks.len();
        self.blocks.push(Block {
            name,
            id,
            name_range,
            items: Vec::new(),
        });
        match self.order.iter_mut().find(|(n, _)| *n == name) {
            Some((_, list)) => list.push(b),
            None => self.order.push((name, vec![b])),
        }
        self.items(b);
        self.open = Some(Open::Block(b));
    }

    /// `(NEWLINE* STRING)*`: the items of block `b`; the line breaks after the last are left.
    fn items(&mut self, b: usize) {
        loop {
            let mut j = self.i;
            while self.kind_at(j) == kind::NEWLINE {
                j += 1;
            }
            if self.kind_at(j) != t::STRING {
                return;
            }
            self.i = j + 1;
            let raw = self.raw(j);
            let label = label_value(&raw);
            let markdown = is_markdown_string(&raw);
            let name = self.blocks[b].name.as_str();
            let ast = self.mention(format!("i:{name}/{}", esc(&label)), '@');
            self.blocks[b].items.push(Item {
                label,
                markdown,
                ast,
            });
            self.item_count += 1;
            if let Some(m) =
                naiad_core::limits::limit_breach(self.item_count, self.limits.max_nodes, "items")
            {
                let range = self.range(j);
                self.diags.push(("NODE_LIMIT", Severity::Error, m, range));
            }
        }
    }

    /// `Transition: DOMAIN_NAME "-->" DOMAIN_NAME (":" STRING)? EOL`
    fn transition(&mut self) -> Rule {
        let from_token = self.i;
        // The domain name and `-->`, which the document loop saw.
        self.i += 2;
        let to_token = self.expect(
            t::DOMAIN_NAME,
            "a transition goes to a domain: `complex`, `complicated`, `clear`, `chaotic` or `confusion`",
        )?;
        let from = self.domain(from_token);
        let to = self.domain(to_token);
        let mut range = (self.range(from_token).0, self.range(to_token).1);
        let mut label = None;
        let mut markdown = false;
        if self.kind() == t::COLON {
            self.i += 1;
            let l = self.expect(t::STRING, QUOTE_LABEL)?;
            range.1 = self.range(l).1;
            let raw = self.raw(l);
            label = Some(label_value(&raw));
            markdown = is_markdown_string(&raw);
        }
        let ast = self.mention(format!("t:{}>{}", from.as_str(), to.as_str()), '#');
        self.transition_count += 1;
        if let Some(m) = naiad_core::limits::limit_breach(
            self.transition_count,
            self.limits.max_edges,
            "transitions",
        ) {
            self.diags.push(("EDGE_LIMIT", Severity::Error, m, range));
        }
        if from == to {
            self.self_loops.push(SelfLoop { name: from, range });
        } else {
            // v12's `t.label || undefined`: an empty label is none.
            self.transitions.push(Transition {
                from,
                to,
                ast,
                markdown: markdown && label.as_ref().is_some_and(|l| !l.is_empty()),
                label: label.filter(|l| !l.is_empty()),
            });
        }
        self.eol()
    }

    /// `(ACC_DESCR | ACC_TITLE | TITLE) EOL`
    fn text(&mut self, k: u16) -> Rule {
        let j = self.i;
        self.i += 1;
        let image = self.raw(j);
        let base = match k {
            t::TITLE => {
                self.title = title_value(&image);
                "title"
            }
            t::ACC_TITLE => {
                self.acc_title = acc_title_value(&image);
                "accTitle"
            }
            _ => {
                self.acc_descr = acc_descr_value(&image);
                "accDescr"
            }
        };
        self.mention(base.to_owned(), '@');
        self.eol()
    }

    // ---- warnings ---------------------------------------------------------------------------

    /// One warning naming every block a later block of its domain replaced.
    fn warn_duplicates(&mut self) {
        let mut replaced: Vec<usize> = self
            .order
            .iter()
            .flat_map(|(_, list)| list[..list.len() - 1].iter().copied())
            .collect();
        replaced.sort_by_key(|&b| self.blocks[b].name_range.0);
        let Some(&first) = replaced.first() else {
            return;
        };
        let named: Vec<String> = replaced
            .iter()
            .map(|&b| {
                let (name, at) = (self.blocks[b].name, self.blocks[b].name_range.0);
                format!("the `{}` block at line {}", name.as_str(), self.line_of(at))
            })
            .collect();
        let one = replaced.len() == 1;
        let message = format!(
            "Only the last block of a domain is drawn: {} {} replaced by a later block, and {} \
             items are not drawn. Put all the items of a domain in one block.",
            list_of(&named),
            if one { "is" } else { "are" },
            if one { "its" } else { "their" },
        );
        let range = self.blocks[first].name_range;
        self.diags.push((
            "CYNEFIN_DUPLICATE_DOMAIN",
            Severity::Warning,
            message,
            range,
        ));
    }

    /// One warning naming every self-loop, which the model leaves out.
    fn warn_self_loops(&mut self) {
        let Some(first) = self.self_loops.first().map(|l| l.range) else {
            return;
        };
        let loops: Vec<(DomainName, usize)> = self
            .self_loops
            .iter()
            .map(|l| (l.name, l.range.0))
            .collect();
        let named: Vec<String> = loops
            .into_iter()
            .map(|(n, at)| {
                let n = n.as_str();
                format!("`{n} --> {n}` at line {}", self.line_of(at))
            })
            .collect();
        let message = format!(
            "A transition from a domain to itself is not drawn: {}. A transition goes from one \
             domain to another.",
            list_of(&named)
        );
        self.diags
            .push(("CYNEFIN_SELF_LOOP", Severity::Warning, message, first));
    }
}
