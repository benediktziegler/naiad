// Ported from @mermaid-js/diagram-ishikawa 13.0.0-alpha.1, `src/parser/lexer.ts` and
// `src/parser/keywords.ts` (upstream copied the source mapping from the kanban lexer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Ishikawa lexer: the rules of v12's `ishikawa.jison` in order. It lexes the text v12 lexed
//! (comments and directives cut out, line breaks as LF, leading blanks trimmed) and maps each
//! token back to its range in the source. Offsets are UTF-16.
//!
//! There are no start conditions and the first rule in order wins; both keywords end in `\b`,
//! so `ishikawa-betax` is `ishikawa` then the text `-betax`, and a keyword is a token wherever
//! a token starts; `\s*%%.*` comes first; a regex `.` stops at LF, U+2028 and U+2029, `[\n]`
//! and `[^\n]` at LF only; `[\s]+[\n]` backtracks to the last line break of a blank run.
//! Every character matches some rule.

use naiad_core::parser_kit::{
    HoleKind, SourceOffsets, SourceView, TokenStream, TokenWriter, cu, first_hole, is_space,
    is_word, kind, local_offset,
};

use crate::tokens as t;

const LF: u32 = 10;
const CR: u16 = 13;
const PERCENT: u32 = b'%' as u32;

/// What a regex `.` does not match, once CRs are LFs.
const DOT_ENDS: [u16; 3] = [10, 0x2028, 0x2029];

/// The header keywords, longest first: the first that matches wins.
const LONGEST_FIRST: [&str; 2] = ["ishikawa-beta", "ishikawa"];

fn lower(c: u32) -> u32 {
    if (65..=90).contains(&c) { c + 32 } else { c }
}

/// The length of the keyword at `text[at]` (`ishikawa-beta` or `ishikawa`, ASCII letters in
/// any case, then `\b`), or 0.
pub(crate) fn keyword_at(text: &[u16], at: usize, end: usize) -> usize {
    for word in LONGEST_FIRST {
        let after = at + word.len();
        if after > end || is_word(cu(text, after)) {
            continue;
        }
        if word
            .bytes()
            .enumerate()
            .all(|(k, b)| lower(cu(text, at + k)) == u32::from(b))
        {
            return word.len();
        }
    }
    0
}

/// Lexes the ishikawa body `src[from…]`; `view` is its source view.
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> TokenStream {
    let mut lexer = IshikawaLexer::new(src, from, view);
    lexer.go();
    lexer.w.finish(src.len())
}

struct IshikawaLexer<'a> {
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
    p: usize,
    /// The next line end of each kind a regex `.` stops at: -2 not looked up, -1 none.
    next_end: [i64; 3],
    /// The next LF at or after the last [`line_end`](Self::line_end) lookup (-2: not looked up).
    next_lf: i64,
}

impl<'a> IshikawaLexer<'a> {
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
            p: start,
            next_end: [-2; 3],
            next_lf: -2,
        };
        let (mut text, at) = lexer.v12_text(&view.text, start);
        lexer.at = at;
        lexer.len = text.len();
        text.push(10);
        lexer.n = text.len();
        lexer.text = text;
        // About one token per eight characters of ishikawa text.
        lexer.w = TokenWriter::new((lexer.len.saturating_sub(start) / 8) + 8);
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
        // At the end jison tries the rules once more on the empty input: `<<EOF>>` matches it.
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

    /// The first LF at or after `q` (the appended one at the latest).
    fn line_end(&mut self, q: usize) -> usize {
        if self.next_lf < q as i64 {
            self.next_lf = self.text[q.min(self.n)..]
                .iter()
                .position(|&c| c == 10)
                .map_or(self.n as i64, |i| (q + i) as i64);
        }
        self.next_lf as usize
    }

    /// The end of the run of `\s` from `q`.
    fn blanks(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && is_space(self.ch(j)) {
            j += 1;
        }
        j
    }

    // --- rules ------------------------------------------------------------------------------

    /// The first rule of `ishikawa.jison` that matches at `p`, written as its token.
    fn step(&mut self, c: u32) {
        let p = self.p;
        // `\s*\%\%.*`.
        let b = if is_space(c) { self.blanks(p) } else { p };
        if self.ch(b) == PERCENT && self.ch(b + 1) == PERCENT {
            let e = self.dot_end(b + 2);
            return self.emit(t::COMMENT_LINE, p, e);
        }
        // `"ishikawa-beta"` and `"ishikawa"` (jison adds `\b` after a literal ending in a
        // letter).
        let k = if lower(c) == 0x69 {
            keyword_at(&self.text, p, self.n)
        } else {
            0
        };
        if k > 0 {
            return self.emit(t::ISHIKAWA, p, p + k);
        }
        if b > p {
            // `[\s]+[\n]`: back from the end of the blank run to its last LF.
            let mut l = b - 1;
            while l > p && self.ch(l) != LF {
                l -= 1;
            }
            if l > p {
                return self.emit(t::SPACE_LINE, p, l + 1);
            }
            // `[\n]+`: one LF (a second one right after it would have been a SPACELINE).
            if c == LF {
                return self.emit(kind::NEWLINE, p, p + 1);
            }
            // `[\s]+`: a blank run with no LF.
            return self.emit(t::SPACE_LIST, p, b);
        }
        // `[^\n]+`: what is left is not `\s`, so not an LF.
        let e = self.line_end(p);
        self.emit(t::TEXT, p, e);
    }
}
