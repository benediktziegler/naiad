// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/parser/lexer.ts` (the hand-written
// linear-time lexer), with the character classes of `@mermaid-js/core/parser-kit`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The ZenUML lexer: the token rules of `grammar/zenuml.ebnf`, with no backtracking. It works on
//! UTF-16 code units, as upstream reads the source, and skips blanks and paren spaces without
//! emitting tokens for them (upstream's `emit` without a kind).

use std::collections::HashMap;

use naiad_core::parser_kit::{
    TokenStream, TokenWriter, code_point_end, cu, is_unicode_letter, kind, string,
};

use crate::tokens::*;

const C_TAB: u32 = 9;
const C_LF: u32 = 10;
const C_CR: u32 = 13;
const C_SPACE: u32 = 32;
const C_BANG: u32 = 33;
const C_DQUOTE: u32 = 34;
const C_HASH: u32 = 35;
const C_DOLLAR: u32 = 36;
const C_PERCENT: u32 = 37;
const C_LPAREN: u32 = 40;
const C_RPAREN: u32 = 41;
const C_STAR: u32 = 42;
const C_PLUS: u32 = 43;
const C_COMMA: u32 = 44;
const C_DASH: u32 = 45;
const C_DOT: u32 = 46;
const C_SLASH: u32 = 47;
const C_COLON: u32 = 58;
const C_SEMI: u32 = 59;
const C_LT: u32 = 60;
const C_EQUALS: u32 = 61;
const C_GT: u32 = 62;
const C_AT: u32 = 64;
const C_BACKSLASH: u32 = 92;
const C_UNDERSCORE: u32 = 95;
const C_LBRACKET: u32 = 91;
const C_RBRACKET: u32 = 93;
const LBRACE_C: u32 = 123;
const RBRACE_C: u32 = 125;

/// Words the lexer reads as keywords. Upstream looks them up in a plain object, so the names
/// every object inherits (`constructor`, `toString`, …) find a value there and make a token of
/// kind 0 (end of input). This table keeps that behaviour.
const INHERITED: &[&str] = &[
    "constructor",
    "__proto__",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
];

const WRAPPERS: &[&str] = &["@startuml", "@enduml", "@startzenuml", "@endzenuml"];

/// Where a line-bound token ends: a title's text, an asynchronous message's text.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LineMode {
    TitleText,
    AsyncMsg,
}

fn is_blank(c: u32) -> bool {
    c == C_SPACE || c == C_TAB
}

fn is_letter(c: u32) -> bool {
    (65..=90).contains(&c) || (97..=122).contains(&c)
}

fn is_digit(c: u32) -> bool {
    (48..=57).contains(&c)
}

fn is_hex(c: u32) -> bool {
    is_digit(c) || (65..=70).contains(&c) || (97..=102).contains(&c)
}

fn is_ident_start(c: u32) -> bool {
    is_letter(c) || c == C_UNDERSCORE || c == C_DOLLAR || is_unicode_letter(c)
}

fn is_ident_part(c: u32) -> bool {
    is_ident_start(c) || is_digit(c)
}

fn is_annotator_part(c: u32) -> bool {
    is_letter(c) || is_digit(c) || c == C_UNDERSCORE || c == C_DASH
}

/// The offset of the first `\n` or `\r` at or after `at`, or the end of `src`.
pub(crate) fn line_end(src: &[u16], at: usize) -> usize {
    let mut i = at;
    while i < src.len() {
        let c = cu(src, i);
        if c == C_LF || c == C_CR {
            break;
        }
        i += 1;
    }
    i
}

/// The length of the line break at `at`: 2 for `\r\n`, 1 for `\n` or `\r`, else 0.
pub(crate) fn newline_at(src: &[u16], at: usize) -> usize {
    match cu(src, at) {
        C_LF => 1,
        C_CR => {
            if cu(src, at + 1) == C_LF {
                2
            } else {
                1
            }
        }
        _ => 0,
    }
}

/// The first offset at or after `at` whose character is not in `pred`.
pub(crate) fn scan_while(src: &[u16], at: usize, pred: fn(u32) -> bool) -> usize {
    let mut i = at;
    while i < src.len() && pred(cu(src, i)) {
        i += 1;
    }
    i
}

/// The offset of `lit` in `src` at or after `from`.
fn index_of(src: &[u16], lit: &str, from: usize) -> Option<usize> {
    naiad_core::parser_kit::index_of(src, lit, from)
}

/// `//` or `%%` cut at the first `%%` on the line, or at the line end.
fn comment_or_line_end(src: &[u16], i: usize) -> usize {
    let stop = line_end(src, i);
    match index_of(src, "%%", i) {
        Some(at) if at < stop => at,
        _ => stop,
    }
}

/// Where an `accTitle:` or `accDescr:` (or `accDescr { … }`) statement ends, or `None`.
fn accessibility_end(src: &[u16], i: usize, is_descr: bool) -> Option<usize> {
    let j = scan_while(src, i, is_blank);
    let c = cu(src, j);
    if c == C_COLON {
        return Some(comment_or_line_end(src, j + 1));
    }
    if !is_descr || c != LBRACE_C {
        return None;
    }
    Some(
        match naiad_core::parser_kit::index_of_unit(src, b'}' as u16, j + 1) {
            None => src.len(),
            Some(close) => close + 1,
        },
    )
}

/// Where a `"…"` string starting at `open` ends: at its closing quote, or the end of its line.
/// `\x` and doubled quotes are escapes inside a non-empty string.
fn string_end(src: &[u16], open: usize) -> usize {
    let limit = line_end(src, open);
    let mut pos = open + 1;
    while pos < limit {
        let ch = cu(src, pos);
        if ch == C_BACKSLASH {
            pos += 1;
        } else if ch == C_DQUOTE {
            if pos > open + 1 && cu(src, pos + 1) == C_DQUOTE {
                pos += 1;
            } else {
                return pos + 1;
            }
        }
        pos += 1;
    }
    limit
}

fn block_comment_end(src: &[u16], i: usize) -> usize {
    match index_of(src, "*/", i + 2) {
        None => src.len(),
        Some(close) => close + 2,
    }
}

/// The end of a `[name]` shortcode on one line that a name follows (`[rocket]Prod`, `[x] q`).
/// ZenUML reads brackets only there, so any other `[` stays an error.
fn emoji_end(src: &[u16], pos: usize) -> Option<usize> {
    let mut i = pos + 1;
    while i < src.len() {
        let c = cu(src, i);
        if c == C_RBRACKET {
            break;
        }
        if c == C_LBRACKET || c == C_LF || c == C_CR {
            return None;
        }
        i += 1;
    }
    if i >= src.len() || i == pos + 1 {
        return None;
    }
    let end = i + 1;
    let mut next = end;
    while cu(src, next) == C_SPACE || cu(src, next) == C_TAB {
        next += 1;
    }
    let c = cu(src, next);
    (is_ident_start(c) || c == C_DQUOTE).then_some(end)
}

/// JavaScript's `\s` for one UTF-16 code unit.
fn js_space(c: u32) -> bool {
    matches!(
        c,
        9 | 10
            | 11
            | 12
            | 13
            | 32
            | 0xa0
            | 0x1680
            | 0x2028
            | 0x2029
            | 0x202f
            | 0x205f
            | 0x3000
            | 0xfeff
    ) || (0x2000..=0x200a).contains(&c)
}

fn ident_end(src: &[u16], i: usize) -> usize {
    let mut j = i;
    while j < src.len() {
        let c = cu(src, j);
        if is_ident_part(c) || (c == C_DASH && is_ident_part(cu(src, j + 1))) {
            j += 1;
        } else {
            break;
        }
    }
    j
}

/// A `#HEX` (three to eight digits) or `#name` colour starting at `i`.
fn color_end(src: &[u16], i: usize) -> Option<usize> {
    let hex_end = scan_while(src, i + 1, is_hex);
    let hex_len = hex_end - (i + 1);
    if (3..=8).contains(&hex_len) && !is_ident_part(cu(src, hex_end)) {
        return Some(hex_end);
    }
    let name_end = scan_while(src, i + 1, is_letter);
    if name_end > i + 1 && !is_ident_part(cu(src, name_end)) {
        return Some(name_end);
    }
    None
}

/// A number, or an identifier that starts with digits (`1st`).
fn number_or_digit_ident(src: &[u16], i: usize) -> (u16, usize) {
    let digits_end = scan_while(src, i, is_digit);
    if is_ident_start(cu(src, digits_end)) {
        return (IDENT, ident_end(src, digits_end));
    }
    if cu(src, digits_end) == C_DOT && is_digit(cu(src, digits_end + 1)) {
        return (NUMBER, scan_while(src, digits_end + 1, is_digit));
    }
    (NUMBER, digits_end)
}

/// Whether `title` ending at `end` starts a diagram title line (`title Demo`). A bare `title`
/// line is an empty title, as in ZenUML.
fn is_title_line(src: &[u16], end: usize) -> bool {
    let next = scan_while(src, end, is_blank);
    if next >= src.len() {
        return true;
    }
    let c = cu(src, next);
    if c == C_LF || c == C_CR {
        return true;
    }
    if next == end {
        return false;
    }
    if matches!(c, C_EQUALS | C_DOT | C_LPAREN | C_COLON) {
        return false;
    }
    if c != C_DASH {
        return true;
    }
    let after_dash = cu(src, next + 1);
    after_dash != C_GT && after_dash != C_DASH
}

/// The end of an async message's text: its line, or before the `}` that closes an open block.
fn async_text_end(src: &[u16], i: usize, brace_depth: usize) -> usize {
    let stop = line_end(src, i);
    if brace_depth == 0 {
        return stop;
    }
    let mut j = i;
    let mut inner = 0usize;
    while j < stop {
        let c = cu(src, j);
        if c == LBRACE_C {
            inner += 1;
        } else if c == RBRACE_C {
            if inner == 0 {
                break;
            }
            inner -= 1;
        }
        j += 1;
    }
    while j > i && is_blank(cu(src, j - 1)) {
        j -= 1;
    }
    j
}

/// The keyword kind of `word`, or `None` for an identifier.
fn keyword(word: &str) -> Option<u16> {
    Some(match word {
        "zenuml" => HEADER,
        "as" => AS,
        "group" => GROUP,
        "new" => NEW,
        "return" => RETURN,
        "if" => IF,
        "else" => ELSE,
        "while" => WHILE,
        "for" => FOR,
        "forEach" | "foreach" => FOR_EACH,
        "loop" => LOOP,
        "opt" => OPT,
        "par" => PAR,
        "try" => TRY,
        "catch" => CATCH,
        "finally" => FINALLY,
        "critical" => CRITICAL,
        "section" | "frame" => SECTION,
        "ref" => REF,
        "const" | "readonly" | "static" | "await" => MODIFIER,
        "true" | "false" | "null" | "nil" => LITERAL,
        _ => return None,
    })
}

struct Lexer<'a> {
    src: &'a [u16],
    paren_depth: usize,
    brace_depth: usize,
    line_mode: Option<LineMode>,
    at_line_start: bool,
    directive_end: HashMap<usize, usize>,
    stereotype_line_end: isize,
    stereotype_close: isize,
    w: TokenWriter,
}

impl Lexer<'_> {
    fn emit(&mut self, start: usize, end: usize, kind: u16) -> usize {
        self.w.push(kind, start, end);
        end
    }

    fn step(&mut self, pos: usize) -> usize {
        let ch = cu(self.src, pos);
        if let Some(mode) = self.line_mode {
            return self.step_line_mode(pos, ch, mode);
        }
        if let Some(end) = self.step_whitespace(pos, ch) {
            return end;
        }
        let line_start = self.at_line_start;
        self.at_line_start = false;
        self.step_code(pos, ch, line_start)
    }

    fn step_whitespace(&mut self, pos: usize, ch: u32) -> Option<usize> {
        if is_blank(ch) {
            return Some(scan_while(self.src, pos, is_blank));
        }
        let nl = newline_at(self.src, pos);
        if nl == 0 {
            return None;
        }
        self.at_line_start = true;
        Some(self.emit(pos, pos + nl, kind::NEWLINE))
    }

    fn step_line_mode(&mut self, pos: usize, ch: u32, mode: LineMode) -> usize {
        let nl = newline_at(self.src, pos);
        if nl > 0 {
            self.line_mode = None;
            self.at_line_start = true;
            return self.emit(pos, pos + nl, kind::NEWLINE);
        }
        if is_blank(ch) {
            return scan_while(self.src, pos, is_blank);
        }
        if mode == LineMode::AsyncMsg && ch == RBRACE_C && self.brace_depth > 0 {
            self.line_mode = None;
            self.brace_depth -= 1;
            return self.emit(pos, pos + 1, RBRACE);
        }
        self.line_mode = None;
        if mode == LineMode::TitleText {
            let end = line_end(self.src, pos);
            self.emit(pos, end, TITLE_TEXT)
        } else {
            let end = async_text_end(self.src, pos, self.brace_depth);
            self.emit(pos, end, ASYNC_TEXT)
        }
    }

    fn step_code(&mut self, pos: usize, ch: u32, line_start: bool) -> usize {
        if let Some(end) = self.scan_comments_or_directives(pos, ch) {
            return end;
        }
        if let Some(end) = self.scan_special_prefixes(pos, ch, line_start) {
            return end;
        }
        if let Some(end) = self.scan_punctuation_or_ops(pos, ch) {
            return end;
        }
        if ch == C_DQUOTE {
            let end = string_end(self.src, pos);
            return self.emit(pos, end, STRING);
        }
        if is_digit(ch) {
            let (k, end) = number_or_digit_ident(self.src, pos);
            return self.emit(pos, end, k);
        }
        if is_ident_start(ch) {
            return self.scan_word(pos, line_start);
        }
        let end = code_point_end(self.src, pos);
        self.emit(pos, end, kind::ERROR)
    }

    fn scan_comments_or_directives(&mut self, pos: usize, ch: u32) -> Option<usize> {
        if ch == C_PERCENT && cu(self.src, pos + 1) == C_PERCENT {
            return Some(match self.directive_end.get(&pos).copied() {
                Some(end) => self.emit(pos, end, kind::DIRECTIVE),
                None => {
                    let end = line_end(self.src, pos);
                    self.emit(pos, end, kind::COMMENT)
                }
            });
        }
        if ch != C_SLASH {
            return None;
        }
        match cu(self.src, pos + 1) {
            C_SLASH => {
                let end = line_end(self.src, pos);
                Some(self.emit(pos, end, ZEN_COMMENT))
            }
            C_STAR => {
                let end = block_comment_end(self.src, pos);
                Some(self.emit(pos, end, kind::COMMENT))
            }
            _ => None,
        }
    }

    fn scan_special_prefixes(&mut self, pos: usize, ch: u32, line_start: bool) -> Option<usize> {
        match ch {
            C_EQUALS => self.scan_divider(pos, line_start),
            C_LT => self.scan_stereotype(pos),
            C_AT => self.scan_annotator(pos),
            C_HASH => self.scan_color(pos),
            C_LBRACKET => self.scan_emoji(pos),
            _ => None,
        }
    }

    fn scan_divider(&mut self, pos: usize, line_start: bool) -> Option<usize> {
        if !line_start || self.paren_depth > 0 || cu(self.src, pos + 1) != C_EQUALS {
            return None;
        }
        let end = line_end(self.src, pos);
        Some(self.emit(pos, end, DIVIDER))
    }

    fn scan_stereotype(&mut self, pos: usize) -> Option<usize> {
        if cu(self.src, pos + 1) != C_LT {
            return None;
        }
        // A run of '<' without a matching delimiter must scan the line only once.
        let open = (pos + 2) as isize;
        if pos as isize >= self.stereotype_line_end {
            self.stereotype_line_end = line_end(self.src, pos) as isize;
            self.stereotype_close = pos as isize;
        }
        if self.stereotype_close < open {
            let mut at = open;
            while at < self.stereotype_line_end
                && !(cu(self.src, at as usize) == C_GT && cu(self.src, at as usize + 1) == C_GT)
            {
                at += 1;
            }
            self.stereotype_close = at;
        }
        if self.stereotype_close < self.stereotype_line_end && self.stereotype_close > open {
            return Some(self.emit(pos, self.stereotype_close as usize + 2, STEREOTYPE));
        }
        let mut next = open;
        while next < self.stereotype_line_end && js_space(cu(self.src, next as usize)) {
            next += 1;
        }
        (next == self.stereotype_line_end).then(|| self.emit(pos, open as usize, STEREOTYPE))
    }

    fn scan_annotator(&mut self, pos: usize) -> Option<usize> {
        let next = cu(self.src, pos + 1);
        if !is_letter(next) && next != C_UNDERSCORE {
            return None;
        }
        let end = scan_while(self.src, pos + 1, is_annotator_part);
        let word = string(&self.src[pos..end]).to_ascii_lowercase();
        let k = if WRAPPERS.contains(&word.as_str()) {
            WRAPPER
        } else {
            ANNOTATOR
        };
        Some(self.emit(pos, end, k))
    }

    fn scan_emoji(&mut self, pos: usize) -> Option<usize> {
        let end = emoji_end(self.src, pos)?;
        Some(self.emit(pos, end, EMOJI))
    }

    fn scan_color(&mut self, pos: usize) -> Option<usize> {
        let end = color_end(self.src, pos)?;
        Some(self.emit(pos, end, COLOR))
    }

    fn scan_punctuation_or_ops(&mut self, pos: usize, ch: u32) -> Option<usize> {
        let next = cu(self.src, pos + 1);
        if ch == C_DASH && next == C_DASH && cu(self.src, pos + 2) == C_GT {
            return Some(self.emit(pos, pos + 3, RETURN_ARROW));
        }
        if ch == C_DASH && next == C_GT {
            return Some(self.emit(pos, pos + 2, ARROW));
        }
        if self.two_char_op(pos, ch, next) {
            return Some(self.emit(pos, pos + 2, OP));
        }
        self.scan_single_punctuation(pos, ch)
    }

    fn two_char_op(&self, pos: usize, ch: u32, next: u32) -> bool {
        if pos + 2 > self.src.len() {
            return false;
        }
        matches!(
            (ch, next),
            (C_EQUALS, C_EQUALS)
                | (C_BANG, C_EQUALS)
                | (C_LT, C_EQUALS)
                | (C_GT, C_EQUALS)
                | (0x26, 0x26)
                | (0x7c, 0x7c)
        )
    }

    fn scan_single_punctuation(&mut self, pos: usize, ch: u32) -> Option<usize> {
        let k = match ch {
            C_DOT => DOT,
            C_COMMA => COMMA,
            C_SEMI => SEMI,
            C_EQUALS => EQUALS,
            C_LT | C_GT | C_BANG | C_PLUS | C_DASH | C_STAR | C_SLASH | C_PERCENT => OP,
            LBRACE_C => return Some(self.emit_brace(pos, true)),
            RBRACE_C => return Some(self.emit_brace(pos, false)),
            C_LPAREN => return Some(self.emit_paren(pos, true)),
            C_RPAREN => return Some(self.emit_paren(pos, false)),
            C_COLON => {
                if self.paren_depth == 0 {
                    self.line_mode = Some(LineMode::AsyncMsg);
                }
                COLON
            }
            _ => return None,
        };
        Some(self.emit(pos, pos + 1, k))
    }

    fn emit_brace(&mut self, pos: usize, open: bool) -> usize {
        if open {
            self.brace_depth += 1;
        } else if self.brace_depth > 0 {
            self.brace_depth -= 1;
        }
        self.emit(pos, pos + 1, if open { LBRACE } else { RBRACE })
    }

    fn emit_paren(&mut self, pos: usize, open: bool) -> usize {
        if open {
            self.paren_depth += 1;
        } else if self.paren_depth > 0 {
            self.paren_depth -= 1;
        }
        self.emit(pos, pos + 1, if open { LPAREN } else { RPAREN })
    }

    fn scan_word(&mut self, pos: usize, line_start: bool) -> usize {
        let end = ident_end(self.src, pos);
        let word = string(&self.src[pos..end]);
        if self.paren_depth == 0
            && let Some(stop) = self.scan_line_word(pos, end, &word, line_start)
        {
            return stop;
        }
        let k = if INHERITED.contains(&word.as_str()) {
            kind::EOF
        } else {
            keyword(&word).unwrap_or(IDENT)
        };
        self.emit(pos, end, k)
    }

    fn scan_line_word(
        &mut self,
        pos: usize,
        end: usize,
        word: &str,
        line_start: bool,
    ) -> Option<usize> {
        if word == "accTitle" || word == "accDescr" {
            let stop = accessibility_end(self.src, end, word == "accDescr")?;
            let k = if word == "accTitle" {
                ACC_TITLE
            } else {
                ACC_DESCR
            };
            return Some(self.emit(pos, stop, k));
        }
        if line_start && word == "title" && is_title_line(self.src, end) {
            self.line_mode = Some(LineMode::TitleText);
            return Some(self.emit(pos, end, TITLE));
        }
        None
    }
}

/// Lexes the ZenUML source `src` from `from` (typically the body's start), with the directive
/// ranges (UTF-16 offsets) that are trivia.
pub(crate) fn lex(src: &[u16], from: usize, directives: &[(usize, usize)]) -> TokenStream {
    let mut lexer = Lexer {
        src,
        paren_depth: 0,
        brace_depth: 0,
        line_mode: None,
        at_line_start: true,
        directive_end: directives.iter().copied().collect(),
        stereotype_line_end: -1,
        stereotype_close: -1,
        w: TokenWriter::new(src.len() / 4),
    };
    let mut pos = from;
    while pos < src.len() {
        pos = lexer.step(pos);
    }
    lexer.w.finish(src.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(s: &str) -> Vec<u16> {
        let u: Vec<u16> = s.encode_utf16().collect();
        let t = lex(&u, 0, &[]);
        t.kind
    }

    #[test]
    fn lexes_a_message() {
        let k = kinds("A->B: hi");
        assert_eq!(k, vec![IDENT, ARROW, IDENT, COLON, ASYNC_TEXT, kind::EOF]);
    }

    #[test]
    fn inherited_names_are_end_tokens() {
        let k = kinds("constructor");
        assert_eq!(k, vec![kind::EOF, kind::EOF]);
    }
}
