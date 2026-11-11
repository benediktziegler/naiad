// Ported from @mermaid-js/diagram-eventmodeling 13.0.0-alpha.1, `src/parser/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Event modeling lexer: the token rules of v12's Chevrotain lexer (`@mermaid-js/parser@2.0.1`,
//! built from `event-modeling.langium`), in its order:
//!
//!   the keywords, longest first (`eventmodeling` … `rf`, with `->>`, `[[`, `]]`, the backtick
//!   and `.` among them), EM_ID, EM_FID, EM_DATA_INLINE, EM_DATA_BLOCK, EM_ACC_DESCR,
//!   EM_ACC_TITLE, EM_TITLE, EM_WS (skipped), EM_YAML, EM_DIRECTIVE, EM_SINGLE_LINE_COMMENT,
//!   EM_ML_COMMENT, EM_SL_COMMENT (hidden).
//!
//! Every word keyword has EM_ID as its longer alternative, so a word is a keyword only as a
//! whole `[_a-zA-Z]\w*` run, and `eventmodeling` only before `%%`, a `\s` character or the end.
//! EM_ID comes before the title and accessibility rules, so they match only where blanks start
//! them. EM_DATA_INLINE is greedy to the last closer on its line and comes before
//! EM_DATA_BLOCK, whose first closing `}` after a line break in the body wins. Where no rule
//! matches it writes one `Error` token over the characters up to the next offset where one
//! does.
//!
//! It lexes the text v12 lexed (`crate::view`: the directives cut, the comment lines kept, tag
//! quotes read as `'`); every token maps back to its range in the source. Offsets are UTF-16.
//! Every scan is linear in the text: each search for a closer serves every later start before
//! what it found.

use naiad_core::parser_kit::{
    HoleKind, QUOTE, SourceOffsets, SourceView, TokenStream, TokenWriter, code_point_end, cu,
    first_hole, index_of, index_of_unit, is_digit, is_line_end, is_space, is_word, kind,
    local_offset, starts_with,
};

use crate::tokens as t;

const LF: u32 = 10;
const CR: u32 = 13;
const COLON: u32 = b':' as u32;
const DASH: u32 = b'-' as u32;
const PERCENT: u32 = b'%' as u32;
const LBRACE: u32 = b'{' as u32;
const RBRACE: u32 = b'}' as u32;
const LBRACKET: u32 = b'[' as u32;
const RBRACKET: u32 = b']' as u32;
const BACKTICK: u32 = b'`' as u32;
const DOT: u32 = b'.' as u32;
const DQUOTE: u32 = b'"' as u32;
const APOSTROPHE: u32 = b'\'' as u32;
const SLASH: u32 = b'/' as u32;
const STAR: u32 = b'*' as u32;
const UNDERSCORE: u32 = b'_' as u32;

const HEADER: &str = "eventmodeling";

/// The `kind` of a rule that matched and writes no token (EM_WS).
const SKIP: u16 = u16::MAX;

/// EM_DATA_INLINE's openers; their closers are the same characters but `}`.
const OPENERS: [u32; 3] = [LBRACE, DQUOTE, APOSTROPHE];
const CLOSERS: [u16; 3] = [b'}' as u16, b'"' as u16, b'\'' as u16];

/// What a rule found: its end, no match although the character starts it, or no rule.
enum Symbol {
    End(usize),
    Fail,
    None,
}

fn is_break(c: u32) -> bool {
    c == LF || c == CR
}

fn is_blank(c: u32) -> bool {
    c == 32 || c == 9
}

fn is_letter(c: u32) -> bool {
    (u32::from(b'a')..=u32::from(b'z')).contains(&c)
        || (u32::from(b'A')..=u32::from(b'Z')).contains(&c)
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

/// A memoised search: where it last started and what it found.
type Memo = Option<(usize, Option<usize>)>;

/// The memo's answer for a search from `q`, when it holds one.
fn recall(memo: Memo, q: usize) -> Option<Option<usize>> {
    let (from, at) = memo?;
    (q >= from && at.is_none_or(|a| q <= a)).then_some(at)
}

/// Lexes the event modeling body `src[from…]`; `view` comes from `crate::view`.
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> TokenStream {
    EventModelingLexer::new(src, from, view).run()
}

/// The last closer on a line, memoised per closer.
#[derive(Clone, Copy)]
struct LastOnLine {
    end: usize,
    from: usize,
    last: Option<usize>,
}

struct EventModelingLexer<'a> {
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
    line_ends: Memo,
    last_on_line: [Option<LastOnLine>; 3],
    block_closers: Memo,
    braces: Memo,
    comment_ends: Memo,
    yaml_closers: Memo,
    /// A directive whose body starts at or after this has no closing `}%%`.
    directive_fails: usize,
}

impl<'a> EventModelingLexer<'a> {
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
            line_ends: None,
            last_on_line: [None; 3],
            block_closers: None,
            braces: None,
            comment_ends: None,
            yaml_closers: None,
            directive_fails: usize::MAX,
        }
    }

    #[inline]
    fn ch(&self, i: usize) -> u32 {
        cu(&self.text, i)
    }

    fn run(mut self) -> TokenStream {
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
                    self.p = end.max(p + 1);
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
        if is_letter(c) || c == UNDERSCORE {
            return self.word(p);
        }
        match self.symbol(p, c) {
            Symbol::End(e) => return Some(e),
            Symbol::Fail => return None,
            Symbol::None => {}
        }
        if is_space(c) {
            let found = if is_blank(c) {
                self.accessibility(p)
            } else {
                None
            };
            return match found {
                Some(e) => Some(e),
                None => {
                    let e = self.spaces(p);
                    self.matched(SKIP, e)
                }
            };
        }
        self.hidden(p, c)
    }

    /// The keywords that are symbols, EM_FID and the data rules at `p` (`c`).
    fn symbol(&mut self, p: usize, c: u32) -> Symbol {
        let to = |e: Option<usize>| e.map_or(Symbol::Fail, Symbol::End);
        if c == DASH {
            if starts_with(&self.text, p, "->>") {
                return to(self.matched(t::ARROW, p + 3));
            }
            return to(self.yaml(p));
        }
        if c == LBRACKET || c == RBRACKET {
            if self.ch(p + 1) != c {
                return Symbol::Fail;
            }
            let k = if c == LBRACKET {
                t::OPEN_REF
            } else {
                t::CLOSE_REF
            };
            return to(self.matched(k, p + 2));
        }
        if c == BACKTICK {
            return to(self.matched(t::BACKTICK, p + 1));
        }
        if c == DOT {
            return to(self.matched(t::DOT, p + 1));
        }
        if is_digit(c) {
            let mut j = p + 1;
            while j < p + 3 && is_digit(self.ch(j)) {
                j += 1;
            }
            return to(self.matched(t::FRAME_ID, j));
        }
        let Some(which) = OPENERS.iter().position(|&o| o == c) else {
            return Symbol::None;
        };
        let e = self.inline(p, which);
        if e.is_some() || c != LBRACE {
            return to(e);
        }
        to(self.block(p))
    }

    /// The hidden rules after EM_WS: `%%` directives and comments, `/* */` and `//`.
    fn hidden(&mut self, p: usize, c: u32) -> Option<usize> {
        let d = self.ch(p + 1);
        if c == PERCENT && d == PERCENT {
            if let Some(e) = self.directive(p) {
                return Some(e);
            }
            let e = self.line_end(p + 2);
            return self.matched(kind::COMMENT, e);
        }
        if c != SLASH {
            return None;
        }
        if d == STAR {
            return self.block_comment(p);
        }
        if d == SLASH {
            let e = self.line_end(p + 2);
            return self.matched(t::LINE_COMMENT, e);
        }
        None
    }

    // --- rules ------------------------------------------------------------------------------

    /// A word run from a letter or `_`: the keyword it equals, else EM_ID.
    fn word(&mut self, p: usize) -> Option<usize> {
        let mut j = p + 1;
        while is_word(self.ch(j)) {
            j += 1;
        }
        let word = &self.text[p..j];
        let k = if word.len() == HEADER.len() && starts_with(word, 0, HEADER) {
            let c = self.ch(j);
            let ok = j >= self.n || is_space(c) || (c == PERCENT && self.ch(j + 1) == PERCENT);
            if ok { t::HEADER } else { t::ID }
        } else {
            t::keyword(word).unwrap_or(t::ID)
        };
        self.matched(k, j)
    }

    /// EM_DATA_INLINE from `p`, to the last closer of its kind on the line.
    fn inline(&mut self, p: usize, which: usize) -> Option<usize> {
        let end = self.line_end_of(p + 1);
        let memo = match self.last_on_line[which] {
            Some(m) if m.end == end && p >= m.from => m,
            _ => {
                let closer = CLOSERS[which];
                let last = (p + 1..end).rev().find(|&j| self.text[j] == closer);
                let m = LastOnLine { end, from: p, last };
                self.last_on_line[which] = Some(m);
                m
            }
        };
        match memo.last {
            Some(l) if l > p => self.matched(t::DATA_INLINE, l + 1),
            _ => None,
        }
    }

    /// EM_DATA_BLOCK: `\{[\t ]*\r?\n(?:[\S\s]*?\r?\n)?\}(?:\r?\n|(?!\S))`.
    fn block(&mut self, p: usize) -> Option<usize> {
        let b = self.blanks(p + 1);
        let nl = self.newline(b);
        if nl == 0 {
            return None;
        }
        let body = b + nl;
        if let Some(q) = self.block_closer(body + 1) {
            let e = self.closer(q + 1)?;
            return self.matched(t::DATA_BLOCK, e);
        }
        if self.ch(body) != RBRACE {
            return None;
        }
        let e = self.closer(body + 1)?;
        self.matched(t::DATA_BLOCK, e)
    }

    /// The first `}` at or after `q` that follows a line break and is followed by a line
    /// break, a `\s` character or the end.
    fn block_closer(&mut self, q: usize) -> Option<usize> {
        if let Some(at) = recall(self.block_closers, q) {
            return at;
        }
        let mut found = None;
        let mut k = index_of_unit(&self.text, b'}' as u16, q);
        while let Some(i) = k {
            if is_break(self.ch(i.wrapping_sub(1))) && self.closer(i + 1).is_some() {
                found = Some(i);
                break;
            }
            k = index_of_unit(&self.text, b'}' as u16, i + 1);
        }
        self.block_closers = Some((q, found));
        found
    }

    /// EM_ACC_DESCR, EM_ACC_TITLE and EM_TITLE at a blank `p`.
    fn accessibility(&mut self, p: usize) -> Option<usize> {
        let q = self.blanks(p);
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
        let close = match recall(self.braces, b + 1) {
            Some(at) => at,
            None => {
                let at = index_of_unit(&self.text, b'}' as u16, b + 1);
                self.braces = Some((b + 1, at));
                at
            }
        };
        close.map(|c| c + 1)
    }

    /// EM_ML_COMMENT: `/\*[\s\S]*?\*\/` from `p`.
    fn block_comment(&mut self, p: usize) -> Option<usize> {
        let close = match recall(self.comment_ends, p + 2) {
            Some(at) => at,
            None => {
                let at = index_of(&self.text, "*/", p + 2);
                self.comment_ends = Some((p + 2, at));
                at
            }
        };
        let close = close?;
        self.matched(t::BLOCK_COMMENT, close + 2)
    }

    /// EM_YAML: `---[\t ]*\r?\n(?:[\S\s]*?\r?\n)?---(?:\r?\n|(?!\S))`.
    fn yaml(&mut self, p: usize) -> Option<usize> {
        if !starts_with(&self.text, p, "---") {
            return None;
        }
        let b = self.blanks(p + 3);
        let nl = self.newline(b);
        if nl == 0 {
            return None;
        }
        let body = b + nl;
        let from = body + 1;
        let k = match recall(self.yaml_closers, from) {
            Some(at) => at,
            None => {
                let mut found = None;
                let mut j = index_of(&self.text, "---", from);
                while let Some(i) = j {
                    if is_break(self.ch(i.wrapping_sub(1))) && self.closer(i + 3).is_some() {
                        found = Some(i);
                        break;
                    }
                    j = index_of(&self.text, "---", i + 1);
                }
                self.yaml_closers = Some((from, found));
                found
            }
        };
        if let Some(k) = k {
            let e = self.closer(k + 3)?;
            return self.matched(t::YAML, e);
        }
        if !starts_with(&self.text, body, "---") {
            return None;
        }
        let e = self.closer(body + 3)?;
        self.matched(t::YAML, e)
    }

    /// EM_DIRECTIVE: `%%{[\S\s]*?}%%(?:\r?\n|(?!\S))`.
    fn directive(&mut self, p: usize) -> Option<usize> {
        if self.ch(p + 2) != LBRACE {
            return None;
        }
        let body = p + 3;
        if body >= self.directive_fails {
            return None;
        }
        let mut k = index_of(&self.text, "}%%", body);
        while let Some(i) = k {
            if let Some(e) = self.closer(i + 3) {
                return self.matched(kind::DIRECTIVE, e);
            }
            k = index_of(&self.text, "}%%", i + 1);
        }
        self.directive_fails = body;
        None
    }

    /// `(?:\r?\n|(?!\S))` at `q`: its end.
    fn closer(&self, q: usize) -> Option<usize> {
        let nl = self.newline(q);
        if nl > 0 {
            return Some(q + nl);
        }
        (q >= self.n || is_space(self.ch(q))).then_some(q)
    }

    // --- scans ------------------------------------------------------------------------------

    /// The first line terminator of regex `.` at or after `q`.
    fn line_end_of(&mut self, q: usize) -> usize {
        if let Some(Some(at)) = recall(self.line_ends, q) {
            return at;
        }
        let mut j = q;
        while j < self.n && !is_line_end(self.ch(j)) {
            j += 1;
        }
        self.line_ends = Some((q, Some(j)));
        j
    }

    /// The length of the line break at `q`; a CR that ends the source is one on its own.
    fn newline(&self, q: usize) -> usize {
        let nl = newline_at(&self.text, q);
        if nl == 2 && q + 1 == self.len { 1 } else { nl }
    }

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

    /// The end of the character v12 dropped at `b`, which belongs to the token before it.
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
