// Ported from @mermaid-js/diagram-xychart 13.0.0-alpha.2, `src/parser/v12-text.ts`,
// `src/parser/lexer.ts` and `src/parser/value.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! XY chart lexer: v12's `xychart.jison` lexer rules, one per rule of the lexer jison
//! generated, in its order, run on exactly the text v12's lexer saw, with every token mapped
//! back to its source range.
//!
//! The rules are those of the lexer in mermaid 12's dist, which differ from what
//! `xychart.jison` seems to say: `vertical|horizontal` gets no trailing `\b` (the keywords
//! do); the three `md_string` rules are one rule matching their own source text, so a markdown
//! string never opens; the `accTitle`/`accDescr` values are `[^\n]*`; and the `title` and
//! `md_string` states are never entered.
//!
//! jison semantics kept: the first rule of the current state that matches wins; `axis_data`,
//! `axis_band_data`, `data` and `data_inner` are inclusive (the rules with no state apply
//! too), the other states exclusive; the lexer is case-insensitive (ASCII letters only); a
//! rule without a jison token still writes a token for its match; at the end of the text the
//! rules are tried once more, then lexing stops. Where jison would throw, one `Error` token is
//! written (zero-width before a line break, else one code point) and lexing goes on in the
//! initial state. Every rule scans only the text it matches, plus a bounded look past it.

use naiad_core::parser_kit::{
    Hole, HoleKind, QUOTE, SourceOffsets, SourceViewOptions, TokenStream, TokenWriter,
    code_point_end, cu, is_digit, is_space, is_word, kind, local_offset, source_view,
};

use crate::tokens as t;

const LF: u32 = 10;
const CR: u32 = 13;

// ---- v12's text --------------------------------------------------------------------------

/// v12's text for an XY chart body, each character with its source range.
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

/// v12's text for the body `src[from…]` (the text after the front matter): directives cut
/// as v12's regex reads them, comments cut, tag quotes converted, dropped `;` cut, CR and CRLF
/// read as LF, leading blanks trimmed, `#name;` and `#123;` replaced by v12's entity
/// placeholders, and the `\n` v12 appended.
pub fn v12_text(src: &[u16], from: usize) -> V12Text {
    let directives = v12_directives(src, from);
    let view = source_view(src, from, &directives, SourceViewOptions::default());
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

const LINE_SEPARATOR: u32 = 0x2028;
const PARAGRAPH_SEPARATOR: u32 = 0x2029;

/// The spans v12's directive regex removed from the body `src[from…]`, in order:
/// `%{2}{\s*(?:(\w+)\s*:|(\w+))\s*(?:(\w+)|((?:(?!}%{2}).|\r?\n)*))?\s*(?:}%{2})?`, global.
/// An unclosed `%%{` ends after a word argument and the blanks after it, else runs to the end
/// of the text; a word argument followed by more text before `}%%` stops after the word. A
/// non-word argument runs over line breaks up to `}%%`, a U+2028 or U+2029, or the end.
fn v12_directives(src: &[u16], from: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let find = |at: usize| naiad_core::parser_kit::index_of(src, "%%{", at);
    let closes = |i: usize| cu(src, i) == u32::from(b'}') && starts_with(src, i + 1, "%%");
    let mut next = find(from);
    while let Some(at) = next {
        let name_start = skip_blanks(src, at + 3);
        let name_end = skip_word(src, name_start);
        if name_end == name_start {
            next = find(at + 1);
            continue;
        }
        let colon = skip_blanks(src, name_end);
        let mut i = skip_blanks(
            src,
            if cu(src, colon) == u32::from(b':') {
                colon + 1
            } else {
                name_end
            },
        );
        let word = skip_word(src, i);
        if word > i {
            i = word;
        } else {
            while i < src.len() {
                let c = cu(src, i);
                if c == LINE_SEPARATOR || c == PARAGRAPH_SEPARATOR || closes(i) {
                    break;
                }
                i += 1;
            }
        }
        i = skip_blanks(src, i);
        if closes(i) {
            i += 3;
        }
        out.push((at, i));
        next = find(i);
    }
    out
}

fn starts_with(src: &[u16], at: usize, lit: &str) -> bool {
    naiad_core::parser_kit::starts_with(src, at, lit)
}

/// End of the run of `\s` from `i`.
fn skip_blanks(src: &[u16], mut i: usize) -> usize {
    while i < src.len() && is_space(cu(src, i)) {
        i += 1;
    }
    i
}

/// End of the run of `\w` from `i`.
fn skip_word(src: &[u16], mut i: usize) -> usize {
    while i < src.len() && is_word(cu(src, i)) {
        i += 1;
    }
    i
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

/// Start conditions of xychart.jison.
mod s {
    pub const INITIAL: u8 = 0;
    pub const ACC_TITLE: u8 = 2;
    pub const ACC_DESCR: u8 = 3;
    pub const ACC_DESCR_MULTILINE: u8 = 4;
    pub const STRING: u8 = 6;
    pub const AXIS_DATA: u8 = 7;
    pub const AXIS_BAND_DATA: u8 = 8;
    pub const DATA: u8 = 9;
    pub const DATA_INNER: u8 = 10;
}

/// What a rule does to the start-condition stack.
#[derive(Clone, Copy, PartialEq, Eq)]
enum A {
    None,
    Begin(u8),
    Pop,
}

#[derive(Clone, Copy)]
struct Rule {
    kind: u16,
    action: A,
}

const fn r(kind: u16, action: A) -> Rule {
    Rule { kind, action }
}

/// The rules of the generated xychart lexer; index = its rule number (from 0). What each
/// matches is in [`Scan::matches`].
static RULES: [Rule; 47] = [
    /* 0 */ r(kind::COMMENT, A::None),
    /* 1 */ r(kind::COMMENT, A::None),
    /* 2 */ r(kind::NEWLINE, A::Pop),
    /* 3 */ r(kind::NEWLINE, A::Pop),
    /* 4 */ r(kind::NEWLINE, A::None),
    /* 5 */ r(kind::COMMENT, A::None),
    /* 6 */ r(t::TITLE, A::None),
    /* 7 */ r(t::ACC_TITLE, A::Begin(s::ACC_TITLE)),
    /* 8 */ r(t::ACC_TITLE_VALUE, A::Pop),
    /* 9 */ r(t::ACC_DESCR, A::Begin(s::ACC_DESCR)),
    /* 10 */ r(t::ACC_DESCR_VALUE, A::Pop),
    /* 11 */ r(t::ACC_DESCR_MULTILINE, A::Begin(s::ACC_DESCR_MULTILINE)),
    /* 12 */ r(t::ACC_DESCR_MULTILINE_END, A::Pop),
    /* 13 */ r(t::ACC_DESCR_MULTILINE_VALUE, A::None),
    /* 14 */ r(t::XY_CHART, A::None),
    /* 15 */ r(t::XY_CHART, A::None),
    /* 16 */ r(t::CHART_ORIENTATION, A::None),
    /* 17 */ r(t::X_AXIS, A::Begin(s::AXIS_DATA)),
    /* 18 */ r(t::Y_AXIS, A::Begin(s::AXIS_DATA)),
    /* 19 */ r(t::SQUARE_BRACES_START, A::Begin(s::AXIS_BAND_DATA)),
    /* 20 */ r(t::ARROW_DELIMITER, A::None),
    /* 21 */ r(t::LINE, A::Begin(s::DATA)),
    /* 22 */ r(t::BAR, A::Begin(s::DATA)),
    /* 23 */ r(t::SQUARE_BRACES_START, A::Begin(s::DATA_INNER)),
    /* 24 */ r(t::NUMBER_WITH_DECIMAL, A::None),
    /* 25 */ r(t::SQUARE_BRACES_END, A::Pop),
    /* 26 */ r(t::DEAD_MD_RULE, A::Pop),
    /* 27 */ r(t::STRING_START, A::Begin(s::STRING)),
    /* 28 */ r(t::STRING_END, A::Pop),
    /* 29 */ r(t::STR, A::None),
    /* 30 */ r(t::SQUARE_BRACES_START, A::None),
    /* 31 */ r(t::SQUARE_BRACES_END, A::None),
    /* 32 */ r(t::ALPHA, A::None),
    /* 33 */ r(t::COLON, A::None),
    /* 34 */ r(t::PLUS, A::None),
    /* 35 */ r(t::COMMA, A::None),
    /* 36 */ r(t::EQUALS, A::None),
    /* 37 */ r(t::MULT, A::None),
    /* 38 */ r(t::BRKT, A::None),
    /* 39 */ r(t::UNDERSCORE, A::None),
    /* 40 */ r(t::DOT, A::None),
    /* 41 */ r(t::AMP, A::None),
    /* 42 */ r(t::MINUS, A::None),
    /* 43 */ r(t::NUM, A::None),
    /* 44 */ r(t::BLANKS, A::None),
    /* 45 */ r(t::SEMI, A::None),
    /* 46 */ r(t::EOF, A::None),
];

/// The rule numbers of each start condition, in order (the generated lexer's `conditions`):
/// the rules with no state, which the inclusive states share, in runs split where a state's
/// own rules go between them by rule number.
static CONDITIONS: [&[usize]; 11] = [
    /* INITIAL */
    &[
        0, 1, 4, 5, 6, 7, 9, 11, 14, 15, 16, 17, 18, 21, 22, 26, 27, 30, 31, 32, 33, 34, 35, 36,
        37, 38, 39, 40, 41, 42, 43, 44, 45, 46,
    ],
    /* title */ &[],
    /* acc_title */ &[8],
    /* acc_descr */ &[10],
    /* acc_descr_multiline */ &[12, 13],
    /* md_string */ &[],
    /* string */ &[28, 29],
    /* axis_data */
    &[
        0, 1, 2, 4, 5, 6, 7, 9, 11, 14, 15, 16, 17, 18, 19, 20, 21, 22, 24, 26, 27, 30, 31, 32, 33,
        34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46,
    ],
    /* axis_band_data */
    &[
        0, 1, 4, 5, 6, 7, 9, 11, 14, 15, 16, 17, 18, 21, 22, 25, 26, 27, 30, 31, 32, 33, 34, 35,
        36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46,
    ],
    /* data */
    &[
        0, 1, 3, 4, 5, 6, 7, 9, 11, 14, 15, 16, 17, 18, 21, 22, 23, 26, 27, 30, 31, 32, 33, 34, 35,
        36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46,
    ],
    /* data_inner */
    &[
        0, 1, 4, 5, 6, 7, 9, 11, 14, 15, 16, 17, 18, 21, 22, 24, 25, 26, 27, 30, 31, 32, 33, 34,
        35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46,
    ],
];

const PERCENT: u32 = b'%' as u32;
const LBRACE: u32 = b'{' as u32;
const RBRACE: u32 = b'}' as u32;
const DQUOTE: u32 = b'"' as u32;
const COLON: u32 = b':' as u32;
const LBRACKET: u32 = b'[' as u32;
const RBRACKET: u32 = b']' as u32;
const DASH: u32 = b'-' as u32;
const PLUS: u32 = b'+' as u32;
const DOT: u32 = b'.' as u32;

fn is_ascii_letter(c: u32) -> bool {
    (65..=90).contains(&c) || (97..=122).contains(&c)
}

/// ASCII lower case (jison's `case-insensitive` folds ASCII letters only).
fn fold(c: u32) -> u32 {
    if (0x41..=0x5a).contains(&c) {
        c + 0x20
    } else {
        c
    }
}

/// The source text of `xychart.jison`'s three `md_string` rules from the opening backtick,
/// which jison read as one rule matching that text literally (lower case here).
fn dead_md_rule() -> Vec<u16> {
    let text = format!(
        "`){}{{ this.pushState(md_string); }}\n<md_string>(?:(?!`\").)+{}{{ return MD_STR; }}\n<md_string>(?:`",
        " ".repeat(36),
        " ".repeat(18)
    );
    text.to_lowercase().encode_utf16().collect()
}

struct Scan<'a> {
    text: &'a [u16],
    n: usize,
    dead_md: Vec<u16>,
}

impl Scan<'_> {
    fn c(&self, p: usize) -> u32 {
        cu(self.text, p)
    }

    /// End of the case-insensitive `word` (lower case) at `p`.
    fn literal(&self, word: &[u16], p: usize) -> Option<usize> {
        if p + word.len() > self.n {
            return None;
        }
        word.iter()
            .enumerate()
            .all(|(k, &b)| fold(self.c(p + k)) == u32::from(b))
            .then_some(p + word.len())
    }

    fn word(&self, word: &str, p: usize) -> Option<usize> {
        if p + word.len() > self.n {
            return None;
        }
        word.bytes()
            .enumerate()
            .all(|(k, b)| fold(self.c(p + k)) == u32::from(b))
            .then_some(p + word.len())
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
        self.word(word, p).filter(|&e| !is_word(self.c(e)))
    }

    /// `word\s*"c"\s*`.
    fn word_then(&self, word: &str, c: u32, p: usize) -> Option<usize> {
        let e = self.word(word, p)?;
        let b = self.blanks(e);
        (self.c(b) == c).then(|| self.blanks(b + 1))
    }

    fn char(&self, c: u32, p: usize) -> Option<usize> {
        (self.c(p) == c).then_some(p + 1)
    }

    /// End of the run of digits from `p` (`p` when there is none).
    fn digits(&self, p: usize) -> usize {
        let mut j = p;
        while j < self.n && is_digit(self.c(j)) {
            j += 1;
        }
        j
    }

    /// `[+-]?(?:\d+(?:\.\d+)?|\.\d+)`.
    fn number(&self, p: usize) -> Option<usize> {
        let sign = self.c(p);
        let s = if sign == PLUS || sign == DASH {
            p + 1
        } else {
            p
        };
        let int = self.digits(s);
        if int > s {
            if self.c(int) != DOT {
                return Some(int);
            }
            let frac = self.digits(int + 1);
            return Some(if frac > int + 1 { frac } else { int });
        }
        if self.c(s) != DOT {
            return None;
        }
        let frac = self.digits(s + 1);
        (frac > s + 1).then_some(frac)
    }

    fn matches(&self, k: usize, p: usize) -> Option<usize> {
        let c = self.c(p);
        match k {
            // `%%(?!\{)[^\n]*`
            0 => (c == PERCENT && self.c(p + 1) == PERCENT && self.c(p + 2) != LBRACE)
                .then(|| self.line_end(p + 2)),
            // `[^\}]%%[^\n]*`
            1 => {
                (p < self.n && c != RBRACE && self.c(p + 1) == PERCENT && self.c(p + 2) == PERCENT)
                    .then(|| self.line_end(p + 3))
            }
            // `\r?\n`
            2 | 3 => {
                let q = if c == CR { p + 1 } else { p };
                (self.c(q) == LF).then_some(q + 1)
            }
            4 => self.run(p, |c| c == LF || c == CR),
            5 => (c == PERCENT && self.c(p + 1) == PERCENT).then(|| self.line_end(p + 2)),
            6 => self.keyword("title", p),
            7 => self.word_then("acctitle", COLON, p),
            8 | 10 => Some(self.line_end(p)),
            9 => self.word_then("accdescr", COLON, p),
            11 => self.word_then("accdescr", LBRACE, p),
            12 => self.char(RBRACE, p),
            13 => Some(self.until(b'}'.into(), p)),
            14 => self.keyword("xychart-beta", p),
            15 => self.keyword("xychart", p),
            16 => self
                .word("vertical", p)
                .or_else(|| self.word("horizontal", p)),
            17 => self.keyword("x-axis", p),
            18 => self.keyword("y-axis", p),
            19 | 23 | 30 => self.char(LBRACKET, p),
            20 => (c == DASH && self.c(p + 1) == DASH && self.c(p + 2) == u32::from(b'>'))
                .then_some(p + 3),
            21 => self.keyword("line", p),
            22 => self.keyword("bar", p),
            24 => self.number(p),
            25 | 31 => self.char(RBRACKET, p),
            26 => self.literal(&self.dead_md, p),
            27 | 28 => self.char(DQUOTE, p),
            29 => Some(self.until(b'"'.into(), p)),
            32 => self.run(p, is_ascii_letter),
            33 => self.char(COLON, p),
            34 => self.char(PLUS, p),
            35 => self.char(b','.into(), p),
            36 => self.char(b'='.into(), p),
            37 => self.char(b'*'.into(), p),
            38 => self.char(b'#'.into(), p),
            39 => self.char(b'_'.into(), p),
            40 => self.char(DOT, p),
            41 => self.char(b'&'.into(), p),
            42 => self.char(DASH, p),
            43 => self.run(p, is_digit),
            44 => self.run(p, is_space),
            45 => self.char(b';'.into(), p),
            46 => (p == self.n).then_some(p),
            _ => None,
        }
    }
}

// ---- lexer -------------------------------------------------------------------------------

/// A lexed XY chart source: the tokens (trivia included), and for each token where its text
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

/// Lexes an XY chart source as v12 saw it (`v12`).
pub fn lex(src: &[u16], v12: &V12Text) -> Lexed {
    let l = XyChartLexer {
        src,
        v12,
        scan: Scan {
            text: &v12.text,
            n: v12.text.len(),
            dead_md: dead_md_rule(),
        },
        w: TokenWriter::new(v12.text.len() / 3 + 8),
        starts: Vec::new(),
        ends: Vec::new(),
        stack: Vec::new(),
        state: s::INITIAL,
        hole: 0,
    };
    l.run()
}

struct XyChartLexer<'a> {
    src: &'a [u16],
    v12: &'a V12Text,
    scan: Scan<'a>,
    w: TokenWriter,
    starts: Vec<i64>,
    ends: Vec<i64>,
    stack: Vec<u8>,
    state: u8,
    hole: usize,
}

impl XyChartLexer<'_> {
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
            let Some(e) = self.scan.matches(k, p) else {
                continue;
            };
            match rule.action {
                A::Begin(st) => {
                    self.stack.push(self.state);
                    self.state = st;
                }
                A::Pop => self.state = self.stack.pop().unwrap_or(s::INITIAL),
                A::None => {}
            }
            self.emit(rule.kind, p, e);
            return Some(e);
        }
        None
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
