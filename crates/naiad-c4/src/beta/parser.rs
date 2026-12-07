// Ported from @mermaid-js/diagram-c4 13.0.0-beta.5, `src/beta/parser.ts`, `src/beta/probe.ts`
// (the lists the parser names in its messages), `src/beta/detect.ts` and
// `src/parser/mention-ids.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The c4-beta parser: recursive descent over the lexer's tokens, producing the AST the model
//! is built from. The grammar:
//!
//! ```text
//! diagram:   NEWLINE* "c4-beta" kind? (NEWLINE statement?)*
//! element:   elemKind id STRING (STRING STRING?)? ("instances" STRING)? TAG* body?
//! relation:  (STEP ":")? id arrow id (":" STRING STRING?)? TAG*
//! ```
//!
//! It does not stop at the first error: it reports it, skips to the next line break and
//! carries on. A failed line that ends in `{` still opens its body, so the `}` that closes it
//! is no second error. Bodies nest on a stack of frames, never on the call stack.
//!
//! Not ported: symbols, statement spans and the completion probe of upstream's language
//! services.

use std::collections::HashMap;

use naiad_core::layout::types::Dir;
use naiad_core::limits::{Limits, limit_breach};
use naiad_core::parser_kit::{
    KindSet, LineIndex, TokenStream, Utf16, cu, is_space, kind, significant_tokens, skip_to, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, preprocess};
use naiad_core::{Diagnostic, Severity};

use super::build::build_model;
use super::lexer::{self as t, lex};
use super::model::C4BetaModel;

/// Whether `src` is a c4-beta diagram: `c4-beta`, not followed by a word character or a
/// hyphen, where the diagram starts.
pub fn detect_beta(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..]
        .strip_prefix("c4-beta")
        .is_some_and(|rest| {
            !rest
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
}

/// A diagnostic in UTF-16 offsets, before the parse converts it.
#[derive(Debug, Clone)]
pub(super) struct Diag {
    pub code: &'static str,
    pub message: String,
    pub severity: Severity,
    pub start: usize,
    pub end: usize,
}

/// The diagnostics of one parse, in UTF-16 offsets.
#[derive(Debug, Default)]
pub(super) struct Diags(pub Vec<Diag>);

impl Diags {
    pub fn error(&mut self, code: &'static str, message: String, range: (usize, usize)) {
        self.0.push(Diag {
            code,
            message,
            severity: Severity::Error,
            start: range.0,
            end: range.1,
        });
    }

    pub fn warning(&mut self, code: &'static str, message: String, range: (usize, usize)) {
        self.0.push(Diag {
            code,
            message,
            severity: Severity::Warning,
            start: range.0,
            end: range.1,
        });
    }
}

/// An element statement.
#[derive(Debug, Clone)]
pub(super) struct ElementNode {
    pub ast: String,
    pub range: (usize, usize),
    pub kind: &'static str,
    pub name: String,
    pub id_range: (usize, usize),
    pub label: String,
    pub description: Option<String>,
    pub technology: Option<String>,
    pub instances: Option<String>,
    pub tags: Vec<String>,
    /// The fields written as quoted markdown strings (spec #1368), in order.
    pub markdown: Vec<&'static str>,
    /// Indexes into the parse's elements.
    pub children: Vec<usize>,
}

/// A relation statement.
#[derive(Debug, Clone)]
pub(super) struct RelationNode {
    pub ast: String,
    pub range: (usize, usize),
    pub from: String,
    pub from_range: (usize, usize),
    pub to: String,
    pub to_range: (usize, usize),
    pub start: bool,
    pub end: bool,
    pub description: Option<String>,
    pub technology: Option<String>,
    pub step: Option<f64>,
    pub tags: Vec<String>,
    /// The fields written as quoted markdown strings (spec #1368), in order.
    pub markdown: Vec<&'static str>,
}

/// One style entry.
#[derive(Debug, Clone)]
pub(super) struct Entry {
    pub key: String,
    pub value: String,
    pub range: (usize, usize),
}

/// A top-level statement, in source order.
#[derive(Debug, Clone)]
pub(super) enum Statement {
    Header(Option<&'static str>),
    /// An index into the parse's elements.
    Element(usize),
    Relation(RelationNode),
    Title(String),
    AccTitle(String),
    AccDescr(String),
    Direction(Dir),
    Legend(bool),
    Style {
        ast: String,
        start: usize,
        target: String,
        entries: Vec<Entry>,
    },
}

/// A `style` line the parser dropped for a value it cannot read.
#[derive(Debug, Clone)]
pub(super) struct Place {
    pub range: (usize, usize),
    pub what: String,
}

/// Where the statements of a frame go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum List {
    Top,
    Of(usize),
}

#[derive(Debug, Clone, Copy)]
struct Frame {
    list: List,
    node: Option<usize>,
}

/// Why a rule stopped: an error (the line is skipped, its lexer errors reported) or a dropped
/// `style` line (skipped quietly).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    Stop,
    Drop,
}

type Rule<T = ()> = Result<T, Stop>;

const ARROWS: KindSet = KindSet::of(&[
    t::ARROW_RIGHT,
    t::ARROW_LEFT,
    t::ARROW_BOTH,
    t::ARROW_UNDIRECTED,
]);
const ARROW_LIST: [u16; 4] = [
    t::ARROW_RIGHT,
    t::ARROW_LEFT,
    t::ARROW_BOTH,
    t::ARROW_UNDIRECTED,
];
/// The statement words, which are never ids.
const RESERVED: KindSet = KindSet::of(&[
    t::TITLE,
    t::ACC_TITLE,
    t::ACC_DESCR,
    t::DIRECTION,
    t::LEGEND,
    t::STYLE,
]);
const BOUNDARY: KindSet = KindSet::of(&[kind::NEWLINE, kind::EOF]);

/// Human names for what the parser expects.
const EXPECTED: &[(&str, &[u16])] = &[
    ("`c4-beta`", &[t::HEADER]),
    (
        "an element such as `person`",
        &[t::PERSON, t::SOFTWARE_SYSTEM],
    ),
    ("an id", &[t::ID]),
    ("a name in quotes, as in `\"Payments\"`", &[t::STRING]),
    ("an arrow such as `-->`", &ARROW_LIST),
    ("`:` and a label", &[t::COLON]),
    ("`:` after a step number", &[t::STEP]),
    ("a direction such as `LR`", &[t::TB, t::BT, t::LR, t::RL]),
    ("`on` or `off`", &[t::ON, t::OFF]),
    (
        "`title`, `direction`, `legend` or `style`",
        &[t::TITLE, t::DIRECTION, t::LEGEND, t::STYLE],
    ),
    ("`}`", &[t::RBRACE]),
    ("a line break", &[kind::NEWLINE]),
    ("the end of the text", &[kind::EOF]),
];

const STATEMENT_START: [u16; 8] = [
    t::PERSON,
    t::TITLE,
    t::DIRECTION,
    t::LEGEND,
    t::STYLE,
    t::ID,
    t::STEP,
    kind::EOF,
];
const IN_BODY: [u16; 2] = [t::PERSON, t::RBRACE];
const ELEMENT_SHAPE: &str =
    "an element is `kind id \"name\" \"description\" \"technology\" instances \"n\" :::tag`";
const ONE_PER_LINE: &str = "put each statement on a line of its own";
/// How much of an unreadable style value a warning quotes.
const QUOTED_VALUE: usize = 24;

/// The human names of `kinds`, deduplicated, in table order, at most five.
fn expected_names(kinds: &[u16]) -> Vec<&'static str> {
    let mut hit: Vec<usize> = Vec::new();
    for &k in kinds {
        if let Some(g) = EXPECTED.iter().position(|(_, ks)| ks.contains(&k))
            && !hit.contains(&g)
        {
            hit.push(g);
        }
    }
    hit.sort_unstable();
    hit.into_iter().take(5).map(|g| EXPECTED[g].0).collect()
}

/// `a`, `a or b`, `a, b or c`.
fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

fn kind_name(k: u16) -> Option<&'static str> {
    Some(match k {
        t::CONTEXT => "context",
        t::CONTAINER => "container",
        t::COMPONENT => "component",
        t::DYNAMIC => "dynamic",
        t::DEPLOYMENT => "deployment",
        _ => return None,
    })
}

fn element_name(k: u16) -> &'static str {
    match k {
        t::SOFTWARE_SYSTEM => "softwareSystem",
        t::CONTAINER => "container",
        t::COMPONENT => "component",
        t::GROUP => "group",
        t::DEPLOYMENT_NODE => "deploymentNode",
        t::INFRASTRUCTURE_NODE => "infrastructureNode",
        _ => "person",
    }
}

fn direction_of(k: u16) -> Option<Dir> {
    Some(match k {
        t::TB => Dir::TB,
        t::BT => Dir::BT,
        t::LR => Dir::LR,
        t::RL => Dir::RL,
        _ => return None,
    })
}

/// JavaScript's `trim` on code units.
fn trim_units(s: &[u16]) -> &[u16] {
    let a = s
        .iter()
        .position(|&c| !is_space(u32::from(c)))
        .unwrap_or(s.len());
    let b = s
        .iter()
        .rposition(|&c| !is_space(u32::from(c)))
        .map_or(a, |k| k + 1);
    &s[a..b.max(a)]
}

/// `text` cut to `n` code units and `…` when longer.
fn quoted_cut(text: &[u16], n: usize) -> String {
    if text.len() > n {
        format!("{}…", string(&text[..n]))
    } else {
        string(text)
    }
}

/// The parse of one source, before its model is built.
pub(super) struct Parsed {
    pub statements: Vec<Statement>,
    pub elements: Vec<ElementNode>,
    pub unreadable: Vec<Place>,
}

struct Parser<'a> {
    src: &'a [u16],
    t: TokenStream,
    i: usize,
    diags: Diags,
    lines: LineIndex,
    statements: Vec<Statement>,
    elements: Vec<ElementNode>,
    /// The bodies being read, innermost last.
    open: Vec<Frame>,
    ids: HashMap<String, usize>,
    depths: Vec<(usize, (usize, usize))>,
    element_count: usize,
    relation_count: usize,
    style_count: usize,
    unreadable: Vec<Place>,
    limits: Limits,
}

/// Parses a c4-beta diagram under the default limits. Never fails: problems are error
/// diagnostics.
pub fn parse_beta(src: &str, pre: Option<&Preprocessed>) -> (C4BetaModel, Vec<Diagnostic>) {
    parse_beta_with_limits(src, pre, &Limits::default())
}

/// [`parse_beta`] under a render's limits: `maxNodes` caps the elements, `maxEdges` the
/// relations and `maxDepth` the nesting of bodies (#721).
pub fn parse_beta_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &Limits,
) -> (C4BetaModel, Vec<Diagnostic>) {
    let owned;
    let mut pre_diags = Vec::new();
    let pre = match pre {
        Some(p) => p,
        None => {
            owned = preprocess(src);
            pre_diags.extend(owned.diagnostics.iter().cloned());
            &owned
        }
    };
    let utf = Utf16::new(src);
    let units = &utf.units;
    let body = utf.unit(pre.body_start);
    let directives: Vec<(usize, usize)> = pre
        .directives
        .iter()
        .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
        .collect();
    let full = lex(units, body, &directives);
    let mut p = Parser {
        src: units,
        t: significant_tokens(full, t::TRIVIA),
        i: 0,
        diags: Diags::default(),
        lines: LineIndex::new(units),
        statements: Vec::new(),
        elements: Vec::new(),
        open: Vec::new(),
        ids: HashMap::new(),
        depths: Vec::new(),
        element_count: 0,
        relation_count: 0,
        style_count: 0,
        unreadable: Vec::new(),
        limits: *limits,
    };
    p.statement(Parser::header);
    p.document();
    p.unclosed();
    if let Some(&(depth, range)) = p
        .depths
        .iter()
        .find(|(d, _)| *d as f64 > p.limits.max_depth)
    {
        let message = naiad_core::limits::depth_breach(depth, p.limits.max_depth);
        p.diags.error("DEPTH_LIMIT", message, range);
    }
    let lines = p.lines.clone();
    let parsed = Parsed {
        statements: std::mem::take(&mut p.statements),
        elements: std::mem::take(&mut p.elements),
        unreadable: std::mem::take(&mut p.unreadable),
    };
    let mut diags = std::mem::take(&mut p.diags);
    let mut model = build_model(&parsed, &mut diags, &|at| lines.line(at) + 1);
    // In source order: the semantic checks run after the parse (a stable sort).
    let mut all: Vec<Diagnostic> = pre_diags;
    let mut converted: Vec<(usize, Diagnostic)> = diags
        .0
        .into_iter()
        .map(|d| {
            (
                d.start,
                Diagnostic {
                    code: d.code.into(),
                    message: d.message,
                    severity: d.severity,
                    range: utf.range(d.start, d.end),
                },
            )
        })
        .collect();
    converted.sort_by_key(|(s, _)| *s);
    let converted: Vec<Diagnostic> = converted.into_iter().map(|(_, d)| d).collect();
    model.warnings = converted
        .iter()
        .filter(|d| d.severity == Severity::Warning)
        .cloned()
        .collect();
    all.extend(converted);
    (model, all)
}

impl Parser<'_> {
    // ---- tokens -----------------------------------------------------------------------

    fn kind_at(&self, j: usize) -> u16 {
        self.t.kind.get(j).copied().unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.i)
    }

    fn range_at(&self, j: usize) -> (usize, usize) {
        (
            self.t.start.get(j).map_or(0, |&s| s as usize),
            self.t.end.get(j).map_or(0, |&s| s as usize),
        )
    }

    fn range(&self) -> (usize, usize) {
        self.range_at(self.i)
    }

    fn raw_units(&self, j: usize) -> &[u16] {
        let (s, e) = self.range_at(j);
        let n = self.src.len();
        &self.src[s.min(n)..e.min(n)]
    }

    fn raw(&self, j: usize) -> String {
        string(self.raw_units(j))
    }

    fn line_of(&self, at: usize) -> usize {
        self.lines.line(at) + 1
    }

    fn next_id(&mut self, base: String) -> String {
        let n = self.ids.entry(base.clone()).or_default();
        *n += 1;
        if *n == 1 { base } else { format!("{base}@{n}") }
    }

    // ---- errors and recovery -----------------------------------------------------------

    fn found(&self) -> String {
        match self.kind() {
            kind::EOF => "the end of the text".into(),
            kind::NEWLINE => "a line break".into(),
            _ => format!("`{}`", quoted_cut(trim_units(self.raw_units(self.i)), 24)),
        }
    }

    /// Reports what was found where one of `want` was expected; the stop to raise.
    fn fail(&mut self, want: &[u16], hint: Option<&str>) -> Stop {
        if self.kind() == kind::ERROR {
            self.bad_characters(self.i);
            return Stop::Stop;
        }
        let names = expected_names(want);
        let why = hint.map_or(String::new(), |h| format!("; {h}"));
        let message = format!(
            "Expected {}, got {}{why}.",
            format_expected(&names),
            self.found()
        );
        let r = self.range();
        self.diags.error("UNEXPECTED", message, r);
        Stop::Stop
    }

    /// Reports `message` at the current token with `code`.
    fn reject(&mut self, code: &'static str, message: String) -> Stop {
        let r = self.range();
        self.diags.error(code, message, r);
        Stop::Stop
    }

    /// The error token `j`: an unclosed string or `accDescr {`, or stray characters.
    fn bad_characters(&mut self, j: usize) {
        let r = self.range_at(j);
        let text = self.raw(j);
        let line = self.line_of(r.0);
        let quote = text.chars().next();
        if let Some(q @ ('"' | '\'')) = quote {
            self.diags.error(
                "UNCLOSED_STRING",
                format!(
                    "Unclosed text: the `{q}` at line {line} has no closing `{q}`. Add `{q}` after the text."
                ),
                r,
            );
        } else if text.starts_with("accDescr") {
            self.diags.error(
                "UNCLOSED_ACC_DESCR",
                format!(
                    "Unclosed accessible description: the `accDescr` at line {line} needs a `:` and a line, or a `{{` and a closing `}}`."
                ),
                r,
            );
        } else if text.starts_with("accTitle") {
            self.diags.error(
                "UNEXPECTED_CHARACTER",
                "Expected `:` after `accTitle`.".into(),
                r,
            );
        } else {
            let arrow = if text.starts_with(['-', '<']) {
                "; an arrow is `-->`, `<--` or `<-->`"
            } else {
                ""
            };
            self.diags.error(
                "UNEXPECTED_CHARACTER",
                format!("Unexpected character `{text}`{arrow}."),
                r,
            );
        }
    }

    /// Skips to the next line break after an error, reporting each lexer error in the
    /// skipped text. A failed line that ends in `{` opens a body that no element owns.
    fn recover(&mut self, depth: usize) {
        let end = skip_to(&self.t, self.i, BOUNDARY);
        let mut reported = if self.kind() == kind::ERROR {
            Some(self.t.end[self.i])
        } else {
            None
        };
        for j in self.i + 1..end {
            if self.kind_at(j) != kind::ERROR {
                continue;
            }
            if Some(self.t.start[j]) != reported {
                self.bad_characters(j);
            }
            reported = Some(self.t.end[j]);
        }
        if self.open.len() == depth && end > self.i && self.kind_at(end - 1) == t::LBRACE {
            let list = self.open.last().map_or(List::Top, |f| f.list);
            self.open.push(Frame { list, node: None });
        }
        self.i = end;
    }

    /// Runs one statement rule; on failure, recovers.
    fn statement(&mut self, rule: fn(&mut Self) -> Rule) {
        let depth = self.open.len();
        match rule(self) {
            Ok(()) => {}
            Err(Stop::Drop) => self.i = skip_to(&self.t, self.i, BOUNDARY),
            Err(Stop::Stop) => self.recover(depth),
        }
    }

    // ---- rules --------------------------------------------------------------------------

    fn expect(&mut self, k: u16, hint: Option<&str>) -> Rule<usize> {
        if self.kind() != k {
            return Err(self.fail(&[k], hint));
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    /// An id: any word but the six that open a statement.
    fn id_token(&mut self) -> Rule<usize> {
        let k = self.kind();
        if t::ID_KINDS.has(k) {
            self.i += 1;
            return Ok(self.i - 1);
        }
        let word = if RESERVED.has(k) {
            let raw = self.raw(self.i);
            let first = raw
                .split(|c: char| is_space(c as u32) || c == ':')
                .next()
                .unwrap_or("")
                .to_owned();
            Some(format!(
                "`{first}` starts a statement, so it cannot be an id"
            ))
        } else {
            None
        };
        Err(self.fail(&[t::ID], word.as_deref()))
    }

    /// The end of a statement: a line break or the end of the text.
    fn eol(&mut self, hint: &str) -> Rule {
        let k = self.kind();
        if k == kind::EOF {
            return Ok(());
        }
        if k != kind::NEWLINE {
            return Err(self.fail(&[kind::NEWLINE, kind::EOF], Some(hint)));
        }
        self.i += 1;
        Ok(())
    }

    /// The text inside the quotes of a string token, `\` escapes resolved: `\n` is a line
    /// break (#1368: a written `\n` breaks every label), any other character stands for itself.
    fn unquote(&self, j: usize) -> String {
        let raw = self.raw_units(j);
        let inner = if raw.len() >= 2 {
            &raw[1..raw.len() - 1]
        } else {
            &[]
        };
        let mut out = Vec::with_capacity(inner.len());
        let mut k = 0;
        while k < inner.len() {
            let c = inner[k];
            if c == u16::from(b'\\')
                && k + 1 < inner.len()
                && !naiad_core::parser_kit::is_line_end(u32::from(inner[k + 1]))
            {
                out.push(if inner[k + 1] == u16::from(b'n') {
                    u16::from(b'\n')
                } else {
                    inner[k + 1]
                });
                k += 2;
            } else {
                out.push(c);
                k += 1;
            }
        }
        string(&out)
    }

    fn quoted(&mut self, hint: &str) -> Rule<String> {
        let j = self.expect(t::STRING, Some(hint))?;
        Ok(self.unquote(j))
    }

    fn place(&mut self, statement: Statement) {
        match self.open.last().map(|f| f.list) {
            Some(List::Of(e)) => {
                if let Statement::Element(k) = statement {
                    self.elements[e].children.push(k);
                }
            }
            _ => self.statements.push(statement),
        }
    }

    /// `NEWLINE* "c4-beta" kind?`
    fn header(&mut self) -> Rule {
        while self.kind() == kind::NEWLINE {
            self.i += 1;
        }
        if self.kind() != t::HEADER {
            return Err(self.fail(&[t::HEADER], None));
        }
        self.i += 1;
        let word = self.kind();
        let kind = kind_name(word);
        if !t::DIAGRAM_KINDS.has(word) && t::ID_KINDS.has(word) {
            let raw = self.raw(self.i);
            return Err(self.reject(
                "C4BETA_UNKNOWN_DIAGRAM_KIND",
                format!(
                    "Unknown diagram kind `{raw}`: use `context`, `container`, `component`, `dynamic` or `deployment`."
                ),
            ));
        }
        if kind.is_some() {
            self.i += 1;
        }
        self.statements.push(Statement::Header(kind));
        self.eol(ONE_PER_LINE)
    }

    /// `(statement? NEWLINE)* EOF`
    fn document(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF {
                return;
            }
            if k == kind::NEWLINE {
                self.i += 1;
            } else if self.open.is_empty() {
                self.statement(Parser::top);
            } else {
                self.statement(Parser::in_body);
            }
        }
    }

    /// The statement at the top level.
    fn top(&mut self) -> Rule {
        let k = self.kind();
        if (t::ID_KINDS.has(k) && ARROWS.has(self.kind_at(self.i + 1))) || k == t::STEP {
            self.relation()
        } else if t::ELEMENT_KINDS.has(k) {
            self.element()
        } else if matches!(k, t::TITLE | t::ACC_TITLE | t::ACC_DESCR) {
            self.text(k)
        } else {
            self.top_other(k)
        }
    }

    fn top_other(&mut self, k: u16) -> Rule {
        match k {
            t::DIRECTION => self.direction(),
            t::LEGEND => self.legend(),
            t::STYLE => self.style(),
            t::RBRACE => Err(self.fail(&[], Some("no `{` is open to close"))),
            t::LBRACE => Err(self.fail(
                &STATEMENT_START,
                Some("a body starts with `{` at the end of its element line"),
            )),
            _ if t::ID_KINDS.has(k) && t::ID_KINDS.has(self.kind_at(self.i + 1)) => {
                let raw = self.raw(self.i);
                Err(self.reject(
                    "C4BETA_UNKNOWN_ELEMENT_KIND",
                    format!(
                        "Unknown element kind `{raw}`: use `person`, `softwareSystem`, `container`, `component`, `group`, `deploymentNode` or `infrastructureNode`."
                    ),
                ))
            }
            _ if t::ID_KINDS.has(k) => {
                self.i += 1;
                Err(self.fail(&ARROW_LIST, Some("a relation is `a --> b`")))
            }
            _ => Err(self.fail(&STATEMENT_START, None)),
        }
    }

    /// The statement inside a body: an element, or the `}` that ends it.
    fn in_body(&mut self) -> Rule {
        let k = self.kind();
        if k == t::RBRACE {
            self.close()
        } else if t::ELEMENT_KINDS.has(k) && !ARROWS.has(self.kind_at(self.i + 1)) {
            self.element()
        } else {
            Err(self.fail(
                &IN_BODY,
                Some("a body holds elements only; relations, styles and the rest go outside"),
            ))
        }
    }

    /// `}` ends the innermost body.
    fn close(&mut self) -> Rule {
        let frame = self.open.pop();
        if let Some(Frame { node: Some(e), .. }) = frame {
            self.elements[e].range.1 = self.range().1;
        }
        self.i += 1;
        self.eol("put the `}` on a line of its own, with nothing after it")
    }

    fn unclosed(&mut self) {
        let open = std::mem::take(&mut self.open);
        for f in open {
            let Some(e) = f.node else { continue };
            let node = &self.elements[e];
            let message = format!(
                "Unclosed body: the `{{` of `{}` at line {} has no closing `}}`.",
                node.name,
                self.line_of(node.range.0)
            );
            let r = node.id_range;
            self.diags.error("UNCLOSED_BLOCK", message, r);
        }
    }

    /// `elemKind id STRING (STRING STRING?)? ("instances" STRING)? TAG* body?`
    fn element(&mut self) -> Rule {
        let kind = element_name(self.kind());
        let first = self.range();
        self.i += 1;
        let id_at = self.id_token()?;
        let name = self.raw(id_at);
        let label = self.quoted(&format!(
            "an element has a name in quotes, as in `{kind} {name} \"Name\"`"
        ))?;
        let ast = self.next_id(format!("element:{name}"));
        let mut node = ElementNode {
            ast,
            range: first,
            kind,
            name,
            id_range: self.range_at(id_at),
            label,
            description: None,
            technology: None,
            instances: None,
            tags: Vec::new(),
            markdown: Vec::new(),
            children: Vec::new(),
        };
        marked(&mut node.markdown, "label", &node.label);
        self.fields(&mut node)?;
        node.range.1 = self.range_at(self.i - 1).1;
        let e = self.elements.len();
        self.elements.push(node);
        self.counted(e);
        self.body(e)
    }

    /// `(STRING STRING?)? ("instances" STRING)? TAG*` after an element's name.
    fn fields(&mut self, node: &mut ElementNode) -> Rule {
        if self.kind() == t::STRING {
            let v = self.unquote(self.i);
            marked(&mut node.markdown, "description", &v);
            node.description = Some(v);
            self.i += 1;
        }
        if node.description.is_some() && self.kind() == t::STRING {
            let v = self.unquote(self.i);
            marked(&mut node.markdown, "technology", &v);
            node.technology = Some(v);
            self.i += 1;
        }
        if self.kind() == t::INSTANCES {
            self.i += 1;
            let v = self.quoted("`instances` takes a number in quotes, as in `instances \"3\"`")?;
            marked(&mut node.markdown, "instances", &v);
            node.instances = Some(v);
        }
        while self.kind() == t::TAG {
            let raw = self.raw_units(self.i);
            node.tags.push(string(&raw[3.min(raw.len())..]));
            self.i += 1;
        }
        Ok(())
    }

    fn counted(&mut self, e: usize) {
        self.place(Statement::Element(e));
        self.element_count += 1;
        let range = self.elements[e].range;
        if let Some(m) = limit_breach(self.element_count, self.limits.max_nodes, "elements") {
            self.diags.error("NODE_LIMIT", m, range);
        }
        if !self.open.is_empty() {
            let r = self.elements[e].id_range;
            self.depths.push((self.open.len(), r));
        }
    }

    /// The `{` of an element, then its line break, or `}` at once; else the end of the line.
    fn body(&mut self, e: usize) -> Rule {
        if self.kind() != t::LBRACE {
            return self.eol(ELEMENT_SHAPE);
        }
        self.i += 1;
        if self.kind() == t::RBRACE {
            self.elements[e].range.1 = self.range().1;
            self.i += 1;
            return self.eol(ONE_PER_LINE);
        }
        if self.kind() != kind::EOF {
            self.expect(kind::NEWLINE, Some("start the body on the next line"))?;
        }
        self.open.push(Frame {
            list: List::Of(e),
            node: Some(e),
        });
        Ok(())
    }

    /// `(STEP ":")? id arrow id (":" STRING STRING?)? TAG*`
    fn relation(&mut self) -> Rule {
        let first = self.range();
        let mut step = None;
        if self.kind() == t::STEP {
            let digits = self.raw(self.i);
            step = Some(digits.parse::<f64>().unwrap_or(f64::NAN));
            self.i += 1;
            self.expect(t::COLON, None)?;
        }
        let left = self.id_token()?;
        let arrow = self.kind();
        if !ARROWS.has(arrow) {
            return Err(self.fail(&ARROW_LIST, Some("a relation is `a --> b`")));
        }
        self.i += 1;
        let right = self.id_token()?;
        let (from, to) = if arrow == t::ARROW_LEFT {
            (right, left)
        } else {
            (left, right)
        };
        let (from_name, to_name) = (self.raw(from), self.raw(to));
        let ast = self.next_id(format!("rel:{from_name}->{to_name}"));
        let mut node = RelationNode {
            ast,
            range: first,
            from: from_name,
            from_range: self.range_at(from),
            to: to_name,
            to_range: self.range_at(to),
            start: arrow == t::ARROW_BOTH,
            end: arrow != t::ARROW_UNDIRECTED,
            description: None,
            technology: None,
            step,
            tags: Vec::new(),
            markdown: Vec::new(),
        };
        self.labels(&mut node)?;
        node.range.1 = self.range_at(self.i - 1).1;
        let range = node.range;
        self.place(Statement::Relation(node));
        self.relation_count += 1;
        if let Some(m) = limit_breach(self.relation_count, self.limits.max_edges, "relations") {
            self.diags.error("EDGE_LIMIT", m, range);
        }
        self.eol(ONE_PER_LINE)
    }

    /// `(":" STRING STRING?)? TAG*`
    fn labels(&mut self, node: &mut RelationNode) -> Rule {
        if self.kind() == t::COLON {
            self.i += 1;
            let v = self.quoted("a relation label is quoted, as in `a --> b : \"Uses\"`")?;
            marked(&mut node.markdown, "description", &v);
            node.description = Some(v);
            if self.kind() == t::STRING {
                let v = self.unquote(self.i);
                marked(&mut node.markdown, "technology", &v);
                node.technology = Some(v);
                self.i += 1;
            }
        }
        while self.kind() == t::TAG {
            let raw = self.raw_units(self.i);
            node.tags.push(string(&raw[3.min(raw.len())..]));
            self.i += 1;
        }
        Ok(())
    }

    /// `title …`, `accTitle: …` and `accDescr …`: the value is what follows the keyword.
    fn text(&mut self, k: u16) -> Rule {
        let raw = self.raw(self.i);
        self.i += 1;
        self.statements.push(match k {
            t::TITLE => Statement::Title(text_value(k, &raw)),
            t::ACC_TITLE => Statement::AccTitle(text_value(k, &raw)),
            _ => Statement::AccDescr(text_value(k, &raw)),
        });
        self.eol(ONE_PER_LINE)
    }

    fn direction(&mut self) -> Rule {
        self.i += 1;
        let Some(direction) = direction_of(self.kind()) else {
            return Err(self.fail(&[t::TB], Some("write `direction TB`, `BT`, `LR` or `RL`")));
        };
        self.i += 1;
        self.statements.push(Statement::Direction(direction));
        self.eol(ONE_PER_LINE)
    }

    fn legend(&mut self) -> Rule {
        self.i += 1;
        let k = self.kind();
        if k != t::ON && k != t::OFF {
            return Err(self.fail(&[t::ON], Some("write `legend on` or `legend off`")));
        }
        self.i += 1;
        self.statements.push(Statement::Legend(k == t::ON));
        self.eol(ONE_PER_LINE)
    }

    /// `style id entry ("," entry)*`
    fn style(&mut self) -> Rule {
        let start = self.range().0;
        self.i += 1;
        let target_at = self.id_token()?;
        let target = self.raw(target_at);
        let mut entries = vec![self.entry()?];
        while self.kind() == t::COMMA {
            self.i += 1;
            entries.push(self.entry()?);
        }
        self.style_count += 1;
        self.statements.push(Statement::Style {
            ast: format!("style:{}", self.style_count),
            start,
            target,
            entries,
        });
        self.eol(ONE_PER_LINE)
    }

    /// `id ":" (HEX | COLOR_FUNCTION | id)`
    fn entry(&mut self) -> Rule<Entry> {
        let key = self.id_token()?;
        self.expect(
            t::COLON,
            Some("a style entry is `key:value`, as in `fill:#1f2937`"),
        )?;
        let k = self.kind();
        if self.unreadable_value() {
            return Err(self.drop_style(key));
        }
        let value = if k == t::HEX || k == t::COLOR_FUNCTION {
            self.i += 1;
            self.i - 1
        } else {
            self.id_token()?
        };
        Ok(Entry {
            key: self.raw(key),
            value: self.raw(value),
            range: (self.range_at(key).0, self.range_at(value).1),
        })
    }

    /// A style value the lexer cannot read: stray characters, or a word they follow with no
    /// blank between.
    fn unreadable_value(&self) -> bool {
        let glued =
            t::ID_KINDS.has(self.kind()) && self.t.start.get(self.i + 1) == self.t.end.get(self.i);
        self.stray_at(self.i) || (glued && self.stray_at(self.i + 1))
    }

    /// Token `j` is stray characters, not an unclosed text.
    fn stray_at(&self, j: usize) -> bool {
        let at = self.t.start.get(j).map_or(0, |&s| s as usize);
        let c = cu(self.src, at);
        self.kind_at(j) == kind::ERROR && c != u32::from(b'"') && c != u32::from(b'\'')
    }

    /// Drops the `style` line whose entry `key` has an unreadable value.
    fn drop_style(&mut self, key: usize) -> Stop {
        let start = self.range_at(key).0;
        let end = self.value_end(self.range().0);
        let text = &self.src[start..end.max(start)];
        self.unreadable.push(Place {
            range: (start, end),
            what: format!("`{}`", quoted_cut(text, QUOTED_VALUE)),
        });
        Stop::Drop
    }

    /// The end of a style value from `at`: a blank or `,` outside parentheses, `%%` or the line
    /// end.
    fn value_end(&self, at: usize) -> usize {
        let mut depth = 0i64;
        let mut i = at;
        while i < self.src.len() {
            let c = cu(self.src, i);
            if c == 10
                || c == 13
                || (c == u32::from(b'%') && cu(self.src, i + 1) == u32::from(b'%'))
            {
                break;
            }
            if c == u32::from(b'(') {
                depth += 1;
            } else if c == u32::from(b')') {
                depth -= 1;
            } else if depth <= 0 && (c == 9 || c == 32 || c == u32::from(b',')) {
                break;
            }
            i += 1;
        }
        i
    }
}

/// The text of a `title`, `accTitle:` or `accDescr` token, as the statement means it.
fn text_value(k: u16, raw: &str) -> String {
    let js_trim = naiad_core::preprocess::js_trim;
    if k == t::TITLE {
        return js_trim(&raw["title".len()..]).to_owned();
    }
    let at = raw.find([':', '{']).unwrap_or(0);
    let rest = &raw[at..];
    if !rest.starts_with('{') {
        return js_trim(&rest[1.min(rest.len())..]).to_owned();
    }
    let inner = &rest[1..rest.len().saturating_sub(1).max(1)];
    let lines: Vec<&str> = inner
        .split("\r\n")
        .flat_map(|l| l.split(['\r', '\n']))
        .map(js_trim)
        .collect();
    js_trim(&lines.join("\n")).to_owned()
}

/// Lists field `field` in a node's `markdown` when its quoted value is a markdown string
/// (`"`…`"` or `'`…`'`, spec #1368).
fn marked(markdown: &mut Vec<&'static str>, field: &'static str, value: &str) {
    if crate::model::is_markdown_string(value) {
        markdown.push(field);
    }
}
