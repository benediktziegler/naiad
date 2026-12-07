// Ported from @mermaid-js/diagram-er 13.0.0-alpha.2, `src/parser/view.ts` and
// `src/parser/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! ER lexer: a state machine mirroring the start conditions of v12's `erDiagram.jison`, run on
//! the text v12's lexer saw (comments and directives cut, CR as LF, entities as v12's
//! placeholders, a `\n` appended), with every token mapped back to its source range. jison's
//! matching is kept: per state the first rule that matches wins, every rule is
//! case-insensitive, and when the text runs out the rules are tried once more on the empty
//! rest. Comments and directives are trivia tokens in source order.

use naiad_core::parser_kit::{
    HoleKind, QUOTE, SourceOffsets, SourceViewOptions, code_point_end, cu, is_digit, is_line_end,
    is_space, is_word, kind, local_offset, source_view,
};

use crate::tokens as t;

const LF: u32 = 10;
const CR: u32 = 13;

/// v12's text for an ER body, each character with its source range.
pub struct View {
    /// The text, with the `\n` v12 appended.
    pub text: Vec<u16>,
    /// Source start of each character, then the source length.
    starts: Vec<u32>,
    /// Source end of each character.
    ends: Vec<u32>,
    /// Comments and directives: (start, end, kind).
    trivia: Vec<(usize, usize, u16)>,
}

impl View {
    fn start(&self, i: usize) -> usize {
        self.starts.get(i).copied().unwrap_or(0) as usize
    }

    fn end(&self, i: usize) -> usize {
        if i == 0 {
            return self.start(0);
        }
        self.ends.get(i - 1).copied().unwrap_or(0) as usize
    }
}

const OPEN: u16 = 0xfb02;
const DEGREE: u16 = 0xb0;
const CLOSE: [u16; 2] = [0xb6, 0xdf];

/// The ER view of `src[from…]`; `directives` are the `%%{…}%%` ranges from preprocess.
pub fn er_view(src: &[u16], from: usize, directives: &[(usize, usize)]) -> View {
    let base = source_view(src, from, directives, SourceViewOptions::default());
    let bt = &base.text;
    let mut offsets = base.runs.as_deref().map(|r| SourceOffsets::new(r, 0));
    let mut at = |i: usize| match offsets.as_mut() {
        Some(o) => o.source(i),
        None => i,
    };
    let mut text: Vec<u16> = Vec::with_capacity(bt.len() + 1);
    let mut starts: Vec<u32> = Vec::with_capacity(bt.len() + 2);
    let mut ends: Vec<u32> = Vec::with_capacity(bt.len() + 1);
    let mut push = |c: u16, s: usize, e: usize| {
        text.push(c);
        starts.push(s as u32);
        ends.push(e as u32);
    };
    let mut k = local_offset(&base, from);
    while k < bt.len() && is_space(cu(bt, k)) {
        k += 1;
    }
    let quoted = |s: usize| {
        base.mask
            .as_ref()
            .is_some_and(|m| m.get(s).is_some_and(|&b| b & QUOTE != 0))
    };
    let mut i = k;
    while i < bt.len() {
        let c = cu(bt, i);
        let s = at(i);
        if c == CR {
            if cu(bt, i + 1) == LF {
                let e = at(i + 1) + 1;
                push(10, s, e);
                i += 2;
            } else {
                push(10, s, s + 1);
                i += 1;
            }
            continue;
        }
        if c == u32::from(b'#') {
            // `#\w+;` → `ﬂ°…¶ß` (`ﬂ°°…¶ß` for digits only).
            let mut j = i + 1;
            let mut digits = true;
            while j < bt.len() && is_word(cu(bt, j)) {
                if !is_digit(cu(bt, j)) {
                    digits = false;
                }
                j += 1;
            }
            if j > i + 1 && cu(bt, j) == u32::from(b';') {
                push(OPEN, s, s + 1);
                push(DEGREE, s, s + 1);
                if digits {
                    push(DEGREE, s, s + 1);
                }
                for (q, &unit) in bt.iter().enumerate().take(j).skip(i + 1) {
                    let sq = at(q);
                    let ch = if quoted(sq) { u16::from(b'\'') } else { unit };
                    push(ch, sq, sq + 1);
                }
                let sj = at(j);
                push(CLOSE[0], sj, sj + 1);
                push(CLOSE[1], sj, sj + 1);
                i = j + 1;
                continue;
            }
        }
        let ch = if quoted(s) { u16::from(b'\'') } else { bt[i] };
        push(ch, s, s + 1);
        i += 1;
    }
    // The appended `\n`: it starts and ends at the source's end.
    text.push(10);
    starts.push(src.len() as u32);
    ends.push(src.len() as u32);
    starts.push(src.len() as u32);
    // Comments and directives as trivia: a directive that starts a comment's line is trivia of
    // its own, and the comment starts after it.
    let mut trivia = Vec::new();
    let mut d = 0;
    for h in &base.holes {
        if h.kind == HoleKind::Drop {
            continue;
        }
        let mut from = h.start;
        if h.kind == HoleKind::Comment {
            while d < directives.len() && directives[d].0 < from {
                d += 1;
            }
            while let Some(&(rs, re)) = directives.get(d) {
                if rs != from || re > h.end {
                    break;
                }
                trivia.push((rs, re, kind::DIRECTIVE));
                from = re;
                d += 1;
            }
        }
        if from < h.end {
            let k = if h.kind == HoleKind::Comment {
                kind::COMMENT
            } else {
                kind::DIRECTIVE
            };
            trivia.push((from, h.end, k));
        }
    }
    View {
        text,
        starts,
        ends,
        trivia,
    }
}

/// Undoes v12's entity placeholders, as v12's renderer read the text.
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
        if text[i] == OPEN {
            out.push(u16::from(b'&'));
            i += 1;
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

/// The lexed tokens of one source, trivia included.
pub struct Lexed {
    /// Kind per token; the last is [`kind::EOF`].
    pub kind: Vec<u16>,
    /// Source start per token.
    pub start: Vec<usize>,
    /// Source end per token.
    pub end: Vec<usize>,
    /// View range per token (`usize::MAX` for trivia).
    pub text_start: Vec<usize>,
    /// View end per token.
    pub text_end: Vec<usize>,
    /// The view.
    pub view: View,
}

impl Lexed {
    /// Number of tokens, EOF included.
    pub fn len(&self) -> usize {
        self.kind.len()
    }

    /// The token's text as v12 read it, entities decoded.
    pub fn text(&self, i: usize) -> String {
        let (a, b) = (self.text_start[i], self.text_end[i]);
        if a == usize::MAX || a >= b {
            return String::new();
        }
        decode_entities(&self.view.text[a..b])
    }
}

/// Lexes `src` (UTF-16) whose body starts at `from`.
pub fn lex(src: &[u16], from: usize, directives: &[(usize, usize)]) -> Lexed {
    let view = er_view(src, from, directives);
    let raw = {
        let mut lx = Lexer::new(&view.text);
        lx.lex();
        lx.out
    };
    let mut out = Lexed {
        kind: Vec::with_capacity(raw.len() + view.trivia.len() + 1),
        start: Vec::new(),
        end: Vec::new(),
        text_start: Vec::new(),
        text_end: Vec::new(),
        view,
    };
    let mut k = 0;
    let trivia = std::mem::take(&mut out.view.trivia);
    let push = |out: &mut Lexed, kind: u16, s: usize, e: usize, ts: usize, te: usize| {
        out.kind.push(kind);
        out.start.push(s);
        out.end.push(e);
        out.text_start.push(ts);
        out.text_end.push(te);
    };
    for &(kd, a, b) in &raw {
        let start = out.view.start(a);
        let end = if b > a { out.view.end(b) } else { start };
        while k < trivia.len() && trivia[k].0 < start {
            let (s, e, tk) = trivia[k];
            push(&mut out, tk, s, e, usize::MAX, usize::MAX);
            k += 1;
        }
        push(&mut out, kd, start, end, a, b);
    }
    while k < trivia.len() {
        let (s, e, tk) = trivia[k];
        push(&mut out, tk, s, e, usize::MAX, usize::MAX);
        k += 1;
    }
    out.view.trivia = trivia;
    let n = src.len();
    push(&mut out, kind::EOF, n, n, usize::MAX, usize::MAX);
    out
}

// ---- the state machine -------------------------------------------------------------------

const INITIAL: u8 = 0;
const BLOCK: u8 = 1;
const BLOCK_BQ: u8 = 2;
const ACC_TITLE: u8 = 3;
const ACC_DESCR: u8 = 4;
const ACC_DESCR_MULTILINE: u8 = 5;
const STYLE: u8 = 6;

const SKIP: u16 = u16::MAX;

fn lower(c: u32) -> u32 {
    if (65..=90).contains(&c) { c + 32 } else { c }
}

fn is_letter(c: u32) -> bool {
    (65..=90).contains(&c) || (97..=122).contains(&c)
}

/// UNICODE_TEXT `([^\x00-\x7F]|\w|-|\*|\.)+`.
fn is_unicode_text(c: u32) -> bool {
    c != u32::MAX && (c > 127 || is_word(c) || c == 45 || c == 42 || c == 46)
}

/// STYLE_TEXT `([^\x00-\x7F]|\w|-|\*)+`.
fn is_style_text(c: u32) -> bool {
    c != u32::MAX && (c > 127 || is_word(c) || c == 45 || c == 42)
}

/// The first character of a block ATTRIBUTE_WORD (case-insensitive matching lets U+00B5 in).
fn is_attr_start(c: u32) -> bool {
    c != u32::MAX && (c >= 0xc0 || is_letter(c) || c == 42 || c == 95 || c == 0xb5)
}

/// The rest of an ATTRIBUTE_WORD.
fn is_attr_part(c: u32) -> bool {
    c != u32::MAX
        && (c >= 0xc0
            || is_letter(c)
            || is_digit(c)
            || c == 0xb5
            || (c < 128 && b"-_[]().,*".contains(&(c as u8))))
}

/// The direction words, lower case.
const DIRECTIONS: [&[u8; 2]; 4] = [b"tb", b"bt", b"rl", b"lr"];
const DIRECTION_KINDS: [u16; 4] = [
    t::DIRECTION_TB,
    t::DIRECTION_BT,
    t::DIRECTION_RL,
    t::DIRECTION_LR,
];

/// The initial state's literal rules after `[`/`]`, in jison's order: (word, kind, begin).
const KEYWORDS: &[(&str, u16)] = &[
    ("one or zero", t::ZERO_OR_ONE),
    ("one or more", t::ONE_OR_MORE),
    ("one or many", t::ONE_OR_MORE),
    ("1+", t::ONE_OR_MORE),
    ("|o", t::ZERO_OR_ONE),
    ("zero or one", t::ZERO_OR_ONE),
    ("zero or more", t::ZERO_OR_MORE),
    ("zero or many", t::ZERO_OR_MORE),
    ("0+", t::ZERO_OR_MORE),
    ("}o", t::ZERO_OR_MORE),
    ("many(0)", t::ZERO_OR_MORE),
    ("many(1)", t::ONE_OR_MORE),
    ("many", t::ZERO_OR_MORE),
    ("}|", t::ONE_OR_MORE),
    ("one", t::ONLY_ONE),
    ("only one", t::ONLY_ONE),
];

const LINKS: &[(&str, u16)] = &[
    ("||", t::ONLY_ONE),
    ("o|", t::ZERO_OR_ONE),
    ("o{", t::ZERO_OR_MORE),
    ("|{", t::ONE_OR_MORE),
];

const LINES: &[(&str, u16)] = &[
    ("..", t::NON_IDENTIFYING),
    ("--", t::IDENTIFYING),
    ("to", t::IDENTIFYING),
    ("optionally to", t::NON_IDENTIFYING),
    (".-", t::NON_IDENTIFYING),
    ("-.", t::NON_IDENTIFYING),
];

struct Lexer<'a> {
    text: &'a [u16],
    n: usize,
    out: Vec<(u16, usize, usize)>,
    stack: Vec<u8>,
    dir_from: usize,
    dir_line_end: usize,
    dir_valid: bool,
    dir_last: [i64; 4],
    dir_end: [usize; 4],
    quote_from: i64,
    quote_at: i64,
    tilde_from: i64,
    tilde_at: i64,
    space_from: i64,
    space_at: i64,
    line_from: i64,
    line_at: i64,
    last_tilde_line: i64,
    last_tilde: i64,
}

impl<'a> Lexer<'a> {
    fn new(text: &'a [u16]) -> Self {
        Self {
            text,
            n: text.len(),
            out: Vec::new(),
            stack: vec![INITIAL],
            dir_from: 0,
            dir_line_end: 0,
            dir_valid: false,
            dir_last: [-1; 4],
            dir_end: [0; 4],
            quote_from: -1,
            quote_at: -1,
            tilde_from: -1,
            tilde_at: -1,
            space_from: -1,
            space_at: -1,
            line_from: -1,
            line_at: -1,
            last_tilde_line: -1,
            last_tilde: -1,
        }
    }

    fn c(&self, i: usize) -> u32 {
        cu(self.text, i)
    }

    fn state(&self) -> u8 {
        self.stack.last().copied().unwrap_or(INITIAL)
    }

    fn lex(&mut self) {
        let mut i = 0;
        while i < self.n {
            let depth = self.stack.len();
            let state = self.state();
            let j = self.step(i);
            // A step that neither moves nor changes state would repeat forever.
            i = if j <= i && self.stack.len() == depth && self.state() == state {
                i + 1
            } else {
                j
            };
        }
        match self.state() {
            INITIAL => self.emit(t::END_OF_INPUT, self.n, self.n),
            ACC_TITLE => self.emit(t::ACC_TITLE_VALUE, self.n, self.n),
            ACC_DESCR => self.emit(t::ACC_DESCR_VALUE, self.n, self.n),
            ACC_DESCR_MULTILINE => self.emit(t::ACC_DESCR_MULTILINE_VALUE, self.n, self.n),
            _ => self.n,
        };
    }

    fn emit(&mut self, kind: u16, start: usize, end: usize) -> usize {
        if kind != SKIP {
            self.out.push((kind, start, end));
        }
        end
    }

    fn index_of(&self, c: u8, from: usize) -> usize {
        let c = u16::from(c);
        self.text
            .get(from..)
            .and_then(|s| s.iter().position(|&x| x == c))
            .map_or(self.n, |p| from + p)
    }

    fn step(&mut self, i: usize) -> usize {
        let state = self.state();
        match state {
            INITIAL => self.initial(i),
            BLOCK => self.block(i),
            BLOCK_BQ => {
                if self.c(i) == u32::from(b'`') {
                    self.stack.pop();
                    i + 1
                } else {
                    let e = self.index_of(b'`', i);
                    self.emit(t::ATTRIBUTE_WORD, i, e)
                }
            }
            ACC_TITLE | ACC_DESCR => {
                self.stack.pop();
                let e = self.index_of(b'\n', i);
                let k = if state == ACC_TITLE {
                    t::ACC_TITLE_VALUE
                } else {
                    t::ACC_DESCR_VALUE
                };
                self.emit(k, i, e)
            }
            ACC_DESCR_MULTILINE => {
                if self.c(i) == u32::from(b'}') {
                    self.stack.pop();
                    i + 1
                } else {
                    let e = self.index_of(b'}', i);
                    self.emit(t::ACC_DESCR_MULTILINE_VALUE, i, e)
                }
            }
            _ => self.style(i),
        }
    }

    /// `word` at `i`, ignoring ASCII case; with `\b` after it when it ends in a word character.
    fn lit(&self, i: usize, word: &str) -> Option<usize> {
        let b = word.as_bytes();
        for (k, &ch) in b.iter().enumerate() {
            if lower(self.c(i + k)) != u32::from(ch.to_ascii_lowercase()) {
                return None;
            }
        }
        let end = i + b.len();
        let boundary = is_word(u32::from(b[b.len() - 1]));
        if boundary && is_word(self.c(end)) {
            return None;
        }
        Some(end)
    }

    /// `prefix\s*mark\s*`.
    fn opener(&self, i: usize, prefix: &str, mark: u8) -> Option<usize> {
        let b = prefix.as_bytes();
        for (k, &ch) in b.iter().enumerate() {
            if lower(self.c(i + k)) != u32::from(ch.to_ascii_lowercase()) {
                return None;
            }
        }
        let j = self.spaces(i + b.len());
        (self.c(j) == u32::from(mark)).then(|| self.spaces(j + 1))
    }

    fn initial(&mut self, i: usize) -> usize {
        let c = self.c(i);
        let lc = lower(c);
        // 0–4: accTitle / accDescr openers.
        if lc == u32::from(b'a') {
            if let Some(e) = self.opener(i, "accTitle", b':') {
                self.stack.push(ACC_TITLE);
                return self.emit(t::ACC_TITLE, i, e);
            }
            if let Some(e) = self.opener(i, "accDescr", b':') {
                self.stack.push(ACC_DESCR);
                return self.emit(t::ACC_DESCR, i, e);
            }
            if let Some(e) = self.opener(i, "accDescr", b'{') {
                self.stack.push(ACC_DESCR_MULTILINE);
                return e;
            }
        }
        // 7–10: `.*direction\s+XX[^\n]*`.
        for (d, &kind) in DIRECTION_KINDS.iter().enumerate() {
            if let Some(e) = self.direction(i, d) {
                return self.emit(kind, i, e);
            }
        }
        // 11, 12: blanks, line breaks.
        if c == 32 || c == 9 || c == 13 {
            let mut j = i;
            while matches!(self.c(j), 32 | 9 | 13) {
                j += 1;
            }
            return j;
        }
        if c == LF {
            let mut j = i;
            while self.c(j) == LF {
                j += 1;
            }
            return self.emit(kind::NEWLINE, i, j);
        }
        if c == u32::from(b'"') {
            if let Some(e) = self.entity_name(i) {
                return self.emit(t::ENTITY_NAME, i, e);
            }
            if let Some(e) = self.quoted(i) {
                return self.emit(t::WORD, i, e);
            }
        }
        if let Some(e) = self.lit(i, "erDiagram") {
            return self.emit(t::ER_DIAGRAM, i, e);
        }
        if c == u32::from(b'{') {
            self.stack.push(BLOCK);
            return self.emit(t::BLOCK_START, i, i + 1);
        }
        if c == u32::from(b'#') {
            return self.emit(t::BRKT, i, i + 1);
        }
        if c == u32::from(b',') {
            return self.emit(t::COMMA, i, i + 1);
        }
        if let Some(e) = self.lit(i, ":::") {
            return self.emit(t::STYLE_SEPARATOR, i, e);
        }
        if c == u32::from(b':') {
            return self.emit(t::COLON, i, i + 1);
        }
        if c == u32::from(b'[') {
            return self.emit(t::SQS, i, i + 1);
        }
        if c == u32::from(b']') {
            return self.emit(t::SQE, i, i + 1);
        }
        if let Some(e) = self.lit(i, "style") {
            self.stack.push(STYLE);
            return self.emit(t::STYLE, i, e);
        }
        if let Some(e) = self.lit(i, "classDef") {
            self.stack.push(STYLE);
            return self.emit(t::CLASS_DEF, i, e);
        }
        if let Some(e) = self.lit(i, "class") {
            return self.emit(t::CLASS, i, e);
        }
        if let Some(e) = self.lit(i, "subgraph") {
            return self.emit(t::SUBGRAPH, i, e);
        }
        if self.lit(i, "end").is_some() {
            let e = self.spaces(i + 3);
            return self.emit(t::END, i, e);
        }
        for &(w, k) in KEYWORDS {
            if let Some(e) = self.lit(i, w) {
                return self.emit(k, i, e);
            }
        }
        if let Some(e) = self.decimal(i) {
            return self.emit(t::DECIMAL_NUM, i, e);
        }
        if c == u32::from(b'1') {
            if self.one_before_word(i) || self.one_before_link(i) {
                return self.emit(t::ONLY_ONE, i, i + 1);
            }
            return self.emit(t::ENTITY_ONE, i, i + 1);
        }
        if is_digit(c) {
            let mut j = i;
            while is_digit(self.c(j)) {
                j += 1;
            }
            return self.emit(t::NUM, i, j);
        }
        for &(w, k) in LINKS {
            if let Some(e) = self.lit(i, w) {
                return self.emit(k, i, e);
            }
        }
        if lc == u32::from(b'u') && self.before_link(i + 1) {
            return self.emit(t::MD_PARENT, i, i + 1);
        }
        for &(w, k) in LINES {
            if let Some(e) = self.lit(i, w) {
                return self.emit(k, i, e);
            }
        }
        if is_unicode_text(c) {
            let mut j = i;
            while j < self.n && is_unicode_text(self.c(j)) {
                j += 1;
            }
            return self.emit(t::UNICODE_TEXT, i, j);
        }
        if is_line_end(c) {
            // Not reachable: line ends are taken above; keep lexing.
            return i + 1;
        }
        self.emit(t::CHAR, i, i + 1)
    }

    fn block(&mut self, i: usize) -> usize {
        let c = self.c(i);
        if is_space(c) {
            return self.spaces(i);
        }
        let c0 = lower(c);
        if (c0 == 112 || c0 == 102 || c0 == 117)
            && lower(self.c(i + 1)) == 107
            && !is_word(self.c(i + 2))
        {
            return self.emit(t::ATTRIBUTE_KEY, i, i + 2);
        }
        if let Some(e) = self.generic(i) {
            return self.emit(t::ATTRIBUTE_WORD, i, e);
        }
        if is_attr_start(c) {
            let mut j = i + 1;
            while j < self.n && is_attr_part(self.c(j)) {
                j += 1;
            }
            return self.emit(t::ATTRIBUTE_WORD, i, j);
        }
        if c == u32::from(b'`') {
            self.stack.push(BLOCK_BQ);
            return i + 1;
        }
        if c == u32::from(b'"')
            && let Some(e) = self.quoted(i)
        {
            return self.emit(t::ATTRIBUTE_COMMENT, i, e);
        }
        if c == u32::from(b'}') {
            self.stack.pop();
            return self.emit(t::BLOCK_STOP, i, i + 1);
        }
        self.emit(t::CHAR, i, i + 1)
    }

    fn style(&mut self, i: usize) -> usize {
        let c = self.c(i);
        if c == LF {
            self.stack.pop();
            let mut j = i + 1;
            while self.c(j) == LF {
                j += 1;
            }
            return self.emit(kind::NEWLINE, i, j);
        }
        if is_space(c) {
            return self.spaces(i);
        }
        if c == u32::from(b':') {
            return self.emit(t::COLON, i, i + 1);
        }
        if c == u32::from(b',') {
            return self.emit(t::COMMA, i, i + 1);
        }
        if c == u32::from(b'#') {
            return self.emit(t::BRKT, i, i + 1);
        }
        if is_style_text(c) {
            let mut j = i + 1;
            while j < self.n && is_style_text(self.c(j)) {
                j += 1;
            }
            return self.emit(t::STYLE_TEXT, i, j);
        }
        if c == u32::from(b';') {
            return self.emit(t::SEMI, i, i + 1);
        }
        let e = code_point_end(self.text, i);
        self.emit(kind::ERROR, i, e)
    }

    fn spaces(&self, i: usize) -> usize {
        let mut j = i;
        while j < self.n && is_space(self.c(j)) {
            j += 1;
        }
        j
    }

    /// `"[^"%\r\n\v\b\\]+"` at `i`.
    fn entity_name(&self, i: usize) -> Option<usize> {
        let mut j = i + 1;
        while j < self.n {
            let c = self.c(j);
            if matches!(c, 34 | 37 | 13 | 10 | 0x0b | 0x08 | 92) {
                break;
            }
            j += 1;
        }
        (j > i + 1 && self.c(j) == 34).then_some(j + 1)
    }

    /// `"[^"]*"` at `i`.
    fn quoted(&mut self, i: usize) -> Option<usize> {
        let q = (i + 1) as i64;
        if !(self.quote_from <= q && q <= self.quote_at) {
            self.quote_from = q;
            self.quote_at = self.index_of(b'"', i + 1) as i64;
        }
        ((self.quote_at as usize) < self.n).then(|| self.quote_at as usize + 1)
    }

    /// `[0-9]+\.[0-9]+` at `i`.
    fn decimal(&self, i: usize) -> Option<usize> {
        let mut j = i;
        while is_digit(self.c(j)) {
            j += 1;
        }
        if j == i || self.c(j) != u32::from(b'.') || !is_digit(self.c(j + 1)) {
            return None;
        }
        j += 1;
        while is_digit(self.c(j)) {
            j += 1;
        }
        Some(j)
    }

    /// After the `1` at `i`: `\s+[A-Za-z_"']` or `\s+[0-9]`.
    fn one_before_word(&self, i: usize) -> bool {
        let j = self.spaces(i + 1);
        if j == i + 1 {
            return false;
        }
        let c = self.c(j);
        is_word(c) || c == 34 || c == 39
    }

    /// After the `1` at `i`: `--`, `..`, `.-` or `-.`.
    fn one_before_link(&self, i: usize) -> bool {
        let a = self.c(i + 1);
        let b = self.c(i + 2);
        (a == 45 || a == 46) && (b == 45 || b == 46)
    }

    /// `[\.\-\|]` at `i`.
    fn before_link(&self, i: usize) -> bool {
        matches!(self.c(i), 46 | 45 | 124)
    }

    /// `.*direction\s+XX[^\n]*` at `i`: its end.
    fn direction(&mut self, i: usize, d: usize) -> Option<usize> {
        if !(self.dir_valid && self.dir_from <= i && i < self.dir_line_end) {
            self.directions(i);
        }
        (self.dir_last[d] >= i as i64).then_some(self.dir_end[d])
    }

    fn directions(&mut self, i: usize) {
        let mut le = i;
        while le < self.n && !is_line_end(self.c(le)) {
            le += 1;
        }
        self.dir_valid = true;
        self.dir_from = i;
        self.dir_line_end = le;
        self.dir_last = [-1; 4];
        let mut k = i;
        while k + 9 <= le {
            if lower(self.c(k)) != 100 || self.prefix_ci(k, b"direction").is_none() {
                k += 1;
                continue;
            }
            let w = self.spaces(k + 9);
            if w == k + 9 {
                k += 1;
                continue;
            }
            let pair = [lower(self.c(w)), lower(self.c(w + 1))];
            if let Some(dir) = DIRECTIONS
                .iter()
                .position(|p| u32::from(p[0]) == pair[0] && u32::from(p[1]) == pair[1])
            {
                self.dir_last[dir] = k as i64;
                self.dir_end[dir] = self.index_of(b'\n', w + 2);
            }
            k += 1;
        }
    }

    fn prefix_ci(&self, i: usize, word: &[u8]) -> Option<usize> {
        for (k, &ch) in word.iter().enumerate() {
            if lower(self.c(i + k)) != u32::from(ch) {
                return None;
            }
        }
        Some(i + word.len())
    }

    /// `([^\s]*)[~].*[~]([^\s]*)` at `i`: its end.
    fn generic(&mut self, i: usize) -> Option<usize> {
        let first = self.next_tilde(i);
        if first >= self.next_space(i) {
            return None;
        }
        let last = self.last_tilde_on_line(i);
        (last > first as i64).then(|| self.next_space(last as usize + 1))
    }

    fn next_tilde(&mut self, i: usize) -> usize {
        let q = i as i64;
        if !(self.tilde_from <= q && q <= self.tilde_at) {
            self.tilde_from = q;
            self.tilde_at = self.index_of(b'~', i) as i64;
        }
        self.tilde_at as usize
    }

    fn next_space(&mut self, i: usize) -> usize {
        let q = i as i64;
        if !(self.space_from <= q && q <= self.space_at) {
            self.space_from = q;
            let mut j = i;
            while j < self.n && !is_space(self.c(j)) {
                j += 1;
            }
            self.space_at = j as i64;
        }
        self.space_at as usize
    }

    fn last_tilde_on_line(&mut self, i: usize) -> i64 {
        let q = i as i64;
        if !(self.line_from <= q && q <= self.line_at) {
            self.line_from = q;
            let mut j = i;
            while j < self.n && !is_line_end(self.c(j)) {
                j += 1;
            }
            self.line_at = j as i64;
            self.last_tilde_line = -1;
        }
        if self.last_tilde_line != self.line_at {
            self.last_tilde_line = self.line_at;
            let end = self.line_at as usize;
            self.last_tilde = if end > 0 {
                self.text[..end]
                    .iter()
                    .rposition(|&x| x == u16::from(b'~'))
                    .map_or(-1, |p| p as i64)
            } else {
                -1
            };
        }
        if self.last_tilde >= q {
            self.last_tilde
        } else {
            -1
        }
    }
}
