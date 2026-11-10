// Ported from @mermaid-js/diagram-sankey 13.0.0-alpha.1, `src/parser/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Sankey lexer: a state machine mirroring the start conditions and rule order of v12's
//! `sankey.jison`.
//!
//! It lexes the text v12's lexer received, built from the source without rewriting it, and maps
//! each token back to its source range:
//! - core's source view cuts out comments and directives, marks the `"` that `cleanupText`
//!   turned into `'` (inside `<tag a="x">`) and drops the `;` that `encodeEntities` took off a
//!   `style…:…#…;` line; CRLF and lone CR are LF;
//! - `encodeEntities` turned each `#name;` / `#123;` into a placeholder that starts with a
//!   non-ASCII character: here one character outside printable ASCII stands for the entity;
//! - `prepareTextForParsing` trimmed blanks and line breaks off both ends of the whole text and
//!   collapsed each run of line breaks into one; a collapsed run is one `NEWLINE` (or part of an
//!   `ESCAPED_TEXT`) whose range covers it.
//!
//! Comments and directives are trivia tokens, each with its own range, in source order; so is a
//! dropped `;` that no token took (`SPACE`).
//!
//! jison facts it reproduces: the first rule in order wins, even an empty match; the lexer is
//! case-insensitive (ASCII letters only) and both keywords end in `\b`; `sankey-beta` is tried
//! before `sankey`, and neither outside INITIAL; at the end of the text jison tries the rules
//! once more on the empty input: `<<EOF>>` outside quotes, an empty `ESCAPED_TEXT` inside them.
//! On a character outside printable ASCII (other than a line break) jison matched the empty
//! string forever; here one `ERROR` covers each run of such characters, in the same state.
//! Offsets are UTF-16; every scan is linear.

use naiad_core::parser_kit::{
    HoleKind, QUOTE, SourceOffsets, SourceView, cu, first_hole, is_space, is_word, kind,
    local_offset,
};

use crate::tokens as t;

const LF: u32 = 10;
const CR: u32 = 13;
const DQUOTE: u32 = b'"' as u32;
const COMMA: u32 = b',' as u32;
const HASH: u32 = b'#' as u32;
const SEMI: u32 = b';' as u32;

/// Stands for an entity placeholder in v12's text: a character no rule consumes.
const ENTITY: u16 = 0xb6;

/// Start conditions of `sankey.jison`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Initial,
    Csv,
    EscapedText,
}

/// `{TEXTDATA}`: printable ASCII but `"` and `,`.
fn is_text_data(c: u32) -> bool {
    (0x20..=0x7e).contains(&c) && c != DQUOTE && c != COMMA
}

/// A character no rule consumes in any state: outside printable ASCII, and not a line break.
fn is_stall(c: u32) -> bool {
    !(0x20..=0x7e).contains(&c) && c != LF
}

/// ASCII lower case.
fn lower(c: u32) -> u32 {
    if (65..=90).contains(&c) { c + 32 } else { c }
}

/// One token: its kind, its source range, and its range in v12's text (`None` for trivia).
#[derive(Debug, Clone, Copy)]
pub struct Tok {
    /// Its kind.
    pub kind: u16,
    /// Start, in the source.
    pub start: usize,
    /// End, in the source.
    pub end: usize,
    v: Option<(usize, usize)>,
}

/// The tokens of a sankey body, trivia included, ending with `kind::EOF`.
#[derive(Debug, Clone)]
pub struct Lexed {
    /// The tokens.
    pub tokens: Vec<Tok>,
    text: Vec<u16>,
}

impl Lexed {
    /// Token `j`'s text as v12's lexer matched it; an error's (and trivia's) is the source's.
    pub fn text<'a>(&'a self, j: usize, src: &'a [u16]) -> &'a [u16] {
        let Some(tok) = self.tokens.get(j) else {
            return &[];
        };
        match tok.v {
            Some((a, b)) if tok.kind != kind::ERROR => &self.text[a..b],
            _ => &src[tok.start.min(src.len())..tok.end.min(src.len())],
        }
    }
}

/// v12's text with the source offsets of each of its characters.
struct V12 {
    text: Vec<u16>,
    start: Vec<usize>,
    end: Vec<usize>,
}

/// Lexes the sankey body `src[from…]`; `view` is its source view (core's default options).
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> Lexed {
    SankeyLexer::new(src, from, view).run()
}

/// v12's rewrites before sankey's own: CRs as LFs, tag quotes as `'`, entities.
fn rewrite(from: usize, view: &SourceView) -> V12 {
    let raw = &view.text;
    let begin = local_offset(view, from);
    let mut offsets = view.runs.as_deref().map(|r| SourceOffsets::new(r, begin));
    let mut at = |q: usize| offsets.as_mut().map_or(q, |o| o.source(q));
    let size = raw.len().saturating_sub(begin);
    let mut v = V12 {
        text: Vec::with_capacity(size),
        start: Vec::with_capacity(size),
        end: Vec::with_capacity(size),
    };
    let mut q = begin;
    while q < raw.len() {
        let c = u32::from(raw[q]);
        let a = at(q);
        if c == CR {
            // A CRLF in the source is one line break; a CR and an LF that a removed span left
            // side by side were two to v12, which turned CRs into LFs before removing anything.
            let crlf = cu(raw, q + 1) == LF && q + 1 < raw.len() && at(q + 1) == a + 1;
            v.text.push(10);
            v.start.push(a);
            v.end.push(a + if crlf { 2 } else { 1 });
            q += if crlf { 2 } else { 1 };
            continue;
        }
        if c == DQUOTE
            && view
                .mask
                .as_ref()
                .is_some_and(|m| m.get(a).is_some_and(|&b| b & QUOTE != 0))
        {
            v.text.push(u16::from(b'\''));
            v.start.push(a);
            v.end.push(a + 1);
            q += 1;
            continue;
        }
        if c == HASH {
            let entity = entity_end(raw, q);
            if entity != q {
                v.text.push(ENTITY);
                v.start.push(a);
                v.end.push(at(entity) + 1);
                q = entity + 1;
                continue;
            }
        }
        v.text.push(raw[q]);
        v.start.push(a);
        v.end.push(a + 1);
        q += 1;
    }
    v
}

/// The offset of the `;` ending an entity (`#\w+;`) at `q`, else `q`.
fn entity_end(raw: &[u16], q: usize) -> usize {
    let mut j = q + 1;
    while j < raw.len() && is_word(u32::from(raw[j])) {
        j += 1;
    }
    if j > q + 1 && cu(raw, j) == SEMI {
        j
    } else {
        q
    }
}

/// `prepareTextForParsing`: trims `\s` off both ends, and collapses each run of line breaks into
/// its first, whose source range then covers the run.
fn prepare(v: V12) -> V12 {
    let n = v.text.len();
    let mut lo = 0;
    let mut hi = n;
    while lo < hi && is_space(u32::from(v.text[lo])) {
        lo += 1;
    }
    while hi > lo && is_space(u32::from(v.text[hi - 1])) {
        hi -= 1;
    }
    let mut out = V12 {
        text: Vec::with_capacity(hi - lo),
        start: Vec::with_capacity(hi - lo),
        end: Vec::with_capacity(hi - lo),
    };
    for i in lo..hi {
        if i > lo && v.text[i] == 10 && v.text[i - 1] == 10 {
            if let Some(e) = out.end.last_mut() {
                *e = v.end[i];
            }
            continue;
        }
        out.text.push(v.text[i]);
        out.start.push(v.start[i]);
        out.end.push(v.end[i]);
    }
    out
}

struct SankeyLexer<'a> {
    src: &'a [u16],
    view: &'a SourceView,
    v12: V12,
    len: usize,
    /// The next removed span to write as trivia.
    hole: usize,
    /// The end of the last token's source range (dropped `;` before it belong to a token).
    covered: usize,
    tokens: Vec<Tok>,
    stack: Vec<State>,
    state: State,
    p: usize,
}

impl<'a> SankeyLexer<'a> {
    fn new(src: &'a [u16], from: usize, view: &'a SourceView) -> Self {
        let v12 = prepare(rewrite(from, view));
        let len = v12.text.len();
        Self {
            src,
            view,
            v12,
            len,
            hole: first_hole(view, from),
            covered: 0,
            tokens: Vec::with_capacity(len / 5 + 8),
            stack: Vec::new(),
            state: State::Initial,
            p: 0,
        }
    }

    #[inline]
    fn ch(&self, i: usize) -> u32 {
        cu(&self.v12.text, i)
    }

    fn run(mut self) -> Lexed {
        while self.p < self.len {
            self.step(self.ch(self.p));
        }
        // At the end jison tries the rules once more on the empty input.
        let k = if self.state == State::EscapedText {
            t::ESCAPED_TEXT
        } else {
            t::EOF
        };
        self.emit(k, self.len, self.len);
        self.trivia(self.src.len() + 1);
        let end = self.src.len();
        self.tokens.push(Tok {
            kind: kind::EOF,
            start: end,
            end,
            v: None,
        });
        Lexed {
            tokens: self.tokens,
            text: self.v12.text,
        }
    }

    // --- offsets and output -----------------------------------------------------------------

    fn push(&mut self, k: u16, a: usize, b: usize) {
        self.tokens.push(Tok {
            kind: k,
            start: a,
            end: b,
            v: None,
        });
    }

    /// Writes the removed spans that start before `at` (a source offset) as trivia. A dropped
    /// `;` that no token's range took is a `SPACE` token of its own.
    fn trivia(&mut self, at: usize) {
        while let Some(&h) = self.view.holes.get(self.hole) {
            if h.start >= at {
                break;
            }
            match h.kind {
                HoleKind::Comment => self.push(kind::COMMENT, h.start, h.end),
                HoleKind::Directive => self.push(kind::DIRECTIVE, h.start, h.end),
                HoleKind::Drop if h.start >= self.covered => self.push(kind::SPACE, h.start, h.end),
                HoleKind::Drop => {}
            }
            self.hole += 1;
        }
    }

    /// The source offset of v12-text offset `s`; the end of the last character from `len` on.
    fn source(&self, s: usize) -> usize {
        if s < self.len {
            return self.v12.start[s];
        }
        if self.len > 0 {
            self.v12.end[self.len - 1]
        } else {
            self.src.len()
        }
    }

    /// Writes the token `text[s, end)` with its source range, and moves to `end`.
    fn emit(&mut self, k: u16, s: usize, end: usize) {
        let a = self.source(s);
        let mut b = if end > s { self.v12.end[end - 1] } else { a };
        if !self.view.holes.is_empty() {
            self.trivia(a);
            if b > a {
                b = self.drop_at(b);
            }
        }
        self.tokens.push(Tok {
            kind: k,
            start: a,
            end: b,
            v: Some((s, end)),
        });
        self.covered = self.covered.max(b);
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

    /// Whether the case-insensitive literal `word` (lower case) is at `q`, then `\b`.
    fn keyword(&self, word: &str, q: usize) -> bool {
        if q + word.len() > self.len {
            return false;
        }
        word.bytes()
            .enumerate()
            .all(|(k, b)| lower(self.ch(q + k)) == u32::from(b))
            && !is_word(self.ch(q + word.len()))
    }

    /// The end of the run from `q` of characters that `test` takes.
    fn span(&self, q: usize, test: fn(u32) -> bool) -> usize {
        let mut j = q;
        while j < self.len && test(self.ch(j)) {
            j += 1;
        }
        j
    }

    /// The end of `ESCAPED_TEXT` from `q`: `({TEXTDATA}|,|LF|"")*`.
    fn escaped(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.len {
            let c = self.ch(j);
            if c == DQUOTE {
                if self.ch(j + 1) != DQUOTE {
                    break;
                }
                j += 2;
            } else if is_text_data(c) || c == COMMA || c == LF {
                j += 1;
            } else {
                break;
            }
        }
        j
    }

    // --- states -----------------------------------------------------------------------------

    fn step(&mut self, c: u32) {
        let p = self.p;
        if self.state == State::EscapedText {
            // `"(?!")` closes the field; else `ESCAPED_TEXT`.
            if c == DQUOTE && self.ch(p + 1) != DQUOTE {
                self.emit(t::CLOSE_QUOTE, p, p + 1);
                self.state = self.stack.pop().unwrap_or(State::Initial);
                return;
            }
            let e = self.escaped(p);
            if e > p {
                self.emit(t::ESCAPED_TEXT, p, e);
            } else {
                let e = self.span(p, is_stall);
                self.emit(kind::ERROR, p, e);
            }
            return;
        }
        if self.state == State::Initial {
            // `sankey-betax` is `sankey` then `-betax`: the `\b` fails after `beta`.
            let word = if self.keyword("sankey-beta", p) {
                11
            } else if self.keyword("sankey", p) {
                6
            } else {
                0
            };
            if word > 0 {
                self.emit(t::SANKEY, p, p + word);
                self.stack.push(self.state);
                self.state = State::Csv;
                return;
            }
        }
        // INITIAL and csv share the rest, in this order.
        if c == LF {
            self.emit(kind::NEWLINE, p, p + 1);
        } else if c == COMMA {
            self.emit(t::COMMA, p, p + 1);
        } else if c == DQUOTE {
            self.emit(t::OPEN_QUOTE, p, p + 1);
            self.stack.push(self.state);
            self.state = State::EscapedText;
        } else {
            let e = self.span(p, is_text_data);
            if e > p {
                self.emit(t::TEXT, p, e);
            } else {
                let e = self.span(p, is_stall);
                self.emit(kind::ERROR, p, e);
            }
        }
    }
}
