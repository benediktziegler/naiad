// Ported from @mermaid-js/diagram-c4 13.0.0-alpha.4, `src/beta/tokens.ts` and
// `src/beta/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The c4-beta lexer: one pass over the body, with no start conditions. `title`, `accTitle:`
//! and `accDescr:` take the rest of the line up to a `%%` as one token, and `accDescr { … }`
//! runs to its `}`. A word is an id unless it is a keyword. Directives core found are trivia
//! tokens of their own. Text no rule matches is an error token of one character, or, for an
//! unclosed string or `accDescr {`, of the rest of the line. Offsets are UTF-16.

use naiad_core::parser_kit::{
    FIRST_DIAGRAM_KIND, KindSet, TokenStream, TokenWriter, code_point_end, cu, is_digit,
    is_line_end, is_space, is_word, kind, starts_with,
};

const F: u16 = FIRST_DIAGRAM_KIND;
/// `c4-beta`.
pub const HEADER: u16 = F;
pub const CONTEXT: u16 = F + 1;
pub const CONTAINER: u16 = F + 2;
pub const COMPONENT: u16 = F + 3;
pub const DYNAMIC: u16 = F + 4;
pub const DEPLOYMENT: u16 = F + 5;
pub const PERSON: u16 = F + 6;
pub const SOFTWARE_SYSTEM: u16 = F + 7;
pub const GROUP: u16 = F + 8;
pub const DEPLOYMENT_NODE: u16 = F + 9;
pub const INFRASTRUCTURE_NODE: u16 = F + 10;
pub const INSTANCES: u16 = F + 11;
pub const ON: u16 = F + 12;
pub const OFF: u16 = F + 13;
pub const TB: u16 = F + 14;
pub const BT: u16 = F + 15;
pub const LR: u16 = F + 16;
pub const RL: u16 = F + 17;
pub const DIRECTION: u16 = F + 18;
pub const LEGEND: u16 = F + 19;
pub const STYLE: u16 = F + 20;
/// `title` and the rest of the line, up to a `%%`.
pub const TITLE: u16 = F + 21;
/// `accTitle:` and the rest of the line, up to a `%%`.
pub const ACC_TITLE: u16 = F + 22;
/// `accDescr:` and the rest of the line, or `accDescr { … }`.
pub const ACC_DESCR: u16 = F + 23;
pub const ARROW_RIGHT: u16 = F + 24;
pub const ARROW_LEFT: u16 = F + 25;
pub const ARROW_BOTH: u16 = F + 26;
pub const ARROW_UNDIRECTED: u16 = F + 27;
/// `:::name`, the colons included.
pub const TAG: u16 = F + 28;
pub const COLON: u16 = F + 29;
pub const COMMA: u16 = F + 30;
pub const LBRACE: u16 = F + 31;
pub const RBRACE: u16 = F + 32;
/// The digits of `2:` at the start of a line.
pub const STEP: u16 = F + 33;
/// `#` and 3, 4, 6 or 8 hex digits.
pub const HEX: u16 = F + 34;
/// `"…"` or `'…'`, the quotes included.
pub const STRING: u16 = F + 35;
pub const ID: u16 = F + 36;
/// `rgb(…)`, `rgba(…)`, `hsl(…)` or `hsla(…)`, on one line, with no `(` inside.
pub const COLOR_FUNCTION: u16 = F + 37;

/// Trivia: comments and the directives core found.
pub const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE]);

/// The words the lexer reads as keyword tokens.
fn keyword(word: &[u16]) -> Option<u16> {
    const WORDS: [(&str, u16); 21] = [
        ("c4-beta", HEADER),
        ("context", CONTEXT),
        ("container", CONTAINER),
        ("component", COMPONENT),
        ("dynamic", DYNAMIC),
        ("deployment", DEPLOYMENT),
        ("person", PERSON),
        ("softwareSystem", SOFTWARE_SYSTEM),
        ("group", GROUP),
        ("deploymentNode", DEPLOYMENT_NODE),
        ("infrastructureNode", INFRASTRUCTURE_NODE),
        ("instances", INSTANCES),
        ("on", ON),
        ("off", OFF),
        ("TB", TB),
        ("BT", BT),
        ("LR", LR),
        ("RL", RL),
        ("direction", DIRECTION),
        ("legend", LEGEND),
        ("style", STYLE),
    ];
    WORDS
        .iter()
        .find(|(w, _)| w.len() == word.len() && starts_with(word, 0, w))
        .map(|&(_, k)| k)
}

/// Kinds that read as an id wherever an id goes: the words that open no statement.
pub const ID_KINDS: KindSet = KindSet::of(&[
    ID,
    HEADER,
    CONTEXT,
    CONTAINER,
    COMPONENT,
    DYNAMIC,
    DEPLOYMENT,
    PERSON,
    SOFTWARE_SYSTEM,
    GROUP,
    DEPLOYMENT_NODE,
    INFRASTRUCTURE_NODE,
    INSTANCES,
    ON,
    OFF,
    TB,
    BT,
    LR,
    RL,
]);
/// The kinds that open an element.
pub const ELEMENT_KINDS: KindSet = KindSet::of(&[
    PERSON,
    SOFTWARE_SYSTEM,
    CONTAINER,
    COMPONENT,
    GROUP,
    DEPLOYMENT_NODE,
    INFRASTRUCTURE_NODE,
]);
/// The kinds a diagram may name after `c4-beta`.
pub const DIAGRAM_KINDS: KindSet =
    KindSet::of(&[CONTEXT, CONTAINER, COMPONENT, DYNAMIC, DEPLOYMENT]);

const LF: u32 = 10;
const CR: u32 = 13;
const DQUOTE: u32 = b'"' as u32;
const APOSTROPHE: u32 = b'\'' as u32;
const BACKSLASH: u32 = b'\\' as u32;
const COLON_C: u32 = b':' as u32;
const HASH: u32 = b'#' as u32;
const DASH: u32 = b'-' as u32;
const LT: u32 = b'<' as u32;
const GT: u32 = b'>' as u32;
const PERCENT: u32 = b'%' as u32;
const COMMA_C: u32 = b',' as u32;
const LBRACE_C: u32 = b'{' as u32;
const RBRACE_C: u32 = b'}' as u32;
const LPAREN: u32 = b'(' as u32;
const RPAREN: u32 = b')' as u32;

/// A tab or a space.
fn is_blank(c: u32) -> bool {
    c == 9 || c == 32
}

fn is_hex(c: u32) -> bool {
    is_digit(c) || (65..=70).contains(&c) || (97..=102).contains(&c)
}

/// Lex the body `src[from..]`; `directives` are the ranges core found (UTF-16).
pub fn lex(src: &[u16], from: usize, directives: &[(usize, usize)]) -> TokenStream {
    let mut l = Lexer {
        src,
        directives,
        w: TokenWriter::new((src.len() >> 2).max(16)),
        p: from,
        line_start: true,
        next_directive: 0,
        no_brace_from: usize::MAX,
        leading: true,
    };
    l.run();
    l.w.finish(src.len())
}

struct Lexer<'a> {
    src: &'a [u16],
    directives: &'a [(usize, usize)],
    w: TokenWriter,
    p: usize,
    /// Only blanks, comments or directives since the last line break: where a step may start.
    line_start: bool,
    next_directive: usize,
    /// From this offset on there is no `}`: an unclosed `accDescr {` need not look again.
    no_brace_from: usize,
    /// Before the first token any `\s` but a line break is a blank.
    leading: bool,
}

impl Lexer<'_> {
    fn c(&self, i: usize) -> u32 {
        cu(self.src, i)
    }

    fn run(&mut self) {
        while self.p < self.src.len() {
            let c = self.c(self.p);
            if self.blank(c) {
                self.p += 1;
            } else if self.directive() {
                continue;
            } else if c == LF || c == CR {
                self.newline(c);
            } else {
                self.token(c);
            }
        }
    }

    fn blank(&self, c: u32) -> bool {
        is_blank(c) || (self.leading && is_space(c) && c != LF && c != CR)
    }

    fn emit(&mut self, kind: u16, end: usize) {
        self.w.push(kind, self.p, end);
        self.p = end;
        self.line_start = false;
        self.leading = false;
    }

    fn directive(&mut self) -> bool {
        while self
            .directives
            .get(self.next_directive)
            .is_some_and(|d| d.0 < self.p)
        {
            self.next_directive += 1;
        }
        let Some(&(start, end)) = self.directives.get(self.next_directive) else {
            return false;
        };
        if start != self.p {
            return false;
        }
        self.w.push(kind::DIRECTIVE, start, end);
        self.p = end;
        self.next_directive += 1;
        true
    }

    fn newline(&mut self, c: u32) {
        let crlf = c == CR && self.c(self.p + 1) == LF;
        let n = if crlf { 2 } else { 1 };
        self.w.push(kind::NEWLINE, self.p, self.p + n);
        self.p += n;
        self.line_start = true;
    }

    fn token(&mut self, c: u32) {
        match c {
            DQUOTE | APOSTROPHE => self.string(c),
            COLON_C => self.colon(),
            HASH => self.hex(),
            DASH | LT => self.arrow(),
            PERCENT => self.percent(),
            COMMA_C => self.emit(COMMA, self.p + 1),
            LBRACE_C => self.emit(LBRACE, self.p + 1),
            RBRACE_C => self.emit(RBRACE, self.p + 1),
            _ if is_word(c) => self.word(),
            _ => self.emit(kind::ERROR, code_point_end(self.src, self.p)),
        }
    }

    fn percent(&mut self) {
        if self.c(self.p + 1) == PERCENT {
            let end = self.line_end(self.p);
            self.w.push(kind::COMMENT, self.p, end);
            self.p = end;
        } else {
            self.emit(kind::ERROR, self.p + 1);
        }
    }

    fn colon(&mut self) {
        let tag = self.tag_at();
        if tag > 0 {
            self.emit(TAG, tag);
        } else {
            self.emit(COLON, self.p + 1);
        }
    }

    fn line_end(&self, at: usize) -> usize {
        let mut i = at;
        while i < self.src.len() {
            let c = self.c(i);
            if c == LF || c == CR {
                break;
            }
            i += 1;
        }
        i
    }

    fn text_end(&self, at: usize) -> usize {
        let mut i = at;
        while i < self.src.len() {
            let c = self.c(i);
            if c == LF || c == CR || (c == PERCENT && self.c(i + 1) == PERCENT) {
                break;
            }
            i += 1;
        }
        i
    }

    fn string(&mut self, quote: u32) {
        let mut i = self.p + 1;
        while i < self.src.len() {
            let c = self.c(i);
            if c == quote || c == LF || c == CR {
                break;
            }
            if c == BACKSLASH && is_line_end(self.c(i + 1)) {
                break;
            }
            if c == BACKSLASH {
                i += 1;
            }
            i += 1;
        }
        if self.c(i) == quote {
            self.emit(STRING, i + 1);
        } else {
            // A `\` that ends the text leaves `i` one past its end, as upstream's does.
            self.emit(kind::ERROR, i);
        }
    }

    fn tag_at(&self) -> usize {
        let p = self.p;
        if self.c(p + 1) != COLON_C || self.c(p + 2) != COLON_C {
            return 0;
        }
        if is_word(self.c(p + 3)) {
            self.word_end(p + 3)
        } else {
            0
        }
    }

    fn hex(&mut self) {
        let p = self.p;
        let mut i = p + 1;
        while is_hex(self.c(i)) {
            i += 1;
        }
        let ok = matches!(i - p - 1, 3 | 4 | 6 | 8) && !is_word(self.c(i));
        if ok {
            self.emit(HEX, i);
        } else {
            self.emit(kind::ERROR, p + 1);
        }
    }

    fn color_function_end(&self, name_end: usize) -> usize {
        if self.c(name_end) != LPAREN {
            return 0;
        }
        let mut i = name_end + 1;
        while i < self.src.len() {
            let c = self.c(i);
            if c == RPAREN {
                return i + 1;
            }
            if c == LPAREN || c == LF || c == CR {
                return 0;
            }
            if c == PERCENT && self.c(i + 1) == PERCENT {
                return 0;
            }
            i += 1;
        }
        0
    }

    fn arrow(&mut self) {
        let p = self.p;
        let s = self.src;
        let after = self.c(p + 3);
        let hit = if starts_with(s, p, "---") && after != DASH && after != GT {
            Some((3, ARROW_UNDIRECTED))
        } else if starts_with(s, p, "<-->") {
            Some((4, ARROW_BOTH))
        } else if starts_with(s, p, "-->") {
            Some((3, ARROW_RIGHT))
        } else if starts_with(s, p, "<--") {
            Some((3, ARROW_LEFT))
        } else {
            None
        };
        match hit {
            Some((n, k)) => self.emit(k, p + n),
            None => self.emit(kind::ERROR, p + 1),
        }
    }

    /// The end of an id's words: letters, digits and `_` joined by single `-`.
    fn word_end(&self, at: usize) -> usize {
        let mut i = at;
        loop {
            while is_word(self.c(i)) {
                i += 1;
            }
            if self.c(i) == DASH && is_word(self.c(i + 1)) {
                i += 1;
            } else {
                return i;
            }
        }
    }

    fn word(&mut self) {
        let p = self.p;
        if self.line_start && is_digit(self.c(p)) && self.step() {
            return;
        }
        let end = self.word_end(p);
        let text = &self.src[p..end];
        let is = |w: &str| text.len() == w.len() && starts_with(text, 0, w);
        let call = if is("rgb") || is("rgba") || is("hsl") || is("hsla") {
            self.color_function_end(end)
        } else {
            0
        };
        if call > 0 {
            self.emit(COLOR_FUNCTION, call);
        } else if is("title") {
            let e = self.text_end(end);
            self.emit(TITLE, e);
        } else if is("accTitle") {
            self.acc_title(end);
        } else if is("accDescr") {
            self.acc_descr(end);
        } else {
            let k = keyword(text).unwrap_or(ID);
            self.emit(k, end);
        }
    }

    fn step(&mut self) -> bool {
        let p = self.p;
        let mut i = p;
        while is_digit(self.c(i)) {
            i += 1;
        }
        let mut j = i;
        while is_blank(self.c(j)) {
            j += 1;
        }
        if self.c(j) != COLON_C {
            return false;
        }
        self.emit(STEP, i);
        true
    }

    fn blanks_end(&self, at: usize, space: fn(u32) -> bool) -> usize {
        let mut i = at;
        while i < self.src.len() && space(self.c(i)) {
            i += 1;
        }
        i
    }

    fn acc_title(&mut self, word_end: usize) {
        let colon = self.blanks_end(word_end, is_blank);
        if self.c(colon) == COLON_C {
            let e = self.text_end(colon + 1);
            self.emit(ACC_TITLE, e);
        } else {
            self.emit(kind::ERROR, word_end);
        }
    }

    fn acc_descr(&mut self, word_end: usize) {
        let colon = self.blanks_end(word_end, is_blank);
        if self.c(colon) == COLON_C {
            let e = self.text_end(colon + 1);
            self.emit(ACC_DESCR, e);
            return;
        }
        let brace = self.blanks_end(word_end, is_space);
        if self.c(brace) != LBRACE_C {
            self.emit(kind::ERROR, word_end);
            return;
        }
        let close = if brace >= self.no_brace_from {
            None
        } else {
            self.src[brace..]
                .iter()
                .position(|&c| u32::from(c) == RBRACE_C)
                .map(|k| brace + k)
        };
        match close {
            Some(c) => self.emit(ACC_DESCR, c + 1),
            None => {
                self.no_brace_from = self.no_brace_from.min(brace);
                let e = self.line_end(brace);
                self.emit(kind::ERROR, e);
            }
        }
    }
}
