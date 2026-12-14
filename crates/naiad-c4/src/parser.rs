// Ported from @mermaid-js/diagram-c4 13.0.0-beta.4, `src/parser/parser.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! C4 parser: a linear descent over the lexer's tokens, producing a [`C4Model`] and
//! diagnostics. The grammar:
//!
//! ```text
//! diagram   = { NEWLINE } header NEWLINE statement { separator statement } [ NEWLINE ] EOF
//! separator = NEWLINE | (nothing, between an other statement and a diagram statement)
//! statement = other | element | relation | style | boundary
//! boundary  = macro arguments ( "{" NEWLINE | NEWLINE "{" [ NEWLINE ] )
//!             diagramStatement { separator statement } [ NEWLINE ] "}"
//! arguments = "(" argument { argument } ")"     (commas carry nothing, as in v12)
//! argument  = text | '"' text '"' | "$" name '="' value '"' | empty
//! ```
//!
//! Boundaries nest without recursion (an explicit stack). Unlike jison the parser does not stop
//! at the first error: it reports it, skips to the next line and carries on; a boundary whose
//! statement failed still opens at its `{`, so its `}` closes it.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use.

use naiad_core::parser_kit::{
    KindSet, LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, cu, is_space,
    kind, source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::builder::{Arg, BoundaryMacro, Builder, ELEMENT, TECHN_ELEMENT, Table};
use crate::lexer::lex;
use crate::model::{C4Model, is_markdown_string};
use crate::tokens as t;

/// Whether `src` is a C4 diagram: one of the five headers, word-bounded, where the diagram
/// starts.
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    let rest = &src[diagram_start(src, pre)..];
    for h in [
        "C4Context",
        "C4Container",
        "C4Component",
        "C4Dynamic",
        "C4Deployment",
    ] {
        if let Some(after) = rest.strip_prefix(h)
            && !after
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return true;
        }
    }
    false
}

/// Comments and the text the parser needs no more than jison did.
const SKIPPED: KindSet = KindSet::of(&[
    kind::COMMENT,
    kind::DIRECTIVE,
    kind::SPACE,
    t::COMMA,
    t::ACC_DESCR_BLOCK_START,
    t::ACC_DESCR_BLOCK_END,
]);

/// The other statements: title and accessibility.
const OTHER: KindSet = KindSet::of(&[
    t::TITLE,
    t::ACC_DESCRIPTION,
    t::ACC_TITLE,
    t::ACC_DESCR,
    t::ACC_DESCR_BLOCK_VALUE,
]);

const DIRECTIONS: KindSet = KindSet::of(&[
    t::DIRECTION_TB,
    t::DIRECTION_BT,
    t::DIRECTION_RL,
    t::DIRECTION_LR,
]);

/// Where the text ends: jison's `EOF`, or the stream's end.
const ENDS: KindSet = KindSet::of(&[t::EOF, kind::EOF]);

/// What a statement is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum After {
    Diagram,
    Other,
    /// A boundary's opening, which took its line break.
    Opened,
}

/// A macro keyword's statement.
#[derive(Clone, Copy)]
enum Macro {
    Element(&'static str, &'static Table),
    Boundary(BoundaryMacro),
    Relation(&'static str, bool),
    ElementStyle,
    RelStyle,
    Layout,
}

const fn boundary(type_: &'static str, splice: Option<&'static str>) -> Macro {
    Macro::Boundary(BoundaryMacro {
        type_,
        splice,
        node_kind: None,
    })
}

const fn deployment(node_kind: &'static str) -> Macro {
    Macro::Boundary(BoundaryMacro {
        type_: "node",
        splice: None,
        node_kind: Some(node_kind),
    })
}

fn macro_of(k: u16) -> Option<Macro> {
    use Macro::{Element as E, Relation as R};
    Some(match k {
        t::PERSON => E("person", &ELEMENT),
        t::PERSON_EXT => E("external_person", &ELEMENT),
        t::SYSTEM => E("system", &ELEMENT),
        t::SYSTEM_DB => E("system_db", &ELEMENT),
        t::SYSTEM_QUEUE => E("system_queue", &ELEMENT),
        t::SYSTEM_EXT => E("external_system", &ELEMENT),
        t::SYSTEM_DB_EXT => E("external_system_db", &ELEMENT),
        t::SYSTEM_QUEUE_EXT => E("external_system_queue", &ELEMENT),
        t::CONTAINER => E("container", &TECHN_ELEMENT),
        t::CONTAINER_DB => E("container_db", &TECHN_ELEMENT),
        t::CONTAINER_QUEUE => E("container_queue", &TECHN_ELEMENT),
        t::CONTAINER_EXT => E("external_container", &TECHN_ELEMENT),
        t::CONTAINER_DB_EXT => E("external_container_db", &TECHN_ELEMENT),
        t::CONTAINER_QUEUE_EXT => E("external_container_queue", &TECHN_ELEMENT),
        t::COMPONENT => E("component", &TECHN_ELEMENT),
        t::COMPONENT_DB => E("component_db", &TECHN_ELEMENT),
        t::COMPONENT_QUEUE => E("component_queue", &TECHN_ELEMENT),
        t::COMPONENT_EXT => E("external_component", &TECHN_ELEMENT),
        t::COMPONENT_DB_EXT => E("external_component_db", &TECHN_ELEMENT),
        t::COMPONENT_QUEUE_EXT => E("external_component_queue", &TECHN_ELEMENT),
        t::BOUNDARY => boundary("system", None),
        t::ENTERPRISE_BOUNDARY => boundary("system", Some("ENTERPRISE")),
        t::SYSTEM_BOUNDARY => boundary("system", Some("SYSTEM")),
        t::CONTAINER_BOUNDARY => boundary("container", Some("CONTAINER")),
        t::NODE => deployment("node"),
        t::NODE_L => deployment("nodeL"),
        t::NODE_R => deployment("nodeR"),
        t::REL => R("rel", false),
        t::BI_REL => R("birel", false),
        t::REL_U => R("rel_u", false),
        t::REL_D => R("rel_d", false),
        t::REL_L => R("rel_l", false),
        t::REL_R => R("rel_r", false),
        t::REL_B => R("rel_b", false),
        t::REL_INDEX => R("rel", true),
        t::UPDATE_ELEMENT_STYLE => Macro::ElementStyle,
        t::UPDATE_REL_STYLE => Macro::RelStyle,
        t::UPDATE_LAYOUT_CONFIG => Macro::Layout,
        _ => return None,
    })
}

// ---- messages ---------------------------------------------------------------------------

const HEADER: &[&str] =
    &["`C4Context`, `C4Container`, `C4Component`, `C4Dynamic` or `C4Deployment`"];
const STATEMENT: &[&str] = &[
    "an element such as `Person(alias, \"Label\")`",
    "a relation such as `Rel(from, to, \"Label\")`",
    "a boundary such as `Boundary(alias, \"Label\") {`",
    "a `title`, `accTitle:` or `accDescr` line",
];
const LINE_BREAK: &[&str] = &["a line break"];
const ONE_LINE_HINT: &str = "each statement goes on a line of its own";
const NO_SEMICOLON_HINT: &str = "C4 has no `;`: each statement goes on a line of its own";
const BLANK_BEFORE_PAREN_HINT: &str = "write the `(` right after the macro name, with no blank";
const NAMED_HINT: &str = "a named argument is written `$name=\"value\"`";

/// JavaScript `formatExpected`: `a`, `a or b`, `a, b or c`.
fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// An accessible description as v12 kept it: line indents dropped (`/\n\s+/g` → `\n`).
fn acc_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' && chars.peek().is_some_and(|&n| is_space(n as u32)) {
            while chars.peek().is_some_and(|&n| is_space(n as u32)) {
                chars.next();
            }
        }
    }
    out
}

#[cfg(test)]
mod acc_tests {
    #[test]
    fn drops_indents() {
        assert_eq!(super::acc_text("a\n  b\n\n c"), "a\nb\nc");
    }
}

/// Thrown inside the parser after a diagnostic is recorded; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

/// What a parse may read: upstream's `ParseOptions` (C4 has no limits of its own).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ParseOptions {}

/// Parses a C4 diagram. Never fails: problems are error diagnostics. Without `pre`, the source
/// is preprocessed here and the preprocessor's diagnostics come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (C4Model, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: `maxNodes` caps the elements and
/// boundaries, `maxEdges` the relations, `maxDepth` the boundary nesting (#721).
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &naiad_core::limits::Limits,
) -> (C4Model, Vec<Diagnostic>) {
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
    let mut p = C4Parser::new(&utf, pre);
    let _ = p.guarded(|p| p.header());
    p.body();
    p.end_checks();
    p.check_limits(limits);
    let mut diags = std::mem::take(&mut p.b.diags);
    diags.sort_by_key(|d| d.range.0);
    let c4_type = p.c4_type.take();
    let title = p
        .title
        .take()
        .or_else(|| pre.front_matter.as_ref().and_then(|f| f.title.clone()));
    let acc_title = std::mem::take(&mut p.acc_title);
    let acc_descr = std::mem::take(&mut p.acc_descr);
    let converted: Vec<Diagnostic> = diags
        .iter()
        .map(|d| Diagnostic {
            code: d.code.clone(),
            message: d.message.clone(),
            severity: d.severity,
            range: utf.range(d.range.0, d.range.1),
        })
        .collect();
    let mut model = p.b.model();
    model.c4_type = c4_type;
    model.title = title;
    model.acc_title = acc_title;
    model.acc_descr = acc_descr;
    model.warnings = converted
        .iter()
        .filter(|d| d.severity == Severity::Warning)
        .cloned()
        .collect();
    diagnostics.extend(converted);
    (model, diagnostics)
}

/// One open boundary.
struct Frame {
    /// The boundary statements in it belong to (`-1`: the top level).
    current: i64,
    open: (usize, usize),
    count: usize,
    /// How deep the statements in it sit (a frame without a boundary adds no depth).
    depth: usize,
}

/// A statement that made an element or boundary (`node`) or a relation, for the limits.
struct Made {
    node: bool,
    depth: usize,
    range: (usize, usize),
}

/// Where a statement started, for recovery.
#[derive(Clone, Copy)]
struct From {
    pos: usize,
    start: usize,
    frames: usize,
}

struct C4Parser<'a> {
    src: &'a [u16],
    view: SourceView,
    tokens: TokenStream,
    pos: usize,
    b: Builder,
    c4_type: Option<String>,
    title: Option<String>,
    acc_title: String,
    acc_descr: String,
    frames: Vec<Frame>,
    failed: Vec<(usize, usize)>,
    lines: Option<LineIndex>,
    /// What the statements made, in source order.
    made: Vec<Made>,
}

impl<'a> C4Parser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed) -> Self {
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
            b: Builder::new(),
            c4_type: None,
            title: None,
            acc_title: String::new(),
            acc_descr: String::new(),
            frames: Vec::new(),
            failed: Vec::new(),
            lines: None,
            made: Vec::new(),
        };
        p.pos = p.skip(0);
        p
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn skip(&self, mut i: usize) -> usize {
        let last = self.tokens.len() - 1;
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

    fn peek(&self) -> u16 {
        self.kind_at(self.skip(self.pos + 1))
    }

    fn range(&self, j: usize) -> (usize, usize) {
        (
            self.tokens.start.get(j).map_or(0, |&s| s as usize),
            self.tokens.end.get(j).map_or(0, |&s| s as usize),
        )
    }

    fn cur(&self) -> (usize, usize) {
        self.range(self.pos)
    }

    fn start(&self) -> usize {
        self.cur().0
    }

    fn end(&self) -> usize {
        self.cur().1
    }

    fn slice(&self, a: usize, b: usize) -> String {
        let n = self.src.len();
        string(&self.src[a.min(n)..b.min(n).max(a.min(n))])
    }

    /// Token `j`'s text as v12's parser read it (entities as `&…;`, CRLF as LF).
    fn text(&self, j: usize) -> String {
        let (s, e) = self.range(j);
        string(&cook(self.src, s, e, &self.view))
    }

    /// The kind of the next stream token after `j` that is not a comment or directive.
    fn raw_next(&self, j: usize) -> u16 {
        #[allow(clippy::needless_range_loop)] // the stream's length, not `kind`'s
        for i in j + 1..self.tokens.len() {
            let k = self.tokens.kind[i];
            if k != kind::COMMENT && k != kind::DIRECTIVE {
                return k;
            }
        }
        kind::EOF
    }

    /// `r` without the blanks at its ends.
    fn trimmed(&self, r: (usize, usize)) -> (usize, usize) {
        let (mut s, mut e) = r;
        while s < e && is_space(cu(self.src, s)) {
            s += 1;
        }
        while e > s && is_space(cu(self.src, e - 1)) {
            e -= 1;
        }
        (s, e)
    }

    /// A line break, and one after a `%%` comment right after it.
    fn line_breaks(&mut self) -> bool {
        if self.kind() != kind::NEWLINE {
            return false;
        }
        let mut from = self.next();
        while self.kind() == kind::NEWLINE && self.comment_between(from, self.pos) {
            from = self.next();
        }
        true
    }

    /// Whether only trivia, a `%%` comment among it, lies between tokens `a` and `b`.
    fn comment_between(&self, a: usize, b: usize) -> bool {
        let mut comment = false;
        for &k in &self.tokens.kind[a + 1..b] {
            if k == kind::COMMENT {
                comment = true;
            } else if k != kind::SPACE && k != kind::DIRECTIVE {
                return false;
            }
        }
        comment
    }

    /// What the message says was found at the cursor.
    fn found(&self) -> String {
        let k = self.kind();
        if ENDS.has(k) {
            return "the end of the text".into();
        }
        let (s, e) = self.cur();
        if k == kind::NEWLINE || s == e {
            return "a line break".into();
        }
        let units = &self.src[s..e];
        let line: &[u16] = units.split(|&u| u == 10).next().unwrap_or(&[]);
        if line.len() > 40 {
            format!("`{}…`", string(&line[..40]))
        } else {
            format!("`{}`", string(line))
        }
    }

    fn line_of(&mut self, at: usize) -> usize {
        let src = self.src;
        self.lines
            .get_or_insert_with(|| LineIndex::new(src))
            .line(at)
            + 1
    }

    // ---- diagnostics and recovery -------------------------------------------------------------

    /// Reports what was found where `names` were expected, then stops the statement.
    fn fail<T>(&mut self, names: &[&str], hint: Option<&str>) -> Rule<T> {
        let why = hint.map_or(String::new(), |h| format!("; {h}"));
        let message = format!(
            "Expected {}, got {}{why}.",
            format_expected(names),
            self.found()
        );
        let r = self.cur();
        self.b.error("UNEXPECTED", message, r);
        Err(Stop)
    }

    fn unexpected(&mut self, names: &[&str]) {
        let message = format!("Expected {}, got {}.", format_expected(names), self.found());
        let r = self.cur();
        self.b.error("UNEXPECTED", message, r);
    }

    /// The hint for an unexpected character at the cursor.
    fn hint(&self) -> Option<&'static str> {
        if self.kind() != kind::ERROR {
            return None;
        }
        let (s, e) = self.cur();
        let ch = cu(self.src, s);
        if ch == u32::from(b';') {
            return Some(NO_SEMICOLON_HINT);
        }
        if s == e {
            return Some("write the `(` on the line of the macro name");
        }
        if is_space(ch) {
            return Some(BLANK_BEFORE_PAREN_HINT);
        }
        if self.slice(s, s + 9) == "direction" {
            return Some("write `direction TB`, `BT`, `LR` or `RL`, alone on a line");
        }
        None
    }

    fn unclosed<T>(
        &mut self,
        code: &str,
        what: &str,
        open: (usize, usize),
        close: &str,
    ) -> Rule<T> {
        let line = self.line_of(open.0);
        self.b.error(
            code,
            format!(
                "Unclosed {what}: the one at line {line} has no closing `{close}`. Add `{close}` after it."
            ),
            open,
        );
        Err(Stop)
    }

    /// Skips to the next line after an error, and past its line break.
    fn recover(&mut self, from: From) {
        let role = macro_of(self.kind_at(from.pos));
        let mut boundary =
            matches!(role, Some(Macro::Boundary(_))) && self.frames.len() == from.frames;
        let paren_line = role.is_some() && self.zero_width_after(from.pos);
        while !ENDS.has(self.kind()) && self.kind() != kind::NEWLINE {
            if self.kind() == t::LBRACE {
                let r = self.cur();
                self.open_frame(-1, r);
                boundary = false;
            } else if self.kind() == t::RBRACE && !self.frames.is_empty() {
                self.frames.pop();
            }
            self.next();
        }
        // A boundary whose arguments ran into its `{`: it opens.
        if boundary {
            let s = self.start();
            let text = self.slice(from.start, s);
            if text
                .trim_end_matches(|c: char| is_space(c as u32))
                .ends_with('{')
            {
                self.open_frame(-1, (s, s));
                boundary = false;
            }
        }
        self.line_breaks();
        if paren_line && self.kind() == kind::ERROR && cu(self.src, self.start()) == u32::from(b'(')
        {
            while !ENDS.has(self.kind()) && self.kind() != kind::NEWLINE {
                self.next();
            }
            self.line_breaks();
        }
        // `Boundary(…)` that failed, then `{` on the next line: it opens.
        if boundary && self.kind() == t::LBRACE {
            let r = self.cur();
            self.open_frame(-1, r);
            self.next();
            self.line_breaks();
        }
    }

    /// Whether the significant token after token `j` is a zero-width error (a line break).
    fn zero_width_after(&self, j: usize) -> bool {
        for i in j + 1..self.tokens.len() {
            let k = self.tokens.kind[i];
            if SKIPPED.has(k) {
                continue;
            }
            let (s, e) = self.range(i);
            return k == kind::ERROR && s == e;
        }
        false
    }

    /// Runs one rule; on failure, skips to the next line. Whether it ran through.
    fn guarded(&mut self, rule: impl FnOnce(&mut Self) -> Rule) -> bool {
        let from = From {
            pos: self.pos,
            start: self.start(),
            frames: self.frames.len(),
        };
        match rule(self) {
            Ok(()) => true,
            Err(Stop) => {
                self.recover(from);
                false
            }
        }
    }

    // ---- grammar ------------------------------------------------------------------------------

    /// `header NEWLINE`.
    fn header(&mut self) -> Rule {
        // A header may start at a line break an empty `%%` comment leaves before it (#1697).
        while self.kind() == kind::NEWLINE {
            self.next();
        }
        let k = self.kind();
        if t::is_header(k) {
            self.c4_type = Some(self.text(self.pos));
            self.next();
            if !self.line_breaks() {
                return self.fail(LINE_BREAK, Some(ONE_LINE_HINT));
            }
            return Ok(());
        }
        self.fail(HEADER, None)
    }

    /// The statements after the header, to the end.
    fn body(&mut self) {
        if ENDS.has(self.kind()) && !self.b.has_errors() {
            self.unexpected(STATEMENT);
        }
        while !ENDS.has(self.kind()) {
            let start = self.start();
            let ok = self.guarded(|p| {
                let after = p.statement()?;
                p.separator(after)
            });
            if !ok {
                let s = self.start();
                self.failed.push((start, s));
            }
        }
        if self.kind() == kind::EOF && !self.b.has_errors() {
            self.unexpected(LINE_BREAK);
        }
    }

    /// After a statement: a line break, a `}` closing the boundary, the end, or (after an other
    /// statement) a diagram statement on the same line.
    fn separator(&mut self, after: After) -> Rule {
        let k = self.kind();
        if after == After::Opened || self.line_breaks() {
            return Ok(());
        }
        if ENDS.has(k) || (k == t::RBRACE && !self.frames.is_empty()) {
            return Ok(());
        }
        if after == After::Other && macro_of(k).is_some() {
            return Ok(());
        }
        let hint = if macro_of(k).is_some() || OTHER.has(k) {
            Some(ONE_LINE_HINT)
        } else {
            self.hint()
        };
        self.fail(LINE_BREAK, hint)
    }

    /// One statement; what may come after it.
    fn statement(&mut self) -> Rule<After> {
        let k = self.kind();
        if k == t::RBRACE && !self.frames.is_empty() {
            let count = self.frames.last().map_or(1, |f| f.count);
            if count == 0 {
                let r = self.cur();
                self.b.error(
                    "UNEXPECTED",
                    "Empty boundary: a boundary holds at least one element, relation or style."
                        .into(),
                    r,
                );
            }
            self.frames.pop();
            self.next();
            return Ok(After::Diagram);
        }
        if DIRECTIONS.has(k) {
            return self.direction();
        }
        if let Some(f) = self.frames.last_mut() {
            f.count += 1;
        }
        if OTHER.has(k) {
            if self.frames.last().is_some_and(|f| f.count == 1) {
                let r = self.cur();
                self.b.error(
                    "UNEXPECTED",
                    "A boundary starts with an element, a relation or a style; move this line below one."
                        .into(),
                    r,
                );
            }
            self.other()?;
            return Ok(After::Other);
        }
        if let Some(m) = macro_of(k) {
            return self.macro_(m);
        }
        if t::is_header(k) {
            return self.fail(
                STATEMENT,
                Some("the `C4…` header comes once, on the first line"),
            );
        }
        if k == t::LBRACE {
            let at = self.cur();
            self.unexpected(STATEMENT);
            self.open_frame(-1, at);
            self.next();
            return Ok(if self.line_breaks() {
                After::Opened
            } else {
                After::Diagram
            });
        }
        let hint = if k == t::RBRACE {
            Some("this `}` closes no boundary")
        } else {
            self.hint()
        };
        self.fail(STATEMENT, hint)
    }

    /// `direction TB|BT|RL|LR`: the fill order of the boundary whose braces hold it, else of
    /// the top level. It is no statement of the boundary (a boundary still needs an element, a
    /// relation or a style). A boundary that failed to parse takes none.
    fn direction(&mut self) -> Rule<After> {
        let k = self.kind();
        let dir = match k {
            t::DIRECTION_BT => "BT",
            t::DIRECTION_RL => "RL",
            t::DIRECTION_LR => "LR",
            _ => "TB",
        };
        let frame = self.frames.last().map(|f| f.current);
        if frame.is_none_or(|b| b >= 0) {
            self.b.direction(frame.unwrap_or(-1), dir);
        }
        self.next();
        Ok(After::Diagram)
    }

    /// `title`, `accDescription`, `accTitle:`, `accDescr:` or `accDescr { … }`.
    fn other(&mut self) -> Rule {
        let j = self.pos;
        let k = self.kind();
        if k == t::TITLE {
            let text: Vec<u16> = self.text(j).encode_utf16().collect();
            let rest = string(text.get(6..).unwrap_or(&[]));
            self.title = Some(js_trim(&rest).to_owned());
            self.next();
            return Ok(());
        }
        if k == t::ACC_DESCRIPTION {
            let text: Vec<u16> = self.text(j).encode_utf16().collect();
            self.acc_descr = acc_text(&string(text.get(15..).unwrap_or(&[])));
            self.next();
            return Ok(());
        }
        if k == t::ACC_DESCR_BLOCK_VALUE {
            let open = self.block_start(j);
            if self.raw_next(j) != t::ACC_DESCR_BLOCK_END {
                return self.unclosed("UNCLOSED_ACC_DESCR", "`accDescr {`", open, "}");
            }
            self.acc_descr = acc_text(js_trim(&self.text(j)));
            self.next();
            return Ok(());
        }
        self.next();
        let value = if k == t::ACC_TITLE {
            t::ACC_TITLE_VALUE
        } else {
            t::ACC_DESCR_VALUE
        };
        if self.kind() != value || self.raw_next(self.pos) == kind::EOF {
            return self.fail(&["the text of the line"], None);
        }
        let text = js_trim(&self.text(self.pos)).to_owned();
        if k == t::ACC_TITLE {
            self.acc_title = text;
        } else {
            self.acc_descr = acc_text(&text);
        }
        self.next();
        Ok(())
    }

    /// The range of the `accDescr {` before the block value at `j`.
    fn block_start(&self, j: usize) -> (usize, usize) {
        for i in (0..j).rev() {
            if self.tokens.kind[i] == t::ACC_DESCR_BLOCK_START {
                return self.range(i);
            }
        }
        self.range(j)
    }

    // ---- macros -------------------------------------------------------------------------------

    /// A macro statement: its arguments, then what it adds to the model.
    fn macro_(&mut self, m: Macro) -> Rule<After> {
        let (start, end) = self.cur();
        let name = self.slice(start, end);
        self.next();
        let args = self.args(&name)?;
        let at = (start, self.last_end());
        match m {
            Macro::Element(kind, table) => {
                let parent = self.current();
                if self.b.element(kind, table, &args, parent) {
                    self.made(true, at);
                }
                Ok(After::Diagram)
            }
            Macro::Boundary(mac) => {
                self.boundary(mac, &args, at, end - start)?;
                Ok(After::Opened)
            }
            Macro::Relation(kind, index) => {
                let args = if index {
                    args.get(1..).unwrap_or(&[])
                } else {
                    &args[..]
                };
                if self.b.relation(kind, args, at) {
                    self.made(false, at);
                }
                Ok(After::Diagram)
            }
            Macro::ElementStyle => {
                self.b.style_id();
                self.b.element_style(&args);
                Ok(After::Diagram)
            }
            Macro::RelStyle => {
                self.b.style_id();
                self.b.rel_style(&args);
                Ok(After::Diagram)
            }
            Macro::Layout => {
                self.b.style_id();
                self.b.layout(&args);
                Ok(After::Diagram)
            }
        }
    }

    /// The end of the last significant token read.
    fn last_end(&self) -> usize {
        for i in (0..self.pos).rev() {
            if !SKIPPED.has(self.tokens.kind[i]) {
                return self.range(i).1;
            }
        }
        0
    }

    /// `arguments`: `(`, at least one argument, `)`.
    fn args(&mut self, name: &str) -> Rule<Vec<Arg>> {
        let mut out = Vec::new();
        let open = self.cur();
        if self.kind() == t::ATTRIBUTE_EMPTY {
            let e = self.end();
            out.push(Arg {
                name: None,
                value: String::new(),
                range: (e - 1, e - 1),
                markdown: false,
            });
            self.next();
        } else if self.kind() == t::ARGS_OPEN {
            self.next();
        } else {
            let hint = self.hint().map_or_else(
                || format!("`{name}` takes its arguments in `( )`"),
                str::to_owned,
            );
            return self.fail(&["`(`"], Some(&hint));
        }
        loop {
            let k = self.kind();
            if k == t::ARGS_CLOSE {
                if out.is_empty() {
                    let hint = format!("`{name}()` needs at least an alias");
                    return self.fail(&["an argument"], Some(&hint));
                }
                self.next();
                return Ok(out);
            }
            if k == t::STR {
                let r = self.cur();
                let arg = Arg {
                    name: None,
                    value: js_trim(&self.text(self.pos)).to_owned(),
                    range: self.trimmed(r),
                    markdown: false,
                };
                // A `"` in an unquoted argument, which C4 text does not escape.
                if arg.value.contains('"') {
                    let line = self.line_of(arg.range.0);
                    self.b.warning(
                        "C4_QUOTE_IN_ARGUMENT",
                        format!("The argument at line {line} holds a `\"`, which does not escape a quote: a quoted text ends at the next `\"`. Write `'` or `#quot;` for a quote inside the text."),
                        arg.range,
                    );
                }
                out.push(arg);
                self.next();
            } else if k == t::ATTRIBUTE_EMPTY {
                let r = self.cur();
                out.push(Arg {
                    name: None,
                    value: String::new(),
                    range: self.trimmed(r),
                    markdown: false,
                });
                self.next();
            } else if k == t::QUOTE_OPEN {
                out.push(self.quoted()?);
            } else if k == t::KEY_START {
                out.push(self.named()?);
            } else if k == kind::NEWLINE || ENDS.has(k) {
                return self.unclosed("UNCLOSED_ARGUMENTS", &format!("`{name}(`"), open, ")");
            } else {
                let hint = self.hint();
                return self.fail(&["an argument", "`)`"], hint);
            }
        }
    }

    /// `"text"`: no escapes, line breaks included.
    fn quoted(&mut self) -> Rule<Arg> {
        let open = self.cur();
        let start = self.end() - 1;
        self.next();
        let mut value = String::new();
        if self.kind() == t::STR {
            value = js_trim(&self.text(self.pos)).to_owned();
            self.next();
        }
        if self.kind() != t::QUOTE_CLOSE {
            return self.unclosed("UNCLOSED_STRING", "string", open, "\"");
        }
        let end = self.end();
        self.next();
        Ok(Arg {
            name: None,
            markdown: is_markdown_string(&value),
            value,
            range: (start, end),
        })
    }

    /// `$name="value"`.
    fn named(&mut self) -> Rule<Arg> {
        let open = self.cur();
        let start = self.end() - 1;
        self.next();
        if self.kind() != t::STR_KEY {
            return self.fail(&["a name"], Some(NAMED_HINT));
        }
        let name = js_trim(&self.text(self.pos)).to_owned();
        self.next();
        if self.kind() != t::KEY_EQUALS {
            return self.fail(&["`=\"`"], Some(NAMED_HINT));
        }
        self.next();
        if self.kind() == t::VALUE_CLOSE {
            return self.fail(
                &["a value"],
                Some("a named argument takes a value that is not empty"),
            );
        }
        if self.kind() != t::STR_VALUE {
            return self.unclosed("UNCLOSED_STRING", "named argument", open, "\"");
        }
        let value = js_trim(&self.text(self.pos)).to_owned();
        self.next();
        if self.kind() != t::VALUE_CLOSE {
            return self.unclosed("UNCLOSED_STRING", "named argument", open, "\"");
        }
        let end = self.end();
        self.next();
        Ok(Arg {
            name: Some(name),
            markdown: is_markdown_string(&value),
            value,
            range: (start, end),
        })
    }

    /// The boundary statements are in now (`-1`: the top level).
    fn current(&self) -> i64 {
        self.frames.last().map_or(-1, |f| f.current)
    }

    /// A boundary's statement and its `{`: `{` NEWLINE, or NEWLINE `{` [NEWLINE].
    fn boundary(
        &mut self,
        mac: BoundaryMacro,
        args: &[Arg],
        at: (usize, usize),
        mac_len: usize,
    ) -> Rule {
        let parent = self.current();
        let (index, first) = self.b.boundary(mac, args, at.1, parent);
        if first {
            // A boundary's range runs to its `}`: its macro and arguments are reported.
            let end = args.last().map_or(at.0 + mac_len, |a| a.range.1);
            self.made(true, (at.0, end));
        }
        let index = index as i64;
        if self.kind() == t::LBRACE {
            let brace = self.cur();
            self.next();
            self.open_frame(index, brace);
            if !self.line_breaks() {
                return self.fail(
                    LINE_BREAK,
                    Some("a boundary's `{` ends its line; its statements go on the lines after it"),
                );
            }
            return Ok(());
        }
        if self.kind() == kind::NEWLINE && self.peek() == t::LBRACE {
            self.next();
            let brace = self.cur();
            self.next();
            self.open_frame(index, brace);
            self.line_breaks();
            return Ok(());
        }
        self.fail(
            &["`{`"],
            Some("a boundary's statements go between `{` and `}`"),
        )
    }

    /// The integrator's limits (#721): each cap once, at the first statement over it, counting
    /// only the statements that made an element, a boundary or a relation (one that names an
    /// alias again updates the one there is). Depth 0 is the top level; a statement between a
    /// boundary's braces sits one deeper than the boundary.
    fn check_limits(&mut self, limits: &naiad_core::limits::Limits) {
        use naiad_core::limits::{depth_breach, limit_breach};
        let (mut nodes, mut edges) = (0, 0);
        let mut deep = None;
        for m in std::mem::take(&mut self.made) {
            if m.node {
                if deep.is_none() && m.depth as f64 > limits.max_depth {
                    deep = Some((m.depth, m.range));
                }
                nodes += 1;
                let what = "elements and boundaries";
                if let Some(message) = limit_breach(nodes, limits.max_nodes, what) {
                    self.b.error("NODE_LIMIT", message, m.range);
                }
            } else {
                edges += 1;
                if let Some(message) = limit_breach(edges, limits.max_edges, "relations") {
                    self.b.error("EDGE_LIMIT", message, m.range);
                }
            }
        }
        if let Some((depth, range)) = deep {
            self.b
                .error("DEPTH_LIMIT", depth_breach(depth, limits.max_depth), range);
        }
    }

    fn made(&mut self, node: bool, range: (usize, usize)) {
        let depth = self.frames.last().map_or(0, |f| f.depth);
        self.made.push(Made { node, depth, range });
    }

    fn open_frame(&mut self, boundary: i64, open: (usize, usize)) {
        let depth = self.frames.last().map_or(0, |f| f.depth) + usize::from(boundary >= 0);
        let current = if boundary >= 0 {
            boundary
        } else {
            self.current()
        };
        self.frames.push(Frame {
            current,
            open,
            count: 0,
            depth,
        });
    }

    // ---- end of the text ----------------------------------------------------------------------

    fn end_checks(&mut self) {
        for k in (0..self.frames.len()).rev() {
            let open = self.frames[k].open;
            let line = self.line_of(open.0);
            self.b.error(
                "UNCLOSED_BLOCK",
                format!(
                    "Unclosed boundary: the `{{` at line {line} has no closing `}}`. Add `}}` on a line after its statements."
                ),
                open,
            );
        }
        self.frames.clear();
        // The words of the statements that failed: an alias among them may have been defined
        // there.
        let mut words = std::collections::HashSet::new();
        for &(s, e) in &self.failed {
            let text = self.slice(s, e);
            for w in text.split(|c: char| is_space(c as u32) || ",()\"{}$=".contains(c)) {
                words.insert(w.to_owned());
            }
        }
        self.b
            .finish(|alias| !alias.is_empty() && words.contains(alias));
    }
}
