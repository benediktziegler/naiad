// Ported from @mermaid-js/diagram-treeview 13.0.0, `src/parser/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! TreeView lexer: the token rules of v12's Chevrotain lexer (`@mermaid-js/parser@2.0.1`, built
//! from `treeView.langium`), in its order:
//!
//!   `treeView` or `treeView-beta` (longer alternative BARE_NAME), ACC_DESCR, ACC_TITLE, TITLE,
//!   CLASS_ANNOTATION, ICON_ANNOTATION, DESC_ANNOTATION, INDENTATION, QUOTED_NAME,
//!   WS (skipped, never reached), ML_COMMENT (hidden), NL (skipped), BARE_NAME.
//!
//! The first rule in order wins, except that the keyword gives way to a longer bare name.
//! INDENTATION is not tied to line starts: every blank run that no annotation or accessibility
//! rule takes is one. Line breaks are `kind::NEWLINE` tokens for the parser's diagnostics.
//! Where no rule matches it writes one `Error` token over the characters up to the next offset
//! where one does.
//!
//! It lexes the text v12 lexed: the source view cuts the comment lines, directives and dropped
//! `;` v12 removed and marks the tag quotes it turned into `'`; then v12's box-drawing pass
//! rewrites pasted `tree(1)` output. Every token maps back to its range in the source. Offsets
//! are UTF-16; every scan is linear in the text.

use naiad_core::parser_kit::{
    HoleKind, QUOTE, SourceOffsets, SourceView, TokenStream, TokenWriter, code_point_end, cook, cu,
    first_hole, index_of_unit, is_space, is_word, kind, local_offset, starts_with,
};

use crate::boxdraw::{BoxDrawing, Rewrite, box_drawing};
use crate::text::amp_entities;
use crate::tokens::{self as t, HEADER, HEADER_BETA};

const LF: u32 = 10;
const CR: u32 = 13;
const COLON: u32 = b':' as u32;
const DASH: u32 = b'-' as u32;
const HASH: u32 = b'#' as u32;
const PERCENT: u32 = b'%' as u32;
const LBRACE: u32 = b'{' as u32;
const RPAREN: u32 = b')' as u32;
const DQUOTE: u32 = b'"' as u32;
const APOSTROPHE: u32 = b'\'' as u32;
const UNDERSCORE: u32 = b'_' as u32;

const ICON: &str = "icon(";

fn is_break(c: u32) -> bool {
    c == LF || c == CR
}

fn is_blank(c: u32) -> bool {
    c == 32 || c == 9
}

/// `[A-Za-z_]`.
fn is_name_start(c: u32) -> bool {
    (u32::from(b'a')..=u32::from(b'z')).contains(&c)
        || (u32::from(b'A')..=u32::from(b'Z')).contains(&c)
        || c == UNDERSCORE
}

/// `[\w-]`.
fn is_name_char(c: u32) -> bool {
    is_word(c) || c == DASH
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

/// The lexed body: its tokens, what the box pass did, and each token's text.
pub struct Lexed {
    /// Every token, trivia and line breaks included, then `EOF`.
    pub tokens: TokenStream,
    /// What v12's box pass did.
    pub box_drawing: BoxDrawing,
    /// Each token's start and end in the rewritten text, when the box pass rewrote it (`None`
    /// for a removed span).
    spans: Vec<Option<(usize, usize)>>,
    /// The rewritten text's length without its last line break.
    len: usize,
}

impl Lexed {
    fn rewrite(&self) -> Option<&Rewrite> {
        match &self.box_drawing {
            BoxDrawing::None => None,
            BoxDrawing::Rewrite(r) | BoxDrawing::Error(_, r) => Some(r),
        }
    }

    /// The text of token `j` as v12's lexer read it (the box pass's on a rewritten line),
    /// entities written `&name;`.
    pub fn text(&self, j: usize, src: &[u16], view: &SourceView) -> Vec<u16> {
        if let Some(r) = self.rewrite()
            && let Some(Some((s, e))) = self.spans.get(j)
        {
            let e = (*e).min(self.len);
            return amp_entities(&r.text[(*s).min(e)..e]);
        }
        let s = self.tokens.start.get(j).map_or(0, |&s| s as usize);
        let e = self.tokens.end.get(j).map_or(0, |&e| e as usize);
        cook(src, s, e, view)
    }
}

/// The source offset of the box pass's input offset `v`.
pub fn source_of(view: &SourceView, v: usize) -> usize {
    match view.runs.as_deref() {
        Some(r) => SourceOffsets::new(r, v).source(v),
        None => v,
    }
}

/// Lexes the treeView body `src[from…]`; `view` comes from core's source view with default
/// options. When v12's box-drawing pass would have thrown, the text is lexed as rewritten
/// with the rejected lines dropped, so the parser still reads the other lines.
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> Lexed {
    TreeViewLexer::new(src, from, view).run()
}

struct TreeViewLexer<'a> {
    src: &'a [u16],
    view: &'a SourceView,
    /// The text v12's lexer read, plus the line break v12 appended.
    text: Vec<u16>,
    /// Length of `text` without the appended line break.
    len: usize,
    n: usize,
    box_drawing: BoxDrawing,
    rewritten: bool,
    offsets: Option<SourceOffsets<'a>>,
    hole: usize,
    w: TokenWriter,
    spans: Vec<Option<(usize, usize)>>,
    p: usize,
    /// The kind of the last match of `scan`.
    kind: u16,
    /// Where the last `}` search started and what it found.
    brace: Option<(usize, Option<usize>)>,
}

impl<'a> TreeViewLexer<'a> {
    fn new(src: &'a [u16], from: usize, view: &'a SourceView) -> Self {
        let view_text = tag_quotes(view);
        let mut p = local_offset(view, from);
        // v12 trimmed leading blanks (after removing comment lines) before its parser ran.
        while p < view_text.len() && is_space(u32::from(view_text[p])) {
            p += 1;
        }
        let box_drawing = box_drawing(&view_text, p);
        let (text, len, p, rewritten) = match &box_drawing {
            BoxDrawing::None => {
                let len = view_text.len();
                let mut text = view_text;
                text.push(LF as u16);
                (text, len, p, false)
            }
            BoxDrawing::Rewrite(r) | BoxDrawing::Error(_, r) => {
                (r.text.clone(), r.text.len().saturating_sub(1), 0, true)
            }
        };
        let n = text.len();
        let capacity = (len.saturating_sub(p) >> 2) + 8;
        Self {
            src,
            view,
            text,
            len,
            n,
            box_drawing,
            rewritten,
            offsets: view.runs.as_deref().map(|r| SourceOffsets::new(r, 0)),
            hole: first_hole(view, from),
            w: TokenWriter::new(capacity),
            spans: Vec::with_capacity(capacity),
            p,
            kind: kind::ERROR,
            brace: None,
        }
    }

    #[inline]
    fn ch(&self, i: usize) -> u32 {
        cu(&self.text, i)
    }

    fn run(mut self) -> Lexed {
        let mut error: Option<usize> = None;
        while self.p < self.n {
            let p = self.p;
            match self.scan(p) {
                None => {
                    error.get_or_insert(p);
                    self.p = code_point_end(&self.text, p);
                }
                Some(end) => {
                    if let Some(e) = error.take() {
                        self.emit(kind::ERROR, e, p);
                    }
                    self.emit(self.kind, p, end);
                    self.p = end.max(p + 1);
                }
            }
        }
        self.trivia(self.src.len() + 1);
        let tokens = self.w.finish(self.src.len());
        self.spans.push(None);
        Lexed {
            tokens,
            box_drawing: self.box_drawing,
            spans: self.spans,
            len: self.len,
        }
    }

    fn matched(&mut self, k: u16, end: usize) -> Option<usize> {
        self.kind = k;
        Some(end)
    }

    /// `treeView-beta(?:(?=%%)|(?!\S))` anywhere, or bare `treeView(?:(?=%%)|(?!\S))` (D946),
    /// each giving way to a longer bare name. Upstream's `seenToken` guard is never set, so the
    /// bare header is open wherever it is.
    fn header_at(&mut self, p: usize) -> Option<usize> {
        let word = if starts_with(&self.text, p, HEADER_BETA) {
            HEADER_BETA
        } else if starts_with(&self.text, p, HEADER) {
            HEADER
        } else {
            return None;
        };
        let e = p + word.len();
        let d = self.ch(e);
        if e >= self.n || is_space(d) || (d == PERCENT && self.ch(e + 1) == PERCENT) {
            let bare = self.bare_name(p);
            return if bare > e {
                self.matched(t::BARE_NAME, bare)
            } else {
                self.matched(t::TREEVIEW_BETA, e)
            };
        }
        None
    }

    /// The end of the rule that matches at `p` (its kind in `self.kind`), or `None`.
    fn scan(&mut self, p: usize) -> Option<usize> {
        let c = self.ch(p);
        if let Some(end) = self.header_at(p) {
            return Some(end);
        }
        let blank = is_blank(c);
        let q = if blank { self.blanks(p) } else { p };
        let mut e = self.accessibility(q);
        if e.is_none() && blank {
            e = self.annotation(q);
        }
        if e.is_none() && blank {
            e = self.matched(t::INDENTATION, q);
        }
        if e.is_none() && (c == DQUOTE || c == APOSTROPHE) {
            e = self.quoted(p, c);
        }
        if e.is_none() && c == PERCENT && self.ch(p + 1) == PERCENT {
            let end = self.line_end(p + 2);
            e = self.matched(kind::COMMENT, end);
        }
        if e.is_none() && is_break(c) {
            e = self.matched(kind::NEWLINE, p + newline_at(&self.text, p));
        }
        if e.is_none() {
            let bare = self.bare_name(p);
            if bare > p {
                e = self.matched(t::BARE_NAME, bare);
            }
        }
        e
    }

    // --- rules ------------------------------------------------------------------------------

    /// ACC_DESCR, ACC_TITLE and TITLE at `q`, the end of the blank run they all start with.
    fn accessibility(&mut self, q: usize) -> Option<usize> {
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

    /// CLASS_ANNOTATION, ICON_ANNOTATION and DESC_ANNOTATION at `q`, the end of the blank run
    /// before it.
    fn annotation(&mut self, q: usize) -> Option<usize> {
        let c = self.ch(q);
        if c == COLON && starts_with(&self.text, q, ":::") {
            let r = self.blanks(q + 3);
            if !is_name_start(self.ch(r)) {
                return None;
            }
            let e = self.name_chars(r + 1);
            return self.matched(t::CLASS_ANNOTATION, e);
        }
        if starts_with(&self.text, q, ICON) {
            let mut r = self.name_chars(q + ICON.len());
            if self.ch(r) == COLON {
                let s = self.name_chars(r + 1);
                if s > r + 1 {
                    r = s;
                }
            }
            return if self.ch(r) == RPAREN {
                self.matched(t::ICON_ANNOTATION, r + 1)
            } else {
                None
            };
        }
        if c == HASH && self.ch(q + 1) == HASH {
            let e = self.line_end(q + 2);
            return self.matched(t::DESC_ANNOTATION, e);
        }
        None
    }

    /// QUOTED_NAME: `"[^"]*"` or `'[^']*'`.
    fn quoted(&mut self, p: usize, quote: u32) -> Option<usize> {
        let close = index_of_unit(&self.text, quote as u16, p + 1)?;
        self.matched(t::QUOTED_NAME, close + 1)
    }

    /// BARE_NAME's end from `p`, or `p` when none starts there. The lookahead is checked once
    /// per blank run.
    fn bare_name(&self, p: usize) -> usize {
        let c = self.ch(p);
        if p >= self.len || is_blank(c) || is_break(c) || c == DQUOTE || c == APOSTROPHE {
            return p;
        }
        if self.annotation_at(p, false) {
            return p;
        }
        let mut j = p + 1;
        while j < self.n {
            let d = self.ch(j);
            if is_break(d) {
                break;
            }
            if is_blank(d) {
                let k = self.blanks(j);
                if self.annotation_at(k, true) {
                    break;
                }
                j = k;
                continue;
            }
            j += 1;
        }
        j
    }

    /// Whether an annotation starts at `k`: `:::`, `icon(` or `##`; after a blank run (`run`)
    /// the `:::` needs `[ \t]*[A-Za-z_]` after it.
    fn annotation_at(&self, k: usize, run: bool) -> bool {
        let c = self.ch(k);
        if c == COLON && starts_with(&self.text, k, ":::") {
            return !run || is_name_start(self.ch(self.blanks(k + 3)));
        }
        if c == HASH {
            return self.ch(k + 1) == HASH;
        }
        starts_with(&self.text, k, ICON)
    }

    // --- scans ------------------------------------------------------------------------------

    fn scan_while(&self, q: usize, pred: impl Fn(u32) -> bool) -> usize {
        let mut j = q;
        while j < self.n && pred(self.ch(j)) {
            j += 1;
        }
        j
    }

    fn name_chars(&self, q: usize) -> usize {
        self.scan_while(q, is_name_char)
    }

    fn blanks(&self, q: usize) -> usize {
        self.scan_while(q, is_blank)
    }

    fn spaces(&self, q: usize) -> usize {
        self.scan_while(q, is_space)
    }

    fn line_end(&self, q: usize) -> usize {
        self.scan_while(q, |c| !is_break(c))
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
        let at = index_of_unit(&self.text, u16::from(b'}'), q);
        self.brace = Some((q, at));
        at
    }

    // --- offsets and output -----------------------------------------------------------------

    fn source(&mut self, v: usize) -> usize {
        match self.offsets.as_mut() {
            Some(o) => o.source(v),
            None => v,
        }
    }

    fn rewrite(&self) -> Option<&Rewrite> {
        match &self.box_drawing {
            BoxDrawing::None => None,
            BoxDrawing::Rewrite(r) | BoxDrawing::Error(_, r) => Some(r),
        }
    }

    /// Source offset of the first source character `text[i]` stands for.
    fn source_start(&mut self, i: usize) -> usize {
        if i >= self.len {
            return self.src.len();
        }
        let v = self
            .rewrite()
            .map_or(i, |r| r.first.get(i).copied().unwrap_or(0));
        self.source(v)
    }

    /// Source offset of the last source character `text[i]` stands for.
    fn source_last(&mut self, i: usize) -> usize {
        let v = self
            .rewrite()
            .map_or(i, |r| r.last.get(i).copied().unwrap_or(0));
        self.source(v)
    }

    /// Writes the removed spans that start before `at` (a source offset) as trivia.
    fn trivia(&mut self, at: usize) {
        while let Some(h) = self.view.holes.get(self.hole) {
            if h.start >= at {
                break;
            }
            let k = match h.kind {
                HoleKind::Comment => Some(kind::COMMENT),
                HoleKind::Directive => Some(kind::DIRECTIVE),
                HoleKind::Drop => None,
            };
            if let Some(k) = k {
                self.w.push(k, h.start, h.end);
                self.spans.push(None);
            }
            self.hole += 1;
        }
    }

    /// Writes the token `text[s, e)` with its source range.
    fn emit(&mut self, k: u16, s: usize, e: usize) {
        let a = self.source_start(s);
        let last = e.min(self.len);
        let mut b = if last > s {
            self.source_last(last - 1) + 1
        } else {
            a
        };
        if b < a {
            b = a;
        }
        if !self.view.holes.is_empty() {
            self.trivia(a);
            if b > a {
                b = self.drop_at(b);
            }
        }
        self.w.push(k, a, b);
        self.spans.push(self.rewritten.then_some((s, e)));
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
