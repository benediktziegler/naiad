// Ported from @mermaid-js/diagram-state 13.0.0-beta.5, `src/parser/parser.ts`,
// `src/parser/tables.ts`, `src/parser/names.ts`, `src/parser/notices.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! State parser: recursive descent over the lexer's terminals, producing a [`StateModel`] and
//! diagnostics. The grammar is v12's `stateDiagram.jison`, ported rule by rule. Statements need
//! no separator: a line break is a statement of its own. Unlike jison the parser does not stop
//! at the first error: it reports it, skips to the next line break (or the `}` closing the
//! composite state it is in) and carries on.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that upstream's
//! language services use. The AST ids the model carries are handed out as upstream does.

use std::collections::HashMap;

use naiad_core::parser_kit::{AstIds, KindSet, LineIndex, Utf16, cu, is_space, kind};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::lexer::{Terminals, terminals};
use crate::model::{Desc, Item, NoteItem, StateBuilder, StateItem, StateModel, split_regions};
use crate::tokens as t;

/// Whether `src` is a state diagram, as v12's detector saw it (`stateDiagram-v2` too).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("stateDiagram")
}

/// Parse options: the limits.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseOptions {
    /// The deepest composite state nesting (`DEPTH_LIMIT`).
    pub max_depth: f64,
    /// The most states the model draws (`NODE_LIMIT`).
    pub max_nodes: f64,
    /// The most transitions (`EDGE_LIMIT`).
    pub max_edges: f64,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            max_depth: 100.0,
            max_nodes: naiad_core::limits::DEFAULT_LIMITS.max_nodes,
            max_edges: naiad_core::limits::DEFAULT_LIMITS.max_edges,
        }
    }
}

impl ParseOptions {
    /// The options for a render's resource limits: upstream's plugin hands the parser the
    /// integrator's `maxDepth` (see [`naiad_core::limits`]).
    pub fn with_limits(limits: &naiad_core::limits::Limits) -> Self {
        Self {
            max_depth: limits.max_depth,
            max_nodes: limits.max_nodes,
            max_edges: limits.max_edges,
        }
    }
}

/// Parses a state diagram. Never fails: problems are error diagnostics. Without `pre`, the
/// source is preprocessed here and the preprocessor's diagnostics come first.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    options: &ParseOptions,
) -> (StateModel, Vec<Diagnostic>) {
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
    let mut p = StateParser::new(&utf, pre, options);
    let mut items = Vec::new();
    p.header();
    p.document(None, &mut items);
    let db = std::mem::take(&mut p.db);
    let (mut model, notes) = db.build(items);
    model.title = pre
        .front_matter
        .as_ref()
        .and_then(|f| f.title.clone())
        .filter(|t| !t.is_empty());
    for n in notes {
        p.diags.push(Diag {
            code: n.code,
            message: n.message,
            severity: if n.error {
                Severity::Error
            } else {
                Severity::Warning
            },
            range: n.range,
        });
    }
    p.undrawn_notices(&model);
    diagnostics.extend(p.diags.into_iter().map(|d| Diagnostic {
        code: d.code.into(),
        message: d.message,
        severity: d.severity,
        range: utf.range(d.range.0, d.range.1),
    }));
    (model, diagnostics)
}

/// `state A B` or `state A: text`: the line draws nothing of its own, whatever else draws A.
fn line_message(first: &str, words: &str) -> String {
    let id = first.strip_suffix(':').unwrap_or(first);
    let rest = js_trim(&words[id.len()..]);
    if let Some(text) = rest.strip_prefix(':') {
        let text = js_trim(text);
        let text = if text.is_empty() { "text" } else { text };
        return format!(
            "`state {words}` is not read: `state` takes no description, so the text after `:` is not drawn (v12 ignores it too). Write `{id} : {text}`, without `state`."
        );
    }
    format!(
        "`state {words}` declares nothing: v12 reads each word after `state` as a `state X` line of its own, and those draw nothing. Write one state per line, and mention it in a transition or give it a description, e.g. `{id} : text`."
    )
}

struct Diag {
    code: &'static str,
    message: String,
    severity: Severity,
    range: (usize, usize),
}

/// Recorded after a diagnostic; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

// ---- tables ------------------------------------------------------------------------------

const NL: &[u16] = &[kind::NEWLINE, t::END_OF_INPUT];
const BOUNDARY: KindSet = KindSet::of(&[kind::NEWLINE, t::END_OF_INPUT, kind::EOF]);
const BOUNDARY_IN_COMPOSITE: KindSet =
    KindSet::of(&[kind::NEWLINE, t::END_OF_INPUT, kind::EOF, t::STRUCT_STOP]);
const STATEMENT_KINDS: &[u16] = &[
    t::ID,
    t::EDGE_STATE,
    t::COMPOSITE_STATE,
    t::STATE_DESCR,
    t::FORK,
    t::JOIN,
    t::CHOICE,
    t::NOTE,
    t::CLASS_DEF,
    t::CLASS,
    t::STYLE,
    t::DIRECTION_TB,
    t::DIRECTION_BT,
    t::DIRECTION_RL,
    t::DIRECTION_LR,
    t::ACC_TITLE,
    t::ACC_DESCR,
    t::ACC_DESCR_MULTILINE_VALUE,
    t::CLICK,
    t::HIDE_EMPTY,
    t::SCALE,
];
const HEADER: &[u16] = &[t::SD];
const ID_KINDS: &[u16] = &[t::ID, t::EDGE_STATE];
const ID_ONLY: &[u16] = &[t::ID];
const AS: &[u16] = &[t::AS];
const CLASSDEF_ID: &[u16] = &[t::CLASS_DEF_ID];
const CLASSDEF_STYLES: &[u16] = &[t::CLASS_DEF_STYLE_OPTS];
const STYLE_IDS: &[u16] = &[t::STYLE_IDS];
const STYLE_STYLES: &[u16] = &[t::STYLE_DEF_STYLE_OPTS];
const CLASS_IDS: &[u16] = &[t::CLASS_ENTITY_IDS];
const CLASS_NAME: &[u16] = &[t::STYLE_CLASS];
const NOTE_AFTER: &[u16] = &[t::LEFT_OF, t::RIGHT_OF, t::NOTE_TEXT];
const NOTE_TEXT: &[u16] = &[t::NOTE_TEXT];
const WIDTH: &[u16] = &[t::WIDTH];
const TITLE: &[u16] = &[t::ACC_TITLE_VALUE];
const DESCR_VALUE: &[u16] = &[t::ACC_DESCR_VALUE];
const STRING: &[u16] = &[t::STRING];

fn doc_kinds(composite: bool) -> Vec<u16> {
    let mut v = STATEMENT_KINDS.to_vec();
    if composite {
        v.push(t::CONCURRENT);
        v.extend_from_slice(NL);
        v.push(t::STRUCT_STOP);
    } else {
        v.extend_from_slice(NL);
        v.push(kind::EOF);
    }
    v
}

/// Human names for what the parser expects, in table order.
const EXPECTED: [&str; 22] = [
    "`stateDiagram` or `stateDiagram-v2`",
    "a state such as `A` or `[*]`",
    "an arrow `-->`",
    "`:::` and a class name",
    "a description such as `: text`",
    "`as` and a state id",
    "`{`",
    "`}`",
    "a class name",
    "state ids such as `A,B`",
    "styles such as `fill:#f96`",
    "`left of` or `right of`",
    "note text",
    "a quoted string",
    "`href`",
    "a width such as `200`",
    "a title",
    "a description",
    "`--` between regions",
    "a statement such as `state`, `note`, `classDef`, `class` or `style`",
    "a line break",
    "the end of the text",
];

fn group_of(k: u16) -> Option<usize> {
    Some(match k {
        t::SD => 0,
        t::ID | t::EDGE_STATE => 1,
        t::ARROW => 2,
        t::STYLE_SEPARATOR => 3,
        t::DESCR => 4,
        t::AS => 5,
        t::STRUCT_START => 6,
        t::STRUCT_STOP => 7,
        t::CLASS_DEF_ID | t::STYLE_CLASS => 8,
        t::STYLE_IDS | t::CLASS_ENTITY_IDS => 9,
        t::CLASS_DEF_STYLE_OPTS | t::STYLE_DEF_STYLE_OPTS => 10,
        t::LEFT_OF | t::RIGHT_OF => 11,
        t::NOTE_TEXT => 12,
        t::STRING => 13,
        t::HREF => 14,
        t::WIDTH => 15,
        t::ACC_TITLE_VALUE => 16,
        t::ACC_DESCR_VALUE => 17,
        t::CONCURRENT => 18,
        t::COMPOSITE_STATE
        | t::STATE_DESCR
        | t::FORK
        | t::JOIN
        | t::CHOICE
        | t::NOTE
        | t::CLASS_DEF
        | t::CLASS
        | t::STYLE
        | t::DIRECTION_TB
        | t::DIRECTION_BT
        | t::DIRECTION_RL
        | t::DIRECTION_LR
        | t::ACC_TITLE
        | t::ACC_DESCR
        | t::ACC_DESCR_MULTILINE_VALUE
        | t::CLICK
        | t::HIDE_EMPTY
        | t::SCALE => 19,
        kind::NEWLINE | t::END_OF_INPUT => 20,
        kind::EOF => 21,
        _ => return None,
    })
}

fn expected(kinds: &[u16]) -> String {
    let mut hit: Vec<usize> = kinds.iter().filter_map(|&k| group_of(k)).collect();
    hit.sort_unstable();
    hit.dedup();
    let names: Vec<&str> = hit.into_iter().take(5).map(|g| EXPECTED[g]).collect();
    match names.as_slice() {
        [] => "something else".into(),
        [one] => (*one).into(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// How each statement is written, for errors inside it.
fn hint_of(k: u16) -> Option<&'static str> {
    Some(match k {
        t::CLASS_DEF => "write it as `classDef <name> <styles>`, e.g. `classDef hot fill:#f96`",
        t::CLASS => "write it as `class <state ids> <class name>`, e.g. `class A,B hot`",
        t::STYLE => "write it as `style <state ids> <styles>`, e.g. `style A fill:#f96`",
        t::NOTE => {
            "write it as `note left of <state> : <text>`, or `note right of <state>`, the text on the lines after it, then `end note`"
        }
        t::CLICK => {
            "write it as `click <state> \"<url>\" \"<tooltip>\"` or `click <state> href \"<url>\"`"
        }
        t::STATE_DESCR => "write it as `state \"<description>\" as <id>`",
        t::SCALE => "write it as `scale <number> width`",
        _ => return None,
    })
}

/// Why a token cannot start a statement.
fn misplaced(k: u16) -> Option<&'static str> {
    Some(match k {
        t::STRUCT_START => "a composite state is written `state <id> {`",
        t::DESCR => "a description follows a state id, e.g. `A : waiting`",
        t::STRING => "quoted text is a description, e.g. `state \"Waiting\" as W`",
        t::DEFAULT => "`default` is a keyword: use another state id",
        t::HREF => "`href` is a keyword: use another state id",
        t::ARROW => "a transition starts at a state, e.g. `A --> B`",
        _ => return None,
    })
}

fn direction_of(k: u16) -> Option<&'static str> {
    Some(match k {
        t::DIRECTION_TB => "TB",
        t::DIRECTION_BT => "BT",
        t::DIRECTION_RL => "RL",
        t::DIRECTION_LR => "LR",
        _ => return None,
    })
}

fn pseudo_of(k: u16) -> &'static str {
    match k {
        t::FORK => "fork",
        t::JOIN => "join",
        _ => "choice",
    }
}

/// The name a mention's AST id is built from: `[*]` is scoped to its composite.
fn key_of(name: &str, scope: Option<&Scope>, end: bool) -> String {
    if name != "[*]" {
        return name.to_owned();
    }
    format!(
        "{}[*]{}",
        scope.map(|s| format!("{}/", s.name)).unwrap_or_default(),
        if end { "end" } else { "start" }
    )
}

/// v12's `trimColon`.
fn trim_colon(s: &str) -> String {
    match s.strip_prefix(':') {
        Some(r) => js_trim(r).to_owned(),
        None => js_trim(s).to_owned(),
    }
}

struct Scope {
    name: String,
    depth: usize,
}

struct StateParser<'a> {
    src: &'a [u16],
    tokens: Terminals,
    i: usize,
    db: StateBuilder,
    ids: AstIds,
    diags: Vec<Diag>,
    max_depth: f64,
    region_count: HashMap<String, usize>,
    /// `state X` lines: the first word, the line's range and, for a line of more words, them.
    declared: Vec<(String, (usize, usize), Option<String>)>,
    /// The token of the last `state X` word, and where its line's first word starts.
    last_declared: Option<usize>,
    first_word: usize,
    clicks: Vec<(String, (usize, usize))>,
    lines: Option<LineIndex>,
    dividers: usize,
    hint: Option<&'static str>,
    prev_hint: Option<&'static str>,
    stmt_from: usize,
}

impl<'a> StateParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed, options: &ParseOptions) -> Self {
        let src = &utf.units[..];
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let tokens = terminals(src, utf.unit(pre.body_start), &directives);
        Self {
            src,
            tokens,
            i: 0,
            db: StateBuilder::with_limits(options.max_nodes, options.max_edges),
            ids: AstIds::default(),
            diags: Vec::new(),
            max_depth: options.max_depth,
            region_count: HashMap::new(),
            declared: Vec::new(),
            last_declared: None,
            first_word: 0,
            clicks: Vec::new(),
            lines: None,
            dividers: 0,
            hint: None,
            prev_hint: None,
            stmt_from: 0,
        }
    }

    fn error(&mut self, code: &'static str, message: String, range: (usize, usize)) {
        self.diags.push(Diag {
            code,
            message,
            severity: Severity::Error,
            range,
        });
    }

    fn warning(&mut self, code: &'static str, message: String, range: (usize, usize)) {
        self.diags.push(Diag {
            code,
            message,
            severity: Severity::Warning,
            range,
        });
    }

    // ---- tokens -------------------------------------------------------------------------

    fn kind_at(&self, j: usize) -> u16 {
        self.tokens.kind.get(j).copied().unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.i)
    }

    fn text(&self, j: usize) -> &str {
        self.tokens.text.get(j).map_or("", String::as_str)
    }

    /// Source range of token `j`, with the text jison consumed around it.
    fn range(&self, j: usize) -> (usize, usize) {
        if j >= self.tokens.len() {
            return (self.src.len(), self.src.len());
        }
        (self.tokens.from[j], self.tokens.to[j])
    }

    /// From token `from` to the last one consumed, blanks trimmed off the end.
    fn span(&self, from: usize) -> (usize, usize) {
        let start = self.range(from).0;
        if self.i <= from {
            return (start, start);
        }
        let mut end = self.range(self.i - 1).1;
        while end > start && is_space(cu(self.src, end - 1)) {
            end -= 1;
        }
        (start, end)
    }

    /// A token's own range, blanks trimmed.
    fn own(&self, j: usize) -> (usize, usize) {
        let mut s = self.tokens.start.get(j).copied().unwrap_or(0);
        let mut e = self.tokens.end.get(j).copied().unwrap_or(0);
        while s < e && is_space(cu(self.src, s)) {
            s += 1;
        }
        while e > s && is_space(cu(self.src, e - 1)) {
            e -= 1;
        }
        (s, e)
    }

    fn slice(&self, r: (usize, usize)) -> String {
        String::from_utf16_lossy(&self.src[r.0.min(self.src.len())..r.1.min(self.src.len())])
    }

    fn expect(&mut self, want: &[u16]) -> Rule<usize> {
        if !want.contains(&self.kind()) {
            return self.fail(want, None);
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    // ---- errors and recovery ------------------------------------------------------------

    fn line_of(&mut self, at: usize) -> usize {
        let src = self.src;
        self.lines
            .get_or_insert_with(|| LineIndex::new(src))
            .line(at)
            + 1
    }

    /// How an error message names the token at `j`.
    fn found(&self, j: usize) -> String {
        let k = self.kind_at(j);
        if k == kind::EOF || (k == t::END_OF_INPUT && self.text(j).is_empty()) {
            return "the end of the text".into();
        }
        if k == kind::NEWLINE || k == t::END_OF_INPUT {
            return "a line break".into();
        }
        let s = self.slice(self.own(j));
        let s = js_trim(&s);
        if s.is_empty() {
            return "nothing".into();
        }
        let u: Vec<u16> = s.encode_utf16().collect();
        if u.len() > 24 {
            format!("`{}…`", String::from_utf16_lossy(&u[..24]))
        } else {
            format!("`{s}`")
        }
    }

    fn has_break(&self, a: usize, b: usize) -> bool {
        a < b
            && self.src[a.min(self.src.len())..b.min(self.src.len())]
                .iter()
                .any(|&c| c == 10 || c == 13)
    }

    /// Reports what was found where one of `want` was expected, then stops the statement.
    fn fail<T>(&mut self, want: &[u16], hint: Option<&'static str>) -> Rule<T> {
        let k = self.kind();
        let at = self.where_();
        if k == t::MULTI_WORD_STATE {
            self.multi_word(at);
            return Err(Stop);
        }
        if k == t::DEFAULT_CLASS_DEF_ID {
            self.error(
                "CLASSDEF_DEFAULT",
                "`classDef default` is not supported in state diagrams: give the class another name and apply it with `class`.".into(),
                at,
            );
            return Err(Stop);
        }
        let zero = k == kind::ERROR && at.1 == at.0;
        let h = hint
            .or(if zero && self.i == self.stmt_from {
                self.prev_hint
            } else {
                None
            })
            .or(self.hint);
        let why = h.map(|h| format!("; {h}")).unwrap_or_default();
        let crosses = self.crosses_line();
        if (k == kind::ERROR || k == t::INVALID) && !crosses {
            let end = at.1.max(at.0 + 1);
            let ch = js_trim(&self.slice((at.0, end))).to_owned();
            let what = if ch.is_empty() {
                let c = cu(self.src, at.0);
                if c == u32::MAX {
                    "end of the text".to_owned()
                } else if c == 10 || c == 13 {
                    "line break".to_owned()
                } else {
                    "space".to_owned()
                }
            } else {
                format!("character `{ch}`")
            };
            let arrow = if ch == "-" && why.is_empty() {
                "; a transition is written `A --> B`"
            } else {
                ""
            };
            let tail = if why.is_empty() {
                arrow.to_owned()
            } else {
                why
            };
            self.error(
                "UNEXPECTED_CHARACTER",
                format!("Unexpected {what}{tail}."),
                at,
            );
            return Err(Stop);
        }
        let found = if crosses {
            "the end of the line".to_owned()
        } else {
            self.found(self.i)
        };
        let mut message = format!("Expected {}, got {found}.", expected(want));
        if !why.is_empty() {
            message.pop();
            message.push_str(&why);
            message.push('.');
        }
        self.error("UNEXPECTED", message, at);
        Err(Stop)
    }

    /// Whether the current token is on a later line than the statement's previous token.
    fn crosses_line(&self) -> bool {
        let i = self.i;
        if i <= self.stmt_from || i >= self.tokens.len() {
            return false;
        }
        let k = self.kind();
        if k == kind::NEWLINE || k == t::END_OF_INPUT {
            return false;
        }
        self.has_break(self.tokens.end[i - 1], self.tokens.start[i])
    }

    /// Where an error is reported.
    fn where_(&self) -> (usize, usize) {
        let i = self.i;
        if i >= self.tokens.len() {
            return (self.src.len(), self.src.len());
        }
        let k = self.kind();
        if k == kind::NEWLINE || k == t::END_OF_INPUT {
            let s = self.tokens.start[i];
            return (s, s);
        }
        if self.crosses_line() {
            let e = self.own(i - 1).1;
            return (e, e);
        }
        self.own(i)
    }

    /// `state a b {`: one error for the name, which is returned.
    fn multi_word(&mut self, at: (usize, usize)) -> String {
        let text = self.text(self.i);
        let name = js_trim(text.strip_suffix('{').unwrap_or(text)).to_owned();
        let id = name
            .split(naiad_core::preprocess::is_space)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("_");
        self.error(
            "MULTI_WORD_STATE",
            format!(
                "A state name must be a single word, got `{name}`: write `state \"{name}\" as {id} {{` to show the words."
            ),
            at,
        );
        name
    }

    /// Skips to the next statement boundary after an error in the statement at `from`.
    fn recover(&mut self, in_composite: bool, from: usize) {
        self.prev_hint = self.hint;
        self.hint = None;
        let boundary = if in_composite {
            BOUNDARY_IN_COMPOSITE
        } else {
            BOUNDARY
        };
        let mut j = self.i;
        while j < self.tokens.len() && !boundary.has(self.tokens.kind[j]) {
            if j > from && self.has_break(self.tokens.end[j - 1], self.tokens.start[j]) {
                break;
            }
            j += 1;
        }
        self.i = j;
    }

    // ---- document -----------------------------------------------------------------------

    fn header(&mut self) {
        while matches!(self.kind(), kind::NEWLINE | t::END_OF_INPUT) {
            self.i += 1;
        }
        if self.kind() != t::SD {
            let _: Rule = self.fail(HEADER, None);
            let sd = (self.i..self.tokens.len()).find(|&j| self.tokens.kind[j] == t::SD);
            let Some(sd) = sd else {
                while self.i < self.tokens.len() && !BOUNDARY.has(self.tokens.kind[self.i]) {
                    self.i += 1;
                }
                return;
            };
            self.i = sd;
        }
        self.i += 1;
        self.ids.statement("st");
    }

    /// `document`: statements and line breaks, to the end (or the `}` of `scope`).
    fn document(&mut self, scope: Option<&Scope>, items: &mut Vec<Item>) {
        loop {
            let k = self.kind();
            if k == kind::NEWLINE || k == t::END_OF_INPUT {
                self.i += 1;
                continue;
            }
            if k == kind::EOF {
                return;
            }
            if k == t::STRUCT_STOP && scope.is_some() {
                return;
            }
            let from = self.i;
            self.stmt_from = from;
            match self.statement(scope, items) {
                Ok(()) => self.prev_hint = self.hint,
                Err(Stop) => {
                    self.recover(scope.is_some(), from);
                    if self.i == from {
                        self.i += 1;
                    }
                }
            }
        }
    }

    fn simple(&mut self) {
        self.ids.statement("st");
    }

    fn ignored_in_composite(&mut self, keyword: &str, scope: Option<&Scope>, at: (usize, usize)) {
        let Some(scope) = scope else { return };
        self.warning(
            "IGNORED_IN_COMPOSITE",
            format!(
                "`{keyword}` inside composite state `{}` does nothing (v12 ignores it too): move it to the top level.",
                scope.name
            ),
            at,
        );
    }

    fn statement(&mut self, scope: Option<&Scope>, items: &mut Vec<Item>) -> Rule {
        let from = self.i;
        let k = self.kind();
        self.hint = hint_of(k);
        match k {
            t::ID | t::EDGE_STATE => {
                if k == t::ID
                    && let Some(scope) = scope
                    && js_trim(self.text(from)) == "click"
                {
                    let message = format!(
                        "`click` inside composite state `{}` is no link: v12 reads the line as state names, and so does v13. Move it to the top level.",
                        scope.name
                    );
                    let at = self.own(from);
                    self.warning("IGNORED_IN_COMPOSITE", message, at);
                }
                self.state_or_transition(scope, items)
            }
            t::CLASS_DEF => {
                self.i += 1;
                let j = self.expect(CLASSDEF_ID)?;
                let id = js_trim(self.text(j)).to_owned();
                let j = self.expect(CLASSDEF_STYLES)?;
                let classes = js_trim(self.text(j)).to_owned();
                items.push(Item::ClassDef { id, classes });
                self.simple();
                let at = self.span(from);
                self.ignored_in_composite("classDef", scope, at);
                Ok(())
            }
            t::STYLE => {
                self.i += 1;
                let j = self.expect(STYLE_IDS)?;
                let id = js_trim(self.text(j)).to_owned();
                let j = self.expect(STYLE_STYLES)?;
                let style_class = js_trim(self.text(j)).to_owned();
                items.push(Item::Style { id, style_class });
                self.simple();
                let at = self.span(from);
                self.ignored_in_composite("style", scope, at);
                Ok(())
            }
            t::CLASS => {
                self.i += 1;
                let j = self.expect(CLASS_IDS)?;
                let id = js_trim(self.text(j)).to_owned();
                let j = self.expect(CLASS_NAME)?;
                let style_class = js_trim(self.text(j)).to_owned();
                items.push(Item::ApplyClass { id, style_class });
                self.simple();
                let at = self.span(from);
                self.ignored_in_composite("class", scope, at);
                Ok(())
            }
            t::COMPOSITE_STATE => {
                self.i += 1;
                let name = js_trim(self.text(from)).to_owned();
                if self.kind() == t::STRUCT_START {
                    return self.composite(scope, items, from, name, None);
                }
                // `state X` alone: jison's action returns the name, which v12 then ignores.
                self.ids.node(&key_of(&name, scope, false));
                let range = self.span(from);
                self.declare(from, name, range);
                items.push(Item::Noop);
                Ok(())
            }
            t::STATE_DESCR => self.described_state(scope, items),
            t::MULTI_WORD_STATE => {
                let at = self.own(self.i);
                let name = self.multi_word(at);
                self.i += 1;
                if self.kind() == t::STRUCT_START {
                    return self.composite(scope, items, from, name, None);
                }
                Ok(())
            }
            t::CLICK => self.click(items),
            _ => {
                if self.simple_statement(k, scope, items)? {
                    return Ok(());
                }
                self.fail(&doc_kinds(scope.is_some()), misplaced(k))
            }
        }
    }

    /// The statements with no state name to parse.
    fn simple_statement(
        &mut self,
        k: u16,
        scope: Option<&Scope>,
        items: &mut Vec<Item>,
    ) -> Rule<bool> {
        let from = self.i;
        match k {
            t::FORK | t::JOIN | t::CHOICE => {
                self.i += 1;
                let name = js_trim(self.text(from)).to_owned();
                let ast = self.ids.node(&key_of(&name, scope, false));
                let range = self.span(from);
                items.push(Item::State(StateItem::new(
                    self.text(from).to_owned(),
                    Some(pseudo_of(k)),
                    ast,
                    range,
                )));
            }
            t::CONCURRENT => {
                self.i += 1;
                let ast = self.ids.statement("st");
                let range = self.span(from);
                self.dividers += 1;
                items.push(Item::State(StateItem::new(
                    format!("divider-id-{}", self.dividers),
                    Some("divider"),
                    ast,
                    range,
                )));
            }
            t::NOTE => self.note(scope, items)?,
            t::DIRECTION_TB | t::DIRECTION_BT | t::DIRECTION_RL | t::DIRECTION_LR => {
                self.i += 1;
                items.push(Item::Dir(direction_of(k).unwrap_or("TB")));
                self.simple();
            }
            t::ACC_TITLE => {
                self.i += 1;
                let j = self.expect(TITLE)?;
                let v = js_trim(self.text(j)).to_owned();
                self.db.set_acc_title(&v);
                items.push(Item::Noop);
                self.simple();
            }
            t::ACC_DESCR => {
                self.i += 1;
                let j = self.expect(DESCR_VALUE)?;
                let v = js_trim(self.text(j)).to_owned();
                self.db.set_acc_descr(&v);
                items.push(Item::Noop);
                self.simple();
            }
            t::ACC_DESCR_MULTILINE_VALUE => {
                self.i += 1;
                let v = js_trim(self.text(from)).to_owned();
                self.db.set_acc_descr(&v);
                items.push(Item::Noop);
                self.simple();
            }
            t::HIDE_EMPTY => {
                self.i += 1;
                items.push(Item::Noop);
                self.simple();
            }
            t::SCALE => {
                self.i += 1;
                self.expect(WIDTH)?;
                items.push(Item::Noop);
                self.simple();
                let at = self.span(from);
                self.warning(
                    "SCALE_IGNORED",
                    "`scale … width` does nothing (v12 ignores it too): set the width with `state.useMaxWidth` or the container instead.".into(),
                    at,
                );
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// `idStatement`: `A`, `[*]`, `A:::cls`. Returns the item and the name as written.
    fn id_statement(&mut self, scope: Option<&Scope>, end: bool) -> Rule<(StateItem, String)> {
        let j = self.expect(ID_KINDS)?;
        let name = js_trim(self.text(j)).to_owned();
        let ast = self.ids.node(&key_of(&name, scope, end));
        let range = self.span(j);
        let mut item = StateItem::new(name.clone(), Some("default"), ast, range);
        item.description = Some(Desc::Str(String::new()));
        if self.kind() == t::STYLE_SEPARATOR {
            self.i += 1;
            let c = self.expect(ID_ONLY)?;
            item.classes = Some(vec![js_trim(self.text(c)).to_owned()]);
            item.range = self.span(j);
        }
        Ok((item, name))
    }

    fn state_or_transition(&mut self, scope: Option<&Scope>, items: &mut Vec<Item>) -> Rule {
        let (mut item, name) = self.id_statement(scope, false)?;
        if self.kind() == t::DESCR {
            let d = self.i;
            self.i += 1;
            item.description = Some(Desc::Str(trim_colon(self.text(d))));
            items.push(Item::State(item));
            return Ok(());
        }
        if self.kind() != t::ARROW {
            items.push(Item::State(item));
            return Ok(());
        }
        self.i += 1;
        let (item2, name2) = self.id_statement(scope, true)?;
        let ast = self
            .ids
            .edge(&key_of(&name, scope, false), &key_of(&name2, scope, true));
        let mut description = None;
        if self.kind() == t::DESCR {
            let d = self.i;
            self.i += 1;
            description = Some(trim_colon(self.text(d)));
        }
        items.push(Item::Relation {
            state1: Box::new(item),
            state2: Box::new(item2),
            ast,
            description,
        });
        Ok(())
    }

    /// `state "…" as X`, optionally with a body.
    ///
    /// The description is a markdown string when its text, without the quotes, is one pair of
    /// backticks round text with none (#1368).
    fn described_state(&mut self, scope: Option<&Scope>, items: &mut Vec<Item>) -> Rule {
        let from = self.i;
        self.i += 1;
        let descr = self.text(from).to_owned();
        self.expect(AS)?;
        let j = self.expect(ID_ONLY)?;
        let raw = self.text(j).to_owned();
        if self.kind() == t::STRUCT_START {
            return self.composite(scope, items, from, js_trim(&raw).to_owned(), Some(descr));
        }
        let mut id = raw.clone();
        let mut description = Desc::Str(js_trim(&descr).to_owned());
        if raw.contains(':') {
            let mut parts = raw.split(':');
            id = parts.next().unwrap_or("").to_owned();
            let second = parts.next().unwrap_or("").to_owned();
            description = Desc::List(vec![js_trim(&descr).to_owned(), second]);
        }
        let name = js_trim(&id).to_owned();
        let ast = self.ids.node(&key_of(&name, scope, false));
        let range = self.span(from);
        let mut item = StateItem::new(id, Some("default"), ast, range);
        item.description = Some(description);
        item.markdown = markdown_string(&descr);
        items.push(Item::State(item));
        Ok(())
    }

    /// `… { document }`: the `{` is the current token.
    fn composite(
        &mut self,
        scope: Option<&Scope>,
        items: &mut Vec<Item>,
        from: usize,
        name: String,
        descr: Option<String>,
    ) -> Rule {
        let open = self.i;
        self.i += 1;
        let depth = scope.map_or(0, |s| s.depth) + 1;
        let ast = self.ids.subgraph(&name);
        let mut body = Vec::new();
        if depth as f64 > self.max_depth {
            let at = self.own(open);
            self.error(
                "DEPTH_LIMIT",
                format!(
                    "Composite states are nested {depth} deep here, over the limit of {}. The limit is set by the page or app that renders the diagram.",
                    naiad_core::jsnum::to_string(self.max_depth)
                ),
                at,
            );
            self.skip_body();
        } else {
            let inner = Scope {
                name: name.clone(),
                depth,
            };
            self.document(Some(&inner), &mut body);
        }
        if self.kind() == t::STRUCT_STOP {
            self.i += 1;
        } else {
            let opener = self.own(open);
            let line = self.line_of(opener.0);
            self.error(
                "UNCLOSED_COMPOSITE",
                format!(
                    "Unclosed composite state: the `{{` of `{name}` at line {line} has no closing `}}`. Add `}}` after its last statement."
                ),
                opener,
            );
        }
        let range = self.span(from);
        let tail = split_regions(&name, &mut body, &mut self.region_count);
        let mut item = StateItem::new(name, Some("default"), ast, range);
        item.markdown = descr.as_deref().is_some_and(markdown_string);
        item.description = Some(Desc::Str(descr.unwrap_or_default()));
        item.doc = Some(body);
        item.tail = tail;
        items.push(Item::State(item));
        Ok(())
    }

    /// Past the body of a composite nested over the limit, to its `}`.
    fn skip_body(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.kind() {
                kind::EOF => return,
                t::STRUCT_START => depth += 1,
                t::STRUCT_STOP => {
                    if depth == 0 {
                        return;
                    }
                    depth -= 1;
                }
                _ => {}
            }
            self.i += 1;
        }
    }

    /// `note left of A : …`, `note right of A … end note`, `note "…" as N`.
    fn note(&mut self, scope: Option<&Scope>, items: &mut Vec<Item>) -> Rule {
        let from = self.i;
        self.i += 1;
        let k = self.kind();
        if k == t::NOTE_TEXT {
            // A floating note: jison's grammar accepts it and v12 draws nothing.
            self.i += 1;
            self.expect(AS)?;
            self.expect(ID_ONLY)?;
            self.ids.statement("note");
            items.push(Item::Noop);
            let at = self.span(from);
            self.warning(
                "FLOATING_NOTE",
                "A note with `as` is not attached to a state and is not drawn: write `note left of <state>` or `note right of <state>`.".into(),
                at,
            );
            return Ok(());
        }
        if k != t::LEFT_OF && k != t::RIGHT_OF {
            return self.fail(NOTE_AFTER, None);
        }
        let position = js_trim(self.text(self.i)).to_owned();
        self.i += 1;
        let j = self.expect(ID_ONLY)?;
        let target = js_trim(self.text(j)).to_owned();
        if self.kind() == kind::ERROR {
            let r = self.own(from);
            let line = self.line_of(r.0);
            self.error(
                "UNCLOSED_NOTE",
                format!(
                    "Unclosed note: the note on `{target}` at line {line} has no text. Write it after `:` on the same line, or on the lines after it and end it with `end note`."
                ),
                r,
            );
            return Err(Stop);
        }
        let tj = self.expect(NOTE_TEXT)?;
        let text = js_trim(self.text(tj)).to_owned();
        let note_ast = self.ids.statement("note");
        let ast = self.ids.node(&key_of(&target, scope, false));
        let range = self.own(j);
        let mut item = StateItem::new(target, None, ast, range);
        item.note = Some(NoteItem {
            position,
            text,
            ast: note_ast,
        });
        items.push(Item::State(item));
        Ok(())
    }

    /// `click A "url" "tooltip"` / `click A href "url"`, then a line break.
    fn click(&mut self, items: &mut Vec<Item>) -> Rule {
        self.i += 1;
        let j = self.expect(ID_KINDS)?;
        let name = js_trim(self.text(j)).to_owned();
        let url;
        let mut tooltip = String::new();
        if self.kind() == t::HREF {
            self.i += 1;
            let s = self.expect(STRING)?;
            url = self.text(s).to_owned();
        } else {
            let s = self.expect(STRING)?;
            url = self.text(s).to_owned();
            let s = self.expect(STRING)?;
            tooltip = self.text(s).to_owned();
        }
        self.expect(NL)?;
        let from = self.stmt_from;
        let ast = self.ids.statement("st");
        let range = self.span(from);
        items.push(Item::Click {
            id: name.clone(),
            url,
            tooltip,
            ast,
        });
        self.clicks.push((name, range));
        Ok(())
    }

    /// Records the `state X` word at token `j`. v12's lexer reads each word of `state A B` (or
    /// `state A: text`) as its own `state X`; a word right after another on the same line joins
    /// that line's record, so the line gets one warning (#362, D609).
    fn declare(&mut self, j: usize, name: String, range: (usize, usize)) {
        let own = self.own(j);
        let joins = self.last_declared == Some(j.wrapping_sub(1))
            && self
                .declared
                .last()
                .is_some_and(|prev| !self.src[prev.1.1..own.0].contains(&u16::from(b'\n')));
        if joins {
            let words = String::from_utf16_lossy(&self.src[self.first_word..own.1]);
            let prev = self.declared.last_mut().expect("joins a record");
            prev.1 = (prev.1.0, own.1);
            prev.2 = Some(words);
        } else {
            self.declared.push((name, range, None));
            self.first_word = own.0;
        }
        self.last_declared = Some(j);
    }

    /// `state X` lines that draw nothing, and `click` links that are not drawn.
    fn undrawn_notices(&mut self, model: &StateModel) {
        let drawn: std::collections::HashSet<&str> =
            model.states.iter().map(|s| s.id.as_str()).collect();
        for (name, range, words) in std::mem::take(&mut self.declared) {
            if let Some(words) = words {
                self.warning("STATE_NOT_DRAWN", line_message(&name, &words), range);
                continue;
            }
            if drawn.contains(name.as_str()) {
                continue;
            }
            self.warning(
                "STATE_NOT_DRAWN",
                format!(
                    "`state {name}` on its own declares nothing, so `{name}` is not drawn: mention it in a transition or give it a description, e.g. `{name} : text`."
                ),
                range,
            );
        }
        let composites: std::collections::HashSet<&str> = model
            .states
            .iter()
            .filter(|s| s.kind == "composite")
            .map(|s| s.id.as_str())
            .collect();
        for (name, range) in std::mem::take(&mut self.clicks) {
            if composites.contains(name.as_str()) {
                self.warning(
                    "LINK_NOT_DRAWN",
                    format!("`{name}` is a composite state, and only simple states take a `click` link: this one is not drawn."),
                    range,
                );
            } else if !drawn.contains(name.as_str()) {
                self.warning(
                    "LINK_NOT_DRAWN",
                    format!("`{name}` is not drawn, so its `click` link is not either: mention it in a transition or give it a description."),
                    range,
                );
            }
        }
    }
}

/// Whether the quoted description `descr`, without its quotes, was written as a markdown string
/// (`"`…`"`, #1368): one pair of backticks.
fn markdown_string(descr: &str) -> bool {
    js_trim(descr)
        .strip_prefix('`')
        .and_then(|t| t.strip_suffix('`'))
        .is_some_and(|t| !t.contains('`'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_ok(src: &str) -> StateModel {
        let (m, d) = parse(src, None, &ParseOptions::default());
        assert!(d.iter().all(|d| d.severity != Severity::Error), "{d:?}");
        m
    }

    #[test]
    fn simple_transitions() {
        let m = parse_ok("stateDiagram-v2\n  [*] --> A\n  A --> B : go\n  B --> [*]");
        let ids: Vec<&str> = m.states.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["root_start", "A", "B", "root_end"]);
        assert_eq!(m.transitions[1].label, "go");
        assert_eq!(m.transitions[0].ast, "e:[*]start>A");
    }

    #[test]
    fn composite_and_regions() {
        let m = parse_ok("stateDiagram-v2\n  state C {\n    a --> b\n    --\n    c --> d\n  }");
        assert_eq!(m.regions.len(), 2);
        assert_eq!(m.regions[0].id, "C:region1");
        assert_eq!(m.states[0].kind, "composite");
    }
}
