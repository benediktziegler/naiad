// Ported from @mermaid-js/diagram-class 13.0.0-alpha.2, `src/parser/v12-text.ts`,
// `src/parser/rules.ts`, `src/parser/lexer.ts` and `src/parser/tokens-api.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Class lexer: v12's `classDiagram.jison` lexer rules, run on exactly the text v12's lexer
//! saw, with every token mapped back to its source range. jison semantics kept: per state, the
//! first rule that matches wins; a rule without a token skips its match; at the end of the
//! text the rules are tried once more, then lexing stops. Where jison would throw, one `Error`
//! token is written for the character and lexing goes on in the initial state.

use std::sync::LazyLock;

use naiad_core::parser_kit::{
    Hole, HoleKind, QUOTE, SourceOffsets, SourceViewOptions, TokenStream, TokenWriter,
    code_point_end, cu, is_digit, is_space, is_unicode_letter, is_word, kind, local_offset,
    source_view,
};

use crate::tokens as t;

const LF: u32 = 10;
const CR: u32 = 13;

/// v12's text for a class body, each character with its source range.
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
        let (s, e) = (c.starts[i] as usize, c.ends[i] as usize);
        b.push(OPEN, s, e);
        b.push(DEGREE, s, e);
        if digits {
            b.push(DEGREE, s, e);
        }
        for k in i + 1..j {
            b.keep(&c, k);
        }
        let (s, e) = (c.starts[j] as usize, c.ends[j] as usize);
        for o in CLOSE {
            b.push(o, s, e);
        }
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

/// Start conditions of classDiagram.jison.
pub mod s {
    pub const INITIAL: u8 = 0;
    pub const STRING: u8 = 1;
    pub const BQSTRING: u8 = 2;
    pub const GENERIC: u8 = 3;
    pub const CALLBACK_NAME: u8 = 4;
    pub const CALLBACK_ARGS: u8 = 5;
    pub const ACC_TITLE: u8 = 6;
    pub const ACC_DESCR: u8 = 7;
    pub const ACC_DESCR_MULTILINE: u8 = 8;
    pub const CLASS: u8 = 9;
    pub const CLASS_BODY: u8 = 10;
    pub const NAMESPACE: u8 = 11;
    pub const NAMESPACE_BODY: u8 = 12;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum A {
    None,
    Begin(u8),
    Pop,
    Pop2,
    PopLess,
    PopBegin(u8),
}

#[derive(Clone, Copy)]
enum M {
    Direction(usize),
    Comment,
    LitBlanks(&'static str, u8),
    Until(u8, usize),
    Ch(u8),
    Newlines,
    Blanks,
    Lit(&'static str),
    Call,
    EmptyArgs,
    End,
    Member,
    BlanksThenTwo(u8, u8),
    BlanksThenCh(u8),
    Aggregation,
    Two(u8, u8),
    Label,
    Word,
    Punctuation,
    Digits,
    Unicode,
    Space,
}

#[derive(Clone, Copy)]
struct Rule {
    m: M,
    kind: i32,
    action: A,
}

const fn r(m: M, kind: i32, action: A) -> Rule {
    Rule { m, kind, action }
}

const SKIP: i32 = -1;
const fn k(kind: u16) -> i32 {
    kind as i32
}

/// jison rules 0–98, in order.
static RULES: [Rule; 99] = {
    use A::*;
    use M::*;
    [
        r(Direction(0), k(t::DIRECTION_TB), None),
        r(Direction(1), k(t::DIRECTION_BT), None),
        r(Direction(2), k(t::DIRECTION_RL), None),
        r(Direction(3), k(t::DIRECTION_LR), None),
        r(Comment, k(kind::COMMENT), None),
        r(Comment, k(kind::COMMENT), None),
        r(
            LitBlanks("accTitle", b':'),
            k(t::ACC_TITLE),
            Begin(s::ACC_TITLE),
        ),
        r(Until(b'\n', 0), k(t::ACC_TITLE_VALUE), Pop),
        r(
            LitBlanks("accDescr", b':'),
            k(t::ACC_DESCR),
            Begin(s::ACC_DESCR),
        ),
        r(Until(b'\n', 0), k(t::ACC_DESCR_VALUE), Pop),
        r(
            LitBlanks("accDescr", b'{'),
            SKIP,
            Begin(s::ACC_DESCR_MULTILINE),
        ),
        r(Ch(b'}'), SKIP, Pop),
        r(Until(b'}', 0), k(t::ACC_DESCR_MULTILINE_VALUE), None),
        // 13
        r(Newlines, k(kind::NEWLINE), None),
        r(Blanks, SKIP, None),
        r(Lit("classDiagram-v2"), k(t::CLASS_DIAGRAM), None),
        r(Lit("classDiagram"), k(t::CLASS_DIAGRAM), None),
        r(Lit("[*]"), k(t::EDGE_STATE), None),
        r(Call, SKIP, Begin(s::CALLBACK_NAME)),
        r(EmptyArgs, SKIP, Pop),
        r(Ch(b'('), SKIP, PopBegin(s::CALLBACK_ARGS)),
        r(Until(b'(', 0), k(t::CALLBACK_NAME), None),
        r(Ch(b')'), SKIP, Pop),
        r(Until(b')', 0), k(t::CALLBACK_ARGS), None),
        // 24
        r(Ch(b'"'), SKIP, Pop),
        r(Until(b'"', 0), k(t::STR), None),
        r(Ch(b'"'), SKIP, Begin(s::STRING)),
        r(Lit("style"), k(t::STYLE), None),
        r(Lit("classDef"), k(t::CLASS_DEF), None),
        r(Lit("namespace"), k(t::NAMESPACE), Begin(s::NAMESPACE)),
        // 30: namespace
        r(Newlines, k(kind::NEWLINE), Pop),
        r(Blanks, SKIP, None),
        r(Ch(b'{'), k(t::STRUCT_START), Begin(s::NAMESPACE_BODY)),
        r(Ch(b'}'), SKIP, PopLess),
        // 34: namespace-body
        r(Ch(b'}'), k(t::STRUCT_STOP), Pop),
        r(End, k(t::EOF_IN_STRUCT), None),
        r(Newlines, k(kind::NEWLINE), None),
        r(Blanks, SKIP, None),
        r(Lit("[*]"), k(t::EDGE_STATE), None),
        // 39
        r(Lit("class"), k(t::CLASS), Begin(s::CLASS)),
        r(Newlines, k(kind::NEWLINE), Pop),
        r(Blanks, SKIP, None),
        r(Ch(b'}'), k(t::STRUCT_STOP), Pop2),
        r(Ch(b'{'), k(t::STRUCT_START), Begin(s::CLASS_BODY)),
        // 44: class-body
        r(Ch(b'}'), k(t::STRUCT_STOP), Pop),
        r(End, k(t::EOF_IN_STRUCT), None),
        r(Lit("[*]"), k(t::EDGE_STATE), None),
        r(Ch(b'{'), k(t::OPEN_IN_STRUCT), None),
        r(Ch(b'\n'), SKIP, None),
        r(Member, k(t::MEMBER), None),
        // 50
        r(Lit("cssClass"), k(t::CSS_CLASS), None),
        r(Lit("callback"), k(t::CALLBACK), None),
        r(Lit("link"), k(t::LINK), None),
        r(Lit("click"), k(t::CLICK), None),
        r(Lit("note for"), k(t::NOTE_FOR), None),
        r(Lit("note"), k(t::NOTE), None),
        r(Two(b'<', b'<'), k(t::ANNOTATION_START), None),
        r(Two(b'>', b'>'), k(t::ANNOTATION_END), None),
        r(Lit("href"), k(t::HREF), None),
        // 59
        r(Ch(b'~'), SKIP, Pop),
        r(Until(b'~', 0), k(t::GENERIC_TYPE), None),
        r(Ch(b'~'), SKIP, Begin(s::GENERIC)),
        r(Ch(b'`'), SKIP, Pop),
        r(Until(b'`', 1), k(t::BQUOTE_STR), None),
        r(Ch(b'`'), SKIP, Begin(s::BQSTRING)),
        // 65
        r(Lit("_self"), k(t::LINK_TARGET), None),
        r(Lit("_blank"), k(t::LINK_TARGET), None),
        r(Lit("_parent"), k(t::LINK_TARGET), None),
        r(Lit("_top"), k(t::LINK_TARGET), None),
        // 69
        r(BlanksThenTwo(b'<', b'|'), k(t::EXTENSION), None),
        r(BlanksThenTwo(b'|', b'>'), k(t::EXTENSION), None),
        r(BlanksThenCh(b'>'), k(t::DEPENDENCY), None),
        r(BlanksThenCh(b'<'), k(t::DEPENDENCY), None),
        r(BlanksThenCh(b'*'), k(t::COMPOSITION), None),
        r(Aggregation, k(t::AGGREGATION), None),
        r(BlanksThenTwo(b'(', b')'), k(t::LOLLIPOP), None),
        r(Two(b'-', b'-'), k(t::LINE), None),
        r(Two(b'.', b'.'), k(t::DOTTED_LINE), None),
        r(Label, k(t::LABEL), None),
        r(Lit(":::"), k(t::STYLE_SEPARATOR), None),
        // 80
        r(Ch(b'-'), k(t::MINUS), None),
        r(Ch(b'.'), k(t::DOT), None),
        r(Ch(b'+'), k(t::PLUS), None),
        r(Ch(b':'), k(t::COLON), None),
        r(Ch(b','), k(t::COMMA), None),
        r(Ch(b'#'), k(t::BRKT), None),
        r(Ch(b'#'), k(t::BRKT), None),
        r(Ch(b'%'), k(t::PCT), None),
        r(Ch(b'='), k(t::EQUALS), None),
        r(Ch(b'='), k(t::EQUALS), None),
        r(Word, k(t::ALPHA), None),
        r(Ch(b'['), k(t::SQS), None),
        r(Ch(b']'), k(t::SQE), None),
        r(Punctuation, k(t::PUNCTUATION), None),
        r(Digits, k(t::NUM), None),
        r(Unicode, k(t::UNICODE_TEXT), None),
        r(Space, k(t::SPACE), None),
        r(Space, k(t::SPACE), None),
        r(End, k(t::EOF), None),
    ]
};

fn range(a: usize, b: usize) -> impl Iterator<Item = usize> {
    a..=b
}

/// Each start condition's rules, in the order jison tries them.
static CONDITIONS: LazyLock<Vec<Vec<usize>>> = LazyLock::new(|| {
    let all: Vec<usize> = std::iter::once(26)
        .chain(range(50, 58))
        .chain(std::iter::once(61))
        .chain(range(64, 82))
        .chain(range(87, 96))
        .chain(std::iter::once(98))
        .collect();
    let with_all = |own: Vec<usize>| {
        let mut v: Vec<usize> = own.into_iter().chain(all.iter().copied()).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let mut initial: Vec<usize> = range(0, 6).collect();
    initial.extend([8, 10, 13, 14, 15, 16, 17, 18, 27, 28, 29, 39]);
    initial.extend(range(83, 86));
    initial.push(97);
    vec![
        with_all(initial),
        with_all(vec![24, 25]),
        with_all(vec![62, 63]),
        with_all(vec![59, 60]),
        with_all(vec![19, 20, 21]),
        with_all(vec![22, 23]),
        with_all(vec![7]),
        with_all(vec![9]),
        with_all(vec![11, 12]),
        with_all(vec![40, 41, 42, 43]),
        with_all(vec![44, 45, 46, 47, 48, 49]),
        with_all(vec![29, 30, 31, 32, 33]),
        with_all(vec![29, 34, 35, 36, 37, 38, 39]),
    ]
});

const DIRECTIONS: [&str; 4] = ["TB", "BT", "RL", "LR"];
const DIRECTION: &str = "direction";
const PUNCTUATION_CHARS: &str = "!\"#$%&'*+,-.`?\\/";

fn is_line_sep(c: u32) -> bool {
    c == LF || c == 0x2028 || c == 0x2029
}

/// The scanner's state: the text and the memos of the `direction` rules.
struct Scan<'a> {
    text: &'a [u16],
    dir_failed: [i64; 4],
    dir_next: i64,
    line_end_at: i64,
}

fn starts_with(t: &[u16], p: usize, word: &str) -> bool {
    word.encode_utf16()
        .enumerate()
        .all(|(k, u)| t.get(p + k) == Some(&u))
}

fn index_of(t: &[u16], word: &str, from: usize) -> i64 {
    let w: Vec<u16> = word.encode_utf16().collect();
    if w.len() > t.len() {
        return -1;
    }
    (from..=t.len() - w.len())
        .find(|&i| t[i..i + w.len()] == w[..])
        .map_or(-1, |i| i as i64)
}

/// The last occurrence of `word` starting at or before `from`.
fn last_index_of(t: &[u16], word: &str, from: i64) -> i64 {
    let w: Vec<u16> = word.encode_utf16().collect();
    if w.len() > t.len() || from < 0 {
        return -1;
    }
    let top = (from as usize).min(t.len() - w.len());
    (0..=top)
        .rev()
        .find(|&i| t[i..i + w.len()] == w[..])
        .map_or(-1, |i| i as i64)
}

fn index_of_unit(t: &[u16], c: u8, from: usize) -> Option<usize> {
    t.get(from..)?
        .iter()
        .position(|&x| x == u16::from(c))
        .map(|k| from + k)
}

impl Scan<'_> {
    fn c(&self, i: usize) -> u32 {
        cu(self.text, i)
    }

    fn blanks_from(&self, p: usize) -> usize {
        let mut i = p;
        while is_space(self.c(i)) {
            i += 1;
        }
        i
    }

    fn line_end_from(&mut self, p: usize) -> usize {
        if self.line_end_at >= p as i64 {
            return self.line_end_at as usize;
        }
        let mut i = p;
        while i < self.text.len() && !is_line_sep(self.c(i)) {
            i += 1;
        }
        self.line_end_at = i as i64;
        i
    }

    fn direction(&mut self, d: usize, p: usize) -> Option<usize> {
        let t = self.text;
        let le = self.line_end_from(p);
        if self.dir_failed[d] == le as i64 {
            return None;
        }
        if self.dir_next != -1 && self.dir_next < p as i64 {
            self.dir_next = index_of(t, DIRECTION, p);
        }
        let dd = DIRECTIONS[d];
        if self.dir_next != -1 && self.dir_next < le as i64 {
            let mut k = last_index_of(t, DIRECTION, le as i64 - 1);
            while k >= p as i64 {
                let ku = k as usize;
                let next = if k > 0 {
                    last_index_of(t, DIRECTION, k - 1)
                } else {
                    -1
                };
                if ku + DIRECTION.len() > le {
                    k = next;
                    continue;
                }
                let mut i = ku + DIRECTION.len();
                if !is_space(self.c(i)) {
                    k = next;
                    continue;
                }
                while is_space(self.c(i)) {
                    i += 1;
                }
                if !starts_with(t, i, dd) {
                    k = next;
                    continue;
                }
                return Some(index_of_unit(t, b'\n', i + 2).unwrap_or(t.len()));
            }
        }
        self.dir_failed[d] = le as i64;
        None
    }

    fn matches(&mut self, m: M, p: usize) -> Option<usize> {
        let t = self.text;
        let n = t.len();
        match m {
            M::Direction(d) => self.direction(d, p),
            M::Comment => {
                if self.c(p) != u32::from(b'%') || self.c(p + 1) != u32::from(b'%') {
                    return None;
                }
                let Some(mut i) = index_of_unit(t, b'\n', p) else {
                    return Some(n);
                };
                while self.c(i) == LF {
                    i += 1;
                }
                Some(i)
            }
            M::LitBlanks(word, close) => {
                if !starts_with(t, p, word) {
                    return None;
                }
                let i = self.blanks_from(p + word.len());
                if self.c(i) != u32::from(close) {
                    return None;
                }
                Some(self.blanks_from(i + 1))
            }
            M::Until(stop, min) => {
                let end = index_of_unit(t, stop, p).unwrap_or(n);
                (end - p >= min).then_some(end)
            }
            M::Ch(c) => (self.c(p) == u32::from(c)).then_some(p + 1),
            M::Newlines => {
                let mut end = None;
                let mut i = p;
                while is_space(self.c(i)) {
                    if self.c(i) == LF {
                        end = Some(i + 1);
                    }
                    i += 1;
                }
                end
            }
            M::Blanks => {
                let i = self.blanks_from(p);
                (i > p).then_some(i)
            }
            M::Lit(word) => {
                if !starts_with(t, p, word) {
                    return None;
                }
                let end = p + word.len();
                let last = u32::from(*word.as_bytes().last().expect("non-empty"));
                if is_word(last) && is_word(self.c(end)) {
                    None
                } else {
                    Some(end)
                }
            }
            M::Call => {
                if !starts_with(t, p, "call") {
                    return None;
                }
                let i = self.blanks_from(p + 4);
                (i > p + 4).then_some(i)
            }
            M::EmptyArgs => {
                if self.c(p) != u32::from(b'(') {
                    return None;
                }
                let i = self.blanks_from(p + 1);
                (self.c(i) == u32::from(b')')).then_some(i + 1)
            }
            M::End => (p >= n).then_some(p),
            M::Member => {
                let mut i = p;
                while i < n {
                    let c = self.c(i);
                    if c == u32::from(b'{') || c == u32::from(b'}') || c == LF {
                        break;
                    }
                    i += 1;
                }
                Some(i)
            }
            M::BlanksThenTwo(a, b) => {
                let i = self.blanks_from(p);
                (self.c(i) == u32::from(a) && self.c(i + 1) == u32::from(b)).then_some(i + 2)
            }
            M::BlanksThenCh(c) => {
                let i = self.blanks_from(p);
                (self.c(i) == u32::from(c)).then_some(i + 1)
            }
            M::Aggregation => {
                let i = self.blanks_from(p);
                (self.c(i) == u32::from(b'o') && !is_word(self.c(i + 1))).then_some(i + 1)
            }
            M::Two(a, b) => {
                (self.c(p) == u32::from(a) && self.c(p + 1) == u32::from(b)).then_some(p + 2)
            }
            M::Label => {
                if self.c(p) != u32::from(b':') {
                    return None;
                }
                let mut i = p + 1;
                while i < n {
                    let c = self.c(i);
                    if c == u32::from(b':') || c == LF || c == u32::from(b';') {
                        break;
                    }
                    i += 1;
                }
                (i > p + 1).then_some(i)
            }
            M::Word => {
                let mut i = p;
                while is_word(self.c(i)) {
                    i += 1;
                }
                (i > p).then_some(i)
            }
            M::Punctuation => {
                let c = self.c(p);
                (p < n && c < 128 && PUNCTUATION_CHARS.as_bytes().contains(&(c as u8)))
                    .then_some(p + 1)
            }
            M::Digits => {
                let mut i = p;
                while is_digit(self.c(i)) {
                    i += 1;
                }
                (i > p).then_some(i)
            }
            M::Unicode => (p < n && is_unicode_letter(self.c(p))).then_some(p + 1),
            M::Space => (p < n && is_space(self.c(p))).then_some(p + 1),
        }
    }
}

/// A lexed class source: the tokens (trivia included), and for each token where its text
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

/// Lexes a class source as v12 saw it. `from` (a source offset) starts the lex there, with
/// `states` pushed over the initial state.
pub fn lex(src: &[u16], v12: &V12Text, from: usize, states: &[u8]) -> Lexed {
    let l = ClassLexer {
        src,
        v12,
        scan: Scan {
            text: &v12.text,
            dir_failed: [-1; 4],
            dir_next: -2,
            line_end_at: -1,
        },
        w: TokenWriter::new((v12.text.len() >> 2) + 8),
        starts: Vec::new(),
        ends: Vec::new(),
        stack: vec![s::INITIAL],
        hole: 0,
    };
    l.run(from, states)
}

struct ClassLexer<'a> {
    src: &'a [u16],
    v12: &'a V12Text,
    scan: Scan<'a>,
    w: TokenWriter,
    starts: Vec<i64>,
    ends: Vec<i64>,
    stack: Vec<u8>,
    hole: usize,
}

impl ClassLexer<'_> {
    fn run(mut self, from: usize, states: &[u8]) -> Lexed {
        let n = self.v12.text.len();
        self.stack.extend_from_slice(states);
        let mut p = if from > 0 { self.text_index(from) } else { 0 };
        while self
            .v12
            .holes
            .get(self.hole)
            .is_some_and(|h| h.start < from)
        {
            self.hole += 1;
        }
        let mut done = false;
        while !done {
            if p >= n {
                done = true;
            }
            match self.step(p) {
                Some(at) => p = at,
                None if p < n => {
                    let end = code_point_end(&self.v12.text, p);
                    self.emit(kind::ERROR, p, end);
                    self.stack.clear();
                    self.stack.push(s::INITIAL);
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
        let state = *self.stack.last().unwrap_or(&s::INITIAL);
        for &k in &CONDITIONS[usize::from(state)] {
            let rule = RULES[k];
            let Some(e) = self.scan.matches(rule.m, p) else {
                continue;
            };
            self.act(rule.action);
            if rule.action == A::PopLess {
                return Some(p);
            }
            if rule.kind >= 0 {
                self.emit(rule.kind as u16, p, e);
            }
            return Some(e);
        }
        None
    }

    fn act(&mut self, action: A) {
        let st = &mut self.stack;
        let pop = |st: &mut Vec<u8>| {
            if st.len() > 1 {
                st.pop();
            }
        };
        match action {
            A::Begin(s) => st.push(s),
            A::Pop | A::PopLess => pop(st),
            A::Pop2 => {
                pop(st);
                pop(st);
            }
            A::PopBegin(s) => {
                pop(st);
                st.push(s);
            }
            A::None => {}
        }
    }

    fn text_index(&self, at: usize) -> usize {
        let v = self.v12;
        let (mut lo, mut hi) = (0, v.length);
        while lo < hi {
            let mid = (lo + hi) >> 1;
            if (v.starts[mid] as usize) < at {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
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

    fn emit(&mut self, k: u16, s: usize, e: usize) {
        let start = self.source_start(s);
        let end = if e > s { self.source_end(e - 1) } else { start };
        self.trivia(start);
        self.w.push(k, start, end);
        self.starts.push(s as i64);
        self.ends.push(e as i64);
    }
}

/// The text of lexed token `i` as v12's parser read it, or the source text of a trivia token.
pub fn token_value(src: &[u16], v12: &V12Text, l: &Lexed, i: usize) -> String {
    let s = l.text_start.get(i).copied().unwrap_or(-1);
    if s < 0 {
        let a = l.tokens.start.get(i).map_or(0, |&x| x as usize);
        let b = l.tokens.end.get(i).map_or(0, |&x| x as usize);
        return String::from_utf16_lossy(&src[a..b]);
    }
    let e = (l.text_end.get(i).copied().unwrap_or(s) as usize).min(v12.length);
    let s = (s as usize).min(e);
    decode_entities(&v12.text[s..e])
}
