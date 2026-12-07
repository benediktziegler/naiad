// Ported from @mermaid-js/diagram-requirement 13.0.0-alpha.1, `src/parser/parser.ts`,
// `src/parser/syntax.ts` and `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Requirement parser: recursive descent over the lexer's significant tokens, producing a
//! [`RequirementModel`] and diagnostics. The grammar is v12's `requirementDiagram.jison`,
//! ported rule for rule; statements need no separator. Two kinds the lexer adds where jison
//! returns no token: `NEWLINE_AFTER_BLANK` (a line break after blanks), which is the line break
//! where the grammar needs one and is skipped anywhere else, and `STYLE_END` (the line break
//! that ends a style statement), which is skipped inside a statement and stops recovery.
//!
//! Unlike jison the parser does not stop at the first error: it reports it, skips to the next
//! line (inside a body, to the next line of the body) and carries on. A definition whose
//! header or body fails is still added, so its `}` closes it.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use.

use naiad_core::parser_kit::{
    KindSet, LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, kind,
    significant_tokens, source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::builder::{At, MAX_STYLE_COPIES, NameIds, RequirementBuilder, Span};
use crate::lexer::lex;
use crate::model::{BoxFields, MarkdownField, RequirementModel};
use crate::tokens as t;

/// Whether `src` is a requirement diagram, as v12's detector saw it
/// (`/^\s*requirement(Diagram)?/`, case-sensitive, with no word boundary).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("requirement")
}

/// Parse limits.
#[derive(Debug, Clone, Copy)]
pub struct ParseOptions {
    /// The most style and class copies onto boxes before the render fails (`LAYOUT_LIMIT`).
    pub max_style_copies: usize,
    /// The integrator's cap on requirements and elements (`maxNodes`, 10,000).
    pub max_nodes: f64,
    /// The integrator's cap on relationships (`maxEdges`, 5,000).
    pub max_edges: f64,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            max_style_copies: MAX_STYLE_COPIES,
            max_nodes: naiad_core::limits::DEFAULT_LIMITS.max_nodes,
            max_edges: naiad_core::limits::DEFAULT_LIMITS.max_edges,
        }
    }
}

const REQ_KINDS: &[u16] = &[
    t::REQUIREMENT,
    t::FUNCTIONAL_REQUIREMENT,
    t::INTERFACE_REQUIREMENT,
    t::PERFORMANCE_REQUIREMENT,
    t::PHYSICAL_REQUIREMENT,
    t::DESIGN_CONSTRAINT,
];
const RISKS: &[u16] = &[t::LOW_RISK, t::MED_RISK, t::HIGH_RISK];
const METHODS: &[u16] = &[
    t::VERIFY_ANALYSIS,
    t::VERIFY_DEMONSTRATION,
    t::VERIFY_INSPECTION,
    t::VERIFY_TEST,
];
const RELS: &[u16] = &[
    t::CONTAINS,
    t::COPIES,
    t::DERIVES,
    t::SATISFIES,
    t::VERIFIES,
    t::REFINES,
    t::TRACES,
];
const DIRECTIONS: &[u16] = &[
    t::DIRECTION_TB,
    t::DIRECTION_BT,
    t::DIRECTION_RL,
    t::DIRECTION_LR,
];
const REQ_FIELDS: &[u16] = &[t::ID, t::TEXT, t::RISK, t::VERIFY_METHOD];
const ELEMENT_FIELDS: &[u16] = &[t::TYPE, t::DOC_REF];
const NAME: &[u16] = &[t::UNQ_STRING, t::QUOTE];
const ID_ITEM: &[u16] = &[t::ALPHA, t::UNQ_STRING, t::QUOTE];
const STYLE_PART: &[u16] = &[t::ALPHA, t::COLON, t::BRKT, t::MINUS, t::SEMICOLON];
const NEWLINES: &[u16] = &[kind::NEWLINE, t::NEWLINE_AFTER_BLANK];
const OTHER_STATEMENTS: &[u16] = &[
    t::STYLE,
    t::CLASS_DEF,
    t::CLASS,
    t::DIRECTION_TB,
    t::DIRECTION_BT,
    t::DIRECTION_RL,
    t::DIRECTION_LR,
    t::ACC_TITLE,
    t::ACC_DESCR,
    t::ACC_DESCR_OPEN,
];

fn concat(parts: &[&[u16]]) -> Vec<u16> {
    parts.iter().flat_map(|p| p.iter().copied()).collect()
}

fn set_of(parts: &[&[u16]]) -> KindSet {
    let mut bits = 0u128;
    for p in parts {
        for &k in *p {
            bits |= 1u128 << k;
        }
    }
    KindSet(bits)
}

fn statement_kinds() -> Vec<u16> {
    concat(&[REQ_KINDS, &[t::ELEMENT], NAME, OTHER_STATEMENTS])
}

fn ends_body() -> KindSet {
    set_of(&[
        REQ_KINDS,
        &[t::ELEMENT],
        OTHER_STATEMENTS,
        &[t::EOF, kind::EOF],
    ])
}

fn keyword_set() -> KindSet {
    set_of(&[
        &[t::RD],
        REQ_FIELDS,
        ELEMENT_FIELDS,
        REQ_KINDS,
        RISKS,
        METHODS,
        &[t::ELEMENT],
        RELS,
        &[t::STYLE, t::CLASS_DEF, t::CLASS],
    ])
}

const BOUNDARY: KindSet = KindSet::of(&[
    kind::EOF,
    kind::NEWLINE,
    t::NEWLINE_AFTER_BLANK,
    t::STYLE_END,
    t::EOF,
]);
const HEADER_SYNC: KindSet = KindSet::of(&[
    kind::EOF,
    kind::NEWLINE,
    t::NEWLINE_AFTER_BLANK,
    t::STYLE_END,
    t::EOF,
    t::STRUCT_START,
]);
const BODY_BOUNDARY: KindSet = KindSet::of(&[
    kind::EOF,
    kind::NEWLINE,
    t::NEWLINE_AFTER_BLANK,
    t::STYLE_END,
    t::EOF,
    t::STRUCT_STOP,
]);
const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE]);

/// Human names for what the parser expects, in table order.
fn expected_table() -> Vec<(&'static str, Vec<u16>)> {
    vec![
        (
            "a requirement such as `requirement name {`",
            REQ_KINDS.to_vec(),
        ),
        ("an element such as `element name {`", vec![t::ELEMENT]),
        ("a name", vec![t::UNQ_STRING, t::QUOTE, t::ALPHA]),
        (
            "`-` and a relationship, as in `a - satisfies -> b`",
            vec![t::LINE],
        ),
        (
            "`<-` and a relationship, as in `b <- satisfies - a`",
            vec![t::END_ARROW_L],
        ),
        ("`->`", vec![t::END_ARROW_R]),
        (
            "a relationship such as `satisfies`, `traces` or `contains`",
            RELS.to_vec(),
        ),
        ("`:::` and a class name", vec![t::STYLE_SEPARATOR]),
        ("`{`", vec![t::STRUCT_START]),
        ("`}`", vec![t::STRUCT_STOP]),
        (
            "a field such as `id: 1`, `text: …`, `risk: high` or `verifymethod: test`",
            REQ_FIELDS.to_vec(),
        ),
        (
            "a field such as `type: …` or `docref: …`",
            ELEMENT_FIELDS.to_vec(),
        ),
        ("`:` and a value", vec![t::COLON_SEP]),
        ("a risk: `low`, `medium` or `high`", RISKS.to_vec()),
        (
            "a method: `analysis`, `demonstration`, `inspection` or `test`",
            METHODS.to_vec(),
        ),
        ("a style such as `fill:#f9f`", STYLE_PART.to_vec()),
        ("`,`", vec![t::COMMA]),
        ("a line break", NEWLINES.to_vec()),
        (
            "a statement such as `style`, `classDef`, `class`, `direction` or `accTitle`",
            OTHER_STATEMENTS.to_vec(),
        ),
        ("`requirementDiagram`", vec![t::RD]),
        ("the end of the text", vec![kind::EOF, t::EOF]),
    ]
}

/// Human names for `kinds`, deduplicated, in table order, at most five.
fn expected_names(kinds: &[u16]) -> Vec<&'static str> {
    let table = expected_table();
    let mut hit: Vec<usize> = Vec::new();
    for k in kinds {
        if let Some(g) = table.iter().position(|(_, ks)| ks.contains(k))
            && !hit.contains(&g)
        {
            hit.push(g);
        }
    }
    hit.sort_unstable();
    hit.into_iter().take(5).map(|g| table[g].0).collect()
}

/// `a`, `a or b`, `a, b or c`.
fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

const HEADER_HINT: &str =
    "a requirement diagram starts with `requirementDiagram` on a line of its own";
const HEADER_LINE_HINT: &str =
    "`requirementDiagram` ends its line: start the statements on the next";
const BRACE_LINE_HINT: &str =
    "`{` ends its line: put each field, and the `}`, on a line of its own";
const FIELD_LINE_HINT: &str = "each field ends its line: write one `key: value` per line";
const REQUIREMENT_HINT: &str =
    "write a requirement as `requirement name {`, then its fields one per line, then `}`";
const ELEMENT_HINT: &str =
    "write an element as `element name {`, then its fields one per line, then `}`";
const REQUIREMENT_FIELD_HINT: &str =
    "a requirement takes the fields `id`, `text`, `risk` and `verifymethod`";
const ELEMENT_FIELD_HINT: &str = "an element takes the fields `type` and `docref`";
const RELATION_HINT: &str = "write a relation as `a - satisfies -> b` or `b <- satisfies - a`";
const SHORTHAND_HINT: &str = "write a class for a box as `name:::class`";
const STYLE_HINT: &str =
    "write it as `style <names> <styles>`, e.g. `style req fill:#f9f,stroke:#333`";
const CLASSDEF_HINT: &str =
    "write it as `classDef <names> <styles>`, e.g. `classDef hot fill:#f96`";
const CLASS_HINT: &str = "write it as `class <names> <class names>`, e.g. `class req1,req2 hot`";
const TITLE_HINT: &str =
    "requirement diagrams have no `title` statement: set `title` in the front matter";
const PERCENT_HINT: &str = "a style cannot hold `%`: write the value another way, e.g. in `px`";
const STYLE_CHAR_HINT: &str =
    "a style holds letters, digits, `_`, `:`, `#`, `-`, `;`, `,` and spaces only";
const DIRECTION_HINT: &str =
    "a direction is `direction TB`, `direction BT`, `direction LR` or `direction RL`";
const STRAY_BRACE_HINT: &str = "a `}` closes the body of a requirement or element";
const EMPTY_QUOTES_HINT: &str = "a quoted name or text may not be empty";
const STATEMENT_HINT: &str =
    "each statement is a requirement, an element, a relation or a styling statement";
const NAMES: &[&str] = &["a name"];
const CLASS_NAMES: &[&str] = &["a class name"];
const TEXT_VALUE: &[&str] = &["a value, unquoted or in quotes"];

fn kind_of(k: u16) -> &'static str {
    match k {
        t::FUNCTIONAL_REQUIREMENT => "Functional Requirement",
        t::INTERFACE_REQUIREMENT => "Interface Requirement",
        t::PERFORMANCE_REQUIREMENT => "Performance Requirement",
        t::PHYSICAL_REQUIREMENT => "Physical Requirement",
        t::DESIGN_CONSTRAINT => "Design Constraint",
        _ => "Requirement",
    }
}

fn risk_of(k: u16) -> &'static str {
    match k {
        t::LOW_RISK => "Low",
        t::MED_RISK => "Medium",
        t::HIGH_RISK => "High",
        _ => "",
    }
}

fn method_of(k: u16) -> &'static str {
    match k {
        t::VERIFY_ANALYSIS => "Analysis",
        t::VERIFY_DEMONSTRATION => "Demonstration",
        t::VERIFY_INSPECTION => "Inspection",
        t::VERIFY_TEST => "Test",
        _ => "",
    }
}

fn rel_of(k: u16) -> &'static str {
    match k {
        t::CONTAINS => "contains",
        t::COPIES => "copies",
        t::DERIVES => "derives",
        t::SATISFIES => "satisfies",
        t::VERIFIES => "verifies",
        t::REFINES => "refines",
        _ => "traces",
    }
}

fn direction_of(k: u16) -> &'static str {
    match k {
        t::DIRECTION_BT => "BT",
        t::DIRECTION_RL => "RL",
        t::DIRECTION_LR => "LR",
        _ => "TB",
    }
}

/// JavaScript `s.replace(/\s+/g, ' ')`.
fn collapse(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut blank = false;
    for c in s.chars() {
        if naiad_core::preprocess::is_space(c) {
            if !blank {
                out.push(' ');
            }
            blank = true;
        } else {
            out.push(c);
            blank = false;
        }
    }
    out
}

/// The first `n` UTF-16 units of `s`.
fn units_prefix(s: &str, n: usize) -> (String, bool) {
    let units: Vec<u16> = s.encode_utf16().collect();
    if units.len() <= n {
        return (s.to_owned(), false);
    }
    (String::from_utf16_lossy(&units[..n]), true)
}

/// Parses a requirement diagram. Never fails: problems are error diagnostics. Without `pre`,
/// the source is preprocessed here and the preprocessor's diagnostics are sorted in.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    options: &ParseOptions,
) -> (RequirementModel, Vec<Diagnostic>) {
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
    let mut p = Parser::new(&utf, pre, options);
    p.db.max_nodes = options.max_nodes;
    p.db.max_edges = options.max_edges;
    p.diags = early;
    p.header();
    p.document();
    let title = pre.front_matter.as_ref().and_then(|f| f.title.clone());
    let mut builder = std::mem::replace(&mut p.db, RequirementBuilder::new(0));
    for (code, message, range) in std::mem::take(&mut builder.limits) {
        p.diags.push(Diag {
            code: code.into(),
            message,
            severity: Severity::Error,
            range,
        });
    }
    let src16 = p.src;
    let mut lines: Option<LineIndex> = None;
    let mut line = |at: usize| lines.get_or_insert_with(|| LineIndex::new(src16)).line(at) + 1;
    let (mut model, overflow, warnings) = builder.model(title, &mut line);
    for w in warnings {
        p.diags.push(Diag {
            code: w.code.to_owned(),
            message: w.message,
            severity: Severity::Warning,
            range: w.range,
        });
    }
    p.diags.sort_by_key(|d| d.range.0);
    model.style_copies = overflow.map(|(max, found)| {
        format!(
            "The requirement diagram's `style`, `class` and `classDef` statements copy more than {max} styles and classes onto its boxes ({found} when it stopped): each name in a `class` or `style` list copies every style of every class named. Shorten the repeated name lists, or the `classDef` style lists they apply."
        )
    });
    model.has_style = p.has_style;
    model.has_acc = p.has_acc;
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
    range: Span,
}

/// A consumed token.
struct Tok {
    kind: u16,
    text: String,
    range: Span,
}

/// A name or text: unquoted, or in quotes.
#[derive(Clone)]
struct Name {
    text: String,
    quoted: bool,
    range: Span,
}

/// The fields a body holds and which keys it set.
#[derive(Default)]
struct Body {
    id: Option<String>,
    text: Option<String>,
    risk: Option<String>,
    verify_method: Option<String>,
    ty: Option<String>,
    doc_ref: Option<String>,
    /// The last value read, for the unclosed body's message.
    last_value: Option<String>,
    /// The fields written as a markdown string, in the order their first line set them.
    markdown: Vec<MarkdownField>,
}

/// Whether a name or value was written as a markdown string: one pair of backticks, none inside.
fn markdown_string(n: &Name) -> bool {
    n.quoted && {
        let t = n.text.as_bytes();
        t.len() >= 2
            && t[0] == b'`'
            && t[t.len() - 1] == b'`'
            && !n.text[1..n.text.len() - 1].contains('`')
    }
}

struct Parser<'a> {
    src: &'a [u16],
    view: SourceView,
    t: TokenStream,
    i: usize,
    diags: Vec<Diag>,
    lines: Option<LineIndex>,
    db: RequirementBuilder,
    ids: NameIds,
    /// The token after the last one consumed.
    mark: usize,
    /// The range of the last token consumed.
    last: Span,
    exhausted: bool,
    ended: bool,
    hint: Option<&'static str>,
    statements: usize,
    has_style: bool,
    has_acc: bool,
    statement_kinds: Vec<u16>,
    ends_body: KindSet,
    keywords: KindSet,
}

impl<'a> Parser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed, options: &ParseOptions) -> Self {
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
            db: RequirementBuilder::new(options.max_style_copies),
            ids: NameIds::default(),
            mark: 0,
            last: (0, 0),
            exhausted: false,
            ended: false,
            hint: None,
            statements: 0,
            has_style: false,
            has_acc: false,
            statement_kinds: statement_kinds(),
            ends_body: ends_body(),
            keywords: keyword_set(),
        }
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn kind_at(&self, i: usize) -> u16 {
        self.t.kind.get(i).copied().unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.i)
    }

    fn range_at(&self, i: usize) -> Span {
        let j = i.min(self.t.len().saturating_sub(1));
        (
            self.t.start.get(j).map_or(0, |&s| s as usize),
            self.t.end.get(j).map_or(0, |&s| s as usize),
        )
    }

    fn range(&self) -> Span {
        self.range_at(self.i)
    }

    fn text_at(&self, i: usize) -> String {
        if i >= self.t.len() {
            return String::new();
        }
        let (s, e) = self.range_at(i);
        string(&cook(self.src, s, e, &self.view))
    }

    /// Moves to the next token (stays on the last one, the end).
    fn next(&mut self) {
        if self.i + 1 < self.t.len() {
            self.i += 1;
        }
    }

    fn peek(&self) -> u16 {
        if self.i + 1 < self.t.len() {
            self.kind_at(self.i + 1)
        } else {
            kind::EOF
        }
    }

    fn line_of(&mut self, at: usize) -> usize {
        let src = self.src;
        self.lines
            .get_or_insert_with(|| LineIndex::new(src))
            .line(at)
            + 1
    }

    fn slice(&self, a: usize, b: usize) -> String {
        string(&self.src[a.min(self.src.len())..b.min(self.src.len())])
    }

    /// Whether the token past any soft token is one of `kinds`.
    fn is_in(&mut self, kinds: &[u16]) -> bool {
        self.skip_soft(false);
        kinds.contains(&self.kind())
    }

    /// Steps over what jison never returned to its parser: the end of a style line, an empty
    /// `accDescr {}` and, unless `newlines`, a line break after blanks.
    fn skip_soft(&mut self, newlines: bool) {
        loop {
            let k = self.kind();
            if k == t::STYLE_END || (k == t::NEWLINE_AFTER_BLANK && !newlines) {
                self.next();
            } else if k == t::ACC_DESCR_OPEN && self.peek() == t::ACC_DESCR_CLOSE {
                self.next();
                self.next();
            } else {
                return;
            }
        }
    }

    fn take(&mut self, kinds: &[u16], names: Option<&[&str]>) -> Rule<Tok> {
        if !self.is_in(kinds) {
            return self.fail(kinds, names);
        }
        Ok(self.consume())
    }

    fn consume(&mut self) -> Tok {
        let j = self.i;
        let out = Tok {
            kind: self.kind(),
            text: self.text_at(j),
            range: self.range(),
        };
        self.next();
        self.mark = self.i;
        self.last = out.range;
        out
    }

    fn newline(&mut self, hint: &'static str) -> Rule {
        self.skip_soft(true);
        if NEWLINES.contains(&self.kind()) {
            self.next();
            self.mark = self.i;
            return Ok(());
        }
        self.hint = Some(hint);
        self.fail(NEWLINES, None)
    }

    fn at_line_end(&self) -> bool {
        BOUNDARY.has(self.kind())
    }

    // ---- errors and recovery ----------------------------------------------------------------

    fn error(&mut self, code: &str, message: String, range: Span) {
        self.diags.push(Diag {
            code: code.to_owned(),
            message,
            severity: Severity::Error,
            range,
        });
    }

    /// How an error message names the current token.
    fn found(&self) -> String {
        let k = self.kind();
        if k == kind::EOF || k == t::EOF {
            return "the end of the text".into();
        }
        if NEWLINES.contains(&k) || k == t::STYLE_END {
            return "a line break".into();
        }
        if k == t::QUOTE {
            return "a `\"`".into();
        }
        let (s, e) = self.range();
        let raw = self.slice(s, e);
        if k == kind::ERROR {
            if raw == "\t" {
                return "a tab".into();
            }
            let mut cs = raw.chars();
            if let (Some(c), None) = (cs.next(), cs.next())
                && naiad_core::preprocess::is_space(c)
            {
                return "a blank other than a space".into();
            }
            return format!("`{raw}`");
        }
        let trimmed = js_trim(&raw);
        let text = if trimmed.is_empty() {
            self.text_at(self.i)
        } else {
            trimmed.to_owned()
        };
        let t = collapse(js_trim(&text));
        if t.is_empty() {
            return "blanks".into();
        }
        let line = t.split('\n').next().unwrap_or("");
        let (cut, _) = units_prefix(line, 24);
        if cut.encode_utf16().count() < t.encode_utf16().count() {
            format!("`{cut}…`")
        } else {
            format!("`{cut}`")
        }
    }

    /// Why the current token cannot stand here, beyond what was expected.
    fn explain(&self, want: &[u16]) -> Option<String> {
        let k = self.kind();
        if k == t::TITLE {
            return Some(TITLE_HINT.into());
        }
        if k == t::PERCENT {
            return Some(PERCENT_HINT.into());
        }
        if k == t::STRUCT_STOP && want.contains(&t::UNQ_STRING) {
            return Some(STRAY_BRACE_HINT.into());
        }
        if self.keywords.has(k) && (want.contains(&t::UNQ_STRING) || want.contains(&t::ALPHA)) {
            let text = self.text_at(self.i);
            if text.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
                let word = js_trim(&text);
                return Some(format!(
                    "`{word}` is a keyword: put it in quotes to use it as a name or text, e.g. `\"{word}\"`"
                ));
            }
        }
        None
    }

    /// Reports what was found where one of `want` was expected, then stops the statement.
    fn fail<T>(&mut self, want: &[u16], names: Option<&[&str]>) -> Rule<T> {
        let names: Vec<&str> = match names {
            Some(n) => n.to_vec(),
            None => expected_names(want),
        };
        let k = self.kind();
        let at = if k == kind::EOF || k == t::EOF || NEWLINES.contains(&k) {
            let s = self.range().0;
            (s, s)
        } else {
            self.range()
        };
        let hint = self.explain(want).or(self.hint.map(str::to_owned));
        if k == kind::ERROR {
            let in_style = matches!(self.hint, Some(STYLE_HINT | CLASSDEF_HINT | CLASS_HINT));
            let why = if in_style {
                Some(STYLE_CHAR_HINT.to_owned())
            } else {
                hint
            };
            let message = match why {
                Some(w) => format!("Unexpected character {}; {w}.", self.found()),
                None => format!("Unexpected character {}.", self.found()),
            };
            self.error("UNEXPECTED_CHARACTER", message, at);
        } else {
            let mut message = format!(
                "Expected {}, got {}.",
                format_expected(&names),
                self.found()
            );
            if let Some(h) = hint {
                message.pop();
                message.push_str(&format!("; {h}."));
            }
            self.error("UNEXPECTED", message, at);
        }
        for j in self.mark..self.i {
            if self.kind_at(j) == t::STYLE_END {
                self.i = j;
                break;
            }
        }
        Err(Stop)
    }

    fn sync_to(&mut self, boundaries: KindSet) {
        while self.kind() != kind::EOF && !boundaries.has(self.kind()) {
            self.next();
        }
    }

    /// Runs one statement rule; on failure, skips to the next line.
    fn statement(&mut self, rule: impl FnOnce(&mut Self) -> Rule, boundary: KindSet) {
        let from = self.i;
        self.hint = None;
        self.mark = from;
        if rule(self).is_err() {
            self.sync_to(boundary);
        }
        self.hint = None;
        if self.i == from && !boundary.has(self.kind()) {
            self.next();
        }
    }

    fn unclosed_string<T>(&mut self, open: Span) -> Rule<T> {
        let line = self.line_of(open.0);
        self.error(
            "UNCLOSED_STRING",
            format!(
                "Unclosed string: the `\"` at line {line} has no closing `\"`. Add `\"` after the text."
            ),
            (open.0, open.0 + 1),
        );
        self.exhausted = true;
        Err(Stop)
    }

    fn at(&mut self, ast: String, range: Span) -> At {
        self.statements += 1;
        At {
            statement: self.statements,
            ast,
            range,
        }
    }

    // ---- document ---------------------------------------------------------------------------

    fn header(&mut self) {
        if !self.is_in(&[t::RD]) {
            self.statement(
                |p| {
                    p.hint = Some(HEADER_HINT);
                    p.fail(&[t::RD], None)
                },
                BOUNDARY,
            );
            return;
        }
        self.consume();
        if NEWLINES.contains(&self.kind()) {
            self.next();
            return;
        }
        let _ = self.newline(HEADER_LINE_HINT);
    }

    fn document(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF {
                break;
            }
            if k == t::NEWLINE_AFTER_BLANK || k == t::STYLE_END || k == kind::NEWLINE {
                self.next();
                continue;
            }
            if k == t::EOF {
                self.ended = true;
                self.next();
                continue;
            }
            self.statement(Self::stmt, BOUNDARY);
        }
        if !self.ended
            && !self.exhausted
            && !self.diags.iter().any(|d| d.severity == Severity::Error)
        {
            let n = self.src.len();
            self.error("UNEXPECTED", "Unexpected end of the text.".into(), (n, n));
        }
    }

    fn stmt(&mut self) -> Rule {
        let k = self.kind();
        if REQ_KINDS.contains(&k) {
            return self.boxed(false);
        }
        if k == t::ELEMENT {
            return self.boxed(true);
        }
        if NAME.contains(&k) {
            return self.name_statement();
        }
        if k == t::ACC_TITLE || k == t::ACC_DESCR {
            return self.accessible(k);
        }
        if k == t::ACC_DESCR_OPEN {
            return self.acc_descr_block();
        }
        if DIRECTIONS.contains(&k) {
            return self.direction();
        }
        if k == t::STYLE || k == t::CLASS_DEF {
            return self.style_statement(k);
        }
        if k == t::CLASS {
            return self.class_statement();
        }
        self.hint = Some(STATEMENT_HINT);
        let kinds = self.statement_kinds.clone();
        self.fail(&kinds, None)
    }

    // ---- names ------------------------------------------------------------------------------

    fn name(&mut self, names: &[&str]) -> Rule<Name> {
        if !self.is_in(NAME) {
            return self.fail(NAME, Some(names));
        }
        if self.kind() == t::UNQ_STRING {
            let tok = self.consume();
            return Ok(Name {
                text: tok.text,
                quoted: false,
                range: tok.range,
            });
        }
        self.quoted()
    }

    fn quoted(&mut self) -> Rule<Name> {
        let open = self.consume().range;
        if self.kind() == t::QUOTE {
            self.hint = Some(EMPTY_QUOTES_HINT);
            return self.fail(&[t::Q_STRING], Some(TEXT_VALUE));
        }
        if self.kind() != t::Q_STRING {
            return self.unclosed_string(open);
        }
        let value = self.consume();
        if self.kind() != t::QUOTE {
            return self.unclosed_string(open);
        }
        let close = self.consume().range;
        Ok(Name {
            text: value.text,
            quoted: true,
            range: (open.0, close.1),
        })
    }

    fn id_list(&mut self, names: &[&str]) -> Rule<Vec<Name>> {
        let mut out = vec![self.id_item(names)?];
        while self.is_in(&[t::COMMA]) {
            self.consume();
            out.push(self.id_item(names)?);
        }
        Ok(out)
    }

    fn id_item(&mut self, names: &[&str]) -> Rule<Name> {
        if !self.is_in(ID_ITEM) {
            return self.fail(ID_ITEM, Some(names));
        }
        if self.kind() == t::ALPHA {
            let tok = self.consume();
            return Ok(Name {
                text: tok.text,
                quoted: false,
                range: tok.range,
            });
        }
        self.name(names)
    }

    // ---- requirements and elements ----------------------------------------------------------

    /// `requirement name { … }` (any of the six kinds) or `element name { … }`.
    fn boxed(&mut self, element: bool) -> Rule {
        let start = self.range().0;
        self.hint = Some(if element {
            ELEMENT_HINT
        } else {
            REQUIREMENT_HINT
        });
        let keyword = self.consume();
        let mut name: Option<Name> = None;
        let mut class_names: Option<Vec<Name>> = None;
        let mut body: Option<Body> = None;
        let result = self.box_header(&mut name, &mut class_names).and_then(|()| {
            let b = self.body(element)?;
            body = Some(b);
            Ok(())
        });
        let mut end = keyword.range.1.max(self.last.1);
        if let Some(n) = &name {
            end = end.max(n.range.1);
        }
        let range = (start, end);
        let markdown_name = name.as_ref().is_some_and(markdown_string);
        if let Some(n) = name.filter(|n| !n.text.is_empty() || n.quoted) {
            let prefix = if element { "element" } else { "requirement" };
            let ast = self.ids.named(prefix, &n.text);
            let at = self.at(ast, range);
            let b = body.unwrap_or_default();
            // The name first, then the fields (`markdownOf`).
            let mut markdown = Vec::new();
            if markdown_name {
                markdown.push(MarkdownField::Name);
            }
            markdown.extend(b.markdown.iter().copied());
            let fields = if element {
                BoxFields::Element {
                    ty: b.ty.unwrap_or_default(),
                    doc_ref: b.doc_ref.unwrap_or_default(),
                }
            } else {
                BoxFields::Requirement {
                    kind: kind_of(keyword.kind).to_owned(),
                    requirement_id: b.id.unwrap_or_default(),
                    text: b.text.unwrap_or_default(),
                    risk: b.risk.unwrap_or_default(),
                    verify_method: b.verify_method.unwrap_or_default(),
                }
            };
            self.db.add_box(&n.text, &at, fields, markdown);
            if let Some(classes) = class_names {
                let names: Vec<String> = classes.into_iter().map(|c| c.text).collect();
                let at = self.at(at.ast.clone(), range);
                self.db.set_class(&[n.text], &names, &at);
            }
        }
        result
    }

    /// `name [::: classes] {`. A header that fails still opens its body when a `{` follows.
    fn box_header(&mut self, name: &mut Option<Name>, class_names: &mut Option<Vec<Name>>) -> Rule {
        let r = (|| -> Rule {
            *name = Some(self.name(NAMES)?);
            if self.is_in(&[t::STYLE_SEPARATOR]) {
                self.consume();
                *class_names = Some(self.id_list(CLASS_NAMES)?);
            }
            if !self.is_in(&[t::STRUCT_START]) {
                return self.fail(&[t::STYLE_SEPARATOR, t::STRUCT_START], None);
            }
            Ok(())
        })();
        if r.is_ok() {
            return Ok(());
        }
        self.sync_to(HEADER_SYNC);
        if self.kind() != t::STRUCT_START {
            let back = self.i;
            while NEWLINES.contains(&self.kind()) {
                self.next();
            }
            if self.kind() != t::STRUCT_START {
                self.i = back;
                return Err(Stop);
            }
        }
        Ok(())
    }

    /// `{`, a line break, then `key: value` lines and blank lines up to `}`.
    fn body(&mut self, element: bool) -> Rule<Body> {
        let (own, other, other_hint) = if element {
            (ELEMENT_FIELDS, REQ_FIELDS, ELEMENT_FIELD_HINT)
        } else {
            (REQ_FIELDS, ELEMENT_FIELDS, REQUIREMENT_FIELD_HINT)
        };
        let open = self.consume().range;
        let mut body = Body::default();
        self.statement(
            |p| {
                if p.kind() == t::STRUCT_STOP {
                    p.hint = Some(BRACE_LINE_HINT);
                    return p.fail(NEWLINES, None);
                }
                p.newline(BRACE_LINE_HINT)
            },
            BODY_BOUNDARY,
        );
        loop {
            let k = self.kind();
            if NEWLINES.contains(&k) || k == t::STYLE_END {
                self.next();
                continue;
            }
            if k == t::ACC_DESCR_OPEN && self.peek() == t::ACC_DESCR_CLOSE {
                self.skip_soft(true);
                continue;
            }
            if k == t::STRUCT_STOP {
                self.consume();
                return Ok(body);
            }
            if self.ends_body.has(k) {
                if !self.exhausted {
                    self.unclosed_body(open, element, body.last_value.as_deref());
                }
                return Ok(body);
            }
            self.statement(
                |p| {
                    if other.contains(&k) {
                        p.hint = Some(other_hint);
                        return p.fail(own, None);
                    }
                    if !own.contains(&k) {
                        let want = concat(&[own, &[t::STRUCT_STOP]]);
                        return p.fail(&want, None);
                    }
                    let key = p.consume();
                    p.take(&[t::COLON_SEP], None)?;
                    let (value, markdown) = p.value(key.kind)?;
                    body.last_value = Some(value.clone());
                    let field = match key.kind {
                        t::ID => Some(MarkdownField::RequirementId),
                        t::TEXT => Some(MarkdownField::Text),
                        t::TYPE => Some(MarkdownField::Type),
                        t::RISK | t::VERIFY_METHOD => None,
                        _ => Some(MarkdownField::DocRef),
                    };
                    let slot = match key.kind {
                        t::ID => &mut body.id,
                        t::TEXT => &mut body.text,
                        t::RISK => &mut body.risk,
                        t::VERIFY_METHOD => &mut body.verify_method,
                        t::TYPE => &mut body.ty,
                        _ => &mut body.doc_ref,
                    };
                    // The first line of a repeated key is the one the model keeps, and marks.
                    if slot.is_none() {
                        *slot = Some(value);
                        if markdown && let Some(f) = field {
                            body.markdown.push(f);
                        }
                    }
                    p.newline(FIELD_LINE_HINT)
                },
                BODY_BOUNDARY,
            );
        }
    }

    fn unclosed_body(&mut self, open: Span, element: bool, last: Option<&str>) {
        let tail = if last.is_some_and(|v| {
            v.trim_end_matches(naiad_core::preprocess::is_space)
                .ends_with('}')
        }) {
            " (a `}` after a value on its line is part of the value)"
        } else {
            ""
        };
        let what = if element { "element" } else { "requirement" };
        let line = self.line_of(open.0);
        self.error(
            "UNCLOSED_BLOCK",
            format!(
                "Unclosed {what}: the `{{` at line {line} has no closing `}}`{tail}. Add `}}` on a line of its own after the last field."
            ),
            open,
        );
    }

    /// A field's value: a risk or method in its display form, else a name or text.
    fn value(&mut self, key: u16) -> Rule<(String, bool)> {
        if key == t::RISK {
            let v = self.take(RISKS, None)?;
            return Ok((risk_of(v.kind).to_owned(), false));
        }
        if key == t::VERIFY_METHOD {
            let v = self.take(METHODS, None)?;
            return Ok((method_of(v.kind).to_owned(), false));
        }
        let v = self.name(TEXT_VALUE)?;
        let markdown = markdown_string(&v);
        Ok((v.text, markdown))
    }

    // ---- relations and the class shorthand --------------------------------------------------

    /// `a - kind -> b`, `b <- kind - a` or `a:::class,…`.
    fn name_statement(&mut self) -> Rule {
        let start = self.range().0;
        let a = self.name(NAMES)?;
        if !a.quoted && starts_direction(&a.text) {
            self.hint = Some(DIRECTION_HINT);
        }
        if self.is_in(&[t::STYLE_SEPARATOR]) {
            self.hint = Some(SHORTHAND_HINT);
            self.consume();
            let class_names = self.id_list(CLASS_NAMES)?;
            let range = (start, self.last.1);
            let names: Vec<String> = class_names.into_iter().map(|c| c.text).collect();
            let at = self.at(String::new(), range);
            self.db.set_class(&[a.text], &names, &at);
            self.has_style = true;
            return Ok(());
        }
        if self.hint.is_none() {
            self.hint = Some(RELATION_HINT);
        }
        if !self.is_in(&[t::LINE, t::END_ARROW_L]) {
            return self.fail(&[t::LINE, t::END_ARROW_L, t::STYLE_SEPARATOR], None);
        }
        let left = self.consume().kind == t::END_ARROW_L;
        let rel = self.take(RELS, None)?;
        self.take(&[if left { t::LINE } else { t::END_ARROW_R }], None)?;
        let b = self.name(NAMES)?;
        let (src, dst) = if left { (&b, &a) } else { (&a, &b) };
        let range = (start, b.range.1);
        let ast = self.ids.relation(&src.text, &dst.text);
        let at = self.at(ast, range);
        let (s, d) = (src.text.clone(), dst.text.clone());
        self.db.add_relationship(rel_of(rel.kind), &s, &d, at);
        Ok(())
    }

    // ---- accessibility and direction --------------------------------------------------------

    fn accessible(&mut self, k: u16) -> Rule {
        let title = k == t::ACC_TITLE;
        let keyword = self.consume();
        let value = self.consume();
        if value.range.0 == value.range.1 && value.range.1 >= self.src.len() {
            let message = if title {
                "The accessible title is missing: write it after `accTitle:`."
            } else {
                "The accessible description is missing: write it after `accDescr:`."
            };
            self.error("UNEXPECTED", message.into(), keyword.range);
            self.exhausted = true;
            return Err(Stop);
        }
        let v = js_trim(&value.text).to_owned();
        if title {
            self.db.set_acc_title(&v);
        } else {
            self.db.set_acc_descr(&v);
        }
        self.has_acc = true;
        Ok(())
    }

    /// `accDescr { … }`: the description runs to the first `}`, over lines.
    fn acc_descr_block(&mut self) -> Rule {
        let open = self.consume().range;
        let mut value = None;
        if self.kind() == t::ACC_DESCR_MULTILINE_VALUE {
            value = Some(self.consume());
        }
        if self.kind() != t::ACC_DESCR_CLOSE {
            let line = self.line_of(open.0);
            self.error(
                "UNCLOSED_DESCRIPTION",
                format!(
                    "Unclosed description: the `accDescr {{` at line {line} has no closing `}}`. Add `}}` after the description."
                ),
                (open.0, open.1.min(open.0 + 10)),
            );
            self.exhausted = true;
            return Err(Stop);
        }
        self.consume();
        let Some(value) = value else {
            return Ok(());
        };
        self.db.set_acc_descr(js_trim(&value.text));
        self.has_acc = true;
        Ok(())
    }

    /// `direction LR`: a statement of its own line; text after it is one error.
    fn direction(&mut self) -> Rule {
        let d = self.consume();
        self.db.set_direction(direction_of(d.kind));
        if self.at_line_end() {
            return Ok(());
        }
        let from = self.range();
        let mut to = from;
        while !self.at_line_end() {
            to = self.range();
            self.next();
        }
        let text = collapse(&self.slice(from.0, to.1));
        let (cut, longer) = units_prefix(&text, 24);
        let shown = if longer { format!("{cut}…") } else { cut };
        self.error(
            "UNEXPECTED",
            format!(
                "Unexpected `{shown}` after `{}`; a direction statement ends its line: move what follows to a line of its own.",
                collapse(&d.text)
            ),
            (from.0, to.1),
        );
        Ok(())
    }

    // ---- style, classDef, class -------------------------------------------------------------

    fn style(&mut self) -> Rule<String> {
        let mut s = self.take(STYLE_PART, None)?.text;
        while self.is_in(STYLE_PART) {
            s.push_str(&self.consume().text);
        }
        Ok(s)
    }

    fn styles(&mut self) -> Rule<Vec<String>> {
        let mut out = vec![self.style()?];
        while self.is_in(&[t::COMMA]) {
            self.consume();
            out.push(self.style()?);
        }
        Ok(out)
    }

    fn style_statement(&mut self, k: u16) -> Rule {
        let style = k == t::STYLE;
        self.hint = Some(if style { STYLE_HINT } else { CLASSDEF_HINT });
        let start = self.range().0;
        self.consume();
        let ids = self.id_list(if style { NAMES } else { CLASS_NAMES })?;
        let styles = self.styles()?;
        let range = (start, self.last.1);
        let names: Vec<String> = ids.into_iter().map(|n| n.text).collect();
        let at = self.at(String::new(), range);
        if style {
            self.db.set_css_style(&names, &styles, &at);
        } else {
            self.db.define_class(&names, &styles, &at);
        }
        self.has_style = true;
        Ok(())
    }

    fn class_statement(&mut self) -> Rule {
        self.hint = Some(CLASS_HINT);
        let start = self.range().0;
        self.consume();
        let ids = self.id_list(NAMES)?;
        let class_names = self.id_list(CLASS_NAMES)?;
        let range = (start, self.last.1);
        let ids: Vec<String> = ids.into_iter().map(|n| n.text).collect();
        let names: Vec<String> = class_names.into_iter().map(|n| n.text).collect();
        let at = self.at(String::new(), range);
        self.db.set_class(&ids, &names, &at);
        self.has_style = true;
        Ok(())
    }
}

/// `/^direction\b/i`.
fn starts_direction(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() >= 9
        && b[..9].eq_ignore_ascii_case(b"direction")
        && b.get(9)
            .is_none_or(|c| !(c.is_ascii_alphanumeric() || *c == b'_'))
}
