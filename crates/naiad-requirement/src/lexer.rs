// Ported from mermaid 12.3.0, `src/diagrams/requirement/parser/requirementDiagram.jison` (its
// lexer, as jison generates it: the rules of the current start condition tried in order, the
// first match wins, case-insensitive).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The requirement diagram lexer, one token at a time, as the parser asks for them.

use naiad_core::preprocess::{is_space, js_trim};
use naiad_core::v12::jison::EOF;

/// Token numbers (the grammar's symbols).
#[allow(missing_docs)]
pub mod sym {
    pub const NEWLINE: u16 = 5;
    pub const RD: u16 = 6;
    pub const EOF_TOKEN: u16 = 8;
    pub const ACC_TITLE: u16 = 9;
    pub const ACC_TITLE_VALUE: u16 = 10;
    pub const ACC_DESCR: u16 = 11;
    pub const ACC_DESCR_VALUE: u16 = 12;
    pub const ACC_DESCR_MULTILINE_VALUE: u16 = 13;
    pub const DIRECTION_TB: u16 = 21;
    pub const DIRECTION_BT: u16 = 22;
    pub const DIRECTION_RL: u16 = 23;
    pub const DIRECTION_LR: u16 = 24;
    pub const STRUCT_START: u16 = 27;
    pub const STYLE_SEPARATOR: u16 = 29;
    pub const ID: u16 = 31;
    pub const COLONSEP: u16 = 32;
    pub const TEXT: u16 = 34;
    pub const RISK: u16 = 36;
    pub const VERIFYMTHD: u16 = 38;
    pub const STRUCT_STOP: u16 = 40;
    pub const ELEMENT: u16 = 54;
    pub const TYPE: u16 = 57;
    pub const DOCREF: u16 = 59;
    pub const END_ARROW_L: u16 = 61;
    pub const LINE: u16 = 63;
    pub const END_ARROW_R: u16 = 64;
    pub const CLASSDEF: u16 = 72;
    pub const CLASS: u16 = 74;
    pub const ALPHA: u16 = 75;
    pub const COMMA: u16 = 76;
    pub const STYLE: u16 = 77;
    pub const COLON: u16 = 81;
    pub const BRKT: u16 = 84;
    pub const MINUS: u16 = 86;
    pub const SEMICOLON: u16 = 88;
    pub const UNQ_STRING: u16 = 89;
    pub const QSTRING: u16 = 90;
}

/// The keywords of the initial start condition, in rule order, with their tokens: each
/// matches as `keyword\b`, ignoring ASCII case.
const KEYWORDS: &[(&str, u16)] = &[
    ("requirementDiagram", sym::RD),
    ("{", sym::STRUCT_START),
    ("}", sym::STRUCT_STOP),
    (":::", sym::STYLE_SEPARATOR),
    (":", sym::COLONSEP),
    ("id", sym::ID),
    ("text", sym::TEXT),
    ("risk", sym::RISK),
    ("verifyMethod", sym::VERIFYMTHD),
    ("requirement", 41),
    ("functionalRequirement", 42),
    ("interfaceRequirement", 43),
    ("performanceRequirement", 44),
    ("physicalRequirement", 45),
    ("designConstraint", 46),
    ("low", 47),
    ("medium", 48),
    ("high", 49),
    ("analysis", 50),
    ("demonstration", 51),
    ("inspection", 52),
    ("test", 53),
    ("element", sym::ELEMENT),
    ("contains", 65),
    ("copies", 66),
    ("derives", 67),
    ("satisfies", 68),
    ("verifies", 69),
    ("refines", 70),
    ("traces", 71),
    ("type", sym::TYPE),
    ("docref", sym::DOCREF),
];

/// A token: its text and its byte span in the lexed text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// The token's value (`yytext`, trimmed for an unquoted string).
    pub text: String,
    /// Start.
    pub start: usize,
    /// End.
    pub end: usize,
}

/// The lexer's start conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Initial,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
    Style,
    String,
}

/// A character no rule of the current start condition matches, at this byte offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexError {
    /// Where.
    pub at: usize,
}

/// jison's lexer over the requirement diagram rules.
pub struct Lexer<'a> {
    text: &'a str,
    at: usize,
    states: Vec<State>,
    done: bool,
}

fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// JavaScript's `.`: anything but a line terminator.
fn dot(c: char) -> bool {
    !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

impl<'a> Lexer<'a> {
    /// A lexer at the start of `text`.
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            at: 0,
            states: vec![State::Initial],
            done: false,
        }
    }

    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    /// `keyword\b` (or a punctuation keyword, which needs no boundary) at the current position.
    fn keyword(&self, keyword: &str) -> bool {
        let b = self.rest().as_bytes();
        let k = keyword.as_bytes();
        if b.len() < k.len() || !b[..k.len()].eq_ignore_ascii_case(k) {
            return false;
        }
        // `\b` after a word character: the next one is not one.
        !word(k[k.len() - 1]) || !b.get(k.len()).is_some_and(|&c| word(c))
    }

    /// `prefix\s*:\s*` (or with `{`): its length.
    fn acc(&self, prefix: &str, sep: char) -> Option<usize> {
        let rest = self.rest();
        let b = rest.as_bytes();
        if b.len() < prefix.len() || !b[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes()) {
            return None;
        }
        let mut i = prefix.len();
        i += spaces(&rest[i..]);
        if !rest[i..].starts_with(sep) {
            return None;
        }
        i += 1;
        Some(i + spaces(&rest[i..]))
    }

    /// `.*direction\s+<dir>[^\n]*`: the length of the match, if any. `.*` is greedy, so the
    /// last `direction` that starts before the first line terminator and is followed by white
    /// space and `<dir>` counts.
    fn direction(&self, dir: &str) -> Option<usize> {
        let rest = self.rest();
        let line = rest.find(|c: char| !dot(c)).unwrap_or(rest.len());
        let b = rest.as_bytes();
        let mut found = None;
        for (i, _) in rest[..line]
            .char_indices()
            .chain(std::iter::once((line, ' ')))
        {
            let Some(head) = b.get(i..i + 9) else {
                continue;
            };
            if !head.eq_ignore_ascii_case(b"direction") {
                continue;
            }
            let ws = spaces(&rest[i + 9..]);
            let at = i + 9 + ws;
            if ws > 0
                && b.get(at..at + 2)
                    .is_some_and(|d| d.eq_ignore_ascii_case(dir.as_bytes()))
            {
                found = Some(at + 2);
            }
        }
        let end = found?;
        Some(end + rest[end..].find('\n').unwrap_or(rest.len() - end))
    }

    /// The next token: its symbol (`None` for a token name the grammar does not know) and its
    /// text.
    ///
    /// # Errors
    ///
    /// No rule of the current start condition matches here.
    pub fn next_token(&mut self) -> Result<(Option<u16>, Token), LexError> {
        loop {
            let start = self.at;
            if self.done {
                return Ok((Some(EOF), self.token(start, start, String::new())));
            }
            if self.rest().is_empty() {
                self.done = true;
            }
            let state = *self.states.last().expect("never empty");
            let rule = match state {
                State::Initial => self.initial(),
                State::AccTitle | State::AccDescr => {
                    // `(?!\n||)*[^\n]*`: the lookahead never holds, so `[^\n]*`.
                    let n = self.rest().find('\n').unwrap_or(self.rest().len());
                    self.states.pop();
                    let s = if state == State::AccTitle {
                        sym::ACC_TITLE_VALUE
                    } else {
                        sym::ACC_DESCR_VALUE
                    };
                    Some((Some(Some(s)), n))
                }
                State::AccDescrMultiline => {
                    if self.rest().starts_with('}') {
                        self.states.pop();
                        Some((None, 1))
                    } else {
                        let n = self.rest().find('}').unwrap_or(self.rest().len());
                        Some((Some(Some(sym::ACC_DESCR_MULTILINE_VALUE)), n))
                    }
                }
                State::Style => self.style(),
                State::String => {
                    if self.rest().starts_with('"') {
                        self.states.pop();
                        Some((None, 1))
                    } else {
                        let n = self.rest().find('"').unwrap_or(self.rest().len());
                        Some((Some(Some(sym::QSTRING)), n))
                    }
                }
            };
            let Some((symbol, len)) = rule else {
                if self.rest().is_empty() {
                    return Ok((Some(EOF), self.token(start, start, String::new())));
                }
                return Err(LexError { at: start });
            };
            self.at = start + len;
            let Some(symbol) = symbol else {
                // A rule without a token: skip what it matched.
                continue;
            };
            let raw = &self.text[start..start + len];
            let text = if symbol == Some(sym::UNQ_STRING) {
                js_trim(raw).to_owned()
            } else {
                raw.to_owned()
            };
            return Ok((symbol, self.token(start, start + len, text)));
        }
    }

    fn token(&self, start: usize, end: usize, text: String) -> Token {
        Token { text, start, end }
    }

    /// The rules of the initial start condition: `Some((token, length))`, where a token of
    /// `None` skips the text and `Some(None)` is a token the grammar does not know.
    #[allow(clippy::type_complexity)]
    fn initial(&mut self) -> Option<(Option<Option<u16>>, usize)> {
        let rest = self.rest();
        let b = rest.as_bytes();
        // `title\s[^#\n;]+`: a token name the grammar does not have.
        if b.len() > 6 && b[..5].eq_ignore_ascii_case(b"title") {
            let c = rest[5..].chars().next().expect("not empty");
            if is_space(c) {
                let after = 5 + c.len_utf8();
                let n = rest[after..]
                    .find(['#', '\n', ';'])
                    .unwrap_or(rest.len() - after);
                if n > 0 {
                    return Some((Some(None), after + n));
                }
            }
        }
        if let Some(n) = self.acc("accTitle", ':') {
            self.states.push(State::AccTitle);
            return Some((Some(Some(sym::ACC_TITLE)), n));
        }
        if let Some(n) = self.acc("accDescr", ':') {
            self.states.push(State::AccDescr);
            return Some((Some(Some(sym::ACC_DESCR)), n));
        }
        if let Some(n) = self.acc("accDescr", '{') {
            self.states.push(State::AccDescrMultiline);
            return Some((None, n));
        }
        for (dir, s) in [
            ("TB", sym::DIRECTION_TB),
            ("BT", sym::DIRECTION_BT),
            ("RL", sym::DIRECTION_RL),
            ("LR", sym::DIRECTION_LR),
        ] {
            if let Some(n) = self.direction(dir) {
                return Some((Some(Some(s)), n));
            }
        }
        // `(\r?\n)+`.
        let mut n = 0;
        loop {
            if b[n..].starts_with(b"\n") {
                n += 1;
            } else if b[n..].starts_with(b"\r\n") {
                n += 2;
            } else {
                break;
            }
        }
        if n > 0 {
            return Some((Some(Some(sym::NEWLINE)), n));
        }
        let ws = spaces(rest);
        if ws > 0 {
            return Some((None, ws));
        }
        if b.first().is_some_and(|&c| c == b'#' || c == b'%') {
            return Some((None, rest.find('\n').unwrap_or(rest.len())));
        }
        if rest.is_empty() {
            return Some((Some(Some(sym::EOF_TOKEN)), 0));
        }
        for &(k, s) in KEYWORDS {
            if self.keyword(k) {
                return Some((Some(Some(s)), k.len()));
            }
        }
        if self.keyword("style") {
            self.states.push(State::Style);
            return Some((Some(Some(sym::STYLE)), 5));
        }
        if self.keyword("classDef") {
            self.states.push(State::Style);
            return Some((Some(Some(sym::CLASSDEF)), 8));
        }
        if self.keyword("class") {
            self.states.push(State::Style);
            return Some((Some(Some(sym::CLASS)), 5));
        }
        if rest.starts_with("<-") {
            return Some((Some(Some(sym::END_ARROW_L)), 2));
        }
        if rest.starts_with("->") {
            return Some((Some(Some(sym::END_ARROW_R)), 2));
        }
        if rest.starts_with('-') {
            return Some((Some(Some(sym::LINE)), 1));
        }
        if rest.starts_with('"') {
            self.states.push(State::String);
            return Some((None, 1));
        }
        // `[\w][^:,\r\n\{\<\>\-\=]*`.
        if word(b[0]) {
            let n = 1 + rest[1..]
                .find([':', ',', '\r', '\n', '{', '<', '>', '-', '='])
                .unwrap_or(rest.len() - 1);
            return Some((Some(Some(sym::UNQ_STRING)), n));
        }
        if b[0] == b',' {
            return Some((Some(Some(sym::COMMA)), 1));
        }
        None
    }

    /// The rules of the `style` start condition.
    #[allow(clippy::type_complexity)]
    fn style(&mut self) -> Option<(Option<Option<u16>>, usize)> {
        let b = self.rest().as_bytes();
        let first = *b.first()?;
        if word(first) {
            let n = b.iter().take_while(|&&c| word(c)).count();
            return Some((Some(Some(sym::ALPHA)), n));
        }
        Some(match first {
            b':' => (Some(Some(sym::COLON)), 1),
            b';' => (Some(Some(sym::SEMICOLON)), 1),
            // `%` is `PERCENT`, which the grammar does not have.
            b'%' => (Some(None), 1),
            b'-' => (Some(Some(sym::MINUS)), 1),
            b'#' => (Some(Some(sym::BRKT)), 1),
            b' ' => (None, 1),
            b'"' => {
                self.states.push(State::String);
                (None, 1)
            }
            b'\n' => {
                self.states.pop();
                (None, 1)
            }
            b',' => (Some(Some(sym::COMMA)), 1),
            _ => return None,
        })
    }
}

/// The length of the white space (`\s*`) at the start of `s`.
fn spaces(s: &str) -> usize {
    s.char_indices()
        .find(|&(_, c)| !is_space(c))
        .map_or(s.len(), |(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbols(text: &str) -> Vec<Option<u16>> {
        let mut l = Lexer::new(text);
        let mut out = Vec::new();
        for _ in 0..60 {
            let Ok((s, _)) = l.next_token() else {
                out.push(Some(u16::MAX));
                break;
            };
            out.push(s);
            if s == Some(EOF) {
                break;
            }
        }
        out
    }

    #[test]
    fn lexes_as_jison_does() {
        use sym::*;
        let s = |v: &[u16]| v.iter().map(|&x| Some(x)).collect::<Vec<_>>();
        assert_eq!(
            symbols("requirementDiagram\nrequirement test_req {\nid: 1\n}\n"),
            s(&[
                RD,
                NEWLINE,
                41,
                UNQ_STRING,
                STRUCT_START,
                NEWLINE,
                ID,
                COLONSEP,
                UNQ_STRING,
                NEWLINE,
                STRUCT_STOP,
                NEWLINE,
                EOF_TOKEN,
                EOF
            ])
        );
        // Trailing spaces swallow the line break.
        assert_eq!(
            symbols("a {  \nb")[..3],
            s(&[UNQ_STRING, STRUCT_START, UNQ_STRING])
        );
        // Any line with `direction TB` in it.
        assert_eq!(
            symbols("x direction  tb y\nz")[..2],
            s(&[DIRECTION_TB, NEWLINE])
        );
        assert_eq!(
            symbols("a - satisfies -> b")[..6],
            s(&[UNQ_STRING, LINE, 68, END_ARROW_R, UNQ_STRING, EOF_TOKEN])
        );
        assert_eq!(
            symbols("style a fill:#f9f,stroke-width:4px\nx"),
            s(&[
                STYLE, ALPHA, ALPHA, COLON, BRKT, ALPHA, COMMA, ALPHA, MINUS, ALPHA, COLON, ALPHA,
                UNQ_STRING, EOF_TOKEN, EOF
            ])
        );
        assert_eq!(symbols("\"a b\"")[..2], s(&[QSTRING, EOF_TOKEN]));
        assert_eq!(symbols("title x")[0], None);
        assert_eq!(symbols("style a.b")[2], Some(u16::MAX));
        assert_eq!(symbols("test_req")[0], Some(UNQ_STRING));
        assert_eq!(symbols("test req")[0], Some(53));
    }
}
