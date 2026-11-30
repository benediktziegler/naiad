// Ported from @mermaid-js/diagram-mindmap 13.0.0-alpha.1, `src/parser/parser.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Mindmap parser: recursive descent over the lexer's tokens, producing a [`MindmapModel`]
//! and diagnostics. The grammar is v12's `mindmap.jison`, ported rule for rule:
//!
//! ```text
//! start     = [ SPACELINE ( SPACELINE | NL )* ] MINDMAP [ NL ] ( statement stop )+
//! stop      = ( NL | EOF | SPACELINE ) ( NL | EOF )*
//! statement = SPACELIST [ node | ICON | CLASS ] | SPACELINE | node | ICON | CLASS
//! node      = NODE_ID [ shape ] | shape ;   shape = NODE_DSTART NODE_DESCR NODE_DEND
//! ```
//!
//! v12's DB adds two errors: a second root and a decoration before any node. Parents come
//! from a stack of open nodes, in linear time. Unlike jison the parser does not stop at the
//! first error: it reports it, skips to the next line and carries on.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use.

use naiad_core::parser_kit::{
    AstIds, KindSet, LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, kind,
    source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::lexer::lex;
use crate::model::{ColorBy, Icon, MindmapModel, Node, Shape, mindmap_sections};
use crate::tokens as t;

/// Whether `src` is a mindmap, as v12's detector saw it (`/^\s*mindmap/`, case-sensitive).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("mindmap")
}

/// What a parse may read and how much: upstream's `ParseOptions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseOptions {
    /// How nodes get their colour section.
    pub color_by: ColorBy,
    /// The most nodes (`NODE_LIMIT`).
    pub max_nodes: usize,
    /// The deepest nesting (`DEPTH_LIMIT`).
    pub max_depth: usize,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            color_by: ColorBy::Branch,
            max_nodes: 10_000,
            max_depth: 100,
        }
    }
}

impl ParseOptions {
    /// The options for a render's resource limits: upstream's plugin hands the parser the
    /// integrator's `maxNodes` and `maxDepth` (see [`naiad_core::limits`]).
    pub fn with_limits(limits: &naiad_core::limits::Limits) -> Self {
        Self {
            max_nodes: limits.nodes(),
            max_depth: limits.depth(),
            ..Self::default()
        }
    }
}

/// Comments, and the text jison matched without returning a token.
const SKIPPED: KindSet = KindSet::of(&[
    kind::COMMENT,
    kind::DIRECTIVE,
    kind::SPACE,
    t::ICON_START,
    t::ICON_END,
    t::CLASS_START,
    t::CLASS_END,
    t::STRING_START,
    t::STRING_END,
    t::MD_STRING_START,
    t::MD_STRING_END,
]);

const HEADER: &[&str] = &["`mindmap`"];
const STATEMENT: &[&str] = &[
    "a node such as `root` or `id[text]`",
    "a `::icon(…)` or `:::class` line",
];
const LINE_BREAK: &[&str] = &["a line break"];
const TEXT: &[&str] = &["the text of the node"];
const HEADER_HINT: &str = "a mindmap starts with `mindmap`";
const ONE_HEADER: &str = "`mindmap` starts the diagram and comes only once";
const BRACE_HINT: &str = "a hexagon is written `{{text}}`";
const DECORATION_HINT: &str =
    "an `::icon(…)` or `:::class` goes on a line of its own, after its node";
const ONE_NODE_HINT: &str = "each node goes on a line of its own";
const BARE_CLASS_HINT: &str = "a bare `:::` takes the line break after it";
const AFTER_BLANK_HINT: &str = "remove a blank or comment line above it: a line may not follow two of them in a row, or one right after `mindmap`";

/// The closer an opener reads best with, for messages (any closer parses, as in v12).
fn closer_of(open: &str) -> &'static str {
    match open {
        "[" => "]",
        "(" => ")",
        "((" => "))",
        ")" => "(",
        "))" => "((",
        "{{" => "}}",
        "-)" => "(-",
        "(-" => "-)",
        _ => ")",
    }
}

/// v12 `getType`: the shape from the opener, `(` by its closer too.
fn shape_of(open: &str, close: &str) -> Shape {
    match open {
        "[" => Shape::Rect,
        "(" => {
            if close == ")" {
                Shape::Rounded
            } else {
                Shape::Cloud
            }
        }
        "((" => Shape::Circle,
        ")" => Shape::Cloud,
        "))" => Shape::Bang,
        "{{" => Shape::Hexagon,
        _ => Shape::Default,
    }
}

/// JavaScript `formatExpected`: `a`, `a or b`, `a, b or c`.
fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// The HTML class-attribute blanks a `:::` line splits at.
fn class_blank(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{c}' | '\r' | ' ')
}

/// Parses a mindmap with the default options. Never fails: problems are error diagnostics.
/// Without `pre`, the source is preprocessed here and the preprocessor's diagnostics come
/// first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (MindmapModel, Vec<Diagnostic>) {
    parse_with(src, pre, &ParseOptions::default())
}

/// [`parse`] with options.
pub fn parse_with(
    src: &str,
    pre: Option<&Preprocessed>,
    options: &ParseOptions,
) -> (MindmapModel, Vec<Diagnostic>) {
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
    let mut p = MindmapParser::new(&utf, pre, options);
    p.start();
    p.document();
    diagnostics.extend(p.diags.iter().map(|(code, message, (s, e))| Diagnostic {
        code: (*code).to_owned(),
        message: message.clone(),
        severity: Severity::Error,
        range: utf.range(*s, *e),
    }));
    let mut nodes = std::mem::take(&mut p.nodes);
    for n in &mut nodes {
        if let Some(icon) = &mut n.icon {
            let (s, e) = (icon.range.start, icon.range.end);
            icon.range = utf.range(s, e);
        }
    }
    let sections = mindmap_sections(&nodes, options.color_by);
    for (n, s) in nodes.iter_mut().zip(sections) {
        n.section = s;
    }
    (
        MindmapModel {
            nodes,
            color_by: options.color_by,
        },
        diagnostics,
    )
}

/// Thrown inside the parser after a diagnostic is recorded; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

/// An open node: its index and level.
struct Open {
    index: usize,
    level: usize,
}

/// What a node statement read.
struct Parts {
    node_id: Option<String>,
    label: String,
    shape: Shape,
    indent: usize,
    markdown: bool,
}

struct MindmapParser<'a> {
    src: &'a [u16],
    view: SourceView,
    tokens: TokenStream,
    pos: usize,
    ids: AstIds,
    diags: Vec<(&'static str, String, (usize, usize))>,
    lines: Option<LineIndex>,
    nodes: Vec<Node>,
    /// The chain of open nodes: the root, …, the last node added.
    open: Vec<Open>,
    /// The first node's indent; v12's `baseLevel`.
    base: usize,
    /// The model node the next decoration applies to: the last node added.
    last: Option<usize>,
    /// A node statement was read, added or not (the AST's last node).
    any_node: bool,
    after_blank: bool,
    line_ended: bool,
    header_seen: bool,
    max_nodes: usize,
    max_depth: usize,
    too_many: bool,
    too_deep: bool,
}

impl<'a> MindmapParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed, options: &ParseOptions) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let view = source_view(src, body, &directives, SourceViewOptions::default());
        let tokens = lex(src, body, &view);
        let mut p = Self {
            src,
            view,
            tokens,
            pos: 0,
            ids: AstIds::default(),
            diags: Vec::new(),
            lines: None,
            nodes: Vec::new(),
            open: Vec::new(),
            base: 0,
            last: None,
            any_node: false,
            after_blank: false,
            line_ended: false,
            header_seen: false,
            max_nodes: options.max_nodes,
            max_depth: options.max_depth,
            too_many: false,
            too_deep: false,
        };
        p.pos = p.skip(0);
        p
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn last_index(&self) -> usize {
        self.tokens.len() - 1
    }

    fn skip(&self, mut i: usize) -> usize {
        let last = self.last_index();
        while i < last && SKIPPED.has(self.tokens.kind[i]) {
            i += 1;
        }
        i.min(last)
    }

    fn kind_at(&self, j: usize) -> u16 {
        self.tokens.kind.get(j).copied().unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.pos)
    }

    /// Moves to the next significant token and returns the index moved from.
    fn next(&mut self) -> usize {
        let from = self.pos;
        self.pos = self.skip(from + 1);
        from
    }

    fn eat(&mut self, k: u16) {
        if self.kind() == k {
            self.next();
        }
    }

    fn start_of(&self, j: usize) -> usize {
        self.tokens.start.get(j).map_or(0, |&s| s as usize)
    }

    fn end_of(&self, j: usize) -> usize {
        self.tokens.end.get(j).map_or(0, |&s| s as usize)
    }

    fn range(&self, j: usize) -> (usize, usize) {
        (self.start_of(j), self.end_of(j))
    }

    /// A token's text as v12's parser read it (removed spans dropped, entities decoded).
    fn raw_units(&self, j: usize) -> Vec<u16> {
        cook(self.src, self.start_of(j), self.end_of(j), &self.view)
    }

    fn raw(&self, j: usize) -> String {
        string(&self.raw_units(j))
    }

    /// The index of the token of `k` next to `j` in direction `step`, past comments and
    /// directives; `None` when the next other token is not of `k`.
    fn beside(&self, j: usize, forward: bool, k: u16) -> Option<usize> {
        let mut i = j;
        loop {
            if forward {
                i += 1;
                if i >= self.tokens.len() {
                    return None;
                }
            } else {
                i = i.checked_sub(1)?;
            }
            let kk = self.kind_at(i);
            if kk == k {
                return Some(i);
            }
            if kk != kind::COMMENT && kk != kind::DIRECTIVE {
                return None;
            }
        }
    }

    /// The whole decoration whose text is token `j`.
    fn decoration_range(&self, j: usize) -> (usize, usize) {
        let icon = self.kind_at(j) == t::ICON;
        let inner = self.range(j);
        let opener = self.beside(j, false, if icon { t::ICON_START } else { t::CLASS_START });
        let closer = if icon {
            self.beside(j, true, t::ICON_END)
        } else {
            None
        };
        (
            opener.map_or(inner.0, |o| self.start_of(o)),
            closer.map_or(inner.1, |c| self.end_of(c)),
        )
    }

    /// The kind of the significant token after an indent at the cursor (else the cursor's).
    fn after_indent(&self) -> u16 {
        if self.kind() != t::SPACE_LIST {
            return self.kind();
        }
        self.kind_at(self.next_significant(self.pos))
    }

    fn next_significant(&self, j: usize) -> usize {
        let last = self.last_index();
        let mut next = j + 1;
        while next < last && SKIPPED.has(self.kind_at(next)) {
            next += 1;
        }
        next
    }

    /// Whether nothing but line breaks and blank lines follows from token `j` on.
    fn only_separators_from(&self, j: usize) -> bool {
        let len = self.tokens.len();
        let mut i = j;
        while i < len {
            let k = self.kind_at(i);
            if k == kind::EOF {
                return true;
            }
            let blank_line = k == t::SPACE_LINE && !self.raw(i).contains("%%");
            if k != kind::NEWLINE && k != t::EOF && !blank_line {
                return false;
            }
            if i == len - 1 {
                return true;
            }
            i = self.next_significant(i);
        }
        true
    }

    fn is_stop(k: u16) -> bool {
        k == kind::NEWLINE || k == t::EOF || k == t::SPACE_LINE
    }

    fn is_node_start(k: u16) -> bool {
        k == t::NODE_ID || k == t::NODE_DSTART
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
        self.diags.push((code, message, range));
    }

    /// How an error message names the current token (the one after it, for an indent).
    fn found(&self) -> String {
        let mut j = self.pos;
        if self.kind() == t::SPACE_LIST {
            let next = self.next_significant(j);
            let after = self.kind_at(next);
            if !Self::is_stop(after) && after != kind::EOF {
                j = next;
            }
        }
        let k = self.kind_at(j);
        if k == kind::EOF || k == t::EOF || self.only_separators_from(j) {
            return "the end of the text".into();
        }
        if k == kind::NEWLINE {
            return "a line break".into();
        }
        let raw = if k == t::ICON || k == t::CLASS {
            let (s, e) = self.decoration_range(j);
            string(&self.src[s..e])
        } else {
            self.raw(j)
        };
        let text = js_trim(&raw);
        if k == t::SPACE_LINE {
            return if text.contains("%%") {
                "a comment".into()
            } else {
                "a blank line".into()
            };
        }
        if text.is_empty() {
            return "blanks".into();
        }
        let line = text
            .split(['\n', '\r', '\u{2028}', '\u{2029}'])
            .next()
            .unwrap_or("");
        let units: Vec<u16> = line.encode_utf16().collect();
        let cut = if units.len() > 24 {
            string(&units[..24])
        } else {
            line.to_owned()
        };
        if cut.encode_utf16().count() < text.encode_utf16().count() {
            format!("`{cut}…`")
        } else {
            format!("`{text}`")
        }
    }

    /// Reports what was found where `names` were expected.
    fn report(&mut self, names: &[&str], hint: Option<&str>) {
        let at = self.range(self.pos);
        let mut message = format!("Expected {}, got {}.", format_expected(names), self.found());
        if let Some(hint) = hint {
            message.pop();
            message.push_str(&format!("; {hint}."));
        }
        self.error("UNEXPECTED", message, at);
    }

    /// Reports, then stops the statement.
    fn fail<T>(&mut self, names: &[&str], hint: Option<&str>) -> Rule<T> {
        self.report(names, hint);
        Err(Stop)
    }

    /// Skips to the next separator after an error, and past it.
    fn recover(&mut self) {
        while self.kind() != kind::EOF && !Self::is_stop(self.kind()) {
            self.next();
        }
        self.separator();
    }

    // ---- grammar ----------------------------------------------------------------------------

    /// `start`: blank and comment lines, then `mindmap` and an optional line break.
    fn start(&mut self) {
        if self.kind() == t::SPACE_LINE {
            self.next();
            while self.kind() == t::SPACE_LINE || self.kind() == kind::NEWLINE {
                self.next();
            }
        }
        if self.kind() == t::MINDMAP {
            self.header();
        } else {
            self.report(HEADER, Some(HEADER_HINT));
        }
    }

    fn header(&mut self) {
        self.header_seen = true;
        self.next();
        self.eat(kind::NEWLINE);
    }

    /// `document`: statements, each followed by a separator, to the end.
    fn document(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF {
                break;
            }
            if !self.header_seen && k == t::MINDMAP {
                self.header();
                continue;
            }
            if !self.header_seen && Self::is_stop(k) {
                self.separator();
                continue;
            }
            if self.statement().and_then(|()| self.stop()).is_err() {
                self.recover();
            }
        }
    }

    /// `stop`: a line break, the end, or a blank or comment line; then line breaks.
    fn stop(&mut self) -> Rule {
        if self.line_ended {
            self.line_ended = false;
            return Ok(());
        }
        if Self::is_stop(self.kind()) {
            self.separator();
            return Ok(());
        }
        if self.kind() == kind::EOF {
            return self.ends_open();
        }
        let k = self.kind();
        let bare_class = self.beside(self.pos, false, t::CLASS_END).is_some();
        if self.after_blank || bare_class {
            let hint = if self.after_blank {
                AFTER_BLANK_HINT
            } else {
                BARE_CLASS_HINT
            };
            self.report(LINE_BREAK, Some(hint));
            return Ok(());
        }
        let after = self.after_indent();
        let hint = if after == t::ICON || after == t::CLASS {
            Some(DECORATION_HINT)
        } else if Self::is_node_start(after) {
            Some(ONE_NODE_HINT)
        } else if k == t::MINDMAP {
            Some(ONE_HEADER)
        } else if k == kind::ERROR {
            Some(BRACE_HINT)
        } else {
            None
        };
        self.fail(LINE_BREAK, hint)
    }

    /// The separator tokens at the cursor: one of `stop`'s, then line breaks and the end.
    fn separator(&mut self) {
        if self.kind() == kind::EOF {
            return;
        }
        self.next();
        while self.kind() == kind::NEWLINE || self.kind() == t::EOF {
            self.next();
        }
    }

    /// The text ended inside an icon, a shape or a string: report what was left open.
    fn ends_open<T>(&mut self) -> Rule<T> {
        for j in (0..self.tokens.len()).rev() {
            let k = self.kind_at(j);
            match k {
                t::ICON_START => return self.unclosed("UNCLOSED_ICON", "icon", "::icon(", ")", j),
                t::STRING_START => {
                    return self.unclosed("UNCLOSED_STRING", "string", "\"", "\"", j);
                }
                t::MD_STRING_START => {
                    return self.unclosed("UNCLOSED_STRING", "string", "\"`", "`\"", j);
                }
                t::NODE_DSTART => {
                    let open = self.raw(j);
                    let close = closer_of(&open);
                    return self.unclosed("UNCLOSED_SHAPE", "shape", &open, close, j);
                }
                t::ICON_END | t::STRING_END | t::MD_STRING_END | t::NODE_DEND => break,
                _ => {}
            }
        }
        self.fail(LINE_BREAK, None)
    }

    fn unclosed<T>(
        &mut self,
        code: &'static str,
        what: &str,
        open: &str,
        close: &str,
        j: usize,
    ) -> Rule<T> {
        let at = self.range(j);
        let line = self.line_of(at.0);
        self.error(
            code,
            format!(
                "Unclosed {what}: the `{open}` at line {line} has no closing `{close}`. Add `{close}` after its text."
            ),
            at,
        );
        Err(Stop)
    }

    /// `statement`.
    fn statement(&mut self) -> Rule {
        let k = self.kind();
        self.after_blank = false;
        if k == t::SPACE_LIST {
            let j = self.next();
            let indent = self.raw_units(j).len();
            let n = self.kind();
            if Self::is_node_start(n) {
                return self.node(indent);
            }
            if n == t::ICON || n == t::CLASS {
                self.decoration();
                return Ok(());
            }
            if n == t::SPACE_LIST && self.beside(self.pos, false, t::CLASS_END).is_some() {
                // A bare `:::` took the line break: one error, and the next line is still read.
                self.report(LINE_BREAK, Some(BARE_CLASS_HINT));
                self.line_ended = true;
                return Ok(());
            }
            if !Self::is_stop(n) && n != kind::EOF {
                return self.bad_statement();
            }
            return Ok(());
        }
        if k == t::SPACE_LINE {
            self.next();
            self.after_blank = true;
            return Ok(());
        }
        if Self::is_node_start(k) {
            return self.node(0);
        }
        if k == t::ICON || k == t::CLASS {
            self.decoration();
            return Ok(());
        }
        self.bad_statement()
    }

    fn bad_statement(&mut self) -> Rule {
        let hint = match self.kind() {
            t::MINDMAP => Some(ONE_HEADER),
            kind::ERROR => Some(BRACE_HINT),
            _ => None,
        };
        self.fail(STATEMENT, hint)
    }

    /// `node`: an id, then an optional shape, or a shape.
    fn node(&mut self, indent: usize) -> Rule {
        let first = self.pos;
        let mut node_id = None;
        if self.kind() == t::NODE_ID {
            let j = self.next();
            node_id = Some(self.raw(j));
        }
        let mut parts = Parts {
            label: node_id.clone().unwrap_or_default(),
            node_id,
            shape: Shape::Default,
            indent,
            markdown: false,
        };
        let range_start = self.start_of(first);
        let mut range_end = self.end_of(first);
        // A node that fails inside its shape is still added, with the text read so far.
        let mut failed = false;
        if self.kind() == t::NODE_DSTART {
            failed = self.shape(&mut parts, &mut range_end).is_err();
        }
        self.add_node(parts, (range_start, range_end));
        if failed { Err(Stop) } else { Ok(()) }
    }

    /// `NODE_DSTART NODE_DESCR NODE_DEND`, into `parts` as far as it gets.
    fn shape(&mut self, parts: &mut Parts, end: &mut usize) -> Rule {
        let open = self.next();
        let opener = self.raw(open);
        parts.shape = shape_of(&opener, "");
        *end = self.end_of(open);
        if self.kind() != t::NODE_DESCR {
            if self.kind() == kind::EOF {
                return self.ends_open();
            }
            return self.fail(TEXT, None);
        }
        let text = self.next();
        parts.label = self.raw(text);
        parts.markdown = text > 0 && self.kind_at(text - 1) == t::MD_STRING_START;
        *end = self.end_of(text);
        if self.kind() != t::NODE_DEND {
            if self.kind() == kind::EOF {
                return self.ends_open();
            }
            let want = format!("`{}`", closer_of(&opener));
            return self.fail(&[want.as_str()], None);
        }
        let close = self.next();
        parts.shape = shape_of(&opener, &self.raw(close));
        *end = self.end_of(close);
        Ok(())
    }

    /// v12 `addNode`: the node's place in the tree, or the second-root error.
    fn add_node(&mut self, parts: Parts, range: (usize, usize)) {
        let Parts {
            node_id,
            label,
            shape,
            indent,
            markdown,
        } = parts;
        let id = node_id.unwrap_or_else(|| label.clone());
        let ast = self.ids.node(js_trim(&id));
        self.any_node = true;
        let first = self.nodes.is_empty();
        if first {
            self.base = indent;
        }
        if !first && indent <= self.base {
            // v12: no earlier node has a smaller level, and only the first node is the root.
            self.last = None;
            self.error(
                "MINDMAP_SECOND_ROOT",
                format!(
                    "There can be only one root. No parent could be found for (\"{label}\"). Indent it deeper than the first node, the root."
                ),
                range,
            );
            return;
        }
        let level = if first { 0 } else { indent - self.base };
        // The nearest open node with a smaller level: v12's backward scan finds the same one.
        let mut top = self.open.len();
        while top > 0 && self.open[top - 1].level >= level {
            top -= 1;
        }
        let parent = top.checked_sub(1).map(|t| self.open[t].index);
        self.open.truncate(top);
        let index = self.nodes.len();
        let depth = parent.map_or(0, |p| self.nodes[p].depth + 1);
        if let Some(p) = parent {
            self.nodes[p].children.push(index);
        }
        self.nodes.push(Node {
            ast,
            id,
            label,
            shape,
            level,
            depth,
            parent,
            children: Vec::new(),
            classes: Vec::new(),
            icon: None,
            section: None,
            markdown,
        });
        self.last = Some(index);
        self.open.push(Open { index, level });
        self.check_limits(depth, range);
    }

    /// The integrator's node and depth caps: each reported once, at the first breach.
    fn check_limits(&mut self, depth: usize, range: (usize, usize)) {
        if self.nodes.len() > self.max_nodes && !self.too_many {
            self.too_many = true;
            let max = self.max_nodes;
            self.error(
                "NODE_LIMIT",
                format!(
                    "The diagram has more than {max} nodes, the limit. The limit is set by the page or app that renders the diagram."
                ),
                range,
            );
        }
        if depth > self.max_depth && !self.too_deep {
            self.too_deep = true;
            let max = self.max_depth;
            self.error(
                "DEPTH_LIMIT",
                format!(
                    "Nodes are nested {depth} deep here, over the limit of {max}. The limit is set by the page or app that renders the diagram."
                ),
                range,
            );
        }
    }

    /// `ICON` or `CLASS`: v12 `decorateNode`, on the last node in source order.
    fn decoration(&mut self) {
        let icon = self.kind() == t::ICON;
        let j = self.next();
        let text = self.raw(j);
        let inner = self.range(j);
        let range = self.decoration_range(j);
        if !self.any_node {
            let what = if icon {
                "An `::icon(…)`"
            } else {
                "A `:::class`"
            };
            self.error(
                "MINDMAP_DECORATION_BEFORE_NODE",
                format!(
                    "{what} line decorates the node before it, and there is none here. Write it on the line after its node."
                ),
                range,
            );
            return;
        }
        // On a rejected second root: nothing in the model.
        let Some(node) = self.last else {
            return;
        };
        let node = &mut self.nodes[node];
        if icon {
            node.icon = Some(Icon {
                text,
                range: naiad_core::Range {
                    start: inner.0,
                    end: inner.1,
                },
            });
        } else {
            node.classes = text
                .split(class_blank)
                .filter(|w| !w.is_empty())
                .map(str::to_owned)
                .collect();
        }
    }
}
