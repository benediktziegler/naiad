// Ported from @mermaid-js/diagram-kanban 13.0.0-alpha.1, `src/parser/lexer.ts` (upstream copied
// it from the mindmap lexer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Kanban lexer: a state machine mirroring the start conditions and rule order of v12's
//! `kanban.jison` (a fork of `mindmap.jison` with shape data). It lexes the text v12 lexed
//! (comments and directives cut out, line breaks as LF) and maps each token back to its range in the source. Offsets are UTF-16.
//!
//! The first rule in order wins; the lexer is case-insensitive and `kanban` ends in `\b`;
//! `\s*%%.*` comes first; a regex `.` stops at LF, U+2028 and U+2029; `[\s]+[\n]` backtracks
//! to the last line break of a blank run; `<NODE>[^\)\]\(\}]+` and `<ICON>[^\)]+` span line
//! breaks. Shape data: `@{` is tried first in INITIAL; inside, `[^}^"]+` (line breaks
//! included) and each `"` are tokens, and so is a quoted run's text. jison throws on a `{` or
//! `}` outside a shape, an `@` that starts no `@{`, a `^` in shape data, a lone backtick or
//! quote in a markdown string and a U+2028 or U+2029 after `:::`; each is a one-character
//! error token.

use naiad_core::parser_kit::{
    HoleKind, SourceOffsets, SourceView, TokenStream, TokenWriter, cu, first_hole, is_line_end,
    is_space, is_word, kind, local_offset,
};

use crate::tokens as t;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum S {
    Initial,
    Node,
    NStr,
    NStr2,
    Icon,
    Class,
    ShapeData,
    ShapeDataStr,
}

const LF: u32 = 10;
const CR: u16 = 13;
const DQUOTE: u32 = b'"' as u32;
const BACKTICK: u32 = b'`' as u32;
const COLON: u32 = b':' as u32;
const PERCENT: u32 = b'%' as u32;
const DASH: u32 = b'-' as u32;
const LPAREN: u32 = b'(' as u32;
const RPAREN: u32 = b')' as u32;
const LBRACKET: u32 = b'[' as u32;
const RBRACKET: u32 = b']' as u32;
const LBRACE: u32 = b'{' as u32;
const RBRACE: u32 = b'}' as u32;
const AT: u32 = b'@' as u32;
const CARET: u32 = b'^' as u32;

/// What a regex `.` does not match, once CRs are LFs.
const DOT_ENDS: [u16; 3] = [10, 0x2028, 0x2029];

fn lower(c: u32) -> u32 {
    if (65..=90).contains(&c) { c + 32 } else { c }
}

/// Lexes the kanban body `src[from…]`; `view` is its source view. Also returns the source
/// start of a quoted run of shape data that ran to the end of the text (its text gains the
/// line break v12 appended).
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> (TokenStream, Option<usize>) {
    let mut lexer = KanbanLexer::new(src, from, view);
    lexer.go();
    let open = lexer.open_run;
    (lexer.finish(), open)
}

struct KanbanLexer<'a> {
    src: &'a [u16],
    /// The text v12 lexed (line breaks as LF), plus the line break v12 appended.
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
    stack: Vec<S>,
    state: S,
    p: usize,
    /// The next line end of each kind a regex `.` stops at: -2 not looked up, -1 none.
    next_end: [i64; 3],
    /// The source start of a quoted run of shape data that ran to the end of the text.
    open_run: Option<usize>,
}

impl<'a> KanbanLexer<'a> {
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
            stack: Vec::new(),
            state: S::Initial,
            p: start,
            next_end: [-2; 3],
            open_run: None,
        };
        let (mut text, at) = lexer.v12_text(&view.text, start);
        lexer.at = at;
        lexer.len = text.len();
        text.push(10);
        lexer.n = text.len();
        lexer.text = text;
        lexer.w = TokenWriter::new((lexer.len.saturating_sub(start) / 6) + 8);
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

    #[inline]
    fn ch(&self, i: usize) -> u32 {
        cu(&self.text, i)
    }

    fn go(&mut self) {
        // v12 trimmed leading blanks (after removing comments) before lexing.
        while self.p < self.len && is_space(self.ch(self.p)) {
            self.p += 1;
        }
        while self.p < self.n {
            let c = self.ch(self.p);
            self.step(c);
        }
        // At the end jison tries the rules once more on the empty input: only INITIAL's
        // `<<EOF>>` matches it.
        if self.state == S::Initial {
            self.emit(t::EOF, self.len, self.len);
        }
        self.trivia(self.src.len() + 1);
    }

    fn finish(self) -> TokenStream {
        let len = self.src.len();
        self.w.finish(len)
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

    /// Writes the token `text[p, end)` and enters `state` (jison `begin`).
    fn begin(&mut self, k: u16, end: usize, state: S) {
        self.emit(k, self.p, end);
        self.stack.push(self.state);
        self.state = state;
    }

    /// Writes the token `text[p, end)` and leaves the current state (jison `popState`).
    fn pop(&mut self, k: u16, end: usize) {
        self.emit(k, self.p, end);
        self.state = self.stack.pop().unwrap_or(S::Initial);
    }

    // --- scans ------------------------------------------------------------------------------

    /// The first line end a regex `.` stops at, at or after `q`, else the end. Each kind's
    /// next one is kept, and `q` never decreases, so all calls cost one pass.
    fn dot_end(&mut self, q: usize) -> usize {
        let mut min = self.n;
        for (k, &stop) in DOT_ENDS.iter().enumerate() {
            let mut e = self.next_end[k];
            if e != -1 && e < q as i64 {
                e = self.text[q.min(self.n)..]
                    .iter()
                    .position(|&c| c == stop)
                    .map_or(-1, |i| (q + i) as i64);
                self.next_end[k] = e;
            }
            if e != -1 && (e as usize) < min {
                min = e as usize;
            }
        }
        min
    }

    /// The end of the run of `\s` from `q`.
    fn blanks(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && is_space(self.ch(j)) {
            j += 1;
        }
        j
    }

    fn literal(&self, word: &str, q: usize) -> bool {
        if q + word.len() > self.n {
            return false;
        }
        word.bytes()
            .enumerate()
            .all(|(k, b)| lower(self.ch(q + k)) == u32::from(b))
    }

    fn pair(&self, q: usize, a: u32, b: u32) -> bool {
        self.ch(q) == a && self.ch(q + 1) == b
    }

    // --- states -----------------------------------------------------------------------------

    fn step(&mut self, c: u32) {
        match self.state {
            S::Initial => self.initial(c),
            S::Node => self.node(c),
            S::NStr => self.nstr(c),
            S::NStr2 => self.nstr2(c),
            S::Icon => self.icon(c),
            S::Class => self.class_state(c),
            S::ShapeData => self.shape_data(c),
            S::ShapeDataStr => self.shape_data_str(c),
        }
    }

    fn initial(&mut self, c: u32) {
        let p = self.p;
        // `\@\{`, tried before every other rule.
        if c == AT && self.ch(p + 1) == LBRACE {
            return self.begin(t::SHAPE_DATA_START, p + 2, S::ShapeData);
        }
        // `\s*\%\%.*`.
        let b = if is_space(c) { self.blanks(p) } else { p };
        if self.pair(b, PERCENT, PERCENT) {
            let e = self.dot_end(b + 2);
            return self.emit(t::SPACE_LINE, p, e);
        }
        // `kanban` (`\b` after it).
        if lower(c) == 0x6b && self.literal("kanban", p) && !is_word(self.ch(p + 6)) {
            return self.emit(t::KANBAN, p, p + 6);
        }
        if c == COLON {
            // `:::` and `::icon(`.
            if self.pair(p + 1, COLON, COLON) {
                return self.begin(t::CLASS_START, p + 3, S::Class);
            }
            if self.literal("::icon(", p) {
                return self.begin(t::ICON_START, p + 7, S::Icon);
            }
        }
        if is_space(c) {
            // `[\s]+[\n]`: back from the end of the blank run to its last LF.
            let mut l = b - 1;
            while l > p && self.ch(l) != LF {
                l -= 1;
            }
            if l > p {
                return self.emit(t::SPACE_LINE, p, l + 1);
            }
            // `[\n]+`.
            if c == LF {
                let mut e = p + 1;
                while self.ch(e) == LF {
                    e += 1;
                }
                return self.emit(kind::NEWLINE, p, e);
            }
        }
        let open = opener(c, self.ch(p + 1));
        if open > 0 {
            return self.begin(t::NODE_DSTART, p + open, S::Node);
        }
        // `[\s]+`.
        if is_space(c) {
            return self.emit(t::SPACE_LIST, p, b);
        }
        // `[^\(\[\n\)\{\}@]+`.
        let mut e = p;
        while e < self.n && !is_id_stop(self.ch(e)) {
            e += 1;
        }
        if e > p {
            self.emit(t::NODE_ID, p, e);
        } else {
            // A `{` that starts no `{{`, a `}`, or an `@` that starts no `@{`: no rule
            // matches, jison throws.
            self.emit(kind::ERROR, p, p + 1);
        }
    }

    fn node(&mut self, c: u32) {
        let p = self.p;
        let d = self.ch(p + 1);
        if c == DQUOTE {
            if d == BACKTICK {
                self.begin(t::MD_STRING_START, p + 2, S::NStr2);
            } else {
                self.begin(t::STRING_START, p + 1, S::NStr);
            }
            return;
        }
        let close = closer(c, d);
        if close > 0 {
            return self.pop(t::NODE_DEND, p + close);
        }
        // `[^\)\]\(\}]+`, line breaks included.
        if c != RBRACE {
            let mut e = p + 1;
            while e < self.n && !is_descr_stop(self.ch(e)) {
                e += 1;
            }
            return self.emit(t::NODE_DESCR, p, e);
        }
        // `.+(?!\(\()` at a lone `}`: the rest of the line.
        let e = self.dot_end(p);
        self.emit(t::NODE_DESCR, p, e);
    }

    /// `"` closes; `[^"]+` is the text.
    fn nstr(&mut self, c: u32) {
        let p = self.p;
        if c == DQUOTE {
            return self.pop(t::STRING_END, p + 1);
        }
        let e = self.text[p..]
            .iter()
            .position(|&c| c == b'"' as u16)
            .map_or(self.n, |i| p + i);
        self.emit(t::NODE_DESCR, p, e);
    }

    /// Not a backtick or quote: the text; a backtick then a quote closes; a lone one of them
    /// matches no rule.
    fn nstr2(&mut self, c: u32) {
        let p = self.p;
        if c != BACKTICK && c != DQUOTE {
            let mut e = p + 1;
            while e < self.n && self.ch(e) != BACKTICK && self.ch(e) != DQUOTE {
                e += 1;
            }
            return self.emit(t::NODE_DESCR, p, e);
        }
        if self.pair(p, BACKTICK, DQUOTE) {
            self.pop(t::MD_STRING_END, p + 2);
        } else {
            self.emit(kind::ERROR, p, p + 1);
        }
    }

    /// `)` closes; `[^\)]+` is the icon, line breaks included.
    fn icon(&mut self, c: u32) {
        let p = self.p;
        if c == RPAREN {
            return self.pop(t::ICON_END, p + 1);
        }
        let e = self.text[p..]
            .iter()
            .position(|&c| c == b')' as u16)
            .map_or(self.n, |i| p + i);
        self.emit(t::ICON, p, e);
    }

    /// `.+` is the class, to the line end; a line break right away ends it with no class.
    fn class_state(&mut self, c: u32) {
        let p = self.p;
        if !is_line_end(c) {
            let e = self.dot_end(p);
            self.pop(t::CLASS, e);
        } else if c == LF {
            self.pop(t::CLASS_END, p + 1);
        } else {
            // U+2028 and U+2029: neither `.` nor `\n` matches them.
            self.emit(kind::ERROR, p, p + 1);
        }
    }

    /// `"` opens a quoted run; `[^}^"]+` is the data, line breaks included; `}` closes; a `^`
    /// matches no rule.
    fn shape_data(&mut self, c: u32) {
        let p = self.p;
        if c == DQUOTE {
            return self.begin(t::SHAPE_DATA_QUOTE, p + 1, S::ShapeDataStr);
        }
        if c == RBRACE {
            return self.pop(t::SHAPE_DATA_END, p + 1);
        }
        if c == CARET {
            return self.emit(kind::ERROR, p, p + 1);
        }
        let mut e = p + 1;
        while e < self.n && !is_data_stop(self.ch(e)) {
            e += 1;
        }
        self.emit(t::SHAPE_DATA, p, e);
    }

    /// `"` closes the quoted run; `[^"]+` is its text, line breaks included.
    fn shape_data_str(&mut self, c: u32) {
        let p = self.p;
        if c == DQUOTE {
            return self.pop(t::SHAPE_DATA_QUOTE, p + 1);
        }
        let e = self.text[p..].iter().position(|&c| c == b'"' as u16);
        if e.is_none() {
            self.open_run = Some(self.source(p));
        }
        self.emit(t::SHAPE_DATA_STR, p, e.map_or(self.n, |i| p + i));
    }
}

/// The characters `[^\(\[\n\)\{\}@]` (an item id) stops at.
fn is_id_stop(c: u32) -> bool {
    matches!(c, LPAREN | LBRACKET | LF | RPAREN | LBRACE | RBRACE | AT)
}

/// The characters `[^}^"]` (shape data outside quotes) stops at.
fn is_data_stop(c: u32) -> bool {
    matches!(c, RBRACE | CARET | DQUOTE)
}

/// The characters `[^\)\]\(\}]` (a shape's text) stops at.
fn is_descr_stop(c: u32) -> bool {
    matches!(c, RPAREN | RBRACKET | LPAREN | RBRACE)
}

/// The length of the shape opener at `c d`, or 0.
fn opener(c: u32, d: u32) -> usize {
    match c {
        DASH => usize::from(d == RPAREN) * 2,
        LPAREN => {
            if d == DASH || d == LPAREN {
                2
            } else {
                1
            }
        }
        RPAREN => {
            if d == RPAREN {
                2
            } else {
                1
            }
        }
        LBRACE => usize::from(d == LBRACE) * 2,
        LBRACKET => 1,
        _ => 0,
    }
}

/// The length of the shape closer at `c d`, or 0.
fn closer(c: u32, d: u32) -> usize {
    match c {
        RPAREN => {
            if d == RPAREN {
                2
            } else {
                1
            }
        }
        RBRACKET => 1,
        RBRACE => usize::from(d == RBRACE) * 2,
        LPAREN => {
            if d == DASH || d == LPAREN {
                2
            } else {
                1
            }
        }
        DASH => usize::from(d == RPAREN) * 2,
        _ => 0,
    }
}
