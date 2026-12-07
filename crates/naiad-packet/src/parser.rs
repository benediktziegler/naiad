// Ported from @mermaid-js/diagram-packet 13.0.0-beta.5, `src/parser/parser.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Packet parser: recursive descent over the lexer's significant tokens, producing a
//! [`PacketModel`] and diagnostics. The grammar is v12's `packet.langium` (with
//! `common.langium`):
//!
//! ```text
//! Packet: NEWLINE* ("packet" | "packet-beta") (TitleAndAccessibilities | PacketBlock | NEWLINE)*
//! PacketBlock: (INT ("-" INT)? | "+" INT) ":" STRING EOL
//! TitleAndAccessibilities: ((ACC_DESCR | ACC_TITLE | TITLE) EOL)+
//! EOL: NEWLINE+ | EOF
//! ```
//!
//! so it accepts and rejects what v12's parser does. Unlike v12 it does not stop at the first
//! error: it reports it, skips to the next line break and carries on. The checks v12's
//! `populate` threw on (a reversed range, a gap or overlap, `+0`) are error diagnostics with
//! v12's messages, and counting resumes after the field, so one misplaced field gives one
//! error. Fields are split into rows as v12 split them, up to its 10,000-row cap.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use (the AST ids of the fields are kept).

use naiad_core::jsnum;
use naiad_core::parser_kit::{
    KindSet, LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, kind,
    significant_tokens, skip_to, source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::config::PacketConfig;
use crate::convert::{
    acc_descr_value, acc_title_value, is_markdown_string, label_value, title_value,
};
use crate::lexer::lex;
use crate::model::{Field, PacketModel};
use crate::normalise::{MAX_PACKET_ROWS, RowSplitter};
use crate::tokens as t;

/// Whether `src` is a packet diagram, as v12's detector saw it (`/^\s*packet(-beta)?/`,
/// case-sensitive). `packetx` is detected too, and then rejected by the parser, as in v12.
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("packet")
}

/// The codes of the checks v12's `populate` threw on: semantic, not syntax, errors.
pub const PACKET_SEMANTIC_ERRORS: [&str; 3] = [
    "PACKET_END_BEFORE_START",
    "PACKET_NOT_CONTIGUOUS",
    "PACKET_ZERO_BITS",
];

const HEADERS: [u16; 2] = [t::PACKET, t::PACKET_BETA];
const TEXT: [u16; 3] = [t::TITLE, t::ACC_TITLE, t::ACC_DESCR];
const FIELD: [u16; 2] = [t::INT, t::PLUS];
const STATEMENT: [u16; 5] = [t::INT, t::PLUS, t::TITLE, t::ACC_TITLE, t::ACC_DESCR];
const DOC: [u16; 7] = [
    t::INT,
    t::PLUS,
    t::TITLE,
    t::ACC_TITLE,
    t::ACC_DESCR,
    kind::NEWLINE,
    kind::EOF,
];
const LINE_END: [u16; 2] = [kind::NEWLINE, kind::EOF];
const AFTER_START: [u16; 2] = [t::DASH, t::COLON];
/// Where recovery resumes.
const BOUNDARY: KindSet = KindSet::of(&[kind::NEWLINE, kind::EOF]);

type Table = [(&'static str, &'static [u16])];

/// Human names for what the parser expects inside a statement.
const EXPECTED: &Table = &[
    ("`packet`", &HEADERS),
    ("a bit number such as `16`", &[t::INT]),
    ("`-` and the last bit", &[t::DASH]),
    ("`+` and a number of bits", &[t::PLUS]),
    ("`:` and a label", &[t::COLON]),
    ("a label in quotes, such as `\"Source Port\"`", &[t::STRING]),
    ("`title`, `accTitle:` or `accDescr`", &TEXT),
    ("a line break", &[kind::NEWLINE]),
    ("the end of the text", &[kind::EOF]),
];

/// Human names for what may start a line.
const EXPECTED_LINE: &Table = &[
    ("`packet`", &HEADERS),
    (
        "a field such as `0-15: \"Source Port\"` or `+16: \"Data\"`",
        &FIELD,
    ),
    ("`title`, `accTitle:` or `accDescr`", &TEXT),
    ("a line break", &[kind::NEWLINE]),
    ("the end of the text", &[kind::EOF]),
];

const ONE_PER_LINE: &str = "put each field and statement on a line of its own";
const FIELD_FORM: &str = "write a field as `0-15: \"label\"`, `16: \"label\"` or `+8: \"label\"`";

/// `ExpectedTable.names`: the groups of `kinds` (each kind in the first group that has it),
/// deduplicated, in table order, at most five.
fn names(table: &Table, kinds: &[u16]) -> Vec<&'static str> {
    let mut hit: Vec<usize> = kinds
        .iter()
        .filter_map(|k| table.iter().position(|(_, ks)| ks.contains(k)))
        .collect();
    hit.sort_unstable();
    hit.dedup();
    hit.into_iter().take(5).map(|g| table[g].0).collect()
}

/// JavaScript `formatExpected`: `a`, `a or b`, `a, b or c`.
fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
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

/// A field's bits as written: `+n`, `a`, or `a-b`, and their range (UTF-16 units).
struct Written {
    start: Option<f64>,
    end: Option<f64>,
    bits: Option<f64>,
    range: (usize, usize),
}

/// Parses a packet diagram with `config` (rows depend on `bitsPerRow`). Never fails: problems
/// are error diagnostics. Without `pre`, the source is preprocessed here and the
/// preprocessor's diagnostics come first.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    config: &PacketConfig,
) -> (PacketModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, config, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: more fields than `max_nodes` is a `NODE_LIMIT` error.
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    config: &PacketConfig,
    limits: &naiad_core::limits::Limits,
) -> (PacketModel, Vec<Diagnostic>) {
    let owned;
    let mut diagnostics = Vec::new();
    let pre = match pre {
        Some(p) => p,
        None => {
            owned = preprocess(src);
            diagnostics.extend(owned.diagnostics.iter().cloned());
            &owned
        }
    };
    let utf = Utf16::new(src);
    let mut p = PacketParser::new(&utf, pre, config);
    p.max_nodes = limits.max_nodes;
    p.statement(PacketParser::header);
    p.document();
    diagnostics.extend(
        p.diags
            .iter()
            .map(|(code, sev, message, (s, e))| Diagnostic {
                code: (*code).to_owned(),
                message: message.clone(),
                severity: *sev,
                range: utf.range(*s, *e),
            }),
    );
    // The in-text title if non-empty, else the front matter's.
    let title = if p.title.is_empty() {
        pre.front_matter.as_ref().and_then(|f| f.title.clone())
    } else {
        Some(std::mem::take(&mut p.title))
    };
    let bits_per_row = p.bits_per_row;
    let acc_title = std::mem::take(&mut p.acc_title);
    let acc_descr = std::mem::take(&mut p.acc_descr);
    let (fields, rows) = p.rows.rows();
    let model = PacketModel {
        fields,
        rows,
        bits_per_row,
        title: title.filter(|t| !t.is_empty()),
        acc_title,
        acc_descr,
        has_acc: p.has_acc,
    };
    (model, diagnostics)
}

/// Thrown inside the parser after a diagnostic is recorded; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

struct PacketParser<'a> {
    src: &'a [u16],
    view: SourceView,
    tokens: TokenStream,
    i: usize,
    diags: Vec<(&'static str, Severity, String, (usize, usize))>,
    lines: Option<LineIndex>,
    /// Mentions per AST id base (`field:0-15`), for the `@n` suffixes.
    mentions: std::collections::BTreeMap<String, usize>,
    bits_per_row: f64,
    /// v12's `lastBit`: the last bit of the fields so far.
    last_bit: f64,
    rows: RowSplitter,
    /// The last in-text value of each (v12's Langium assignments: the last one wins).
    title: String,
    acc_title: String,
    acc_descr: String,
    has_acc: bool,
    max_nodes: f64,
    field_count: usize,
}

impl<'a> PacketParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed, config: &PacketConfig) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let view = source_view(src, body, &directives, SourceViewOptions::default());
        let tokens = significant_tokens(lex(src, body, &view), t::TRIVIA);
        let (options, problems) = config.checked();
        // The config applies to the whole diagram; the warning points at its start.
        let diags = problems
            .into_iter()
            .map(|p| {
                (
                    "PACKET_CONFIG_INVALID",
                    Severity::Warning,
                    p.message,
                    (body, body),
                )
            })
            .collect();
        Self {
            src,
            view,
            tokens,
            i: 0,
            diags,
            lines: None,
            mentions: std::collections::BTreeMap::new(),
            bits_per_row: options.bits_per_row,
            last_bit: -1.0,
            rows: RowSplitter::new(options.bits_per_row),
            title: String::new(),
            acc_title: String::new(),
            acc_descr: String::new(),
            has_acc: false,
            max_nodes: naiad_core::limits::DEFAULT_LIMITS.max_nodes,
            field_count: 0,
        }
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn kind(&self) -> u16 {
        self.tokens.kind.get(self.i).copied().unwrap_or(kind::EOF)
    }

    fn range(&self, j: usize) -> (usize, usize) {
        (
            self.tokens.start.get(j).map_or(0, |&s| s as usize),
            self.tokens.end.get(j).map_or(0, |&s| s as usize),
        )
    }

    fn span(&self, from: usize, to: usize) -> (usize, usize) {
        (self.range(from).0, self.range(to).1)
    }

    /// A token's text as v12's lexer read it (removed spans dropped, entities decoded).
    fn raw(&self, j: usize) -> String {
        let (s, e) = self.range(j);
        string(&cook(self.src, s, e, &self.view))
    }

    /// Consumes a token of `k` and returns its index, or fails.
    fn expect(&mut self, k: u16, hint: Option<&'static str>) -> Rule<usize> {
        if self.kind() != k {
            return self.fail(&[k], hint, EXPECTED);
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    /// `id`, then `id@2`, `id@3`, …
    fn id(&mut self, base: String) -> String {
        let n = self.mentions.entry(base.clone()).or_insert(0);
        *n += 1;
        if *n == 1 { base } else { format!("{base}@{n}") }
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
    fn fail<T>(&mut self, want: &[u16], hint: Option<&str>, table: &Table) -> Rule<T> {
        let at = self.range(self.i);
        if self.kind() == kind::ERROR {
            self.bad_characters(at, want);
            return Err(Stop);
        }
        let mut message = format!(
            "Expected {}, got {}.",
            format_expected(&names(table, want)),
            self.found()
        );
        if let Some(why) = hint.or_else(|| self.explain()) {
            message.pop();
            message.push_str(&format!("; {why}."));
        }
        self.error("UNEXPECTED", message, at);
        Err(Stop)
    }

    /// Text no token rule matched: an unclosed string or `accDescr {`, an unquoted label, or
    /// stray characters. `want` is what the parser expected there.
    fn bad_characters(&mut self, at: (usize, usize), want: &[u16]) {
        let text = self.raw(self.i);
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
        let why = if want.contains(&t::STRING) {
            "; a label goes in quotes, such as `\"Source Port\"`".to_owned()
        } else if want.contains(&t::COLON) {
            format!("; {FIELD_FORM}")
        } else if want.contains(&t::PACKET) {
            "; a diagram starts with `packet` or `packet-beta`".to_owned()
        } else if text == ";" {
            format!("; `;` does not end a statement in a packet diagram: {ONE_PER_LINE}")
        } else if text.starts_with(|c: char| c.is_ascii_digit()) {
            "; a bit number is a whole number such as `16`".to_owned()
        } else {
            String::new()
        };
        self.error(
            "UNEXPECTED_CHARACTER",
            format!("Unexpected character `{shown}`{why}."),
            at,
        );
    }

    fn explain(&self) -> Option<&'static str> {
        match self.kind() {
            k if HEADERS.contains(&k) => Some("a diagram has one `packet`, at its start"),
            k if STATEMENT.contains(&k) => Some(ONE_PER_LINE),
            t::STRING | t::COLON | t::DASH => Some(FIELD_FORM),
            _ => None,
        }
    }

    /// Skips to the next line break after an error.
    fn recover(&mut self) {
        self.i = skip_to(&self.tokens, self.i, BOUNDARY);
    }

    /// Runs one statement rule; on failure, recovers.
    fn statement(&mut self, rule: fn(&mut Self) -> Rule) {
        if rule(self).is_err() {
            self.recover();
        }
    }

    // ---- rules ------------------------------------------------------------------------------

    /// `NEWLINE* ("packet" | "packet-beta")`
    fn header(&mut self) -> Rule {
        while self.kind() == kind::NEWLINE {
            self.i += 1;
        }
        if !HEADERS.contains(&self.kind()) {
            return self.fail(&HEADERS, None, EXPECTED);
        }
        self.i += 1;
        Ok(())
    }

    /// `(TitleAndAccessibilities | PacketBlock | NEWLINE)* EOF`. `restart` is whether the count
    /// restarts at the next field: after a field whose bits could not be read, so one broken
    /// field gives one error. A text statement or a stray line leaves it as it is.
    fn document(&mut self) {
        let mut restart = false;
        loop {
            let k = self.kind();
            match k {
                kind::EOF => return,
                kind::NEWLINE => self.i += 1,
                _ if FIELD.contains(&k) || self.starts_like_bits() => {
                    restart = self.field_statement(restart);
                }
                _ if TEXT.contains(&k) => self.statement(Self::text),
                _ => self.statement(|p| p.fail(&DOC, None, EXPECTED_LINE)),
            }
        }
    }

    /// Text no rule took that starts with a digit (`8.5: "a"`): a field whose bits are broken.
    fn starts_like_bits(&self) -> bool {
        self.kind() == kind::ERROR && self.raw(self.i).starts_with(|c: char| c.is_ascii_digit())
    }

    /// One field, recovering on failure. Returns whether the count restarts at the next
    /// field: true when this field's bits could not be read.
    fn field_statement(&mut self, restart: bool) -> bool {
        let mut read = false;
        let r = (|| {
            if self.kind() == kind::ERROR {
                return self.fail(&FIELD, None, EXPECTED);
            }
            let bits = self.bits()?;
            read = true;
            self.field(bits, restart)
        })();
        if r.is_err() {
            self.recover();
        }
        !read
    }

    /// `EOL: NEWLINE+ | EOF` (the loop takes the line breaks after the first).
    fn eol(&mut self) -> Rule {
        match self.kind() {
            kind::EOF => Ok(()),
            kind::NEWLINE => {
                self.i += 1;
                Ok(())
            }
            k => {
                let hint = STATEMENT.contains(&k).then_some(ONE_PER_LINE);
                self.fail(&LINE_END, hint, EXPECTED)
            }
        }
    }

    /// A bit number's value, as JavaScript's `Number` reads its digits.
    fn number(&self, j: usize) -> f64 {
        jsnum::parse_number(&self.raw(j))
    }

    /// `INT ("-" INT)? | "+" INT`: a field's bits, as written.
    fn bits(&mut self) -> Rule<Written> {
        let first = self.i;
        if self.kind() == t::PLUS {
            self.i += 1;
            let n = self.expect(t::INT, Some(FIELD_FORM))?;
            return Ok(Written {
                start: None,
                end: None,
                bits: Some(self.number(n)),
                range: self.span(first, n),
            });
        }
        let s = self.i;
        self.i += 1;
        let start = self.number(s);
        if self.kind() == t::INT {
            return self.fail(
                &AFTER_START,
                Some("a bit number has no leading zeros, and a range is written `0-15`"),
                EXPECTED,
            );
        }
        if self.kind() != t::DASH {
            return Ok(Written {
                start: Some(start),
                end: None,
                bits: None,
                range: self.range(s),
            });
        }
        self.i += 1;
        let e = self.expect(t::INT, Some(FIELD_FORM))?;
        Ok(Written {
            start: Some(start),
            end: Some(self.number(e)),
            bits: None,
            range: self.span(first, e),
        })
    }

    /// `PacketBlock: bits ":" STRING EOL`, after its bits. They are checked first, so a later
    /// syntax error in the field still moves the count on; `restart` as in `document`.
    fn field(&mut self, written: Written, restart: bool) -> Rule {
        let (start, end, failed) = self.resolve(&written, restart);
        self.expect(t::COLON, Some(FIELD_FORM))?;
        let s = self.expect(t::STRING, None)?;
        let image = self.raw(s);
        let label = label_value(&image);
        let markdown = is_markdown_string(&image);
        let range = (written.range.0, self.range(s).1);
        let ast_id = self.id(format!(
            "field:{}-{}",
            jsnum::to_string(start),
            jsnum::to_string(end)
        ));
        if !failed {
            self.place(
                Field {
                    start,
                    end,
                    bits: end - start + 1.0,
                    label,
                    ast_id,
                    markdown,
                },
                range,
            );
        }
        self.field_count += 1;
        if let Some(m) =
            naiad_core::limits::limit_breach(self.field_count, self.max_nodes, "fields")
        {
            self.error("NODE_LIMIT", m, range);
        }
        self.eol()
    }

    /// v12's `populate` checks, in its order, each an error with v12's message. Returns the
    /// resolved range and whether a check failed, and moves `last_bit` on: to the field's end,
    /// a reversed field's start, or nowhere for `+0`.
    fn resolve(&mut self, written: &Written, restart: bool) -> (f64, f64, bool) {
        let at = written.range;
        let n = jsnum::to_string;
        if let (Some(s), Some(e)) = (written.start, written.end)
            && e < s
        {
            self.error(
                "PACKET_END_BEFORE_START",
                format!(
                    "Packet block {} - {} is invalid. End must be greater than start.",
                    n(s),
                    n(e)
                ),
                at,
            );
            self.last_bit = s;
            return (s, e, true);
        }
        // After a field whose bits could not be read, counting restarts here.
        let next = match written.start {
            Some(s) if restart => s,
            _ => self.last_bit + 1.0,
        };
        let start = written.start.unwrap_or(next);
        let end = written
            .end
            .unwrap_or_else(|| start + written.bits.unwrap_or(1.0) - 1.0);
        if written.bits == Some(0.0) {
            self.error(
                "PACKET_ZERO_BITS",
                format!(
                    "Packet block {} is invalid. Cannot have a zero bit field.",
                    n(start)
                ),
                at,
            );
            return (start, end, true);
        }
        self.last_bit = end;
        if start == next {
            return (start, end, false);
        }
        self.error(
            "PACKET_NOT_CONTIGUOUS",
            format!(
                "Packet block {} - {} is not contiguous. It should start from {}.",
                n(start),
                n(written.end.unwrap_or(start)),
                n(next)
            ),
            at,
        );
        (start, end, true)
    }

    /// Splits `field` into rows; the first field the cap cuts warns.
    fn place(&mut self, field: Field, range: (usize, usize)) {
        if let Some(dropped) = self.rows.add(field) {
            self.diags.push((
                "PACKET_TRUNCATED",
                Severity::Warning,
                format!(
                    "The packet has more than {MAX_PACKET_ROWS} rows: bit {} and the bits after \
                     it are not drawn.",
                    jsnum::to_string(dropped)
                ),
                range,
            ));
        }
    }

    /// `(ACC_DESCR | ACC_TITLE | TITLE) EOL`
    fn text(&mut self) -> Rule {
        let j = self.i;
        let k = self.kind();
        self.i += 1;
        let image = self.raw(j);
        match k {
            t::TITLE => self.title = title_value(&image),
            t::ACC_TITLE => {
                self.has_acc = true;
                self.acc_title = acc_title_value(&image);
            }
            _ => {
                self.has_acc = true;
                self.acc_descr = acc_descr_value(&image);
            }
        }
        self.eol()
    }
}
