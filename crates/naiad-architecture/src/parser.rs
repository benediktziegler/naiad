// Ported from @mermaid-js/diagram-architecture 13.0.0-beta.4, `src/parser/parser.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Architecture parser: recursive descent over the lexer's significant tokens, producing an
//! [`ArchitectureModel`] and diagnostics. The grammar is v12's `architecture.langium` (with
//! `arch.langium` and `common.langium`):
//!
//! ```text
//! Architecture: NEWLINE* ("architecture" | "architecture-beta") (NEWLINE | TitleAndAccessibilities | Statement)*
//! Group:     "group" ID ARCH_ICON? ARCH_TITLE? ("in" ID)? EOL
//! Service:   "service" ID (STRING | ARCH_ICON)? ARCH_TITLE? ("in" ID)? EOL
//! Junction:  "junction" ID ("in" ID)? EOL
//! Edge:      ID ARROW_GROUP? ":" ARROW_DIRECTION ARROW_INTO? ("--" | "-" ARCH_TITLE "-")
//!            ARROW_INTO? ARROW_DIRECTION ":" ID ARROW_GROUP? EOL
//! Alignment: "align" ("row" | "column") ID ID+ EOL
//! TitleAndAccessibilities: ((ACC_DESCR | ACC_TITLE | TITLE) EOL)+     EOL: NEWLINE+ | EOF
//! ```
//!
//! so it accepts and rejects what v12's parser does. The model is then built as v12's DB built
//! it (`crate::normalise`). Unlike v12 the parser does not stop at the first error: it reports
//! it, skips to the next line break and carries on.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use (the AST ids are kept).

use std::collections::{HashMap, HashSet};

use naiad_core::parser_kit::{
    AstIds, LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, is_space, kind,
    significant_tokens, source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::convert::{
    acc_descr_value, acc_title_value, icon_value, is_markdown_string, label_value, string_value,
    title_value,
};
use crate::lexer::lex;
use crate::model::{AlignDirection, ArchitectureModel, Side};
use crate::normalise::{
    self, AlignNode, EdgeNode, EndNode, GroupNode, JunctionNode, Name, Parts, ServiceNode,
};
use crate::tokens as t;

const HEADER: &str = "architecture";
/// The message for a second header, or `architecture` where a statement starts.
const ONE_HEADER: &str = "a diagram has one `architecture` (or `architecture-beta`), at its start";

/// Whether `src` is an architecture diagram, as v12's detector saw the text
/// (`/^\s*architecture/`, case-sensitive, no boundary): after the front matter, with
/// directives cut out of the header (`archi%%{init: {}}%%tecture-beta` is detected). A bare
/// `architecture` is detected and parsed (D812); an invalid header such as
/// `architecture-betax` is detected too and then rejected by the parser, as in v12.
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    let mut at = diagram_start(src, pre).min(src.len());
    let mut text = String::new();
    for d in &pre.directives {
        let (start, end) = (d.range.start.min(src.len()), d.range.end.min(src.len()));
        if end <= at {
            continue;
        }
        if text.len() + start.saturating_sub(at) >= HEADER.len() {
            break;
        }
        if start > at {
            text.push_str(&src[at..start]);
        }
        at = end;
    }
    text.push_str(&src[at..]);
    text.starts_with(HEADER)
}

/// A kind no token has: "an edge" in messages, where the parser tests for an `ID`.
const EDGE: u16 = u16::MAX - 1;
const TEXT: [u16; 3] = [t::TITLE, t::ACC_TITLE, t::ACC_DESCR];
const KEYWORD_STARTS: [u16; 4] = [t::SERVICE, t::GROUP, t::JUNCTION, t::ALIGN];
/// What the parser tests at the start of a statement, and how messages name it.
const DOC: [u16; 10] = [
    t::SERVICE,
    t::GROUP,
    t::JUNCTION,
    t::ALIGN,
    t::ID,
    t::TITLE,
    t::ACC_TITLE,
    t::ACC_DESCR,
    kind::NEWLINE,
    kind::EOF,
];
const DOC_NAMES: [u16; 10] = [
    t::SERVICE,
    t::GROUP,
    t::JUNCTION,
    t::ALIGN,
    EDGE,
    t::TITLE,
    t::ACC_TITLE,
    t::ACC_DESCR,
    kind::NEWLINE,
    kind::EOF,
];
const HEAD: [u16; 3] = [t::ARCHITECTURE, t::ARCHITECTURE_BETA, kind::NEWLINE];
const LINE_END: [u16; 2] = [kind::NEWLINE, kind::EOF];
const AFTER_GROUP_ID: [u16; 5] = [t::ICON, t::LABEL, t::IN, kind::NEWLINE, kind::EOF];
const AFTER_SERVICE_ID: [u16; 6] = [
    t::STRING,
    t::ICON,
    t::LABEL,
    t::IN,
    kind::NEWLINE,
    kind::EOF,
];
const AFTER_ICON: [u16; 4] = [t::LABEL, t::IN, kind::NEWLINE, kind::EOF];
const AFTER_LABEL: [u16; 3] = [t::IN, kind::NEWLINE, kind::EOF];
const AFTER_LHS_ID: [u16; 2] = [t::ARROW_GROUP, t::COLON];
const AFTER_LHS_SIDE: [u16; 3] = [t::ARROW_INTO, t::DASH_DASH, t::DASH];
const AFTER_ARROW: [u16; 2] = [t::ARROW_INTO, t::DIRECTION];
const AFTER_RHS_ID: [u16; 3] = [t::ARROW_GROUP, kind::NEWLINE, kind::EOF];
const AFTER_MEMBER: [u16; 3] = [t::ID, kind::NEWLINE, kind::EOF];
const JUNCTION_PARENT: [u16; 3] = [t::IN, kind::NEWLINE, kind::EOF];
/// Word keywords: none of them can be an id (a longer word can). `architecture` is one only as
/// the first word of the text, so it is never met where an id is meant (D902).
const KEYWORD_KINDS: [u16; 8] = [
    t::ARCHITECTURE_BETA,
    t::JUNCTION,
    t::SERVICE,
    t::COLUMN,
    t::GROUP,
    t::ALIGN,
    t::ROW,
    t::IN,
];

type Table = [(&'static str, &'static [u16])];

/// Human names for what the parser expects.
const EXPECTED: &Table = &[
    (
        "`architecture` or `architecture-beta`",
        &[t::ARCHITECTURE, t::ARCHITECTURE_BETA],
    ),
    ("`service`, `group`, `junction` or `align`", &KEYWORD_STARTS),
    ("an edge such as `a:R -- L:b`", &[EDGE]),
    ("`title`, `accTitle:` or `accDescr`", &TEXT),
    ("an id such as `db`", &[t::ID]),
    ("an icon such as `(database)`", &[t::ICON]),
    ("a text icon such as `\"API\"`", &[t::STRING]),
    ("a label such as `[Database]`", &[t::LABEL]),
    ("`in` and a group", &[t::IN]),
    ("`row` or `column`", &[t::ROW, t::COLUMN]),
    ("`{group}`", &[t::ARROW_GROUP]),
    ("`:`", &[t::COLON]),
    ("a side, `L`, `R`, `T` or `B`", &[t::DIRECTION]),
    ("an arrowhead, `<` or `>`", &[t::ARROW_INTO]),
    ("`--` or a label such as `-[label]-`", &[t::DASH_DASH]),
    ("`-`", &[t::DASH]),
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

/// Parses an architecture diagram. Never fails: problems are error diagnostics. Without
/// `pre`, the source is preprocessed here and the preprocessor's diagnostics are among the
/// ones returned, in source order with the rest.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (ArchitectureModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: `maxNodes` caps the groups,
/// services and junctions, `maxEdges` the edges, `maxDepth` the group nesting (#721).
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &naiad_core::limits::Limits,
) -> (ArchitectureModel, Vec<Diagnostic>) {
    let owned;
    let (pre, own) = match pre {
        Some(p) => (p, false),
        None => {
            owned = preprocess(src);
            (&owned, true)
        }
    };
    let utf = Utf16::new(src);
    let mut p = ArchitectureParser::new(&utf, pre);
    p.statement(ArchitectureParser::header);
    p.document();
    let mut found = std::mem::take(&mut p.diags);
    let parts = Parts {
        groups: std::mem::take(&mut p.groups),
        services: std::mem::take(&mut p.services),
        junctions: std::mem::take(&mut p.junctions),
        edges: std::mem::take(&mut p.edges),
        alignments: std::mem::take(&mut p.alignments),
        broken: std::mem::take(&mut p.broken),
        title: std::mem::take(&mut p.title),
        title_ast: p.title_ast.take(),
        acc_title: std::mem::take(&mut p.acc_title),
        acc_descr: std::mem::take(&mut p.acc_descr),
        front_matter_title: pre.front_matter.as_ref().and_then(|f| f.title.clone()),
    };
    let mut model = normalise::normalise(parts, &mut found);
    check_limits(&p.statements, &model, limits, &mut found);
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
    let diagnostics: Vec<Diagnostic> = diagnostics.into_iter().map(|(_, d)| d).collect();
    model.warnings = diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Warning)
        .map(|d| d.code.clone())
        .collect();
    (model, diagnostics)
}

/// The integrator's limits (#721): each cap once, at the first statement over it, read from the
/// statements in source order once the model is built, and only those the model kept (a
/// declaration v12's checks refused counts for nothing). Depth 0 is a top-level group, service
/// or junction; one `in` a group sits one deeper than the group.
fn check_limits(
    statements: &[(String, (usize, usize))],
    model: &ArchitectureModel,
    limits: &naiad_core::limits::Limits,
    found: &mut Vec<Found>,
) {
    use naiad_core::limits::{depth_breach, limit_breach};
    // A parent group is declared before its child (v12's check), so one pass finds every depth.
    let mut group_depth: HashMap<&str, usize> = HashMap::new();
    let mut depths: HashMap<&str, usize> = HashMap::new();
    let depth_in = |group_depth: &HashMap<&str, usize>, parent: &Option<String>| match parent {
        None => 0,
        Some(p) => group_depth.get(p.as_str()).copied().unwrap_or(0) + 1,
    };
    for g in &model.groups {
        let d = depth_in(&group_depth, &g.parent);
        depths.insert(&g.ast_id, d);
        group_depth.insert(&g.id, d);
    }
    for s in &model.services {
        depths.insert(&s.ast_id, depth_in(&group_depth, &s.parent));
    }
    for j in &model.junctions {
        depths.insert(&j.ast_id, depth_in(&group_depth, &j.parent));
    }
    let edges: HashSet<&str> = model.edges.iter().map(|e| e.ast_id.as_str()).collect();
    let (mut nodes, mut links) = (0, 0);
    let mut deep = None;
    for (id, range) in statements {
        if let Some(&depth) = depths.get(id.as_str()) {
            if deep.is_none() && depth as f64 > limits.max_depth {
                deep = Some((depth, *range));
            }
            nodes += 1;
            let what = "groups, services and junctions";
            if let Some(m) = limit_breach(nodes, limits.max_nodes, what) {
                found.push(("NODE_LIMIT", Severity::Error, m, *range));
            }
        } else if edges.contains(id.as_str()) {
            links += 1;
            if let Some(m) = limit_breach(links, limits.max_edges, "edges") {
                found.push(("EDGE_LIMIT", Severity::Error, m, *range));
            }
        }
    }
    if let Some((depth, range)) = deep {
        let m = depth_breach(depth, limits.max_depth);
        found.push(("DEPTH_LIMIT", Severity::Error, m, range));
    }
}

/// A diagnostic in UTF-16 units: code, severity, message and range.
pub(crate) type Found = (&'static str, Severity, String, (usize, usize));

/// Thrown inside the parser after a diagnostic is recorded; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

struct ArchitectureParser<'a> {
    src: &'a [u16],
    view: SourceView,
    tokens: TokenStream,
    i: usize,
    diags: Vec<Found>,
    lines: Option<LineIndex>,
    ids: AstIds,
    /// Mentions per id base (`service:a`, `title`, …), for the `@n` suffixes.
    mentions: HashMap<String, usize>,
    groups: Vec<GroupNode>,
    services: Vec<ServiceNode>,
    junctions: Vec<JunctionNode>,
    edges: Vec<EdgeNode>,
    /// The declarations and edges that parsed: AST id and statement range, in source order.
    statements: Vec<(String, (usize, usize))>,
    alignments: Vec<AlignNode>,
    /// The id the declaration being read declares, once read.
    declaring: Option<String>,
    /// The index of the token the current statement starts with.
    statement_start: usize,
    /// The kind of the token the current statement starts with.
    statement_kind: u16,
    /// Ids declared by a statement with a syntax error.
    broken: HashSet<String>,
    /// The last in-text value of each (v12's Langium assignments: the last one wins).
    title: String,
    title_ast: Option<String>,
    acc_title: String,
    acc_descr: String,
}

impl<'a> ArchitectureParser<'a> {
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
            ids: AstIds::default(),
            mentions: HashMap::new(),
            groups: Vec::new(),
            services: Vec::new(),
            junctions: Vec::new(),
            edges: Vec::new(),
            statements: Vec::new(),
            alignments: Vec::new(),
            declaring: None,
            statement_start: 0,
            statement_kind: kind::EOF,
            broken: HashSet::new(),
            title: String::new(),
            title_ast: None,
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

    /// The kind `back` tokens before the cursor (EOF before the first).
    fn kind_back(&self, back: usize) -> u16 {
        self.i
            .checked_sub(back)
            .map_or(kind::EOF, |j| self.kind_at(j))
    }

    fn range(&self, j: usize) -> (usize, usize) {
        (
            self.tokens.start.get(j).map_or(0, |&s| s as usize),
            self.tokens.end.get(j).map_or(0, |&s| s as usize),
        )
    }

    /// Where the statement that started at `start` ends: the token before the cursor.
    fn span(&self, start: usize) -> (usize, usize) {
        (start, self.range(self.i - 1).1)
    }

    /// A token's text as v12's lexer read it (removed spans dropped, entities decoded).
    fn raw(&self, j: usize) -> String {
        let (s, e) = self.range(j);
        string(&cook(self.src, s, e, &self.view))
    }

    /// Whether the current token is `k`; consumes it if so.
    fn accept(&mut self, k: u16) -> Option<usize> {
        if self.kind() == k {
            self.i += 1;
            Some(self.i - 1)
        } else {
            None
        }
    }

    /// Consumes a token of `k` and returns its index, or fails with `want` expected.
    fn expect(&mut self, k: u16, want: &[u16]) -> Rule<usize> {
        if self.kind() != k {
            return self.fail(want, None);
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    /// `base`, then `base@2`, `base@3`, … per mention of a kept statement.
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
        if self.kind() == t::ID && self.i == self.statement_start {
            self.accessibility_name(at)?;
        }
        let shown = if want == DOC { &DOC_NAMES[..] } else { want };
        let why = match hint {
            Some(h) => Some(h.to_owned()),
            None => self.explain(want),
        };
        let message = format!(
            "Expected {}, got {}{}.",
            format_expected(&names(shown)),
            self.found(),
            why.map(|w| format!("; {w}")).unwrap_or_default()
        );
        self.error("UNEXPECTED", message, at);
        Err(Stop)
    }

    /// Text no token rule matched: an unclosed text icon or label, or stray characters.
    fn bad_characters(&mut self, at: (usize, usize)) {
        let text = self.raw(self.i);
        let line = self.line_of(at.0);
        let c = text.chars().next();
        if let Some(q) = c.filter(|&c| c == '"' || c == '\'') {
            self.error(
                "UNCLOSED_STRING",
                format!(
                    "Unclosed text icon: the `{q}` at line {line} has no closing `{q}`. Add `{q}` \
                     after the text."
                ),
                at,
            );
            return;
        }
        if c == Some('[') {
            // The rest of the source line after the `[`.
            let rest: Vec<u16> = self
                .src
                .get(at.0 + 1..)
                .unwrap_or(&[])
                .iter()
                .copied()
                .take_while(|&u| u != 10 && u != 13)
                .collect();
            let close = rest.iter().position(|&u| u == u16::from(b']'));
            let open = rest.iter().position(|&u| u == u16::from(b'['));
            if close == Some(0) {
                self.error(
                    "UNEXPECTED_CHARACTER",
                    "Unexpected `[]`; a label has text between its brackets, such as `[Database]`."
                        .into(),
                    at,
                );
                return;
            }
            let Some(close) = close else {
                self.error(
                    "UNCLOSED_LABEL",
                    format!(
                        "Unclosed label: the `[` at line {line} has no closing `]` on its line. \
                         Add `]` after the label."
                    ),
                    at,
                );
                return;
            };
            if open.is_some_and(|o| o < close) {
                self.error(
                    "UNEXPECTED_CHARACTER",
                    "Unexpected `[`; a label cannot hold `[` or `]` unless it is quoted, such as \
                     `[\"a [b] c\"]`."
                        .into(),
                    at,
                );
                return;
            }
        }
        let (head, cut) = first_24(&text);
        let shown = if cut { format!("{head}…") } else { head };
        let why = match c {
            Some('(') => {
                "; an icon is a name in parentheses, with no blanks, such as `(database)` or `(logos:aws)`".to_owned()
            }
            Some('{') => "; `{group}` is written as is, in lower case and with no blanks".to_owned(),
            Some(';') => {
                "; `;` does not end a statement in an architecture diagram: start a new line"
                    .to_owned()
            }
            Some(c @ (']' | ')')) => {
                format!("; `{c}` closes a label or an icon that was not opened")
            }
            Some(c) if c as u32 > 0x7f || c == '.' => {
                "; an id is ASCII letters, digits, `_` and `-`: put other text in a label, such as `[Café]`".to_owned()
            }
            _ => String::new(),
        };
        self.error(
            "UNEXPECTED_CHARACTER",
            format!("Unexpected character `{shown}`{why}."),
            at,
        );
    }

    /// `accDescr` or `accTitle` read as an id: no `:` after it, or a `{` with no `}`. Fails
    /// when it reported one.
    fn accessibility_name(&mut self, at: (usize, usize)) -> Rule {
        let word = self.raw(self.i);
        if word != "accDescr" && word != "accTitle" {
            return Ok(());
        }
        if word == "accDescr" {
            let rest = self.src.get(at.1..).unwrap_or(&[]);
            let brace = rest
                .iter()
                .find(|&&u| !is_space(u32::from(u)))
                .is_some_and(|&u| u == u16::from(b'{'));
            if brace {
                let line = self.line_of(at.0);
                self.error(
                    "UNCLOSED_ACC_DESCR",
                    format!(
                        "Unclosed accessible description: the `accDescr {{` at line {line} has \
                         no closing `}}`. Write `accDescr {{ … }}` or `accDescr: …`."
                    ),
                    at,
                );
                return Err(Stop);
            }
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
        Err(Stop)
    }

    /// Why the current token does not fit, when there is something to say.
    fn explain(&self, want: &[u16]) -> Option<String> {
        let k = self.kind();
        if k == t::ARCHITECTURE_BETA {
            return Some(ONE_HEADER.into());
        }
        if want == DOC {
            return if k == t::DIRECTION {
                self.not_an_id()
            } else {
                None
            };
        }
        (if want.contains(&t::ID) {
            self.not_an_id()
        } else {
            None
        })
        .or_else(|| self.explain_edge(want))
        .or_else(|| self.explain_declaration(want))
    }

    /// [`Self::explain`] inside an edge.
    fn explain_edge(&self, want: &[u16]) -> Option<String> {
        let k = self.kind();
        let prev = self.kind_back(1);
        if want.contains(&t::DIRECTION) && k == t::ID {
            return Some(not_a_side(&self.raw(self.i)));
        }
        if k == t::ID && prev == t::DIRECTION && self.glued(self.i - 1) {
            return Some(not_a_side(&(self.raw(self.i - 1) + &self.raw(self.i))));
        }
        if want == AFTER_LHS_ID {
            return Some("a line that starts with an id is an edge, such as `a:R -- L:b`; other statements start with `service`, `group`, `junction` or `align`".into());
        }
        let arrow = want.contains(&t::DASH)
            || ((want.contains(&t::DIRECTION) || want.contains(&t::LABEL)) && prev == t::DASH);
        if arrow {
            return Some(
                "an edge is `--` with optional arrowheads (`-->`, `<--`, `<-->`), or `-[label]-`"
                    .into(),
            );
        }
        if k == t::ID && want == AFTER_RHS_ID {
            return Some("an edge joins two ids: write each edge on its own line".into());
        }
        None
    }

    /// [`Self::explain`] inside a `service`, `junction` or `group` statement.
    fn explain_declaration(&self, want: &[u16]) -> Option<String> {
        let k = self.kind();
        let statement = self.statement_kind;
        if statement == t::JUNCTION && matches!(k, t::LABEL | t::ICON | t::STRING) {
            return Some("a junction has no icon or label: it is drawn as nothing".into());
        }
        if statement == t::GROUP && k == t::STRING {
            return Some("a group's icon is a name in parentheses, such as `(cloud)`".into());
        }
        if k == t::ID && self.kind_back(1) == t::ID && self.kind_back(2) == t::IN {
            return Some("a service, junction or group is in one group".into());
        }
        if k == t::LABEL && want.contains(&t::IN) {
            return Some("the label comes before `in`".into());
        }
        if k == t::ICON && want.contains(&t::LABEL) {
            return Some("a service has one icon or text icon".into());
        }
        if (k == t::ICON || k == t::STRING) && want.contains(&t::IN) {
            return Some("the icon comes before the label and `in`".into());
        }
        if k == t::ID && want.contains(&t::IN) {
            return Some(format!(
                "to put it in a group, write `in {}`",
                self.raw(self.i)
            ));
        }
        None
    }

    /// Why the current token (where an id is expected) is not one.
    fn not_an_id(&self) -> Option<String> {
        let k = self.kind();
        let raw = self.raw(self.i);
        let word = js_trim(&raw);
        if k == t::DIRECTION {
            let whole = if self.kind_at(self.i + 1) == t::ID && self.glued(self.i) {
                format!("{word}{}", self.raw(self.i + 1))
            } else {
                word.to_owned()
            };
            if whole == word {
                return Some(format!(
                    "`{word}` is a side, and an id cannot be one: rename it"
                ));
            }
            return Some(format!(
                "an id cannot start with a capital `L`, `R`, `T` or `B`, which reads as a side: rename `{whole}`, such as `{}`",
                whole.to_lowercase()
            ));
        }
        if KEYWORD_KINDS.contains(&k) {
            return Some(format!(
                "`{word}` is a keyword, and an id cannot be one: rename it, such as `{word}1`"
            ));
        }
        if k == t::TITLE {
            let next = if self.glued(self.i) && self.kind_at(self.i + 1) == t::ID {
                self.raw(self.i + 1)
            } else {
                String::new()
            };
            return Some(format!(
                "an id cannot start with `title`, which starts a title: rename `title{next}`"
            ));
        }
        None
    }

    /// Whether the token at `j` is a line break or the end of the text.
    fn ends_line(&self, j: usize) -> bool {
        matches!(self.kind_at(j), kind::NEWLINE | kind::EOF)
    }

    /// Whether the token at `j` ends where the next one starts.
    fn glued(&self, j: usize) -> bool {
        j + 1 < self.tokens.kind.len()
            && self.tokens.end.get(j).copied() == self.tokens.start.get(j + 1).copied()
    }

    /// Skips to the line break that ends the statement after an error.
    fn recover(&mut self) {
        while !matches!(self.kind(), kind::EOF | kind::NEWLINE) {
            self.i += 1;
        }
    }

    /// Runs one statement rule; on failure, recovers.
    fn statement(&mut self, rule: impl FnOnce(&mut Self) -> Rule) {
        self.declaring = None;
        self.statement_kind = self.kind();
        self.statement_start = self.i;
        if rule(self).is_err() {
            if let Some(id) = self.declaring.take() {
                self.broken.insert(id);
            }
            self.recover();
        }
    }

    // ---- rules ------------------------------------------------------------------------------

    /// `NEWLINE* ("architecture" | "architecture-beta")` (D812).
    fn header(&mut self) -> Rule {
        while self.accept(kind::NEWLINE).is_some() {}
        let _ = HEAD;
        if self.kind() != t::ARCHITECTURE && self.kind() != t::ARCHITECTURE_BETA {
            return self.fail(
                &[t::ARCHITECTURE, t::ARCHITECTURE_BETA],
                Some("an architecture diagram starts with `architecture` or `architecture-beta`"),
            );
        }
        self.i += 1;
        Ok(())
    }

    /// `(NEWLINE | TitleAndAccessibilities | Statement)* EOF`
    fn document(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF {
                return;
            }
            if k == kind::NEWLINE {
                self.i += 1;
                continue;
            }
            self.statement(|p| match k {
                t::TITLE | t::ACC_TITLE | t::ACC_DESCR => p.text(k),
                t::GROUP => p.group(),
                t::SERVICE => p.service(),
                t::JUNCTION => p.junction(),
                t::ALIGN => p.alignment(),
                t::ID => {
                    // `architecture` alone on its line is an id (D902), but reads as a second header.
                    if p.raw(p.i) == "architecture" && p.ends_line(p.i + 1) {
                        return p.fail(&DOC, Some(ONE_HEADER));
                    }
                    p.edge()
                }
                _ => p.fail(&DOC, None),
            });
        }
    }

    /// `EOL: NEWLINE+ | EOF` (the loop takes the line breaks after the first).
    fn eol(&mut self, want: &[u16]) -> Rule {
        match self.kind() {
            kind::EOF => Ok(()),
            kind::NEWLINE => {
                self.i += 1;
                Ok(())
            }
            _ => self.fail(want, None),
        }
    }

    /// An `ID`, as a name.
    fn name(&mut self) -> Rule<Name> {
        let j = self.expect(t::ID, &[t::ID])?;
        Ok(Name {
            value: self.raw(j),
            range: self.range(j),
        })
    }

    /// A declaration's id: a name, recorded as the id being declared.
    fn declared(&mut self) -> Rule<Name> {
        let name = self.name()?;
        self.declaring = Some(name.value.clone());
        Ok(name)
    }

    /// An optional token of `k`, converted.
    fn optional(&mut self, k: u16, convert: fn(&str) -> String) -> Option<String> {
        self.accept(k).map(|j| convert(&self.raw(j)))
    }

    /// [`Self::optional`] for a label or text icon: marked when written as a markdown string.
    fn marked(&mut self, k: u16, convert: fn(&str) -> String) -> (Option<String>, bool) {
        match self.accept(k) {
            Some(j) => {
                let raw = self.raw(j);
                (Some(convert(&raw)), is_markdown_string(&raw))
            }
            None => (None, false),
        }
    }

    /// `("in" ID)?`
    fn parent(&mut self) -> Rule<Option<Name>> {
        if self.accept(t::IN).is_none() {
            return Ok(None);
        }
        self.name().map(Some)
    }

    /// `"group" ID ARCH_ICON? ARCH_TITLE? ("in" ID)? EOL`
    fn group(&mut self) -> Rule {
        let start = self.range(self.i).0;
        self.i += 1;
        let name = self.declared()?;
        let mut want: &[u16] = &AFTER_GROUP_ID;
        let icon = self.optional(t::ICON, icon_value);
        if icon.is_some() {
            want = &AFTER_ICON;
        }
        let (label, label_markdown) = self.marked(t::LABEL, label_value);
        if label.is_some() {
            want = &AFTER_LABEL;
        }
        let parent = self.parent()?;
        if parent.is_some() {
            want = &LINE_END;
        }
        let range = self.span(start);
        self.eol(want)?;
        let ast = self.mention(format!("group:{}", name.value));
        self.statements.push((ast.clone(), range));
        self.groups.push(GroupNode {
            ast,
            name,
            icon,
            label,
            label_markdown,
            parent,
        });
        Ok(())
    }

    /// `"service" ID (STRING | ARCH_ICON)? ARCH_TITLE? ("in" ID)? EOL`
    fn service(&mut self) -> Rule {
        let start = self.range(self.i).0;
        self.i += 1;
        let name = self.declared()?;
        let mut want: &[u16] = &AFTER_SERVICE_ID;
        let (icon_text, icon_text_markdown) = self.marked(t::STRING, string_value);
        let icon = if icon_text.is_some() {
            None
        } else {
            self.optional(t::ICON, icon_value)
        };
        if icon_text.is_some() || icon.is_some() {
            want = &AFTER_ICON;
        }
        let (label, label_markdown) = self.marked(t::LABEL, label_value);
        if label.is_some() {
            want = &AFTER_LABEL;
        }
        let parent = self.parent()?;
        if parent.is_some() {
            want = &LINE_END;
        }
        let range = self.span(start);
        self.eol(want)?;
        let ast = self.mention(format!("service:{}", name.value));
        self.statements.push((ast.clone(), range));
        self.services.push(ServiceNode {
            ast,
            name,
            icon,
            icon_text,
            icon_text_markdown,
            label,
            label_markdown,
            parent,
        });
        Ok(())
    }

    /// `"junction" ID ("in" ID)? EOL`
    fn junction(&mut self) -> Rule {
        let start = self.range(self.i).0;
        self.i += 1;
        let name = self.declared()?;
        let parent = self.parent()?;
        let range = self.span(start);
        self.eol(if parent.is_some() {
            &LINE_END
        } else {
            &JUNCTION_PARENT
        })?;
        let ast = self.mention(format!("junction:{}", name.value));
        self.statements.push((ast.clone(), range));
        self.junctions.push(JunctionNode { ast, name, parent });
        Ok(())
    }

    /// `ID ARROW_GROUP? ":" ARROW_DIRECTION ARROW_INTO? ("--" | "-" ARCH_TITLE "-")
    /// ARROW_INTO? ARROW_DIRECTION ":" ID ARROW_GROUP? EOL`
    fn edge(&mut self) -> Rule {
        // `accTitle` with no `:` or an unclosed `accDescr {` lexes as an id; followed by
        // `{group}` or `:` it is an edge's left id, as in v12.
        let next = self.kind_at(self.i + 1);
        if next != t::ARROW_GROUP && next != t::COLON {
            let at = self.range(self.i);
            self.accessibility_name(at)?;
        }
        let lhs_name = self.name()?;
        let lhs_group = self.accept(t::ARROW_GROUP).map(|j| self.range(j));
        let colon_want: &[u16] = if lhs_group.is_some() {
            &[t::COLON]
        } else {
            &AFTER_LHS_ID
        };
        self.expect(t::COLON, colon_want)?;
        let lhs_side = self.side(&[t::DIRECTION])?;
        let lhs_into = self.accept(t::ARROW_INTO).is_some();
        let mut label = None;
        let mut label_markdown = false;
        if self.accept(t::DASH_DASH).is_none() {
            let dash_want: &[u16] = if lhs_into {
                &[t::DASH_DASH, t::DASH]
            } else {
                &AFTER_LHS_SIDE
            };
            self.expect(t::DASH, dash_want)?;
            let j = self.expect(t::LABEL, &[t::LABEL])?;
            let raw = self.raw(j);
            label = Some(label_value(&raw));
            label_markdown = is_markdown_string(&raw);
            self.expect(t::DASH, &[t::DASH])?;
        }
        let rhs_into = self.accept(t::ARROW_INTO).is_some();
        let side_want: &[u16] = if rhs_into {
            &[t::DIRECTION]
        } else {
            &AFTER_ARROW
        };
        let rhs_side = self.side(side_want)?;
        self.expect(t::COLON, &[t::COLON])?;
        let rhs_name = self.name()?;
        let rhs_group = self.accept(t::ARROW_GROUP).map(|j| self.range(j));
        let range = self.span(lhs_name.range.0);
        self.eol(if rhs_group.is_some() {
            &LINE_END
        } else {
            &AFTER_RHS_ID
        })?;
        let ast = self.mention(format!("edge:{}->{}", lhs_name.value, rhs_name.value));
        self.statements.push((ast.clone(), range));
        self.edges.push(EdgeNode {
            ast,
            lhs: EndNode {
                name: lhs_name,
                side: lhs_side,
                into: lhs_into,
                group: lhs_group,
            },
            rhs: EndNode {
                name: rhs_name,
                side: rhs_side,
                into: rhs_into,
                group: rhs_group,
            },
            label,
            label_markdown,
        });
        Ok(())
    }

    /// `ARROW_DIRECTION`
    fn side(&mut self, want: &[u16]) -> Rule<Side> {
        let j = self.expect(t::DIRECTION, want)?;
        Ok(Side::from_letter(&self.raw(j)).unwrap_or(Side::Left))
    }

    /// `"align" ("row" | "column") ID ID+ EOL`
    fn alignment(&mut self) -> Rule {
        let start = self.range(self.i).0;
        self.i += 1;
        let k = self.kind();
        if k != t::ROW && k != t::COLUMN {
            return self.fail(&[t::ROW, t::COLUMN], None);
        }
        self.i += 1;
        let mut members = vec![self.name()?, self.name()?];
        while self.kind() == t::ID {
            members.push(self.name()?);
        }
        let end = self.range(self.i - 1).1;
        self.eol(&AFTER_MEMBER)?;
        let ast = self.ids.statement("align");
        self.alignments.push(AlignNode {
            ast,
            range: (start, end),
            direction: if k == t::ROW {
                AlignDirection::Row
            } else {
                AlignDirection::Column
            },
            members,
        });
        Ok(())
    }

    /// `(ACC_DESCR | ACC_TITLE | TITLE) EOL`
    fn text(&mut self, k: u16) -> Rule {
        let j = self.i;
        self.i += 1;
        let image = self.raw(j);
        self.eol(&LINE_END)?;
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
        Ok(())
    }
}

/// Why `text` (read where a side is expected) is not one.
fn not_a_side(text: &str) -> String {
    let upper = text.to_uppercase();
    if text.encode_utf16().count() == 1 && matches!(upper.as_str(), "L" | "R" | "T" | "B") {
        return format!("sides are capitals: write `{upper}`");
    }
    "a side is one capital letter, `L`, `R`, `T` or `B`, followed by `:` and the id".into()
}
