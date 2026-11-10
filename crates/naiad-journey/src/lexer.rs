// Ported from @mermaid-js/diagram-journey 13.0.0-alpha.2, `src/parser/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Journey lexer: a state machine mirroring the start conditions and rule order of v12's
//! `journey.jison`. It lexes the text v12 lexed (comments and directives cut out) and maps
//! each token back to its range in the source. Offsets are UTF-16. The first rule in order
//! wins; the lexer is case-insensitive for ASCII letters. Every rule matches somewhere, so it
//! never reports a lexical error: a `;` is jison's `INVALID` token.

use naiad_core::parser_kit::{
    HoleKind, SourceOffsets, SourceView, TokenStream, TokenWriter, cu, first_hole, index_of_unit,
    is_space, is_word, kind, local_offset,
};

use crate::tokens as t;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum S {
    Initial,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
}

const LF: u32 = 10;
const CR: u32 = 13;
const COLON: u32 = b':' as u32;
const HASH: u32 = b'#' as u32;
const LBRACE: u32 = b'{' as u32;
const PERCENT: u32 = b'%' as u32;
const RBRACE: u32 = b'}' as u32;
const SEMI: u32 = b';' as u32;

fn lower(c: u32) -> u32 {
    if (65..=90).contains(&c) { c + 32 } else { c }
}

/// A regex `\w` without the `u` flag (what jison's `\b` reads).
fn is_ascii_word(c: u32) -> bool {
    c < 128 && (c as u8).is_ascii_alphanumeric() || c == u32::from(b'_')
}

/// Not in `[^#\n;]` (`title`, `taskData`).
fn is_line_stop(c: u32) -> bool {
    c == HASH || c == LF || c == SEMI
}

/// Not in `[^#:\n;]` (`section`, `taskName`).
fn is_name_stop(c: u32) -> bool {
    is_line_stop(c) || c == COLON
}

/// The text the lexer reads, of the view's length: every CR reads as LF (a CRLF as two) and
/// each `#name;` entity as `ﬂname¶` (v12's placeholders).
fn lexer_text(text: &[u16]) -> Vec<u16> {
    let mut out: Vec<u16> = text.iter().map(|&c| if c == 13 { 10 } else { c }).collect();
    let mut i = 0;
    while i < out.len() {
        if out[i] == u16::from(b'#') {
            let mut j = i + 1;
            while j < out.len() && is_word(out[j].into()) {
                j += 1;
            }
            if j > i + 1 && out.get(j) == Some(&u16::from(b';')) {
                out[i] = 0xfb02;
                out[j] = 0xb6;
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Lexes the journey body `src[from…]`; `view` is its source view.
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> TokenStream {
    JourneyLexer::new(src, from, view).run()
}

struct JourneyLexer<'a> {
    src: &'a [u16],
    text: Vec<u16>,
    raw: &'a [u16],
    len: usize,
    n: usize,
    offsets: Option<SourceOffsets<'a>>,
    view: &'a SourceView,
    hole: usize,
    w: TokenWriter,
    stack: Vec<S>,
    state: S,
    p: usize,
}

impl<'a> JourneyLexer<'a> {
    fn new(src: &'a [u16], from: usize, view: &'a SourceView) -> Self {
        let mut text = lexer_text(&view.text);
        let len = text.len();
        text.push(10);
        let n = text.len();
        let p = local_offset(view, from);
        Self {
            src,
            text,
            raw: &view.text,
            len,
            n,
            offsets: view.runs.as_deref().map(|r| SourceOffsets::new(r, 0)),
            view,
            hole: first_hole(view, from),
            w: TokenWriter::new((len.saturating_sub(p) >> 3) + 8),
            stack: Vec::new(),
            state: S::Initial,
            p,
        }
    }

    #[inline]
    fn ch(&self, i: usize) -> u32 {
        cu(&self.text, i)
    }

    fn run(mut self) -> TokenStream {
        // v12 trimmed leading blanks (after removing comments) before lexing.
        while self.p < self.len && is_space(self.ch(self.p)) {
            self.p += 1;
        }
        while self.p < self.n {
            let c = self.ch(self.p);
            self.step(c);
        }
        // At the end jison tries the rules once more on the empty input: an accessibility
        // state's value rule matches it (empty), INITIAL's `<<EOF>>` does.
        let end = match self.state {
            S::AccTitle => Some(t::ACC_TITLE_VALUE),
            S::AccDescr => Some(t::ACC_DESCR_VALUE),
            S::AccDescrMultiline => Some(t::ACC_DESCR_MULTILINE_VALUE),
            S::Initial => None,
        };
        if let Some(k) = end {
            self.emit(k, self.len, self.len);
        }
        self.emit(t::EOF, self.len, self.len);
        self.trivia(self.src.len() + 1);
        let len = self.src.len();
        self.w.finish(len)
    }

    // --- offsets and output -----------------------------------------------------------------

    fn source(&mut self, i: usize) -> usize {
        if i >= self.len {
            return self.src.len();
        }
        match self.offsets.as_mut() {
            Some(o) => o.source(i),
            None => i,
        }
    }

    fn trivia(&mut self, at: usize) {
        let hs = &self.view.holes;
        while let Some(h) = hs.get(self.hole) {
            if h.start >= at {
                break;
            }
            match h.kind {
                HoleKind::Comment => self.w.push(kind::COMMENT, h.start, h.end),
                HoleKind::Directive => self.w.push(kind::DIRECTIVE, h.start, h.end),
                HoleKind::Drop => {}
            }
            self.hole += 1;
        }
    }

    /// Writes the token `text[s, e)` with its source range and moves to `next`.
    fn emit_to(&mut self, k: u16, s: usize, e: usize, next: usize) {
        let mut a = self.source(s);
        let last = e.min(self.len);
        let mut b = if last > s {
            self.source(last - 1) + 1
        } else {
            a
        };
        // A line break starts at the CR of its CRLF.
        if b > a && a > 0 && cu(self.src, a) == LF && cu(self.src, a - 1) == CR {
            a -= 1;
        }
        if !self.view.holes.is_empty() {
            self.trivia(a);
            if b > a {
                b = self.drop_at(b);
            }
        }
        self.w.push(k, a, b);
        self.p = next;
    }

    fn emit(&mut self, k: u16, s: usize, e: usize) {
        self.emit_to(k, s, e, e);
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

    fn push(&mut self, s: S) {
        self.stack.push(self.state);
        self.state = s;
    }

    fn pop(&mut self) {
        self.state = self.stack.pop().unwrap_or(S::Initial);
    }

    // --- scans ------------------------------------------------------------------------------

    fn line_end(&self, q: usize) -> usize {
        index_of_unit(&self.text, 10, q).unwrap_or(self.n)
    }

    fn blanks(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && is_space(self.ch(j)) {
            j += 1;
        }
        j
    }

    fn run_of(&self, q: usize, stop: fn(u32) -> bool) -> usize {
        let mut j = q;
        while j < self.n && !stop(self.ch(j)) {
            j += 1;
        }
        j
    }

    /// `q` plus the width of one v12 character there: a CRLF was one LF.
    fn one_char(&self, q: usize) -> usize {
        q + if cu(self.raw, q) == CR && cu(self.raw, q + 1) == LF {
            2
        } else {
            1
        }
    }

    fn literal(&self, word: &str, q: usize) -> bool {
        if q + word.len() > self.n {
            return false;
        }
        word.bytes()
            .enumerate()
            .all(|(k, b)| lower(self.ch(q + k)) == u32::from(b))
    }

    // --- states -----------------------------------------------------------------------------

    fn step(&mut self, c: u32) {
        match self.state {
            S::Initial => self.initial(c),
            S::AccTitle | S::AccDescr => self.acc_value(),
            S::AccDescrMultiline => self.acc_descr_multiline(c),
        }
    }

    /// The INITIAL rules in file order. One always matches.
    fn initial(&mut self, c: u32) {
        let p = self.p;
        // `\%%(?!\{)[^\n]*`, which jison reads as `%(?!\{)[^\n]*`: one `%` will do.
        if c == PERCENT && self.ch(p + 1) != LBRACE {
            let e = self.line_end(p);
            return self.emit(kind::COMMENT, p, e);
        }
        // `[^\}]%%[^\n]*`: takes the character before the `%%`, a line break included.
        if c != RBRACE {
            let q = self.one_char(p);
            if self.ch(q) == PERCENT && self.ch(q + 1) == PERCENT {
                let e = self.line_end(q);
                return self.emit(kind::COMMENT, p, e);
            }
        }
        // `[\n]+`
        if c == LF {
            let mut e = p + 1;
            while self.ch(e) == LF {
                e += 1;
            }
            return self.emit(kind::NEWLINE, p, e);
        }
        // `\s+`: skipped.
        if is_space(c) {
            self.p = self.blanks(p);
            return;
        }
        // `#[^\n]*`
        if c == HASH {
            let e = self.line_end(p);
            return self.emit(kind::COMMENT, p, e);
        }
        let l = lower(c);
        if l == u32::from(b'j') && self.literal("journey", p) && !is_ascii_word(self.ch(p + 7)) {
            return self.emit(t::JOURNEY, p, p + 7);
        }
        if l == u32::from(b't') && self.keyword_line("title", t::TITLE, is_line_stop) {
            return;
        }
        if l == u32::from(b'a') && self.acc() {
            return;
        }
        if l == u32::from(b's') && self.keyword_line("section", t::SECTION, is_name_stop) {
            return;
        }
        // `[^#:\n;]+`
        if !is_name_stop(c) {
            let e = self.run_of(p, is_name_stop);
            return self.emit(t::TASK_NAME, p, e);
        }
        // `:[^#\n;]+`, then `:`
        if c == COLON {
            let e = self.run_of(p + 1, is_line_stop);
            return if e > p + 1 {
                self.emit(t::TASK_DATA, p, e)
            } else {
                self.emit(t::COLON, p, p + 1)
            };
        }
        // `.`: one code unit (`;`).
        self.emit(t::INVALID, p, p + 1);
    }

    /// `title\s[^#\n;]+` and `section\s[^#:\n;]+`: the keyword, one `\s`, and at least one
    /// character `stop` rejects, all one token.
    fn keyword_line(&mut self, word: &str, k: u16, stop: fn(u32) -> bool) -> bool {
        let p = self.p;
        let q = p + word.len();
        if !self.literal(word, p) || !is_space(self.ch(q)) {
            return false;
        }
        let after = self.one_char(q);
        let e = self.run_of(after, stop);
        if e == after {
            return false;
        }
        self.emit(k, p, e);
        true
    }

    /// `accTitle\s*:\s*`, `accDescr\s*:\s*` and `accDescr\s*\{\s*`.
    fn acc(&mut self) -> bool {
        let p = self.p;
        let title = self.literal("acctitle", p);
        if !title && !self.literal("accdescr", p) {
            return false;
        }
        let j = self.blanks(p + 8);
        let d = self.ch(j);
        if d == COLON {
            let e = self.blanks(j + 1);
            self.emit(if title { t::ACC_TITLE } else { t::ACC_DESCR }, p, e);
            self.push(if title { S::AccTitle } else { S::AccDescr });
            return true;
        }
        if title || d != LBRACE {
            return false;
        }
        let next = self.blanks(j + 1);
        self.emit_to(t::ACC_DESCR_MULTILINE, p, j + 1, next);
        self.push(S::AccDescrMultiline);
        true
    }

    /// `(?!\n|;|#)*[^\n]*`: the accessible title or description.
    fn acc_value(&mut self) {
        let k = if self.state == S::AccTitle {
            t::ACC_TITLE_VALUE
        } else {
            t::ACC_DESCR_VALUE
        };
        self.pop();
        let p = self.p;
        let e = self.line_end(p);
        self.emit(k, p, e);
    }

    /// `[\}]` (pops, no jison token) and `[^\}]*`.
    fn acc_descr_multiline(&mut self, c: u32) {
        let p = self.p;
        if c == RBRACE {
            self.pop();
            return self.emit(t::ACC_DESCR_MULTILINE_END, p, p + 1);
        }
        let e = index_of_unit(&self.text, RBRACE as u16, p).unwrap_or(self.n);
        self.emit(t::ACC_DESCR_MULTILINE_VALUE, p, e);
    }
}
