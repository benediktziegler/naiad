// Ported from @mermaid-js/diagram-treemap 13.0.0-alpha.1, `src/parser/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Treemap lexer: the token rules of v12's Chevrotain lexer (`@mermaid-js/parser@2.0.1`, built
//! from `treemap.langium`), in its order:
//!
//!   ACC_DESCR, ACC_TITLE, TITLE, TREEMAP_KEYWORD, CLASS_DEF, `:::`, `:`, `,`, INDENTATION,
//!   WS (skipped, never reached), ML_COMMENT (hidden), NL (skipped), ID2, NUMBER2, STRING2.
//!
//! The first rule in order wins, and no rule has a longer alternative, so `treemapx` is the
//! keyword then the name `x` and `titleX` is a title then `X`. Every blank run is an
//! INDENTATION token, unless one of the three accessibility rules (which start `[\t ]*`) takes
//! it. Line breaks are `NEWLINE` tokens for the parser's diagnostics. `\s` is JavaScript's;
//! `[^\n\r]` stops at LF and CR only. Where no rule matches it writes one `Error` token over the
//! characters up to the next offset where one does. It lexes the text v12 lexed (the source
//! view cuts the comment lines, directives and dropped `;` v12 removed, and tag quotes read as
//! `'`); every token maps back to its range in the source, and each removed span is a trivia
//! token in source order. A CRLF is one line break and a lone CR is one. Offsets are UTF-16.
//!
//! Every scan is linear in the text: one `}` search serves every `accDescr {` before what it
//! found, and a string scan that failed is not repeated for its kind.

use naiad_core::parser_kit::{
    HoleKind, QUOTE, SourceOffsets, SourceView, TokenStream, TokenWriter, code_point_end, cu,
    first_hole, is_digit, is_space, is_word, kind, local_offset, starts_with,
};

use crate::tokens as t;

const LF: u32 = 10;
const CR: u32 = 13;
const COLON: u32 = b':' as u32;
const COMMA: u32 = b',' as u32;
const PERCENT: u32 = b'%' as u32;
const LBRACE: u32 = b'{' as u32;
const SEMI: u32 = b';' as u32;
const DOT: u32 = b'.' as u32;
const UNDERSCORE: u32 = b'_' as u32;
const DQUOTE: u32 = b'"' as u32;
const APOSTROPHE: u32 = b'\'' as u32;

const HEADER: &str = "treemap";
const HEADER_BETA: &str = "treemap-beta";
const CLASS_DEF: &str = "classDef";

/// The `kind` of a rule that matched and writes no token.
const SKIP: u16 = u16::MAX;

fn is_break(c: u32) -> bool {
    c == LF || c == CR
}

fn is_blank(c: u32) -> bool {
    c == 32 || c == 9
}

/// `[a-zA-Z_]`.
fn is_id_start(c: u32) -> bool {
    char::from_u32(c).is_some_and(|c| c.is_ascii_alphabetic()) || c == UNDERSCORE
}

/// `[0-9_.,]`.
fn is_number_char(c: u32) -> bool {
    is_digit(c) || c == UNDERSCORE || c == DOT || c == COMMA
}

/// The length of the line break at `p`: 2 for CRLF, 1 for LF or CR, else 0.
fn newline_at(s: &[u16], p: usize) -> usize {
    match cu(s, p) {
        LF => 1,
        CR if cu(s, p + 1) == LF => 2,
        CR => 1,
        _ => 0,
    }
}

/// Lexes the treemap body `src[from…]`; `view` is its source view.
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> TokenStream {
    TreemapLexer::new(src, from, view).run()
}

struct TreemapLexer<'a> {
    src: &'a [u16],
    /// The text v12 lexed (tag quotes as `'`), plus the line break v12 appended.
    text: Vec<u16>,
    /// Length of `text` without the appended line break.
    len: usize,
    n: usize,
    offsets: Option<SourceOffsets<'a>>,
    view: &'a SourceView,
    hole: usize,
    w: TokenWriter,
    p: usize,
    /// The kind of the last match of `scan`.
    kind: u16,
    /// Where the last `}` search started and what it found.
    brace: Option<(usize, Option<usize>)>,
    /// A `"` (`[0]`) or `'` (`[1]`) string starting at or after this fails.
    string_fails: [usize; 2],
}

impl<'a> TreemapLexer<'a> {
    fn new(src: &'a [u16], from: usize, view: &'a SourceView) -> Self {
        let mut text = tag_quotes(view);
        let len = text.len();
        text.push(10);
        let n = text.len();
        let p = local_offset(view, from);
        Self {
            src,
            text,
            len,
            n,
            offsets: view.runs.as_deref().map(|r| SourceOffsets::new(r, 0)),
            view,
            hole: first_hole(view, from),
            w: TokenWriter::new((len.saturating_sub(p) >> 2) + 8),
            p,
            kind: SKIP,
            brace: None,
            string_fails: [usize::MAX, usize::MAX],
        }
    }

    #[inline]
    fn ch(&self, i: usize) -> u32 {
        cu(&self.text, i)
    }

    fn run(mut self) -> TokenStream {
        // v12 trimmed leading blanks (after removing comment lines) before lexing.
        while self.p < self.len && is_space(self.ch(self.p)) {
            self.p += 1;
        }
        let mut error: Option<usize> = None;
        while self.p < self.n {
            let p = self.p;
            match self.scan(p) {
                None => {
                    // No rule matches: skip to the next offset where one does.
                    error.get_or_insert(p);
                    self.p = code_point_end(&self.text, p);
                }
                Some(end) => {
                    if let Some(e) = error.take() {
                        self.emit(kind::ERROR, e, p);
                    }
                    if self.kind != SKIP {
                        self.emit(self.kind, p, end);
                    }
                    self.p = end;
                }
            }
        }
        self.trivia(self.src.len() + 1);
        self.w.finish(self.src.len())
    }

    fn matched(&mut self, k: u16, end: usize) -> Option<usize> {
        self.kind = k;
        Some(end)
    }

    /// The end of the rule that matches at `p` (its kind in `self.kind`), or `None`.
    fn scan(&mut self, p: usize) -> Option<usize> {
        let c = self.ch(p);
        let mut e = self.accessibility(p);
        if e.is_none() && starts_with(&self.text, p, HEADER) {
            let beta = starts_with(&self.text, p, HEADER_BETA);
            let len = if beta {
                HEADER_BETA.len()
            } else {
                HEADER.len()
            };
            e = self.matched(t::TREEMAP_KEYWORD, p + len);
        }
        if e.is_none() && starts_with(&self.text, p, CLASS_DEF) {
            e = self.class_def(p + CLASS_DEF.len());
        }
        if e.is_none() {
            e = self.punctuation(p, c);
        }
        if e.is_none() && is_blank(c) {
            let end = self.blanks(p);
            e = self.matched(t::INDENTATION, end);
        }
        if e.is_none() && c == PERCENT && self.ch(p + 1) == PERCENT {
            let end = self.line_end(p + 2);
            e = self.matched(kind::COMMENT, end);
        }
        if e.is_none() && is_break(c) {
            let end = p + newline_at(&self.text, p);
            e = self.matched(kind::NEWLINE, end);
        }
        if e.is_none() && is_id_start(c) {
            let end = self.id(p);
            e = self.matched(t::ID, end);
        }
        if e.is_none() && is_number_char(c) {
            let end = self.number(p);
            e = self.matched(t::NUMBER, end);
        }
        if e.is_none() && (c == DQUOTE || c == APOSTROPHE) {
            e = self.string(p, c);
        }
        e
    }

    // --- rules ------------------------------------------------------------------------------

    /// `:::`, `:` and `,`, in that order.
    fn punctuation(&mut self, p: usize, c: u32) -> Option<usize> {
        if c == COMMA {
            return self.matched(t::COMMA, p + 1);
        }
        if c != COLON {
            return None;
        }
        if self.ch(p + 1) == COLON && self.ch(p + 2) == COLON {
            self.matched(t::STYLE_SEPARATOR, p + 3)
        } else {
            self.matched(t::SEPARATOR, p + 1)
        }
    }

    /// ACC_DESCR, ACC_TITLE and TITLE, which all start `[\t ]*` and a keyword.
    fn accessibility(&mut self, p: usize) -> Option<usize> {
        let q = if is_blank(self.ch(p)) {
            self.blanks(p)
        } else {
            p
        };
        if starts_with(&self.text, q, "accDescr")
            && let Some(e) = self.acc_descr(q + 8)
        {
            return self.matched(t::ACC_DESCR, e);
        }
        if starts_with(&self.text, q, "accTitle") {
            let r = self.blanks(q + 8);
            if self.ch(r) == COLON {
                let e = self.line_tail(r + 1);
                return self.matched(t::ACC_TITLE, e);
            }
        }
        if starts_with(&self.text, q, "title") {
            let r = q + 5;
            let e = if is_blank(self.ch(r)) {
                self.line_tail(r + 1)
            } else {
                r
            };
            return self.matched(t::TITLE, e);
        }
        None
    }

    /// After `accDescr`: `[\t ]*:` and a line tail, or `\s*{[^}]*}`.
    fn acc_descr(&mut self, r: usize) -> Option<usize> {
        let colon = self.blanks(r);
        if self.ch(colon) == COLON {
            return Some(self.line_tail(colon + 1));
        }
        let b = self.spaces(r);
        if self.ch(b) != LBRACE {
            return None;
        }
        self.close_brace(b + 1).map(|c| c + 1)
    }

    /// After `classDef`: `\s+([a-zA-Z_][a-zA-Z0-9_]+)(?:\s+([^;\r\n]*))?(?:;)?`.
    fn class_def(&mut self, r: usize) -> Option<usize> {
        let name = self.spaces(r);
        if name == r || !is_id_start(self.ch(name)) || !is_word(self.ch(name + 1)) {
            return None;
        }
        let mut e = name + 2;
        while is_word(self.ch(e)) {
            e += 1;
        }
        let styles = self.spaces(e);
        if styles > e {
            e = styles;
            while e < self.n {
                let c = self.ch(e);
                if c == SEMI || is_break(c) {
                    break;
                }
                e += 1;
            }
        }
        if self.ch(e) == SEMI {
            e += 1;
        }
        self.matched(t::CLASS_DEF, e)
    }

    /// ID2: `[a-zA-Z_][a-zA-Z0-9_]*` from `p`.
    fn id(&self, p: usize) -> usize {
        let mut j = p + 1;
        while is_word(self.ch(j)) {
            j += 1;
        }
        j
    }

    /// NUMBER2: `[0-9_.,]+` from `p`.
    fn number(&self, p: usize) -> usize {
        let mut j = p + 1;
        while is_number_char(self.ch(j)) {
            j += 1;
        }
        j
    }

    /// STRING2: `"[^"]*"` or `'[^']*'`. A scan that fails found no quote of its kind to the
    /// end, so every later start of that kind fails too.
    fn string(&mut self, p: usize, quote: u32) -> Option<usize> {
        let slot = usize::from(quote == APOSTROPHE);
        if p >= self.string_fails[slot] {
            return None;
        }
        let close = self.text[p + 1..]
            .iter()
            .position(|&c| u32::from(c) == quote)
            .map(|k| p + 1 + k);
        match close {
            Some(c) => self.matched(t::STRING, c + 1),
            None => {
                self.string_fails[slot] = p;
                None
            }
        }
    }

    // --- scans ------------------------------------------------------------------------------

    /// The end of the run of `[\t ]` from `q`.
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

    /// The end of the run of `[^\n\r]` from `q`.
    fn line_end(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && !is_break(self.ch(j)) {
            j += 1;
        }
        j
    }

    /// `[^\n\r]*?(?=%%)|[^\n\r]*` from `q`: the first `%%` on the line, else the line end.
    fn line_tail(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n {
            let c = self.ch(j);
            if is_break(c) || (c == PERCENT && self.ch(j + 1) == PERCENT) {
                break;
            }
            j += 1;
        }
        j
    }

    /// The first `}` at or after `q`; one search serves every start before what it found.
    fn close_brace(&mut self, q: usize) -> Option<usize> {
        if let Some((from, at)) = self.brace
            && q >= from
            && at.is_none_or(|a| q <= a)
        {
            return at;
        }
        let at = self.text[q.min(self.n)..]
            .iter()
            .position(|&c| c == u16::from(b'}'))
            .map(|k| q + k);
        self.brace = Some((q, at));
        at
    }

    // --- offsets and output -----------------------------------------------------------------

    /// Source offset of `text[i]`; the end of the source from the appended line break on.
    fn source(&mut self, i: usize) -> usize {
        if i >= self.len {
            return self.src.len();
        }
        match self.offsets.as_mut() {
            Some(o) => o.source(i),
            None => i,
        }
    }

    /// Writes the removed spans that start before `at` (a source offset) as trivia.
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

    /// Writes the token `text[s, e)` with its source range.
    fn emit(&mut self, k: u16, s: usize, e: usize) {
        let a = self.source(s);
        let last = e.min(self.len);
        let mut b = if last > s {
            self.source(last - 1) + 1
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
}

/// The view's text with the tag-attribute quotes v12 turned into `'` turned so too.
fn tag_quotes(view: &SourceView) -> Vec<u16> {
    let mut text = view.text.clone();
    let Some(mask) = &view.mask else {
        return text;
    };
    let mut at = view.runs.as_deref().map(|r| SourceOffsets::new(r, 0));
    for (i, c) in text.iter_mut().enumerate() {
        if *c != u16::from(b'"') {
            continue;
        }
        let s = match at.as_mut() {
            Some(o) => o.source(i),
            None => i,
        };
        if mask.get(s).is_some_and(|&m| m & QUOTE != 0) {
            *c = u16::from(b'\'');
        }
    }
    text
}
