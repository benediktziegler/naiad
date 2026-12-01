// Ported from @mermaid-js/diagram-class 13.0.0-alpha.2, `src/parser/parser.ts`,
// `src/parser/base.ts`, `src/parser/tables.ts` and `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Class parser: recursive descent over the lexer's tokens, producing a [`ClassModel`] and
//! diagnostics. The rules are v12's `classDiagram.jison` grammar, ported one to one, and the
//! builder gets the calls v12's rule actions made, in the same order. Unlike jison it does not
//! stop at the first error: it reports it, skips to the next statement boundary and carries
//! on. A string or other lexer mode that runs to the end of the text is reported at its
//! opener, and lexing restarts on the line after it.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that upstream's
//! language services use.

use std::collections::HashMap;

use naiad_core::jsnum;
use naiad_core::limits::limit_breach;
use naiad_core::parser_kit::{
    AstIds, KindSet, LineIndex, TokenStream, Utf16, cu, is_line_end, is_space, kind,
    significant_tokens, skip_to,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::lexer::{Lexed, V12Text, lex, s as st, token_value, v12_text};
use crate::model::{BuildError, ClassBuilder, ClassModel, NewRelation, split_class_name};
use crate::tokens as t;

/// Whether `src` is a class diagram, as v12's detector saw it (`classDiagram-v2` too).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("classDiagram")
}

/// The deepest dotted namespace naiad reads when `maxDepth` is lower (a naiad-only cap).
const DOTTED_DEPTH: f64 = 1_000.0;

/// Parse options: the limits.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseOptions {
    /// The most relationships (`EDGE_LIMIT`).
    pub max_edges: f64,
    /// The most classes (`NODE_LIMIT`).
    pub max_nodes: f64,
    /// The deepest namespace nesting (`DEPTH_LIMIT`).
    pub max_depth: f64,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            max_edges: 5_000.0,
            max_nodes: 10_000.0,
            max_depth: 100.0,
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
        }
    }
}

/// Parses a class diagram. Never fails: problems are error diagnostics. Without `pre`, the
/// source is preprocessed here and the preprocessor's diagnostics come first.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    options: &ParseOptions,
) -> (ClassModel, Vec<Diagnostic>) {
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
    let mut p = ClassParser::new(&utf, pre, options);
    p.header();
    p.document();
    p.sync();
    let (mut model, errors) = std::mem::take(&mut p.db).model();
    model.title = pre
        .front_matter
        .as_ref()
        .and_then(|f| f.title.clone())
        .filter(|t| !t.is_empty());
    let mut diags = p.diags;
    diags.extend(
        errors
            .into_iter()
            .map(|e| Diag::error(e.code, e.message, e.range)),
    );
    if let Some(first) = model.callbacks.first() {
        diags.push(Diag::warning(
            "CALLBACK_IGNORED",
            "`callback` and `click … call` are ignored: install the interactions plugin to run callbacks.".into(),
            first.range,
        ));
    }
    // Callback ranges are UTF-16 units while parsing; callers get UTF-8 byte offsets.
    for cb in &mut model.callbacks {
        let r = utf.range(cb.range.0, cb.range.1);
        cb.range = (r.start, r.end);
    }
    diagnostics.extend(diags.into_iter().map(|d| Diagnostic {
        code: d.code,
        message: d.message,
        severity: d.severity,
        range: utf.range(d.start, d.end),
    }));
    (model, diagnostics)
}

struct Diag {
    code: String,
    message: String,
    severity: Severity,
    start: usize,
    end: usize,
}

impl Diag {
    fn error(code: &str, message: String, r: (usize, usize)) -> Self {
        Self {
            code: code.into(),
            message,
            severity: Severity::Error,
            start: r.0,
            end: r.1,
        }
    }

    fn warning(code: &str, message: String, r: (usize, usize)) -> Self {
        Self {
            severity: Severity::Warning,
            ..Self::error(code, message, r)
        }
    }
}

/// Recorded after a diagnostic; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

// ---- tables ------------------------------------------------------------------------------

const ALPHANUM: KindSet = KindSet::of(&[t::UNICODE_TEXT, t::NUM, t::ALPHA, t::MINUS]);
const NAME_START: &[u16] = &[t::ALPHA, t::NUM, t::MINUS, t::UNICODE_TEXT, t::BQUOTE_STR];
const NAME_PART: KindSet = KindSet::of(NAME_START);
const ALPHANUM_KINDS: &[u16] = &[t::ALPHA, t::NUM, t::MINUS, t::UNICODE_TEXT];
const LINE_KINDS: &[u16] = &[t::LINE, t::DOTTED_LINE];
const RELATION_START: &[u16] = &[
    t::AGGREGATION,
    t::EXTENSION,
    t::COMPOSITION,
    t::DEPENDENCY,
    t::LOLLIPOP,
    t::LINE,
    t::DOTTED_LINE,
];
const RELATION_START_SET: KindSet = KindSet::of(RELATION_START);
const STR: &[u16] = &[t::STR];
const SQE: &[u16] = &[t::SQE];
const AFTER_NS_NAME: &[u16] = &[t::SQS, t::STRUCT_START];
const STRUCT_START: &[u16] = &[t::STRUCT_START];
const BODY: &[u16] = &[t::MEMBER, t::STRUCT_STOP];
const ANNOTATION_END: &[u16] = &[t::ANNOTATION_END];
const STYLE_PART_KINDS: &[u16] = &[
    t::ALPHA,
    t::NUM,
    t::COLON,
    t::SPACE,
    t::BRKT,
    t::STYLE,
    t::PCT,
    t::LABEL,
];
const STYLE_PART: KindSet = KindSet::of(STYLE_PART_KINDS);
const ALPHA: &[u16] = &[t::ALPHA];
const CLICK_ACTION: &[u16] = &[t::CALLBACK_NAME, t::HREF];
const CLASS_DIAGRAM: &[u16] = &[t::CLASS_DIAGRAM];
const NEWLINE: &[u16] = &[kind::NEWLINE];
const SEPARATOR: &[u16] = &[kind::NEWLINE, t::EOF];
const NS_SEPARATOR: &[u16] = &[kind::NEWLINE, t::STRUCT_STOP];
const ACC_TITLE_VALUE: &[u16] = &[t::ACC_TITLE_VALUE];
const ACC_DESCR_VALUE: &[u16] = &[t::ACC_DESCR_VALUE];
const STATEMENT_KEYWORDS: &[u16] = &[
    t::CLASS,
    t::NAMESPACE,
    t::ANNOTATION_START,
    t::NOTE_FOR,
    t::NOTE,
    t::STYLE,
    t::CSS_CLASS,
    t::CLASS_DEF,
    t::CALLBACK,
    t::LINK,
    t::CLICK,
    t::DIRECTION_TB,
    t::DIRECTION_BT,
    t::DIRECTION_RL,
    t::DIRECTION_LR,
    t::ACC_TITLE,
    t::ACC_DESCR,
    t::ACC_DESCR_MULTILINE_VALUE,
];
const NS_ITEM_KINDS: &[u16] = &[t::CLASS, t::NOTE_FOR, t::NOTE, t::NAMESPACE];
const NS_BODY_KINDS: &[u16] = &[t::CLASS, t::NOTE_FOR, t::NOTE, t::NAMESPACE, t::STRUCT_STOP];
const NS_FIRST_KINDS: &[u16] = &[
    t::CLASS,
    t::NOTE_FOR,
    t::NOTE,
    t::NAMESPACE,
    t::STRUCT_STOP,
    kind::NEWLINE,
];
const MODE_KINDS: KindSet = KindSet::of(&[
    t::STR,
    t::GENERIC_TYPE,
    t::CALLBACK_NAME,
    t::CALLBACK_ARGS,
    t::ACC_DESCR_MULTILINE_VALUE,
]);
const BOUNDARY: KindSet = KindSet::of(&[kind::EOF, t::EOF, kind::NEWLINE]);
const NS_BOUNDARY: KindSet = KindSet::of(&[
    kind::EOF,
    t::EOF,
    kind::NEWLINE,
    t::STRUCT_STOP,
    t::EOF_IN_STRUCT,
]);
const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE]);

fn statement_kinds() -> Vec<u16> {
    let mut v = NAME_START.to_vec();
    v.extend_from_slice(STATEMENT_KEYWORDS);
    v.push(t::MEMBER);
    v
}

fn doc_kinds() -> Vec<u16> {
    let mut v = statement_kinds();
    v.push(t::EOF);
    v
}

fn relation_type(k: u16) -> Option<&'static str> {
    Some(match k {
        t::AGGREGATION => "aggregation",
        t::EXTENSION => "extension",
        t::COMPOSITION => "composition",
        t::DEPENDENCY => "dependency",
        t::LOLLIPOP => "lollipop",
        _ => return None,
    })
}

fn direction_of(k: u16) -> &'static str {
    match k {
        t::DIRECTION_BT => "BT",
        t::DIRECTION_RL => "RL",
        t::DIRECTION_LR => "LR",
        _ => "TB",
    }
}

/// Human names for what the parser expects.
#[derive(Clone, Copy)]
enum Table {
    Main,
    Namespace,
    Style,
}

fn group_of(table: Table, k: u16) -> Option<usize> {
    Some(match table {
        Table::Main => match k {
            t::CLASS_DIAGRAM => 0,
            t::ALPHA | t::NUM | t::MINUS | t::UNICODE_TEXT | t::BQUOTE_STR => 1,
            t::AGGREGATION
            | t::EXTENSION
            | t::COMPOSITION
            | t::DEPENDENCY
            | t::LOLLIPOP
            | t::LINE
            | t::DOTTED_LINE => 2,
            t::STR => 3,
            t::LABEL => 4,
            t::DOT => 5,
            t::GENERIC_TYPE => 6,
            t::SQS => 7,
            t::SQE => 8,
            t::STYLE_SEPARATOR => 9,
            t::STRUCT_START => 10,
            t::STRUCT_STOP => 11,
            t::MEMBER => 12,
            t::ANNOTATION_START => 13,
            t::ANNOTATION_END => 14,
            t::CALLBACK_NAME => 15,
            t::CALLBACK_ARGS => 16,
            t::HREF => 17,
            t::LINK_TARGET => 18,
            t::COMMA => 19,
            t::ACC_TITLE_VALUE | t::ACC_DESCR_VALUE => 20,
            t::CLASS
            | t::NAMESPACE
            | t::NOTE_FOR
            | t::NOTE
            | t::STYLE
            | t::CSS_CLASS
            | t::CLASS_DEF
            | t::CALLBACK
            | t::LINK
            | t::CLICK
            | t::DIRECTION_TB
            | t::DIRECTION_BT
            | t::DIRECTION_RL
            | t::DIRECTION_LR
            | t::ACC_TITLE
            | t::ACC_DESCR
            | t::ACC_DESCR_MULTILINE_VALUE => 21,
            kind::NEWLINE => 22,
            kind::EOF | t::EOF | t::EOF_IN_STRUCT => 23,
            _ => return None,
        },
        Table::Namespace => match k {
            t::CLASS => 0,
            t::NOTE | t::NOTE_FOR => 1,
            t::NAMESPACE => 2,
            t::STRUCT_STOP => 3,
            kind::NEWLINE => 4,
            _ => return None,
        },
        Table::Style => match k {
            t::ALPHA | t::NUM | t::COLON | t::SPACE | t::BRKT | t::STYLE | t::PCT | t::LABEL => 0,
            t::COMMA => 1,
            kind::NEWLINE => 2,
            _ => return None,
        },
    })
}

const MAIN_NAMES: [&str; 24] = [
    "`classDiagram`",
    "a class name",
    "a relationship such as `<|--` or `-->`",
    "a quoted string",
    "a member such as `: +name`",
    "`.`",
    "a generic type such as `~T~`",
    "a label such as `[\"text\"]`",
    "`]`",
    "`:::`",
    "`{`",
    "`}`",
    "a member line",
    "an annotation such as `<<interface>>`",
    "`>>`",
    "a callback such as `call fn()`",
    "callback arguments",
    "`href`",
    "a link target such as `_blank`",
    "`,`",
    "text",
    "a statement such as `class`, `namespace`, `note` or a relationship",
    "a line break",
    "the end of the text",
];
const NS_NAMES: [&str; 5] = [
    "a class such as `class A`",
    "a note",
    "a namespace",
    "`}`",
    "a line break",
];
const STYLE_NAMES: [&str; 3] = ["a style such as `fill:#f9f`", "`,`", "a line break"];

fn expected_names(table: Table, kinds: &[u16]) -> Vec<&'static str> {
    let mut hit: Vec<usize> = Vec::new();
    for &k in kinds {
        if let Some(g) = group_of(table, k)
            && !hit.contains(&g)
        {
            hit.push(g);
        }
    }
    hit.sort_unstable();
    let names: &[&str] = match table {
        Table::Main => &MAIN_NAMES,
        Table::Namespace => &NS_NAMES,
        Table::Style => &STYLE_NAMES,
    };
    hit.into_iter().take(5).map(|g| names[g]).collect()
}

fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).into(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

fn statement_hint(k: u16) -> Option<&'static str> {
    Some(match k {
        t::CLASS => {
            "write it as `class Name`, with an optional `[\"label\"]`, `:::style`, `<<annotation>>` or `{ members }`"
        }
        t::NAMESPACE => "write it as `namespace Name {` with classes and notes inside, then `}`",
        t::NOTE_FOR => "write it as `note for Class \"text\"`",
        t::NOTE => "write it as `note \"text\"`",
        t::ANNOTATION_START => "write it as `<<annotation>> Class`, e.g. `<<interface>> Shape`",
        t::STYLE => "write it as `style Class styles`, e.g. `style Shape fill:#f9f`",
        t::CSS_CLASS => "write it as `cssClass \"Class1,Class2\" name`",
        t::CLASS_DEF => "write it as `classDef name styles`, e.g. `classDef hot fill:#f96`",
        t::CALLBACK => "write it as `callback Class \"function\"`",
        t::LINK => "write it as `link Class \"url\"`",
        t::CLICK => {
            "write it as `click Class call fn()` or `click Class href \"url\"`, e.g. `click Shape href \"https://example.com\"`"
        }
        _ => return None,
    })
}

const NS_HINT: &str = "only classes, notes and namespaces go inside a namespace; put relationships and members after its `}`";

fn unclosed(k: u16) -> (&'static str, &'static str, &'static str) {
    match k {
        t::STR => ("string", "quote `\"`", "UNCLOSED_STRING"),
        t::GENERIC_TYPE => ("generic type", "`~`", "UNCLOSED_GENERIC"),
        t::CALLBACK_NAME => ("callback", "`(`", "UNCLOSED_CALLBACK"),
        t::CALLBACK_ARGS => ("callback arguments", "`)`", "UNCLOSED_CALLBACK_ARGS"),
        t::ACC_DESCR_MULTILINE_VALUE => ("accessible description", "`}`", "UNCLOSED_ACC_DESCR"),
        _ => ("text", "closer", "UNCLOSED"),
    }
}

/// `: text` → `text` (v12 `cleanupLabel`).
fn cleanup_label(label: &str) -> String {
    js_trim(label.strip_prefix(':').unwrap_or(label)).to_owned()
}

const STATEMENT_WORDS: [&str; 12] = [
    "class",
    "namespace",
    "note",
    "style",
    "classDef",
    "cssClass",
    "click",
    "link",
    "callback",
    "direction",
    "accTitle",
    "accDescr",
];

/// Whether a member line reads as a statement: a keyword, or a name then `--` or `..`.
fn looks_like_statement(line: &str) -> bool {
    let t = js_trim(line);
    let w = t.bytes().take_while(u8::is_ascii_alphabetic).count();
    if w > 0 && STATEMENT_WORDS.contains(&&t[..w]) {
        let next = t[w..].chars().next();
        if next.is_none_or(|c| naiad_core::preprocess::is_space(c) || c == ':' || c == '{') {
            return true;
        }
    }
    t.chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '`')
        && (t.contains("--") || t.contains(".."))
}

/// `n:<name>`.
fn node_id(name: &str) -> String {
    naiad_core::parser_kit::node_id(name)
}

/// A class name as read: as written, its id, and its UTF-16 range.
struct Name {
    raw: String,
    id: String,
    range: (usize, usize),
}

struct Frame {
    /// The qualified name (empty for a namespace without a name).
    id: String,
    real: bool,
    opener: (usize, usize),
    classes: Vec<String>,
    notes: Vec<String>,
    items: usize,
    need_separator: bool,
    leading_break: bool,
}

struct ClassParser<'a> {
    src: &'a [u16],
    v12: V12Text,
    lexed: Lexed,
    tokens: TokenStream,
    /// Index into `lexed` of each significant token.
    at: Vec<usize>,
    i: usize,
    db: ClassBuilder,
    ids: AstIds,
    diags: Vec<Diag>,
    interfaces: HashMap<String, usize>,
    lines: Option<LineIndex>,
    hint: Option<&'static str>,
    restart_from: i64,
    last_restart: i64,
    restarts: usize,
    frames: Vec<Frame>,
    need_separator: bool,
    statement_count: usize,
    ended: bool,
    /// `DEPTH_LIMIT` was reported for brace nesting.
    too_deep: bool,
    options: ParseOptions,
    statement_kinds: Vec<u16>,
    doc_kinds: Vec<u16>,
}

fn significant(lexed: &Lexed) -> (TokenStream, Vec<usize>) {
    let at = (0..lexed.tokens.len())
        .filter(|&j| !TRIVIA.has(lexed.tokens.kind[j]))
        .collect();
    (significant_tokens(lexed.tokens.clone(), TRIVIA), at)
}

impl<'a> ClassParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed, options: &ParseOptions) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let v12 = v12_text(src, body, &directives);
        let lexed = lex(src, &v12, 0, &[]);
        let (tokens, at) = significant(&lexed);
        Self {
            src,
            v12,
            lexed,
            tokens,
            at,
            i: 0,
            db: ClassBuilder::default(),
            ids: AstIds::default(),
            diags: Vec::new(),
            interfaces: HashMap::new(),
            lines: None,
            hint: None,
            restart_from: -1,
            last_restart: -1,
            restarts: 0,
            frames: Vec::new(),
            need_separator: false,
            statement_count: 0,
            ended: false,
            too_deep: false,
            options: options.clone(),
            statement_kinds: statement_kinds(),
            doc_kinds: doc_kinds(),
        }
    }

    // ---- tokens -------------------------------------------------------------------------

    fn kind_at(&self, j: usize) -> u16 {
        self.tokens.kind.get(j).copied().unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.i)
    }

    fn start(&self, j: usize) -> usize {
        self.tokens
            .start
            .get(j)
            .map_or(self.src.len(), |&s| s as usize)
    }

    fn end(&self, j: usize) -> usize {
        self.tokens
            .end
            .get(j)
            .map_or(self.src.len(), |&s| s as usize)
    }

    fn val(&self, j: usize) -> String {
        match self.at.get(j) {
            Some(&k) => token_value(self.src, &self.v12, &self.lexed, k),
            None => String::new(),
        }
    }

    fn ch(&self, i: usize) -> u32 {
        cu(self.src, i)
    }

    fn src_starts_with(&self, at: usize, word: &str) -> bool {
        let w: Vec<u16> = word.encode_utf16().collect();
        at + w.len() <= self.src.len() && self.src[at..at + w.len()] == w[..]
    }

    fn tok_start(&self, j: usize) -> usize {
        let s = self.start(j);
        let before = |c: u8| s > 0 && self.ch(s - 1) == u32::from(c);
        match self.kind_at(j) {
            t::STR if before(b'"') => s - 1,
            t::GENERIC_TYPE if before(b'~') => s - 1,
            t::BQUOTE_STR if before(b'`') => s - 1,
            t::CALLBACK_ARGS if before(b'(') => s - 1,
            t::CALLBACK_NAME => {
                let mut b = s;
                while b > 0 && is_space(self.ch(b - 1)) {
                    b -= 1;
                }
                if b >= 4 && self.src_starts_with(b - 4, "call") {
                    b - 4
                } else {
                    s
                }
            }
            t::ACC_DESCR_MULTILINE_VALUE => {
                let mut b = s;
                while b > 0 && is_space(self.ch(b - 1)) {
                    b -= 1;
                }
                if b == 0 || self.ch(b - 1) != u32::from(b'{') {
                    return s;
                }
                b -= 1;
                while b > 0 && is_space(self.ch(b - 1)) {
                    b -= 1;
                }
                if b >= 8 && self.src_starts_with(b - 8, "accDescr") {
                    b - 8
                } else {
                    s
                }
            }
            _ => s,
        }
    }

    fn tok_end(&self, j: usize) -> usize {
        let e = self.end(j);
        let at = |c: u8| self.ch(e) == u32::from(c) && e < self.src.len();
        match self.kind_at(j) {
            t::STR if at(b'"') => e + 1,
            t::GENERIC_TYPE if at(b'~') => e + 1,
            t::BQUOTE_STR if at(b'`') => e + 1,
            t::CALLBACK_ARGS if at(b')') => e + 1,
            t::ACC_DESCR_MULTILINE_VALUE if at(b'}') => e + 1,
            _ => e,
        }
    }

    fn range(&self, a: usize, b: usize) -> (usize, usize) {
        (self.tok_start(a), self.tok_end(b))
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

    fn text(&self, a: usize, b: usize) -> String {
        String::from_utf16_lossy(&self.src[a.min(self.src.len())..b.min(self.src.len())])
    }

    // ---- errors and recovery ------------------------------------------------------------

    fn sync(&mut self) {
        let errors: Vec<BuildError> = std::mem::take(&mut self.db.errors);
        for e in errors {
            self.diags.push(Diag::error(e.code, e.message, e.range));
        }
    }

    fn error(&mut self, code: &str, message: String, r: (usize, usize)) {
        self.diags.push(Diag::error(code, message, r));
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
        if k == kind::EOF || k == t::EOF || k == t::EOF_IN_STRUCT {
            return "the end of the text".into();
        }
        if k == kind::NEWLINE {
            return "a line break".into();
        }
        if k == kind::ERROR {
            return format!("the character `{}`", self.val(j));
        }
        let (a, b) = self.range(j, j);
        let raw = self.text(a, b);
        let text = js_trim(&raw);
        let units: Vec<u16> = text.encode_utf16().collect();
        if units.len() > 24 {
            format!("`{}…`", String::from_utf16_lossy(&units[..24]))
        } else {
            format!("`{text}`")
        }
    }

    fn line_break_after(&self, at: usize) -> usize {
        let mut e = at;
        while e < self.src.len() && !is_line_end(self.ch(e)) {
            e += 1;
        }
        e
    }

    fn restart_at(&mut self, at: usize) {
        if at as i64 > self.last_restart && at <= self.src.len() && self.restarts < 64 {
            self.restart_from = at as i64;
        }
    }

    /// A lexer-mode token at or just before the error that ran to the end of the text: the
    /// cause, reported at its opener.
    fn unclosed_mode(&mut self) -> bool {
        let i = self.i;
        let len = self.src.len();
        for j in (i.saturating_sub(2)..=i).rev() {
            if !MODE_KINDS.has(self.kind_at(j)) {
                continue;
            }
            let s = self.start(j);
            let e = self.end(j);
            if e < len || self.tok_end(j) != e {
                continue;
            }
            if s == e && self.tok_start(j) == s {
                continue;
            }
            let (what, closer, code) = unclosed(self.kind_at(j));
            let opener = (self.tok_start(j), s);
            let raw = self.text(opener.0, opener.1);
            let written = js_trim(&raw);
            let shown = if written.is_empty() {
                "text".to_owned()
            } else {
                format!("`{written}`")
            };
            let line = self.line_of(opener.0);
            let at = if opener.1 > opener.0 {
                opener
            } else {
                (s, (s + 1).min(len))
            };
            self.error(
                code,
                format!(
                    "Unclosed {what}: the {shown} at line {line} has no closing {closer}. Add {closer} to close it."
                ),
                at,
            );
            let after = self.line_break_after(s);
            self.restart_at(after);
            return true;
        }
        false
    }

    /// Records what was found where one of `want` was expected.
    fn report(&mut self, want: &[u16], hint: Option<&'static str>, table: Table) {
        if self.unclosed_mode() {
            return;
        }
        let k = self.kind();
        let at = self.range(self.i, self.i);
        let why = hint.or(self.hint);
        if k == kind::ERROR {
            let message = format!(
                "Unexpected character `{}`{}.",
                self.val(self.i),
                why.map(|h| format!("; {h}")).unwrap_or_default()
            );
            self.error("UNEXPECTED_CHARACTER", message, at);
            return;
        }
        let mut message = format!(
            "Expected {}, got {}.",
            format_expected(&expected_names(table, want)),
            self.found(self.i)
        );
        if let Some(why) = why {
            message.pop();
            message.push_str(&format!("; {why}."));
        }
        self.error("UNEXPECTED", message, at);
    }

    fn fail<T>(&mut self, want: &[u16], hint: Option<&'static str>, table: Table) -> Rule<T> {
        self.report(want, hint, table);
        Err(Stop)
    }

    fn fail_main<T>(&mut self, want: &[u16]) -> Rule<T> {
        self.fail(want, None, Table::Main)
    }

    /// Skips to the next statement boundary after an error, or lexes again from where an
    /// unclosed lexer mode asked.
    fn recover(&mut self) {
        let in_frame = !self.frames.is_empty();
        if let Some(frame) = self.frames.last_mut() {
            frame.need_separator = true;
            frame.items += 1;
        } else {
            self.need_separator = true;
            self.statement_count += 1;
        }
        if self.restart_from < 0 {
            self.i = skip_to(
                &self.tokens,
                self.i,
                if in_frame { NS_BOUNDARY } else { BOUNDARY },
            );
            return;
        }
        let from = self.restart_from as usize;
        self.restart_from = -1;
        self.last_restart = from as i64;
        self.restarts += 1;
        let mut stack = Vec::new();
        for _ in &self.frames {
            stack.push(st::NAMESPACE);
            stack.push(st::NAMESPACE_BODY);
        }
        self.lexed = lex(self.src, &self.v12, from, &stack);
        let (tokens, at) = significant(&self.lexed);
        self.tokens = tokens;
        self.at = at;
        self.i = 0;
    }

    // ---- token rules --------------------------------------------------------------------

    fn expect(&mut self, k: u16, want: &[u16]) -> Rule<usize> {
        if self.kind() != k {
            return self.fail_main(want);
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    /// jison `className`: names joined by `.` or written together, an optional `~T~` last.
    fn class_name(&mut self) -> Rule<Name> {
        let from = self.i;
        let mut raw = String::new();
        loop {
            let k = self.kind();
            if ALPHANUM.has(k) {
                raw.push_str(&self.val(self.i));
                self.i += 1;
                let n = self.kind();
                if n == t::DOT {
                    raw.push('.');
                    self.i += 1;
                    continue;
                }
                if n == t::GENERIC_TYPE {
                    raw.push_str(&format!("~{}~", self.val(self.i)));
                    self.i += 1;
                    break;
                }
                if NAME_PART.has(n) {
                    continue;
                }
                break;
            }
            if k == t::BQUOTE_STR {
                raw.push_str(&self.backtick_name());
                if self.kind() == t::GENERIC_TYPE {
                    raw.push_str(&format!("~{}~", self.val(self.i)));
                    self.i += 1;
                }
                break;
            }
            return self.fail_main(NAME_START);
        }
        let id = split_class_name(&raw).0;
        Ok(Name {
            raw,
            id,
            range: self.span(from),
        })
    }

    /// jison `namespaceName`: like [`Self::class_name`], without a generic type.
    fn namespace_name(&mut self) -> Rule<String> {
        let mut raw = String::new();
        loop {
            let k = self.kind();
            if ALPHANUM.has(k) {
                raw.push_str(&self.val(self.i));
                self.i += 1;
                let n = self.kind();
                if n == t::DOT {
                    raw.push('.');
                    self.i += 1;
                    continue;
                }
                if NAME_PART.has(n) {
                    continue;
                }
                break;
            }
            if k == t::BQUOTE_STR {
                raw.push_str(&self.backtick_name());
                break;
            }
            return self.fail_main(NAME_START);
        }
        Ok(raw)
    }

    /// A backtick-quoted name. Without its closing backtick it runs to the end of the text, with
    /// the line break v12 appended: kept so, with a warning.
    fn backtick_name(&mut self) -> String {
        let j = self.i;
        self.i += 1;
        let k = self.at.get(j).copied().unwrap_or(0);
        let e = self.lexed.text_end.get(k).copied().unwrap_or(0);
        let closed = self.ch(self.end(j)) == u32::from(b'`') && self.end(j) < self.src.len();
        if e <= self.v12.length as i64 || closed {
            return self.val(j);
        }
        let r = self.range(j, j);
        let line = self.line_of(r.0);
        self.diags.push(Diag::warning(
            "UNCLOSED_NAME",
            format!(
                "Unclosed name: the backtick at line {line} has no closing backtick, so the name runs to the end of the text. Add a backtick to close it."
            ),
            (r.0, (r.0 + 1).min(self.src.len())),
        ));
        let from = (self.v12.length as i64).max(self.lexed.text_start.get(k).copied().unwrap_or(0));
        let tail = String::from_utf16_lossy(&self.v12.text[from as usize..e as usize]);
        self.val(j) + &tail
    }

    /// jison `alphaNumToken`: one token.
    fn alpha_num_token(&mut self) -> Rule<String> {
        if !ALPHANUM.has(self.kind()) {
            return self.fail_main(ALPHANUM_KINDS);
        }
        self.i += 1;
        Ok(self.val(self.i - 1))
    }

    /// A `"…"` value (one Str token).
    fn str(&mut self) -> Rule<String> {
        let j = self.expect(t::STR, STR)?;
        Ok(self.val(j))
    }

    /// jison `classLabel`: `["text"]`.
    fn class_label(&mut self) -> Rule<String> {
        self.i += 1;
        let text = self.str()?;
        self.expect(t::SQE, SQE)?;
        Ok(text)
    }

    fn interface_id(&mut self, name: &str) -> String {
        let n = self.interfaces.entry(name.to_owned()).or_default();
        *n += 1;
        let id = format!("i:{}", &node_id(name)[2..]);
        if *n == 1 { id } else { format!("{id}@{n}") }
    }

    /// `addClass` for a mention: whether it made the class.
    fn add_class(&mut self, name: &Name) -> bool {
        let made = self.db.add_class(&name.raw, &node_id(&name.id));
        if made {
            self.check_nodes(name.range, self.db.class_count());
        }
        made
    }

    /// `maxNodes` for one new class; `count` is the class count once it was added.
    fn check_nodes(&mut self, r: (usize, usize), count: usize) {
        if let Some(message) = limit_breach(count, self.options.max_nodes, "classes") {
            self.error("NODE_LIMIT", message, r);
        }
    }

    /// jison `stylesOpt`: styles separated by `,`.
    fn styles_opt(&mut self) -> Rule<Vec<String>> {
        let mut out = Vec::new();
        loop {
            if !STYLE_PART.has(self.kind()) {
                return self.fail(STYLE_PART_KINDS, None, Table::Style);
            }
            let mut s = self.val(self.i);
            self.i += 1;
            while STYLE_PART.has(self.kind()) {
                s.push_str(&self.val(self.i));
                self.i += 1;
            }
            out.push(s);
            if self.kind() != t::COMMA {
                return Ok(out);
            }
            self.i += 1;
        }
    }

    /// `callback`, `link` and `click` statements.
    fn click_statement(&mut self) -> Rule {
        let from = self.i;
        let k = self.kind();
        self.i += 1;
        let name = self.class_name()?;
        let tooltip;
        if k == t::CALLBACK {
            let f = self.str()?;
            tooltip = self.tooltip();
            let r = self.span(from);
            self.db.set_click_event(&name.raw, &f, r, None);
        } else if k == t::LINK {
            let url = self.str()?;
            self.link(&name, &url);
            return Ok(());
        } else {
            let a = self.kind();
            if a == t::HREF {
                self.i += 1;
                let url = self.str()?;
                self.link(&name, &url);
                return Ok(());
            }
            if a != t::CALLBACK_NAME {
                return self.fail_main(CLICK_ACTION);
            }
            let f = self.val(self.i);
            self.i += 1;
            let args = (self.kind() == t::CALLBACK_ARGS).then(|| {
                self.i += 1;
                self.val(self.i - 1)
            });
            tooltip = self.tooltip();
            let r = self.span(from);
            self.db.set_click_event(&name.raw, &f, r, args.as_deref());
        }
        if let Some(tip) = tooltip {
            self.db.set_tooltip(&name.raw, &tip);
        }
        Ok(())
    }

    fn tooltip(&mut self) -> Option<String> {
        (self.kind() == t::STR).then(|| {
            self.i += 1;
            self.val(self.i - 1)
        })
    }

    /// After a link's URL: `[ "tooltip" ] [ target ]`.
    fn link(&mut self, name: &Name, url: &str) {
        let tooltip = self.tooltip();
        let target = (self.kind() == t::LINK_TARGET).then(|| {
            self.i += 1;
            self.val(self.i - 1)
        });
        self.db.set_link(&name.raw, url, target.as_deref());
        if let Some(tip) = tooltip {
            self.db.set_tooltip(&name.raw, &tip);
        }
    }

    // ---- statements ---------------------------------------------------------------------

    /// A statement led by a class name: a relationship, `A : member`, or a bare name.
    fn name_statement(&mut self) -> Rule {
        let first = self.class_name()?;
        let k = self.kind();
        if k == t::STR || RELATION_START_SET.has(k) {
            return self.relation_statement(first);
        }
        if k == t::LABEL {
            let j = self.i;
            self.i += 1;
            let text = cleanup_label(&self.val(j));
            let text_range = self.range(j, j);
            let had = self.db.has(&first.id);
            self.db
                .add_member(&first.raw, &text, text_range, &node_id(&first.id));
            self.sync();
            if !had {
                self.check_nodes(first.range, self.db.class_count());
            }
        }
        Ok(())
    }

    /// jison `relationStatement [LABEL]`, after its first class name.
    fn relation_statement(&mut self, first: Name) -> Rule {
        let from_start = first.range.0;
        let start_label = (self.kind() == t::STR).then(|| {
            self.i += 1;
            self.val(self.i - 1)
        });
        let (start_type, line, end_type) = self.relation()?;
        let end_label = (self.kind() == t::STR).then(|| {
            self.i += 1;
            self.val(self.i - 1)
        });
        let second = self.class_name()?;
        let label = (self.kind() == t::LABEL).then(|| {
            self.i += 1;
            cleanup_label(&self.val(self.i - 1))
        });
        let ast = self.ids.edge(&first.id, &second.id);
        let had = (self.db.has(&first.id), self.db.has(&second.id));
        let start_interface = start_type == "lollipop" && end_type == "none";
        let end_interface = end_type == "lollipop" && start_type == "none";
        let from_ast = if start_interface {
            self.interface_id(&first.id)
        } else {
            node_id(&first.id)
        };
        let to_ast = if end_interface {
            self.interface_id(&second.id)
        } else {
            node_id(&second.id)
        };
        self.db.add_relation(NewRelation {
            from: first.raw.clone(),
            to: second.raw.clone(),
            from_ast,
            to_ast,
            ast,
            start_type,
            end_type,
            line,
            start_label,
            end_label,
            label,
        });
        // Each new class with the count it had when it was added: when the relation made both
        // ends, the first is checked at one less. `A --> A` makes one class.
        let made_first = !had.0 && self.db.has(&first.id);
        let made_second = first.id != second.id && !had.1 && self.db.has(&second.id);
        if made_first {
            let count = self.db.class_count() - usize::from(made_second);
            self.check_nodes(first.range, count);
        }
        if made_second {
            self.check_nodes(second.range, self.db.class_count());
        }
        let count = self.db.relation_count();
        if let Some(message) = limit_breach(count, self.options.max_edges, "relationships") {
            let end = self.span(self.i.saturating_sub(1)).1;
            self.error("EDGE_LIMIT", message, (from_start, end));
        }
        Ok(())
    }

    /// jison `relation`: `[relationType] lineType [relationType]`.
    fn relation(&mut self) -> Rule<(&'static str, &'static str, &'static str)> {
        let mut k = self.kind();
        let mut start_type = "none";
        if let Some(first) = relation_type(k) {
            start_type = first;
            self.i += 1;
            k = self.kind();
        }
        if k != t::LINE && k != t::DOTTED_LINE {
            return self.fail_main(if start_type == "none" {
                RELATION_START
            } else {
                LINE_KINDS
            });
        }
        self.i += 1;
        let line = if k == t::LINE { "solid" } else { "dotted" };
        let end = relation_type(self.kind());
        if end.is_some() {
            self.i += 1;
        }
        Ok((start_type, line, end.unwrap_or("none")))
    }

    /// jison `classStatement`. Returns the class name as written.
    fn class_statement(&mut self) -> Rule<String> {
        let from = self.i;
        self.i += 1;
        let name = self.class_name()?;
        // The class is made before its label is read, so a bad label still leaves it.
        self.add_class(&name);
        let label = if self.kind() == t::SQS {
            Some(self.class_label()?)
        } else {
            None
        };
        if let Some(l) = &label {
            self.db.set_class_label(&name.raw, l);
        }
        let k = self.kind();
        if k == t::STYLE_SEPARATOR {
            self.i += 1;
            let cls = self.alpha_num_token()?;
            self.db.set_css_class(&name.raw, &cls);
            if self.kind() == t::STRUCT_START {
                self.body(&name, true)?;
            }
        } else if k == t::STRUCT_START {
            self.body(&name, false)?;
        } else if k == t::ANNOTATION_START {
            self.i += 1;
            let annotation = self.alpha_num_token()?;
            self.expect(t::ANNOTATION_END, ANNOTATION_END)?;
            let r = self.span(from);
            self.db.add_annotation(&name.raw, &annotation, r);
            self.sync();
            if self.kind() == t::STRUCT_START {
                self.body(&name, false)?;
            }
        }
        Ok(name.raw)
    }

    /// `{ MEMBER* }` (members must be non-empty after `:::name`).
    fn body(&mut self, name: &Name, need_members: bool) -> Rule {
        let open = self.i;
        self.i += 1;
        let mut lines = Vec::new();
        let mut errors = 0;
        loop {
            let k = self.kind();
            if k == t::MEMBER {
                lines.push(self.i);
                self.i += 1;
                continue;
            }
            if k == t::STRUCT_STOP {
                if need_members && lines.is_empty() && errors == 0 {
                    self.report(
                        &[t::MEMBER],
                        Some("a class with `:::style` and a body needs at least one member, or no braces"),
                        Table::Main,
                    );
                }
                self.i += 1;
                break;
            }
            let ends = k == t::EOF_IN_STRUCT || k == kind::EOF || k == t::EOF;
            if (ends || k == t::OPEN_IN_STRUCT) && self.body_runs_on(name, open, &lines) {
                return Err(Stop);
            }
            if ends {
                let r = self.range(open, open);
                let line = self.line_of(r.0);
                self.error(
                    "UNCLOSED_BODY",
                    format!(
                        "Unclosed class body: the `{{` of class `{}` at line {line} has no closing `}}`. Add `}}` to close it.",
                        name.id
                    ),
                    r,
                );
                self.add_members(name, &lines);
                self.ended = true;
                return Err(Stop);
            }
            self.report(
                BODY,
                Some("a class body holds one member per line; close it with `}`"),
                Table::Main,
            );
            errors += 1;
            self.i += 1;
        }
        self.add_members(name, &lines);
        Ok(())
    }

    /// A body that fails was most likely left unclosed when a member line reads as a statement:
    /// report the unclosed `{`, keep the members before that line, and lex again from it.
    fn body_runs_on(&mut self, name: &Name, open: usize, lines: &[usize]) -> bool {
        let Some(q) = lines
            .iter()
            .position(|&j| looks_like_statement(&self.val(j)))
        else {
            return false;
        };
        let j = lines[q];
        let r = self.range(open, open);
        let at = self.trimmed(self.range(j, j), 0);
        let (l1, l2) = (self.line_of(r.0), self.line_of(at.0));
        self.error(
            "UNCLOSED_BODY",
            format!(
                "Unclosed class body: the `{{` of class `{}` at line {l1} has no closing `}}`. Add `}}` before line {l2}.",
                name.id
            ),
            r,
        );
        self.add_members(name, &lines[..q]);
        let mut from = self.start(j);
        while from > 0 && !is_line_end(self.ch(from - 1)) {
            from -= 1;
        }
        while from > 0 && is_line_end(self.ch(from - 1)) {
            from -= 1;
        }
        self.restart_at(from);
        true
    }

    /// `r` without the blanks at its ends; with `skip`, also without its first characters.
    fn trimmed(&self, r: (usize, usize), skip: usize) -> (usize, usize) {
        let mut s = (r.0 + skip).min(r.1);
        let mut e = r.1;
        while s < e && is_space(self.ch(s)) {
            s += 1;
        }
        while e > s && is_space(self.ch(e - 1)) {
            e -= 1;
        }
        (s, e)
    }

    /// v12 `addMembers`: each member line in order.
    fn add_members(&mut self, name: &Name, lines: &[usize]) {
        for &j in lines {
            let text = self.val(j);
            let r = self.trimmed(self.range(j, j), 0);
            self.db.add_member(&name.raw, &text, r, &node_id(&name.id));
            self.sync();
        }
    }

    /// `<<annotation>> Class`.
    fn annotation_statement(&mut self) -> Rule {
        self.i += 1;
        let annotation = self.alpha_num_token()?;
        self.expect(t::ANNOTATION_END, ANNOTATION_END)?;
        let name = self.class_name()?;
        self.db.add_annotation(&name.raw, &annotation, name.range);
        self.sync();
        Ok(())
    }

    /// `note for Class "text"` / `note "text"`. Returns the note id.
    fn note_statement(&mut self) -> Rule<String> {
        let for_class = self.kind() == t::NOTE_FOR;
        self.i += 1;
        let raw = if for_class {
            Some(self.class_name()?.raw)
        } else {
            None
        };
        let text = self.str()?;
        let ast = self.ids.statement("note");
        Ok(self.db.add_note(&text, &ast, raw))
    }

    /// One statement at the top level (jison `statement`).
    fn statement(&mut self) -> Rule {
        let k = self.kind();
        self.hint = statement_hint(k);
        match k {
            t::CLASS => self.class_statement().map(|_| ()),
            t::NAMESPACE => self.namespace_header(),
            t::ANNOTATION_START => self.annotation_statement(),
            t::NOTE_FOR | t::NOTE => self.note_statement().map(|_| ()),
            t::MEMBER => {
                // jison `memberStatement: MEMBER`, which v12 ignores.
                self.i += 1;
                Ok(())
            }
            t::CALLBACK | t::LINK | t::CLICK => self.click_statement(),
            t::STYLE => {
                self.i += 1;
                let j = self.expect(t::ALPHA, ALPHA)?;
                let id = self.val(j);
                let styles = self.styles_opt()?;
                self.db.set_css_style(&id, &styles);
                Ok(())
            }
            t::CSS_CLASS => {
                self.i += 1;
                let j = self.expect(t::STR, STR)?;
                let list = self.val(j);
                let c = self.expect(t::ALPHA, ALPHA)?;
                let cls = self.val(c);
                self.db.set_css_class(&list, &cls);
                Ok(())
            }
            t::CLASS_DEF => {
                self.i += 1;
                let mut ids = Vec::new();
                loop {
                    let j = self.expect(t::ALPHA, ALPHA)?;
                    ids.push(self.val(j));
                    if self.kind() != t::COMMA {
                        break;
                    }
                    self.i += 1;
                }
                let styles = self.styles_opt()?;
                self.db.define_class(&ids, &styles);
                Ok(())
            }
            t::DIRECTION_TB | t::DIRECTION_BT | t::DIRECTION_RL | t::DIRECTION_LR => {
                self.i += 1;
                self.db.set_direction(direction_of(k));
                Ok(())
            }
            t::ACC_TITLE => {
                self.i += 1;
                let j = self.expect(t::ACC_TITLE_VALUE, ACC_TITLE_VALUE)?;
                let v = self.val(j);
                self.db.set_acc_title(js_trim(&v));
                Ok(())
            }
            t::ACC_DESCR => {
                self.i += 1;
                let j = self.expect(t::ACC_DESCR_VALUE, ACC_DESCR_VALUE)?;
                let v = self.val(j);
                self.db.set_acc_description(js_trim(&v));
                Ok(())
            }
            t::ACC_DESCR_MULTILINE_VALUE => {
                let v = self.val(self.i);
                self.i += 1;
                self.db.set_acc_description(js_trim(&v));
                Ok(())
            }
            _ if NAME_PART.has(k) => self.name_statement(),
            _ => {
                let want = self.statement_kinds.clone();
                self.fail_main(&want)
            }
        }
    }

    // ---- namespaces and the document ----------------------------------------------------

    /// jison `namespaceIdentifier STRUCT_START`: opens a namespace body.
    fn namespace_header(&mut self) -> Rule {
        let from = self.i;
        let opener = self.range(from, from);
        self.i += 1;
        let mut name = None;
        let mut label = None;
        let header: Rule = (|| {
            name = Some(self.namespace_name()?);
            if self.kind() == t::SQS {
                label = Some(self.class_label()?);
            }
            if self.kind() != t::STRUCT_START {
                return self.fail_main(if label.is_some() {
                    STRUCT_START
                } else {
                    AFTER_NS_NAME
                });
            }
            Ok(())
        })();
        if header.is_err() {
            // When the line opens a body anyway, the namespace is open, so its `}` closes it;
            // otherwise recovery skips the line.
            let mut j = self.i;
            while j < self.tokens.len() {
                let k = self.kind_at(j);
                if k == t::STRUCT_START || k == kind::NEWLINE || k == t::EOF || k == kind::EOF {
                    break;
                }
                j += 1;
            }
            if self.kind_at(j) != t::STRUCT_START {
                return Err(Stop);
            }
            self.i = j;
            self.restart_from = -1;
        }
        let outer = self
            .frames
            .iter()
            .rev()
            .find(|f| f.real)
            .map(|f| f.id.clone());
        self.i += 1;
        match name {
            None => self.open_frame(String::new(), opener, false),
            Some(name) => {
                let qualified = match outer {
                    Some(o) => format!("{o}.{name}"),
                    None => name.clone(),
                };
                // Each dotted segment of a dotted name is a nesting level too. Upstream only
                // counts braces (the frame check below); naiad also caps dotted nesting, at
                // `maxDepth` or DOTTED_DEPTH if higher, as its output grows with the square of it.
                let levels = qualified.matches('.').count() + 1;
                let cap = self.options.max_depth.max(DOTTED_DEPTH);
                if name.contains('.') && levels as f64 > cap {
                    let max = jsnum::to_string(cap);
                    self.error(
                        "DEPTH_LIMIT",
                        format!(
                            "Namespaces are nested {levels} deep here, over the limit of {max}. The limit is set by the page or app that renders the diagram."
                        ),
                        opener,
                    );
                    // Its body is read in a frame of its own; the namespace is not made.
                    self.open_frame(qualified, opener, false);
                    return Ok(());
                }
                // Past the frame that broke `maxDepth` the render fails anyway: deeper
                // namespaces are read but not made, so nesting thousands deep stays fast.
                if self.too_deep && self.frames.len() as f64 >= self.options.max_depth + 1.0 {
                    self.open_frame(qualified, opener, false);
                    return Ok(());
                }
                let ast = self.ids.subgraph(&qualified);
                self.db.add_namespace(&name, &ast, label.as_deref());
                self.open_frame(qualified, opener, true);
            }
        }
        Ok(())
    }

    fn open_frame(&mut self, id: String, opener: (usize, usize), real: bool) {
        self.frames.push(Frame {
            id,
            real,
            opener,
            classes: Vec::new(),
            notes: Vec::new(),
            items: 0,
            need_separator: false,
            leading_break: false,
        });
        // `===`: a fractional cap never matches.
        if self.frames.len() as f64 == self.options.max_depth + 1.0 {
            self.too_deep = true;
            let n = self.frames.len();
            let max = jsnum::to_string(self.options.max_depth);
            self.error(
                "DEPTH_LIMIT",
                format!(
                    "Namespaces are nested {n} deep here, over the limit of {max}. The limit is set by the page or app that renders the diagram."
                ),
                opener,
            );
        } else if !self.too_deep
            && self.frames.len() as f64 > DOTTED_DEPTH.max(self.options.max_depth)
        {
            // A fractional `maxDepth` never matches above, so upstream nests on without
            // end; naiad caps brace nesting like dotted nesting, as the output grows with
            // the square of it.
            self.too_deep = true;
            let n = self.frames.len();
            let max = jsnum::to_string(DOTTED_DEPTH.max(self.options.max_depth));
            self.error(
                "DEPTH_LIMIT",
                format!(
                    "Namespaces are nested {n} deep here, over the limit of {max}. The limit is set by the page or app that renders the diagram."
                ),
                opener,
            );
        }
    }

    /// `}` of the innermost namespace: v12's `addClassesToNamespace` and `popNamespace`.
    fn close_frame(&mut self) {
        let Some(frame) = self.frames.pop() else {
            return;
        };
        if frame.real {
            self.db
                .add_classes_to_namespace(&frame.id, &frame.classes, &frame.notes);
            self.db.pop_namespace();
        }
        if let Some(outer) = self.frames.last_mut() {
            outer.items += 1;
            outer.need_separator = true;
        } else {
            self.statement_count += 1;
            self.need_separator = true;
        }
    }

    /// One item of the innermost namespace body (jison `classStatements`).
    fn namespace_item(&mut self) -> Rule {
        let k = self.kind();
        if k == t::EOF_IN_STRUCT || k == t::EOF {
            self.unclosed_namespaces();
            if k == t::EOF_IN_STRUCT {
                self.i += 1;
            }
            return Ok(());
        }
        let f = self.frames.len() - 1;
        if self.frames[f].need_separator {
            if k == kind::NEWLINE {
                self.i += 1;
                self.frames[f].need_separator = false;
                return Ok(());
            }
            if k != t::STRUCT_STOP {
                return self.fail(NS_SEPARATOR, Some(NS_HINT), Table::Namespace);
            }
            self.frames[f].need_separator = false;
        }
        let first = self.frames[f].items == 0 && !self.frames[f].leading_break;
        if k == t::STRUCT_STOP {
            if self.frames[f].items == 0 {
                return self.fail(
                    NS_ITEM_KINDS,
                    Some("a namespace holds at least one class, note or namespace"),
                    Table::Namespace,
                );
            }
            self.i += 1;
            self.close_frame();
            return Ok(());
        }
        if k == kind::NEWLINE && first {
            self.frames[f].leading_break = true;
            self.i += 1;
            return Ok(());
        }
        self.hint = Some(statement_hint(k).unwrap_or(NS_HINT));
        if k == t::CLASS {
            self.frames[f].items += 1;
            self.frames[f].need_separator = true;
            let c = self.class_statement()?;
            self.frames[f].classes.push(c);
            return Ok(());
        }
        if k == t::NOTE || k == t::NOTE_FOR {
            self.frames[f].items += 1;
            self.frames[f].need_separator = true;
            let n = self.note_statement()?;
            self.frames[f].notes.push(n);
            return Ok(());
        }
        if k == t::NAMESPACE {
            return self.namespace_header();
        }
        self.fail(
            if first { NS_FIRST_KINDS } else { NS_BODY_KINDS },
            None,
            Table::Namespace,
        )
    }

    /// The text ended inside namespace bodies: one error for the innermost, all closed.
    fn unclosed_namespaces(&mut self) {
        if let Some(frame) = self.frames.last() {
            let (id, opener) = (frame.id.clone(), frame.opener);
            let line = self.line_of(opener.0);
            self.error(
                "UNCLOSED_NAMESPACE",
                format!(
                    "Unclosed namespace: the `{{` of namespace `{id}` at line {line} has no closing `}}`. Add `}}` to close it."
                ),
                opener,
            );
        }
        while !self.frames.is_empty() {
            self.close_frame();
        }
        self.ended = true;
    }

    /// Whether the current token could start a new statement, after a blank.
    fn starts_statement(&self) -> bool {
        if !self.statement_kinds.contains(&self.kind()) || self.i == 0 {
            return false;
        }
        let s = self.tok_start(self.i);
        s > self.tok_end(self.i - 1) && is_space(self.ch(s - 1))
    }

    /// One step at the top level: a statement, or the separator after one.
    fn top_item(&mut self) -> Rule {
        let k = self.kind();
        if self.need_separator {
            if k == kind::NEWLINE {
                self.i += 1;
                self.need_separator = false;
                return Ok(());
            }
            if k != t::EOF {
                if self.starts_statement() {
                    self.hint = Some("put each statement on its own line");
                }
                return self.fail_main(SEPARATOR);
            }
            self.need_separator = false;
        }
        if k == t::EOF {
            if self.statement_count == 0 {
                let want = self.statement_kinds.clone();
                return self.fail(
                    &want,
                    Some("a class diagram needs at least one statement, e.g. `class A`"),
                    Table::Main,
                );
            }
            self.i += 1;
            self.ended = true;
            return Ok(());
        }
        if k != t::NAMESPACE {
            self.statement_count += 1;
            self.need_separator = true;
        }
        self.statement()
    }

    fn document(&mut self) {
        while self.kind() != kind::EOF {
            let step = if !self.frames.is_empty() {
                self.namespace_item()
            } else if self.ended {
                self.i += 1;
                Ok(())
            } else {
                self.top_item()
            };
            if step.is_err() {
                self.recover();
            }
        }
        if !self.frames.is_empty() {
            self.unclosed_namespaces();
        } else if !self.ended {
            // The text ended in a lexer mode: jison's end token never came.
            let want = if self.need_separator {
                SEPARATOR.to_vec()
            } else {
                self.statement_kinds.clone()
            };
            let _ = self.fail_main::<()>(&want);
        }
        let _ = &self.doc_kinds;
    }

    /// `classDiagram` (or `classDiagram-v2`) and a line break.
    fn header(&mut self) {
        let r: Rule = (|| {
            if self.kind() != t::CLASS_DIAGRAM {
                return self.fail(
                    CLASS_DIAGRAM,
                    Some("a class diagram starts with `classDiagram` on its own line"),
                    Table::Main,
                );
            }
            self.i += 1;
            self.expect(kind::NEWLINE, NEWLINE)?;
            Ok(())
        })();
        if r.is_err() {
            self.recover();
        }
    }
}
