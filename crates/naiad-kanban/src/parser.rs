// Ported from @mermaid-js/diagram-kanban 13.0.0-alpha.1, `src/parser/parser.ts`,
// `src/parser/text.ts`, `src/parser/limits.ts` and `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Kanban parser: recursive descent over the lexer's tokens, producing a [`KanbanModel`] and
//! diagnostics. The grammar is v12's `kanban.jison`, ported rule for rule:
//!
//! ```text
//! start     = [ SPACELINE ( SPACELINE | NL )* ] KANBAN [ NL ] ( statement stop )+
//! stop      = ( NL | EOF | SPACELINE ) ( NL | EOF )*
//! statement = SPACELIST [ item | ICON | CLASS ] | SPACELINE | item | ICON | CLASS
//! item      = node [ SHAPE_DATA+ ]
//! node      = NODE_ID [ shape ] | shape ;   shape = NODE_DSTART NODE_DESCR NODE_DEND
//! ```
//!
//! v12's DB adds errors: an item indented less than the first, once another item follows it;
//! a decoration before any item; shape data that is not YAML, is empty, or names a `shape`
//! that is not a lower-case string. Unlike jison the parser does not stop at the first error:
//! it reports it, skips to the next line and carries on.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use.

use std::collections::HashMap;

use naiad_core::parser_kit::{
    AstIds, KindSet, LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, kind,
    source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, js_trim, preprocess};
use naiad_core::yaml::{YamlValue, parse_yaml_spans};
use naiad_core::{Diagnostic, Severity};

use crate::lexer::lex;
use crate::model::{Column, Item, KanbanModel, PriorityKind};
use crate::tokens as t;

/// A card or column indented less than the first column.
pub const KANBAN_ITEM_WITHOUT_COLUMN: &str = "KANBAN_ITEM_WITHOUT_COLUMN";
/// An `::icon(…)` or `:::class` line before any item.
pub const KANBAN_DECORATION_BEFORE_ITEM: &str = "KANBAN_DECORATION_BEFORE_ITEM";
/// `@{ … }` data that is empty or `null`.
pub const KANBAN_DATA_EMPTY: &str = "KANBAN_DATA_EMPTY";
/// A `shape` v12 refused: not a lower-case string, or one with `_`.
pub const KANBAN_SHAPE: &str = "KANBAN_SHAPE";

/// Whether `src` is a kanban board, as v12's detector saw it (`/^\s*kanban/`, case-sensitive).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("kanban")
}

/// What a parse may read: upstream's `ParseOptions`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParseOptions {
    /// The most items, columns and cards together (`NODE_LIMIT`).
    pub max_nodes: f64,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            max_nodes: 10_000.0,
        }
    }
}

impl ParseOptions {
    /// The options for a render's resource limits: upstream's plugin hands the parser the
    /// integrator's `maxNodes` (see [`naiad_core::limits`]).
    pub fn with_limits(limits: &naiad_core::limits::Limits) -> Self {
        Self {
            max_nodes: limits.max_nodes,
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
    t::SHAPE_DATA_END,
]);

/// The kinds jison names `SHAPE_DATA`.
const SHAPE_DATA: KindSet = KindSet::of(&[
    t::SHAPE_DATA_START,
    t::SHAPE_DATA,
    t::SHAPE_DATA_QUOTE,
    t::SHAPE_DATA_STR,
]);

const HEADER: &[&str] = &["`kanban`"];
const STATEMENT: &[&str] = &[
    "an item such as `todo` or `id[text]`",
    "a `::icon(…)` or `:::class` line",
];
const LINE_BREAK: &[&str] = &["a line break"];
const TEXT: &[&str] = &["the text of the item"];
const HEADER_HINT: &str = "a kanban board starts with `kanban`";
const ONE_HEADER: &str = "`kanban` starts the diagram and comes only once";
const BRACE_HINT: &str = "a `{` starts a shape only as `{{text}}`, and shape data as `@{ … }`";
const AT_HINT: &str = "an `@` starts shape data only as `@{ … }`";
const DECORATION_HINT: &str =
    "an `::icon(…)` or `:::class` goes on a line of its own, after its item";
const ONE_ITEM_HINT: &str = "each item goes on a line of its own";
const DATA_HINT: &str = "shape data goes right after an item, as in `id@{ ticket: T-1 }`";
const BARE_CLASS_HINT: &str = "a bare `:::` takes the line break after it";
const AFTER_BLANK_HINT: &str = "remove a blank or comment line above it: a line may not follow two of them in a row, or one right after `kanban`";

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

/// The words of a `:::` line (v12's classes).
pub(crate) fn class_words(text: &str) -> Vec<String> {
    text.split(class_blank)
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The text of the first line (`/^[^\n\r  ]*/`).
fn first_line(text: &str) -> &str {
    text.split(['\n', '\r', '\u{2028}', '\u{2029}'])
        .next()
        .unwrap_or("")
}

/// The first 24 code units of `s`.
fn cut24(s: &str) -> (String, bool) {
    let units: Vec<u16> = s.encode_utf16().collect();
    if units.len() > 24 {
        (string(&units[..24]), true)
    } else {
        (s.to_owned(), false)
    }
}

fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Parses a kanban board with the default options. Never fails: problems are error
/// diagnostics. Without `pre`, the source is preprocessed here and the preprocessor's
/// diagnostics come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (KanbanModel, Vec<Diagnostic>) {
    parse_with(src, pre, &ParseOptions::default())
}

/// [`parse`] with options.
pub fn parse_with(
    src: &str,
    pre: Option<&Preprocessed>,
    options: &ParseOptions,
) -> (KanbanModel, Vec<Diagnostic>) {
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
    let mut p = KanbanParser::new(src, &utf, pre, options);
    p.start();
    p.document();
    // A misplaced indent is reported when the item after it is read: keep source order.
    p.diags.sort_by_key(|d| d.range.0);
    diagnostics.extend(p.diags.iter().map(|d| Diagnostic {
        code: d.code.clone(),
        message: d.message.clone(),
        severity: d.severity,
        range: utf.range(d.range.0, d.range.1),
    }));
    let model = KanbanModel {
        items: std::mem::take(&mut p.items),
        columns: std::mem::take(&mut p.columns),
    };
    (model, diagnostics)
}

/// Thrown inside the parser after a diagnostic is recorded; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

/// A diagnostic in UTF-16 units.
struct Diag {
    code: String,
    message: String,
    severity: Severity,
    range: (usize, usize),
}

/// What an item statement read.
struct Parts {
    node_id: Option<String>,
    text: String,
    indent: usize,
    range: (usize, usize),
    data: Option<Data>,
    /// Whether a shape was written (its text, even empty, replaces a merged column's label).
    has_shape: bool,
    /// Whether the shape's text was written as a markdown string.
    markdown: bool,
}

/// Read shape data: the mapping and what `priority` was written as.
struct Data {
    value: Vec<(String, YamlValue)>,
    /// The source text of the `priority` value.
    priority_text: String,
}

/// What `parseYaml` reads for the data: the text and where.
struct YamlInput<'a> {
    /// The source itself when read in place, else the wrapped data.
    text: std::borrow::Cow<'a, str>,
    /// Byte range of `text` to read.
    range: (usize, usize),
    in_place: bool,
    placed: bool,
}

struct KanbanParser<'a> {
    src: &'a [u16],
    src_str: &'a str,
    utf: &'a Utf16,
    view: SourceView,
    tokens: TokenStream,
    open_run: Option<usize>,
    pos: usize,
    ids: AstIds,
    diags: Vec<Diag>,
    lines: Option<LineIndex>,
    items: Vec<Item>,
    columns: Vec<Column>,
    /// Items indented less than the first, not reported yet: v12 throws at the next item.
    shallow: Vec<(String, (usize, usize))>,
    /// Index into `columns` of each column id seen so far.
    columns_by_id: HashMap<String, usize>,
    /// Index into `columns` of the column cards go into.
    active_column: usize,
    /// How many item statements were parsed (columns, merged redefinitions and cards).
    node_count: usize,
    /// The first item's indent.
    base: usize,
    /// The item the next decoration applies to: the last item added.
    last: Option<usize>,
    after_blank: bool,
    line_ended: bool,
    header_seen: bool,
    max_nodes: f64,
}

impl<'a> KanbanParser<'a> {
    fn new(src_str: &'a str, utf: &'a Utf16, pre: &Preprocessed, options: &ParseOptions) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let view = source_view(src, body, &directives, SourceViewOptions::default());
        let (tokens, open_run) = lex(src, body, &view);
        let mut p = Self {
            src,
            src_str,
            utf,
            view,
            tokens,
            open_run,
            pos: 0,
            ids: AstIds::default(),
            diags: Vec::new(),
            lines: None,
            items: Vec::new(),
            columns: Vec::new(),
            shallow: Vec::new(),
            columns_by_id: HashMap::new(),
            active_column: 0,
            node_count: 0,
            base: 0,
            last: None,
            after_blank: false,
            line_ended: false,
            header_seen: false,
            max_nodes: options.max_nodes,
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

    fn slice(&self, a: usize, b: usize) -> String {
        string(&self.src[a.min(self.src.len())..b.min(self.src.len())])
    }

    /// A token's text as v12's parser read it: removed spans dropped, entities decoded, and
    /// shape data as jison's actions rewrote it.
    fn raw(&self, j: usize) -> String {
        let k = self.kind_at(j);
        if k == t::SHAPE_DATA_START {
            return String::new();
        }
        let start = self.start_of(j);
        let text = string(&cook(self.src, start, self.end_of(j), &self.view));
        if k != t::SHAPE_DATA_STR {
            return text;
        }
        // `<shapeDataStr>[^\"]+`'s action.
        let text = if Some(start) == self.open_run {
            text + "\n"
        } else {
            text
        };
        br_breaks(&text)
    }

    /// The index of the token of `k` next to `j` in direction `forward`, past comments and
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

    fn is_data(k: u16) -> bool {
        SHAPE_DATA.has(k)
    }

    // ---- errors and recovery ----------------------------------------------------------------

    fn line_of(&mut self, at: usize) -> usize {
        let src = self.src;
        self.lines
            .get_or_insert_with(|| LineIndex::new(src))
            .line(at)
            + 1
    }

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

    /// The token an error message names: the current one (the one after it, for an indent).
    fn named_token(&self) -> usize {
        let j = self.pos;
        if self.kind() == t::SPACE_LIST {
            let next = self.next_significant(j);
            let after = self.kind_at(next);
            if !Self::is_stop(after) && after != kind::EOF {
                return next;
            }
        }
        j
    }

    /// What the message names of token `j`: the decoration or data run it starts.
    fn named_range(&self, j: usize) -> (usize, usize) {
        let k = self.kind_at(j);
        if k == t::ICON || k == t::CLASS {
            return self.decoration_range(j);
        }
        if Self::is_data(k) {
            return (self.start_of(j), self.data_end(j));
        }
        self.range(j)
    }

    /// How an error message names token `j`.
    fn found(&self, j: usize) -> String {
        let k = self.kind_at(j);
        if k == kind::EOF || k == t::EOF || self.only_separators_from(j) {
            return "the end of the text".into();
        }
        if k == kind::NEWLINE {
            return "a line break".into();
        }
        let raw = if k == t::ICON || k == t::CLASS {
            let (s, e) = self.decoration_range(j);
            self.slice(s, e)
        } else if Self::is_data(k) {
            self.slice(self.start_of(j), self.data_end(j))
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
        let (cut, _) = cut24(first_line(text));
        if units(&cut) < units(text) {
            format!("`{cut}…`")
        } else {
            format!("`{text}`")
        }
    }

    /// The end of the shape data run from token `j`, past its closing `}`.
    fn data_end(&self, j: usize) -> usize {
        let mut end = self.end_of(j);
        for i in j..self.tokens.len() {
            let k = self.kind_at(i);
            if !Self::is_data(k)
                && k != t::SHAPE_DATA_END
                && k != kind::COMMENT
                && k != kind::DIRECTIVE
            {
                break;
            }
            end = self.end_of(i);
        }
        end
    }

    /// Reports what was found where `names` were expected; the range is what the message
    /// names.
    fn report(&mut self, names: &[&str], hint: Option<&str>) {
        let j = self.named_token();
        let at = self.named_range(j);
        let mut message = format!(
            "Expected {}, got {}.",
            format_expected(names),
            self.found(j)
        );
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

    /// The hint for an unexpected token of kind `k` where a statement or line break was due.
    fn hint_for(&self, k: u16) -> Option<&'static str> {
        if k == t::KANBAN {
            return Some(ONE_HEADER);
        }
        if Self::is_data(k) {
            return Some(DATA_HINT);
        }
        if k == kind::ERROR {
            let at = self.start_of(self.pos);
            return Some(if self.src.get(at) == Some(&(b'@' as u16)) {
                AT_HINT
            } else {
                BRACE_HINT
            });
        }
        None
    }

    // ---- grammar ----------------------------------------------------------------------------

    /// `start`: blank and comment lines, then `kanban` and an optional line break.
    fn start(&mut self) {
        if self.kind() == t::SPACE_LINE {
            self.next();
            while self.kind() == t::SPACE_LINE || self.kind() == kind::NEWLINE {
                self.next();
            }
        }
        if self.kind() == t::KANBAN {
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
            if !self.header_seen && k == t::KANBAN {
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
        let mut hint = self.hint_for(k);
        let after = self.after_indent();
        if after == t::ICON || after == t::CLASS {
            hint = Some(DECORATION_HINT);
        } else if Self::is_node_start(after) {
            hint = Some(ONE_ITEM_HINT);
        }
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

    /// The text ended inside an icon, a shape, a string or shape data: report what was left
    /// open.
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
                t::SHAPE_DATA_START => {
                    return self.unclosed("UNCLOSED_SHAPE_DATA", "shape data", "@{", "}", j);
                }
                t::NODE_DSTART => {
                    let open = self.raw(j);
                    let close = closer_of(&open);
                    return self.unclosed("UNCLOSED_SHAPE", "shape", &open, close, j);
                }
                t::ICON_END
                | t::STRING_END
                | t::MD_STRING_END
                | t::NODE_DEND
                | t::SHAPE_DATA_END => {
                    break;
                }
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
            let indent = units(&self.raw(j));
            let n = self.kind();
            if Self::is_node_start(n) {
                return self.item(indent);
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
            return self.item(0);
        }
        if k == t::ICON || k == t::CLASS {
            self.decoration();
            return Ok(());
        }
        self.bad_statement()
    }

    fn bad_statement(&mut self) -> Rule {
        let hint = self.hint_for(self.kind());
        self.fail(STATEMENT, hint)
    }

    /// `node [ shapeData ]`.
    fn item(&mut self, indent: usize) -> Rule {
        let first = self.pos;
        let mut node_id = None;
        if self.kind() == t::NODE_ID {
            let j = self.next();
            node_id = Some(self.raw(j));
        }
        let mut parts = Parts {
            text: node_id.clone().unwrap_or_default(),
            node_id,
            indent,
            range: self.range(first),
            data: None,
            has_shape: false,
            markdown: false,
        };
        // An item that fails inside its shape is still added, with the text read so far.
        let mut failed = false;
        if self.kind() == t::NODE_DSTART {
            failed = self.shape(&mut parts).is_err();
        }
        if !failed && Self::is_data(self.kind()) {
            failed = self.shape_data(&mut parts).is_err();
        }
        self.add_item(parts);
        if failed { Err(Stop) } else { Ok(()) }
    }

    /// `NODE_DSTART NODE_DESCR NODE_DEND`, into `parts` as far as it gets.
    fn shape(&mut self, parts: &mut Parts) -> Rule {
        let open = self.next();
        let opener = self.raw(open);
        parts.range.1 = self.end_of(open);
        if self.kind() != t::NODE_DESCR {
            if self.kind() == kind::EOF {
                return self.ends_open();
            }
            return self.fail(TEXT, None);
        }
        let text = self.next();
        parts.has_shape = true;
        parts.text = self.raw(text);
        parts.markdown = text > 0 && self.kind_at(text - 1) == t::MD_STRING_START;
        parts.range.1 = self.end_of(text);
        if self.kind() != t::NODE_DEND {
            let closer = format!("`{}`", closer_of(&opener));
            if parts.text.starts_with('}') {
                return self.swallowed(&closer, text);
            }
            if self.kind() == t::NODE_DESCR && self.raw(self.pos).starts_with('}') {
                return self.swallowed(&closer, self.pos);
            }
            if self.kind() == kind::EOF {
                return self.ends_open();
            }
            return self.fail(&[closer.as_str()], None);
        }
        let close = self.next();
        parts.range.1 = self.end_of(close);
        Ok(())
    }

    /// A `}` in a shape's text at token `from` took the rest of its line, and the text ran on
    /// past it: report the shape as not closed, over all the text read into it.
    fn swallowed(&mut self, closer: &str, from: usize) -> Rule {
        let mut last = from;
        let mut j = self.next_significant(from);
        while self.kind_at(j) == t::NODE_DESCR {
            last = j;
            j = self.next_significant(j);
        }
        let range = (self.start_of(from), self.end_of(last));
        let (a, b) = (self.line_of(range.0), self.line_of(range.1));
        let next = self.kind_at(self.next_significant(last));
        let reach = if b > a {
            if next == t::NODE_DEND {
                format!("the closer on line {b}, taking in the items before it")
            } else {
                "the end of the board, taking in every item after it".to_owned()
            }
        } else {
            "the end of its line".to_owned()
        };
        let text = self.slice(range.0, range.1);
        let (head, long) = cut24(first_line(&text));
        let shown = if long { format!("{head}…") } else { head };
        self.error(
            "UNEXPECTED",
            format!(
                "Expected {closer}, got `{shown}`: a `}}` in an item's text takes the rest of its line into the text, as in mermaid@12, so the shape is not closed and its text runs on to {reach}. Write the text in quotes, as `[\"a}}b\"]`, or close the shape before the `}}`."
            ),
            range,
        );
        Err(Stop)
    }

    /// `shapeData`: the `SHAPE_DATA` tokens joined, as v12's rule did, then read as YAML the
    /// way `addNode` did.
    fn shape_data(&mut self, parts: &mut Parts) -> Rule {
        let opener = self.range(self.pos);
        let mut text = String::new();
        let mut end = opener.1;
        let mut closed = false;
        while Self::is_data(self.kind()) {
            text.push_str(&self.raw(self.pos));
            end = self.end_of(self.pos);
            self.next();
            // The `}` jison returned no token for, if the block was closed.
            let close = self.beside(self.pos, false, t::SHAPE_DATA_END);
            closed = close.is_some();
            if let Some(c) = close {
                end = self.end_of(c);
            }
        }
        let range = (opener.0, end);
        parts.range.1 = end;
        if !closed {
            if self.kind() == kind::EOF {
                return self.ends_open();
            }
            return self.fail(&["`}`"], None);
        }
        parts.data = self.read_data(&text, range);
        Ok(())
    }

    /// v12 `addNode`'s YAML read of `text`, the data at `range`.
    fn read_data(&mut self, text: &str, range: (usize, usize)) -> Option<Data> {
        let input = self.yaml_input(text, range);
        let (result, pairs) = parse_yaml_spans(&input.text, input.range.0, input.range.1);
        let mut failed = false;
        for d in &result.diagnostics {
            let r = if input.in_place {
                (self.utf.unit(d.range.start), self.utf.unit(d.range.end))
            } else {
                range
            };
            if d.severity == Severity::Error {
                self.error("SHAPE_DATA", d.message.clone(), r);
                failed = true;
            } else {
                self.push(&d.code, d.message.clone(), Severity::Warning, r);
            }
        }
        if failed {
            return None;
        }
        let value = if input.placed {
            from_placeholders(result.value)
        } else {
            result.value
        };
        let YamlValue::Map(map) = value else {
            if value == YamlValue::Null {
                self.error(
                    KANBAN_DATA_EMPTY,
                    "The `@{ … }` data is empty or `null`. Write `key: value` pairs in it, such as `ticket: T-1`, or remove it.".into(),
                    range,
                );
            }
            // v12 ignored a scalar or a list.
            return None;
        };
        if !self.shape_ok(naiad_core::yaml::get(&map, "shape"), range) {
            return None;
        }
        let priority_text = match pairs.iter().find(|(k, _)| k == "priority") {
            Some((_, r)) if r.end > r.start => {
                let t = value_text(&input.text, r.start, r.end);
                if input.placed { entities_back(&t) } else { t }
            }
            _ => String::new(),
        };
        Some(Data {
            value: map,
            priority_text,
        })
    }

    /// What `parseYaml` reads for the data `text` at `range`: the source in place when the
    /// text is the source's, so diagnostic ranges are exact; else v12's wrapping of it
    /// (`{\n<data>\n}` on one line, `<data>\n` over several), with `#name;` entities as v12's
    /// placeholders.
    fn yaml_input(&self, text: &str, range: (usize, usize)) -> YamlInput<'a> {
        let inner = (range.0 + 2, range.1.saturating_sub(1).max(range.0 + 2));
        let multiline = text.contains(['\n', '\r']);
        if self.slice(inner.0, inner.1) == text && !text.contains('#') {
            let (a, b) = if multiline {
                inner
            } else {
                (range.0 + 1, range.1)
            };
            return YamlInput {
                text: std::borrow::Cow::Borrowed(self.src_str),
                range: (self.utf.byte(a), self.utf.byte(b)),
                in_place: true,
                placed: false,
            };
        }
        let placed = has_entity_code(&self.slice(range.0, range.1));
        let data = if placed {
            to_placeholders(text)
        } else {
            text.to_owned()
        };
        let wrapped = if multiline {
            data + "\n"
        } else {
            format!("{{\n{data}\n}}")
        };
        YamlInput {
            range: (0, wrapped.len()),
            text: std::borrow::Cow::Owned(wrapped),
            in_place: false,
            placed,
        }
    }

    /// v12's shape check: a set `shape` must be a lower-case string with no `_`.
    fn shape_ok(&mut self, shape: Option<&YamlValue>, range: (usize, usize)) -> bool {
        let Some(shape) = shape.filter(|s| s.truthy()) else {
            return true;
        };
        if let YamlValue::String(s) = shape
            && *s == s.to_lowercase()
            && !s.contains('_')
        {
            return true;
        }
        self.error(
            KANBAN_SHAPE,
            format!(
                "No such shape: {}. Shape names are lower case, with no `_`; a card's shape is ignored, so the `shape` key can be removed.",
                shape.to_js_string()
            ),
            range,
        );
        false
    }

    /// v12 `addNode`: the item's column, its data, and the misplaced-indent error.
    fn add_item(&mut self, parts: Parts) {
        let id = parts.node_id.clone().unwrap_or_else(|| parts.text.clone());
        let (indent, range) = (parts.indent, parts.range);
        let ast = self.ids.node(js_trim(&id));
        let first = self.node_count == 0;
        if first {
            self.base = indent;
        }
        // v12's `getSection` throws at any item after one indented less than the first.
        for (label, r) in std::mem::take(&mut self.shallow) {
            self.error(
                KANBAN_ITEM_WITHOUT_COLUMN,
                format!(
                    "Items without section detected, found section (\"{label}\"): it is indented less than the first column. Indent it as deep as the columns, or deeper for a card."
                ),
                r,
            );
        }
        self.node_count += 1;
        let count = self.node_count;
        if (count as f64) > self.max_nodes && (count - 1) as f64 <= self.max_nodes {
            let max = naiad_core::jsnum::to_string(self.max_nodes);
            self.error(
                "NODE_LIMIT",
                format!(
                    "The board has more than {max} items (columns and cards), the limit. The limit is set by the page or app that renders the diagram."
                ),
                range,
            );
        }
        let is_column = first || indent == self.base;
        // Redefining or reusing an existing column id updates it in place.
        if let Some(&existing) = is_column.then(|| self.columns_by_id.get(&id)).flatten() {
            self.merge_column(existing, parts);
            return;
        }
        let col_index = if is_column {
            self.columns.len()
        } else {
            self.active_column
        };
        let mut item = Item {
            ast,
            id: id.clone(),
            label: parts.text.clone(),
            markdown: parts.markdown,
            level: indent,
            is_column,
            column: col_index,
            classes: Vec::new(),
            icon: None,
            assigned: None,
            ticket: None,
            priority: None,
            priority_kind: None,
            parent_id: None,
        };
        if let Some(d) = parts.data {
            apply_data(&mut item, d);
        }
        if indent < self.base {
            self.shallow.push((item.label.clone(), range));
        }
        let index = self.items.len();
        self.items.push(item);
        self.last = Some(index);
        if is_column {
            self.columns_by_id.insert(id, col_index);
            self.columns.push(Column {
                item: index,
                cards: Vec::new(),
            });
            self.active_column = col_index;
            return;
        }
        if let Some(c) = self.columns.get_mut(col_index) {
            c.cards.push(index);
            let parent = self.items[c.item].id.clone();
            self.items[index].parent_id = Some(parent);
        }
    }

    /// Redefining or reusing an existing column id updates it in place: its text (when a shape
    /// is written) and its data, and it becomes the column cards go into.
    fn merge_column(&mut self, col_index: usize, parts: Parts) {
        let index = self.columns[col_index].item;
        if parts.has_shape {
            self.items[index].label = parts.text.clone();
            self.items[index].markdown = parts.markdown;
        }
        if let Some(d) = parts.data {
            apply_data(&mut self.items[index], d);
        }
        self.last = Some(index);
        self.active_column = col_index;
    }

    /// `ICON` or `CLASS`: v12 `decorateNode`, on the last item in source order.
    fn decoration(&mut self) {
        let icon = self.kind() == t::ICON;
        let j = self.next();
        let text = self.raw(j);
        let range = self.decoration_range(j);
        let Some(item) = self.last else {
            let what = if icon {
                "An `::icon(…)`"
            } else {
                "A `:::class`"
            };
            self.error(
                KANBAN_DECORATION_BEFORE_ITEM,
                format!(
                    "{what} line decorates the item before it, and there is none here. Write it on the line after its item."
                ),
                range,
            );
            return;
        };
        let item = &mut self.items[item];
        if icon {
            item.icon = Some(text);
        } else {
            item.classes = class_words(&text);
        }
    }
}

/// `addNode`'s reading of the data onto `item`.
fn apply_data(item: &mut Item, data: Data) {
    let get = |key: &str| naiad_core::yaml::get(&data.value, key).filter(|v| v.truthy());
    if let Some(v) = get("label") {
        item.label = v.to_js_string();
    }
    if let Some(v) = get("icon") {
        item.icon = Some(v.to_js_string());
    }
    if let Some(v) = get("assigned") {
        item.assigned = Some(v.to_js_string());
    }
    if let Some(v) = get("ticket") {
        item.ticket = Some(v.to_js_string());
    }
    let Some(p) = get("priority") else {
        return;
    };
    if let YamlValue::String(s) = p {
        item.priority = Some(s.clone());
        item.priority_kind = Some(PriorityKind::Text);
    } else {
        item.priority = Some(data.priority_text.clone());
        item.priority_kind = Some(PriorityKind::Other);
    }
}

/// Each `\n\s*` as `<br/>`.
fn br_breaks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\n' {
            out.push(c);
            continue;
        }
        out.push_str("<br/>");
        while chars.peek().is_some_and(|&c| is_space(c)) {
            chars.next();
        }
    }
    out
}

/// Whether `s` holds `#\w+;`.
fn has_entity_code(s: &str) -> bool {
    let b = s.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    for (i, &c) in b.iter().enumerate() {
        if c != b'#' {
            continue;
        }
        let mut j = i + 1;
        while j < b.len() && word(b[j]) {
            j += 1;
        }
        if j > i + 1 && b.get(j) == Some(&b';') {
            return true;
        }
    }
    false
}

/// `&(#?)(\w+);` as v12's placeholders: `ﬂ°°name¶ß` or `ﬂ°name¶ß`.
fn to_placeholders(text: &str) -> String {
    let b = text.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'&' {
            i += 1;
            continue;
        }
        let num = b.get(i + 1) == Some(&b'#');
        let from = i + 1 + usize::from(num);
        let mut j = from;
        while j < b.len() && word(b[j]) {
            j += 1;
        }
        if j > from && b.get(j) == Some(&b';') {
            out.push_str(&text[last..i]);
            out.push_str(if num { "ﬂ°°" } else { "ﬂ°" });
            out.push_str(&text[from..j]);
            out.push_str("¶ß");
            i = j + 1;
            last = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&text[last..]);
    out
}

/// `s` with v12's entity placeholders turned back into `&…;`.
fn entities_back(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    loop {
        let next = ["ﬂ°°", "ﬂ°", "¶ß"]
            .iter()
            .filter_map(|p| rest.find(p).map(|i| (i, *p)))
            .min_by_key(|&(i, p)| (i, std::cmp::Reverse(p.len())));
        let Some((i, p)) = next else {
            out.push_str(rest);
            return out;
        };
        out.push_str(&rest[..i]);
        out.push_str(match p {
            "ﬂ°°" => "&#",
            "ﬂ°" => "&",
            _ => ";",
        });
        rest = &rest[i + p.len()..];
    }
}

/// `value` with v12's entity placeholders in its strings and keys turned back into `&…;`.
fn from_placeholders(value: YamlValue) -> YamlValue {
    match value {
        YamlValue::String(s) => YamlValue::String(entities_back(&s)),
        YamlValue::Seq(items) => YamlValue::Seq(items.into_iter().map(from_placeholders).collect()),
        YamlValue::Map(m) => YamlValue::Map(
            m.into_iter()
                .map(|(k, v)| (entities_back(&k), from_placeholders(v)))
                .collect(),
        ),
        v => v,
    }
}

/// The YAML text `src[start, end)` of one value, standing on its own: lines after the first
/// lose the indent they share with it.
fn value_text(src: &str, start: usize, end: usize) -> String {
    let line_start = src[..start].rfind('\n').map_or(0, |i| i + 1);
    let column = units(&src[line_start..start]);
    let joined = " ".repeat(column) + &src[start..end];
    let lines: Vec<&str> = joined.split('\n').collect();
    let cut = lines
        .iter()
        .filter(|l| !js_trim(l).is_empty())
        .map(|l| l.chars().take_while(|&c| is_space(c)).count())
        .min()
        .unwrap_or(usize::MAX);
    lines
        .iter()
        .map(|l| l.chars().skip(cut).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_round_trip() {
        let p = to_placeholders("a &#35; b &amp; c &x");
        assert_eq!(p, "a ﬂ°°35¶ß b ﬂ°amp¶ß c &x");
        assert_eq!(entities_back(&p), "a &#35; b &amp; c &x");
        assert!(has_entity_code("x #35; y"));
        assert!(!has_entity_code("x # y;"));
    }

    #[test]
    fn value_text_dedents() {
        let src = "{\n  priority: [1,\n    2]\n}";
        let at = src.find('[').unwrap();
        // The first line keeps its column, then the common indent is cut.
        assert_eq!(value_text(src, at, src.len() - 2), "        [1,\n2]");
    }

    #[test]
    fn breaks_in_quoted_data() {
        assert_eq!(br_breaks("a\n   b\nc"), "a<br/>b<br/>c");
    }
}
