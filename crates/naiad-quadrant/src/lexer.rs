// Ported from @mermaid-js/diagram-quadrant 13.0.0-alpha.2, `src/parser/v12-text.ts`,
// `src/parser/lexer.ts` and `src/parser/value.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Quadrant lexer: v12's `quadrant.jison` lexer rules, one per jison rule in jison's order,
//! run on exactly the text v12's lexer saw, with every token mapped back to its source range.
//! jison semantics kept: per start condition (all exclusive), the first rule that matches wins;
//! the lexer is case-insensitive (ASCII letters only); bare word literals end in `\b`; a rule
//! without a jison token still writes a token for its match (the parser skips it); at the end
//! of the text the rules are tried once more, then lexing stops. Where jison would throw, one
//! `Error` token is written (zero-width before a line break, else one code point) and lexing
//! goes on in the initial state.
//!
//! Every scan is linear in the text it consumes: a rule that starts with a blank run and fails
//! remembers the run's end, so the blanks after it fail at once.

use naiad_core::parser_kit::{
    Hole, HoleKind, QUOTE, SourceOffsets, SourceViewOptions, TokenStream, TokenWriter,
    code_point_end, cu, is_digit, is_space, is_word, kind, local_offset, source_view,
};

use crate::tokens as t;

const LF: u32 = 10;
const CR: u32 = 13;

// ---- v12's text --------------------------------------------------------------------------

/// v12's text for a quadrant body, each character with its source range.
#[derive(Debug, Clone)]
pub struct V12Text {
    /// The text, with the `\n` v12 appended.
    pub text: Vec<u16>,
    /// Its length less that `\n`.
    pub length: usize,
    /// Source start of each character (one more entry, the source length).
    pub starts: Vec<u32>,
    /// Source end of each character.
    pub ends: Vec<u32>,
    /// The comments and directives cut out, after the body start.
    pub holes: Vec<Hole>,
}

/// v12's text for the body `src[from…]`, given the directive ranges preprocessing found:
/// comments and directives cut, tag quotes converted, dropped `;` cut, CR and CRLF read as LF,
/// leading blanks trimmed, `#name;` and `#123;` replaced by v12's entity placeholders, and the
/// `\n` v12 appended.
pub fn v12_text(src: &[u16], from: usize, directives: &[(usize, usize)]) -> V12Text {
    let view = source_view(src, from, directives, SourceViewOptions::default());
    let holes: Vec<Hole> = view
        .holes
        .iter()
        .filter(|h| h.kind != HoleKind::Drop && h.start >= from)
        .copied()
        .collect();
    let text = &view.text;
    let mut offsets = view.runs.as_deref().map(|r| SourceOffsets::new(r, 0));
    let mut at = |i: usize| match offsets.as_mut() {
        Some(o) => o.source(i),
        None => i,
    };
    let mut b = Chars::default();
    let mut i = local_offset(&view, from);
    while i < text.len() && is_space(cu(text, i)) {
        i += 1;
    }
    while i < text.len() {
        let s = at(i);
        let c = cu(text, i);
        if c == CR {
            let crlf = cu(text, i + 1) == LF && i + 1 < text.len() && at(i + 1) == s + 1;
            b.push(10, s, if crlf { s + 2 } else { s + 1 });
            i += if crlf { 2 } else { 1 };
            continue;
        }
        let quoted = view
            .mask
            .as_ref()
            .is_some_and(|m| m.get(s).is_some_and(|&bits| bits & QUOTE != 0));
        b.push(if quoted { u16::from(b'\'') } else { text[i] }, s, s + 1);
        i += 1;
    }
    let mut out = with_entities(b);
    let length = out.text.len();
    out.text.push(10);
    out.starts.push(src.len() as u32);
    out.ends.push(src.len() as u32);
    V12Text {
        text: out.text,
        length,
        starts: out.starts,
        ends: out.ends,
        holes,
    }
}

#[derive(Default)]
struct Chars {
    text: Vec<u16>,
    starts: Vec<u32>,
    ends: Vec<u32>,
}

impl Chars {
    fn push(&mut self, ch: u16, start: usize, end: usize) {
        self.text.push(ch);
        self.starts.push(start as u32);
        self.ends.push(end as u32);
    }

    fn keep(&mut self, c: &Chars, i: usize) {
        self.text.push(c.text[i]);
        self.starts.push(c.starts[i]);
        self.ends.push(c.ends[i]);
    }

    /// A placeholder for the source character `[start, end)`: its first character takes that
    /// range and the rest are zero-width at its end.
    fn placeholder(&mut self, chars: &[u16], start: u32, end: u32) {
        for (k, &ch) in chars.iter().enumerate() {
            let s = if k == 0 { start } else { end };
            self.text.push(ch);
            self.starts.push(s);
            self.ends.push(end);
        }
    }
}

const OPEN: u16 = 0xfb02;
const DEGREE: u16 = 0xb0;
const CLOSE: [u16; 2] = [0xb6, 0xdf];

/// `#name;` → `ﬂ°name¶ß`, `#123;` → `ﬂ°°123¶ß`.
fn with_entities(c: Chars) -> Chars {
    let t = &c.text;
    if !t.contains(&u16::from(b'#')) {
        return c;
    }
    let mut b = Chars::default();
    let mut i = 0;
    while i < t.len() {
        let mut j = i + 1;
        let hash = t[i] == u16::from(b'#');
        if hash {
            while j < t.len() && is_word(cu(t, j)) {
                j += 1;
            }
        }
        if !hash || j == i + 1 || cu(t, j) != u32::from(b';') {
            b.keep(&c, i);
            i += 1;
            continue;
        }
        let digits = (i + 1..j).all(|k| is_digit(cu(t, k)));
        let open: &[u16] = if digits {
            &[OPEN, DEGREE, DEGREE]
        } else {
            &[OPEN, DEGREE]
        };
        b.placeholder(open, c.starts[i], c.ends[i]);
        for k in i + 1..j {
            b.keep(&c, k);
        }
        b.placeholder(&CLOSE, c.starts[j], c.ends[j]);
        i = j + 1;
    }
    b
}

/// Undoes v12's entity placeholders, as v12's renderer did (`decodeEntities`).
pub fn decode_entities(text: &[u16]) -> String {
    let mut out: Vec<u16> = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i] == OPEN && text.get(i + 1) == Some(&DEGREE) {
            if text.get(i + 2) == Some(&DEGREE) {
                out.extend("&#".encode_utf16());
                i += 3;
            } else {
                // `ﬂ°name¶ß` with a name core cannot decode stays `#name;` (D561).
                let mut j = i + 2;
                while j < text.len() && naiad_core::parser_kit::is_word(u32::from(text[j])) {
                    j += 1;
                }
                let unknown = j > i + 2
                    && text.get(j) == Some(&CLOSE[0])
                    && text.get(j + 1) == Some(&CLOSE[1])
                    && !naiad_core::parser_kit::named_entity_known(&text[i + 2..j]);
                if unknown {
                    out.push(u16::from(b'#'));
                    out.extend_from_slice(&text[i + 2..j]);
                    out.push(u16::from(b';'));
                    i = j + 2;
                } else {
                    out.push(u16::from(b'&'));
                    i += 2;
                }
            }
            continue;
        }
        if text[i] == CLOSE[0] && text.get(i + 1) == Some(&CLOSE[1]) {
            out.push(u16::from(b';'));
            i += 2;
            continue;
        }
        out.push(text[i]);
        i += 1;
    }
    String::from_utf16_lossy(&out)
}

// ---- rules -------------------------------------------------------------------------------

/// Start conditions of quadrant.jison (all exclusive).
mod s {
    pub const INITIAL: u8 = 0;
    pub const TITLE: u8 = 1;
    pub const ACC_TITLE: u8 = 2;
    pub const ACC_DESCR: u8 = 3;
    pub const ACC_DESCR_MULTILINE: u8 = 4;
    pub const MD_STRING: u8 = 5;
    pub const STRING: u8 = 6;
    pub const CLASS_NAME: u8 = 7;
    pub const POINT_START: u8 = 8;
    pub const POINT_X: u8 = 9;
    pub const POINT_Y: u8 = 10;
}

/// What a rule does to the start-condition stack.
#[derive(Clone, Copy, PartialEq, Eq)]
enum A {
    None,
    Begin(u8),
    Pop,
    /// `this.popState(); this.begin(…)`.
    PopBegin(u8),
}

/// How a blank-led rule's failure carries over to later starts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lead {
    No,
    /// `" "*`.
    Spaces,
    /// `\s*`.
    Blanks,
    /// `" "*\-*`.
    SpacesThenDashes,
}

#[derive(Clone, Copy)]
struct Rule {
    kind: u16,
    action: A,
    lead: Lead,
}

const fn r(kind: u16, action: A) -> Rule {
    Rule {
        kind,
        action,
        lead: Lead::No,
    }
}

const fn led(kind: u16, lead: Lead) -> Rule {
    Rule {
        kind,
        action: A::None,
        lead,
    }
}

/// The rules of quadrant.jison; index = jison rule number (from 0). What each matches is in
/// [`Scan::matches`].
static RULES: [Rule; 53] = [
    /* 0 */ r(kind::COMMENT, A::None),
    /* 1 */ r(kind::COMMENT, A::None),
    /* 2 */ r(kind::NEWLINE, A::None),
    /* 3 */ r(kind::COMMENT, A::None),
    /* 4 */ r(t::TITLE, A::Begin(s::TITLE)),
    /* 5 */ r(t::TITLE_VALUE, A::Pop),
    /* 6 */ r(t::ACC_TITLE, A::Begin(s::ACC_TITLE)),
    /* 7 */ r(t::ACC_TITLE_VALUE, A::Pop),
    /* 8 */ r(t::ACC_DESCR, A::Begin(s::ACC_DESCR)),
    /* 9 */ r(t::ACC_DESCR_VALUE, A::Pop),
    /* 10 */ r(t::ACC_DESCR_MULTILINE, A::Begin(s::ACC_DESCR_MULTILINE)),
    /* 11 */ r(t::ACC_DESCR_MULTILINE_END, A::Pop),
    /* 12 */ r(t::ACC_DESCR_MULTILINE_VALUE, A::None),
    /* 13 */ led(t::X_AXIS, Lead::Spaces),
    /* 14 */ led(t::Y_AXIS, Lead::Spaces),
    /* 15 */ led(t::AXIS_TEXT_DELIMITER, Lead::SpacesThenDashes),
    /* 16 */ led(t::QUADRANT_1, Lead::Spaces),
    /* 17 */ led(t::QUADRANT_2, Lead::Spaces),
    /* 18 */ led(t::QUADRANT_3, Lead::Spaces),
    /* 19 */ led(t::QUADRANT_4, Lead::Spaces),
    /* 20 */ r(t::CLASS_DEF, A::None),
    /* 21 */ r(t::MD_STRING_START, A::Begin(s::MD_STRING)),
    /* 22 */ r(t::MD_STR, A::None),
    /* 23 */ r(t::MD_STRING_END, A::Pop),
    /* 24 */ r(t::STRING_START, A::Begin(s::STRING)),
    /* 25 */ r(t::STRING_END, A::Pop),
    /* 26 */ r(t::STR, A::None),
    /* 27 */ r(t::CLASS_MARKER, A::Begin(s::CLASS_NAME)),
    /* 28 */ r(t::CLASS_NAME, A::Pop),
    /* 29 */
    Rule {
        kind: t::POINT_START,
        action: A::Begin(s::POINT_START),
        lead: Lead::Blanks,
    },
    /* 30 */ r(t::POINT_X, A::Begin(s::POINT_X)),
    /* 31 */ r(t::POINT_END, A::Pop),
    /* 32 */ r(t::POINT_COMMA, A::PopBegin(s::POINT_Y)),
    /* 33 */ r(t::POINT_Y, A::Pop),
    /* 34 */ led(t::QUADRANT, Lead::Spaces),
    /* 35 */ r(t::ALPHA, A::None),
    /* 36 */ r(t::UNICODE_TEXT, A::None),
    /* 37 */ r(t::COLON, A::None),
    /* 38 */ r(t::PLUS, A::None),
    /* 39 */ r(t::COMMA, A::None),
    /* 40 */ r(t::EQUALS, A::None),
    /* 41 */ r(t::EQUALS, A::None),
    /* 42 */ r(t::MULT, A::None),
    /* 43 */ r(t::BRKT, A::None),
    /* 44 */ r(t::UNDERSCORE, A::None),
    /* 45 */ r(t::DOT, A::None),
    /* 46 */ r(t::AMP, A::None),
    /* 47 */ r(t::MINUS, A::None),
    /* 48 */ r(t::NUM, A::None),
    /* 49 */ r(t::SPACE, A::None),
    /* 50 */ r(t::SEMI, A::None),
    /* 51 */ r(t::PUNCTUATION, A::None),
    /* 52 */ r(t::EOF, A::None),
];

/// Rule numbers of each start condition, in order.
static CONDITIONS: [&[usize]; 11] = [
    /* INITIAL */
    &[
        0, 1, 2, 3, 4, 6, 8, 10, 13, 14, 15, 16, 17, 18, 19, 20, 21, 24, 27, 29, 34, 35, 36, 37,
        38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52,
    ],
    /* title */ &[5],
    /* acc_title */ &[7],
    /* acc_descr */ &[9],
    /* acc_descr_multiline */ &[11, 12],
    /* md_string */ &[22, 23],
    /* string */ &[25, 26],
    /* class_name */ &[28],
    /* point_start */ &[30, 31],
    /* point_x */ &[32],
    /* point_y */ &[33],
];

const SPACE: u32 = 0x20;
const PERCENT: u32 = b'%' as u32;
const LBRACE: u32 = b'{' as u32;
const RBRACE: u32 = b'}' as u32;
const DQUOTE: u32 = b'"' as u32;
const BACKTICK: u32 = b'`' as u32;
const COLON: u32 = b':' as u32;
const COMMA: u32 = b',' as u32;
const LBRACKET: u32 = b'[' as u32;
const RBRACKET: u32 = b']' as u32;
const DASH: u32 = b'-' as u32;

/// jison's `PUNCTUATION` class.
fn is_punctuation(c: u32) -> bool {
    c < 128 && b"!\"#$%&'*+,-.`?\\_/".contains(&(c as u8))
}

fn is_ascii_letter(c: u32) -> bool {
    (65..=90).contains(&c) || (97..=122).contains(&c)
}

/// What a regex `.` matches: anything but a line terminator.
fn is_dot_char(c: u32) -> bool {
    c != LF && c != CR && c != 0x2028 && c != 0x2029
}

/// ASCII lower case (jison's `case-insensitive` folds ASCII letters only).
fn fold(c: u32) -> u32 {
    if (0x41..=0x5a).contains(&c) {
        c + 0x20
    } else {
        c
    }
}

struct Scan<'a> {
    text: &'a [u16],
    n: usize,
}

impl Scan<'_> {
    fn c(&self, p: usize) -> u32 {
        cu(self.text, p)
    }

    /// End of the case-insensitive `word` (lower case) at `p`.
    fn literal(&self, word: &str, p: usize) -> Option<usize> {
        if p + word.len() > self.n {
            return None;
        }
        word.bytes()
            .enumerate()
            .all(|(k, b)| fold(self.c(p + k)) == u32::from(b))
            .then_some(p + word.len())
    }

    /// End of the run of U+0020 from `p`.
    fn spaces(&self, p: usize) -> usize {
        let mut j = p;
        while j < self.n && self.c(j) == SPACE {
            j += 1;
        }
        j
    }

    /// End of the run of `\s` from `p`.
    fn blanks(&self, p: usize) -> usize {
        let mut j = p;
        while j < self.n && is_space(self.c(j)) {
            j += 1;
        }
        j
    }

    /// `[^c]*`: up to the next `c`, else the end.
    fn until(&self, c: u16, p: usize) -> usize {
        self.text[p.min(self.n)..self.n]
            .iter()
            .position(|&x| x == c)
            .map_or(self.n, |k| p + k)
    }

    fn line_end(&self, p: usize) -> usize {
        self.until(10, p)
    }

    /// A non-empty run of characters `test` accepts.
    fn run(&self, p: usize, test: impl Fn(u32) -> bool) -> Option<usize> {
        let mut j = p;
        while j < self.n && test(self.c(j)) {
            j += 1;
        }
        (j > p).then_some(j)
    }

    /// A word literal with jison's trailing `\b`.
    fn keyword(&self, word: &str, p: usize) -> Option<usize> {
        self.literal(word, p).filter(|&e| !is_word(self.c(e)))
    }

    /// `" "*"word"" "*`.
    fn padded(&self, word: &str, p: usize) -> Option<usize> {
        self.literal(word, self.spaces(p)).map(|e| self.spaces(e))
    }

    /// `word\s*"c"\s*`.
    fn word_then(&self, word: &str, c: u32, p: usize) -> Option<usize> {
        let e = self.literal(word, p)?;
        let b = self.blanks(e);
        (self.c(b) == c).then(|| self.blanks(b + 1))
    }

    fn char(&self, c: u32, p: usize) -> Option<usize> {
        (self.c(p) == c).then_some(p + 1)
    }

    /// `(1)|(0(.\d+)?)`: the `.` is any character but a line terminator.
    fn coordinate(&self, p: usize) -> Option<usize> {
        match self.c(p) {
            0x31 => Some(p + 1),
            0x30 => {
                if p + 1 < self.n && is_dot_char(self.c(p + 1)) && is_digit(self.c(p + 2)) {
                    let mut j = p + 3;
                    while j < self.n && is_digit(self.c(j)) {
                        j += 1;
                    }
                    Some(j)
                } else {
                    Some(p + 1)
                }
            }
            _ => None,
        }
    }

    /// `" "*\-\-+\>" "*`.
    fn delimiter(&self, p: usize) -> Option<usize> {
        let s = self.spaces(p);
        let mut j = s;
        while j < self.n && self.c(j) == DASH {
            j += 1;
        }
        (j - s >= 2 && self.c(j) == u32::from(b'>')).then(|| self.spaces(j + 1))
    }

    fn spaces_then_dashes(&self, p: usize) -> usize {
        let mut j = self.spaces(p);
        while j < self.n && self.c(j) == DASH {
            j += 1;
        }
        j
    }

    /// `\s*\:\s*\[\s*`.
    fn point_start(&self, p: usize) -> Option<usize> {
        let a = self.blanks(p);
        if self.c(a) != COLON {
            return None;
        }
        let b = self.blanks(a + 1);
        (self.c(b) == LBRACKET).then(|| self.blanks(b + 1))
    }

    fn lead(&self, lead: Lead, p: usize) -> usize {
        match lead {
            Lead::No => 0,
            Lead::Spaces => self.spaces(p),
            Lead::Blanks => self.blanks(p),
            Lead::SpacesThenDashes => self.spaces_then_dashes(p),
        }
    }

    fn matches(&self, k: usize, p: usize) -> Option<usize> {
        let c = self.c(p);
        match k {
            // `%%(?!\{)[^\n]*`
            0 => (c == PERCENT && self.c(p + 1) == PERCENT && self.c(p + 2) != LBRACE)
                .then(|| self.line_end(p + 2)),
            // `[^\}]\%\%[^\n]*`
            1 => {
                (p < self.n && c != RBRACE && self.c(p + 1) == PERCENT && self.c(p + 2) == PERCENT)
                    .then(|| self.line_end(p + 3))
            }
            2 => self.run(p, |c| c == LF || c == CR),
            3 => (c == PERCENT && self.c(p + 1) == PERCENT).then(|| self.line_end(p + 2)),
            4 => self.keyword("title", p),
            5 | 7 | 9 => Some(self.line_end(p)),
            6 => self.word_then("acctitle", COLON, p),
            8 => self.word_then("accdescr", COLON, p),
            10 => self.word_then("accdescr", LBRACE, p),
            11 => self.char(RBRACE, p),
            12 => Some(self.until(b'}'.into(), p)),
            13 => self.padded("x-axis", p),
            14 => self.padded("y-axis", p),
            15 => self.delimiter(p),
            16 => self.padded("quadrant-1", p),
            17 => self.padded("quadrant-2", p),
            18 => self.padded("quadrant-3", p),
            19 => self.padded("quadrant-4", p),
            20 => self.keyword("classdef", p),
            21 => (c == DQUOTE && self.c(p + 1) == BACKTICK).then_some(p + 2),
            22 => self.run(p, |c| c != BACKTICK && c != DQUOTE),
            23 => (c == BACKTICK && self.c(p + 1) == DQUOTE).then_some(p + 2),
            24 | 25 => self.char(DQUOTE, p),
            26 => Some(self.until(b'"'.into(), p)),
            27 => (c == COLON && self.c(p + 1) == COLON && self.c(p + 2) == COLON).then_some(p + 3),
            28 => self.run(p, is_word),
            29 => self.point_start(p),
            30 | 33 => self.coordinate(p),
            31 => {
                let a = self.blanks(p);
                (self.c(a) == RBRACKET).then(|| self.spaces(a + 1))
            }
            32 => {
                let a = self.blanks(p);
                (self.c(a) == COMMA).then(|| self.blanks(a + 1))
            }
            34 => self.padded("quadrantchart", p),
            35 => self.run(p, is_ascii_letter),
            36 => self.run(p, |c| c > 0x7f),
            37 => self.char(COLON, p),
            38 => self.char(b'+'.into(), p),
            39 => self.char(COMMA, p),
            40 | 41 => self.char(b'='.into(), p),
            42 => self.char(b'*'.into(), p),
            43 => self.char(b'#'.into(), p),
            44 => self.char(b'_'.into(), p),
            45 => self.char(b'.'.into(), p),
            46 => self.char(b'&'.into(), p),
            47 => self.char(DASH, p),
            48 => self.run(p, is_digit),
            49 => (p < self.n && is_space(c)).then_some(p + 1),
            50 => self.char(b';'.into(), p),
            51 => is_punctuation(c).then_some(p + 1),
            52 => (p == self.n).then_some(p),
            _ => None,
        }
    }
}

// ---- lexer -------------------------------------------------------------------------------

/// A lexed quadrant source: the tokens (trivia included), and for each token where its text
/// lies in v12's text (`-1` for trivia).
#[derive(Debug, Clone)]
pub struct Lexed {
    /// The tokens, with source ranges.
    pub tokens: TokenStream,
    /// Index into v12's text where each token's text starts, or -1.
    pub text_start: Vec<i64>,
    /// Where it ends.
    pub text_end: Vec<i64>,
}

/// Lexes a quadrant source as v12 saw it (`v12`).
pub fn lex(src: &[u16], v12: &V12Text) -> Lexed {
    let l = QuadrantLexer {
        src,
        v12,
        scan: Scan {
            text: &v12.text,
            n: v12.text.len(),
        },
        w: TokenWriter::new(v12.text.len() / 3 + 8),
        starts: Vec::new(),
        ends: Vec::new(),
        stack: Vec::new(),
        state: s::INITIAL,
        hole: 0,
        failed_to: [None; 53],
    };
    l.run()
}

struct QuadrantLexer<'a> {
    src: &'a [u16],
    v12: &'a V12Text,
    scan: Scan<'a>,
    w: TokenWriter,
    starts: Vec<i64>,
    ends: Vec<i64>,
    stack: Vec<u8>,
    state: u8,
    hole: usize,
    /// Per blank-led rule, the end of the blank run it last failed across.
    failed_to: [Option<usize>; 53],
}

impl QuadrantLexer<'_> {
    fn run(mut self) -> Lexed {
        let n = self.scan.n;
        let mut p = 0;
        let mut done = false;
        while !done {
            if p >= n {
                done = true;
            }
            match self.step(p) {
                Some(at) => p = at,
                None if p < n => {
                    // Zero-width before a line break, so the initial state lexes it; else one
                    // code point, so the token never splits an emoji.
                    let end = if self.scan.c(p) == LF {
                        p
                    } else {
                        code_point_end(&self.v12.text, p)
                    };
                    self.emit(kind::ERROR, p, end);
                    self.stack.clear();
                    self.state = s::INITIAL;
                    p = end;
                }
                None => {}
            }
        }
        self.trivia(self.src.len() + 1);
        let tokens = self.w.finish(self.src.len());
        self.starts.push(self.v12.length as i64);
        self.ends.push(self.v12.length as i64);
        Lexed {
            tokens,
            text_start: self.starts,
            text_end: self.ends,
        }
    }

    fn step(&mut self, p: usize) -> Option<usize> {
        for &k in CONDITIONS[usize::from(self.state)] {
            let rule = RULES[k];
            if rule.lead != Lead::No && self.failed_to[k].is_some_and(|f| p < f) {
                continue;
            }
            let Some(e) = self.scan.matches(k, p) else {
                if rule.lead != Lead::No {
                    self.failed_to[k] = Some(self.scan.lead(rule.lead, p));
                }
                continue;
            };
            self.act(rule.action);
            self.emit(rule.kind, p, e);
            return Some(e);
        }
        None
    }

    fn act(&mut self, action: A) {
        match action {
            A::Begin(st) => {
                self.stack.push(self.state);
                self.state = st;
            }
            A::Pop => self.state = self.stack.pop().unwrap_or(s::INITIAL),
            A::PopBegin(st) => self.state = st,
            A::None => {}
        }
    }

    fn source_start(&self, i: usize) -> usize {
        if i >= self.v12.length {
            self.src.len()
        } else {
            self.v12.starts[i] as usize
        }
    }

    fn source_end(&self, i: usize) -> usize {
        if i >= self.v12.length {
            self.src.len()
        } else {
            self.v12.ends[i] as usize
        }
    }

    fn trivia(&mut self, at: usize) {
        while let Some(h) = self.v12.holes.get(self.hole) {
            if h.start >= at {
                break;
            }
            let k = if h.kind == HoleKind::Comment {
                kind::COMMENT
            } else {
                kind::DIRECTIVE
            };
            self.w.push(k, h.start, h.end);
            self.starts.push(-1);
            self.ends.push(-1);
            self.hole += 1;
        }
    }

    /// Writes `text[s, e)` with its source range. A token that ends with the `\n` v12 appended
    /// ends at the source's last character it took.
    fn emit(&mut self, k: u16, s: usize, e: usize) {
        let start = self.source_start(s);
        let last = e.min(self.v12.length);
        let end = if last > s {
            start.max(self.source_end(last - 1))
        } else {
            start
        };
        self.trivia(start);
        self.w.push(k, start, end);
        self.starts.push(s as i64);
        self.ends.push(e as i64);
    }
}

/// The text of lexed token `i` as v12's parser read it (less the `\n` v12 appended), or the
/// source text of a trivia token.
pub fn token_value(src: &[u16], v12: &V12Text, l: &Lexed, i: usize) -> String {
    let s = l.text_start.get(i).copied().unwrap_or(-1);
    if s < 0 {
        let a = l.tokens.start.get(i).map_or(0, |&x| x as usize);
        let b = l.tokens.end.get(i).map_or(0, |&x| x as usize);
        return String::from_utf16_lossy(&src[a.min(b)..b.min(src.len())]);
    }
    let s = s as usize;
    let e = (l.text_end.get(i).copied().unwrap_or(s as i64) as usize).min(v12.length);
    if s >= e {
        return String::new();
    }
    decode_entities(&v12.text[s..e])
}
