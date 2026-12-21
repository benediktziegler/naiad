// Ported from @mermaid-js/diagram-venn 13.0.0, `src/parser/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Venn lexer: a state machine mirroring the start conditions and rule order of v12's
//! `venn.jison`. It lexes the text v12 lexed (comments and directives cut out, line breaks as
//! LF, each `#name;` entity as an opaque run, each `"` v12 turned into `'` as `'`) and maps
//! each token back to its range in the source. Offsets are UTF-16.
//!
//! The first rule in order wins; the lexer is case-insensitive (ASCII letters only) and each
//! keyword ends in `\b`; the two comment rules come first in both states, and the second
//! (`[^\}]\%\%[^\n]*`) eats the character before a `%%`; `title\s` takes one `\s` of any kind,
//! a line break too; `[^\n]` stops at LF only. In the `bol` state (entered by every run of line
//! breaks) blanks before `text` are `INDENT_TEXT` while indent mode is on (from a `set` or
//! `union` to the next line that starts with anything else), else skipped. Where no rule
//! matches, the lexer writes a one-code-point error token and goes on in the same state.

use naiad_core::parser_kit::{
    HoleKind, QUOTE, SourceOffsets, SourceView, TokenStream, TokenWriter, code_point_end, cu,
    first_hole, is_digit, is_space, is_word, kind, local_offset,
};

use crate::tokens as t;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum S {
    Initial,
    Bol,
}

const LF: u32 = 10;
const CR: u16 = 13;
const DQUOTE: u32 = b'"' as u32;
const PERCENT: u32 = b'%' as u32;
const LBRACE: u32 = b'{' as u32;
const RBRACE: u32 = b'}' as u32;
const LBRACKET: u32 = b'[' as u32;
const RBRACKET: u32 = b']' as u32;
const HASH: u32 = b'#' as u32;
const SEMI: u32 = b';' as u32;
const DOT: u32 = b'.' as u32;
const DASH: u32 = b'-' as u32;
const PLUS: u32 = b'+' as u32;
const COMMA: u32 = b',' as u32;
const COLON: u32 = b':' as u32;
const RPAREN: u32 = b')' as u32;
const UNDERSCORE: u32 = b'_' as u32;

fn lower(c: u32) -> u32 {
    if (65..=90).contains(&c) { c + 32 } else { c }
}

fn is_blank(c: u32) -> bool {
    c == 32 || c == 9
}

fn is_letter(c: u32) -> bool {
    (65..=90).contains(&c) || (97..=122).contains(&c)
}

fn is_hex(c: u32) -> bool {
    is_digit(c) || (65..=70).contains(&c) || (97..=102).contains(&c)
}

/// Not in `[^#\n;]` (a title).
fn is_title_stop(c: u32) -> bool {
    c == HASH || c == LF || c == SEMI
}

/// In `[0-9.]` (a number of `rgb(…)`).
fn is_rgb_digit(c: u32) -> bool {
    is_digit(c) || c == DOT
}

/// Lexes the venn body `src[from…]`; `view` is its source view.
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> TokenStream {
    let mut lexer = VennLexer::new(src, from, view);
    lexer.run();
    let len = src.len();
    lexer.w.finish(len)
}

struct VennLexer<'a> {
    src: &'a [u16],
    /// The text v12 lexed (see the module comment), plus the line break v12 appended.
    text: Vec<u16>,
    /// The length of v12's text without the appended line break.
    len: usize,
    n: usize,
    /// `at[i]` is the view-text offset of `text[i]`, when a CR made the two differ.
    at: Option<Vec<u32>>,
    offsets: Option<SourceOffsets<'a>>,
    view: &'a SourceView,
    hole: usize,
    /// The end of the last token's source range.
    covered: usize,
    w: TokenWriter,
    state: S,
    /// Indent mode: on from a `set` or `union` until a line starts with anything else.
    indent: bool,
    /// Whether anything but blanks, comments and line breaks was scanned: only before that is
    /// bare `venn` lexed as `VENN` (D946); after it, `venn` is an ordinary identifier.
    started: bool,
    p: usize,
    /// The next `"` at or after the last lookup (-2: not looked up; -1: none).
    next_quote: i64,
    /// The next `]` or `"` at or after the last lookup (-2: not looked up).
    next_label_stop: i64,
}

impl<'a> VennLexer<'a> {
    fn new(src: &'a [u16], from: usize, view: &'a SourceView) -> Self {
        let offsets = view.runs.as_deref().map(|r| SourceOffsets::new(r, 0));
        let start = local_offset(view, from);
        let mut lexer = Self {
            src,
            text: Vec::new(),
            len: 0,
            n: 0,
            at: None,
            offsets,
            view,
            hole: first_hole(view, from),
            covered: 0,
            w: TokenWriter::new(8),
            state: S::Initial,
            indent: false,
            started: false,
            p: start,
            next_quote: -2,
            next_label_stop: -2,
        };
        let (text, at) = lexer.v12_text(&view.text, start);
        lexer.at = at;
        lexer.len = text.len();
        let mut text = lexer.placeholders(text);
        text.push(10);
        lexer.n = text.len();
        lexer.text = text;
        lexer.w = TokenWriter::new((lexer.len.saturating_sub(start) >> 2) + 8);
        lexer
    }

    /// `raw` with every CRLF and lone CR as one LF, as v12 had it, and where each character
    /// came from. A CR and an LF that a removed span left side by side are two line ends.
    fn v12_text(&mut self, raw: &[u16], start: usize) -> (Vec<u16>, Option<Vec<u32>>) {
        if !raw[start.min(raw.len())..].contains(&CR) {
            return (raw.to_vec(), None);
        }
        let mut at = Vec::with_capacity(raw.len() + 1);
        let mut out = Vec::with_capacity(raw.len());
        let mut q = 0;
        while q < raw.len() {
            at.push(q as u32);
            if raw[q] != CR {
                out.push(raw[q]);
                q += 1;
                continue;
            }
            out.push(10);
            if q >= start && raw.get(q + 1) == Some(&10) && self.adjacent(q) {
                q += 1;
            }
            q += 1;
        }
        at.push(raw.len() as u32);
        (out, Some(at))
    }

    /// Whether view-text offsets `q` and `q + 1` are next to each other in the source.
    fn adjacent(&mut self, q: usize) -> bool {
        match self.offsets.as_mut() {
            None => true,
            Some(o) => {
                let b = o.source(q + 1);
                let a = o.source(q);
                b == a + 1
            }
        }
    }

    /// `text` with v12's other rewrites, each in place: a `"` that v12's `cleanupText` turned
    /// into `'` reads `'`, and each `#name;` entity reads `ﬂname¶`.
    fn placeholders(&mut self, mut text: Vec<u16>) -> Vec<u16> {
        if self.view.mask.is_some() {
            for (i, c) in text.iter_mut().enumerate() {
                if *c != u16::from(b'"') {
                    continue;
                }
                let s = self.source(i);
                if self
                    .view
                    .mask
                    .as_ref()
                    .and_then(|m| m.get(s))
                    .is_some_and(|&m| m & QUOTE != 0)
                {
                    *c = u16::from(b'\'');
                }
            }
        }
        let mut i = 0;
        while i < text.len() {
            if text[i] == u16::from(b'#') {
                let mut j = i + 1;
                while j < text.len() && is_word(text[j].into()) {
                    j += 1;
                }
                if j > i + 1 && text.get(j) == Some(&u16::from(b';')) {
                    text[i] = 0xfb02;
                    text[j] = 0xb6;
                    i = j + 1;
                    continue;
                }
            }
            i += 1;
        }
        text
    }

    #[inline]
    fn ch(&self, i: usize) -> u32 {
        cu(&self.text, i)
    }

    fn run(&mut self) {
        // v12 trimmed leading blanks (after removing comments) before lexing.
        while self.p < self.len && is_space(self.ch(self.p)) {
            self.p += 1;
        }
        while self.p < self.n {
            let c = self.ch(self.p);
            self.step(c);
        }
        // `<<EOF>>` is in every start condition.
        self.emit(t::EOF, self.len, self.len);
        self.trivia(self.src.len() + 1);
    }

    // --- offsets and output -----------------------------------------------------------------

    fn view_at(&self, i: usize) -> usize {
        match &self.at {
            Some(at) => at.get(i).map_or(0, |&v| v as usize),
            None => i,
        }
    }

    /// The source offset of `text[i]`; the end of the source from the appended line break on.
    fn source(&mut self, i: usize) -> usize {
        if i >= self.len {
            return self.src.len();
        }
        let v = self.view_at(i);
        match self.offsets.as_mut() {
            Some(o) => o.source(v),
            None => v,
        }
    }

    /// The source offset just past the last source character of `text[i]` (a CRLF's LF).
    fn source_end(&mut self, i: usize) -> usize {
        let v = self.view_at(i + 1) - 1;
        (match self.offsets.as_mut() {
            Some(o) => o.source(v),
            None => v,
        }) + 1
    }

    /// Writes the removed spans that start before `at` as trivia; a dropped `;` no token's
    /// range took is a `Space` token of its own.
    fn trivia(&mut self, at: usize) {
        let hs = &self.view.holes;
        while let Some(h) = hs.get(self.hole) {
            if h.start >= at {
                break;
            }
            match h.kind {
                HoleKind::Comment => self.w.push(kind::COMMENT, h.start, h.end),
                HoleKind::Directive => self.w.push(kind::DIRECTIVE, h.start, h.end),
                HoleKind::Drop => {
                    if h.start >= self.covered {
                        self.w.push(kind::SPACE, h.start, h.end);
                    }
                }
            }
            self.hole += 1;
        }
    }

    /// Writes the token `text[s, end)` with its source range and moves to `end`.
    fn emit(&mut self, k: u16, s: usize, end: usize) {
        let a = self.source(s);
        let last = end.min(self.len);
        let mut b = if last > s {
            self.source_end(last - 1)
        } else {
            a
        };
        if !self.view.holes.is_empty() {
            self.trivia(a);
            if b > a {
                b = self.drop_at(b);
            }
        }
        self.w.push(k, a, b);
        if b > self.covered {
            self.covered = b;
        }
        self.p = end;
    }

    /// The end of the `;` v12 dropped at `b`, which belongs to the token before it; else `b`.
    fn drop_at(&self, b: usize) -> usize {
        let hs = &self.view.holes;
        let mut k = self.hole;
        while k < hs.len() && hs[k].start < b {
            k += 1;
        }
        match hs.get(k) {
            Some(h) if h.start == b && h.kind == HoleKind::Drop => h.end,
            _ => b,
        }
    }

    // --- scans ------------------------------------------------------------------------------

    /// The end of the run of `[ \t]` from `q`.
    fn blanks(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && is_blank(self.ch(j)) {
            j += 1;
        }
        j
    }

    /// The end of the run of `\s` from `q`.
    fn spaces(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && is_space(self.ch(j)) {
            j += 1;
        }
        j
    }

    /// The first LF at or after `q` (the appended one at the latest).
    fn line_end(&self, q: usize) -> usize {
        let mut e = q;
        while e < self.n && self.ch(e) != LF {
            e += 1;
        }
        e
    }

    /// The first `"` at or after `q`, or -1. `q` never decreases between calls.
    fn quote(&mut self, q: usize) -> i64 {
        let mut e = self.next_quote;
        if e == -2 || (e != -1 && e < q as i64) {
            e = self.text[q.min(self.n)..]
                .iter()
                .position(|&c| u32::from(c) == DQUOTE)
                .map_or(-1, |i| (q + i) as i64);
            self.next_quote = e;
        }
        e
    }

    /// The first `]` or `"` at or after `q`, or the end. `q` never decreases between calls.
    fn label_stop(&mut self, q: usize) -> usize {
        let mut e = self.next_label_stop;
        if e == -2 || e < q as i64 {
            let mut k = q;
            while k < self.n {
                let c = self.ch(k);
                if c == RBRACKET || c == DQUOTE {
                    break;
                }
                k += 1;
            }
            e = k as i64;
            self.next_label_stop = e;
        }
        e as usize
    }

    /// Whether the case-insensitive literal `word` (lower case) is at `q`.
    fn literal(&self, word: &str, q: usize) -> bool {
        if q + word.len() > self.n {
            return false;
        }
        word.bytes()
            .enumerate()
            .all(|(k, b)| lower(self.ch(q + k)) == u32::from(b))
    }

    /// Whether the keyword `word` (lower case) is at `q`, followed by `\b`.
    fn keyword(&self, word: &str, q: usize) -> bool {
        self.literal(word, q) && !is_word(self.ch(q + word.len()))
    }

    // --- rules ------------------------------------------------------------------------------

    fn step(&mut self, c: u32) {
        let p = self.p;
        let d = self.ch(p + 1);
        // `\%\%(?!\{)[^\n]*`, then `[^\}]\%\%[^\n]*` (it eats the character before the `%%`).
        if (c == PERCENT && d == PERCENT && self.ch(p + 2) != LBRACE)
            || (c != RBRACE && d == PERCENT && self.ch(p + 2) == PERCENT)
        {
            let e = self.line_end(p + 1);
            return self.emit(kind::COMMENT, p, e);
        }
        if self.state == S::Bol && self.bol(c) {
            return;
        }
        // `[\n\r]+` (CRs are LFs by now) enters `bol`.
        if c == LF {
            let mut e = p + 1;
            while self.ch(e) == LF {
                e += 1;
            }
            self.emit(kind::NEWLINE, p, e);
            self.state = S::Bol;
            return;
        }
        // `\%\%[^\n]*`: a `%%{` the first comment rule left.
        if c == PERCENT && d == PERCENT {
            let e = self.line_end(p + 2);
            return self.emit(kind::COMMENT, p, e);
        }
        // `[ \t]+`: skipped.
        if is_blank(c) {
            self.p = self.blanks(p);
            return;
        }
        if !self.word(c) && !self.punctuation(c) {
            let e = code_point_end(&self.text, p);
            self.emit(kind::ERROR, p, e);
        }
        self.started = true;
    }

    /// The `<bol>` rules. False when none applies (a line break).
    fn bol(&mut self, c: u32) -> bool {
        let p = self.p;
        if is_blank(c) {
            let b = self.blanks(p);
            // `[ \t]+(?=text\b)` with indent mode on: INDENT_TEXT, and the `text` returns
            // nothing.
            if self.indent && self.keyword("text", b) {
                self.emit(t::INDENT_TEXT, p, b);
                self.emit(t::INDENT_TEXT_KEYWORD, b, b + 4);
                self.state = S::Initial;
                return true;
            }
            self.p = b;
            return true;
        }
        if c == LF {
            return false;
        }
        // `[^ \t\n\r]`: indent mode off, back to INITIAL, nothing consumed (jison's `unput`).
        self.indent = false;
        self.state = S::Initial;
        true
    }

    /// The keyword and word rules, in jison's order. False when none matches.
    fn word(&mut self, c: u32) -> bool {
        let p = self.p;
        if self.keywords(c) {
            return true;
        }
        if c == LBRACKET {
            return self.label();
        }
        let num = self.numeric(c);
        if num > p {
            self.emit(t::NUMERIC, p, num);
            return true;
        }
        if c == HASH {
            return self.hex();
        }
        if lower(c) == 0x72 && self.rgb() {
            return true;
        }
        // `[A-Za-z_][A-Za-z0-9\-_]*`.
        if is_letter(c) || c == UNDERSCORE {
            let mut e = p + 1;
            while is_word(self.ch(e)) || self.ch(e) == DASH {
                e += 1;
            }
            self.emit(t::IDENTIFIER, p, e);
            return true;
        }
        false
    }

    /// `"title"\s[^#\n;]+`, then the keywords, each with `\b`.
    fn keywords(&mut self, c: u32) -> bool {
        let p = self.p;
        let lc = lower(c);
        if lc == 0x74
            && self.literal("title", p)
            && is_space(self.ch(p + 5))
            && p + 6 < self.n
            && !is_title_stop(self.ch(p + 6))
        {
            let mut e = p + 7;
            while e < self.n && !is_title_stop(self.ch(e)) {
                e += 1;
            }
            self.emit(t::TITLE, p, e);
            return true;
        }
        if lc == 0x76 && self.venn_header(p) {
            return true;
        }
        if lc == 0x73 && self.keyword("set", p) {
            self.indent = true;
            return self.token(t::SET, 3);
        }
        if lc == 0x75 && self.keyword("union", p) {
            self.indent = true;
            return self.token(t::UNION, 5);
        }
        if lc == 0x74 && self.keyword("text", p) {
            return self.token(t::TEXT, 4);
        }
        if lc == 0x73 && self.keyword("style", p) {
            return self.token(t::STYLE, 5);
        }
        false
    }

    /// `venn-beta`, or bare `venn` before the first non-trivia token (D946).
    fn venn_header(&mut self, p: usize) -> bool {
        if self.keyword("venn-beta", p) {
            return self.token(t::VENN, 9);
        }
        !self.started && self.keyword("venn", p) && self.ch(p + 4) != DASH && self.token(t::VENN, 4)
    }

    /// `\[\"[^\"]*\"\]`, then `\[[^\]\"]+\]`, at a `[`.
    fn label(&mut self) -> bool {
        let p = self.p;
        if self.ch(p + 1) == DQUOTE {
            let q = self.quote(p + 2);
            if q == -1 || self.ch(q as usize + 1) != RBRACKET {
                return false;
            }
            self.emit(t::QUOTED_LABEL, p, q as usize + 2);
            return true;
        }
        let e = self.label_stop(p + 1);
        if e == p + 1 || self.ch(e) != RBRACKET {
            return false;
        }
        self.emit(t::LABEL, p, e + 1);
        true
    }

    /// `\#[0-9a-fA-F]{3,8}`, at a `#`.
    fn hex(&mut self) -> bool {
        let p = self.p;
        let mut e = p + 1;
        while e < p + 9 && is_hex(self.ch(e)) {
            e += 1;
        }
        if e < p + 4 {
            return false;
        }
        self.emit(t::HEX_COLOR, p, e);
        true
    }

    /// `rgba(…)` with four numbers, then `rgb(…)` with three, at an `r`.
    fn rgb(&mut self) -> bool {
        let p = self.p;
        let four = self.literal("rgba(", p);
        if !four && !self.literal("rgb(", p) {
            return false;
        }
        let e = if four {
            self.numbers(p + 5, 4)
        } else {
            self.numbers(p + 4, 3)
        };
        let Some(e) = e else { return false };
        self.emit(if four { t::RGBA_COLOR } else { t::RGB_COLOR }, p, e);
        true
    }

    /// `"[^"]*"`, `,` and `:`. False when none matches.
    fn punctuation(&mut self, c: u32) -> bool {
        let p = self.p;
        if c == DQUOTE {
            let q = self.quote(p + 1);
            if q == -1 {
                return false;
            }
            self.emit(t::STRING, p, q as usize + 1);
            return true;
        }
        if c == COMMA {
            return self.token(t::COMMA, 1);
        }
        if c == COLON {
            return self.token(t::COLON, 1);
        }
        false
    }

    /// Writes a token of `length` code units at `p`.
    fn token(&mut self, k: u16, length: usize) -> bool {
        self.emit(k, self.p, self.p + length);
        true
    }

    /// The end of `(\.\d+)?` at `at`.
    fn fraction(&self, at: usize) -> usize {
        if self.ch(at) == DOT && is_digit(self.ch(at + 1)) {
            self.digits(at + 2)
        } else {
            at
        }
    }

    fn digits(&self, from: usize) -> usize {
        let mut e = from;
        while is_digit(self.ch(e)) {
            e += 1;
        }
        e
    }

    /// The end of `[+-]?(\d+(\.\d+)?|\.\d+)` at `p`, or `p`.
    fn numeric(&self, c: u32) -> usize {
        let p = self.p;
        let start = if c == PLUS || c == DASH { p + 1 } else { p };
        if is_digit(self.ch(start)) {
            return self.fraction(self.digits(start));
        }
        let e = self.fraction(start);
        if e > start { e } else { p }
    }

    /// The end of `count` numbers `\s*[0-9.]+\s*` separated by `,` and closed by `)`, from
    /// `from` (just past `rgb(` or `rgba(`).
    fn numbers(&self, from: usize, count: usize) -> Option<usize> {
        let mut q = from;
        for k in 0..count {
            q = self.spaces(q);
            if !is_rgb_digit(self.ch(q)) {
                return None;
            }
            while is_rgb_digit(self.ch(q)) {
                q += 1;
            }
            q = self.spaces(q);
            let sep = self.ch(q);
            if sep != if k == count - 1 { RPAREN } else { COMMA } {
                return None;
            }
            q += 1;
        }
        Some(q)
    }
}
