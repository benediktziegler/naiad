// Ported from @mermaid-js/diagram-venn 13.0.0-beta.5, `src/parser/parser.ts`,
// `src/parser/warnings.ts`, `src/parser/detect.ts`, `src/codes.ts` and `src/sizes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Venn parser: recursive descent over the lexer's significant tokens, producing a
//! [`VennModel`] and diagnostics. The grammar is v12's `venn.jison`, ported rule for rule:
//!
//! ```text
//! diagram   = NEWLINE* VENN ( NEWLINE | statement )* EOF
//! statement = TITLE
//!           | SET id [ label ] [ ":" NUMERIC ]
//!           | UNION ids [ label ] [ ":" NUMERIC ]
//!           | TEXT ids ( NUMERIC | id [ label ] )
//!           | INDENT_TEXT "text" ( NUMERIC | id [ label ] )
//!           | STYLE ids field ( "," field )*
//! field     = IDENTIFIER ":" ( STRING | value+ )
//! ids       = id ( "," id )* ;   id = IDENTIFIER | STRING
//! ```
//!
//! Statements need no separator. v12's DB throws two errors, kept as diagnostics after which
//! the parse goes on: `union requires multiple identifiers` and `unknown set identifier`. Unlike
//! jison the parser does not stop at the first syntax error: it reports it and skips to the
//! next statement keyword or line break.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use.

use std::collections::{HashMap, HashSet};

use naiad_core::jsnum;
use naiad_core::limits::limit_breach;
use naiad_core::parser_kit::{
    KindSet, LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, kind,
    significant_tokens, skip_to, source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::lexer::lex;
use crate::model::{PairwiseRule, Properties, Style, Subset, TextNode, VennModel, js_sorted};
use crate::text::{esc, id_text, list_of, normalize_text, title_text};
use crate::tokens as t;

/// `union` with one set (v12's `union requires multiple identifiers`).
pub const VENN_UNION_ONE_SET: &str = "VENN_UNION_ONE_SET";
/// `union` naming a set no earlier `set` declared (v12's `unknown set identifier`).
pub const VENN_UNKNOWN_SET: &str = "VENN_UNKNOWN_SET";
/// Warning: a repeated `set` or `union` (each copy is kept and drawn, as in v12).
pub const VENN_DUPLICATE: &str = "VENN_DUPLICATE";
/// Warning: a text node or style naming a set or overlap the diagram does not draw.
pub const VENN_UNKNOWN_TARGET: &str = "VENN_UNKNOWN_TARGET";
/// Warning: a negative size, or one too large to lay out (laid out as 0).
pub const VENN_INVALID_SIZE: &str = "VENN_INVALID_SIZE";
/// Warning: no `set` or `union`; only the title is drawn.
pub const VENN_EMPTY: &str = "VENN_EMPTY";

/// Whether `src` is a venn diagram, as v12's detector saw it (`/^\s*venn-beta/`,
/// case-sensitive, with no word boundary).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("venn-beta")
}

/// Whether `size` is laid out as 0 although it was not written as 0: below 0, or so large its
/// square is not finite.
pub fn invalid_size(size: f64) -> bool {
    size < 0.0 || !(size * size).is_finite()
}

/// The size `size` is laid out at.
pub fn laid_out_size(size: f64) -> f64 {
    if invalid_size(size) { 0.0 } else { size }
}

/// Comments, directives and a dropped `;`.
const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE]);
/// Where recovery resumes: a statement keyword, a line break or the end.
const BOUNDARY: KindSet = KindSet::of(&[
    t::TITLE,
    t::SET,
    t::UNION,
    t::TEXT,
    t::INDENT_TEXT,
    t::STYLE,
    kind::NEWLINE,
    t::EOF,
    kind::EOF,
]);
const ID_KINDS: KindSet = KindSet::of(&[t::IDENTIFIER, t::STRING]);
const LABEL_KINDS: KindSet = KindSet::of(&[t::QUOTED_LABEL, t::LABEL]);
const VALUE_KINDS: KindSet = KindSet::of(&[
    t::IDENTIFIER,
    t::NUMERIC,
    t::HEX_COLOR,
    t::RGB_COLOR,
    t::RGBA_COLOR,
]);

const HEADER: &[&str] = &["`venn-beta`"];
const STATEMENT: &[&str] = &["`set`", "`union`", "`text`", "`style`", "`title`"];
const SET_ID: &[&str] = &["a set id such as `A` or `\"A b\"`"];
const SIZE: &[&str] = &["a size such as `10`"];
const TEXT_ID: &[&str] = &["the id of the text node, such as `t1`, `\"t 1\"` or `12`"];
const STYLE_TARGET: &[&str] = &["a set, overlap or text node id such as `A`"];
const STYLE_KEY: &[&str] = &["a style such as `fill: #f00`"];
const COLON: &[&str] = &["`:`"];
const STYLE_VALUE: &[&str] = &["a value such as `red`, `#f00`, `2px` or `\"…\"`"];
const HEADER_HINT: &str = "a venn diagram starts with `venn-beta`";
const ONE_HEADER: &str = "`venn-beta` starts the diagram and comes only once";
const ONE_SET: &str = "a `set` names one set; write an overlap as `union A,B`";
const LABEL_HINT: &str = "a label goes right after its id, as in `set A[\"Alpha\"]`";
const NUMBER_LABEL: &str =
    "a text node whose id is a number takes no label; quote the id, as in `\"12\"`";
const SIZE_FORM: &str = "a size is a number, as in `set A:10` or `set A:2.5`";
const SIZE_HINT: &str =
    "a size goes after the id or the label, as in `set A:10` or `set A[\"Alpha\"]:10`";
const TEXT_HINT: &str = "`text` names its sets first, as in `text A t1`; an indented `text t1` right under a `set` or `union` takes its sets";
const STYLE_HINT: &str =
    "each style is `key: value`, and a `,` separates them, as in `fill: red, color: blue`";
const QUOTE_HINT: &str = "an id is letters, digits, `_` and `-`, starting with a letter or `_`; quote any other id, as in `set \"Ä b\"`";

/// JavaScript `formatExpected`: `a`, `a or b`, `a, b or c`.
fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// Parses a venn diagram. Never fails: problems are error diagnostics. Without `pre`, the
/// source is preprocessed here and the preprocessor's diagnostics are sorted in.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (VennModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: `maxNodes` caps the sets, unions
/// and text nodes (#721).
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &naiad_core::limits::Limits,
) -> (VennModel, Vec<Diagnostic>) {
    let owned;
    let utf = Utf16::new(src);
    let mut early = Vec::new();
    let pre = match pre {
        Some(p) => p,
        None => {
            owned = preprocess(src);
            for d in &owned.diagnostics {
                early.push(Diag {
                    code: d.code.clone(),
                    message: d.message.clone(),
                    severity: d.severity,
                    range: (utf.unit(d.range.start), utf.unit(d.range.end)),
                });
            }
            &owned
        }
    };
    let mut p = VennParser::new(&utf, pre, limits.max_nodes);
    p.diags = early;
    p.header();
    p.document();
    p.warn();
    p.diags.sort_by_key(|d| d.range.0);
    let in_text = p.title.as_deref().map(title_text).unwrap_or_default();
    // An in-text title written as `"`…`"` is a markdown string, which the model marks, as its
    // quotes are gone (#1368).
    let title_markdown = !in_text.is_empty()
        && p.title.as_deref().is_some_and(|w| {
            let units: Vec<u16> = naiad_core::preprocess::js_trim(w).encode_utf16().collect();
            is_markdown_image(&units)
        });
    let title = if in_text.is_empty() {
        pre.front_matter
            .as_ref()
            .and_then(|f| f.title.clone())
            .filter(|t| !t.is_empty())
    } else {
        Some(in_text)
    };
    let diagnostics = p
        .diags
        .iter()
        .map(|d| Diagnostic {
            code: d.code.clone(),
            message: d.message.clone(),
            severity: d.severity,
            range: utf.range(d.range.0, d.range.1),
        })
        .collect();
    let model = VennModel {
        subsets: p.subsets.into_iter().map(|s| s.value).collect(),
        text_nodes: p.text_nodes.into_iter().map(|s| s.value).collect(),
        styles: p.styles.into_iter().map(|s| s.value).collect(),
        title,
        title_markdown,
    };
    (model, diagnostics)
}

/// Recorded inside the parser after a diagnostic; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

/// A diagnostic in UTF-16 units.
struct Diag {
    code: String,
    message: String,
    severity: Severity,
    range: (usize, usize),
}

/// What a statement was, for the hints of the next one on its line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Node {
    Other,
    Set,
    Text,
}

/// An id token: its model value and range.
#[derive(Clone)]
struct Name {
    name: String,
    range: (usize, usize),
}

/// A label and a size after the ids.
struct Tail {
    label: Option<String>,
    /// The label is a markdown string (`["`…`"]`, #1368).
    markdown: bool,
    size: Option<f64>,
    end: usize,
}

/// A model entry with what the warnings say about it.
struct Placed<T> {
    value: T,
    range: (usize, usize),
    /// What a message calls it (`the text node`), if anything.
    what: Option<&'static str>,
    /// The source range a message quotes.
    quote: Option<(usize, usize)>,
}

struct VennParser<'a> {
    src: &'a [u16],
    view: SourceView,
    t: TokenStream,
    i: usize,
    diags: Vec<Diag>,
    lines: Option<LineIndex>,
    body_start: usize,
    /// Mentions per id base, for the `@n` suffixes.
    mentions: HashMap<String, usize>,
    style_count: usize,
    subsets: Vec<Placed<Subset>>,
    text_nodes: Vec<Placed<TextNode>>,
    styles: Vec<Placed<Style>>,
    /// v12's `knownSets`: the ids of the `set` statements read so far.
    known_sets: HashSet<String>,
    /// v12's `currentSets`: the sorted ids of the last `set` or `union`, for the indented
    /// `text` lines after it; `None` after a `union` that failed v12's checks.
    current_sets: Option<Vec<String>>,
    /// The last in-text title.
    title: Option<String>,
    header_seen: bool,
    header_reported: bool,
    header_range: Option<(usize, usize)>,
    /// The integrator's cap on sets, unions and text nodes (`maxNodes`).
    max_nodes: f64,
}

impl<'a> VennParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed, max_nodes: f64) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let view = source_view(src, body, &directives, SourceViewOptions::default());
        let tokens = significant_tokens(lex(src, body, &view), TRIVIA);
        Self {
            src,
            view,
            t: tokens,
            i: 0,
            diags: Vec::new(),
            lines: None,
            body_start: body,
            mentions: HashMap::new(),
            style_count: 0,
            subsets: Vec::new(),
            text_nodes: Vec::new(),
            styles: Vec::new(),
            known_sets: HashSet::new(),
            current_sets: None,
            max_nodes,
            title: None,
            header_seen: false,
            header_reported: false,
            header_range: None,
        }
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn kind_at(&self, i: usize) -> u16 {
        self.t.kind.get(i).copied().unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.i)
    }

    fn range_at(&self, i: usize) -> (usize, usize) {
        let j = i.min(self.t.len().saturating_sub(1));
        (
            self.t.start.get(j).map_or(0, |&s| s as usize),
            self.t.end.get(j).map_or(0, |&s| s as usize),
        )
    }

    fn range(&self) -> (usize, usize) {
        self.range_at(self.i)
    }

    /// A token's text as v12's parser read it.
    fn raw_at(&self, i: usize) -> String {
        if i >= self.t.len() {
            return String::new();
        }
        let (s, e) = self.range_at(i);
        let text = string(&cook(self.src, s, e, &self.view));
        match self.kind_at(i) {
            t::QUOTED_LABEL => text
                .get(2..text.len().saturating_sub(2))
                .unwrap_or("")
                .to_owned(),
            t::LABEL => js_trim(text.get(1..text.len().saturating_sub(1)).unwrap_or("")).to_owned(),
            _ => text,
        }
    }

    fn raw(&self) -> String {
        self.raw_at(self.i)
    }

    fn is(&self, set: KindSet) -> bool {
        set.has(self.kind())
    }

    /// Whether the current token ends the text: the end, or v12's appended (zero-width) line
    /// break.
    fn at_end(&self) -> bool {
        let k = self.kind();
        if k == kind::EOF || k == t::EOF {
            return true;
        }
        let r = self.range();
        k == kind::NEWLINE && r.0 == r.1
    }

    fn line_of(&mut self, at: usize) -> usize {
        let src = self.src;
        self.lines
            .get_or_insert_with(|| LineIndex::new(src))
            .line(at)
            + 1
    }

    /// `base`, then `base@2`, `base@3`, …
    fn id(&mut self, base: String) -> String {
        let n = self.mentions.entry(base.clone()).or_insert(0);
        *n += 1;
        if *n == 1 { base } else { format!("{base}@{n}") }
    }

    /// An id token at `i`.
    fn name_at(&self, i: usize) -> Name {
        Name {
            name: normalize_text(&self.raw_at(i)),
            range: self.range_at(i),
        }
    }

    fn slice(&self, a: usize, b: usize) -> String {
        string(&self.src[a.min(self.src.len())..b.min(self.src.len())])
    }

    /// The source text of `r` as a message shows it: its first line, at most 24 code units.
    fn shown(&self, r: (usize, usize)) -> String {
        let full = self.slice(r.0, r.1);
        let text = js_trim(&full);
        let line = text.split(['\n', '\r']).next().unwrap_or("");
        let units: Vec<u16> = line.encode_utf16().collect();
        if units.len() > 24 || line != text {
            format!("`{}…`", string(&units[..units.len().min(24)]))
        } else {
            format!("`{line}`")
        }
    }

    // ---- errors and recovery ----------------------------------------------------------------

    fn push(&mut self, code: &str, message: String, severity: Severity, range: (usize, usize)) {
        self.diags.push(Diag {
            code: code.to_owned(),
            message,
            severity,
            range,
        });
    }

    fn error(&mut self, code: &str, message: String, range: (usize, usize)) {
        self.push(code, message, Severity::Error, range);
    }

    fn warning(&mut self, code: &str, message: String, range: (usize, usize)) {
        self.push(code, message, Severity::Warning, range);
    }

    /// How an error message names the current token.
    fn found(&self) -> String {
        if self.at_end() {
            return "the end of the text".into();
        }
        if self.kind() == kind::NEWLINE {
            return "a line break".into();
        }
        self.shown(self.range())
    }

    /// Reports what was found where `names` were expected, then stops the statement.
    fn fail<T>(&mut self, names: &[&str], hint: Option<&str>) -> Rule<T> {
        if self.kind() == kind::ERROR {
            self.bad_characters();
            return Err(Stop);
        }
        let mut message = format!("Expected {}, got {}.", format_expected(names), self.found());
        if let Some(hint) = hint {
            message.pop();
            message.push_str(&format!("; {hint}."));
        }
        let range = self.range();
        self.error("UNEXPECTED", message, range);
        Err(Stop)
    }

    /// Why the current token cannot start a statement, where a likely cause shows: `prev` is
    /// the statement right before it on the same line.
    fn explain(&self, prev: Option<Node>) -> Option<&'static str> {
        let k = self.kind();
        if k == t::VENN {
            return Some(ONE_HEADER);
        }
        if prev == Some(Node::Set) && (k == t::COMMA || self.is(ID_KINDS)) {
            return Some(ONE_SET);
        }
        if self.is(LABEL_KINDS) {
            return Some(if prev == Some(Node::Text) {
                NUMBER_LABEL
            } else {
                LABEL_HINT
            });
        }
        if k == t::COLON {
            return Some(SIZE_HINT);
        }
        None
    }

    /// Reports the run of characters no token rule matched from the current token: an
    /// unclosed string or label, or stray characters.
    fn bad_characters(&mut self) {
        let at = self.range();
        let mut end = at.1;
        let mut i = self.i + 1;
        while self.kind_at(i) == kind::ERROR && self.range_at(i).0 == end {
            end = self.range_at(i).1;
            i += 1;
        }
        let src = self.src;
        let text = self.slice(at.0, end);
        let line = self.line_of(at.0);
        let unit = |k: usize| src.get(k).copied().map(u32::from);
        if text.starts_with('"') {
            return self.error(
                "UNCLOSED_STRING",
                format!(
                    "Unclosed string: the `\"` at line {line} has no closing `\"`. Add `\"` after the text."
                ),
                at,
            );
        }
        if text.starts_with('[') {
            let mut k = at.0 + 1;
            while k < src.len() && !matches!(unit(k), Some(0x5d | 0x22 | 10)) {
                k += 1;
            }
            if k == at.0 + 1 && unit(k) == Some(0x5d) {
                self.error(
                    "UNEXPECTED_CHARACTER",
                    "Empty label `[]`: write its text between the brackets, or leave the label out."
                        .into(),
                    (at.0, k + 1),
                );
            } else if unit(k) == Some(0x22) {
                self.error(
                    "UNEXPECTED_CHARACTER",
                    "A label with a `\"` in it is quoted whole, as in `[\"a label\"]`, and holds no other `\"`."
                        .into(),
                    at,
                );
            } else {
                self.error(
                    "UNCLOSED_LABEL",
                    format!(
                        "Unclosed label: the `[` at line {line} has no closing `]`. Add `]` after the label."
                    ),
                    at,
                );
            }
            return;
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        let shown = if units.len() > 24 {
            format!("{}…", string(&units[..24]))
        } else {
            text.clone()
        };
        let why = explain_characters(&text);
        let message = match why {
            Some(why) => format!("Unexpected character `{shown}`; {why}."),
            None => format!("Unexpected character `{shown}`."),
        };
        self.error("UNEXPECTED_CHARACTER", message, (at.0, end));
    }

    /// Skips to the next statement after an error in the statement that started at token
    /// `from`: a statement keyword or a line break.
    fn recover(&mut self, from: usize) {
        let at = if self.i > from && self.is(BOUNDARY) {
            self.i
        } else {
            self.i + 1
        };
        self.i = skip_to(&self.t, at.min(self.t.len()), BOUNDARY);
    }

    // ---- rules ------------------------------------------------------------------------------

    /// `NEWLINE* VENN`. Without it the rest is still read, and a later `venn-beta` is taken
    /// as it.
    fn header(&mut self) {
        while self.kind() == kind::NEWLINE && !self.at_end() {
            self.i += 1;
        }
        if self.kind() == t::VENN {
            self.take_header();
        } else {
            let from = self.i;
            let _: Rule = self.fail(HEADER, Some(HEADER_HINT));
            self.recover(from);
        }
        self.header_reported = true;
    }

    fn take_header(&mut self) {
        let range = self.range();
        self.i += 1;
        self.header_seen = true;
        self.header_range = Some(range);
    }

    /// `( NEWLINE | statement )* EOF`
    fn document(&mut self) {
        let mut prev: Option<Node> = None;
        loop {
            if self.at_end() {
                return;
            }
            let k = self.kind();
            if k == kind::NEWLINE {
                prev = None;
                self.i += 1;
                continue;
            }
            if k == t::VENN && !self.header_seen {
                self.take_header();
                continue;
            }
            let before = prev;
            let from = self.i;
            let result = match k {
                t::TITLE => Ok(self.title_statement()),
                t::SET => self.set_statement(),
                t::UNION => self.union_statement(),
                t::TEXT => self.text_statement(),
                t::INDENT_TEXT => self.indented_text(),
                t::STYLE => self.style_statement(),
                _ => {
                    let hint = self.explain(before);
                    self.fail(STATEMENT, hint)
                }
            };
            prev = match result {
                Ok(node) => Some(node),
                Err(Stop) => {
                    self.recover(from);
                    None
                }
            };
        }
    }

    /// `id = IDENTIFIER | STRING`
    fn ident(&mut self, names: &[&str], hint: Option<&str>) -> Rule<Name> {
        if !self.is(ID_KINDS) {
            return self.fail(names, hint);
        }
        let n = self.name_at(self.i);
        self.i += 1;
        Ok(n)
    }

    /// `ids = id ( "," id )*`
    fn ids(&mut self, names: &[&str], hint: Option<&str>) -> Rule<Vec<Name>> {
        let mut out = vec![self.ident(names, hint)?];
        while self.kind() == t::COMMA {
            self.i += 1;
            out.push(self.ident(names, hint)?);
        }
        Ok(out)
    }

    /// `[ label ]`: the label as v12's DB kept it (an empty one is none), and where it ends.
    fn label(&mut self, end: usize) -> (Option<String>, usize, bool) {
        if !self.is(LABEL_KINDS) {
            return (None, end, false);
        }
        let raw = self.raw();
        let (from, at) = self.range();
        self.i += 1;
        if raw.is_empty() {
            (None, at, false)
        } else {
            // `["`…`"]`: a markdown string (#1368), its quotes inside the brackets.
            let quoted = self.src.get(from + 1..at.saturating_sub(1)).unwrap_or(&[]);
            (Some(normalize_text(&raw)), at, is_markdown_image(quoted))
        }
    }

    /// Whether the id at `name` was written as a markdown string (`"`…`"`, #1368): its quotes
    /// are gone from the model, and without them an id in backticks would be drawn as written.
    fn markdown_id(&self, name: &Name) -> bool {
        is_markdown_image(self.src.get(name.range.0..name.range.1).unwrap_or(&[]))
    }

    /// `[ label ] [ ":" NUMERIC ]` after the ids ending at `end`.
    fn tail(&mut self, end: usize) -> Rule<Tail> {
        let (label, end, markdown) = self.label(end);
        let mut tail = Tail {
            label,
            markdown,
            size: None,
            end,
        };
        if self.kind() != t::COLON {
            return Ok(tail);
        }
        self.i += 1;
        if self.kind() != t::NUMERIC {
            return self.fail(SIZE, Some(SIZE_FORM));
        }
        tail.size = Some(jsnum::parse_float(&self.raw()));
        tail.end = self.range().1;
        self.i += 1;
        Ok(tail)
    }

    /// `TITLE`: v12 keeps the text after `title` and one blank (`substr(6)`).
    fn title_statement(&mut self) -> Node {
        let units: Vec<u16> = self.raw().encode_utf16().collect();
        self.i += 1;
        self.title = Some(string(&units[units.len().min(6)..]));
        self.id("title".into());
        Node::Other
    }

    /// `SET id [ label ] [ ":" NUMERIC ]`
    fn set_statement(&mut self) -> Rule<Node> {
        let start = self.range().0;
        self.i += 1;
        let name = self.ident(SET_ID, None)?;
        let tail = self.tail(name.range.1)?;
        let range = (start, tail.end);
        let ast = self.id(format!("set:{}", esc(&name.name)));
        self.known_sets.insert(name.name.clone());
        let drawn = if tail.label.is_none() {
            self.markdown_id(&name)
        } else {
            tail.markdown
        };
        self.add_subset(ast, vec![name.name], 1, (&tail, drawn), range);
        Ok(Node::Set)
    }

    /// `UNION ids [ label ] [ ":" NUMERIC ]`, then v12's two checks.
    fn union_statement(&mut self) -> Rule<Node> {
        let start = self.range().0;
        self.i += 1;
        let members = self.ids(SET_ID, None)?;
        let last = members.last().map_or(start, |m| m.range.1);
        let tail = self.tail(last)?;
        let range = (start, tail.end);
        let names: Vec<String> = members.iter().map(|m| m.name.clone()).collect();
        let sets = js_sorted(&names);
        let joined: Vec<String> = sets.iter().map(|s| esc(s)).collect();
        let ast = self.id(format!("union:{}", joined.join("+")));
        // v12 threw before it added the union: the indented text lines after it get no sets.
        self.current_sets = None;
        if members.len() < 2 {
            self.error(
                VENN_UNION_ONE_SET,
                "union requires multiple identifiers: a `union` is the overlap of two or more sets, as in `union A,B`.".into(),
                range,
            );
            return Ok(Node::Other);
        }
        let unknown: Vec<&Name> = members
            .iter()
            .filter(|m| !self.known_sets.contains(&m.name))
            .collect();
        if let Some(first) = unknown.first() {
            let names: Vec<&str> = unknown.iter().map(|m| m.name.as_str()).collect();
            let message = format!(
                "unknown set identifier: {}. A `union` names sets declared before it, as in `set {}`.",
                names.join(", "),
                id_text(&first.name)
            );
            let r = first.range;
            self.error(VENN_UNKNOWN_SET, message, r);
            return Ok(Node::Other);
        }
        let drawn = tail.markdown;
        self.add_subset(ast, sets, members.len(), (&tail, drawn), range);
        Ok(Node::Other)
    }

    /// `TEXT ids ( NUMERIC | id [ label ] )`
    fn text_statement(&mut self) -> Rule<Node> {
        let start = self.range().0;
        self.i += 1;
        let members = self.ids(SET_ID, Some(TEXT_HINT))?;
        let names: Vec<String> = members.iter().map(|m| m.name.clone()).collect();
        let sets = js_sorted(&names);
        self.text_tail(start, Some(sets), false)
    }

    /// `INDENT_TEXT "text" ( NUMERIC | id [ label ] )`: the sets of the last `set` or `union`.
    fn indented_text(&mut self) -> Rule<Node> {
        self.i += 1;
        let start = self.range().0;
        if self.kind() == t::INDENT_TEXT_KEYWORD {
            self.i += 1;
        }
        let sets = self.current_sets.clone();
        self.text_tail(start, sets, true)
    }

    fn text_tail(&mut self, start: usize, sets: Option<Vec<String>>, indented: bool) -> Rule<Node> {
        let number = self.kind() == t::NUMERIC;
        if !number && !self.is(ID_KINDS) {
            return self.fail(TEXT_ID, if indented { None } else { Some(TEXT_HINT) });
        }
        let name = self.name_at(self.i);
        self.i += 1;
        let (label, end, markdown) = if number {
            (None, name.range.1, false)
        } else {
            self.label(name.range.1)
        };
        let drawn = if label.is_none() {
            !number && self.markdown_id(&name)
        } else {
            markdown
        };
        let range = (start, end);
        let ast = self.id(format!("text:{}", esc(&name.name)));
        let Some(sets) = sets else {
            return Ok(Node::Text);
        };
        self.text_nodes.push(Placed {
            value: TextNode {
                ast,
                sets,
                id: name.name,
                label,
                markdown: drawn,
            },
            range,
            what: Some("the text node"),
            quote: Some(name.range),
        });
        self.counted(range);
        Ok(Node::Text)
    }

    /// The integrator's cap on what the chart draws (#721): one more, at `range`.
    fn counted(&mut self, range: (usize, usize)) {
        let count = self.subsets.len() + self.text_nodes.len();
        if let Some(m) = limit_breach(count, self.max_nodes, "sets, unions and text nodes") {
            self.push("NODE_LIMIT", m, Severity::Error, range);
        }
    }

    /// `STYLE ids field ( "," field )*`
    fn style_statement(&mut self) -> Rule<Node> {
        let start = self.range().0;
        self.i += 1;
        let targets = self.ids(STYLE_TARGET, None)?;
        let mut fields = vec![self.field()?];
        while self.kind() == t::COMMA {
            self.i += 1;
            fields.push(self.field()?);
        }
        let end = fields.last().map_or(start, |f| f.2);
        self.style_count += 1;
        let ast = format!("style:{}", self.style_count);
        let mut properties = Properties::default();
        for (key, value, _) in &fields {
            properties.set(key, value);
        }
        let names: Vec<String> = targets.iter().map(|m| m.name.clone()).collect();
        self.styles.push(Placed {
            value: Style {
                ast,
                targets: js_sorted(&names),
                properties,
            },
            range: (start, end),
            what: Some("the style"),
            quote: None,
        });
        Ok(Node::Other)
    }

    /// `field = IDENTIFIER ":" ( STRING | value+ )`: key, value and where the value ends.
    fn field(&mut self) -> Rule<(String, String, usize)> {
        if self.kind() != t::IDENTIFIER {
            return self.fail(STYLE_KEY, Some(STYLE_HINT));
        }
        let key = self.raw();
        self.i += 1;
        if self.kind() != t::COLON {
            return self.fail(COLON, Some(STYLE_HINT));
        }
        self.i += 1;
        if self.kind() == t::STRING {
            let value = normalize_text(&self.raw());
            let end = self.range().1;
            self.i += 1;
            return Ok((key, value, end));
        }
        if !self.is(VALUE_KINDS) {
            return self.fail(STYLE_VALUE, None);
        }
        let mut parts = Vec::new();
        let mut end = self.range().0;
        while self.is(VALUE_KINDS) {
            parts.push(self.raw());
            end = self.range().1;
            self.i += 1;
        }
        Ok((key, normalize_text(&parts.join(" ")), end))
    }

    /// v12's `addSubsetData`: sorted ids, the size or `10 / n²`, the last sets for `text`.
    fn add_subset(
        &mut self,
        ast: String,
        sets: Vec<String>,
        written: usize,
        (tail, drawn): (&Tail, bool),
        range: (usize, usize),
    ) {
        self.current_sets = Some(sets.clone());
        let n = written as f64;
        self.subsets.push(Placed {
            value: Subset {
                ast,
                sets,
                size: tail.size.unwrap_or(10.0 / (n * n)),
                label: tail.label.clone(),
                markdown: drawn,
            },
            range,
            what: None,
            quote: Some(range),
        });
        self.counted(range);
    }

    // ---- warnings ---------------------------------------------------------------------------

    /// How a message names an entry: what it is, its quoted text and its line.
    fn at<T>(&mut self, p: &Placed<T>) -> String {
        let mut shown: Vec<String> = Vec::new();
        if let Some(w) = p.what {
            shown.push(w.to_owned());
        }
        if let Some(q) = p.quote {
            shown.push(self.shown(q));
        }
        let line = self.line_of(p.range.0);
        format!("{} at line {line}", shown.join(" "))
    }

    /// The four warnings of one parse.
    fn warn(&mut self) {
        self.duplicates();
        self.sizes();
        self.unknown_targets();
        let has_errors = self.diags.iter().any(|d| d.severity == Severity::Error);
        if self.subsets.is_empty() && !has_errors {
            let range = self
                .header_range
                .unwrap_or((self.body_start, self.body_start));
            self.warning(
                VENN_EMPTY,
                "The diagram has no sets, so only its title is drawn. Add a set with `set A`."
                    .into(),
                range,
            );
        }
    }

    /// One warning naming every `set` or `union` that repeats an earlier one.
    fn duplicates(&mut self) {
        let mut seen: HashSet<&Vec<String>> = HashSet::new();
        let repeats: Vec<usize> = (0..self.subsets.len())
            .filter(|&n| !seen.insert(&self.subsets[n].value.sets))
            .collect();
        let Some(&first) = repeats.first() else {
            return;
        };
        let subsets = std::mem::take(&mut self.subsets);
        let names: Vec<String> = repeats.iter().map(|&n| self.at(&subsets[n])).collect();
        let range = subsets[first].range;
        self.subsets = subsets;
        let verb = if repeats.len() == 1 {
            "repeats an earlier one"
        } else {
            "repeat earlier ones"
        };
        self.warning(
            VENN_DUPLICATE,
            format!(
                "A set or overlap is declared more than once: {} {verb}. Each copy is drawn, and the last size counts; declare each once.",
                list_of(&names)
            ),
            range,
        );
    }

    /// One warning naming every size laid out as 0 though not written so.
    fn sizes(&mut self) {
        let bad: Vec<usize> = (0..self.subsets.len())
            .filter(|&n| invalid_size(self.subsets[n].value.size))
            .collect();
        let Some(&first) = bad.first() else {
            return;
        };
        let huge = bad.iter().any(|&n| self.subsets[n].value.size > 0.0);
        let subsets = std::mem::take(&mut self.subsets);
        let names: Vec<String> = bad.iter().map(|&n| self.at(&subsets[n])).collect();
        let range = subsets[first].range;
        self.subsets = subsets;
        let (what, use_) = if huge {
            (
                "A size below 0, or too large to lay out,",
                "Use a size of 0 or more, with at most 154 digits.",
            )
        } else {
            ("A size below 0", "Use a size of 0 or more.")
        };
        self.warning(
            VENN_INVALID_SIZE,
            format!("{what} is laid out as 0: {}. {use_}", list_of(&names)),
            range,
        );
    }

    /// One warning naming every text node and style whose sets are not drawn.
    fn unknown_targets(&mut self) {
        let declared: HashSet<&Vec<String>> = self.subsets.iter().map(|p| &p.value.sets).collect();
        let pairs = PairwiseRule::new(self.subsets.iter().map(|p| &p.value.sets[..]).collect());
        let drawn = |ids: &Vec<String>| {
            declared.contains(ids) || (ids.len() == 2 && pairs.covers(&ids[0], &ids[1]))
        };
        let text_ids: HashSet<&str> = self
            .text_nodes
            .iter()
            .map(|t| t.value.id.as_str())
            .collect();
        // (start, is a style, index)
        let mut named: Vec<(usize, bool, usize)> = Vec::new();
        for (n, p) in self.text_nodes.iter().enumerate() {
            if !drawn(&p.value.sets) {
                named.push((p.range.0, false, n));
            }
        }
        for (n, s) in self.styles.iter().enumerate() {
            let targets = &s.value.targets;
            let one = if targets.len() == 1 {
                Some(targets[0].as_str())
            } else {
                None
            };
            if !drawn(targets) && !one.is_some_and(|o| text_ids.contains(o)) {
                named.push((s.range.0, true, n));
            }
        }
        named.sort_by_key(|&(start, _, _)| start);
        let Some(&(_, style, n)) = named.first() else {
            return;
        };
        let range = if style {
            self.styles[n].range
        } else {
            self.text_nodes[n].range
        };
        let texts = std::mem::take(&mut self.text_nodes);
        let styles = std::mem::take(&mut self.styles);
        let names: Vec<String> = named
            .iter()
            .map(|&(_, style, n)| {
                if style {
                    self.at(&styles[n])
                } else {
                    self.at(&texts[n])
                }
            })
            .collect();
        self.text_nodes = texts;
        self.styles = styles;
        let verb = if named.len() == 1 { "names" } else { "name" };
        self.warning(
            VENN_UNKNOWN_TARGET,
            format!(
                "Not drawn: {} {verb} no declared set, overlap or text node. Declare it with `set` or `union`.",
                list_of(&names)
            ),
            range,
        );
    }
}

/// Why stray characters are not venn, where a likely cause shows.
fn explain_characters(text: &str) -> Option<&'static str> {
    if text == ";" {
        return Some("`;` is not venn syntax: a statement ends at the line end");
    }
    if text.chars().next().is_some_and(|c| c as u32 > 0x7f) {
        return Some(QUOTE_HINT);
    }
    if text.starts_with('.') {
        return Some("a number has digits after its `.`, as in `1.5`");
    }
    if text.starts_with('{') || text.starts_with('(') {
        return Some("a venn statement takes no brackets but a `[label]`");
    }
    None
}

/// Whether a token's text is a quoted markdown string: `/^(["'])`[^`]*`\1$/` (#1368).
fn is_markdown_image(units: &[u16]) -> bool {
    let n = units.len();
    if n < 4 {
        return false;
    }
    let (q, tick) = (units[0], u16::from(b'`'));
    (q == u16::from(b'"') || q == u16::from(b'\''))
        && units[n - 1] == q
        && units[1] == tick
        && units[n - 2] == tick
        && !units[2..n - 2].contains(&tick)
}
