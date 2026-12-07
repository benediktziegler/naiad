// Ported from @mermaid-js/diagram-block 13.0.0-beta.5, `src/parser/parser.ts`,
// `src/parser/messages.ts`, `src/parser/text.ts` and `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Block parser: recursive descent over the lexer's tokens, producing a [`BlockModel`] and
//! diagnostics. The grammar is v12's `block.jison`, ported rule for rule:
//!
//! ```text
//! start         = BLOCK statement+ EOF
//! statement     = nodeStatement | COLUMNS | SPACE_BLOCK | composite | classDef | class | style
//! nodeStatement = node SIZE? (link node)*
//! composite     = "block:" nodeStatement statement+ "end" | BLOCK statement+ "end"
//! node          = NODE_ID (NODE_DSTART STR NODE_DEND | BLOCK_ARROW_START STR DIR+ BLOCK_ARROW_END)?
//! link          = LINK | START_LINK LINK_LABEL STR LINK | START_LINK MD_STR LINK
//! ```
//!
//! Line breaks mean nothing, so statements need no separator. Nesting is an explicit stack of
//! open composites, not recursion. Unlike jison the parser does not stop at the first error:
//! it reports it, skips to the next statement that starts on a later line, and carries on. A
//! failed composite header still opens the composite, so its `end` closes it.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use.

use std::collections::HashMap;

use naiad_core::parser_kit::{
    KindSet, LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, cu, is_space,
    kind, source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::builder::{Into, Mention, ModelBuilder, limit_message};
use crate::lexer::{lex, rewrite};
use crate::model::BlockModel;
use crate::tokens::{self as t, shape_type};

/// Whether `src` is a block diagram, as v12's detector saw it (`/^\s*block(-beta)?/`,
/// case-sensitive, no word boundary).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("block")
}

/// What a parse may read: upstream's `ParseOptions`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParseOptions {
    /// The most blocks (`NODE_LIMIT`).
    pub max_nodes: f64,
    /// The most edges (`EDGE_LIMIT`).
    pub max_edges: f64,
    /// The deepest nesting of composites (`DEPTH_LIMIT`).
    pub max_depth: f64,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            max_nodes: 10_000.0,
            max_edges: 5_000.0,
            max_depth: 100.0,
        }
    }
}

impl ParseOptions {
    /// The options for a render's resource limits: upstream's plugin hands the parser the
    /// integrator's `maxNodes`, `maxEdges` and `maxDepth` (see [`naiad_core::limits`]).
    pub fn with_limits(limits: &naiad_core::limits::Limits) -> Self {
        Self {
            max_nodes: limits.max_nodes,
            max_edges: limits.max_edges,
            max_depth: limits.max_depth,
        }
    }
}

/// Comments, and the text jison matched without returning a token.
const SKIPPED: KindSet = KindSet::of(&[
    kind::COMMENT,
    kind::DIRECTIVE,
    kind::SPACE,
    t::STRING_START,
    t::STRING_END,
    t::MD_STRING_START,
    t::MD_STRING_END,
    t::ARROW_DIR_START,
    t::ACC_DESCR_MULTILINE,
    t::ACC_DESCR_MULTILINE_END,
]);

/// Where recovery may resume: a statement start, `end`, or the end of the text.
const RESUME: KindSet = KindSet::of(&[
    t::NODE_ID,
    t::COLUMNS,
    t::SPACE_BLOCK,
    t::ID_BLOCK,
    t::BLOCK,
    t::CLASS_DEF,
    t::CLASS,
    t::STYLE,
    t::END,
    t::EOF,
]);

/// What the lexer reads inside a shape, string, block arrow or edge label.
const INSIDE: KindSet = KindSet::of(&[
    kind::ERROR,
    kind::COMMENT,
    kind::DIRECTIVE,
    kind::SPACE,
    t::STR,
    t::MD_STR,
    t::DIR,
    t::STRING_START,
    t::STRING_END,
    t::MD_STRING_START,
    t::MD_STRING_END,
    t::ARROW_DIR_START,
    t::LINK_LABEL,
]);

// ---- messages ---------------------------------------------------------------------------

const HEADER: &[&str] = &["`block-beta` or `block`"];
const STATEMENT: &[&str] = &[
    "a block such as `a` or `a[\"text\"]`",
    "a composite `block:id … end`",
    "`columns` or `space`",
    "`classDef`, `class` or `style`",
];
const STATEMENT_OR_END: &[&str] = &[
    "a block such as `a` or `a[\"text\"]`",
    "a composite `block:id … end`",
    "`columns` or `space`",
    "`end`",
];
const BLOCK: &[&str] = &["a block such as `b` or `b[\"text\"]`"];
const LABEL: &[&str] = &["a quoted text such as `\"text\"`"];
const DIRECTION: &[&str] = &["a direction: `right`, `left`, `up`, `down`, `x` or `y`"];
const DIRECTION_OR_CLOSE: &[&str] = &[
    "a direction: `right`, `left`, `up`, `down`, `x` or `y`",
    "`)`",
];
const EDGE_LABEL: &[&str] = &["a quoted edge label, as in `a -- \"text\" --> b`"];
const EDGE_END: &[&str] = &["the rest of the edge, such as `-->`"];
const CLASS_NAME: &[&str] = &["a class name"];
const CLASS_STYLES: &[&str] = &["the class's styles"];
const STYLES: &[&str] = &["the styles"];
const IDS: &[&str] = &["block ids such as `a` or `a, b`"];
const COMPOSITE_ID: &[&str] = &["the composite's id, as in `block:id`"];

const END_OF_TEXT: &str = "the end of the text";
const END_WORD: &str = "`end`";

const HEADER_HINT: &str = "a block diagram starts with `block-beta` or `block`";
const SHAPE_HINT: &str = "a shape goes right after a block id, as in `a[\"text\"]`";
const SIZE_HINT: &str =
    "a span such as `:2` goes right after the first block of a statement or of a composite header";
const LINK_HINT: &str = "an edge goes between two blocks, as in `a --> b`";
const STRING_HINT: &str = "a quoted text goes inside a shape, as in `a[\"text\"]`";
const ACC_HINT: &str = "block diagrams have no `accTitle` or `accDescr`";
const RESERVED_HINT: &str = "this word is reserved and starts no statement";
const DEFAULT_HINT: &str = "block diagrams have no `DEFAULT` class: use another name";
const UNQUOTED_HINT: &str = "a label is written in quotes, as in `a[\"text\"]`";
const EMPTY_DIAGRAM_HINT: &str = "write at least one block in the diagram";
const EMPTY_COMPOSITE_HINT: &str =
    "a composite holds at least one statement: write at least one block in it";
const END_NONE_OPEN_HINT: &str = "an `end` closes a `block`, and none is open";

/// The closer an opener reads best with, for messages (any closer parses, as in v12).
fn closer_of(open: &str) -> &'static str {
    match open {
        "(" => ")",
        "((" => "))",
        "(((" => ")))",
        "([" => "])",
        "[[" => "]]",
        "[(" => ")]",
        "[/" => "/]",
        "[\\" => "\\]",
        "{" => "}",
        "{{" => "}}",
        ")" => "(",
        "))" => "((",
        "-)" => "(-",
        "(-" => "-)",
        _ => "]",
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

/// A token's text in a message: its first line, cut at 24 code units.
fn quoted(text: &str) -> String {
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

/// The hint for an unexpected token of kind `k` where a statement was due.
fn hint_for(k: u16) -> Option<&'static str> {
    match k {
        t::NODE_DSTART | t::BLOCK_ARROW_START => Some(SHAPE_HINT),
        t::SIZE => Some(SIZE_HINT),
        t::LINK | t::START_LINK | t::LINK_LABEL => Some(LINK_HINT),
        t::STR | t::MD_STR => Some(STRING_HINT),
        t::ACC_TITLE
        | t::ACC_TITLE_VALUE
        | t::ACC_DESCR
        | t::ACC_DESCR_VALUE
        | t::ACC_DESCR_MULTILINE_VALUE => Some(ACC_HINT),
        t::DEFAULT | t::LINK_STYLE | t::INTERPOLATE => Some(RESERVED_HINT),
        _ => None,
    }
}

/// `%`, `>`, `@` and `#` percent-encoded, and the characters XML 1.0 cannot hold.
fn esc(name: &str) -> String {
    let needs = |c: char| {
        matches!(
            c,
            '%' | '>'
                | '@'
                | '#'
                | '\u{0}'..='\u{8}'
                | '\u{b}'
                | '\u{c}'
                | '\u{e}'..='\u{1f}'
                | '\u{7f}'
                | '\u{fffe}'
                | '\u{ffff}'
        )
    };
    if !name.contains(needs) {
        return name.to_owned();
    }
    let mut out = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        if needs(c) {
            let n = c as u32;
            if n < 0x80 {
                out.push_str(&format!("%{n:02X}"));
            } else {
                out.push_str(&format!("%{n:04X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// JavaScript `parseInt(text, 10)` of a token's digits (or `-1`).
fn parse_int(text: &str) -> f64 {
    text.parse::<f64>().unwrap_or(f64::NAN)
}

/// Parses a block diagram. Never fails: problems are error diagnostics. Without `pre`, the
/// source is preprocessed here and the preprocessor's diagnostics come first.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    options: &ParseOptions,
) -> (BlockModel, Vec<Diagnostic>) {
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
    let mut p = BlockParser::new(&utf, pre, options);
    p.start();
    p.document();
    p.b.finish();
    p.b.diags.sort_by_key(|d| d.range.0);
    diagnostics.extend(p.b.diags.iter().map(|d| Diagnostic {
        code: d.code.clone(),
        message: d.message.clone(),
        severity: d.severity,
        range: utf.range(d.range.0, d.range.1),
    }));
    (p.b.model(), diagnostics)
}

/// Thrown inside the parser after a diagnostic is recorded; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

/// One open level: the top, or a composite's body.
struct Frame {
    /// The composite, if any (none at the top and for a failed header).
    block: Option<usize>,
    into: Into,
    statements: usize,
    opener: Option<(usize, usize)>,
}

/// A block mention as read: its id, and the shape or block arrow after it.
#[derive(Clone)]
struct Parts {
    name: String,
    range: (usize, usize),
    type_str: Option<String>,
    label: Option<String>,
    /// The label is a markdown string (#1401).
    markdown: bool,
    directions: Option<Vec<String>>,
}

/// A link as read.
struct Link {
    link: String,
    label: Option<String>,
    markdown: bool,
    range: (usize, usize),
}

/// A node statement as read.
struct Chain {
    first: Parts,
    span: Option<(f64, (usize, usize))>,
    links: Vec<(Link, Parts)>,
}

struct BlockParser<'a> {
    src: &'a [u16],
    view: SourceView,
    tokens: TokenStream,
    pos: usize,
    b: ModelBuilder,
    frames: Vec<Frame>,
    mentions: HashMap<String, usize>,
    max_depth: f64,
    depth_reported: bool,
    saw_eof: bool,
    lines: Option<LineIndex>,
    inside_from: Option<usize>,
}

impl<'a> BlockParser<'a> {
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
            b: ModelBuilder::new(options.max_nodes, options.max_edges),
            frames: vec![Frame {
                block: None,
                into: None,
                statements: 0,
                opener: None,
            }],
            mentions: HashMap::new(),
            max_depth: options.max_depth,
            depth_reported: false,
            saw_eof: false,
            lines: None,
            inside_from: None,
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

    fn range(&self, j: usize) -> (usize, usize) {
        (
            self.tokens.start.get(j).map_or(0, |&s| s as usize),
            self.tokens.end.get(j).map_or(0, |&s| s as usize),
        )
    }

    fn cur(&self) -> (usize, usize) {
        self.range(self.pos)
    }

    fn slice(&self, a: usize, b: usize) -> String {
        string(&self.src[a.min(self.src.len())..b.min(self.src.len())])
    }

    /// A token's text as v12's parser read it.
    fn raw(&self, j: usize) -> String {
        let (s, e) = self.range(j);
        rewrite(self.kind_at(j), string(&cook(self.src, s, e, &self.view)))
    }

    /// Whether token `j`'s source is exactly `text` (so offsets into it map 1:1).
    fn exact(&self, j: usize, text: &str) -> bool {
        let (s, e) = self.range(j);
        self.slice(s, e) == text
    }

    /// Where token `j` ends without the blanks, comments and directives at its end.
    fn tight_end(&self, j: usize) -> usize {
        let (start, end) = self.range(j);
        let mut e = end;
        while e > start {
            if is_space(cu(self.src, e - 1)) {
                e -= 1;
                continue;
            }
            let at = e - 1;
            let hole = self
                .view
                .holes
                .binary_search_by(|h| {
                    if at < h.start {
                        std::cmp::Ordering::Greater
                    } else if at >= h.end {
                        std::cmp::Ordering::Less
                    } else {
                        std::cmp::Ordering::Equal
                    }
                })
                .ok()
                .map(|i| self.view.holes[i]);
            match hole {
                Some(h) if h.kind != naiad_core::parser_kit::HoleKind::Drop => e = h.start,
                _ => break,
            }
        }
        e
    }

    fn line_of(&mut self, at: usize) -> usize {
        let src = self.src;
        self.lines
            .get_or_insert_with(|| LineIndex::new(src))
            .line(at)
            + 1
    }

    /// `prefix:key`, then `prefix:key@2`, `@3`, …: each mention's AST id, and its count.
    fn mention_id(&mut self, prefix: &str, key: &str) -> (String, usize) {
        let id = format!("{prefix}:{key}");
        let n = self.mentions.entry(id.clone()).or_insert(0);
        *n += 1;
        let n = *n;
        (if n == 1 { id } else { format!("{id}@{n}") }, n)
    }

    fn frame(&self) -> &Frame {
        self.frames.last().expect("the top frame is never popped")
    }

    fn frame_mut(&mut self) -> &mut Frame {
        self.frames
            .last_mut()
            .expect("the top frame is never popped")
    }

    // ---- errors and recovery ----------------------------------------------------------------

    fn error(&mut self, code: &str, message: String, range: (usize, usize)) {
        self.b.error(code, message, range);
    }

    fn unexpected(
        &mut self,
        range: (usize, usize),
        names: &[&str],
        found: &str,
        hint: Option<&str>,
    ) {
        let mut message = format!("Expected {}, got {found}.", format_expected(names));
        if let Some(hint) = hint {
            message.pop();
            message.push_str(&format!("; {hint}."));
        }
        self.error("UNEXPECTED", message, range);
    }

    /// How an error message names token `j`.
    fn found(&self, j: usize) -> String {
        let k = self.kind_at(j);
        if k == kind::EOF || k == t::EOF {
            return END_OF_TEXT.into();
        }
        let (s, e) = self.range(j);
        let text = self.slice(s, e);
        let trimmed = js_trim(&text);
        if trimmed.is_empty() {
            return if text.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
                "a line break".into()
            } else {
                "blanks".into()
            };
        }
        quoted(trimmed)
    }

    /// Reports what was found where `names` were expected, then stops the statement.
    #[cold]
    #[inline(never)]
    fn fail<T>(&mut self, names: &[&str], hint: Option<&str>) -> Rule<T> {
        if self.ended_inside(self.pos) {
            return self.ends_open(names);
        }
        let found = self.found(self.pos);
        self.unexpected(self.cur(), names, &found, hint);
        Err(Stop)
    }

    /// Whether the text ends inside a shape, string, block arrow or edge label from token `j`.
    fn ended_inside(&mut self, j: usize) -> bool {
        let from = *self.inside_from.get_or_insert_with(|| {
            let mut i = self.tokens.len() - 1;
            while i > 0 && INSIDE.has(self.tokens.kind[i - 1]) {
                i -= 1;
            }
            i
        });
        j >= from
    }

    /// The text ended inside a shape, a string, a block arrow, an edge label or a `classDef`,
    /// `class` or `style` line: report what was left open, else that `names` were expected at
    /// the end.
    #[cold]
    #[inline(never)]
    fn ends_open<T>(&mut self, names: &[&str]) -> Rule<T> {
        let mut closed = 0;
        let n = self.tokens.len();
        let mut j = n.saturating_sub(1);
        while j > 0 {
            j -= 1;
            let k = self.kind_at(j);
            if k == t::STRING_END || k == t::MD_STRING_END {
                closed += 1;
                continue;
            }
            if k == t::STRING_START || k == t::MD_STRING_START || k == t::LINK_LABEL {
                if closed > 0 {
                    closed -= 1;
                    continue;
                }
                return if k == t::MD_STRING_START {
                    self.unclosed("UNCLOSED_STRING", "string", "\"`", "`\"", j)
                } else {
                    self.unclosed("UNCLOSED_STRING", "string", "\"", "\"", j)
                };
            }
            if k == t::NODE_DSTART {
                let open = self.raw(j);
                return self.unclosed("UNCLOSED_SHAPE", "shape", &open, closer_of(&open), j);
            }
            if k == t::BLOCK_ARROW_START {
                return self.unclosed("UNCLOSED_SHAPE", "block arrow", "<[", "]>(…)", j);
            }
            if k == t::START_LINK {
                let at = self.range(j);
                let link = js_trim(&self.raw(j)).to_owned();
                let line = self.line_of(at.0);
                self.error(
                    "UNCLOSED_LABEL",
                    format!(
                        "Unfinished edge: the `{link}` at line {line} takes a quoted label and a closing link, as in `a -- \"text\" --> b`."
                    ),
                    at,
                );
                return Err(Stop);
            }
            if !INSIDE.has(k) {
                break;
            }
        }
        let at = (self.src.len(), self.src.len());
        self.unexpected(at, names, END_OF_TEXT, None);
        Err(Stop)
    }

    fn unclosed<T>(
        &mut self,
        code: &str,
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

    /// Skips to the next statement after an error: the first statement start, `end` or end of
    /// the text on a later line than the error.
    fn recover(&mut self, from: usize) {
        let line_end = self.src[from.min(self.src.len())..]
            .iter()
            .position(|&c| matches!(c, 10 | 13 | 0x2028 | 0x2029))
            .map_or(self.src.len(), |i| from + i);
        while self.kind() != kind::EOF {
            let k = self.kind();
            if k == t::EOF || (self.cur().0 > line_end && RESUME.has(k)) {
                return;
            }
            self.next();
        }
    }

    /// Runs one rule; on failure, skips to the next statement.
    fn guarded(&mut self, rule: impl FnOnce(&mut Self) -> Rule) {
        let from = self.cur().0;
        if rule(self).is_err() {
            let last = self.last_error();
            self.recover(from.max(last));
        }
    }

    /// Where the last error starts.
    fn last_error(&self) -> usize {
        self.b
            .diags
            .iter()
            .rev()
            .find(|d| d.severity == Severity::Error)
            .map_or(0, |d| d.range.0)
    }

    // ---- grammar ----------------------------------------------------------------------------

    /// `start`: the header. Without it the rest is still read.
    fn start(&mut self) {
        if self.kind() == t::BLOCK {
            self.next();
            return;
        }
        self.guarded(|p| p.fail(HEADER, Some(HEADER_HINT)));
    }

    /// `document`: statements to the end, `end` closing the innermost composite.
    fn document(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF {
                let has_errors = self.b.diags.iter().any(|d| d.severity == Severity::Error);
                if !self.saw_eof && !has_errors {
                    self.guarded(|p| p.ends_open(STATEMENT));
                }
                return;
            }
            if k == t::EOF {
                self.saw_eof = true;
                self.at_end();
                self.next();
                continue;
            }
            if k == t::END {
                self.close();
                continue;
            }
            self.frame_mut().statements += 1;
            self.guarded(Self::statement);
        }
    }

    /// The end of the text: every composite still open is missing its `end`.
    fn at_end(&mut self) {
        if self.frames.len() == 1 && self.frames[0].statements == 0 {
            self.guarded(|p| p.fail(STATEMENT, Some(EMPTY_DIAGRAM_HINT)));
        }
        while self.frames.len() > 1 {
            let f = self.frames.pop().expect("more than one frame");
            let opener = f.opener.unwrap_or_else(|| self.cur());
            let line = self.line_of(opener.0);
            self.error(
                "UNCLOSED_BLOCK",
                format!(
                    "Unclosed composite: the `block` at line {line} has no `end`. Add `end` after its last statement."
                ),
                opener,
            );
        }
    }

    /// `end`: closes the innermost composite.
    fn close(&mut self) {
        let j = self.next();
        let r = self.range(j);
        if self.frames.len() == 1 {
            self.unexpected(r, STATEMENT, END_WORD, Some(END_NONE_OPEN_HINT));
            return;
        }
        if self.frame().statements == 0 {
            self.unexpected(r, STATEMENT, END_WORD, Some(EMPTY_COMPOSITE_HINT));
        }
        self.frames.pop();
    }

    /// `statement`.
    fn statement(&mut self) -> Rule {
        match self.kind() {
            t::NODE_ID => self.node_statement(),
            t::COLUMNS => {
                self.columns_statement();
                Ok(())
            }
            t::SPACE_BLOCK => {
                self.space_statement();
                Ok(())
            }
            t::ID_BLOCK => self.composite(true),
            t::BLOCK => self.composite(false),
            t::CLASS_DEF => self.class_def(),
            t::CLASS => self.class_statement(),
            t::STYLE => self.style_statement(),
            k => {
                let names = if self.frames.len() > 1 {
                    STATEMENT_OR_END
                } else {
                    STATEMENT
                };
                self.fail(names, hint_for(k))
            }
        }
    }

    /// `nodeStatement`, built into the current level as far as it got.
    fn node_statement(&mut self) -> Rule {
        let into = self.frame().into;
        let (chain, failed) = self.chain();
        self.apply_chain(chain, into);
        if failed { Err(Stop) } else { Ok(()) }
    }

    /// `node [ SIZE ] { link node }`, at an id: the parts read, and whether it failed.
    fn chain(&mut self) -> (Chain, bool) {
        let first = self.node_id();
        let mut chain = Chain {
            first,
            span: None,
            links: Vec::new(),
        };
        let failed = self.chain_rest(&mut chain).is_err();
        (chain, failed)
    }

    fn chain_rest(&mut self, chain: &mut Chain) -> Rule {
        self.with_shape(&mut chain.first)?;
        if self.kind() == t::SIZE {
            let j = self.next();
            let range = self.range(j);
            chain.span = Some((parse_int(&self.raw(j)), range));
            chain.first.range.1 = range.1;
        }
        loop {
            if self.kind() != t::LINK && self.kind() != t::START_LINK {
                break;
            }
            let link = self.link()?;
            if self.kind() != t::NODE_ID {
                return self.fail(BLOCK, None);
            }
            let next = self.node_id();
            chain.links.push((link, next));
            let last = chain.links.len() - 1;
            let mut next = chain.links[last].1.clone();
            let r = self.with_shape(&mut next);
            chain.links[last].1 = next;
            r?;
        }
        Ok(())
    }

    /// The id of a `node`.
    fn node_id(&mut self) -> Parts {
        let j = self.next();
        Parts {
            name: self.raw(j),
            range: self.range(j),
            type_str: None,
            label: None,
            markdown: false,
            directions: None,
        }
    }

    /// `id` with the shape or block arrow after it, if any.
    fn with_shape(&mut self, parts: &mut Parts) -> Rule {
        let k = self.kind();
        if k == t::NODE_DSTART {
            let (type_str, (label, markdown), end) = self.shape()?;
            parts.type_str = Some(type_str);
            parts.label = Some(label);
            parts.markdown = markdown;
            parts.range.1 = end;
        } else if k == t::BLOCK_ARROW_START {
            let ((label, markdown), directions, end) = self.block_arrow()?;
            parts.type_str = Some("<[]>".into());
            parts.label = Some(label);
            parts.markdown = markdown;
            parts.directions = Some(directions);
            parts.range.1 = end;
        }
        Ok(())
    }

    /// A shape's or block arrow's label: a string, or a markdown string (#1401; v12's grammar
    /// took only a string), given without its wrapper and marked.
    fn label(&mut self) -> Rule<(String, bool)> {
        let k = self.kind();
        if k != t::STR && k != t::MD_STR {
            return self.fail(LABEL, Some(UNQUOTED_HINT));
        }
        let j = self.next();
        Ok((self.raw(j), k == t::MD_STR))
    }

    /// `NODE_DSTART (STR | MD_STR) NODE_DEND`.
    fn shape(&mut self) -> Rule<(String, (String, bool), usize)> {
        let j = self.next();
        let open = self.raw(j);
        let label = self.label()?;
        if self.kind() != t::NODE_DEND {
            let close = format!("`{}`", closer_of(&open));
            return self.fail(&[&close], None);
        }
        let close = self.next();
        Ok((open + &self.raw(close), label, self.range(close).1))
    }

    /// `BLOCK_ARROW_START (STR | MD_STR) DIR+ BLOCK_ARROW_END`.
    fn block_arrow(&mut self) -> Rule<((String, bool), Vec<String>, usize)> {
        self.next();
        let label = self.label()?;
        if self.kind() != t::DIR {
            return self.fail(DIRECTION, None);
        }
        let mut directions = Vec::new();
        loop {
            let j = self.next();
            directions.push(self.raw(j));
            if self.kind() != t::DIR {
                break;
            }
        }
        if self.kind() != t::BLOCK_ARROW_END {
            return self.fail(DIRECTION_OR_CLOSE, None);
        }
        let close = self.next();
        Ok((label, directions, self.tight_end(close)))
    }

    /// `link`: `LINK`, or `START_LINK LINK_LABEL STR LINK`, or `START_LINK MD_STR LINK` (#1401;
    /// v12's grammar took no markdown string, and its lexer returns no `LINK_LABEL` before one).
    fn link(&mut self) -> Rule<Link> {
        let j = self.next();
        let start = self.range(j).0;
        if self.kind_at(j) == t::LINK {
            return Ok(Link {
                link: self.raw(j),
                label: None,
                markdown: false,
                range: (start, self.tight_end(j)),
            });
        }
        let markdown = self.kind() == t::MD_STR;
        if !markdown {
            if self.kind() != t::LINK_LABEL {
                return self.fail(EDGE_LABEL, None);
            }
            self.next();
            if self.kind() != t::STR {
                return self.fail(EDGE_LABEL, None);
            }
        }
        let j = self.next();
        let label = self.raw(j);
        if self.kind() != t::LINK {
            return self.fail(EDGE_END, None);
        }
        let close = self.next();
        Ok(Link {
            link: self.raw(close),
            label: Some(label),
            markdown,
            range: (start, self.tight_end(close)),
        })
    }

    /// v12's chain result, fixed: every node is a block, every link an edge. A span after the
    /// first node only counts when no link follows.
    fn apply_chain(&mut self, chain: Chain, into: Into) {
        let Chain { first, span, links } = chain;
        let width = span.map(|(value, range)| self.b.span(value, range));
        let width = if links.is_empty() { width } else { None };
        self.mention(&first, into, width);
        self.links(&first, links, into);
    }

    /// The edges and later blocks of a chain after `first`.
    fn links(&mut self, first: &Parts, links: Vec<(Link, Parts)>, into: Into) {
        let mut prev = first.name.clone();
        for (link, next) in links {
            self.edge(&prev, &next.name, link);
            self.mention(&next, into, None);
            prev = next.name;
        }
    }

    fn as_mention(ast: String, parts: &Parts, span: Option<u32>) -> Mention {
        Mention {
            ast,
            id: parts.name.clone(),
            kind: shape_type(parts.type_str.as_deref()),
            label: parts.label.clone(),
            markdown: parts.markdown,
            span,
            directions: parts.directions.clone(),
        }
    }

    /// A block mention: the block it declares or merges into.
    fn mention(&mut self, parts: &Parts, into: Into, span: Option<u32>) {
        let (id, _) = self.mention_id("block", &esc(&parts.name));
        let m = Self::as_mention(id, parts, span);
        self.b.mention(m, into, parts.range);
    }

    /// An edge from `start` to `end`.
    fn edge(&mut self, start: &str, end: &str, link: Link) {
        let (id, n) = self.mention_id("edge", &format!("{}->{}", esc(start), esc(end)));
        self.b.edge(
            id,
            n,
            start,
            end,
            &link.link,
            link.label,
            link.markdown,
            link.range,
        );
    }

    /// `COLUMNS`: the level's column count, the last one winning.
    fn columns_statement(&mut self) {
        let j = self.next();
        let range = self.range(j);
        let written = parse_int(&self.raw(j));
        let block = self.frame().block;
        let top = self.frames.len() == 1;
        self.b.set_columns(written, range, block, top);
    }

    /// `SPACE_BLOCK`: `space` or `space:n`, n cells.
    fn space_statement(&mut self) {
        let j = self.next();
        let range = self.range(j);
        let written = parse_int(&self.raw(j));
        let id = self.b.next_id();
        let into = self.frame().into;
        self.b
            .space(format!("block:{id}"), id, written, into, range);
    }

    /// `"block:" nodeStatement statement+ "end"` or `BLOCK statement+ "end"`: opens the body.
    /// A header that fails still opens it, so its `end` closes it.
    fn composite(&mut self, with_id: bool) -> Rule {
        let parent_into = self.frame().into;
        let j = self.next();
        let opener = self.range(j);
        if !with_id {
            let id = self.b.next_id();
            let block = self
                .b
                .anonymous(format!("block:{id}"), id, parent_into, opener);
            self.open(Frame {
                block: Some(block),
                into: Some(block),
                statements: 0,
                opener: Some(opener),
            });
            return Ok(());
        }
        if self.kind() != t::NODE_ID {
            self.open(Frame {
                block: None,
                into: parent_into,
                statements: 1,
                opener: Some(opener),
            });
            return self.fail(COMPOSITE_ID, None);
        }
        let (chain, failed) = self.chain();
        self.header(chain, parent_into, opener);
        if failed { Err(Stop) } else { Ok(()) }
    }

    /// A composite's header: the composite is the header's first block. The rest of a chain
    /// stands at the level around it.
    fn header(&mut self, chain: Chain, parent_into: Into, opener: (usize, usize)) {
        let Chain { first, span, links } = chain;
        let is_new = !self.b.has(&first.name);
        let (ast, _) = self.mention_id("block", &esc(&first.name));
        let width = match span {
            Some((value, range)) if is_new => Some(self.b.span(value, range)),
            _ => None,
        };
        let width = if links.is_empty() { width } else { None };
        let mention = Self::as_mention(ast, &first, width);
        let block = self.b.composite(mention, parent_into, first.range);
        self.links(&first, links, parent_into);
        self.open(Frame {
            block: Some(block),
            into: Some(block),
            statements: 0,
            opener: Some(opener),
        });
    }

    fn open(&mut self, frame: Frame) {
        let opener = frame.opener;
        self.frames.push(frame);
        if (self.frames.len() - 1) as f64 > self.max_depth && !self.depth_reported {
            self.depth_reported = true;
            let message = limit_message("depth", self.max_depth);
            let at = opener.unwrap_or_else(|| self.cur());
            self.error("DEPTH_LIMIT", message, at);
        }
    }

    /// `text` trimmed, and where it starts in `text` (in code units).
    fn trimmed(text: &str) -> (&str, usize) {
        let value = js_trim(text);
        let at = if value.is_empty() {
            0
        } else {
            text[..text.find(value).unwrap_or(0)].encode_utf16().count()
        };
        (value, at)
    }

    /// The source range of `length` code units at `from` in token `j`'s text, else the token's.
    fn range_in(&self, j: usize, exact: bool, from: usize, length: usize) -> (usize, usize) {
        let r = self.range(j);
        if !exact {
            return r;
        }
        (r.0 + from, r.0 + from + length)
    }

    /// `classDef CLASSDEF_ID CLASSDEF_STYLEOPTS`: v12 `addStyleClass`.
    fn class_def(&mut self) -> Rule {
        self.next();
        if self.kind() == t::DEFAULT_CLASS_DEF_ID {
            return self.fail(CLASS_NAME, Some(DEFAULT_HINT));
        }
        if self.kind() != t::CLASS_DEF_ID {
            return self.fail(CLASS_NAME, None);
        }
        let id_tok = self.next();
        let id_text = self.raw(id_tok);
        let name = js_trim(&id_text).to_owned();
        if self.kind() != t::CLASS_DEF_STYLE_OPTS {
            return self.fail(CLASS_STYLES, None);
        }
        let css_tok = self.next();
        let css = js_trim(&self.raw(css_tok)).to_owned();
        let key = esc(&name);
        self.mention_id("classDef", &key);
        self.b.class_def(&name, &css);
        Ok(())
    }

    /// The ids of a `class` or `style` line (`a, b`), trimmed, with their ranges.
    fn targets(&self, j: usize) -> Vec<(String, (usize, usize))> {
        let text = self.raw(j);
        let exact = self.exact(j, &text);
        let mut out = Vec::new();
        let mut at = 0;
        for part in text.split(',') {
            let (name, from) = Self::trimmed(part);
            if !name.is_empty() {
                let len = name.encode_utf16().count();
                out.push((name.to_owned(), self.range_in(j, exact, at + from, len)));
            }
            at += part.encode_utf16().count() + 1;
        }
        out
    }

    /// `class CLASSENTITY_IDS STYLECLASS`: v12 `setCssClass`, on later ids too.
    fn class_statement(&mut self) -> Rule {
        self.next();
        if self.kind() != t::CLASS_ENTITY_IDS {
            return self.fail(IDS, None);
        }
        let ids_tok = self.next();
        if self.kind() != t::STYLE_CLASS {
            return self.fail(CLASS_NAME, None);
        }
        let name_tok = self.next();
        let class_name = js_trim(&self.raw(name_tok)).to_owned();
        let targets = self.targets(ids_tok);
        self.b.classes(&targets, &class_name);
        Ok(())
    }

    /// `style STYLE_ENTITY_IDS STYLE_DEFINITION_DATA`: applied after every statement.
    fn style_statement(&mut self) -> Rule {
        self.next();
        if self.kind() != t::STYLE_ENTITY_IDS {
            return self.fail(IDS, None);
        }
        let ids_tok = self.next();
        if self.kind() != t::STYLE_DEFINITION_DATA {
            return self.fail(STYLES, None);
        }
        let data_tok = self.next();
        let styles = js_trim(&self.raw(data_tok)).to_owned();
        let targets = self.targets(ids_tok);
        self.b.style(targets, styles);
        Ok(())
    }
}
