// Ported from @mermaid-js/diagram-treemap 13.0.0-beta.5, `src/parser/parser.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Treemap parser: recursive descent over the lexer's significant tokens, producing a
//! [`TreemapModel`] and diagnostics. The grammar is v12's `treemap.langium`:
//!
//! ```text
//! Treemap: TREEMAP_KEYWORD (TITLE | ACC_TITLE | ACC_DESCR | Row)* EOF
//! Row: INDENTATION? (Item | CLASS_DEF)
//! Item: Leaf | Section
//! Section: STRING2 (":::" ID2)?
//! Leaf: STRING2 INDENTATION? (":" | ",") INDENTATION? NUMBER2 (":::" ID2)?
//! ```
//!
//! Line breaks are skipped there, so they end nothing: rows on one line are rows, and a row may
//! run over lines. The parser reads them only for its messages and warnings: a blank at the
//! end of a line is the indent of the next row (`TREEMAP_TRAILING_BLANK`), a second row on a
//! line gets `TREEMAP_ROWS_ON_ONE_LINE`, a `classDef` with no styles that takes the next line
//! gets `TREEMAP_CLASSDEF_NEXT_LINE`. Unlike v12 the parser does not stop at the first error:
//! it reports it, skips to the next token that starts a line, and carries on.
//!
//! Not ported: the typed AST, symbols, statement spans, folding and the completion probe that
//! upstream's language services use (the AST ids are kept).

use std::collections::HashMap;

use naiad_core::limits::{Limits, depth_breach, limit_breach};
use naiad_core::parser_kit::{
    LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, kind, local_offset,
    significant_tokens, source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::convert::{
    acc_descr_value, acc_title_value, class_def_parts, decode_entities, markdown_name, name_value,
    number_value, split_styles, title_value,
};
use crate::lexer::lex;
use crate::model::TreemapModel;
use crate::normalise::{self, ClassDefRow, Parts, Row};
use crate::tokens as t;

/// A row starts on the line of the row before it (v12 reads it as a row of its own).
pub const TREEMAP_ROWS_ON_ONE_LINE: &str = "TREEMAP_ROWS_ON_ONE_LINE";
/// The blank at the end of a line is the indent of the row on the next line.
pub const TREEMAP_TRAILING_BLANK: &str = "TREEMAP_TRAILING_BLANK";
/// A `classDef` with no styles on its line takes the next line as its styles.
pub const TREEMAP_CLASSDEF_NEXT_LINE: &str = "TREEMAP_CLASSDEF_NEXT_LINE";

/// Whether `src` is a treemap, as v12's detector saw the text (`/^\s*treemap/`,
/// case-sensitive, no boundary): `treemapx` is detected too, and then rejected by the parser.
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("treemap")
}

const TEXT: [u16; 3] = [t::TITLE, t::ACC_TITLE, t::ACC_DESCR];
/// What starts a row after its indent.
const ITEM: [u16; 2] = [t::STRING, t::CLASS_DEF];

type Table = [(&'static str, &'static [u16])];

/// Human names for what the parser expects.
const EXPECTED: &Table = &[
    ("`treemap`", &[t::TREEMAP_KEYWORD]),
    ("a name in quotes (`\"Root\"`)", &[t::STRING]),
    ("`classDef`", &[t::CLASS_DEF]),
    ("`title`, `accTitle:` or `accDescr`", &TEXT),
    ("`:` and a value", &[t::SEPARATOR, t::COMMA]),
    ("a value such as `42` or `3.5`", &[t::NUMBER]),
    ("`:::` and a class name", &[t::STYLE_SEPARATOR]),
    ("a class name such as `important`", &[t::ID]),
    ("the end of the text", &[kind::EOF]),
];

/// `ExpectedTable.names`: the groups of `kinds`, deduplicated, in table order, at most five.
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

/// The first line of `text`, at most 24 UTF-16 units, with `…` when anything is cut.
fn excerpt(text: &str) -> String {
    let line = text.split('\n').next().unwrap_or("");
    let units: Vec<u16> = line.encode_utf16().take(25).collect();
    if units.len() > 24 {
        format!("{}…", string(&units[..24]))
    } else if line != text {
        format!("{line}…")
    } else {
        line.to_owned()
    }
}

/// Parses a treemap. Never fails: problems are error diagnostics. Without `pre`, the source is
/// preprocessed here and the preprocessor's diagnostics are among the ones returned, in source
/// order with the rest.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (TreemapModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: `maxNodes` caps the sections and
/// leaves, `maxDepth` their nesting (#721).
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &naiad_core::limits::Limits,
) -> (TreemapModel, Vec<Diagnostic>) {
    let owned;
    let (pre, own) = match pre {
        Some(p) => (p, false),
        None => {
            owned = preprocess(src);
            (&owned, true)
        }
    };
    let utf = Utf16::new(src);
    let mut p = TreemapParser::new(&utf, pre);
    p.statement(TreemapParser::header);
    p.document();
    let mut found = std::mem::take(&mut p.diags);
    check_limits(&p.rows, limits, &mut found);
    let parts = Parts {
        rows: std::mem::take(&mut p.rows),
        class_defs: std::mem::take(&mut p.class_defs),
        title: std::mem::take(&mut p.title),
        title_ast: p.title_ast.take(),
        acc_title: std::mem::take(&mut p.acc_title),
        acc_descr: std::mem::take(&mut p.acc_descr),
        front_matter_title: pre.front_matter.as_ref().and_then(|f| f.title.clone()),
    };
    let model = normalise::normalise(parts, &mut found);
    let mut diagnostics: Vec<(usize, Diagnostic)> = Vec::new();
    if own {
        diagnostics.extend(
            pre.diagnostics
                .iter()
                .map(|d| (utf.unit(d.range.start), d.clone())),
        );
    }
    diagnostics.extend(found.into_iter().map(|(code, severity, message, (s, e))| {
        (
            s,
            Diagnostic {
                code: code.to_owned(),
                message,
                severity,
                range: utf.range(s, e),
            },
        )
    }));
    // The model's diagnostics are found after the parse: keep the list in source order.
    diagnostics.sort_by_key(|(s, _)| *s);
    (model, diagnostics.into_iter().map(|(_, d)| d).collect())
}

/// The integrator's limits (#721): the row over `maxNodes`, and the first row nested deeper than
/// `maxDepth` (a top row is 0 deep; a row sits under the sections indented less than it).
fn check_limits(rows: &[Row], limits: &Limits, found: &mut Vec<Found>) {
    for (i, row) in rows.iter().enumerate() {
        if let Some(m) = limit_breach(i + 1, limits.max_nodes, "sections and leaves") {
            found.push(("NODE_LIMIT", Severity::Error, m, row.range));
        }
    }
    let mut stack: Vec<usize> = Vec::new();
    for row in rows {
        while stack.last().is_some_and(|&indent| indent >= row.indent) {
            stack.pop();
        }
        if stack.len() as f64 > limits.max_depth {
            let m = depth_breach(stack.len(), limits.max_depth);
            found.push(("DEPTH_LIMIT", Severity::Error, m, row.range));
            break;
        }
        if !row.leaf {
            stack.push(row.indent);
        }
    }
}

/// A diagnostic in UTF-16 units: code, severity, message and range.
pub(crate) type Found = (&'static str, Severity, String, (usize, usize));

/// Thrown inside the parser after a diagnostic is recorded; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

struct TreemapParser<'a> {
    src: &'a [u16],
    view: SourceView,
    /// The significant tokens, line breaks left out.
    tokens: TokenStream,
    /// Whether a line break (or the start) comes before each token.
    line_start: Vec<bool>,
    i: usize,
    /// Where the statement that failed stopped.
    failed_at: usize,
    diags: Vec<Found>,
    lines: Option<LineIndex>,
    /// Mentions per id base (`classDef:a`, `title`, …), for the `@n` suffixes.
    mentions: HashMap<String, usize>,
    rows: Vec<Row>,
    class_defs: Vec<ClassDefRow>,
    /// Whether the statement before is a row (a section, leaf or `classDef`).
    after_row: bool,
    /// Whether the current line has its `TREEMAP_ROWS_ON_ONE_LINE` warning.
    one_line: bool,
    title: String,
    title_ast: Option<String>,
    acc_title: String,
    acc_descr: String,
}

impl<'a> TreemapParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let view = source_view(src, body, &directives, SourceViewOptions::default());
        let full = significant_tokens(lex(src, body, &view), t::TRIVIA);
        let mut tokens = TokenStream::default();
        let mut line_start = Vec::with_capacity(full.len());
        let mut line = true;
        for j in 0..full.len() {
            let k = full.kind[j];
            if k == kind::NEWLINE {
                line = true;
                continue;
            }
            tokens.kind.push(k);
            tokens.start.push(full.start[j]);
            tokens.end.push(full.end[j]);
            line_start.push(line);
            line = false;
        }
        Self {
            src,
            view,
            tokens,
            line_start,
            i: 0,
            failed_at: 0,
            diags: Vec::new(),
            lines: None,
            mentions: HashMap::new(),
            rows: Vec::new(),
            class_defs: Vec::new(),
            after_row: false,
            one_line: false,
            title: String::new(),
            title_ast: None,
            acc_title: String::new(),
            acc_descr: String::new(),
        }
    }

    // ---- tokens -----------------------------------------------------------------------------

    /// The kind at `j` (EOF past the end and before the start).
    fn kind_at(&self, j: isize) -> u16 {
        usize::try_from(j)
            .ok()
            .and_then(|j| self.tokens.kind.get(j).copied())
            .unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.i as isize)
    }

    fn prev_kind(&self) -> u16 {
        self.kind_at(self.i as isize - 1)
    }

    fn range(&self, j: usize) -> (usize, usize) {
        (
            self.tokens.start.get(j).map_or(0, |&s| s as usize),
            self.tokens.end.get(j).map_or(0, |&s| s as usize),
        )
    }

    /// Whether a line break comes before the token at `j`.
    fn starts_line(&self, j: usize) -> bool {
        self.line_start.get(j).copied().unwrap_or(false)
    }

    /// A token's text as v12's lexer read it (removed spans dropped, entities decoded).
    fn raw(&self, j: usize) -> String {
        let (s, e) = self.range(j);
        string(&cook(self.src, s, e, &self.view))
    }

    /// A token's text as v12's lexer read it with its entity placeholders still in (removed
    /// spans dropped, CRLF and CR as LF).
    fn v12_text(&self, j: usize) -> String {
        let (s, e) = self.range(j);
        let a = local_offset(&self.view, s);
        let b = local_offset(&self.view, e);
        let text = string(&self.view.text[a.min(b)..b.min(self.view.text.len())]);
        text.replace("\r\n", "\n").replace('\r', "\n")
    }

    /// Consumes a token of `k` and returns its index, or fails.
    fn expect(&mut self, k: u16, hint: Option<&str>) -> Rule<usize> {
        if self.kind() != k {
            return self.fail(&[k], hint);
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    /// `base`, then `base@2`, `base@3`, …
    fn mention(&mut self, base: String) -> String {
        match self.mentions.get_mut(&base) {
            Some(n) => {
                *n += 1;
                format!("{base}@{n}")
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

    /// How an error message names the token at `j`.
    fn found(&self, j: usize) -> String {
        match self.kind_at(j as isize) {
            kind::EOF => "the end of the text".into(),
            t::INDENTATION => "a blank".into(),
            _ => format!("`{}`", excerpt(js_trim(&self.raw(j)))),
        }
    }

    /// Records an error at `at` and stops the statement.
    fn stop<T>(&mut self, code: &'static str, message: String, at: (usize, usize)) -> Rule<T> {
        self.diags.push((code, Severity::Error, message, at));
        self.failed_at = self.i;
        Err(Stop)
    }

    fn warning(&mut self, code: &'static str, message: String, at: (usize, usize)) {
        self.diags.push((code, Severity::Warning, message, at));
    }

    /// Reports what was found where one of `want` was expected, then stops the statement.
    fn fail<T>(&mut self, want: &[u16], hint: Option<&str>) -> Rule<T> {
        let at = self.range(self.i);
        let k = self.kind();
        if k == kind::ERROR {
            return self.bad_characters(at);
        }
        if k == t::ID {
            self.accessibility_name(at)?;
        }
        let why = match hint {
            Some(h) => Some(h.to_owned()),
            None => self.explain(want),
        };
        let message = format!(
            "Expected {}, got {}{}.",
            format_expected(&names(want)),
            self.found(self.i),
            why.map(|w| format!("; {w}")).unwrap_or_default()
        );
        self.stop("UNEXPECTED", message, at)
    }

    /// Text no token rule matched: an unclosed string, or stray characters.
    fn bad_characters<T>(&mut self, at: (usize, usize)) -> Rule<T> {
        let text = self.raw(self.i);
        let line = self.line_of(at.0);
        if let Some(q) = text.chars().next().filter(|&c| c == '"' || c == '\'') {
            return self.stop(
                "UNCLOSED_STRING",
                format!(
                    "Unclosed name: the `{q}` at line {line} has no closing `{q}`. Add `{q}` \
                     after the name."
                ),
                at,
            );
        }
        let shown = excerpt(&text);
        let next = self.src.get(at.1).copied().unwrap_or(0);
        let next_num =
            (u16::from(b'0')..=u16::from(b'9')).contains(&next) || next == u16::from(b'.');
        let first = text.encode_utf16().next().unwrap_or(0);
        let why = if text == "-" && next_num {
            "; a treemap has no negative values"
        } else if text.starts_with(';') {
            "; `;` ends only a `classDef`: start a new line for each row"
        } else if text.starts_with('{') {
            "; `{` opens only `accDescr { … }`"
        } else if first > 0x7f && self.prev_kind() == t::STYLE_SEPARATOR {
            "; a class name is ASCII letters, digits and `_`"
        } else {
            ""
        };
        self.stop(
            "UNEXPECTED_CHARACTER",
            format!("Unexpected character `{shown}`{why}."),
            at,
        )
    }

    /// `accDescr` or `accTitle` read as a name: no `:` after it, or a `{` with no `}`.
    fn accessibility_name(&mut self, at: (usize, usize)) -> Rule {
        let word = self.raw(self.i);
        if word != "accDescr" && word != "accTitle" {
            return Ok(());
        }
        let mut j = self.i + 1;
        if self.kind_at(j as isize) == t::INDENTATION {
            j += 1;
        }
        if word == "accDescr"
            && self.kind_at(j as isize) == kind::ERROR
            && self.raw(j).starts_with('{')
        {
            let line = self.line_of(at.0);
            return self.stop(
                "UNCLOSED_ACC_DESCR",
                format!(
                    "Unclosed accessible description: the `accDescr {{` at line {line} has no \
                     closing `}}`. Write `accDescr {{ … }}` or `accDescr: …`."
                ),
                at,
            );
        }
        let or = if word == "accDescr" {
            " or `accDescr { … }`"
        } else {
            ""
        };
        self.stop(
            "UNEXPECTED",
            format!("Expected `:` after `{word}`; write it as `{word}: …`{or}."),
            at,
        )
    }

    /// A hint for the token at the cursor, where one of `want` was expected.
    fn explain(&self, want: &[u16]) -> Option<String> {
        let k = self.kind();
        let prev = self.prev_kind();
        let glued = self.i > 0 && self.glued(self.i - 1);
        if k == t::STYLE_SEPARATOR && prev == t::INDENTATION {
            return Some(
                "`:::` and the class name go right after the name or the value, with no blank \
                 before them"
                    .into(),
            );
        }
        if k == t::INDENTATION && prev == t::STYLE_SEPARATOR {
            return Some("the class name goes right after `:::`, with no blank".into());
        }
        if k == t::ID && prev == t::NUMBER && glued {
            return Some(
                "a value is digits, with `.` before the decimals, and has no exponent or unit"
                    .into(),
            );
        }
        if k == t::ID && prev == t::TREEMAP_KEYWORD && glued {
            return Some(format!(
                "`{}{}` is not a diagram type: write `treemap` or `treemap-beta`",
                self.raw(self.i - 1),
                self.raw(self.i)
            ));
        }
        if k == t::TREEMAP_KEYWORD {
            return Some("a treemap has one `treemap` header, at its start".into());
        }
        if !want.contains(&t::STRING) {
            return None;
        }
        match k {
            t::ID => Some(format!(
                "a name is written in quotes: `\"{}\"`",
                self.raw(self.i)
            )),
            t::NUMBER => Some("a value follows a name and `:`, such as `\"Apples\": 10`".into()),
            t::SEPARATOR | t::COMMA => {
                Some("a leaf is a name, `:` and a value, such as `\"Apples\": 10`".into())
            }
            _ => None,
        }
    }

    /// `classDef` read as a name: its class name is missing or one character long.
    fn class_def_name(&mut self) -> Rule {
        let mut j = self.i + 1;
        if self.kind_at(j as isize) == t::INDENTATION && !self.starts_line(j) {
            j += 1;
        }
        let ek = self.kind_at(j as isize);
        if ek != kind::EOF && !self.starts_line(j) {
            let name = if ek == t::ID {
                self.raw(j)
            } else {
                String::new()
            };
            let why = if name.encode_utf16().count() == 1 {
                format!(
                    "class names need two characters or more, and `{name}` has one: rename the \
                     class"
                )
            } else {
                "a class name is ASCII letters, digits and `_`, two characters or more".into()
            };
            let message = format!(
                "Expected a class name after `classDef`, got {}; {why}.",
                self.found(j)
            );
            let at = self.range(j);
            return self.stop("UNEXPECTED", message, at);
        }
        let src = self.src;
        let mut at = self.range(j - 1).1;
        while at < src.len() && src[at] != 10 && src[at] != 13 {
            at += 1;
        }
        let brk = if src.get(at) == Some(&13) && src.get(at + 1) == Some(&10) {
            2
        } else {
            usize::from(at < src.len())
        };
        self.stop(
            "UNEXPECTED",
            "Expected a class name after `classDef`, got the end of the line; `classDef` takes \
             a class name of two characters or more, then its styles."
                .into(),
            (at, at + brk),
        )
    }

    /// Whether the token at `j` ends where the next one starts.
    fn glued(&self, j: usize) -> bool {
        self.tokens
            .start
            .get(j + 1)
            .is_some_and(|&s| self.range(j).1 == s as usize)
    }

    /// After an error, skips to the next token that starts a line: the token that failed (or
    /// the indent before it) when it starts one and the statement read something before it,
    /// else the first after it.
    fn recover(&mut self, from: usize) {
        let mut j = if self.failed_at > from {
            self.failed_at
        } else {
            from + 1
        };
        // The indent of a row on the next line, which the failed statement took as its own
        // blank.
        if j >= 1 {
            let blank = j - 1;
            if blank > from
                && self.kind_at(blank as isize) == t::INDENTATION
                && self.starts_line(blank)
            {
                j = blank;
            }
        }
        while j < self.tokens.len() && self.kind_at(j as isize) != kind::EOF && !self.starts_line(j)
        {
            j += 1;
        }
        self.i = j.min(self.tokens.len().saturating_sub(1));
        self.after_row = false;
        self.one_line = false;
    }

    /// Runs one statement rule; on failure, recovers.
    fn statement(&mut self, rule: fn(&mut Self) -> Rule) {
        let from = self.i;
        if rule(self).is_err() {
            self.recover(from);
        }
    }

    // ---- rules ------------------------------------------------------------------------------

    /// `TREEMAP_KEYWORD`
    fn header(&mut self) -> Rule {
        self.expect(
            t::TREEMAP_KEYWORD,
            Some("a treemap starts with `treemap` or `treemap-beta`"),
        )?;
        Ok(())
    }

    /// `(TITLE | ACC_TITLE | ACC_DESCR | Row)* EOF`
    fn document(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF {
                return;
            }
            if TEXT.contains(&k) {
                self.statement(Self::text);
            } else {
                self.statement(Self::row);
            }
        }
    }

    /// `(TITLE | ACC_TITLE | ACC_DESCR)`: the last of each wins.
    fn text(&mut self) -> Rule {
        let j = self.i;
        self.i += 1;
        let image = self.raw(j);
        match self.kind_at(j as isize) {
            t::TITLE => {
                self.title = title_value(&image);
                self.title_ast = Some(self.mention("title".into()));
            }
            t::ACC_TITLE => {
                self.acc_title = acc_title_value(&image);
                self.mention("accTitle".into());
            }
            _ => {
                self.acc_descr = acc_descr_value(&image);
                self.mention("accDescr".into());
            }
        }
        self.after_row = false;
        self.one_line = false;
        Ok(())
    }

    /// `Row: INDENTATION? (Item | CLASS_DEF)`
    fn row(&mut self) -> Rule {
        let mut indent = 0;
        let blank = (self.kind() == t::INDENTATION).then_some(self.i);
        if let Some(b) = blank {
            indent = self.raw(b).encode_utf16().count();
            self.i += 1;
        }
        let k = self.kind();
        if k != t::STRING && k != t::CLASS_DEF {
            if let Some(b) = blank
                && self.starts_line(self.i)
            {
                self.stray_blank(b)?;
            }
            if k == t::ID && self.raw(self.i) == "classDef" {
                self.class_def_name()?;
            }
            return self.fail(&ITEM, None);
        }
        self.line_warnings(blank, self.i);
        if k == t::CLASS_DEF {
            self.class_def();
        } else {
            self.item(indent)?;
        }
        self.after_row = true;
        Ok(())
    }

    /// A blank run with no row after it on its line: v12 read it as the indent of the next
    /// row, and the token after it is no name.
    fn stray_blank(&mut self, blank: usize) -> Rule {
        let at = self.range(blank);
        let line = self.line_of(at.0);
        let comment = self.src.get(at.1) == Some(&u16::from(b'%'));
        let own = self.starts_line(blank);
        let place = if own {
            format!("line {line} holds only blanks")
        } else if comment {
            format!("there is a blank before the `%%` comment on line {line}")
        } else {
            format!("there is a blank at the end of line {line}")
        };
        let next = if self.kind() == kind::EOF {
            "and no row follows it".to_owned()
        } else if self.kind() == t::INDENTATION {
            "and this row has an indent of its own".to_owned()
        } else {
            format!("and {} is not a row", self.found(self.i))
        };
        self.stop(
            "STRAY_BLANK",
            format!(
                "Unexpected blank: {place}, which a treemap reads as the indent of the next row, \
                 {next}. Remove {}.",
                if own { "the blanks" } else { "it" }
            ),
            at,
        )
    }

    /// The warnings at a row's start: a second row on a line, and an indent that is a blank
    /// at the end of the line before.
    fn line_warnings(&mut self, blank: Option<usize>, head: usize) {
        let same_line = !self.starts_line(head) && blank.is_none_or(|b| !self.starts_line(b));
        if !same_line {
            self.one_line = false;
        }
        if same_line && self.after_row && !self.one_line {
            let at = self.range(head);
            let shown = self.found(head);
            self.warning(
                TREEMAP_ROWS_ON_ONE_LINE,
                format!(
                    "{shown} starts a second row on this line. It is read as a row of its own, \
                     indented by the blanks before it, so it may nest under the row before it. \
                     Put each row on its own line."
                ),
                at,
            );
            self.one_line = true;
        }
        if let Some(b) = blank
            && !self.starts_line(b)
            && self.starts_line(head)
        {
            let at = self.range(b);
            let line = self.line_of(at.0);
            let cause = if self.src.get(at.1) == Some(&u16::from(b'%')) {
                format!("the blank before the `%%` comment on line {line}")
            } else {
                format!("the blank at the end of line {line}")
            };
            self.warning(
                TREEMAP_TRAILING_BLANK,
                format!(
                    "This row is indented by {cause}: a treemap reads the blanks before a name \
                     as its indent, wherever they are. Remove the blank."
                ),
                at,
            );
        }
    }

    /// `Item: Leaf | Section`, after the indent.
    fn item(&mut self, indent: usize) -> Rule {
        let s = self.i;
        self.i += 1;
        let name_range = self.range(s);
        let image = self.raw(s);
        let name = name_value(&image);
        let mut j = self.i;
        if self.kind_at(j as isize) == t::INDENTATION {
            j += 1;
        }
        let leaf = matches!(self.kind_at(j as isize), t::SEPARATOR | t::COMMA);
        let mut row = Row {
            leaf,
            name,
            name_range,
            indent,
            value: None,
            value_text: String::new(),
            value_range: (0, 0),
            class_selector: None,
            markdown: markdown_name(&image),
            range: name_range,
        };
        if leaf {
            self.i = j + 1;
            if self.kind() == t::INDENTATION {
                self.i += 1;
            }
            let hint = self.value_hint();
            let v = self.expect(t::NUMBER, hint)?;
            row.value_text = self.raw(v);
            row.value_range = self.range(v);
            row.value = Some(number_value(&row.value_text));
            row.range.1 = row.value_range.1;
        }
        if self.kind() == t::STYLE_SEPARATOR {
            self.i += 1;
            let c = self.expect(t::ID, None)?;
            row.class_selector = Some(self.raw(c));
            row.range.1 = self.range(c).1;
        }
        self.rows.push(row);
        Ok(())
    }

    /// The hint where a leaf's value is missing.
    fn value_hint(&self) -> Option<&'static str> {
        let k = self.kind();
        if k == kind::ERROR && self.raw(self.i) == "-" {
            return None;
        }
        if k == t::STRING || k == kind::EOF || self.starts_line(self.i) {
            return Some("a leaf has a value after its `:` or `,`, such as `\"Apples\": 10`");
        }
        if k == t::ID {
            return Some("a value is digits, such as `42` or `3.5`");
        }
        None
    }

    /// `CLASS_DEF`: `classDef name styles;`
    fn class_def(&mut self) {
        let j = self.i;
        self.i += 1;
        let range = self.range(j);
        let image = self.v12_text(j);
        let parts = class_def_parts(&image);
        let ast_id = self.mention(format!("classDef:{}", parts.name));
        let style_text = parts.style_text.as_deref().map(decode_entities);
        let (styles, text_styles) = split_styles(parts.style_text.as_deref().unwrap_or(""));
        if let (Some(shown), Some(at)) = (&style_text, parts.styles_at) {
            let gap_from = parts.name_at + parts.name.len();
            let gap = image.get(gap_from..at.max(gap_from)).unwrap_or("");
            if gap.contains(['\n', '\r']) {
                self.warning(
                    TREEMAP_CLASSDEF_NEXT_LINE,
                    format!(
                        "`classDef {}` has no styles on its line, so it takes the next line \
                         (`{}`) as its styles. Write the styles after the class name, on its \
                         line.",
                        parts.name,
                        excerpt(shown)
                    ),
                    range,
                );
            }
        }
        self.class_defs.push(ClassDefRow {
            name: parts.name,
            ast_id,
            styles,
            text_styles,
        });
    }
}
