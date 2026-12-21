// Ported from @mermaid-js/diagram-radar 13.0.0, `src/parser/parser.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Radar parser: recursive descent over the lexer's significant tokens, producing a
//! [`RadarModel`] and diagnostics. The grammar is v12's `radar.langium` (with
//! `common.langium`):
//!
//! ```text
//! Radar: NEWLINE* ("radar-beta" | "radar-beta:" | "radar-beta" ":") NEWLINE*
//!        (TitleAndAccessibilities | "axis" Axis ("," Axis)* | "curve" Curve ("," Curve)*
//!        | Option ("," Option)* | NEWLINE)*
//! Axis: ID ("[" STRING "]")?        Curve: ID ("[" STRING "]")? "{" Entries "}"
//! Entries: NEWLINE* NumberEntry ("," NEWLINE* NumberEntry)* NEWLINE*
//!        | NEWLINE* DetailedEntry ("," NEWLINE* DetailedEntry)* NEWLINE*
//! DetailedEntry: ID ":"? NUMBER     NumberEntry: NUMBER
//! Option: "showLegend" BOOLEAN | "ticks" NUMBER | "max" NUMBER | "min" NUMBER
//!        | "graticule" GRATICULE
//! TitleAndAccessibilities: ((ACC_DESCR | ACC_TITLE | TITLE) EOL)+     EOL: NEWLINE+ | EOF
//! ```
//!
//! so it accepts and rejects what v12's parser does. The model is then resolved as v12's DB did
//! (`crate::normalise`). Unlike v12 the parser does not stop at the first error: it reports it,
//! skips to the next line break (past the `}` of a curve it was in) and carries on.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use (the AST ids are kept).

use std::collections::HashMap;

use naiad_core::parser_kit::{
    SourceView, SourceViewOptions, TokenStream, Utf16, cook, kind, significant_tokens, source_view,
    string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::convert::{
    acc_descr_value, acc_title_value, is_markdown_string, label_value, title_value,
};
use crate::lexer::lex;
use crate::model::RadarModel;
use crate::normalise::{self, AxisNode, CurveNode, EntryNode, OptionNode, OptionValue, Parts};
use crate::tokens as t;

/// Whether `src` is a radar chart (`/^\s*radar(?:-beta|(?![\w-]))/`, case-sensitive, D946):
/// `radar-betax` is detected too, and then rejected by the parser.
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    let body = &src[diagram_start(src, pre)..];
    if body.starts_with("radar-beta") {
        return true;
    }
    body.starts_with("radar")
        && !body[5..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

const TEXT: [u16; 3] = [t::TITLE, t::ACC_TITLE, t::ACC_DESCR];
const OPTIONS: [u16; 5] = [t::SHOW_LEGEND, t::TICKS, t::MAX, t::MIN, t::GRATICULE];
/// What starts a statement after the header.
const STARTS: [u16; 10] = [
    t::TITLE,
    t::ACC_TITLE,
    t::ACC_DESCR,
    t::AXIS,
    t::CURVE,
    t::SHOW_LEGEND,
    t::TICKS,
    t::MAX,
    t::MIN,
    t::GRATICULE,
];
const DOC: [u16; 12] = [
    t::TITLE,
    t::ACC_TITLE,
    t::ACC_DESCR,
    t::AXIS,
    t::CURVE,
    t::SHOW_LEGEND,
    t::TICKS,
    t::MAX,
    t::MIN,
    t::GRATICULE,
    kind::NEWLINE,
    kind::EOF,
];
const LINE_END: [u16; 2] = [kind::NEWLINE, kind::EOF];
/// Tokens that cannot start or continue a name although they look like one.
const KEYWORD_PREFIX: [u16; 3] = [t::GRATICULE_VALUE, t::BOOLEAN, t::TITLE];
/// `circle`, `polygon`, `true`, `false` or `title`.
const KEYWORD_NAMES: &str = "`circle`, `polygon`, `true`, `false` or `title`";
const VALUE_HINT: &str =
    "a value is a number such as `42` or `3.5`, with digits on both sides of a `.`";

type Table = [(&'static str, &'static [u16])];

/// Human names for what the parser expects.
const EXPECTED: &Table = &[
    (
        "`radar` (or `radar-beta`)",
        &[t::RADAR, t::HEADER, t::HEADER_COLON],
    ),
    (
        "a statement such as `axis A, B` or `curve c{1, 2}`",
        &[t::AXIS, t::CURVE],
    ),
    (
        "an option such as `ticks 5` or `showLegend false`",
        &OPTIONS,
    ),
    ("`title`, `accTitle:` or `accDescr`", &TEXT),
    ("a name such as `A`", &[t::ID]),
    ("a label such as `[\"Label\"]`", &[t::LBRACKET]),
    ("a label in quotes, such as `\"Label\"`", &[t::STRING]),
    ("`]`", &[t::RBRACKET]),
    ("`{` and the values", &[t::LBRACE]),
    ("a value such as `42` or `3.5`", &[t::NUMBER]),
    ("`:`", &[t::COLON]),
    ("`,`", &[t::COMMA]),
    ("`}`", &[t::RBRACE]),
    ("`true` or `false`", &[t::BOOLEAN]),
    ("`circle` or `polygon`", &[t::GRATICULE_VALUE]),
    ("a line break", &[kind::NEWLINE]),
    ("the end of the text", &[kind::EOF]),
];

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

/// `s.slice(0, 24)` in UTF-16 units, and whether it cut anything.
fn first_24(s: &str) -> (String, bool) {
    let units: Vec<u16> = s.encode_utf16().take(25).collect();
    if units.len() > 24 {
        (string(&units[..24]), true)
    } else {
        (s.to_owned(), false)
    }
}

/// Parses a radar chart. Never fails: problems are error diagnostics. Without `pre`, the source
/// is preprocessed here and the preprocessor's diagnostics are among the ones returned, in
/// source order with the rest.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (RadarModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: more axes and curves than
/// `max_nodes` is a `NODE_LIMIT` error.
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &naiad_core::limits::Limits,
) -> (RadarModel, Vec<Diagnostic>) {
    let owned;
    let (pre, own) = match pre {
        Some(p) => (p, false),
        None => {
            owned = preprocess(src);
            (&owned, true)
        }
    };
    let utf = Utf16::new(src);
    let mut p = RadarParser::new(&utf, pre);
    p.max_nodes = limits.max_nodes;
    p.statement(RadarParser::header);
    p.document();
    let mut found = std::mem::take(&mut p.diags);
    let parts = Parts {
        src: &utf.units,
        axes: std::mem::take(&mut p.axes),
        curves: std::mem::take(&mut p.curves),
        options: std::mem::take(&mut p.options),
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

/// A diagnostic in UTF-16 units: code, severity, message and range.
pub(crate) type Found = (&'static str, Severity, String, (usize, usize));

/// Thrown inside the parser after a diagnostic is recorded; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

struct RadarParser<'a> {
    src: &'a [u16],
    view: SourceView,
    tokens: TokenStream,
    i: usize,
    /// Inside the `{ … }` of the curve being read (recovery skips to its `}`).
    in_braces: bool,
    diags: Vec<Found>,
    /// Mentions per id base (`axis:A`, `title`, …), for the `@n` suffixes.
    mentions: HashMap<String, usize>,
    axes: Vec<AxisNode>,
    curves: Vec<CurveNode>,
    /// Every option, in order; the last of each name wins.
    options: Vec<OptionNode>,
    /// The last in-text value of each (v12's Langium assignments: the last one wins).
    title: String,
    /// The AST id of the last `title` statement.
    title_ast: Option<String>,
    acc_title: String,
    acc_descr: String,
    max_nodes: f64,
}

impl<'a> RadarParser<'a> {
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
            in_braces: false,
            diags: Vec::new(),
            mentions: HashMap::new(),
            axes: Vec::new(),
            curves: Vec::new(),
            options: Vec::new(),
            title: String::new(),
            title_ast: None,
            acc_title: String::new(),
            acc_descr: String::new(),
            max_nodes: naiad_core::limits::DEFAULT_LIMITS.max_nodes,
        }
    }

    /// One more axis or curve, against the node cap.
    fn counted(&mut self, range: (usize, usize)) {
        let count = self.axes.len() + self.curves.len();
        if let Some(m) = naiad_core::limits::limit_breach(count, self.max_nodes, "axes and curves")
        {
            self.error("NODE_LIMIT", m, range);
        }
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn kind_at(&self, j: usize) -> u16 {
        self.tokens.kind.get(j).copied().unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.i)
    }

    fn prev_kind(&self) -> u16 {
        self.i.checked_sub(1).map_or(kind::EOF, |j| self.kind_at(j))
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
    fn expect(&mut self, k: u16, hint: Option<&str>) -> Rule<usize> {
        if self.kind() != k {
            return self.fail(&[k], hint);
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    /// Consumes the line breaks at the cursor.
    fn newlines(&mut self) {
        while self.kind() == kind::NEWLINE {
            self.i += 1;
        }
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
        let at = self.range(self.i);
        if self.kind() == kind::ERROR {
            self.bad_characters(at);
            return Err(Stop);
        }
        if self.kind() == t::ID && self.accessibility_name(at) {
            return Err(Stop);
        }
        let why = match hint {
            Some(h) => Some(h.to_owned()),
            None => self.explain(want),
        };
        let message = format!(
            "Expected {}, got {}{}.",
            format_expected(&names(want)),
            self.found(),
            why.map(|w| format!("; {w}")).unwrap_or_default()
        );
        self.error("UNEXPECTED", message, at);
        Err(Stop)
    }

    /// Text no token rule matched: an unclosed string, or stray characters.
    fn bad_characters(&mut self, at: (usize, usize)) {
        let text = self.raw(self.i);
        if let Some(q) = text.chars().next().filter(|&c| c == '"' || c == '\'') {
            self.error(
                "UNCLOSED_STRING",
                format!(
                    "Unclosed label: the `{q}` has no closing `{q}`. Add `{q}` \
                     after the label."
                ),
                at,
            );
            return;
        }
        let (head, cut) = first_24(&text);
        let shown = if cut { format!("{head}…") } else { head };
        let first = text.chars().next();
        let next_is_digit = self
            .src
            .get(at.1)
            .is_some_and(|&c| (u16::from(b'0')..=u16::from(b'9')).contains(&c));
        let why = if text == ";" {
            "; `;` does not end a statement in a radar chart: start a new line"
        } else if text == "-" && next_is_digit {
            "; a radar chart has no negative values"
        } else if first.is_some_and(|c| c.is_ascii_digit() || c == '.') {
            "; a value is a number such as `42` or `3.5`, with digits on both sides of a `.`"
        } else if first.is_some_and(|c| c as u32 > 0x7f) {
            "; a name is ASCII letters, digits, `_` and `-`"
        } else {
            ""
        };
        self.error(
            "UNEXPECTED_CHARACTER",
            format!("Unexpected character `{shown}`{why}."),
            at,
        );
    }

    /// `accDescr` or `accTitle` read as a name: no `:` after it, or a `{` with no `}`. Whether
    /// it reported one.
    fn accessibility_name(&mut self, at: (usize, usize)) -> bool {
        let word = self.raw(self.i);
        if word != "accDescr" && word != "accTitle" {
            return false;
        }
        let mut j = self.i + 1;
        while self.kind_at(j) == kind::NEWLINE {
            j += 1;
        }
        if word == "accDescr" && self.kind_at(j) == t::LBRACE {
            self.error(
                "UNCLOSED_ACC_DESCR",
                "Unclosed accessible description: the `accDescr {` has no \
                     closing `}`. Write `accDescr { … }` or `accDescr: …`."
                    .to_string(),
                at,
            );
            return true;
        }
        let or = if word == "accDescr" {
            " or `accDescr { … }`"
        } else {
            ""
        };
        self.error(
            "UNEXPECTED",
            format!("Expected `:` after `{word}`; write it as `{word}: …`{or}."),
            at,
        );
        true
    }

    fn explain(&self, want: &[u16]) -> Option<String> {
        let k = self.kind();
        let prev = self.prev_kind();
        if want.contains(&t::ID) && KEYWORD_PREFIX.contains(&k) {
            return Some(self.keyword_name(self.i));
        }
        if k == t::ID && KEYWORD_PREFIX.contains(&prev) && self.glued(self.i - 1) {
            return Some(self.keyword_name(self.i - 1));
        }
        if k == kind::NEWLINE && prev == t::COMMA && !self.in_braces {
            return Some("a list goes on after its `,` on the same line".into());
        }
        if k == kind::NEWLINE && (want.contains(&t::LBRACE) || want.contains(&t::RBRACKET)) {
            return Some("a curve's label and `{` go on the line of its name".into());
        }
        if k == t::ID
            && want.contains(&t::NUMBER)
            && self.raw(self.i).starts_with(|c: char| c.is_ascii_digit())
        {
            return Some(VALUE_HINT.into());
        }
        if self.in_braces {
            return self.explain_entries(want).map(str::to_owned);
        }
        if self.is_header_token(k) {
            return Some("a chart has one `radar` (or `radar-beta`), at its start".into());
        }
        None
    }

    /// [`Self::explain`] inside a curve's `{ … }`.
    fn explain_entries(&self, want: &[u16]) -> Option<&'static str> {
        let k = self.kind();
        let prev = self.prev_kind();
        if STARTS.contains(&k) && prev == kind::NEWLINE {
            return Some("the curve's `{` has no `}`");
        }
        if k == t::COMMA && prev == kind::NEWLINE {
            return Some("a line break inside `{ }` may follow a `,`, not come before it");
        }
        if (k == t::NUMBER && want.contains(&t::ID)) || (k == t::ID && want.contains(&t::NUMBER)) {
            return Some(
                "a curve has all positional values (`{1, 2}`) or all `axis: value` pairs \
                 (`{A: 1, B: 2}`)",
            );
        }
        if k == t::NUMBER || k == t::ID {
            return Some("separate the values with `,`");
        }
        if k == t::RBRACE {
            return Some("a curve has at least one value");
        }
        None
    }

    /// Whether the token at `j` ends where the next one starts.
    fn glued(&self, j: usize) -> bool {
        self.tokens
            .start
            .get(j + 1)
            .is_some_and(|&s| self.range(j).1 == s as usize)
    }

    /// v12 reads `circle`, `polygon`, `true`, `false` and `title` before a name.
    fn keyword_name(&self, j: usize) -> String {
        let raw = self.raw(j);
        let word = js_trim(&raw);
        let whole = if self.glued(j) && self.kind_at(j + 1) == t::ID {
            format!("{word}{}", self.raw(j + 1))
        } else {
            word.to_owned()
        };
        let head = if whole == word {
            format!("`{word}` is a keyword")
        } else {
            format!("`{whole}` starts with the keyword `{word}`")
        };
        format!("{head}, and a name cannot be or start with {KEYWORD_NAMES}: rename it")
    }

    /// Skips to the next line break after an error. Inside or at a curve's `{ … }`, skips to
    /// its `}` first, unless a line that starts a statement comes before it (the `{` is
    /// unclosed); after an error at a line end, skips the next line too unless it starts one.
    fn recover(&mut self) {
        let mut depth: usize = usize::from(self.in_braces);
        // A statement cut short at its line end (`axis A,`, `curve c`): the next line, unless
        // it starts a statement, is its rest.
        let mut continued = !self.in_braces && self.kind() == kind::NEWLINE;
        self.in_braces = false;
        loop {
            let k = self.kind();
            if k == kind::EOF {
                return;
            }
            if depth > 0 && STARTS.contains(&k) && self.prev_kind() == kind::NEWLINE {
                return;
            }
            if k == t::LBRACE {
                depth += 1;
            } else if k == t::RBRACE {
                depth = depth.saturating_sub(1);
            } else if k == kind::NEWLINE {
                let mut j = self.i;
                while self.kind_at(j) == kind::NEWLINE {
                    j += 1;
                }
                let starts = STARTS.contains(&self.kind_at(j));
                if depth == 0 && !continued {
                    return;
                }
                if starts {
                    return;
                }
                continued = false;
                self.i = j;
                continue;
            }
            self.i += 1;
        }
    }

    /// Runs one statement rule; on failure, recovers.
    fn statement(&mut self, rule: impl FnOnce(&mut Self) -> Rule) {
        if rule(self).is_err() {
            self.recover();
        }
    }

    // ---- rules ------------------------------------------------------------------------------

    /// Whether the current token is a repeated `radar` or `radar-beta` header keyword.
    fn is_header_token(&self, k: u16) -> bool {
        k == t::RADAR
            || k == t::HEADER
            || k == t::HEADER_COLON
            || (k == t::ID && self.raw(self.i) == "radar")
    }

    /// `NEWLINE* ("radar" | "radar" ":" | "radar-beta" | "radar-beta:" | "radar-beta" ":")`
    fn header(&mut self) -> Rule {
        self.newlines();
        let k = self.kind();
        if k != t::RADAR && k != t::HEADER && k != t::HEADER_COLON {
            return self.fail(
                &[t::RADAR],
                Some("a radar chart starts with `radar` or `radar-beta`"),
            );
        }
        self.i += 1;
        if (k == t::RADAR || k == t::HEADER) && self.kind() == t::COLON {
            self.i += 1;
        }
        Ok(())
    }

    /// `(TitleAndAccessibilities | "axis" … | "curve" … | Option … | NEWLINE)* EOF`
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
            self.statement(|p| {
                if TEXT.contains(&k) {
                    p.text(k)
                } else if k == t::AXIS {
                    p.list(true, Self::axis)
                } else if k == t::CURVE {
                    p.list(true, Self::curve)
                } else if OPTIONS.contains(&k) {
                    p.list(false, Self::option)
                } else {
                    p.fail(&DOC, None)
                }
            });
        }
    }

    /// `keyword item ("," item)*`, or `item ("," item)*` for options (no keyword).
    fn list(&mut self, keyword: bool, item: fn(&mut Self) -> Rule) -> Rule {
        if keyword {
            self.i += 1;
        }
        item(self)?;
        while self.kind() == t::COMMA {
            self.i += 1;
            item(self)?;
        }
        Ok(())
    }

    /// `EOL: NEWLINE+ | EOF` (the loop takes the line breaks after the first).
    fn eol(&mut self) -> Rule {
        match self.kind() {
            kind::EOF => Ok(()),
            kind::NEWLINE => {
                self.i += 1;
                Ok(())
            }
            _ => self.fail(
                &LINE_END,
                Some("`title`, `accTitle` and `accDescr` end their line"),
            ),
        }
    }

    /// `("[" STRING "]")?`: the label and its markdown-string mark, if any.
    fn label(&mut self) -> Rule<Option<(String, bool)>> {
        if self.kind() != t::LBRACKET {
            return Ok(None);
        }
        self.i += 1;
        let s = self.expect(t::STRING, None)?;
        self.expect(t::RBRACKET, None)?;
        let raw = self.raw(s);
        Ok(Some((label_value(&raw), is_markdown_string(&raw))))
    }

    /// `Axis: ID ("[" STRING "]")?`
    fn axis(&mut self) -> Rule {
        let n = self.expect(t::ID, None)?;
        let name = self.raw(n);
        let label = self.label()?;
        let range = (self.range(n).0, self.range(self.i - 1).1);
        let ast = self.mention(format!("axis:{name}"));
        self.axes.push(AxisNode { name, label, ast });
        self.counted(range);
        Ok(())
    }

    /// `Curve: ID ("[" STRING "]")? "{" Entries "}"`
    fn curve(&mut self) -> Rule {
        let n = self.expect(t::ID, None)?;
        let name_range = self.range(n);
        let name = self.raw(n);
        let label = self.label()?;
        self.expect(t::LBRACE, None)?;
        self.in_braces = true;
        let ast = self.mention(format!("curve:{name}"));
        let entries = self.entries(&ast)?;
        self.expect(t::RBRACE, None)?;
        self.in_braces = false;
        let range = (name_range.0, self.range(self.i - 1).1);
        self.curves.push(CurveNode {
            name,
            label,
            ast,
            range,
            entries,
        });
        self.counted(range);
        Ok(())
    }

    /// `Entries`: all `NumberEntry` or all `DetailedEntry`, chosen by the first.
    fn entries(&mut self, curve: &str) -> Rule<Vec<EntryNode>> {
        self.newlines();
        let first = self.kind();
        if first != t::NUMBER && first != t::ID {
            return self.fail(&[t::NUMBER, t::ID], None);
        }
        let detailed = first == t::ID;
        let mut out = Vec::new();
        let mut mentions: HashMap<String, usize> = HashMap::new();
        loop {
            let e = if detailed {
                self.detailed_entry(curve, &mut mentions)?
            } else {
                self.number_entry(curve, out.len())?
            };
            out.push(e);
            if self.kind() != t::COMMA {
                break;
            }
            self.i += 1;
            self.newlines();
        }
        self.newlines();
        Ok(out)
    }

    /// `NumberEntry: NUMBER`
    fn number_entry(&mut self, curve: &str, k: usize) -> Rule<EntryNode> {
        let v = self.expect(t::NUMBER, None)?;
        let value_range = self.range(v);
        Ok(EntryNode {
            ast: format!("{curve}#{k}"),
            range: value_range,
            axis: None,
            value: number(&self.raw(v)),
        })
    }

    /// `DetailedEntry: ID ":"? NUMBER`
    fn detailed_entry(
        &mut self,
        curve: &str,
        mentions: &mut HashMap<String, usize>,
    ) -> Rule<EntryNode> {
        let a = self.expect(t::ID, None)?;
        let axis_range = self.range(a);
        let axis = self.raw(a);
        if self.kind() == t::COLON {
            self.i += 1;
        }
        let v = self.expect(t::NUMBER, None)?;
        let value_range = self.range(v);
        let n = mentions.entry(axis.clone()).or_insert(0);
        *n += 1;
        let ast = if *n == 1 {
            format!("{curve}>{axis}")
        } else {
            format!("{curve}>{axis}@{n}")
        };
        Ok(EntryNode {
            ast,
            range: (axis_range.0, value_range.1),
            axis: Some((axis, axis_range)),
            value: number(&self.raw(v)),
        })
    }

    /// `Option: "showLegend" BOOLEAN | "ticks" NUMBER | … | "graticule" GRATICULE`
    fn option(&mut self) -> Rule {
        let (name, value_kind) = match self.kind() {
            t::SHOW_LEGEND => ("showLegend", t::BOOLEAN),
            t::TICKS => ("ticks", t::NUMBER),
            t::MAX => ("max", t::NUMBER),
            t::MIN => ("min", t::NUMBER),
            t::GRATICULE => ("graticule", t::GRATICULE_VALUE),
            _ => return self.fail(&OPTIONS, None),
        };
        let start = self.range(self.i).0;
        self.i += 1;
        let v = self.expect(value_kind, None)?;
        let value_range = self.range(v);
        let image = self.raw(v);
        let value = match value_kind {
            t::NUMBER => OptionValue::Number(number(&image)),
            t::BOOLEAN => OptionValue::Bool(image == "true"),
            _ => OptionValue::Graticule(image == "polygon"),
        };
        self.mention(format!("opt:{name}"));
        self.options.push(OptionNode {
            name,
            value,
            range: (start, value_range.1),
            value_range,
        });
        Ok(())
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
        let id = self.mention(base.to_owned());
        if k == t::TITLE {
            self.title_ast = Some(id);
        }
        self.eol()
    }
}

/// JavaScript's `Number` of a NUMBER token.
fn number(image: &str) -> f64 {
    naiad_core::jsnum::parse_number(image)
}
