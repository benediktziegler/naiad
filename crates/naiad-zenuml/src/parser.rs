// Ported from @mermaid-js/diagram-zenuml 13.0.0-beta.1, `src/parser/parser.ts`,
// `src/parser/parser-base.ts` and `src/parser/builder.ts`, with the id escaping of
// `@mermaid-js/shared/parser/support` (`idEscaper`) and `mentionId` from
// `@mermaid-js/shared/parser/document`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The ZenUML recursive-descent parser: the model, the statements' AST ids and the diagnostics,
//! with statement-level recovery. A statement that fails records its error and is skipped to
//! the next line break, `;` or `}`. Not kept: the typed AST, its spans, the symbol occurrences
//! and the probe of the language services, which nothing in the render reads.

use std::collections::HashMap;

use naiad_core::limits::{Limits, check_limit, depth_breach};
use naiad_core::parser_kit::{TokenStream, Utf16, kind, string};
use naiad_core::preprocess::{Preprocessed, is_space, js_trim, preprocess};
use naiad_core::{Diagnostic, Range};

use crate::lexer::lex;
use crate::model::{
    AsyncMessage, CallKind, Divider, Group, IMPLICIT_STARTER, Participant, ReturnMessage,
    Statement, ZenumlModel,
};
use crate::tokens::*;
use crate::values::{acc_descr_value, acc_title_value};

/// The deepest nesting naiad parses whatever `maxDepth` says: blocks recurse in the parser and
/// the layout, so a lifted limit must not overflow the stack.
const HARD_DEPTH: f64 = 200.0;

/// A participant name or alias after `as`: `as` names it, `@Starter` marks the starter.
pub const ZENUML_PARSE: &str = "ZENUML_PARSE";
/// An opening `{` has no matching `}`.
pub const ZENUML_UNCLOSED_BLOCK: &str = "ZENUML_UNCLOSED_BLOCK";
/// A closing `}` has no matching `{`.
pub const ZENUML_UNEXPECTED_CLOSER: &str = "ZENUML_UNEXPECTED_CLOSER";
/// More than one `@Starter` declaration appeared; the latest one is used.
pub const ZENUML_DUPLICATE_STARTER: &str = "ZENUML_DUPLICATE_STARTER";
/// A participant width was non-finite, non-positive, or above the supported maximum.
pub const ZENUML_INVALID_WIDTH: &str = "ZENUML_INVALID_WIDTH";

/// The largest explicit participant width (`MAX_PARTICIPANT_WIDTH`).
const MAX_PARTICIPANT_WIDTH: f64 = 2000.0;

/// The parse stopped at the statement's first problem (upstream's `STOP`).
#[derive(Debug)]
pub(crate) struct Stop;

pub(crate) type R<T> = Result<T, Stop>;

/// A range in UTF-16 code units.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Span {
    pub start: usize,
    pub end: usize,
}

/// A name read from the source, with its range.
pub(crate) struct Named {
    pub name: String,
    pub span: Span,
}

/// Where a block's statements end.
pub(crate) struct Block {
    pub statements: Vec<Statement>,
}

/// The scope a statement is parsed in: its caller and the caller of the block around it.
#[derive(Clone, Default)]
pub(crate) struct Ctx {
    pub caller: Option<String>,
    pub parent_caller: Option<String>,
    pub depth: usize,
}

/// What a call assigns its result to (`x = …`, `Type x = …`, `await`).
#[derive(Clone, Default)]
pub(crate) struct Assign {
    pub assignee: Option<String>,
    pub assignee_type: Option<String>,
    pub start: Option<usize>,
}

/// The context of a call: its caller, its depth and its assignment.
#[derive(Clone, Default)]
pub(crate) struct CallCtx {
    pub caller: Option<String>,
    pub depth: usize,
    pub assign: Assign,
}

/// The statements' tokens, with the cursor on the current significant token.
pub(crate) struct Cursor {
    pub tokens: TokenStream,
    pub pos: usize,
}

impl Cursor {
    fn new(tokens: TokenStream) -> Self {
        let mut c = Cursor { tokens, pos: 0 };
        c.pos = c.skip(0);
        c
    }

    /// The first significant token at or after `i` (the last one, EOF, at the most).
    fn skip(&self, i: usize) -> usize {
        let last = self.tokens.len() - 1;
        let mut i = i;
        while i < last && TRIVIA.has(self.tokens.kind[i]) {
            i += 1;
        }
        i.min(last)
    }

    pub fn kind(&self) -> u16 {
        self.tokens.kind.get(self.pos).copied().unwrap_or(kind::EOF)
    }

    pub fn start(&self) -> usize {
        self.tokens.start.get(self.pos).map_or(0, |&v| v as usize)
    }

    pub fn end(&self) -> usize {
        self.tokens.end.get(self.pos).map_or(0, |&v| v as usize)
    }

    pub fn span(&self) -> Span {
        Span {
            start: self.start(),
            end: self.end(),
        }
    }

    pub fn at(&self, k: u16) -> bool {
        self.kind() == k
    }

    /// Moves to the next significant token and returns the index moved from.
    pub fn next(&mut self) -> usize {
        let from = self.pos;
        self.pos = self.skip(from + 1);
        from
    }

    pub fn eat(&mut self, k: u16) -> bool {
        if !self.at(k) {
            return false;
        }
        self.next();
        true
    }

    /// The kind of the significant token `offset` places after the current one.
    pub fn peek_kind(&self, offset: usize) -> u16 {
        let mut idx = self.pos;
        let mut remaining = offset;
        let len = self.tokens.len();
        while remaining > 0 && idx + 1 < len {
            idx += 1;
            while idx + 1 < len && TRIVIA.has(self.tokens.kind[idx]) {
                idx += 1;
            }
            remaining -= 1;
        }
        self.tokens.kind.get(idx).copied().unwrap_or(kind::EOF)
    }
}

/// The per-parse model state (upstream's `ZenumlBuilder`).
#[derive(Default)]
pub(crate) struct BuildState {
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub starter: Option<String>,
    pub has_implicit_starter: bool,
    pub participants: Vec<Participant>,
    pub by_id: HashMap<String, usize>,
    pub groups: Vec<Group>,
    pub participant_mentions: HashMap<String, usize>,
    pub edge_counts: HashMap<String, usize>,
    pub fragment_counts: HashMap<&'static str, usize>,
    pub group_count: usize,
    pub ref_count: usize,
    pub divider_count: usize,
    pub stmt_count: usize,
    pub total_edges: usize,
}

/// A parsed participant declaration's attributes.
pub(crate) struct DeclInfo {
    pub id: String,
    pub label: Option<String>,
    pub kind: Option<&'static str>,
    pub annotator: Option<String>,
    pub stereotype: Option<String>,
    pub color: Option<String>,
    pub width: Option<f64>,
    pub group_id: Option<String>,
    pub is_starter: bool,
    pub inherited_kind: bool,
    pub name_span: Span,
}

/// The `@`-annotator and `<<stereotype>>` prefixes of a participant declaration.
struct Prefixes {
    kind: &'static str,
    inherited: bool,
    annotator: Option<String>,
    stereotype: Option<String>,
    is_starter: bool,
}

/// The `[color] [width]` after a participant's name or alias.
#[derive(Default)]
struct Style {
    color: Option<String>,
    width: Option<f64>,
}

/// Where a call is written and what it draws.
pub(crate) struct CallSpec {
    pub kind: CallKind,
    pub from: String,
    pub to: String,
    pub args: Option<String>,
    pub assign: Assign,
    pub comment: Option<String>,
    pub start: usize,
    pub initial_end: usize,
    pub depth: usize,
    pub mark_created: bool,
}

/// A return message's fields before it is emitted.
struct ReturnInfo {
    ast: String,
    from: String,
    to: String,
    label: String,
    explicit_arrow: bool,
    comment: Option<String>,
}

/// The target of an arrow: the receiver, the label and the message's id.
struct ArrowTarget {
    to: String,
    label: String,
    ast: String,
}

/// A parenthesised text: its inside, trimmed, and where its `)` ends.
pub(crate) struct ParenText {
    pub text: String,
    pub end: usize,
}

/// The parser: the cursor, the model and the diagnostics of one parse.
pub(crate) struct Parser<'a> {
    pub src: &'a [u16],
    pub utf: &'a Utf16,
    pub c: Cursor,
    pub diags: Vec<Diagnostic>,
    pub b: BuildState,
    pending: Vec<String>,
    pub max_nodes: f64,
    pub max_edges: f64,
    pub max_depth: f64,
    depth_reported: bool,
}

/// Parses a ZenUML diagram. `pre` is the preprocess result; `None` preprocesses the source
/// here, and its diagnostics come first. Never panics: problems are diagnostics.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &Limits,
) -> (ZenumlModel, Vec<Diagnostic>) {
    let owned;
    let (pre, mut diags) = match pre {
        Some(p) => (p, Vec::new()),
        None => {
            owned = preprocess(src);
            let d = owned.diagnostics.clone();
            (&owned, d)
        }
    };
    let utf = Utf16::new(src);
    let directives: Vec<(usize, usize)> = pre
        .directives
        .iter()
        .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
        .collect();
    let body_from = utf.unit(pre.body_start);
    let tokens = lex(&utf.units, body_from, &directives);
    let mut p = Parser {
        src: &utf.units,
        utf: &utf,
        c: Cursor::new(tokens),
        diags: Vec::new(),
        b: BuildState::default(),
        pending: Vec::new(),
        max_nodes: limits.max_nodes,
        max_edges: limits.max_edges,
        // Nesting recurses, so it stops at HARD_DEPTH even when the integrator lifts the limit
        // (upstream's stack overflows into a LIMIT error instead).
        max_depth: limits.max_depth.min(HARD_DEPTH),
        depth_reported: false,
    };
    p.parse_header();
    let mut top = Vec::new();
    p.parse_statements(&Ctx::default(), &mut top, false);
    diags.append(&mut p.diags);
    let front_title = pre.front_matter.as_ref().and_then(|f| f.title.clone());
    let b = p.b;
    let model = ZenumlModel {
        title: b.title.or(front_title),
        starter: b.starter,
        has_implicit_starter: b.has_implicit_starter,
        participants: b.participants,
        groups: b.groups,
        statements: top,
        acc_title: b.acc_title,
        acc_descr: b.acc_descr,
    };
    (model, diags)
}

/// `Number` text of a token, as JavaScript's `Number` reads it (digits with an optional point).
fn js_number(text: &str) -> f64 {
    text.parse::<f64>().unwrap_or(f64::NAN)
}

/// The text of a `"…"` token: its value and whether it is unclosed.
pub(crate) struct Decoded {
    pub value: String,
    pub unclosed: bool,
}

fn has_odd_trailing_backslashes(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    let mut slashes = 0;
    let mut i = bytes.len() as isize - 2;
    while i >= 1 && bytes[i as usize] == b'\\' {
        slashes += 1;
        i -= 1;
    }
    slashes % 2 == 1
}

fn unescape_string_body(body: &str) -> String {
    let chars: Vec<char> = body.chars().collect();
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        let next = chars.get(i + 1).copied();
        if ch == '\\' && next.is_some() {
            let n = next.unwrap_or('\\');
            out.push(match n {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                other => other,
            });
            i += 2;
        } else if ch == '"' && next == Some('"') {
            out.push('"');
            i += 2;
        } else {
            out.push(ch);
            i += 1;
        }
    }
    out
}

/// Decodes a `"…"` token (upstream's `decodeString`).
pub(crate) fn decode_string(raw: &str) -> Decoded {
    if raw.encode_utf16().count() < 2 || !raw.ends_with('"') || has_odd_trailing_backslashes(raw) {
        return Decoded {
            value: raw.get(1..).unwrap_or("").to_owned(),
            unclosed: true,
        };
    }
    let body = &raw[1..raw.len() - 1];
    let value = if body.contains('\\') || body.contains('"') {
        unescape_string_body(body)
    } else {
        body.to_owned()
    };
    Decoded {
        value,
        unclosed: false,
    }
}

/// A ZenUML comment's text without its `//` and one leading space.
pub(crate) fn decode_comment(raw: &str) -> String {
    let body = raw.strip_prefix("//").unwrap_or(raw);
    body.strip_prefix(' ').unwrap_or(body).to_owned()
}

/// A divider's label: its line without the `==` marks around it.
pub(crate) fn decode_divider(raw: &str) -> String {
    let mut text = js_trim(raw);
    if let Some(rest) = text.strip_prefix("==") {
        text = rest;
    }
    if let Some(rest) = text.strip_suffix("==") {
        text = rest;
    }
    js_trim(text).to_owned()
}

/// The built-in shape of an annotator name (upstream's `annotatorKind`), `participant` for any
/// other name.
/// Whether upstream's `annotatorKind` finds an inherited property for `name` (lowercased): the
/// keys of `Object.prototype` that are all lowercase. Such a kind is not a shape, so the render
/// fails.
fn is_inherited_annotator(name: &str) -> bool {
    matches!(name.to_lowercase().as_str(), "constructor" | "__proto__")
}

fn annotator_kind(name: &str) -> &'static str {
    match name.to_lowercase().as_str() {
        "actor" => "actor",
        "boundary" => "boundary",
        "control" => "control",
        "entity" => "entity",
        "database" => "database",
        "collections" => "collections",
        "queue" => "queue",
        "starter" => "starter",
        "cloud" => "cloud",
        _ => "participant",
    }
}

/// Whether `raw` is `@return` or `@reply` (any case).
pub(crate) fn is_return_annotator(raw: &str) -> bool {
    let lower = raw.to_lowercase();
    lower == "@return" || lower == "@reply"
}

/// Whether `raw` is `@Starter` (any case).
pub(crate) fn is_starter_annotator(raw: &str) -> bool {
    raw.to_lowercase() == "@starter"
}

/// Upstream's `idEscaper()` with the default set (`%>@#`): each such unit as `%XX`.
pub(crate) fn esc(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        match ch {
            '%' | '>' | '@' | '#' => out.push_str(&format!("%{:02X}", ch as u32)),
            _ => out.push(ch),
        }
    }
    out
}

/// Upstream's `mentionId`: the base for the first mention, `base@n` for the n-th.
fn mention_id(mentions: &mut HashMap<String, usize>, base: String) -> String {
    let n = mentions.get(&base).copied().unwrap_or(0) + 1;
    mentions.insert(base.clone(), n);
    if n == 1 { base } else { format!("{base}@{n}") }
}

/// Upstream's `foundText`: how an error names what it found.
fn found_text(raw: &str) -> String {
    let text = js_trim(raw);
    let line = text.split('\n').next().unwrap_or("");
    let units: Vec<u16> = line.encode_utf16().collect();
    if units.len() > 24 || line != text {
        let head = string(&units[..units.len().min(24)]);
        format!("`{head}…`")
    } else {
        format!("`{line}`")
    }
}

/// The `Ctx`-free part of an upstream statement's trailing whitespace check.
fn trim_end_js(s: &str) -> &str {
    s.trim_end_matches(is_space)
}

/// Whether `raw` starts `accDescr` and then `{` (`/^accDescr[\t ]*\{/`).
fn is_acc_descr_block(raw: &str) -> bool {
    raw.strip_prefix("accDescr")
        .is_some_and(|r| r.trim_start_matches(['\t', ' ']).starts_with('{'))
}

/// Tokens a statement may end at (`STMT_END`).
pub(crate) fn is_stmt_end(k: u16) -> bool {
    matches!(k, kind::NEWLINE | SEMI | RBRACE | kind::EOF | ZEN_COMMENT)
}

/// Tokens a method name may be written with (`METHOD_NAME_ALLOWED`).
fn method_name_allowed(k: u16) -> bool {
    matches!(
        k,
        IDENT
            | STRING
            | AS
            | GROUP
            | NEW
            | RETURN
            | IF
            | ELSE
            | WHILE
            | FOR
            | FOR_EACH
            | LOOP
            | OPT
            | PAR
            | TRY
            | CATCH
            | FINALLY
            | CRITICAL
            | SECTION
            | REF
            | MODIFIER
            | LITERAL
            | HEADER
    )
}

impl<'a> Parser<'a> {
    pub(crate) fn text_at(&self, start: usize, end: usize) -> String {
        string(&self.src[start.min(self.src.len())..end.min(self.src.len())])
    }

    /// The text of the current token.
    pub(crate) fn cur_text(&self) -> String {
        self.text_at(self.c.start(), self.c.end())
    }

    /// The range as a `Range` in UTF-8 bytes.
    fn range_of(&self, span: Span) -> Range {
        self.utf.range(span.start, span.end)
    }

    pub(crate) fn error(&mut self, message: impl Into<String>, span: Span, code: &str) {
        let range = self.range_of(span);
        self.diags.push(Diagnostic::error(code, message, range));
    }

    fn warning(&mut self, message: impl Into<String>, span: Span, code: &str) {
        let range = self.range_of(span);
        self.diags.push(Diagnostic::warning(code, message, range));
    }

    /// Records an error and stops the statement.
    pub(crate) fn fail<T>(&mut self, message: impl Into<String>, span: Span) -> R<T> {
        self.error(message, span, ZENUML_PARSE);
        Err(Stop)
    }

    /// What the current token is, as an error names it.
    pub(crate) fn found(&self) -> String {
        match self.c.kind() {
            kind::EOF => "the end of the text".to_owned(),
            kind::NEWLINE => "a line break".to_owned(),
            LBRACE => "`{`".to_owned(),
            RBRACE => "`}`".to_owned(),
            LPAREN => "`(`".to_owned(),
            RPAREN => "`)`".to_owned(),
            DOT => "`.`".to_owned(),
            COMMA => "`,`".to_owned(),
            COLON => "`:`".to_owned(),
            SEMI => "`;`".to_owned(),
            EQUALS => "`=`".to_owned(),
            ARROW => "`->`".to_owned(),
            RETURN_ARROW => "`-->`".to_owned(),
            _ => found_text(&self.cur_text()),
        }
    }

    pub(crate) fn take_comment(&mut self) -> Option<String> {
        if self.pending.is_empty() {
            return None;
        }
        let joined = self.pending.join("\n");
        self.pending.clear();
        Some(joined)
    }

    pub(crate) fn clear_comments(&mut self) {
        self.pending.clear();
    }

    /// Skips line breaks, `;` and wrappers; a `//` comment is kept for the next statement.
    fn skip_separators(&mut self, collect_comments: bool) {
        loop {
            if self.c.at(kind::NEWLINE) || self.c.at(SEMI) {
                self.c.next();
            } else if self.c.at(ZEN_COMMENT) {
                if collect_comments {
                    let text = decode_comment(&self.cur_text());
                    self.pending.push(text);
                }
                self.c.next();
            } else if self.c.at(WRAPPER) {
                self.c.next();
            } else {
                break;
            }
        }
    }

    pub(crate) fn skip_newlines(&mut self) {
        while self.c.at(kind::NEWLINE) || self.c.at(WRAPPER) {
            self.c.next();
        }
    }

    pub(crate) fn recover_statement(&mut self) {
        while !self.c.at(kind::NEWLINE)
            && !self.c.at(SEMI)
            && !self.c.at(RBRACE)
            && !self.c.at(kind::EOF)
        {
            self.c.next();
        }
        if self.c.at(kind::NEWLINE) || self.c.at(SEMI) {
            self.c.next();
        }
    }

    /// Reads a string token, reporting it when unclosed.
    pub(crate) fn read_string_token(&mut self) -> Named {
        let span = self.c.span();
        let decoded = decode_string(&self.cur_text());
        if decoded.unclosed {
            self.report_unclosed_string(span);
        }
        self.c.next();
        Named {
            name: decoded.value,
            span,
        }
    }

    pub(crate) fn report_unclosed_string(&mut self, span: Span) {
        self.error(
            "Unclosed string literal; add a closing `\"` before the end of the line.",
            span,
            ZENUML_PARSE,
        );
    }

    /// A name: an identifier or a string.
    pub(crate) fn read_name(&mut self, what: &str) -> R<Named> {
        if self.c.at(IDENT) {
            let span = self.c.span();
            let name = self.cur_text();
            self.c.next();
            return Ok(Named { name, span });
        }
        if self.c.at(STRING) {
            return Ok(self.read_string_token());
        }
        let f = self.found();
        self.fail(format!("Expected {what}, got {f}."), self.c.span())
    }

    fn read_method_name(&mut self) -> R<String> {
        if !method_name_allowed(self.c.kind()) {
            let f = self.found();
            return self.fail(
                format!("Expected a method name after `.`, got {f}."),
                self.c.span(),
            );
        }
        if self.c.at(STRING) {
            return Ok(self.read_string_token().name);
        }
        let name = self.cur_text();
        self.c.next();
        Ok(name)
    }

    /// A `(…)` with balanced parentheses and its text, trimmed.
    pub(crate) fn read_paren_text(&mut self, what: &str) -> R<ParenText> {
        if !self.c.at(LPAREN) {
            let f = self.found();
            return self.fail(format!("Expected `(` for {what}, got {f}."), self.c.span());
        }
        let open_end = self.c.end();
        let open_span = self.c.span();
        self.c.next();
        let mut depth = 1usize;
        while !self.c.at(kind::EOF) && depth > 0 {
            if self.c.at(LPAREN) {
                depth += 1;
            } else if self.c.at(RPAREN) {
                depth -= 1;
                if depth == 0 {
                    let close_start = self.c.start();
                    let close_end = self.c.end();
                    self.c.next();
                    return Ok(ParenText {
                        text: js_trim(&self.text_at(open_end, close_start)).to_owned(),
                        end: close_end,
                    });
                }
            } else if self.c.at(STRING) {
                let decoded = decode_string(&self.cur_text());
                if decoded.unclosed {
                    self.report_unclosed_string(self.c.span());
                }
            }
            self.c.next();
        }
        self.error(
            format!("Unclosed `(` in {what}; expected `)`."),
            open_span,
            ZENUML_PARSE,
        );
        Ok(ParenText {
            text: js_trim(&self.text_at(open_end, self.c.start())).to_owned(),
            end: self.c.start(),
        })
    }

    pub(crate) fn read_optional_paren_args(
        &mut self,
        what: &str,
        initial_end: usize,
    ) -> R<(Option<String>, usize)> {
        if !self.c.at(LPAREN) {
            return Ok((None, initial_end));
        }
        let paren = self.read_paren_text(what)?;
        Ok((Some(paren.text), paren.end))
    }

    /// The label of an asynchronous message (`: text`), and where it ends.
    fn read_async_label(&mut self) -> (String, usize) {
        let mut end = self.c.start();
        if !self.c.at(COLON) {
            return (String::new(), end);
        }
        end = self.c.end();
        self.c.next();
        if self.c.at(ASYNC_TEXT) {
            let label = js_trim(&self.cur_text()).to_owned();
            end = self.c.end();
            self.c.next();
            return (label, end);
        }
        (String::new(), end)
    }

    pub(crate) fn assert_stmt_end(&mut self, what: &str) -> R<()> {
        if !is_stmt_end(self.c.kind()) {
            let f = self.found();
            return self.fail(format!("Unexpected {f} after {what}."), self.c.span());
        }
        Ok(())
    }

    /// Skips a block whose `{` was consumed, through its matching `}`.
    pub(crate) fn skip_balanced_block(&mut self) -> usize {
        let mut open = 1usize;
        while !self.c.at(kind::EOF) && open > 0 {
            if self.c.at(LBRACE) {
                open += 1;
            } else if self.c.at(RBRACE) {
                open -= 1;
            }
            let end = self.c.end();
            self.c.next();
            if open == 0 {
                return end;
            }
        }
        self.c.start()
    }

    pub(crate) fn report_depth_limit(&mut self, depth: usize, span: Span) {
        if self.depth_reported {
            return;
        }
        self.depth_reported = true;
        let message = depth_breach(depth, self.max_depth);
        self.error(message, span, "DEPTH_LIMIT");
    }

    fn parse_header(&mut self) {
        loop {
            if !(self.c.at(kind::NEWLINE) || self.c.at(ZEN_COMMENT) || self.c.at(WRAPPER)) {
                break;
            }
            self.c.next();
        }
        if !self.c.at(HEADER) {
            let f = self.found();
            self.error(
                format!("Expected `zenuml` to start the diagram, got {f}."),
                self.c.span(),
                ZENUML_PARSE,
            );
            return;
        }
        self.c.next();
        let header_end = self.c.at(kind::NEWLINE)
            || self.c.at(SEMI)
            || self.c.at(kind::EOF)
            || self.c.at(ZEN_COMMENT);
        if !header_end {
            let f = self.found();
            self.error(
                format!("Expected a line break after `zenuml`, got {f}."),
                self.c.span(),
                ZENUML_PARSE,
            );
            self.recover_statement();
        }
    }

    /// Parses statements until the end of the text, or a `}` when `stop_at_rbrace` is set.
    pub(crate) fn parse_statements(
        &mut self,
        ctx: &Ctx,
        out: &mut Vec<Statement>,
        stop_at_rbrace: bool,
    ) {
        loop {
            self.skip_separators(true);
            if self.c.at(kind::EOF) {
                break;
            }
            if self.c.at(RBRACE) {
                if stop_at_rbrace {
                    break;
                }
                self.error(
                    "Unexpected `}` with no matching `{`.",
                    self.c.span(),
                    ZENUML_UNEXPECTED_CLOSER,
                );
                self.c.next();
                continue;
            }
            if self.parse_one_statement(ctx, out).is_err() {
                self.clear_comments();
                self.recover_statement();
            }
        }
        self.clear_comments();
    }

    fn parse_one_statement(&mut self, ctx: &Ctx, out: &mut Vec<Statement>) -> R<()> {
        match self.c.kind() {
            TITLE => {
                self.parse_title();
                Ok(())
            }
            ACC_TITLE => {
                self.parse_acc_title();
                Ok(())
            }
            ACC_DESCR => {
                self.parse_acc_descr();
                Ok(())
            }
            DIVIDER => {
                self.parse_divider(out);
                Ok(())
            }
            GROUP => self.parse_group(ctx.depth),
            IF => self.parse_if_fragment(ctx, out),
            WHILE | FOR | FOR_EACH | LOOP => self.parse_single_section_fragment(ctx, out, true),
            OPT | PAR | CRITICAL | SECTION => self.parse_single_section_fragment(ctx, out, false),
            TRY => self.parse_try_fragment(ctx, out),
            REF => self.parse_ref_statement(out),
            RETURN => self.parse_return(ctx.caller.clone(), ctx.parent_caller.clone(), out),
            NEW => self.parse_create(
                CallCtx {
                    caller: ctx.caller.clone(),
                    depth: ctx.depth,
                    assign: Assign::default(),
                },
                out,
            ),
            ANNOTATOR => self.parse_annotator_statement(out),
            STEREOTYPE => self.parse_participant_decl(None).map(|_| ()),
            MODIFIER => self.parse_modifier_statement(ctx, out),
            IDENT | STRING => self.parse_ident_or_string_statement(ctx, out),
            _ => {
                let f = self.found();
                self.fail(format!("Unexpected {f}."), self.c.span())
            }
        }
    }

    /// A `{ … }` block whose `{` is the current token (upstream's `parseBlock`).
    pub(crate) fn parse_block(
        &mut self,
        caller: Option<String>,
        parent: Option<String>,
        depth: usize,
    ) -> R<Block> {
        if !self.c.at(LBRACE) {
            let f = self.found();
            return self.fail(
                format!("Expected `{{` to open a block, got {f}."),
                self.c.span(),
            );
        }
        let open = self.c.span();
        self.c.next();
        if (depth + 1) as f64 > self.max_depth {
            self.report_depth_limit(depth + 1, open);
            self.skip_balanced_block();
            return Ok(Block {
                statements: Vec::new(),
            });
        }
        let mut statements = Vec::new();
        let inner = Ctx {
            caller,
            parent_caller: parent,
            depth: depth + 1,
        };
        self.parse_statements(&inner, &mut statements, true);
        if self.c.at(RBRACE) {
            self.c.next();
            return Ok(Block { statements });
        }
        self.error(
            "Unclosed `{` block; expected `}`.",
            open,
            ZENUML_UNCLOSED_BLOCK,
        );
        Ok(Block { statements })
    }

    fn parse_title(&mut self) {
        self.clear_comments();
        let mut text = String::new();
        self.c.next();
        if self.c.at(TITLE_TEXT) {
            text = js_trim(&self.cur_text()).to_owned();
            self.c.next();
        }
        self.b.title = Some(text);
        self.b.stmt_count += 1;
    }

    fn parse_acc_title(&mut self) {
        self.clear_comments();
        let text = acc_title_value(&self.cur_text());
        self.c.next();
        self.b.acc_title = Some(text);
        self.b.stmt_count += 1;
    }

    fn parse_acc_descr(&mut self) {
        self.clear_comments();
        let span = self.c.span();
        let raw = self.cur_text();
        self.c.next();
        if is_acc_descr_block(&raw) && !trim_end_js(&raw).ends_with('}') {
            self.error(
                "Unclosed `accDescr {` block: expected a closing `}`.",
                span,
                ZENUML_UNCLOSED_BLOCK,
            );
            return;
        }
        let text = acc_descr_value(&raw);
        self.b.acc_descr = Some(text);
        self.b.stmt_count += 1;
    }

    fn parse_divider(&mut self, out: &mut Vec<Statement>) {
        let comment = self.take_comment();
        let label = decode_divider(&self.cur_text());
        self.c.next();
        self.b.divider_count += 1;
        let ast = format!("div:{}", self.b.divider_count);
        out.push(Statement::Divider(Divider {
            ast,
            label,
            comment,
        }));
    }

    fn parse_annotator_statement(&mut self, out: &mut Vec<Statement>) -> R<()> {
        let raw = self.cur_text();
        if is_return_annotator(&raw) {
            return self.parse_annotated_return(out);
        }
        if is_starter_annotator(&raw) && self.c.peek_kind(1) == LPAREN {
            return self.parse_starter_call();
        }
        self.parse_participant_decl(None).map(|_| ())
    }

    fn parse_annotated_return(&mut self, out: &mut Vec<Statement>) -> R<()> {
        let start = self.c.start();
        self.c.next();
        self.skip_separators(true);
        let comment = self.take_comment();
        let sender = self.read_name("a sender participant after `@return`")?;
        self.ref_participant(&sender.name, sender.span);
        if !self.c.eat(ARROW) && !self.c.eat(RETURN_ARROW) {
            let f = self.found();
            return self.fail(
                format!("Expected `->` or `-->` in `@return` message, got {f}."),
                self.c.span(),
            );
        }
        self.finish_explicit_return(&sender.name, start, "a target participant", comment, out)
    }

    fn parse_starter_call(&mut self) -> R<()> {
        self.clear_comments();
        self.c.next(); // @Starter
        self.c.next(); // (
        let target = self.read_name("a starter participant name")?;
        if self.c.at(RPAREN) {
            self.c.next();
        } else {
            let f = self.found();
            self.error(
                format!("Expected `)` after starter participant, got {f}."),
                self.c.span(),
                ZENUML_PARSE,
            );
        }
        self.declare_participant(DeclInfo {
            id: target.name.clone(),
            label: None,
            kind: Some("starter"),
            annotator: None,
            stereotype: None,
            color: None,
            width: None,
            group_id: None,
            is_starter: true,
            inherited_kind: false,
            name_span: target.span,
        });
        Ok(())
    }

    fn parse_return_arrow(&mut self, out: &mut Vec<Statement>) -> R<()> {
        let comment = self.take_comment();
        let sender = self.read_name("a sender participant")?;
        self.ref_participant(&sender.name, sender.span);
        self.c.next();
        self.finish_explicit_return(
            &sender.name,
            sender.span.start,
            "a target participant after `-->`",
            comment,
            out,
        )
    }

    fn finish_explicit_return(
        &mut self,
        sender: &str,
        start: usize,
        target_what: &str,
        comment: Option<String>,
        out: &mut Vec<Statement>,
    ) -> R<()> {
        let target = self.read_arrow_target(sender, start, target_what)?;
        self.emit_return(
            ReturnInfo {
                ast: target.ast,
                from: sender.to_owned(),
                to: target.to,
                label: target.label,
                explicit_arrow: true,
                comment,
            },
            out,
        );
        Ok(())
    }

    fn read_arrow_target(
        &mut self,
        sender: &str,
        start: usize,
        target_what: &str,
    ) -> R<ArrowTarget> {
        let target = self.read_name(target_what)?;
        self.ref_participant(&target.name, target.span);
        let (label, label_end) = self.read_async_label();
        let end = target.span.end.max(label_end);
        let ast = self.message_ast_id(sender, &target.name, Span { start, end });
        Ok(ArrowTarget {
            to: target.name,
            label,
            ast,
        })
    }

    fn parse_arrow_statement(&mut self, depth: usize, out: &mut Vec<Statement>) -> R<()> {
        let sender = self.read_name("a sender participant")?;
        self.ref_participant(&sender.name, sender.span);
        self.c.next(); // ->
        let call = CallCtx {
            caller: Some(sender.name.clone()),
            depth,
            assign: Assign {
                assignee: None,
                assignee_type: None,
                start: Some(sender.span.start),
            },
        };
        if self.c.at(NEW) {
            return self.parse_create(call, out);
        }
        if (self.c.at(IDENT) || self.c.at(STRING)) && self.c.peek_kind(1) == DOT {
            return self.parse_sync_call(call, out);
        }
        let comment = self.take_comment();
        let msg = self.read_arrow_target(
            &sender.name,
            sender.span.start,
            "a target participant after `->`",
        )?;
        out.push(Statement::Async(AsyncMessage {
            ast: msg.ast,
            from: sender.name,
            to: msg.to,
            label: msg.label,
            comment,
        }));
        Ok(())
    }

    fn parse_return(
        &mut self,
        caller: Option<String>,
        parent: Option<String>,
        out: &mut Vec<Statement>,
    ) -> R<()> {
        let comment = self.take_comment();
        let start = self.c.start();
        let mut end = self.c.end();
        self.c.next();
        let expr_start = self.c.start();
        let mut expr_end = expr_start;
        while !is_stmt_end(self.c.kind()) {
            if self.c.at(STRING) {
                let decoded = decode_string(&self.cur_text());
                if decoded.unclosed {
                    self.report_unclosed_string(self.c.span());
                }
            }
            expr_end = self.c.end();
            end = self.c.end();
            self.c.next();
        }
        let label = if expr_end > expr_start {
            js_trim(&self.text_at(expr_start, expr_end)).to_owned()
        } else {
            String::new()
        };
        let from = match caller {
            Some(c) => c,
            None => self.top_level_caller(),
        };
        let to = parent.unwrap_or_else(|| from.clone());
        let ast = self.message_ast_id(&from, &to, Span { start, end });
        self.emit_return(
            ReturnInfo {
                ast,
                from,
                to,
                label,
                explicit_arrow: false,
                comment,
            },
            out,
        );
        Ok(())
    }

    fn emit_return(&mut self, info: ReturnInfo, out: &mut Vec<Statement>) {
        out.push(Statement::Return(ReturnMessage {
            ast: info.ast,
            from: info.from,
            to: info.to,
            label: info.label,
            explicit_arrow: info.explicit_arrow,
            comment: info.comment,
        }));
    }

    fn parse_create(&mut self, call: CallCtx, out: &mut Vec<Statement>) -> R<()> {
        let comment = self.take_comment();
        let start = call.assign.start.unwrap_or(self.c.start());
        self.c.next(); // new
        let target = self.read_name("a participant name after `new`")?;
        self.ref_participant(&target.name, target.span);
        let (args, end) =
            self.read_optional_paren_args("constructor arguments", target.span.end)?;
        let from = match call.caller {
            Some(c) => c,
            None => self.top_level_caller(),
        };
        self.finish_call(
            CallSpec {
                kind: CallKind::Create,
                from,
                to: target.name,
                args,
                assign: call.assign,
                comment,
                start,
                initial_end: end,
                depth: call.depth,
                mark_created: true,
            },
            out,
        )
    }

    fn parse_sync_call(&mut self, call: CallCtx, out: &mut Vec<Statement>) -> R<()> {
        let comment = self.take_comment();
        let target = self.read_name("a target participant")?;
        self.ref_participant(&target.name, target.span);
        let start = call.assign.start.unwrap_or(target.span.start);
        if !self.c.eat(DOT) {
            let f = self.found();
            return self.fail(
                format!("Expected `.` before method name, got {f}."),
                self.c.span(),
            );
        }
        let method = self.read_method_name()?;
        let method_end = self
            .c
            .tokens
            .end
            .get(self.c.pos.saturating_sub(1))
            .map_or(target.span.end, |&v| v as usize);
        let (args, end) = self.read_optional_paren_args("method arguments", method_end)?;
        let from = match call.caller {
            Some(c) => c,
            None => self.top_level_caller(),
        };
        self.finish_call(
            CallSpec {
                kind: CallKind::Sync { method },
                from,
                to: target.name,
                args,
                assign: call.assign,
                comment,
                start,
                initial_end: end,
                depth: call.depth,
                mark_created: false,
            },
            out,
        )
    }

    fn parse_self_sync_call(&mut self, call: CallCtx, out: &mut Vec<Statement>) -> R<()> {
        let comment = self.take_comment();
        let start = call.assign.start.unwrap_or(self.c.start());
        let method = self.read_method_name()?;
        let paren = self.read_paren_text("method arguments")?;
        let active = match call.caller {
            Some(c) => c,
            None => self.top_level_caller(),
        };
        self.finish_call(
            CallSpec {
                kind: CallKind::Sync { method },
                from: active.clone(),
                to: active,
                args: Some(paren.text),
                assign: call.assign,
                comment,
                start,
                initial_end: paren.end,
                depth: call.depth,
                mark_created: false,
            },
            out,
        )
    }

    /// Records a call's message and its block (upstream's `finishCall`).
    pub(crate) fn finish_call(&mut self, spec: CallSpec, out: &mut Vec<Statement>) -> R<()> {
        let ast = self.message_ast_id(
            &spec.from,
            &spec.to,
            Span {
                start: spec.start,
                end: spec.initial_end,
            },
        );
        if spec.mark_created {
            self.mark_created(&spec.to, &ast);
        }
        let block = if self.c.at(LBRACE) {
            self.parse_block(Some(spec.to.clone()), Some(spec.from.clone()), spec.depth)?
        } else {
            Block {
                statements: Vec::new(),
            }
        };
        out.push(Statement::Call(crate::model::Call {
            kind: spec.kind,
            ast,
            from: spec.from,
            to: spec.to,
            args: spec.args,
            assignee: spec.assign.assignee,
            assignee_type: spec.assign.assignee_type,
            comment: spec.comment,
            statements: block.statements,
        }));
        Ok(())
    }

    fn parse_ident_or_string_statement(&mut self, ctx: &Ctx, out: &mut Vec<Statement>) -> R<()> {
        let k1 = self.c.peek_kind(1);
        if k1 == ARROW {
            return self.parse_arrow_statement(ctx.depth, out);
        }
        if k1 == RETURN_ARROW {
            return self.parse_return_arrow(out);
        }
        let call = CallCtx {
            caller: ctx.caller.clone(),
            depth: ctx.depth,
            assign: Assign::default(),
        };
        if k1 == DOT {
            return self.parse_sync_call(call, out);
        }
        if k1 == LPAREN {
            return self.parse_self_sync_call(call, out);
        }
        if self.try_parse_assignment(ctx, k1, out)? {
            return Ok(());
        }
        self.parse_participant_decl(None).map(|_| ())
    }

    fn try_parse_assignment(&mut self, ctx: &Ctx, k1: u16, out: &mut Vec<Statement>) -> R<bool> {
        if k1 == EQUALS {
            let start = self.c.start();
            let assignee = self.read_name("a variable name")?.name;
            self.c.next();
            self.skip_optional_await();
            let call = CallCtx {
                caller: ctx.caller.clone(),
                depth: ctx.depth,
                assign: Assign {
                    assignee: Some(assignee),
                    assignee_type: None,
                    start: Some(start),
                },
            };
            self.parse_call_rhs(call, out)?;
            return Ok(true);
        }
        if self.c.at(IDENT) && k1 == IDENT && self.c.peek_kind(2) == EQUALS {
            let start = self.c.start();
            let assignee_type = self.cur_text();
            self.c.next();
            let assignee = self.cur_text();
            self.c.next();
            self.c.next();
            self.skip_optional_await();
            let call = CallCtx {
                caller: ctx.caller.clone(),
                depth: ctx.depth,
                assign: Assign {
                    assignee: Some(assignee),
                    assignee_type: Some(assignee_type),
                    start: Some(start),
                },
            };
            self.parse_call_rhs(call, out)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn skip_optional_await(&mut self) {
        if self.c.at(MODIFIER) && self.cur_text() == "await" {
            self.c.next();
        }
    }

    fn parse_modifier_statement(&mut self, ctx: &Ctx, out: &mut Vec<Statement>) -> R<()> {
        let start = self.c.start();
        let modifier = self.cur_text();
        self.c.next();
        if modifier == "await" {
            let call = CallCtx {
                caller: ctx.caller.clone(),
                depth: ctx.depth,
                assign: Assign {
                    assignee: None,
                    assignee_type: None,
                    start: Some(start),
                },
            };
            return self.parse_call_rhs(call, out);
        }
        let first = self.read_name("a variable name")?;
        let mut assignee = first.name.clone();
        let mut assignee_type = None;
        if self.c.at(IDENT) && self.c.peek_kind(1) == EQUALS {
            assignee_type = Some(first.name);
            assignee = self.cur_text();
            self.c.next();
        }
        if !self.c.eat(EQUALS) {
            let f = self.found();
            return self.fail(
                format!("Expected `=` in variable assignment, got {f}."),
                self.c.span(),
            );
        }
        self.skip_optional_await();
        let call = CallCtx {
            caller: ctx.caller.clone(),
            depth: ctx.depth,
            assign: Assign {
                assignee: Some(assignee),
                assignee_type,
                start: Some(start),
            },
        };
        self.parse_call_rhs(call, out)
    }

    fn parse_call_rhs(&mut self, call: CallCtx, out: &mut Vec<Statement>) -> R<()> {
        if self.c.at(NEW) {
            return self.parse_create(call, out);
        }
        if self.c.at(IDENT) || self.c.at(STRING) {
            let k1 = self.c.peek_kind(1);
            if k1 == ARROW {
                return self.parse_arrow_call_rhs(call, out);
            }
            if k1 == DOT {
                return self.parse_sync_call(call, out);
            }
            if k1 == LPAREN {
                return self.parse_self_sync_call(call, out);
            }
        }
        let f = self.found();
        self.fail(
            format!("Expected a method call or `new` expression, got {f}."),
            self.c.span(),
        )
    }

    fn parse_arrow_call_rhs(&mut self, call: CallCtx, out: &mut Vec<Statement>) -> R<()> {
        let sender = self.read_name("a sender participant")?;
        self.ref_participant(&sender.name, sender.span);
        self.c.next(); // ->
        let next = CallCtx {
            caller: Some(sender.name.clone()),
            depth: call.depth,
            assign: Assign {
                assignee: call.assign.assignee.clone(),
                assignee_type: call.assign.assignee_type.clone(),
                start: call.assign.start.or(Some(sender.span.start)),
            },
        };
        if self.c.at(NEW) {
            return self.parse_create(next, out);
        }
        self.parse_sync_call(next, out)
    }

    fn parse_participant_decl(&mut self, group_id: Option<String>) -> R<String> {
        self.clear_comments();
        let prefixes = self.read_participant_prefixes();
        let name = self.read_name("a participant name")?;
        let alias = if self.c.eat(AS) {
            Some(self.read_alias()?)
        } else {
            None
        };
        let style = self.read_participant_style();
        self.assert_stmt_end("participant declaration")?;
        let id = name.name.clone();
        self.declare_participant(DeclInfo {
            id: id.clone(),
            label: alias.map(|a| a.0),
            kind: Some(prefixes.kind),
            annotator: prefixes.annotator,
            stereotype: prefixes.stereotype,
            color: style.color,
            width: style.width,
            group_id,
            is_starter: prefixes.is_starter,
            inherited_kind: prefixes.inherited,
            name_span: name.span,
        });
        Ok(id)
    }

    /// An alias after `as`: its text and where it ends.
    fn read_alias(&mut self) -> R<(String, usize)> {
        if self.c.at(STRING) {
            let s = self.read_string_token();
            return Ok((s.name, s.span.end));
        }
        if !self.c.at(IDENT) {
            let f = self.found();
            return self.fail(
                format!("Expected a participant alias after `as`, got {f}."),
                self.c.span(),
            );
        }
        let start = self.c.start();
        let mut end = self.c.end();
        self.c.next();
        while self.c.at(IDENT) {
            end = self.c.end();
            self.c.next();
        }
        Ok((js_trim(&self.text_at(start, end)).to_owned(), end))
    }

    fn read_participant_prefixes(&mut self) -> Prefixes {
        let mut out = Prefixes {
            kind: "participant",
            inherited: false,
            annotator: None,
            stereotype: None,
            is_starter: false,
        };
        while self.c.at(ANNOTATOR) || self.c.at(STEREOTYPE) {
            if self.c.at(STEREOTYPE) {
                let text = self.cur_text();
                let inner = text.get(2..text.len().saturating_sub(2)).unwrap_or("");
                out.stereotype = Some(js_trim(inner).to_owned());
            } else {
                let raw = self.cur_text();
                let name = raw.get(1..).unwrap_or("").to_owned();
                if is_inherited_annotator(&name) {
                    out.kind = "participant";
                    out.inherited = true;
                    out.annotator = Some(name);
                } else {
                    let mapped = annotator_kind(&name);
                    if mapped == "starter" {
                        out.is_starter = true;
                        if out.kind == "participant" && !out.inherited {
                            out.kind = "starter";
                        }
                    } else {
                        out.kind = mapped;
                        out.inherited = false;
                        out.annotator = Some(name);
                    }
                }
            }
            self.c.next();
        }
        out
    }

    fn read_participant_style(&mut self) -> Style {
        let mut style = Style::default();
        while self.c.at(COLOR) || self.c.at(NUMBER) {
            if self.c.at(COLOR) {
                style.color = Some(self.cur_text());
            } else if let Some(width) = self.read_participant_width() {
                style.width = Some(width);
            }
            self.c.next();
        }
        style
    }

    fn read_participant_width(&mut self) -> Option<f64> {
        let text = self.cur_text();
        let raw = js_number(&text);
        if raw.is_finite() && raw > 0.0 && raw <= MAX_PARTICIPANT_WIDTH {
            return Some(raw);
        }
        let shown = if text.len() > 32 {
            format!("{}…", &text[..32])
        } else {
            text.clone()
        };
        self.warning(
            format!(
                "Participant width `{shown}` is outside the allowed range (1–{}) and was ignored.",
                MAX_PARTICIPANT_WIDTH as u32
            ),
            self.c.span(),
            ZENUML_INVALID_WIDTH,
        );
        None
    }

    fn parse_group(&mut self, depth: usize) -> R<()> {
        self.clear_comments();
        self.c.next(); // group
        let header = self.read_group_header()?;
        self.skip_newlines();
        if !self.c.at(LBRACE) {
            let f = self.found();
            return self.fail(
                format!("Expected `{{` to open `group`, got {f}."),
                self.c.span(),
            );
        }
        let open = self.c.span();
        self.c.next();
        self.b.group_count += 1;
        let group_id = format!("g:{}", self.b.group_count);
        if (depth + 1) as f64 > self.max_depth {
            self.report_depth_limit(depth + 1, open);
            self.skip_balanced_block();
            return Ok(());
        }
        let (participants, _end) = self.parse_group_body(&group_id, open);
        self.b.groups.push(Group {
            id: group_id.clone(),
            label: header.label,
            color: header.color,
            participants,
            ast: group_id,
        });
        Ok(())
    }

    fn read_group_header(&mut self) -> R<GroupHeader> {
        let mut header = GroupHeader::default();
        while self.c.at(IDENT) || self.c.at(STRING) || self.c.at(COLOR) {
            if self.c.at(COLOR) {
                header.color = Some(self.cur_text());
                self.c.next();
            } else {
                let read = self.read_name("a group name")?;
                header.label = Some(match header.label {
                    None => read.name,
                    Some(l) => format!("{l} {}", read.name),
                });
            }
        }
        Ok(header)
    }

    fn parse_group_body(&mut self, group_id: &str, open: Span) -> (Vec<String>, usize) {
        let mut participants = Vec::new();
        loop {
            self.skip_separators(false);
            if self.c.at(kind::EOF) || self.c.at(RBRACE) {
                break;
            }
            match self.parse_participant_decl(Some(group_id.to_owned())) {
                Ok(name) => participants.push(name),
                Err(Stop) => self.recover_statement(),
            }
        }
        if self.c.at(RBRACE) {
            let end = self.c.end();
            self.c.next();
            return (participants, end);
        }
        self.error(
            "Unclosed `group` block; expected `}`.",
            open,
            ZENUML_UNCLOSED_BLOCK,
        );
        (participants, self.c.start())
    }

    // ---- the model's builder ------------------------------------------------------------

    fn participant_ast_id(&mut self, id: &str) -> String {
        mention_id(&mut self.b.participant_mentions, format!("p:{}", esc(id)))
    }

    /// The AST id of a message, with the edge-limit check.
    pub(crate) fn message_ast_id(&mut self, from: &str, to: &str, span: Span) -> String {
        self.b.total_edges += 1;
        let total = self.b.total_edges;
        self.check_limit("EDGE_LIMIT", total, self.max_edges, "messages", span);
        let key = format!("m:{}>{}", esc(from), esc(to));
        let n = self.b.edge_counts.get(&key).copied().unwrap_or(0) + 1;
        self.b.edge_counts.insert(key.clone(), n);
        if n == 1 { key } else { format!("{key}#{n}") }
    }

    pub(crate) fn fragment_ast_id(&mut self, fragment: &'static str) -> String {
        let n = self.b.fragment_counts.get(fragment).copied().unwrap_or(0) + 1;
        self.b.fragment_counts.insert(fragment, n);
        format!("f:{fragment}#{n}")
    }

    pub(crate) fn ref_ast_id(&mut self) -> String {
        self.b.ref_count += 1;
        format!("ref:{}", self.b.ref_count)
    }

    /// A statement id (`st:<n>`), for the sections of fragments.
    pub(crate) fn stmt_ast_id(&mut self) -> String {
        self.b.stmt_count += 1;
        format!("st:{}", self.b.stmt_count)
    }

    fn check_limit(&mut self, code: &str, count: usize, max: f64, what: &str, span: Span) {
        let range = self.range_of(span);
        if let Some(d) = check_limit(code, count, max, what, range) {
            self.diags.push(d);
        }
    }

    /// A reference to a participant inside a message or a `ref`: adds it when it is new
    /// (upstream's `refParticipant`, whose AST id is always drawn).
    pub(crate) fn ref_participant(&mut self, id: &str, span: Span) {
        let ast = self.participant_ast_id(id);
        if self.b.by_id.contains_key(id) {
            return;
        }
        self.b.participants.push(Participant {
            id: id.to_owned(),
            label: id.to_owned(),
            kind: "participant",
            annotator: None,
            stereotype: None,
            color: None,
            width: None,
            group_id: None,
            is_starter: None,
            inherited_kind: false,
            explicit: false,
            created_by: None,
            ast,
        });
        let idx = self.b.participants.len() - 1;
        self.b.by_id.insert(id.to_owned(), idx);
        let count = self.b.participants.len();
        let max = self.max_nodes;
        self.check_limit("NODE_LIMIT", count, max, "participants", span);
    }

    /// Declares or enriches a participant (upstream's `declareParticipant`).
    pub(crate) fn declare_participant(&mut self, info: DeclInfo) -> String {
        let ast = self.participant_ast_id(&info.id);
        let idx = match self.b.by_id.get(&info.id).copied() {
            Some(idx) => {
                let p = &mut self.b.participants[idx];
                p.explicit = true;
                if let Some(label) = &info.label {
                    p.label = label.clone();
                }
                if info.inherited_kind {
                    p.kind = "participant";
                    p.inherited_kind = true;
                } else if let Some(kind) = info.kind
                    && kind != "participant"
                {
                    p.kind = kind;
                    p.inherited_kind = false;
                }
                idx
            }
            None => {
                let label = info.label.clone().unwrap_or_else(|| info.id.clone());
                self.b.participants.push(Participant {
                    id: info.id.clone(),
                    label,
                    kind: info.kind.unwrap_or("participant"),
                    inherited_kind: info.inherited_kind,
                    annotator: None,
                    stereotype: None,
                    color: None,
                    width: None,
                    group_id: None,
                    is_starter: None,
                    explicit: true,
                    created_by: None,
                    ast: ast.clone(),
                });
                let idx = self.b.participants.len() - 1;
                self.b.by_id.insert(info.id.clone(), idx);
                let count = self.b.participants.len();
                let max = self.max_nodes;
                self.check_limit("NODE_LIMIT", count, max, "participants", info.name_span);
                idx
            }
        };
        if let Some(annotator) = &info.annotator {
            self.b.participants[idx].annotator = Some(annotator.clone());
        }
        if let Some(stereotype) = &info.stereotype {
            self.b.participants[idx].stereotype = Some(stereotype.clone());
        }
        if let Some(color) = &info.color {
            self.b.participants[idx].color = Some(color.clone());
        }
        if let Some(width) = info.width {
            self.b.participants[idx].width = Some(width);
        }
        if let Some(group) = &info.group_id {
            self.b.participants[idx].group_id = Some(group.clone());
        }
        if info.is_starter {
            self.mark_starter(idx, info.name_span);
        }
        ast
    }

    fn mark_starter(&mut self, idx: usize, span: Span) {
        let id = self.b.participants[idx].id.clone();
        if let Some(current) = self.b.starter.clone()
            && current != id
        {
            self.warning(
                format!("Starter `{current}` was already declared; `{id}` replaces it."),
                span,
                ZENUML_DUPLICATE_STARTER,
            );
        }
        self.b.participants[idx].is_starter = Some(true);
        self.b.starter = Some(id);
    }

    /// The caller of a top-level statement: the starter, or the implicit one.
    pub(crate) fn top_level_caller(&mut self) -> String {
        if let Some(s) = &self.b.starter {
            return s.clone();
        }
        self.b.has_implicit_starter = true;
        IMPLICIT_STARTER.to_owned()
    }

    fn mark_created(&mut self, id: &str, ast: &str) {
        if let Some(&idx) = self.b.by_id.get(id) {
            let p = &mut self.b.participants[idx];
            if p.created_by.is_none() {
                p.created_by = Some(ast.to_owned());
            }
        }
    }
}

/// A group's header: its label and colour.
#[derive(Default)]
struct GroupHeader {
    label: Option<String>,
    color: Option<String>,
}
