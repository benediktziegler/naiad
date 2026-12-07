// Ported from @mermaid-js/diagram-agentflow 13.0.0-alpha.1, `src/parser/parser.ts`,
// `src/parser/base.ts`, `src/parser/statements.ts`, `src/parser/tables.ts` and
// `src/parser/detect.ts`. Upstream wrote them from a copy of v13 flowchart's parser, which
// ports Pele's `src/diagrams/flowchart/parser.ts` @ 3a2f075.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).

//! Agentflow parser: recursive descent over the lexer's tokens, producing an
//! [`AgentflowModel`] and diagnostics. Flowchart's, cut down by the diff between v12's
//! `agentflow.jison` and `flow.jison`: `flow … end`, `global … end` and `connector` replace
//! `subgraph`; a `%%` comment is a token that ends a statement; links are `-->`, `--x`, `-.-`
//! and `-- text -->`. It does not stop at the first error: it reports it, skips to the next
//! statement boundary and carries on.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use.

use std::collections::HashMap;

use naiad_core::parser_kit::{
    AstIds, KindSet, LineIndex, SourceOffsets, SourceView, TokenStream, Utf16, cook, cu, is_space,
    kind, local_offset, node_id, significant_tokens, skip_to, starts_with, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::yaml::{YamlMap, YamlValue, parse_yaml, parse_yaml_range};
use naiad_core::{Diagnostic, Severity};

use crate::lexer::lex;
use crate::model::{
    AgentflowBuilder, AgentflowModel, BuilderOptions, Diag, Item, LabelRun, LinkInfo, Parts,
    destruct_link,
};
use crate::source::{DEFAULT_MAX_TEXT_SIZE, agentflow_source_view};
use crate::tokens as t;
use crate::trailing_commas::strip_line_trailing_commas;

/// Whether `src` is an agentflow (v12's detector,
/// `/^\s*agentflow(?:-beta)?(?=\s|;|$)/`): the header is `agentflow`, with `agentflow-beta` as
/// its alias, and a blank, `;` or the end must follow it.
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    let body = src[diagram_start(src, pre)..].trim_start_matches(|c: char| is_space(c as u32));
    let rest = body
        .strip_prefix("agentflow-beta")
        .or_else(|| body.strip_prefix("agentflow"));
    rest.is_some_and(|rest| {
        rest.is_empty()
            || rest
                .chars()
                .next()
                .is_some_and(|c| c == ';' || is_space(c as u32))
    })
}

/// Parse options.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseOptions {
    /// The most edges (`EDGE_LIMIT`).
    pub max_edges: f64,
    /// The most nodes (`NODE_LIMIT`).
    pub max_nodes: f64,
    /// The deepest flow nesting (`DEPTH_LIMIT`).
    pub max_depth: f64,
    /// `flowchart.inheritDir`: flows without a direction take the diagram's.
    pub inherit_dir: bool,
    /// `maxTextSize`: past it, v12 lexed the text without its comments.
    pub max_text_size: usize,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            max_edges: 5_000.0,
            max_nodes: 10_000.0,
            max_depth: 100.0,
            inherit_dir: false,
            max_text_size: DEFAULT_MAX_TEXT_SIZE,
        }
    }
}

impl ParseOptions {
    /// The options for a render's resource limits: upstream's plugin hands the parser the
    /// integrator's `maxEdges`, `maxNodes` and `maxDepth` (see [`naiad_core::limits`]).
    pub fn with_limits(limits: &naiad_core::limits::Limits) -> Self {
        Self {
            max_edges: limits.max_edges,
            max_nodes: limits.max_nodes,
            max_depth: limits.max_depth,
            ..Self::default()
        }
    }
}

/// Parses an agentflow. Never fails: problems are error diagnostics. Without `pre`, the
/// source is preprocessed here and the preprocessor's diagnostics are sorted in with the
/// parser's, as upstream does.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    options: &ParseOptions,
) -> (AgentflowModel, Vec<Diagnostic>) {
    let owned;
    let utf = Utf16::new(src);
    let mut early: Vec<Diag> = Vec::new();
    let pre = match pre {
        Some(p) => p,
        None => {
            owned = preprocess(src);
            for d in &owned.diagnostics {
                early.push(Diag {
                    severity: d.severity,
                    code: d.code.clone(),
                    message: d.message.clone(),
                    start: utf.unit(d.range.start),
                    end: utf.unit(d.range.end),
                });
            }
            &owned
        }
    };
    let mut p = Parser::new(src, &utf, pre, options);
    p.db.diags = early;
    p.header();
    p.document();
    let src16 = p.src;
    let mut lines: Option<LineIndex> = None;
    let mut line_of = |at: usize| lines.get_or_insert_with(|| LineIndex::new(src16)).line(at) + 1;
    p.db.finish(&mut line_of);
    let Parser { mut db, .. } = p;
    let mut diags = std::mem::take(&mut db.diags);
    diags.sort_by_key(|d| d.start);
    if let Some(first) = db.callbacks.first() {
        diags.push(Diag {
            severity: Severity::Warning,
            code: "CALLBACK_IGNORED".into(),
            message: "`click … callback` and `call` are ignored: install the interactions plugin to run callbacks.".into(),
            start: first.range.0,
            end: first.range.1,
        });
    }
    let title = pre.front_matter.as_ref().and_then(|f| f.title.clone());
    let model = db.model(title);
    let diagnostics = diags
        .into_iter()
        .map(|d| Diagnostic {
            code: d.code,
            message: d.message,
            severity: d.severity,
            range: utf.range(d.start, d.end),
        })
        .collect();
    (model, diagnostics)
}

/// Thrown inside the parser after a diagnostic is recorded; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

// ---- tables ---------------------------------------------------------------------------------

const ID_KINDS: &[u16] = &[
    t::NUM,
    t::NODE_STRING,
    t::DOWN,
    t::MINUS,
    t::DEFAULT,
    t::COMMA,
    t::COLON,
    t::AMP,
    t::BRKT,
    t::MULT,
    t::UNICODE_TEXT,
];
const ID: KindSet = KindSet::of(ID_KINDS);
const ALPHANUM: KindSet = KindSet::of(&[
    t::NUM,
    t::UNICODE_TEXT,
    t::NODE_STRING,
    t::DIR,
    t::DOWN,
    t::MINUS,
    t::COMMA,
    t::COLON,
    t::AMP,
    t::BRKT,
    t::MULT,
]);
const NO_TAGS: KindSet = KindSet::of(&[
    t::NUM,
    t::NODE_STRING,
    t::SPACE,
    t::MINUS,
    t::AMP,
    t::UNICODE_TEXT,
    t::COLON,
    t::MULT,
    t::BRKT,
    t::STYLE,
    t::LINK_STYLE,
    t::CLASS_DEF,
    t::CLASS,
    t::CLICK,
    t::GRAPH,
    t::DIR,
    t::FLOW,
    t::CONNECTOR,
    t::GLOBAL,
    t::END,
    t::DOWN,
    t::UP,
    t::START_LINK,
]);
const STYLE_PART: KindSet = KindSet::of(&[
    t::NUM,
    t::NODE_STRING,
    t::COLON,
    t::SPACE,
    t::BRKT,
    t::STYLE,
]);
const TEXT_PART: KindSet = KindSet::of(&[t::TEXT, t::TAG_START, t::TAG_END, t::UNICODE_TEXT]);
const EDGE_PART: KindSet = KindSet::of(&[t::EDGE_TEXT, t::UNICODE_TEXT]);
const NONE: KindSet = KindSet::of(&[]);
const LEXER_MODE: KindSet = KindSet::of(&[
    t::TEXT,
    t::EDGE_TEXT,
    t::STR,
    t::MD_STR,
    t::SHAPE_DATA,
    t::CLICK,
    t::CALLBACK_NAME,
    t::CALLBACK_ARGS,
]);
const DIRECTIONS: [&str; 5] = ["TB", "BT", "RL", "LR", "TD"];
const LINE_END: &[u16] = &[kind::NEWLINE, t::SEMI, t::EOF, t::COMMENT];
const LINE_END_SET: KindSet = KindSet::of(LINE_END);
const PARSER_TRIVIA: KindSet = KindSet::of(&[
    kind::COMMENT,
    kind::DIRECTIVE,
    t::CLICK_KEYWORD,
    kind::SPACE,
]);
const BOUNDARY: KindSet = KindSet::of(&[kind::EOF, t::EOF, kind::NEWLINE, t::SEMI, t::COMMENT]);
const STATEMENT_START: &[u16] = &[
    t::STYLE,
    t::LINK_STYLE,
    t::CLASS_DEF,
    t::CLASS,
    t::CLICK,
    t::FLOW,
    t::GLOBAL,
    t::CONNECTOR,
    t::ACC_TITLE,
    t::ACC_DESCR,
    t::NODE_STRING,
];

fn shape_of(k: u16) -> Option<(&'static str, u16, &'static str)> {
    Some(match k {
        t::SQS => ("square", t::SQE, "`]`"),
        t::DOUBLE_CIRCLE_START => ("doublecircle", t::DOUBLE_CIRCLE_END, "`)))`"),
        t::ELLIPSE_START => ("ellipse", t::ELLIPSE_END, "`-)`"),
        t::STADIUM_START => ("stadium", t::STADIUM_END, "`])`"),
        t::SUBROUTINE_START => ("subroutine", t::SUBROUTINE_END, "`]]`"),
        t::CYLINDER_START => ("cylinder", t::CYLINDER_END, "`)]`"),
        t::TAG_END => ("odd", t::SQE, "`]`"),
        _ => return None,
    })
}

const EXPECTED: &[(&str, &[u16])] = &[
    ("`&`", &[t::AMP]),
    ("a link number such as `0`", &[t::NUM]),
    ("a node id", ID_KINDS),
    (
        "a link such as `-->`",
        &[t::LINK, t::START_LINK, t::LINK_ID],
    ),
    (
        "a node shape such as `[text]`",
        &[
            t::SQS,
            t::PS,
            t::DIAMOND_START,
            t::STADIUM_START,
            t::SUBROUTINE_START,
            t::CYLINDER_START,
            t::DOUBLE_CIRCLE_START,
            t::ELLIPSE_START,
            t::TRAP_START,
            t::INV_TRAP_START,
            t::TAG_END,
            t::VERTEX_WITH_PROPS_START,
        ],
    ),
    ("label text", &[t::TEXT, t::TAG_START, t::EDGE_TEXT]),
    ("a quoted string", &[t::STR, t::MD_STR]),
    ("`]`", &[t::SQE]),
    ("`)`", &[t::PE]),
    ("`}`", &[t::DIAMOND_STOP]),
    ("`|`", &[t::PIPE]),
    ("`])`", &[t::STADIUM_END]),
    ("`]]`", &[t::SUBROUTINE_END]),
    ("`)]`", &[t::CYLINDER_END]),
    ("`)))`", &[t::DOUBLE_CIRCLE_END]),
    ("`-)`", &[t::ELLIPSE_END]),
    ("`\\]`", &[t::TRAP_END]),
    ("`/]`", &[t::INV_TRAP_END]),
    ("`:::`", &[t::STYLE_SEPARATOR]),
    (
        "a line break, `;` or a comment",
        &[kind::NEWLINE, t::SEMI, t::COMMENT],
    ),
    ("a space", &[t::SPACE]),
    ("a direction such as `TD` or `LR`", &[t::DIR, t::NO_DIR]),
    ("`agentflow` (or its alias `agentflow-beta`)", &[t::GRAPH]),
    ("`end`", &[t::END]),
    (
        "a statement such as `flow`, `connector`, `style` or `classDef`",
        &[
            t::STYLE,
            t::LINK_STYLE,
            t::CLASS_DEF,
            t::CLASS,
            t::CLICK,
            t::FLOW,
            t::GLOBAL,
            t::CONNECTOR,
            t::ACC_TITLE,
            t::ACC_DESCR,
            t::ACC_DESCR_MULTILINE_VALUE,
            t::DIRECTION_TB,
            t::DIRECTION_BT,
            t::DIRECTION_LR,
            t::DIRECTION_RL,
            t::DIRECTION_TD,
        ],
    ),
    ("`default`", &[t::DEFAULT]),
    ("`interpolate`", &[t::INTERPOLATE]),
    ("`href`", &[t::HREF]),
    ("a link target such as `_blank`", &[t::LINK_TARGET]),
    ("metadata `@{ … }`", &[t::SHAPE_DATA]),
    ("`}`", &[t::SHAPE_DATA_END]),
    ("the end of the text", &[kind::EOF, t::EOF]),
];

/// Human names for `kinds`, deduplicated, in table order, at most five.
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
        [one] => (*one).into(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

fn statement_hint(k: u16) -> Option<&'static str> {
    Some(match k {
        t::STYLE => "write it as `style <node id> <styles>`, e.g. `style A fill:#f9f,stroke:#333`",
        t::CLASS_DEF => "write it as `classDef <name> <styles>`, e.g. `classDef hot fill:#f96`",
        t::CLASS => "write it as `class <node ids> <class name>`, e.g. `class A,B hot`",
        t::LINK_STYLE => {
            "write it as `linkStyle <link numbers or default> <styles>`, e.g. `linkStyle 0,1 stroke:red`"
        }
        t::CLICK => {
            "write it as `click <node id> <callback>` or `click <node id> \"<url>\"`, e.g. `click A \"https://example.com\"`"
        }
        t::CONNECTOR => {
            "write it as `connector <id>`, `connector <id>[title]` or `connector <id>@{ … }`, on its own line"
        }
        _ => return None,
    })
}

/// A fix hint for common slips, from the text found where the error is.
fn hint_for(text: &str) -> Option<&'static str> {
    let core = text.trim_matches(naiad_core::preprocess::is_space);
    let shape = !core.is_empty() && core.chars().all(|c| "-=.<>ox~".contains(c));
    (shape && text.contains(['-', '=', '.', '~']))
        .then_some("agentflow links are written `-->`, `--x` or `-.-`")
}

#[derive(Debug, Clone)]
struct Open {
    start: usize,
    end: usize,
    what: &'static str,
    closer: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameKind {
    Flow,
    Global,
}

impl FrameKind {
    fn name(self) -> &'static str {
        match self {
            FrameKind::Flow => "flow",
            FrameKind::Global => "global",
        }
    }
}

struct Frame {
    kind: FrameKind,
    failed: bool,
    id: Option<LabelRun>,
    title: Option<LabelRun>,
    data: Option<(Option<YamlMap>, (usize, usize))>,
    list: Vec<Item>,
    collect: bool,
    opener: (usize, usize),
}

struct NodeRef {
    name: String,
    mention: String,
}

enum Stmt {
    Nothing,
    Dir(String),
    Value(String),
    Names(Vec<String>),
}

struct Parser<'a> {
    src: &'a [u16],
    src_str: &'a str,
    utf: &'a Utf16,
    view: SourceView,
    directive_at: HashMap<usize, usize>,
    db: AgentflowBuilder,
    ids: AstIds,
    /// Vertices a `style` line made, by name, with that line's AST id, until a node mention
    /// names them.
    styled_only: Vec<(String, String)>,
    tokens: TokenStream,
    i: usize,
    lines: Option<LineIndex>,
    opens: Vec<Open>,
    hint: Option<&'static str>,
    restart_from: Option<usize>,
    last_restart: Option<usize>,
    restarts: usize,
    frames: Vec<Frame>,
    max_depth: f64,
    list: Vec<Item>,
    collect: bool,
}

impl<'a> Parser<'a> {
    fn new(src_str: &'a str, utf: &'a Utf16, pre: &Preprocessed, options: &ParseOptions) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let directive_at = directives.iter().map(|&(s, e)| (e, s)).collect();
        let view = agentflow_source_view(src, body, &directives, options.max_text_size);
        let tokens = significant_tokens(lex(src, body, &view, true), PARSER_TRIVIA);
        Self {
            src,
            src_str,
            utf,
            view,
            directive_at,
            db: AgentflowBuilder::new(BuilderOptions {
                max_edges: options.max_edges,
                max_nodes: options.max_nodes,
                inherit_dir: options.inherit_dir,
            }),
            ids: AstIds::default(),
            styled_only: Vec::new(),
            tokens,
            i: 0,
            lines: None,
            opens: Vec::new(),
            hint: None,
            restart_from: None,
            last_restart: None,
            restarts: 0,
            frames: Vec::new(),
            max_depth: options.max_depth,
            list: Vec::new(),
            collect: false,
        }
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn kind_at(&self, j: usize) -> u16 {
        self.tokens.kind.get(j).copied().unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.i)
    }

    fn start(&self, j: usize) -> usize {
        self.tokens.start.get(j).map_or(0, |&s| s as usize)
    }

    fn end(&self, j: usize) -> usize {
        self.tokens.end.get(j).map_or(0, |&s| s as usize)
    }

    fn raw_at(&self, j: usize) -> String {
        string(&cook(self.src, self.start(j), self.end(j), &self.view))
    }

    fn raw(&self) -> String {
        self.raw_at(self.i)
    }

    fn unit(&self, i: usize) -> u32 {
        cu(self.src, i)
    }

    fn src_starts(&self, at: usize, lit: &str) -> bool {
        starts_with(self.src, at, lit)
    }

    fn tok_start(&self, j: usize) -> usize {
        let s = self.start(j);
        let k = self.kind_at(j);
        if k == t::STR && s > 0 && self.unit(s - 1) == u32::from(b'"') {
            return s - 1;
        }
        if k == t::MD_STR && s >= 2 && self.src_starts(s - 2, "\"`") {
            return s - 2;
        }
        if k == t::CLICK {
            return self.keyword_before(s, "click", false).unwrap_or(s);
        }
        if k == t::ACC_DESCR_MULTILINE_VALUE {
            return self.keyword_before(s, "accDescr", true).unwrap_or(s);
        }
        s
    }

    /// The source start of `word`, then blanks (with `{` and more blanks when `brace`), that
    /// end at `at` in the text v12 lexed.
    fn keyword_before(&self, at: usize, word: &str, brace: bool) -> Option<usize> {
        let view = &self.view;
        let tx = &view.text;
        let mut b = local_offset(view, at);
        while b > 0 && is_space(cu(tx, b - 1)) {
            b -= 1;
        }
        if brace {
            if b == 0 || cu(tx, b - 1) != u32::from(b'{') {
                return None;
            }
            b -= 1;
            while b > 0 && is_space(cu(tx, b - 1)) {
                b -= 1;
            }
        }
        let i = b.checked_sub(word.len())?;
        if !starts_with(tx, i, word) {
            return None;
        }
        match view.runs.as_deref() {
            None => Some(i),
            Some(r) => Some(SourceOffsets::new(r, i).source(i)),
        }
    }

    /// The end of the text before the blanks (and directives) that end at `at`.
    fn blanks_after(&self, from: usize, at: usize) -> usize {
        let mut e = at;
        loop {
            while e > from && matches!(self.unit(e - 1), 32 | 9) {
                e -= 1;
            }
            match self.directive_at.get(&e) {
                Some(&d) if d >= from => e = d,
                _ => return e,
            }
        }
    }

    fn tok_end(&self, j: usize) -> usize {
        let e = self.end(j);
        let k = self.kind_at(j);
        if k == t::STR && self.unit(e) == u32::from(b'"') {
            return e + 1;
        }
        if k == t::MD_STR && self.src_starts(e, "`\"") {
            return e + 2;
        }
        if k == t::END || k == t::GLOBAL {
            return self.blanks_after(self.start(j), e);
        }
        if k == t::ACC_DESCR_MULTILINE_VALUE && self.unit(e) == u32::from(b'}') {
            return e + 1;
        }
        e
    }

    fn range(&self, a: usize) -> (usize, usize) {
        (self.tok_start(a), self.tok_end(a))
    }

    fn span(&self, from: usize) -> (usize, usize) {
        let start = self.tok_start(from);
        (
            start,
            if self.i > from {
                self.tok_end(self.i - 1)
            } else {
                start
            },
        )
    }

    fn run_text(&self, from: usize, to: usize) -> String {
        (from..to).map(|j| self.raw_at(j)).collect()
    }

    fn slice(&self, a: usize, b: usize) -> String {
        string(&self.src[a.min(self.src.len())..b.min(self.src.len())])
    }

    // ---- errors and recovery ----------------------------------------------------------------

    fn error(&mut self, code: &str, message: String, at: (usize, usize)) {
        self.db.error(code, message, at);
    }

    fn line_of(&mut self, at: usize) -> usize {
        let src = self.src;
        self.lines
            .get_or_insert_with(|| LineIndex::new(src))
            .line(at)
            + 1
    }

    fn found(&self, j: usize) -> String {
        let k = self.kind_at(j);
        if k == kind::EOF || k == t::EOF {
            return "the end of the text".into();
        }
        if k == kind::NEWLINE {
            return "a line break".into();
        }
        if k == t::SPACE {
            return "a space".into();
        }
        if k == t::COMMENT {
            return "a comment".into();
        }
        if k == kind::ERROR {
            return format!("the character `{}`", self.raw_at(j));
        }
        let quoted = k == t::STR || k == t::MD_STR;
        let text = if quoted {
            format!(
                "{}{}{}",
                self.slice(self.tok_start(j), self.start(j)),
                self.raw_at(j),
                self.slice(self.end(j), self.tok_end(j))
            )
        } else {
            self.raw_at(j)
        };
        let text = js_trim(&text);
        let units: Vec<u16> = text.encode_utf16().collect();
        if units.len() > 24 {
            format!("`{}…`", string(&units[..24]))
        } else {
            format!("`{text}`")
        }
    }

    fn line_break_after(&self, at: usize) -> usize {
        let mut e = at;
        while e < self.src.len() && !matches!(self.src[e], 10 | 13) {
            e += 1;
        }
        e
    }

    fn boundary_after(&self, at: usize) -> usize {
        let mut e = at;
        while e < self.src.len() && !matches!(self.src[e], 10 | 13 | 59) {
            e += 1;
        }
        e
    }

    fn restart_at(&mut self, at: usize) {
        if self.last_restart.is_none_or(|l| at > l) && at <= self.src.len() && self.restarts < 64 {
            self.restart_from = Some(at);
        }
    }

    /// Reports what was found where one of `want` was expected, then stops the statement.
    fn fail(&mut self, want: &[u16], hint: Option<&str>) -> Stop {
        let k = self.kind();
        let where_ = self.range(self.i);
        let open = self.opens.last().cloned();
        let prev = self.i.checked_sub(1);
        let prev_kind = prev.map_or(kind::EOF, |p| self.kind_at(p));
        if k == kind::EOF
            && (prev_kind == t::STR || prev_kind == t::MD_STR)
            && prev.is_some_and(|p| self.end(p) >= self.src.len())
        {
            let p = prev.unwrap_or(0);
            let q = (self.tok_start(p), self.start(p));
            let line = self.line_of(q.0);
            let message = if prev_kind == t::MD_STR {
                format!(
                    "Unclosed markdown string: the string opened at line {line} has no closing backtick and quote."
                )
            } else {
                format!("Unclosed string: the string opened at line {line} has no closing quote.")
            };
            self.error("UNCLOSED_STRING", message, q);
            let at = self.line_break_after(q.1);
            self.restart_at(at);
            return Stop;
        }
        if let Some(open) = &open {
            let later = k == kind::EOF || self.line_of(where_.0) > self.line_of(open.start);
            if later {
                let got = if k == kind::EOF {
                    String::new()
                } else {
                    let line = self.line_of(where_.0);
                    format!(" before {} at line {line}", self.found(self.i))
                };
                let line = self.line_of(open.start);
                let message = format!(
                    "Unclosed {}: the `{}` at line {line} has no closing {}{got}. Add {} to close it.",
                    open.what,
                    self.slice(open.start, open.end),
                    open.closer,
                    open.closer
                );
                self.error("UNCLOSED", message, (open.start, open.end));
                let at = self.line_break_after(open.end);
                self.restart_at(at);
                return Stop;
            }
        }
        let raw = self.raw();
        let hash = k == kind::ERROR && raw == "#";
        let at = if !self.opens.is_empty() || LEXER_MODE.has(k) || hash {
            self.line_break_after(where_.0)
        } else {
            self.boundary_after(where_.0)
        };
        self.restart_at(at);
        if hash && is_entity(&self.slice(where_.0, where_.0 + 40)) {
            self.error(
                "ENTITY_OUTSIDE_LABEL",
                "Entities such as `#quot;` work only inside labels: put the text in a label, e.g. `A[\"#quot;\"]`.".into(),
                where_,
            );
            return Stop;
        }
        if k == kind::ERROR {
            let why = hint.or_else(|| hint_for(&raw));
            let message = format!(
                "Unexpected character `{raw}`{}.",
                why.map(|w| format!("; {w}")).unwrap_or_default()
            );
            self.error("UNEXPECTED_CHARACTER", message, where_);
            return Stop;
        }
        let names = expected_names(want);
        let mut message = format!(
            "Expected {}, got {}.",
            format_expected(&names),
            self.found(self.i)
        );
        let why = hint
            .map(str::to_owned)
            .or_else(|| self.explain(want, open.is_some()));
        if let Some(why) = why {
            message.pop();
            message.push_str(&format!("; {why}."));
        }
        self.error("UNEXPECTED", message, where_);
        Stop
    }

    fn explain(&self, want: &[u16], in_label: bool) -> Option<String> {
        let k = self.kind();
        let text = self.raw();
        if in_label && text.starts_with(['[', ']', '(', ')', '{', '}', '|']) {
            return Some(
                "to use brackets in a label, put it in quotes, e.g. `A[\"a (b)\"]`".into(),
            );
        }
        if in_label && (k == t::STR || k == t::MD_STR) {
            return Some(
                "to use quotes in a label, quote it all and write them as `#quot;`, e.g. `A[\"say #quot;hi#quot;\"]`"
                    .into(),
            );
        }
        if let Some(h) = hint_for(&text) {
            return Some(h.into());
        }
        if matches!(k, t::END | t::GRAPH | t::FLOW | t::GLOBAL | t::CONNECTOR) {
            let word = js_trim(&text);
            return Some(format!(
                "`{word}` is a keyword: use another node id, and `{word}` as its label if needed, e.g. `X[{word}]`"
            ));
        }
        if want == LINE_END && ID.has(k) {
            return Some("put each statement on its own line, or separate them with `;`".into());
        }
        self.hint.map(str::to_owned)
    }

    /// Skips to the next statement boundary after an error.
    fn recover(&mut self) {
        self.opens.clear();
        let Some(from) = self.restart_from.take() else {
            self.i = skip_to(&self.tokens, self.i, BOUNDARY);
            return;
        };
        self.last_restart = Some(from);
        self.restarts += 1;
        self.tokens = significant_tokens(lex(self.src, from, &self.view, false), PARSER_TRIVIA);
        self.i = 0;
    }

    // ---- token rules ------------------------------------------------------------------------

    fn expect(&mut self, k: u16, also: &[u16]) -> Rule<usize> {
        if self.kind() != k {
            let mut want = vec![k];
            want.extend_from_slice(also);
            return Err(self.fail(&want, None));
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    fn separator(&mut self) -> Rule {
        if !LINE_END_SET.has(self.kind()) {
            return Err(self.fail(LINE_END, None));
        }
        self.i += 1;
        Ok(())
    }

    fn run(&mut self, table: KindSet, want: &[u16]) -> Rule<(String, (usize, usize))> {
        if !table.has(self.kind()) {
            return Err(self.fail(want, None));
        }
        let from = self.i;
        self.i += 1;
        while table.has(self.kind()) {
            self.i += 1;
        }
        Ok((self.run_text(from, self.i), self.span(from)))
    }

    fn id_string(&mut self) -> Rule<(String, (usize, usize))> {
        self.run(ID, &[t::NODE_STRING])
    }

    fn alpha_num(&mut self) -> Rule<(String, (usize, usize))> {
        self.run(ALPHANUM, &[t::NODE_STRING])
    }

    fn label_run(
        &mut self,
        part: KindSet,
        first: KindSet,
        want: &[u16],
        str_type: &'static str,
    ) -> Rule<LabelRun> {
        let from = self.i;
        let k = self.kind();
        let kind = if k == t::STR || k == t::MD_STR {
            if k == t::STR { str_type } else { "markdown" }
        } else if first.has(k) {
            "text"
        } else {
            return Err(self.fail(want, None));
        };
        self.i += 1;
        while part.has(self.kind()) {
            self.i += 1;
        }
        let (start, end) = self.span(from);
        Ok(LabelRun {
            text: self.run_text(from, self.i),
            kind,
            start,
            end,
        })
    }

    fn text(&mut self) -> Rule<LabelRun> {
        self.label_run(TEXT_PART, TEXT_PART, &[t::TEXT, t::STR], "string")
    }

    fn edge_text(&mut self) -> Rule<LabelRun> {
        self.label_run(EDGE_PART, EDGE_PART, &[t::EDGE_TEXT, t::STR], "string")
    }

    fn text_no_tags(&mut self) -> Rule<LabelRun> {
        self.label_run(NO_TAGS, NO_TAGS, &[t::NODE_STRING, t::STR], "text")
    }

    fn open(&mut self, what: &'static str, closer: &'static str) {
        let (start, end) = self.range(self.i);
        self.opens.push(Open {
            start,
            end,
            what,
            closer,
        });
        self.i += 1;
    }

    fn closer(&mut self, k: u16) -> Rule {
        self.expect(k, &[t::TEXT])?;
        self.opens.pop();
        Ok(())
    }

    // ---- metadata ---------------------------------------------------------------------------

    /// `@{ … }`, read as v12 read it: blocks back to back are one, a newline in a string is
    /// `<br/>`, one line is read as `{ … }`, several as block YAML, retried once without the
    /// commas that end a line when that fails. `None` for a block that did not parse.
    fn shape_data(&mut self) -> Rule<(Option<YamlMap>, (usize, usize))> {
        let opener = self.range(self.i);
        self.i += 1;
        let mut built = String::new();
        let mut in_string = false;
        let mut block_opener = opener;
        let close;
        loop {
            while self.kind() == t::SHAPE_DATA {
                let piece = self.raw();
                if piece == "\"" && self.end(self.i) == self.start(self.i) + 1 {
                    in_string = !in_string;
                    built.push_str(&piece);
                } else if in_string {
                    built.push_str(&br_breaks(&piece));
                } else {
                    built.push_str(&piece);
                }
                self.i += 1;
            }
            if self.kind() != t::SHAPE_DATA_END {
                self.opens.push(Open {
                    start: block_opener.0,
                    end: block_opener.1,
                    what: "metadata",
                    closer: "`}`",
                });
                return Err(self.fail(&[t::SHAPE_DATA_END], None));
            }
            let c = self.start(self.i);
            self.i += 1;
            if self.kind() != t::SHAPE_DATA {
                close = c;
                break;
            }
            block_opener = self.range(self.i);
            self.i += 1;
        }
        let whole = (opener.0, close + 1);
        let inner = (opener.1, close);
        let in_place = self.slice(inner.0, inner.1) == built && !built.contains('#');
        let multiline = built.contains('\n');
        let utf = self.utf;
        let mut result = if in_place {
            let (a, b) = if multiline {
                inner
            } else {
                (opener.1 - 1, whole.1)
            };
            parse_yaml_range(self.src_str, utf.byte(a), utf.byte(b), "")
        } else if multiline {
            parse_yaml(&format!("{built}\n"))
        } else {
            parse_yaml(&format!("{{\n{built}\n}}"))
        };
        let mut ranged = in_place;
        let failed = |r: &naiad_core::yaml::YamlResult| {
            r.diagnostics.iter().any(|d| d.severity == Severity::Error)
        };
        if failed(&result) && multiline {
            let stripped = strip_line_trailing_commas(&built);
            if stripped != built {
                let retry = parse_yaml(&format!("{stripped}\n"));
                if !failed(&retry) {
                    result = retry;
                    ranged = false;
                }
            }
        }
        let bad = failed(&result);
        for d in &result.diagnostics {
            let r = if ranged {
                (utf.unit(d.range.start), utf.unit(d.range.end))
            } else {
                whole
            };
            if d.severity == Severity::Error {
                self.db.error("SHAPE_DATA", d.message.clone(), r);
            } else {
                self.db.warn(&d.code, d.message.clone(), r);
            }
        }
        if bad {
            return Ok((None, whole));
        }
        let value = match result.value {
            YamlValue::Map(m) => m,
            _ => Vec::new(),
        };
        Ok((Some(value), whole))
    }

    // ---- vertices and chains ----------------------------------------------------------------

    fn node_ast(&self, name: &str) -> String {
        self.db
            .vertex_ast(name)
            .map_or_else(|| node_id(name), str::to_owned)
    }

    fn vertex(&mut self) -> Rule<NodeRef> {
        let (name, name_range) = self.id_string()?;
        self.styled_only.retain(|(n, _)| *n != name);
        let mention = self.ids.node(&name);
        let shape_from = self.i;
        let mut parts = self.shape()?;
        if parts.ty.is_some() {
            parts.shape_at = Some(self.span(shape_from));
        }
        parts.mention = Some(mention.clone());
        let ast = self.node_ast(&name);
        self.db.add_vertex(&name, &ast, name_range, parts);
        Ok(NodeRef { name, mention })
    }

    fn shape(&mut self) -> Rule<Parts> {
        let k = self.kind();
        if let Some((shape, close, closer)) = shape_of(k) {
            self.open("node label", closer);
            let label = self.text()?;
            self.closer(close)?;
            return Ok(Parts {
                label: Some(label),
                ty: Some(shape.into()),
                ..Parts::default()
            });
        }
        if k == t::PS || k == t::DIAMOND_START {
            let round = k == t::PS;
            let close = if round { t::PE } else { t::DIAMOND_STOP };
            let closer = if round { "`)`" } else { "`}`" };
            self.open("node label", closer);
            if self.kind() != k {
                let label = self.text()?;
                self.closer(close)?;
                return Ok(Parts {
                    label: Some(label),
                    ty: Some(if round { "round" } else { "diamond" }.into()),
                    ..Parts::default()
                });
            }
            self.open("node label", closer);
            let label = self.text()?;
            self.closer(close)?;
            self.closer(close)?;
            return Ok(Parts {
                label: Some(label),
                ty: Some(if round { "circle" } else { "hexagon" }.into()),
                ..Parts::default()
            });
        }
        if k == t::VERTEX_WITH_PROPS_START {
            self.open("node label", "`]`");
            let f = self.expect(t::NODE_STRING, &[])?;
            let field = self.raw_at(f);
            self.expect(t::COLON, &[])?;
            let v = self.expect(t::NODE_STRING, &[])?;
            let value = self.raw_at(v);
            self.expect(t::PIPE, &[])?;
            let label = self.text()?;
            self.closer(t::SQE)?;
            return Ok(Parts {
                label: Some(label),
                ty: Some("rect".into()),
                props: Some((field, value)),
                ..Parts::default()
            });
        }
        if k == t::TRAP_START || k == t::INV_TRAP_START {
            let trap = k == t::TRAP_START;
            self.open(
                "node label",
                if trap {
                    "`\\]` or `/]`"
                } else {
                    "`/]` or `\\]`"
                },
            );
            let label = self.text()?;
            if self.kind() == (if trap { t::INV_TRAP_END } else { t::TRAP_END }) {
                self.i += 1;
                self.opens.pop();
                return Ok(Parts {
                    label: Some(label),
                    ty: Some(if trap { "lean_right" } else { "lean_left" }.into()),
                    ..Parts::default()
                });
            }
            self.closer(if trap { t::TRAP_END } else { t::INV_TRAP_END })?;
            return Ok(Parts {
                label: Some(label),
                ty: Some(if trap { "trapezoid" } else { "inv_trapezoid" }.into()),
                ..Parts::default()
            });
        }
        Ok(Parts::default())
    }

    fn styled_vertex(&mut self) -> Rule<NodeRef> {
        let node = self.vertex()?;
        if self.kind() == t::STYLE_SEPARATOR {
            self.i += 1;
            let (cls, _) = self.id_string()?;
            self.db.set_class(&node.name, &cls);
        }
        Ok(node)
    }

    fn apply_data(&mut self, node: &NodeRef, data: (Option<YamlMap>, (usize, usize))) {
        let ast = self.node_ast(&node.name);
        self.db.add_vertex(
            &node.name,
            &ast,
            data.1,
            Parts {
                data: Some(data.0),
                mention: Some(node.mention.clone()),
                ..Parts::default()
            },
        );
    }

    /// `A`, `A@{…}`, `A & B & …`: the nodes.
    fn node(&mut self) -> Rule<Vec<NodeRef>> {
        let mut nodes = vec![self.styled_vertex()?];
        loop {
            let data = if self.kind() == t::SHAPE_DATA {
                Some(self.shape_data()?)
            } else {
                None
            };
            if self.kind() != t::SPACE {
                if let Some(data) = data {
                    let last = nodes.len() - 1;
                    let node = NodeRef {
                        name: nodes[last].name.clone(),
                        mention: nodes[last].mention.clone(),
                    };
                    self.apply_data(&node, data);
                }
                return Ok(nodes);
            }
            while self.kind() == t::SPACE {
                self.i += 1;
            }
            if self.kind() != t::AMP {
                if data.is_some() {
                    return Err(self.fail(
                        &[t::AMP],
                        Some("after metadata `@{ … }` only `&` and another node may follow on the line"),
                    ));
                }
                return Ok(nodes);
            }
            self.i += 1;
            if self.kind() != t::SPACE {
                return Err(self.fail(&[t::SPACE], None));
            }
            while self.kind() == t::SPACE {
                self.i += 1;
            }
            let next = self.styled_vertex()?;
            if let Some(data) = data {
                let last = nodes.len() - 1;
                let node = NodeRef {
                    name: nodes[last].name.clone(),
                    mention: nodes[last].mention.clone(),
                };
                self.apply_data(&node, data);
            }
            nodes.push(next);
        }
    }

    fn link(&mut self) -> Rule<(LinkInfo, (usize, usize))> {
        let from = self.i;
        let mut id = None;
        if self.kind() == t::LINK_ID {
            id = Some(self.raw());
            self.i += 1;
        }
        if self.kind() == t::LINK {
            let raw = self.raw();
            self.i += 1;
            let mut info = destruct_link(&raw, None);
            if id.is_some() {
                info.id = id;
            }
            if self.kind() == t::PIPE {
                self.open("edge label", "`|`");
                let label = self.text()?;
                info.text = Some((label.text, label.kind));
                self.closer(t::PIPE)?;
                if self.kind() == t::SPACE {
                    self.i += 1;
                }
            }
            return Ok((info, self.span(from)));
        }
        if self.kind() == t::START_LINK {
            let start_text = self.raw();
            let (start, end) = self.range(self.i);
            self.opens.push(Open {
                start,
                end,
                what: "edge label",
                closer: "arrow such as `-->`",
            });
            self.i += 1;
            let label = self.edge_text()?;
            let e = self.expect(t::LINK, &[t::EDGE_TEXT])?;
            let end_text = self.raw_at(e);
            self.opens.pop();
            let mut info = destruct_link(&end_text, Some(&start_text));
            info.text = Some((label.text, label.kind));
            if id.is_some() {
                info.id = id;
            }
            return Ok((info, self.span(from)));
        }
        Err(self.fail(&[t::LINK, t::START_LINK], None))
    }

    /// Nodes joined by links. Returns what v12 collected into an enclosing block.
    fn vertex_statement(&mut self, collect: bool) -> Rule<Vec<String>> {
        let stmt = self.node()?;
        let mut names: Vec<String> = stmt.into_iter().map(|n| n.name).collect();
        let first = names.clone();
        let mut later: Vec<Vec<String>> = Vec::new();
        loop {
            let k = self.kind();
            if k != t::LINK && k != t::START_LINK && k != t::LINK_ID {
                if later.is_empty() {
                    return Ok(first);
                }
                let mut out: Vec<String> = later.into_iter().rev().flatten().collect();
                out.extend(first);
                return Ok(out);
            }
            let (info, link_range) = self.link()?;
            let next = self.node()?;
            let next_names: Vec<String> = next.into_iter().map(|n| n.name).collect();
            let ids = &mut self.ids;
            self.db.add_link(
                &names,
                &next_names,
                &info,
                |a, b| ids.edge(a, b),
                link_range,
            );
            if collect {
                later.push(next_names.clone());
            }
            names = next_names;
        }
    }

    // ---- other statements -------------------------------------------------------------------

    fn style(&mut self) -> Rule<String> {
        if !STYLE_PART.has(self.kind()) {
            return Err(self.fail(&[t::NODE_STRING], None));
        }
        let from = self.i;
        self.i += 1;
        while STYLE_PART.has(self.kind()) {
            self.i += 1;
        }
        Ok(self.run_text(from, self.i))
    }

    fn styles_opt(&mut self) -> Rule<Vec<String>> {
        let mut out = vec![self.style()?];
        while self.kind() == t::COMMA {
            self.i += 1;
            out.push(self.style()?);
        }
        Ok(out)
    }

    fn link_style_statement(&mut self) -> Rule {
        let at = self.i;
        self.i += 1;
        self.expect(t::SPACE, &[])?;
        let mut positions = Vec::new();
        if self.kind() == t::DEFAULT {
            positions.push(self.raw());
            self.i += 1;
        } else {
            let n = self.expect(t::NUM, &[t::DEFAULT])?;
            positions.push(self.raw_at(n));
            while self.kind() == t::COMMA {
                self.i += 1;
                let n = self.expect(t::NUM, &[])?;
                positions.push(self.raw_at(n));
            }
        }
        self.expect(t::SPACE, &[])?;
        if self.kind() != t::INTERPOLATE {
            let styles = self.styles_opt()?;
            let span = self.span(at);
            self.db.update_link(&positions, styles, span);
            return Ok(());
        }
        self.i += 1;
        self.expect(t::SPACE, &[])?;
        let (interpolate, _) = self.alpha_num()?;
        if self.kind() == t::SPACE {
            self.i += 1;
            let styles = self.styles_opt()?;
            let span = self.span(at);
            if self
                .db
                .update_link_interpolate(&positions, &interpolate, span)
            {
                self.db.update_link(&positions, styles, span);
            }
        } else {
            let span = self.span(at);
            self.db
                .update_link_interpolate(&positions, &interpolate, span);
        }
        Ok(())
    }

    fn expect_str(&mut self, also: &[u16]) -> Rule<String> {
        if self.kind() != t::STR {
            let mut want = vec![t::STR];
            want.extend_from_slice(also);
            return Err(self.fail(&want, None));
        }
        Ok(self.label_run(NONE, NONE, &[t::STR], "string")?.text)
    }

    fn click_statement(&mut self) -> Rule {
        let at = self.i;
        let id = self.raw();
        self.i += 1;
        let k = self.kind();
        if k == t::CALLBACK_NAME {
            let name = self.raw();
            self.i += 1;
            let args = if self.kind() == t::CALLBACK_ARGS {
                let a = self.raw();
                self.i += 1;
                Some(a)
            } else {
                None
            };
            return self.callback(&id, at, &name, args.as_deref());
        }
        let url = if k == t::HREF {
            self.i += 1;
            self.expect_str(&[])?
        } else if k == t::STR {
            self.expect_str(&[])?
        } else {
            let (name, _) = self.alpha_num()?;
            return self.callback(&id, at, &name, None);
        };
        if self.kind() != t::SPACE {
            self.db.set_link(&id, &url, None);
            return Ok(());
        }
        self.i += 1;
        if self.kind() == t::LINK_TARGET {
            let target = self.raw();
            self.i += 1;
            self.db.set_link(&id, &url, Some(&target));
            return Ok(());
        }
        let tooltip = self.expect_str(&[t::LINK_TARGET])?;
        if self.kind() == t::SPACE {
            self.i += 1;
            let e = self.expect(t::LINK_TARGET, &[])?;
            let target = self.raw_at(e);
            self.db.set_link(&id, &url, Some(&target));
        } else {
            self.db.set_link(&id, &url, None);
        }
        self.db.set_tooltip(&id, &tooltip);
        Ok(())
    }

    fn callback(&mut self, id: &str, at: usize, name: &str, args: Option<&str>) -> Rule {
        let tooltip = self.tooltip()?;
        let span = self.span(at);
        self.db.set_click_event(id, name, span, args);
        if let Some(tip) = tooltip {
            self.db.set_tooltip(id, &tip);
        }
        Ok(())
    }

    fn tooltip(&mut self) -> Rule<Option<String>> {
        if self.kind() != t::SPACE {
            return Ok(None);
        }
        self.i += 1;
        Ok(Some(self.expect_str(&[])?))
    }

    /// `range` without the blanks around its text.
    fn trimmed(&self, r: (usize, usize)) -> (usize, usize) {
        let written = &self.src[r.0.min(self.src.len())..r.1.min(self.src.len())];
        let mut a = 0;
        while a < written.len() && is_space(u32::from(written[a])) {
            a += 1;
        }
        let mut b = written.len();
        while b > a && is_space(u32::from(written[b - 1])) {
            b -= 1;
        }
        (r.0 + a, r.0 + b)
    }

    /// `connector id`, `connector id[title]`, each with optional metadata: its id.
    fn connector_statement(&mut self) -> Rule<String> {
        self.i += 1;
        self.expect(t::SPACE, &[])?;
        let id = self.text_no_tags()?;
        let mut title = None;
        if self.kind() == t::SQS {
            self.open("connector title", "`]`");
            title = Some(self.text()?);
            self.closer(t::SQE)?;
        }
        let data = if self.kind() == t::SHAPE_DATA {
            Some(self.shape_data()?)
        } else {
            None
        };
        if !LINE_END_SET.has(self.kind()) {
            let want: Vec<u16> = if data.is_some() || title.is_some() {
                LINE_END.to_vec()
            } else {
                [LINE_END, &[t::SQS, t::SHAPE_DATA]].concat()
            };
            return Err(self.fail(&want, None));
        }
        let name = js_trim(&id.text).to_owned();
        let name_range = self.trimmed((id.start, id.end));
        let ast = self.ids.node(&name);
        let sid = self.db.add_connector(
            &name,
            title.as_ref().map_or("", |t| t.text.as_str()),
            &ast,
            name_range,
        );
        if let Some(data) = data
            && !sid.is_empty()
        {
            self.db.add_vertex(
                &sid,
                &ast,
                data.1,
                Parts {
                    data: Some(data.0),
                    ..Parts::default()
                },
            );
        }
        self.separator()?;
        Ok(sid)
    }

    /// One statement. Returns what v12's grammar adds to an enclosing block's list.
    fn statement(&mut self, collect: bool) -> Rule<Stmt> {
        let k = self.kind();
        self.hint = statement_hint(k);
        match k {
            t::STYLE => {
                self.i += 1;
                self.expect(t::SPACE, &[])?;
                let (id, r) = self.id_string()?;
                self.expect(t::SPACE, &[])?;
                let styles = self.styles_opt()?;
                let ast = self.node_ast(&id);
                let known = self.db.vertex_ast(&id).is_some();
                self.db.add_vertex(
                    &id,
                    &ast,
                    r,
                    Parts {
                        styles: Some(styles),
                        ..Parts::default()
                    },
                );
                let stmt = self.ids.statement("style");
                if !known && self.db.vertex_ast(&id).is_some() {
                    self.styled_only.retain(|(n, _)| *n != id);
                    self.styled_only.push((id, stmt));
                }
                self.separator()?;
                Ok(Stmt::Nothing)
            }
            t::LINK_STYLE => {
                self.link_style_statement()?;
                self.separator()?;
                Ok(Stmt::Nothing)
            }
            t::CLASS_DEF => {
                self.i += 1;
                self.expect(t::SPACE, &[])?;
                let (id, _) = self.id_string()?;
                self.expect(t::SPACE, &[])?;
                let styles = self.styles_opt()?;
                self.db.add_class(&id, &styles);
                self.separator()?;
                Ok(Stmt::Nothing)
            }
            t::CLASS => {
                self.i += 1;
                self.expect(t::SPACE, &[])?;
                let (targets, _) = self.id_string()?;
                self.expect(t::SPACE, &[])?;
                let (cls, _) = self.id_string()?;
                self.db.set_class(&targets, &cls);
                self.separator()?;
                Ok(Stmt::Nothing)
            }
            t::CLICK => {
                self.click_statement()?;
                self.separator()?;
                Ok(Stmt::Nothing)
            }
            t::CONNECTOR => Ok(Stmt::Value(self.connector_statement()?)),
            t::DIRECTION_TB
            | t::DIRECTION_BT
            | t::DIRECTION_RL
            | t::DIRECTION_LR
            | t::DIRECTION_TD => {
                self.i += 1;
                Ok(Stmt::Dir(
                    DIRECTIONS[usize::from(k - t::DIRECTION_TB)].into(),
                ))
            }
            t::ACC_TITLE => {
                self.i += 1;
                let v = self.expect(t::ACC_TITLE_VALUE, &[])?;
                let value = js_trim(&self.raw_at(v)).to_owned();
                self.db.set_acc_title(&value);
                Ok(Stmt::Value(value))
            }
            t::ACC_DESCR => {
                self.i += 1;
                let v = self.expect(t::ACC_DESCR_VALUE, &[])?;
                let value = js_trim(&self.raw_at(v)).to_owned();
                self.db.set_acc_description(&value);
                Ok(Stmt::Value(value))
            }
            t::ACC_DESCR_MULTILINE_VALUE => {
                let value = js_trim(&self.raw()).to_owned();
                self.i += 1;
                self.db.set_acc_description(&value);
                Ok(Stmt::Value(value))
            }
            _ => {
                if !ID.has(k) {
                    return Err(self.fail(STATEMENT_START, None));
                }
                let nodes = self.vertex_statement(collect)?;
                self.separator()?;
                Ok(Stmt::Names(nodes))
            }
        }
    }

    // ---- flows, globals and the document ----------------------------------------------------

    /// `flow`, `flow id`, `flow id[title]`, the named ones with optional metadata, then a
    /// separator. A header error still opens the flow.
    fn flow_header(&mut self) -> Rule {
        let from = self.i;
        let opener = self.range(from);
        self.i += 1;
        let mut id = None;
        let mut title = None;
        let mut data = None;
        let mut header = |this: &mut Self| -> Rule {
            if !LINE_END_SET.has(this.kind()) {
                this.expect(t::SPACE, LINE_END)?;
                id = Some(this.text_no_tags()?);
                if this.kind() == t::SQS {
                    this.open("flow title", "`]`");
                    title = Some(this.text()?);
                    this.closer(t::SQE)?;
                }
                if this.kind() == t::SHAPE_DATA {
                    data = Some(this.shape_data()?);
                }
                if !LINE_END_SET.has(this.kind()) {
                    let want: Vec<u16> = if data.is_some() || title.is_some() {
                        LINE_END.to_vec()
                    } else {
                        [LINE_END, &[t::SQS, t::SHAPE_DATA]].concat()
                    };
                    return Err(this.fail(&want, None));
                }
            }
            this.i += 1;
            Ok(())
        };
        let failed = header(self).is_err();
        self.open_frame(FrameKind::Flow, from, opener, id, title, data, failed);
        if failed { Err(Stop) } else { Ok(()) }
    }

    /// `global`, then a separator.
    fn global_header(&mut self) -> Rule {
        let from = self.i;
        let opener = self.range(from);
        self.i += 1;
        let failed = self.separator().is_err();
        self.open_frame(FrameKind::Global, from, opener, None, None, None, failed);
        if failed { Err(Stop) } else { Ok(()) }
    }

    #[allow(clippy::too_many_arguments)]
    fn open_frame(
        &mut self,
        kind: FrameKind,
        from: usize,
        opener: (usize, usize),
        id: Option<LabelRun>,
        title: Option<LabelRun>,
        data: Option<(Option<YamlMap>, (usize, usize))>,
        failed: bool,
    ) {
        let mut at = (
            opener.0,
            if self.i > from {
                self.tok_end(self.i - 1)
            } else {
                opener.1
            },
        );
        if kind == FrameKind::Flow {
            let k = self.kind_at(self.i.wrapping_sub(1));
            if self.i >= 1 && LINE_END_SET.has(k) && self.i - 1 > from {
                at.1 = self.tok_end(self.i - 2);
            }
        } else {
            at = opener;
        }
        self.frames.push(Frame {
            kind,
            failed,
            id,
            title,
            data,
            list: std::mem::take(&mut self.list),
            collect: self.collect,
            opener: at,
        });
        self.collect = true;
        // `===`: a fractional cap never matches.
        if self.frames.len() as f64 == self.max_depth + 1.0 {
            let depth = self.frames.len();
            let max = naiad_core::jsnum::to_string(self.max_depth);
            self.error(
                "DEPTH_LIMIT",
                format!("Flows are nested {depth} deep here, over the limit of {max}. The limit is set by the page or app that renders the diagram."),
                at,
            );
        }
    }

    fn close_frame(&mut self, frame: Frame) {
        let item = match frame.kind {
            FrameKind::Global => {
                let list = std::mem::take(&mut self.list);
                self.db.add_global(&list);
                None
            }
            FrameKind::Flow => Some(self.close_flow(&frame)),
        };
        self.list = frame.list;
        self.collect = frame.collect;
        if self.collect
            && let Some(item) = item
        {
            self.list.push(Item::Str(item));
        }
    }

    fn close_flow(&mut self, frame: &Frame) -> String {
        let list = std::mem::take(&mut self.list);
        let empty_title;
        let title = match (&frame.id, &frame.title) {
            (None, _) => None,
            (Some(_), Some(t)) => Some(t),
            (Some(_), None) => {
                empty_title = LabelRun {
                    text: String::new(),
                    kind: "text",
                    start: frame.opener.0,
                    end: frame.opener.1,
                };
                Some(&empty_title)
            }
        };
        let mut opening = None;
        let ids = &mut self.ids;
        let fid = self
            .db
            .add_flow(frame.id.as_ref(), &list, title, frame.opener, |name| {
                let a = ids.subgraph(name);
                opening = Some(a.clone());
                a
            });
        if let Some((value, range)) = &frame.data {
            let ast = opening.unwrap_or_else(|| self.ids.subgraph(&fid));
            self.db.add_vertex(
                &fid,
                &ast,
                *range,
                Parts {
                    data: Some(value.clone()),
                    ..Parts::default()
                },
            );
        }
        fid
    }

    fn document(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF {
                break;
            }
            let r = if k == t::END {
                self.close_end()
            } else if k == t::SEMI || k == kind::NEWLINE || k == t::SPACE || k == t::EOF {
                if self.collect {
                    let raw = self.raw();
                    self.list.push(Item::Str(raw));
                }
                self.i += 1;
                Ok(())
            } else if k == t::COMMENT {
                self.i += 1;
                Ok(())
            } else if k == t::FLOW {
                self.hint = Some(
                    "write a flow as `flow`, `flow id` or `flow id[title]`, with optional metadata `@{ … }`, on its own line",
                );
                self.flow_header()
            } else if k == t::GLOBAL {
                self.hint = Some(
                    "write `global` on its own line, and the nodes it holds on the lines after it",
                );
                self.global_header()
            } else {
                let collect = self.collect;
                self.statement(collect).map(|item| {
                    if collect {
                        match item {
                            Stmt::Nothing => {}
                            Stmt::Dir(d) => self.list.push(Item::Dir(d)),
                            Stmt::Value(v) => self.list.push(Item::Str(v)),
                            Stmt::Names(n) => {
                                if !n.is_empty() {
                                    self.list.push(Item::Names(n));
                                }
                            }
                        }
                    }
                })
            };
            if r.is_err() {
                self.recover();
            }
        }
        while let Some(frame) = self.frames.pop() {
            if !frame.failed {
                let line = self.line_of(frame.opener.0);
                let name = frame.kind.name();
                self.error(
                    "UNCLOSED_BLOCK",
                    format!("Unclosed {name}: the `{name}` opened at line {line} has no `end`. Add `end` to close it."),
                    frame.opener,
                );
            }
            self.close_frame(frame);
        }
        // A vertex only a `style` line made takes that line's AST id, so its `data-ast` is in the
        // AST.
        for (name, ast) in std::mem::take(&mut self.styled_only) {
            self.db.set_vertex_ast(&name, ast);
        }
    }

    /// `end`: closes the innermost flow or global block.
    fn close_end(&mut self) -> Rule {
        if let Some(frame) = self.frames.pop() {
            self.i += 1;
            self.close_frame(frame);
            return Ok(());
        }
        let at = self.start(self.i);
        self.error(
            "UNEXPECTED_END",
            "Unexpected `end`: there is no open `flow` or `global` to close. Remove it, or add a `flow` above.".into(),
            (at, at + 3),
        );
        self.i += 1;
        Err(Stop)
    }

    fn header(&mut self) {
        loop {
            let k = self.kind();
            if k != t::SPACE && k != kind::NEWLINE && k != t::COMMENT {
                break;
            }
            self.i += 1;
        }
        if self.header_rule().is_err() {
            self.recover();
        }
    }

    fn header_rule(&mut self) -> Rule {
        if self.kind() != t::GRAPH {
            return Err(self.fail(
                &[t::GRAPH],
                Some("an agentflow starts with `agentflow` (or its alias `agentflow-beta`) and an optional direction"),
            ));
        }
        self.i += 1;
        if self.kind() == t::NO_DIR {
            self.i += 1;
            self.db.set_direction("TB");
            return Ok(());
        }
        if self.kind() == kind::ERROR {
            return Err(self.unknown_direction());
        }
        let d = self.expect(t::DIR, &[t::NO_DIR])?;
        let dir = self.raw_at(d);
        let k = self.kind();
        if k == t::SPACE {
            while self.kind() == t::SPACE {
                self.i += 1;
            }
            if self.kind() != kind::NEWLINE {
                return Err(self.fail(&[kind::NEWLINE], None));
            }
        } else if !LINE_END_SET.has(k) || k == t::EOF {
            return Err(self.fail(&[t::SEMI, kind::NEWLINE, t::COMMENT], None));
        }
        self.i += 1;
        self.db.set_direction(&dir);
        Ok(())
    }

    /// The word after the header that is no direction.
    fn unknown_direction(&mut self) -> Stop {
        let mut w = self.start(self.i);
        while w < self.src.len() && is_space(self.unit(w)) {
            w += 1;
        }
        let mut e = w;
        while e < self.src.len() && !is_space(self.unit(e)) {
            e += 1;
        }
        if self.src_starts(w, "%%") {
            let end = self.line_break_after(w);
            self.error(
                "HEADER_COMMENT",
                "A comment cannot follow `agentflow` on its line unless a direction comes first: put the comment on its own line, or write `agentflow TB %% …`.".into(),
                (w, end),
            );
            return Stop;
        }
        let word = self.slice(w, e);
        self.error(
            "UNKNOWN_DIRECTION",
            format!(
                "Unknown direction `{word}`: use TB, TD, BT, LR or RL (or `>`, `<`, `^`, `v`)."
            ),
            (w, e),
        );
        Stop
    }
}

/// `/\n\s*/g` → `<br/>`.
fn br_breaks(piece: &str) -> String {
    let mut out = String::with_capacity(piece.len());
    let mut it = piece.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\n' {
            while it
                .peek()
                .is_some_and(|&n| naiad_core::preprocess::is_space(n))
            {
                it.next();
            }
            out.push_str("<br/>");
        } else {
            out.push(c);
        }
    }
    out
}

/// `/^#\w+;/`.
fn is_entity(s: &str) -> bool {
    let b = s.as_bytes();
    if b.first() != Some(&b'#') {
        return false;
    }
    let mut j = 1;
    while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
        j += 1;
    }
    j > 1 && b.get(j) == Some(&b';')
}
