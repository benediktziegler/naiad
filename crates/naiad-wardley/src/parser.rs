// Ported from @mermaid-js/diagram-wardley 13.0.0-beta.5, `src/parser/parser.ts`,
// `src/parser/messages.ts`, `src/parser/tables.ts`, `src/parser/ids.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Wardley parser: recursive descent over the lexer's significant tokens, producing a
//! [`WardleyModel`] and diagnostics. The grammar is v12's `wardley.langium` (with
//! `common.langium`):
//!
//! ```text
//! Wardley: NEWLINE* "wardley-beta" (NEWLINE | TitleAndAccessibilities | Statement)*
//! Size: "size" "[" INT "," INT "]" EOL
//! Evolution: "evolution" Stage ("->" Stage)+ EOL     Stage: Name ("@" WN)? ("/" Name)?
//! Anchor: "anchor" Name "[" WN "," WN "]" EOL
//! Component: "component" Name "[" WN "," WN "]" Label? ("(" STRATEGY ")")?
//!            ("inertia" | "(" "inertia" ")")? EOL
//! Label: "label" "[" "-"? INT "," "-"? INT "]"
//! Link: Name LINK_PORT? (LINK_ARROW | "->")? Name LINK_PORT? LINK_LABEL? EOL
//! Evolve: "evolve" Name WN EOL
//! Pipeline: "pipeline" Name "{" NEWLINE+ ("component" Name "[" WN "]" Label? EOL)+ "}" EOL
//! Note: "note" STRING "[" WN "," WN "]" EOL
//! Annotations: "annotations" "[" C "," C "]" EOL
//! Annotation: "annotation" INT "," "[" C "," C "]" STRING EOL
//! (Accelerator | Deaccelerator): kw Name "[" WN "," WN "]" EOL
//! TitleAndAccessibilities: ((ACC_DESCR | ACC_TITLE | TITLE) EOL)+     EOL: NEWLINE+ | EOF
//! Name: STRING | ID | NAME_WITH_SPACES     WN: WARDLEY_NUMBER     C: WN | INT
//! ```
//!
//! so it accepts and rejects what v12's parser does. The model is then built as v12's
//! `populateDb` built it (`crate::normalise`). Unlike v12 the parser does not stop at the first
//! error: it reports it, skips to the next line break and carries on; a pipeline's braces are a
//! block it recovers inside.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use (the AST ids are kept).

use std::collections::HashMap;

use naiad_core::parser_kit::{
    KindSet, LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, kind,
    significant_tokens, source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::convert::{
    acc_descr_value, acc_title_value, display_text, link_label_value, quoted_label, string_value,
    title_value,
};
use crate::lexer::lex;
use crate::model::{Drawn, WardleyModel};
use crate::normalise;
use crate::normalise::arrow_flow;
use crate::tokens as t;

/// Whether `src` is a Wardley map, as v12's detector saw the text (`/^\s*wardley-beta/i`, no
/// boundary): `Wardley-Beta` and `wardley-betax` are detected, and then rejected by the parser.
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src.as_bytes()[diagram_start(src, pre)..]
        .get(..12)
        .is_some_and(|h| h.eq_ignore_ascii_case(b"wardley-beta"))
}

// ---- tables ---------------------------------------------------------------------------------

const TEXT: [u16; 3] = [t::TITLE, t::ACC_TITLE, t::ACC_DESCR];
const NAMES: [u16; 3] = [t::STRING, t::ID, t::NAME];
const KEYWORD_STARTS: [u16; 11] = [
    t::SIZE,
    t::EVOLUTION,
    t::ANCHOR,
    t::COMPONENT,
    t::EVOLVE,
    t::PIPELINE,
    t::NOTE,
    t::ANNOTATIONS,
    t::ANNOTATION,
    t::ACCELERATOR,
    t::DEACCELERATOR,
];
const DOC: [u16; 19] = [
    t::SIZE,
    t::EVOLUTION,
    t::ANCHOR,
    t::COMPONENT,
    t::EVOLVE,
    t::PIPELINE,
    t::NOTE,
    t::ANNOTATIONS,
    t::ANNOTATION,
    t::ACCELERATOR,
    t::DEACCELERATOR,
    t::TITLE,
    t::ACC_TITLE,
    t::ACC_DESCR,
    t::STRING,
    t::ID,
    t::NAME,
    kind::NEWLINE,
    kind::EOF,
];
const LINE_END: [u16; 2] = [kind::NEWLINE, kind::EOF];
const STARTS_SET: KindSet = KindSet::of(&[
    t::SIZE,
    t::EVOLUTION,
    t::ANCHOR,
    t::COMPONENT,
    t::EVOLVE,
    t::PIPELINE,
    t::NOTE,
    t::ANNOTATIONS,
    t::ANNOTATION,
    t::ACCELERATOR,
    t::DEACCELERATOR,
    t::TITLE,
    t::ACC_TITLE,
    t::ACC_DESCR,
    t::STRING,
    t::ID,
    t::NAME,
]);
const KEYWORD_LINE: KindSet = KindSet::of(&[
    t::SIZE,
    t::EVOLUTION,
    t::ANCHOR,
    t::COMPONENT,
    t::EVOLVE,
    t::PIPELINE,
    t::NOTE,
    t::ANNOTATIONS,
    t::ANNOTATION,
    t::ACCELERATOR,
    t::DEACCELERATOR,
    t::TITLE,
    t::ACC_TITLE,
    t::ACC_DESCR,
]);
const NAME_SET: KindSet = KindSet::of(&NAMES);
const COORDINATE: [u16; 2] = [t::DECIMAL, t::INT];
const AFTER_COORDINATES: [u16; 5] = [t::LABEL, t::LPAREN, t::INERTIA, kind::NEWLINE, kind::EOF];
const AFTER_LABEL: [u16; 4] = [t::LPAREN, t::INERTIA, kind::NEWLINE, kind::EOF];
const AFTER_STRATEGY: [u16; 4] = [t::INERTIA, t::LPAREN, kind::NEWLINE, kind::EOF];
const AFTER_FROM: [u16; 6] = [
    t::LINK_PORT,
    t::LINK_ARROW,
    t::ARROW,
    t::STRING,
    t::ID,
    t::NAME,
];
const AFTER_PORT: [u16; 5] = [t::LINK_ARROW, t::ARROW, t::STRING, t::ID, t::NAME];
const AFTER_TO: [u16; 4] = [t::LINK_PORT, t::LINK_LABEL, kind::NEWLINE, kind::EOF];
const AFTER_TO_PORT: [u16; 3] = [t::LINK_LABEL, kind::NEWLINE, kind::EOF];
/// Tokens that cannot start or continue an unquoted name although they look like one.
const KEYWORD_PREFIX: KindSet = KindSet::of(&[
    t::STRATEGY,
    t::WARDLEY_BETA,
    t::TITLE,
    t::SIZE,
    t::EVOLUTION,
    t::ANCHOR,
    t::COMPONENT,
    t::EVOLVE,
    t::PIPELINE,
    t::NOTE,
    t::ANNOTATIONS,
    t::ANNOTATION,
    t::ACCELERATOR,
    t::DEACCELERATOR,
    t::LABEL,
    t::INERTIA,
]);

fn has(set: KindSet, k: u16) -> bool {
    k < 128 && set.0 & (1u128 << k) != 0
}

type Table = [(&'static str, &'static [u16])];

/// Human names for what the parser expects.
const EXPECTED: &Table = &[
    ("`wardley-beta`", &[t::WARDLEY_BETA]),
    (
        "a statement such as `component Tea [0.5, 0.5]` or `A -> B`",
        &KEYWORD_STARTS,
    ),
    ("`title`, `accTitle:` or `accDescr`", &TEXT),
    ("a name such as `Tea` or `\"Hot water\"`", &NAMES),
    ("a decimal such as `0.5`", &[t::DECIMAL]),
    ("a whole number such as `10`", &[t::INT]),
    ("`[`", &[t::LBRACKET]),
    ("`,`", &[t::COMMA]),
    ("`]`", &[t::RBRACKET]),
    ("`label [x, y]`", &[t::LABEL]),
    ("a strategy such as `(build)`", &[t::LPAREN]),
    ("`build`, `buy`, `outsource` or `market`", &[t::STRATEGY]),
    ("`inertia`", &[t::INERTIA]),
    ("`)`", &[t::RPAREN]),
    ("`-`", &[t::DASH]),
    ("a flow such as `+>`", &[t::LINK_PORT]),
    ("an arrow such as `->`", &[t::ARROW, t::LINK_ARROW]),
    ("a link label such as `; label`", &[t::LINK_LABEL]),
    ("`@` and a boundary", &[t::AT]),
    ("`/` and a second name", &[t::SLASH]),
    ("`{`", &[t::LBRACE]),
    ("`}`", &[t::RBRACE]),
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

const SIZE_HINT: &str = "a size is whole pixels, such as `size [1100, 800]`";
const LABEL_HINT: &str = "a label offset is whole pixels, such as `label [-10, 5]`";
const PIPELINE_CHILD: &str = "a component such as `component Kettle [0.5]`";

/// Why no token rule matched `text` (`next`: the character after it), or `""`.
fn character_hint(text: &str, next: Option<u16>) -> &'static str {
    let first = text.chars().next();
    if text == ";" {
        return "; a `; label` after a link needs text: `A -> B; label`";
    }
    if text.starts_with('+') {
        return "; a flow is `+>`, `+<`, `+<>`, or a labelled one such as `+'label'>`";
    }
    if text.starts_with('.') || first.is_some_and(|c| c.is_ascii_digit()) {
        return "; a coordinate is a decimal with digits on both sides of its `.`, such as `0.5`";
    }
    if first.is_some_and(|c| c as u32 > 0x7f) {
        return "; an unquoted name is ASCII letters, digits, blanks, `_`, `-`, `&` and parentheses: quote other names";
    }
    if next.is_some_and(|c| (u16::from(b'0')..=u16::from(b'9')).contains(&c)) && text.ends_with('.')
    {
        return "; a coordinate has a digit before its `.`, such as `0.5`";
    }
    ""
}

/// `word` (a keyword or strategy) read at the start of the unquoted name `whole`.
fn keyword_hint(word: &str, whole: &str) -> String {
    let head = if whole == word {
        format!("`{word}` is a keyword")
    } else {
        format!("`{whole}` starts with the keyword `{word}`")
    };
    format!("{head}, and an unquoted name cannot be or start with one: quote it, as `\"{whole}\"`")
}

/// In a `component` statement, at a token of kind `k` (`next` after it), `want` expected.
fn component_hint(k: u16, next: u16, want: &[u16]) -> Option<String> {
    if k == t::LABEL && !want.contains(&t::LABEL) {
        return Some("a component's `label [x, y]` comes before its strategy and `inertia`".into());
    }
    if k == t::LPAREN && next == t::STRATEGY && !want.contains(&t::LPAREN) {
        return Some("the strategy comes before `inertia`".into());
    }
    if k == t::LPAREN || (k == t::NAME && want.contains(&t::STRATEGY)) {
        return Some(
            "a strategy is `(build)`, `(buy)`, `(outsource)` or `(market)`, and `(inertia)` may follow it"
                .into(),
        );
    }
    None
}

/// In a link from the name `from` (an unquoted name when `bare`), at a token of kind `k`.
fn link_hint(k: u16, want: &[u16], from: &str, bare: bool) -> Option<String> {
    if want.contains(&t::ARROW) && (k == kind::NEWLINE || k == kind::EOF) {
        if bare && from.contains([' ', '\t']) {
            return Some(format!(
                "`{from}` is one name: join two names with an arrow, such as `A -> B` (only quoted names may go without one)"
            ));
        }
        return Some("a link joins two names, such as `A -> B`".into());
    }
    if (k == t::ARROW || k == t::LINK_ARROW) && !want.contains(&k) {
        return Some("a link has one arrow: write each link on its own line".into());
    }
    None
}

/// Inside a pipeline's braces, at a token of kind `k`.
fn pipeline_hint(k: u16, want: &[u16]) -> Option<String> {
    if k == t::COMMA && want.contains(&t::RBRACKET) {
        return Some("a pipeline component has one coordinate, its evolution (its visibility is the pipeline's): `component Kettle [0.5]`".into());
    }
    if k == t::RBRACE && want.contains(&kind::NEWLINE) {
        return Some("the `}` goes on a line of its own".into());
    }
    if (k == t::LPAREN || k == t::INERTIA) && want.contains(&kind::NEWLINE) {
        return Some("a pipeline component has no strategy or `inertia`".into());
    }
    if k == t::RBRACE {
        return Some("a pipeline has at least one component".into());
    }
    None
}

// ---- ids --------------------------------------------------------------------------------------

/// `%`, `>`, `@` and `#` percent-encoded, as core's ids are.
fn esc(name: &str) -> String {
    if !name.contains(['%', '>', '@', '#']) {
        return name.to_owned();
    }
    let mut out = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        match c {
            '%' | '>' | '@' | '#' => {
                let _ = std::fmt::Write::write_fmt(&mut out, format_args!("%{:X}", c as u32));
            }
            _ => out.push(c),
        }
    }
    out
}

/// `<kind>:<name>`, e.g. `node:Tea`, `evolve:Kettle`.
pub(crate) fn ast_name(kind: &str, name: &str) -> String {
    format!("{kind}:{}", esc(name))
}

/// A pipeline component's node id, `<parent>_<name>`, as v12 built it.
pub(crate) fn child_id(parent: &str, name: &str) -> String {
    format!("{parent}_{name}")
}

// ---- statements -------------------------------------------------------------------------------

/// A range in UTF-16 units.
pub(crate) type Span = (usize, usize);

/// A name as read, with its range.
#[derive(Debug, Clone)]
pub(crate) struct Name {
    pub value: String,
    pub range: Span,
    /// As the label rule reads it where it is drawn (#1368).
    pub drawn: Drawn,
}

/// A number as read, with its range.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Num {
    pub value: f64,
    pub range: Span,
}

/// An evolution stage.
#[derive(Debug, Clone)]
pub(crate) struct Stage {
    pub name: Name,
    pub boundary: Option<Num>,
    pub second: Option<Name>,
}

/// A pipeline's component.
#[derive(Debug, Clone)]
pub(crate) struct Child {
    pub range: Span,
    pub name: Name,
    pub evolution: Num,
    pub label: Option<(f64, f64)>,
}

/// A statement the model is built from.
#[derive(Debug, Clone)]
pub(crate) enum Statement {
    Size {
        id: String,
        width: Num,
        height: Num,
    },
    Evolution {
        id: String,
        stages: Vec<Stage>,
    },
    Anchor {
        range: Span,
        name: Name,
        visibility: Num,
        evolution: Num,
    },
    Component {
        range: Span,
        name: Name,
        visibility: Num,
        evolution: Num,
        label: Option<(f64, f64)>,
        strategy: Option<String>,
        inertia: bool,
    },
    Link {
        id: String,
        range: Span,
        from: Name,
        to: Name,
        from_port: Option<String>,
        to_port: Option<String>,
        arrow: Option<String>,
        label: Option<String>,
        /// The label as the label rule reads it: the arrow's `+'…'`, else the `; label`.
        drawn_label: Option<String>,
        /// The link as its warning quotes it, when it has no arrow: the statement as written.
        quoted: String,
    },
    Evolve {
        id: String,
        name: Name,
        target: Num,
    },
    Pipeline {
        id: String,
        parent: Name,
        children: Vec<Child>,
    },
    Note {
        id: String,
        text: String,
        drawn: Drawn,
        visibility: Num,
        evolution: Num,
    },
    Annotations {
        id: String,
        visibility: Num,
        evolution: Num,
    },
    Annotation {
        id: String,
        number: Num,
        visibility: Num,
        evolution: Num,
        text: String,
        drawn: Drawn,
    },
    Accelerator {
        id: String,
        deaccelerator: bool,
        name: Name,
        visibility: Num,
        evolution: Num,
    },
}

/// What the parse hands the model builder.
pub(crate) struct Parsed {
    pub statements: Vec<Statement>,
    /// Components of pipelines whose name failed: no node, their values still checked.
    pub orphans: Vec<Child>,
    pub title: String,
    /// The last in-text title as the label rule reads it.
    pub drawn_title: Option<Drawn>,
    pub title_ast_id: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
    pub front_matter_title: Option<String>,
}

/// A diagnostic in UTF-16 units: code, severity, message and range.
pub(crate) type Found = (&'static str, Severity, String, Span);

// ---- the parser -------------------------------------------------------------------------------

/// Parses a Wardley map. Never fails: problems are error diagnostics. Without `pre`, the source
/// is preprocessed here and the preprocessor's diagnostics are among the ones returned, in
/// source order with the rest.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (WardleyModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: `maxNodes` caps the anchors and
/// components, `maxEdges` the links (#721).
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &naiad_core::limits::Limits,
) -> (WardleyModel, Vec<Diagnostic>) {
    let owned;
    let (pre, own) = match pre {
        Some(p) => (p, false),
        None => {
            owned = preprocess(src);
            (&owned, true)
        }
    };
    let utf = Utf16::new(src);
    let mut p = WardleyParser::new(&utf, pre);
    p.statement(WardleyParser::header);
    p.document();
    let mut found = std::mem::take(&mut p.diags);
    check_limits(&p.children, limits, &mut found);
    let parsed = Parsed {
        statements: std::mem::take(&mut p.children),
        orphans: std::mem::take(&mut p.orphans),
        title: std::mem::take(&mut p.title),
        drawn_title: p.drawn_title.take(),
        title_ast_id: p.title_ast.take(),
        acc_title: std::mem::take(&mut p.acc_title),
        acc_descr: std::mem::take(&mut p.acc_descr),
        front_matter_title: pre.front_matter.as_ref().and_then(|f| f.title.clone()),
    };
    let mut model = normalise::normalise(parsed, &mut found);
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
    model.warnings = diagnostics
        .iter()
        .filter(|(_, d)| d.severity == Severity::Warning)
        .map(|(_, d)| d.code.clone())
        .collect();
    (model, diagnostics.into_iter().map(|(_, d)| d).collect())
}

/// The integrator's limits (#721): each cap reported once, at the first statement over it, read
/// from the parsed statements in source order.
fn check_limits(
    statements: &[Statement],
    limits: &naiad_core::limits::Limits,
    out: &mut Vec<Found>,
) {
    let (mut nodes, mut links) = (0, 0);
    let mut add = |code: &'static str, count: &mut usize, max: f64, what: &str, range: Span| {
        *count += 1;
        if let Some(m) = naiad_core::limits::limit_breach(*count, max, what) {
            out.push((code, Severity::Error, m, range));
        }
    };
    for s in statements {
        match s {
            Statement::Anchor { range, .. } | Statement::Component { range, .. } => {
                add(
                    "NODE_LIMIT",
                    &mut nodes,
                    limits.max_nodes,
                    "anchors and components",
                    *range,
                );
            }
            Statement::Pipeline { children, .. } => {
                for c in children {
                    add(
                        "NODE_LIMIT",
                        &mut nodes,
                        limits.max_nodes,
                        "anchors and components",
                        c.range,
                    );
                }
            }
            Statement::Link { range, .. } => {
                add("EDGE_LIMIT", &mut links, limits.max_edges, "links", *range);
            }
            _ => {}
        }
    }
}

/// Recorded after a diagnostic; the statement loop recovers.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

struct WardleyParser<'a> {
    src: &'a [u16],
    view: SourceView,
    tokens: TokenStream,
    i: usize,
    /// The first token of the statement being read.
    stmt: usize,
    /// Past the header.
    started: bool,
    /// Inside a pipeline's `{ … }`.
    in_pipeline: bool,
    /// An `accDescr {` with no `}`: recovery skips to a line that starts with a keyword.
    description: bool,
    diags: Vec<Found>,
    lines: Option<LineIndex>,
    /// Mentions per id base (`node:A`, `title`, …), for the `@n` suffixes.
    mentions: HashMap<String, usize>,
    notes: usize,
    children: Vec<Statement>,
    orphans: Vec<Child>,
    title: String,
    title_ast: Option<String>,
    drawn_title: Option<Drawn>,
    acc_title: String,
    acc_descr: String,
}

impl<'a> WardleyParser<'a> {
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
            stmt: 0,
            started: false,
            in_pipeline: false,
            description: false,
            diags: Vec::new(),
            lines: None,
            mentions: HashMap::new(),
            notes: 0,
            children: Vec::new(),
            orphans: Vec::new(),
            title: String::new(),
            title_ast: None,
            drawn_title: None,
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

    fn range(&self, j: usize) -> Span {
        (
            self.tokens.start.get(j).map_or(0, |&s| s as usize),
            self.tokens.end.get(j).map_or(0, |&s| s as usize),
        )
    }

    /// A token's display text: as v12's lexer read it, with v12's `#name;` codes as the
    /// characters v12 drew.
    fn displayed(&self, j: usize) -> String {
        let (s, e) = self.range(j);
        display_text(self.src, s, e, &self.view)
    }

    /// A token's text as v12's lexer read it, with v12's `#name;` codes as character
    /// references: what the label rule reads where the token is drawn (#1368).
    fn cooked(&self, j: usize) -> String {
        let (s, e) = self.range(j);
        string(&cook(self.src, s, e, &self.view))
    }

    /// A quoted string token as the label rule reads it (`quotedLabel`).
    fn quoted(&self, j: usize) -> Drawn {
        let (s, _) = self.range(j);
        quoted_label(&self.cooked(j), self.src.get(s) == Some(&(b'"' as u16)))
    }

    /// Consumes a token of `k` and returns its index, or fails.
    fn expect(&mut self, k: u16, hint: Option<&str>) -> Rule<usize> {
        if self.kind() != k {
            return self.fail(&[k], hint, None);
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    /// Whether the current token is `k`; consumes it if so.
    fn accept(&mut self, k: u16) -> bool {
        if self.kind() != k {
            return false;
        }
        self.i += 1;
        true
    }

    fn newlines(&mut self) {
        while self.kind() == kind::NEWLINE {
            self.i += 1;
        }
    }

    /// `base`, then `base@2`, `base@3`, …
    fn id(&mut self, base: String) -> String {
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

    /// `Name: STRING | ID | NAME_WITH_SPACES`, converted.
    fn name(&mut self) -> Rule<Name> {
        let k = self.kind();
        if !has(NAME_SET, k) {
            return self.fail(&NAMES, None, None);
        }
        let j = self.i;
        let range = self.range(j);
        let shown = self.displayed(j);
        self.i += 1;
        if k == t::STRING {
            return Ok(Name {
                value: string_value(&shown),
                range,
                drawn: self.quoted(j),
            });
        }
        Ok(Name {
            value: shown,
            range,
            drawn: Drawn::plain(self.cooked(j)),
        })
    }

    /// A token of `k` (a decimal or an integer) as a number.
    fn number(&mut self, k: u16, hint: Option<&str>) -> Rule<Num> {
        let j = self.expect(k, hint)?;
        Ok(Num {
            value: naiad_core::jsnum::parse_number(&self.displayed(j)),
            range: self.range(j),
        })
    }

    /// `CoordinateValue: WARDLEY_NUMBER | INT`.
    fn coordinate(&mut self) -> Rule<Num> {
        let k = self.kind();
        if k != t::DECIMAL && k != t::INT {
            return self.fail(&COORDINATE, None, None);
        }
        let j = self.i;
        self.i += 1;
        Ok(Num {
            value: naiad_core::jsnum::parse_number(&self.displayed(j)),
            range: self.range(j),
        })
    }

    /// `"[" WN "," WN "]"`: `[visibility, evolution]`.
    fn coordinates(&mut self) -> Rule<(Num, Num)> {
        self.expect(t::LBRACKET, None)?;
        let visibility = self.number(t::DECIMAL, None)?;
        self.expect(t::COMMA, None)?;
        let evolution = self.number(t::DECIMAL, None)?;
        self.expect(t::RBRACKET, None)?;
        Ok((visibility, evolution))
    }

    /// `EOL: NEWLINE+ | EOF` (the document loop takes the line breaks after the first).
    fn eol(&mut self, next: &[u16], hint: Option<&str>) -> Rule {
        match self.kind() {
            kind::EOF => Ok(()),
            kind::NEWLINE => {
                self.i += 1;
                Ok(())
            }
            _ => self.fail(next, hint, None),
        }
    }

    /// The end of the last token read.
    fn end(&self) -> usize {
        self.i
            .checked_sub(1)
            .and_then(|j| self.tokens.end.get(j))
            .map_or(0, |&e| e as usize)
    }

    // ---- errors and recovery ----------------------------------------------------------------

    fn line_of(&mut self, at: usize) -> usize {
        let src = self.src;
        self.lines
            .get_or_insert_with(|| LineIndex::new(src))
            .line(at)
            + 1
    }

    fn error(&mut self, code: &'static str, message: String, range: Span) {
        self.diags.push((code, Severity::Error, message, range));
    }

    /// How an error message names the current token.
    fn found(&self) -> String {
        match self.kind() {
            kind::EOF => "the end of the text".into(),
            kind::NEWLINE => "a line break".into(),
            _ => {
                let raw = self.displayed(self.i);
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
    fn fail<T>(
        &mut self,
        want: &[u16],
        hint: Option<&str>,
        names_given: Option<&[&str]>,
    ) -> Rule<T> {
        if self.kind() == kind::ERROR {
            self.bad_characters(self.range(self.i));
            return Err(Stop);
        }
        if self.accessibility_name() {
            return Err(Stop);
        }
        self.report(want, hint, names_given);
        Err(Stop)
    }

    /// Records `Expected …, got …` at the current token.
    fn report(&mut self, want: &[u16], hint: Option<&str>, names_given: Option<&[&str]>) {
        let why = match hint {
            Some(h) => Some(h.to_owned()),
            None => self.explain(want),
        };
        let listed = match names_given {
            Some(n) => n.to_vec(),
            None => names(want),
        };
        let message = format!(
            "Expected {}, got {}{}.",
            format_expected(&listed),
            self.found(),
            why.map(|w| format!("; {w}")).unwrap_or_default()
        );
        let at = self.range(self.i);
        self.error("UNEXPECTED", message, at);
    }

    /// Text no token rule matched: an unclosed string, or stray characters.
    fn bad_characters(&mut self, at: Span) {
        let text = self.displayed(self.i);
        let line = self.line_of(at.0);
        if let Some(q) = text.chars().next().filter(|&c| c == '"' || c == '\'') {
            self.error(
                "UNCLOSED_STRING",
                format!(
                    "Unclosed quote: the `{q}` at line {line} has no closing `{q}`. Add `{q}` after the text."
                ),
                at,
            );
            return;
        }
        let (head, cut) = first_24(&text);
        let shown = if cut { format!("{head}…") } else { head };
        let why = character_hint(&text, self.src.get(at.1).copied());
        self.error(
            "UNEXPECTED_CHARACTER",
            format!("Unexpected character `{shown}`{why}."),
            at,
        );
    }

    /// A statement that starts with `accDescr` or `accTitle` read as a name (no `:` after it,
    /// or an `accDescr {` with no `}`). Whether it reported one.
    fn accessibility_name(&mut self) -> bool {
        if !self.started || self.kind_at(self.stmt) != t::ID || self.i > self.stmt + 1 {
            return false;
        }
        let word = self.displayed(self.stmt);
        if word != "accDescr" && word != "accTitle" {
            return false;
        }
        let at = self.range(self.stmt);
        if word == "accDescr" && self.kind_at(self.stmt + 1) == t::LBRACE {
            self.description = true;
            let line = self.line_of(at.0);
            self.error(
                "UNCLOSED_ACC_DESCR",
                format!(
                    "Unclosed accessible description: the `accDescr {{` at line {line} has no closing `}}`. Write `accDescr {{ … }}` or `accDescr: …`."
                ),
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
        let wants_name = want.iter().any(|&w| has(NAME_SET, w));
        if wants_name && has(KEYWORD_PREFIX, k) {
            return Some(self.keyword_name(self.i));
        }
        if wants_name
            && k == t::INT
            && self.glued(self.i)
            && has(NAME_SET, self.kind_at(self.i + 1))
        {
            let whole = format!("{}{}", self.displayed(self.i), self.displayed(self.i + 1));
            return Some(format!(
                "`{whole}` starts with a digit, and an unquoted name cannot: quote it, as `\"{whole}\"`"
            ));
        }
        // `notebook`, `sizeable`, `componentX -> Y`: a keyword glued to the name after it.
        let s = self.stmt;
        if has(KEYWORD_PREFIX, self.kind_at(s))
            && has(NAME_SET, self.kind_at(s + 1))
            && self.glued(s)
            && self.i <= s + 2
        {
            return Some(self.keyword_name(s));
        }
        if want.contains(&t::DECIMAL) && !want.contains(&t::INT) && k == t::INT {
            return Some(
                "a coordinate is a decimal with a `.`, such as `0.5`: write `1.0` for 1 and `0.0` for 0"
                    .into(),
            );
        }
        if want.contains(&t::INT) && !want.contains(&t::DECIMAL) && k == t::DECIMAL {
            return Some("this is a whole number, without a `.`".into());
        }
        if k == t::WARDLEY_BETA {
            return Some("a map has one `wardley-beta`, at its start".into());
        }
        if self.in_pipeline {
            return pipeline_hint(k, want);
        }
        if want.contains(&kind::NEWLINE) && has(KEYWORD_LINE, k) {
            return Some("each statement goes on a line of its own".into());
        }
        let statement = self.kind_at(s);
        if statement == t::COMPONENT {
            return component_hint(k, self.kind_at(self.i + 1), want);
        }
        if has(NAME_SET, statement) {
            return link_hint(k, want, &self.displayed(s), statement == t::NAME);
        }
        if k == t::RBRACE {
            return Some("this `}` closes no pipeline".into());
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

    /// v12 reads a keyword or strategy at the start of an unquoted name.
    fn keyword_name(&self, j: usize) -> String {
        let title = self.kind_at(j) == t::TITLE;
        let word = if title {
            "title".to_owned()
        } else {
            self.displayed(j)
        };
        let mut whole = word.clone();
        if !title {
            let mut n = j;
            while self.glued(n) && has(NAME_SET, self.kind_at(n + 1)) {
                whole.push_str(&self.displayed(n + 1));
                n += 1;
            }
        } else {
            // `/^title[\t ]+([^\t [\]]*)/`
            let text = self.displayed(j);
            if let Some(rest) = text.strip_prefix("title") {
                let after = rest.trim_start_matches([' ', '\t']);
                if after.len() < rest.len() {
                    let end = after.find(['\t', ' ', '[', ']']).unwrap_or(after.len());
                    if end > 0 {
                        whole = format!("title {}", &after[..end]);
                    }
                }
            }
        }
        keyword_hint(&word, &whole)
    }

    /// The token index of the first token of the line after `j`'s line breaks.
    fn line_start(&self, j: usize) -> usize {
        let mut n = j;
        while self.kind_at(n) == kind::NEWLINE {
            n += 1;
        }
        n
    }

    /// Skips to the next line break after an error. After an error at a line end, skips the
    /// next line too unless it starts a statement. After an unclosed `accDescr {`, skips to a
    /// line that starts with a keyword.
    fn recover(&mut self) {
        let mut continued = self.kind() == kind::NEWLINE;
        let description = std::mem::take(&mut self.description);
        loop {
            let k = self.kind();
            if k == kind::EOF {
                return;
            }
            if k == kind::NEWLINE {
                let j = self.line_start(self.i);
                let next = self.kind_at(j);
                let stop = if description {
                    has(KEYWORD_LINE, next)
                } else {
                    !continued || has(STARTS_SET, next)
                };
                if stop {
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
        self.stmt = self.i;
        if rule(self).is_err() {
            self.recover();
        }
    }

    // ---- rules ------------------------------------------------------------------------------

    /// `NEWLINE* "wardley-beta"`
    fn header(&mut self) -> Rule {
        self.newlines();
        let k = self.kind();
        if k != t::WARDLEY_BETA {
            let raw = if k == t::NAME {
                self.displayed(self.i)
            } else {
                String::new()
            };
            let hint = if raw.to_ascii_lowercase().starts_with("wardley-beta") {
                "a Wardley map starts with `wardley-beta`, in lower case"
            } else {
                "a Wardley map starts with `wardley-beta`"
            };
            return self.fail(&[t::WARDLEY_BETA], Some(hint), None);
        }
        self.i += 1;
        Ok(())
    }

    /// `(NEWLINE | TitleAndAccessibilities | Statement)* EOF`
    fn document(&mut self) {
        self.started = true;
        loop {
            let k = self.kind();
            if k == kind::EOF {
                return;
            }
            if k == kind::NEWLINE {
                self.i += 1;
                continue;
            }
            self.statement(|p| p.dispatch(k));
        }
    }

    fn dispatch(&mut self, k: u16) -> Rule {
        match k {
            _ if TEXT.contains(&k) => self.text(k),
            t::SIZE => self.size(),
            t::EVOLUTION => self.evolution(),
            t::ANCHOR => self.anchor(),
            t::COMPONENT => self.component(),
            t::EVOLVE => self.evolve(),
            t::PIPELINE => self.pipeline(),
            t::NOTE => self.note(),
            t::ANNOTATIONS => self.annotations(),
            t::ANNOTATION => self.annotation(),
            t::ACCELERATOR | t::DEACCELERATOR => self.accelerator(k),
            _ if has(NAME_SET, k) => self.link(),
            _ => self.fail(&DOC, None, None),
        }
    }

    /// `Size: "size" "[" INT "," INT "]" EOL`
    fn size(&mut self) -> Rule {
        self.i += 1;
        self.expect(t::LBRACKET, None)?;
        let width = self.number(t::INT, Some(SIZE_HINT))?;
        self.expect(t::COMMA, None)?;
        let height = self.number(t::INT, Some(SIZE_HINT))?;
        self.expect(t::RBRACKET, None)?;
        self.eol(&LINE_END, None)?;
        let id = self.id("size".into());
        self.children.push(Statement::Size { id, width, height });
        Ok(())
    }

    /// `Evolution: "evolution" Stage ("->" Stage)+ EOL`
    fn evolution(&mut self) -> Rule {
        self.i += 1;
        let mut stages = vec![self.stage()?];
        self.expect(
            t::ARROW,
            Some("an evolution has at least two stages, joined by `->`"),
        )?;
        stages.push(self.stage()?);
        while self.accept(t::ARROW) {
            stages.push(self.stage()?);
        }
        self.eol(&LINE_END, None)?;
        let id = self.id("evolution".into());
        self.children.push(Statement::Evolution { id, stages });
        Ok(())
    }

    /// `Stage: Name ("@" WARDLEY_NUMBER)? ("/" Name)?`
    fn stage(&mut self) -> Rule<Stage> {
        let name = self.name()?;
        let boundary = if self.accept(t::AT) {
            Some(self.number(t::DECIMAL, None)?)
        } else {
            None
        };
        let second = if self.accept(t::SLASH) {
            Some(self.name()?)
        } else {
            None
        };
        Ok(Stage {
            name,
            boundary,
            second,
        })
    }

    /// `Anchor: "anchor" Name "[" WN "," WN "]" EOL`
    fn anchor(&mut self) -> Rule {
        let start = self.range(self.i).0;
        self.i += 1;
        let name = self.name()?;
        let (visibility, evolution) = self.coordinates()?;
        let range = (start, self.end());
        let hint = (self.kind() == t::LABEL).then_some("an anchor has no `label`");
        self.eol(&LINE_END, hint)?;
        self.id(ast_name("node", &name.value));
        self.children.push(Statement::Anchor {
            range,
            name,
            visibility,
            evolution,
        });
        Ok(())
    }

    /// `Label: "label" "[" "-"? INT "," "-"? INT "]"`
    fn label_offset(&mut self) -> Rule<(f64, f64)> {
        self.i += 1;
        self.expect(t::LBRACKET, None)?;
        let sx = if self.accept(t::DASH) { -1.0 } else { 1.0 };
        let x = self.number(t::INT, Some(LABEL_HINT))?;
        self.expect(t::COMMA, None)?;
        let sy = if self.accept(t::DASH) { -1.0 } else { 1.0 };
        let y = self.number(t::INT, Some(LABEL_HINT))?;
        self.expect(t::RBRACKET, None)?;
        Ok((sx * x.value, sy * y.value))
    }

    /// Component: `component` Name, coordinates, then label, strategy and inertia, each
    /// optional.
    fn component(&mut self) -> Rule {
        let start = self.range(self.i).0;
        self.i += 1;
        let name = self.name()?;
        let (visibility, evolution) = self.coordinates()?;
        let label = if self.kind() == t::LABEL {
            Some(self.label_offset()?)
        } else {
            None
        };
        let mut strategy = None;
        if self.kind() == t::LPAREN && self.kind_at(self.i + 1) == t::STRATEGY {
            self.i += 1;
            strategy = Some(self.displayed(self.i));
            self.i += 1;
            self.expect(t::RPAREN, None)?;
        }
        let mut inertia = false;
        if self.kind() == t::INERTIA {
            self.i += 1;
            inertia = true;
        } else if self.kind() == t::LPAREN && self.kind_at(self.i + 1) == t::INERTIA {
            self.i += 2;
            self.expect(t::RPAREN, None)?;
            inertia = true;
        }
        let next: &[u16] = if inertia {
            &LINE_END
        } else if strategy.is_some() {
            &AFTER_STRATEGY
        } else if label.is_some() {
            &AFTER_LABEL
        } else {
            &AFTER_COORDINATES
        };
        let range = (start, self.end());
        self.eol(next, None)?;
        self.id(ast_name("node", &name.value));
        self.children.push(Statement::Component {
            range,
            name,
            visibility,
            evolution,
            label,
            strategy,
            inertia,
        });
        Ok(())
    }

    /// `Link: Name LINK_PORT? (LINK_ARROW | ARROW)? Name LINK_PORT? LINK_LABEL? EOL`
    fn link(&mut self) -> Rule {
        let from = self.name()?;
        let mut from_port = None;
        if self.kind() == t::LINK_PORT {
            from_port = Some(self.displayed(self.i));
            self.i += 1;
        }
        let mut arrow = None;
        let mut arrow_at = None;
        if self.kind() == t::LINK_ARROW || self.kind() == t::ARROW {
            arrow = Some(self.displayed(self.i));
            arrow_at = Some(self.i);
            self.i += 1;
        }
        if !has(NAME_SET, self.kind()) {
            if arrow.is_some() {
                return self.fail(&NAMES, None, None);
            }
            let want: &[u16] = if from_port.is_some() {
                &AFTER_PORT
            } else {
                &AFTER_FROM
            };
            return self.fail(want, None, None);
        }
        let to = self.name()?;
        let mut to_port = None;
        if self.kind() == t::LINK_PORT {
            to_port = Some(self.displayed(self.i));
            self.i += 1;
        }
        let mut label = None;
        if self.kind() == t::LINK_LABEL {
            label = Some(link_label_value(&self.displayed(self.i)));
            self.i += 1;
        }
        // The drawn label: the arrow's `+'…'`, else the `; label` (the token just read), as
        // `normalise` picks the label.
        let drawn_label = arrow_at
            .and_then(|a| arrow_flow(Some(&self.cooked(a))).1)
            .or_else(|| {
                label
                    .as_ref()
                    .map(|_| link_label_value(&self.cooked(self.i - 1)))
            });
        let range = (from.range.0, self.end());
        let quoted = if arrow.is_some() {
            String::new()
        } else {
            js_trim(&display_text(self.src, range.0, range.1, &self.view)).to_owned()
        };
        if label.is_some() {
            self.eol(&LINE_END, None)?;
        } else if to_port.is_some() {
            self.eol(&AFTER_TO_PORT, None)?;
        } else {
            self.eol(&AFTER_TO, None)?;
        }
        let id = self.id(format!("link:{}->{}", esc(&from.value), esc(&to.value)));
        self.children.push(Statement::Link {
            id,
            range,
            from,
            to,
            from_port,
            to_port,
            arrow,
            label,
            drawn_label,
            quoted,
        });
        Ok(())
    }

    /// `Evolve: "evolve" Name WARDLEY_NUMBER EOL`
    fn evolve(&mut self) -> Rule {
        self.i += 1;
        let name = self.name()?;
        let target = self.number(t::DECIMAL, None)?;
        self.eol(&LINE_END, None)?;
        let id = self.id(ast_name("evolve", &name.value));
        self.children.push(Statement::Evolve { id, name, target });
        Ok(())
    }

    /// The pipeline's name and `{`, and the line break after it.
    fn pipeline_head(&mut self, parent: &mut Option<Name>, brace: &mut Option<Span>) -> Rule {
        *parent = Some(self.name()?);
        if self.kind() != t::LBRACE {
            let next = self.line_start(self.i);
            let hint = (self.kind() == kind::NEWLINE && self.kind_at(next) == t::LBRACE)
                .then_some("a pipeline's `{` goes on the line of its name");
            return self.fail(&[t::LBRACE], hint, None);
        }
        *brace = Some(self.range(self.i));
        self.i += 1;
        // At the end of the text, the block's missing `}` is the one error.
        if self.kind() != kind::EOF {
            self.expect(
                kind::NEWLINE,
                Some("the components of a pipeline start on the line after its `{`"),
            )?;
        }
        Ok(())
    }

    /// `Pipeline: "pipeline" Name "{" NEWLINE+ PipelineComponent+ "}" EOL`. A header that fails
    /// still opens the block when its line (or the next line's start) has the `{`. Inside, an
    /// error skips its line; a `}` on it closes the block. A line that starts another statement
    /// ends an unclosed block.
    fn pipeline(&mut self) -> Rule {
        self.i += 1;
        let mut parent = None;
        let mut brace = None;
        if self.pipeline_head(&mut parent, &mut brace).is_err() {
            if brace.is_none() {
                brace = self.open_brace();
            }
            if brace.is_none() {
                self.recover();
                return Ok(());
            }
            self.skip_line();
        }
        let Some(brace) = brace else {
            return Ok(());
        };
        let (children, closed) = self.pipeline_body(parent.as_ref(), brace);
        match parent {
            None => self.orphans.extend(children),
            Some(parent) => {
                let id = self.id(ast_name("pipeline", &parent.value));
                self.children.push(Statement::Pipeline {
                    id,
                    parent,
                    children,
                });
            }
        }
        if closed {
            self.eol(&LINE_END, Some("the `}` of a pipeline ends its line"))?;
        }
        Ok(())
    }

    /// The components of a pipeline and its `}`; whether the cursor is after the `}`.
    fn pipeline_body(&mut self, parent: Option<&Name>, brace: Span) -> (Vec<Child>, bool) {
        let mut children = Vec::new();
        let mut failed = false;
        self.in_pipeline = true;
        let out = loop {
            self.newlines();
            let k = self.kind();
            if k == t::RBRACE {
                if children.is_empty() && !failed {
                    self.report(&[t::COMPONENT], None, Some(&[PIPELINE_CHILD]));
                }
                self.i += 1;
                break true;
            }
            if k == kind::EOF || (has(STARTS_SET, k) && k != t::COMPONENT) {
                self.unclosed(parent, brace);
                break false;
            }
            self.stmt = self.i;
            let r = if k == t::COMPONENT {
                self.pipeline_component(parent)
            } else {
                self.fail(
                    &[t::COMPONENT, t::RBRACE],
                    None,
                    Some(&[PIPELINE_CHILD, "`}`"]),
                )
            };
            match r {
                Ok(c) => children.push(c),
                Err(Stop) => {
                    failed = true;
                    if self.skip_line() {
                        break false;
                    }
                }
            }
        };
        self.in_pipeline = false;
        (children, out)
    }

    /// `PipelineComponent: "component" Name "[" WARDLEY_NUMBER "]" Label? EOL`
    fn pipeline_component(&mut self, parent: Option<&Name>) -> Rule<Child> {
        let start = self.range(self.i).0;
        self.i += 1;
        let name = self.name()?;
        self.expect(t::LBRACKET, None)?;
        let evolution = self.number(t::DECIMAL, None)?;
        self.expect(t::RBRACKET, None)?;
        let label = if self.kind() == t::LABEL {
            Some(self.label_offset()?)
        } else {
            None
        };
        let range = (start, self.end());
        if self.kind() != kind::EOF {
            self.expect(kind::NEWLINE, None)?;
        }
        if let Some(parent) = parent {
            self.id(ast_name("node", &child_id(&parent.value, &name.value)));
        }
        Ok(Child {
            range,
            name,
            evolution,
            label,
        })
    }

    /// After a failed pipeline header: the `{` later on its line, or at the start of the next
    /// line, with the cursor after it; `None` (cursor unmoved) when there is none.
    fn open_brace(&mut self) -> Option<Span> {
        let mut j = self.i;
        while !matches!(self.kind_at(j), kind::NEWLINE | kind::EOF | t::LBRACE) {
            j += 1;
        }
        if self.kind_at(j) != t::LBRACE {
            j = self.line_start(j);
        }
        if self.kind_at(j) != t::LBRACE {
            return None;
        }
        self.i = j + 1;
        Some(self.range(j))
    }

    /// Skips to the line break that ends the current line; whether a `}` was skipped.
    fn skip_line(&mut self) -> bool {
        let mut brace = false;
        loop {
            match self.kind() {
                kind::NEWLINE | kind::EOF => return brace,
                t::RBRACE => brace = true,
                _ => {}
            }
            self.i += 1;
        }
    }

    /// A pipeline's `{` with no `}` before the end or before a line that starts a statement.
    fn unclosed(&mut self, parent: Option<&Name>, brace: Span) {
        let of = parent
            .map(|p| format!(" of `pipeline {}`", p.value))
            .unwrap_or_default();
        let line = self.line_of(brace.0);
        self.error(
            "UNCLOSED_PIPELINE",
            format!(
                "Unclosed pipeline: the `{{`{of} at line {line} has no `}}`. Add a line with `}}` after its components."
            ),
            brace,
        );
    }

    /// `Note: "note" STRING "[" WN "," WN "]" EOL`
    fn note(&mut self) -> Rule {
        self.i += 1;
        if self.kind() != t::STRING {
            return self.fail(
                &[t::STRING],
                None,
                Some(&["a text in quotes, such as `\"Note\"`"]),
            );
        }
        let text = string_value(&self.displayed(self.i));
        let drawn = self.quoted(self.i);
        self.i += 1;
        let (visibility, evolution) = self.coordinates()?;
        self.eol(&LINE_END, None)?;
        self.notes += 1;
        self.children.push(Statement::Note {
            id: format!("note:{}", self.notes),
            text,
            drawn,
            visibility,
            evolution,
        });
        Ok(())
    }

    /// `Annotations: "annotations" "[" C "," C "]" EOL`
    fn annotations(&mut self) -> Rule {
        self.i += 1;
        self.expect(t::LBRACKET, None)?;
        let visibility = self.coordinate()?;
        self.expect(t::COMMA, None)?;
        let evolution = self.coordinate()?;
        self.expect(t::RBRACKET, None)?;
        self.eol(&LINE_END, None)?;
        let id = self.id("annotations".into());
        self.children.push(Statement::Annotations {
            id,
            visibility,
            evolution,
        });
        Ok(())
    }

    /// `Annotation: "annotation" INT "," "[" C "," C "]" STRING EOL`
    fn annotation(&mut self) -> Rule {
        self.i += 1;
        let number = self.number(
            t::INT,
            Some("an annotation has a whole number, such as `annotation 1, [0.5, 0.5] \"Text\"`"),
        )?;
        self.expect(t::COMMA, None)?;
        self.expect(t::LBRACKET, None)?;
        let visibility = self.coordinate()?;
        self.expect(t::COMMA, None)?;
        let evolution = self.coordinate()?;
        self.expect(t::RBRACKET, None)?;
        if self.kind() != t::STRING {
            return self.fail(
                &[t::STRING],
                None,
                Some(&["a text in quotes, such as `\"Annotation\"`"]),
            );
        }
        let text = string_value(&self.displayed(self.i));
        let drawn = self.quoted(self.i);
        self.i += 1;
        self.eol(&LINE_END, None)?;
        let id = self.id(ast_name(
            "annotation",
            &naiad_core::jsnum::to_string(number.value),
        ));
        self.children.push(Statement::Annotation {
            id,
            number,
            visibility,
            evolution,
            text,
            drawn,
        });
        Ok(())
    }

    /// `(Accelerator | Deaccelerator): kw Name "[" WN "," WN "]" EOL`
    fn accelerator(&mut self, k: u16) -> Rule {
        self.i += 1;
        let name = self.name()?;
        let (visibility, evolution) = self.coordinates()?;
        self.eol(&LINE_END, None)?;
        let deaccelerator = k == t::DEACCELERATOR;
        let word = if deaccelerator {
            "deaccelerator"
        } else {
            "accelerator"
        };
        let id = self.id(ast_name(word, &name.value));
        self.children.push(Statement::Accelerator {
            id,
            deaccelerator,
            name,
            visibility,
            evolution,
        });
        Ok(())
    }

    /// `(ACC_DESCR | ACC_TITLE | TITLE) EOL`
    fn text(&mut self, k: u16) -> Rule {
        let j = self.i;
        self.i += 1;
        let image = self.displayed(j);
        let word = match k {
            t::TITLE => {
                self.title = title_value(&image);
                self.drawn_title = Some(Drawn::plain(title_value(&self.cooked(j))));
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
        let id = self.id(word.to_owned());
        if k == t::TITLE {
            self.title_ast = Some(id);
        }
        self.eol(
            &LINE_END,
            Some("`title`, `accTitle` and `accDescr` end their line"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert_eq!(ast_name("node", "a%b>c@d#e"), "node:a%25b%3Ec%40d%23e");
        assert_eq!(child_id("P", "C"), "P_C");
    }
}
