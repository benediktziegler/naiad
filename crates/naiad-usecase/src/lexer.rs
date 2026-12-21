// Ported from @mermaid-js/diagram-usecase 13.0.0, `src/parser/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Use case lexer: the token rules of v12's Chevrotain lexer, in its order and with its three
//! modes (default, `jsonBody`, `stereotype`).
//!
//! Chevrotain facts it reproduces: the first rule in order wins, except that a keyword gives
//! way to `IDENTIFIER` when the `\w` run there is longer (`actors`), and `IDENTIFIER` gives way
//! to `NUMBER` when that is longer (`1.5px`). Where no rule matches it writes one `Error` token
//! over the characters up to the next offset where one does, and goes on.
//!
//! It lexes the text v12 lexed: the source view's text from the first non-blank on, with CRLF
//! and CR as LF, tag quotes as `'`, every `#name;` / `#123;` as `encodeEntities`'s placeholder
//! (`ﬂ°name¶ß`, `ﬂ°°123¶ß`), and the `\n` v12 appended. Each of its characters maps back to a
//! source range. Every scan is linear in the text. Offsets are UTF-16.

use naiad_core::parser_kit::{
    HoleKind, QUOTE, SourceOffsets, SourceView, first_hole, is_space, is_word, kind, local_offset,
};

use crate::tokens as t;

/// `kind` of a rule that matched and writes no token (`HWS`).
const SKIP: u16 = u16::MAX;

const LF: u16 = 10;
const CR: u16 = 13;
const TAB: u16 = 9;
const SPACE: u16 = 32;
const TILDE: u16 = 126;

fn b(c: u8) -> u16 {
    u16::from(c)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Default,
    Json,
    Stereotype,
}

/// The lexed tokens, without the spans v12 removed before lexing, and the text v12 lexed.
pub struct Lexed {
    /// Kinds; the last is `EOF`.
    pub kind: Vec<u16>,
    /// Source ranges (UTF-16).
    pub start: Vec<u32>,
    /// Source range ends.
    pub end: Vec<u32>,
    /// Offsets into [`Lexed::text`].
    pub at: Vec<u32>,
    /// Ends in [`Lexed::text`].
    pub to: Vec<u32>,
    /// The text v12 lexed, the appended line break included.
    pub text: Vec<u16>,
    /// The source offset of each text unit.
    pub starts: Vec<u32>,
}

impl Lexed {
    /// The source offset of `text[k]` (the source's end past the text).
    pub fn source(&self, k: usize) -> usize {
        self.starts
            .get(k)
            .map_or(self.starts.last().copied().unwrap_or(0) as usize, |&s| {
                s as usize
            })
    }
}

fn is_blank(c: u16) -> bool {
    c == SPACE || c == TAB
}

fn is_letter(c: u16) -> bool {
    (65..=90).contains(&c) || (97..=122).contains(&c)
}

fn is_digit(c: u16) -> bool {
    (48..=57).contains(&c)
}

fn is_hex(c: u16) -> bool {
    is_digit(c) || (65..=70).contains(&c) || (97..=102).contains(&c)
}

fn word(c: u16) -> bool {
    is_word(u32::from(c))
}

/// `[!#$&*+/=?^_|~]`: `CSS_PUNCTUATION`.
fn is_css_punctuation(c: u16) -> bool {
    c < 128 && b"!#$&*+/=?^_|~".contains(&(c as u8))
}

/// `;`, `<`, `>`, a backslash or a backtick: `LABEL_PUNCTUATION`.
fn is_label_punctuation(c: u16) -> bool {
    c < 128 && b";<>\\`".contains(&(c as u8))
}

/// `[^\t\n\r !-~]`: a `LABEL_SYMBOL` character.
fn is_symbol(c: u16) -> bool {
    !(c == TAB || c == LF || c == CR || (SPACE..=TILDE).contains(&c))
}

/// The text v12's lexer received and the source range of each of its units.
struct LexText {
    text: Vec<u16>,
    starts: Vec<u32>,
    ends: Vec<u32>,
}

/// The text v12's use case lexer received for `src[from…]`, built from `view`.
fn lex_text(src: &[u16], from: usize, view: &SourceView) -> LexText {
    let v = &view.text;
    let mut p = local_offset(view, from);
    while p < v.len() && is_space(u32::from(v[p])) {
        p += 1;
    }
    let mut offsets = view.runs.as_deref().map(|r| SourceOffsets::new(r, p));
    let mut source = |i: usize| -> usize {
        match offsets.as_mut() {
            Some(o) => o.source(i),
            None => i,
        }
    };
    let n = v.len().saturating_sub(p);
    let mut out = LexText {
        text: Vec::with_capacity(n + 1),
        starts: Vec::with_capacity(n + 1),
        ends: Vec::with_capacity(n + 1),
    };
    let put = |out: &mut LexText, c: u16, a: usize, e: usize| {
        out.text.push(c);
        out.starts.push(a as u32);
        out.ends.push(e as u32);
    };
    let mask = view.mask.as_deref();
    let mut i = p;
    while i < v.len() {
        let c = v[i];
        let a = source(i);
        if c == CR {
            // A CRLF in the source is one line end; a CR and an LF a removed span left side by
            // side were two to v12, which turned CRs into LFs before removing anything.
            let crlf = v.get(i + 1) == Some(&LF) && source(i + 1) == a + 1;
            put(&mut out, LF, a, if crlf { a + 2 } else { a + 1 });
            i += if crlf { 2 } else { 1 };
            continue;
        }
        if c == b(b'"') && mask.is_some_and(|m| m.get(a).is_some_and(|&x| x & QUOTE != 0)) {
            put(&mut out, b(b'\''), a, a + 1);
            i += 1;
            continue;
        }
        if c == b(b'#') {
            let mut j = i + 1;
            while j < v.len() && word(v[j]) {
                j += 1;
            }
            if j > i + 1 && v.get(j) == Some(&b(b';')) {
                let numeric = v[i + 1..j].iter().all(|&d| is_digit(d));
                for u in "ﬂ°".encode_utf16() {
                    put(&mut out, u, a, a + 1);
                }
                if numeric {
                    put(&mut out, 0xb0, a, a + 1);
                }
                for (k, &u) in v.iter().enumerate().take(j).skip(i + 1) {
                    let s = source(k);
                    put(&mut out, u, s, s + 1);
                }
                let semi = source(j);
                for u in "¶ß".encode_utf16() {
                    put(&mut out, u, semi, semi + 1);
                }
                i = j + 1;
                continue;
            }
        }
        put(&mut out, c, a, a + 1);
        i += 1;
    }
    put(&mut out, LF, src.len(), src.len());
    out
}

/// Lexes the use case body `src[from…]`; `view` is its source view (default options).
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> Lexed {
    let input = lex_text(src, from, view);
    let n = input.text.len();
    let mut l = Lexer {
        text: &input.text,
        n,
        view,
        hole: first_hole(view, from),
        mode: Mode::Default,
        kind: SKIP,
        double_fails: 0,
        single_fails: 0,
        brace_from: 0,
        brace_at: None,
        started: false,
        input: &input,
        out: Lexed {
            kind: Vec::with_capacity((n >> 2) + 8),
            start: Vec::with_capacity((n >> 2) + 8),
            end: Vec::with_capacity((n >> 2) + 8),
            at: Vec::with_capacity((n >> 2) + 8),
            to: Vec::with_capacity((n >> 2) + 8),
            text: Vec::new(),
            starts: Vec::new(),
        },
    };
    l.run();
    let mut out = l.out;
    out.kind.push(kind::EOF);
    out.start.push(src.len() as u32);
    out.end.push(src.len() as u32);
    out.at.push(n as u32);
    out.to.push(n as u32);
    out.text = input.text;
    out.starts = input.starts;
    out
}

struct Lexer<'a> {
    text: &'a [u16],
    n: usize,
    view: &'a SourceView,
    hole: usize,
    mode: Mode,
    kind: u16,
    /// A `"` string starting before this fails: its line has no closing quote.
    double_fails: usize,
    /// A `'` string starting before this fails.
    single_fails: usize,
    /// Where the last `}` search started and what it found (`Some(None)`: none).
    brace_from: usize,
    brace_at: Option<Option<usize>>,
    /// Whether anything but blanks, comments and line breaks was scanned: only before that is
    /// bare `usecase` lexed as `USECASE` (D946); after it, `usecase` is an ordinary identifier.
    started: bool,
    input: &'a LexText,
    out: Lexed,
}

impl Lexer<'_> {
    fn c(&self, i: usize) -> u16 {
        self.text.get(i).copied().unwrap_or(0)
    }

    fn run(&mut self) {
        let n = self.n;
        let mut p = 0;
        let mut error: Option<usize> = None;
        while p < n {
            match self.scan(p) {
                None => {
                    self.started = true;
                    if error.is_none() {
                        error = Some(p);
                    }
                    p += 1;
                }
                Some(end) => {
                    if let Some(e) = error.take() {
                        self.emit(kind::ERROR, e, p);
                    }
                    if self.kind != SKIP {
                        self.emit(self.kind, p, end);
                        if self.kind != kind::COMMENT && self.kind != kind::NEWLINE {
                            self.started = true;
                        }
                    }
                    self.enter(self.kind);
                    p = end;
                }
            }
        }
        if let Some(e) = error {
            self.emit(kind::ERROR, e, n);
        }
    }

    /// The mode after a token of `kind` (Chevrotain's `push_mode` / `pop_mode`).
    fn enter(&mut self, k: u16) {
        match k {
            t::JSON_DECLARATION_START => self.mode = Mode::Json,
            t::STEREOTYPE_START => self.mode = Mode::Stereotype,
            t::JSON_OBJECT_LITERAL
            | t::UNCLOSED_JSON_OBJECT_LITERAL
            | t::STEREOTYPE_END
            | t::UNCLOSED_STEREOTYPE_TEXT => self.mode = Mode::Default,
            _ => {}
        }
    }

    fn m(&mut self, k: u16, end: usize) -> Option<usize> {
        self.kind = k;
        Some(end)
    }

    /// The end of the rule that matches at `p` in the current mode, or `None`.
    fn scan(&mut self, p: usize) -> Option<usize> {
        match self.mode {
            Mode::Json => return self.json(p),
            Mode::Stereotype => return self.stereotype(p),
            Mode::Default => {}
        }
        let c = self.c(p);
        if is_blank(c) {
            let e = self.blanks(p);
            return self.m(SKIP, e);
        }
        if c == b(b'"') && self.c(p + 1) == b(b'`') {
            return self.markdown(p);
        }
        if c == b(b'%') && self.c(p + 1) == b(b'%') && self.line_start(p) {
            let e = self.line_end(p + 2);
            return self.m(kind::COMMENT, e);
        }
        if c == LF {
            return self.m(kind::NEWLINE, p + 1);
        }
        if is_letter(c)
            && let Some(e) = self.letters(p, c)
        {
            return Some(e);
        }
        if let Some(e) = self.operator(p, c) {
            return Some(e);
        }
        self.rest(p, c)
    }

    fn starts(&self, p: usize, lit: &str) -> bool {
        lit.bytes()
            .enumerate()
            .all(|(k, ch)| self.c(p + k) == b(ch))
    }

    fn index_of(&self, lit: &[u16], from: usize) -> Option<usize> {
        if lit.is_empty() || from > self.n {
            return None;
        }
        (from..self.n.saturating_sub(lit.len() - 1)).find(|&i| self.text[i..].starts_with(lit))
    }

    /// `MARKDOWN_STRING` to the first backtick and quote, else `UNCLOSED_MARKDOWN_STRING`.
    fn markdown(&mut self, p: usize) -> Option<usize> {
        match self.index_of(&[b(b'`'), b(b'"')], p + 2) {
            None => {
                let n = self.n;
                self.m(t::UNCLOSED_MARKDOWN_STRING, n)
            }
            Some(close) => self.m(t::MARKDOWN_STRING, close + 2),
        }
    }

    /// The accessibility lines, `JSON_DECLARATION_START`, the keywords.
    fn letters(&mut self, p: usize, c: u16) -> Option<usize> {
        if c == b(b'a')
            && self.starts(p, "acc")
            && self.line_start(p)
            && let Some(e) = self.accessibility(p)
        {
            return Some(e);
        }
        if c == b(b'j')
            && self.starts(p, "json")
            && let Some(e) = self.json_start(p + 4)
        {
            return self.m(t::JSON_DECLARATION_START, e);
        }
        if let Some(e) = self.bare_header(p) {
            return Some(e);
        }
        for (w, k) in t::KEYWORDS {
            let any_case = k == t::INCLUDE || k == t::EXTEND;
            if !self.starts_word(p, w, any_case) {
                continue;
            }
            let id = self.word(p);
            return if id - p > w.len() {
                self.m(t::IDENTIFIER, id)
            } else {
                self.m(k, p + w.len())
            };
        }
        None
    }

    /// Bare `usecase` before any non-trivia token, yielding to `usecase-beta` and longer words
    /// (D946).
    fn bare_header(&mut self, p: usize) -> Option<usize> {
        if self.started || !self.starts(p, "usecase") || self.starts(p, "usecase-beta") {
            return None;
        }
        let id = self.word(p);
        if id == p + 7 && self.c(id) != b(b'-') {
            return self.m(t::USECASE, id);
        }
        None
    }

    fn starts_word(&self, p: usize, w: &str, any_case: bool) -> bool {
        if !any_case {
            return self.starts(p, w);
        }
        w.bytes().enumerate().all(|(k, ch)| {
            let c = self.c(p + k);
            is_letter(c) && (c | 0x20) == b(ch)
        })
    }

    fn accessibility(&mut self, p: usize) -> Option<usize> {
        let descr = self.starts(p, "accDescr");
        if !descr && !self.starts(p, "accTitle") {
            return None;
        }
        let bl = self.blanks(p + 8);
        let c = self.c(bl);
        if descr
            && c == b(b'{')
            && let Some(close) = self.brace(bl + 1)
        {
            return self.m(t::ACC_DESCR_BLOCK, close + 1);
        }
        if c != b(b':') {
            return None;
        }
        let e = self.line_end(bl + 1);
        self.m(
            if descr {
                t::ACC_DESCR_LINE
            } else {
                t::ACC_TITLE_LINE
            },
            e,
        )
    }

    /// After `json`: `[\t ]+\w+[\t ]*@[\t ]*` before a `{`; its end.
    fn json_start(&self, q: usize) -> Option<usize> {
        let a = self.blanks(q);
        if a == q {
            return None;
        }
        let bw = self.word(a);
        if bw == a {
            return None;
        }
        let at = self.blanks(bw);
        if self.c(at) != b(b'@') {
            return None;
        }
        let e = self.blanks(at + 1);
        (self.c(e) == b(b'{')).then_some(e)
    }

    fn operator(&mut self, p: usize, c: u16) -> Option<usize> {
        let c1 = self.c(p + 1);
        let dash = b(b'-');
        if c == dash && c1 == dash {
            return self.dash_operator(p);
        }
        if c == b(b'.') && c1 == b(b'.') && self.c(p + 2) == b(b'>') {
            return self.m(t::DEPENDENCY_ARROW, p + 3);
        }
        if c == b(b'<') && c1 == b(b'<') {
            return self.m(t::STEREOTYPE_START, p + 2);
        }
        if c == b(b':') && c1 == b(b':') && self.c(p + 2) == b(b':') {
            return self.m(t::CLASS_SEPARATOR, p + 3);
        }
        if c == b(b'<') && c1 == dash && self.c(p + 2) == dash {
            let e = self.dashes(p + 1);
            return self.m(t::BACKWARD_SOLID, e);
        }
        if (c == b(b'o') || c == b(b'x')) && c1 == dash && self.c(p + 2) == dash {
            return self.m(
                if c == b(b'o') {
                    t::BACKWARD_CIRCLE
                } else {
                    t::BACKWARD_CROSS
                },
                p + 3,
            );
        }
        if c == b(b'@') {
            return if c1 == b(b'{') {
                self.m(t::METADATA_START, p + 2)
            } else {
                self.m(t::AT, p + 1)
            };
        }
        let single = match c {
            123 => t::LBRACE,
            125 => t::RBRACE,
            91 => t::LBRACKET,
            93 => t::RBRACKET,
            40 => t::LPAREN,
            41 => t::RPAREN,
            44 => t::COMMA,
            58 => t::COLON,
            _ => return None,
        };
        self.m(single, p + 1)
    }

    fn dash_operator(&mut self, p: usize) -> Option<usize> {
        if self.c(p + 2) == b(b'|') && self.c(p + 3) == b(b'>') {
            return self.m(t::GENERALIZATION, p + 4);
        }
        let d = self.dashes(p);
        if self.c(d) == b(b'>') {
            return self.m(t::FORWARD_SOLID, d + 1);
        }
        let c2 = self.c(p + 2);
        if c2 == b(b'o') {
            return self.m(t::FORWARD_CIRCLE, p + 3);
        }
        if c2 == b(b'x') {
            return self.m(t::FORWARD_CROSS, p + 3);
        }
        self.m(t::MARKERLESS_SOLID, d)
    }

    fn rest(&mut self, p: usize, c: u16) -> Option<usize> {
        if c == b(b'#') && is_hex(self.c(p + 1)) {
            let mut e = p + 1;
            while is_hex(self.c(e)) {
                e += 1;
            }
            return self.m(t::HASH_COLOR, e);
        }
        if c == b(b'"') || c == b(b'\'') {
            return self.string(p, c);
        }
        if (is_letter(c) || c == b(b'_'))
            && let Some(e) = self.css(p)
        {
            return self.m(t::CSS_IDENTIFIER, e);
        }
        if word(c) {
            let id = self.word(p);
            let num = if is_digit(c) {
                Some(self.number(p))
            } else {
                None
            };
            return match num {
                Some(num) if num > id => self.m(t::NUMBER, num),
                _ => self.m(t::IDENTIFIER, id),
            };
        }
        if c == b(b'.') && is_digit(self.c(p + 1)) {
            let e = self.number(p);
            return self.m(t::NUMBER, e);
        }
        if c == b(b'\\') && self.c(p + 1) == b(b',') {
            return self.m(t::CSS_ESCAPED_COMMA, p + 2);
        }
        if c == b(b'-') {
            return self.m(t::DASH, p + 1);
        }
        if c == b(b'.') {
            return self.m(t::DOT, p + 1);
        }
        if c == b(b'%') {
            return self.m(t::PERCENT, p + 1);
        }
        if is_css_punctuation(c) {
            return self.m(t::CSS_PUNCTUATION, p + 1);
        }
        if is_label_punctuation(c) {
            return self.m(t::LABEL_PUNCTUATION, p + 1);
        }
        if is_symbol(c) {
            let mut e = p + 1;
            while e < self.n && is_symbol(self.c(e)) {
                e += 1;
            }
            return self.m(t::LABEL_SYMBOL, e);
        }
        None
    }

    /// `"[^\n\r"]*"` or `'[^\n\r']*'` from `p`.
    fn string(&mut self, p: usize, quote: u16) -> Option<usize> {
        let double = quote == b(b'"');
        if p < if double {
            self.double_fails
        } else {
            self.single_fails
        } {
            return None;
        }
        let mut j = p + 1;
        while j < self.n {
            let c = self.c(j);
            if c == quote {
                return self.m(t::PLAIN_STRING, j + 1);
            }
            if c == LF {
                break;
            }
            j += 1;
        }
        if double {
            self.double_fails = j;
        } else {
            self.single_fails = j;
        }
        None
    }

    /// `[A-Z_a-z]\w*(?:-\w+)+` from `p`.
    fn css(&self, p: usize) -> Option<usize> {
        let mut e = self.word(p);
        let mut parts = 0;
        while self.c(e) == b(b'-') && word(self.c(e + 1)) {
            e = self.word(e + 1);
            parts += 1;
        }
        (parts > 0).then_some(e)
    }

    /// `(?:\d+\.\d+|\d+|\.\d+)(?:[A-Za-z]+)?` from `p`.
    fn number(&self, p: usize) -> usize {
        let mut e = p;
        while is_digit(self.c(e)) {
            e += 1;
        }
        if self.c(e) == b(b'.') && is_digit(self.c(e + 1)) {
            e += 1;
            while is_digit(self.c(e)) {
                e += 1;
            }
        }
        while is_letter(self.c(e)) {
            e += 1;
        }
        e
    }

    /// jsonBody: the object at `p`, brace- and string-aware, or the rest of the text.
    fn json(&mut self, p: usize) -> Option<usize> {
        let mut depth = 0i64;
        let mut quoted = false;
        let mut escaped = false;
        for i in p..self.n {
            let c = self.c(i);
            if quoted {
                if escaped {
                    escaped = false;
                } else if c == b(b'\\') {
                    escaped = true;
                } else if c == b(b'"') {
                    quoted = false;
                }
                continue;
            }
            if c == b(b'"') {
                quoted = true;
            } else if c == b(b'{') {
                depth += 1;
            } else if c == b(b'}') {
                depth -= 1;
                if depth == 0 {
                    return self.m(t::JSON_OBJECT_LITERAL, i + 1);
                }
            }
        }
        let n = self.n;
        self.m(t::UNCLOSED_JSON_OBJECT_LITERAL, n)
    }

    /// stereotype: `>>`; else the text up to the first `>>` on the line when it is not blank;
    /// else the rest of the line (at least one character); else `None` (a line break).
    fn stereotype(&mut self, p: usize) -> Option<usize> {
        let gt = b(b'>');
        if self.c(p) == gt && self.c(p + 1) == gt {
            return self.m(t::STEREOTYPE_END, p + 2);
        }
        let mut j = p;
        let mut blank = true;
        while j < self.n {
            let c = self.c(j);
            if c == LF {
                break;
            }
            if c == gt && self.c(j + 1) == gt {
                if !blank {
                    return self.m(t::STEREOTYPE_TEXT, j);
                }
                break;
            }
            if !is_space(u32::from(c)) {
                blank = false;
            }
            j += 1;
        }
        let e = self.line_end(p);
        if e > p {
            self.m(t::UNCLOSED_STEREOTYPE_TEXT, e)
        } else {
            None
        }
    }

    // --- scans ------------------------------------------------------------------------------

    fn line_start(&self, p: usize) -> bool {
        for i in (0..p).rev() {
            let c = self.c(i);
            if c == LF {
                return true;
            }
            if !is_blank(c) {
                return false;
            }
        }
        true
    }

    fn blanks(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && is_blank(self.c(j)) {
            j += 1;
        }
        j
    }

    fn word(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && word(self.c(j)) {
            j += 1;
        }
        j
    }

    fn dashes(&self, q: usize) -> usize {
        let mut j = q;
        while self.c(j) == b(b'-') {
            j += 1;
        }
        j
    }

    fn line_end(&self, q: usize) -> usize {
        (q..self.n).find(|&i| self.text[i] == LF).unwrap_or(self.n)
    }

    /// The first `}` at or after `q`; one search serves every start before what it found.
    fn brace(&mut self, q: usize) -> Option<usize> {
        if let Some(at) = self.brace_at
            && q >= self.brace_from
            && at.is_none_or(|a| q <= a)
        {
            return at;
        }
        self.brace_from = q;
        let found = (q..self.n).find(|&i| self.text[i] == b(b'}'));
        self.brace_at = Some(found);
        found
    }

    // --- output -------------------------------------------------------------------------------

    /// Writes the token `text[s, e)` with its source range.
    fn emit(&mut self, k: u16, s: usize, e: usize) {
        let a = self.input.starts.get(s).copied().unwrap_or(0) as usize;
        let mut bb = if e > s {
            self.input.ends.get(e - 1).copied().unwrap_or(0) as usize
        } else {
            a
        };
        if !self.view.holes.is_empty() {
            let hs = &self.view.holes;
            while self.hole < hs.len() && hs[self.hole].start < a {
                self.hole += 1;
            }
            if bb > a {
                bb = self.drop_at(bb);
            }
        }
        self.out.kind.push(k);
        self.out.start.push(a as u32);
        self.out.end.push(bb as u32);
        self.out.at.push(s as u32);
        self.out.to.push(e as u32);
    }

    /// The end of the `;` v12 dropped at `b`, which belongs to the token before it; else `b`.
    fn drop_at(&self, bb: usize) -> usize {
        let hs = &self.view.holes;
        let mut k = self.hole;
        while k < hs.len() && hs[k].start < bb {
            k += 1;
        }
        match hs.get(k) {
            Some(h) if h.start == bb && h.kind == HoleKind::Drop => h.end,
            _ => bb,
        }
    }
}
