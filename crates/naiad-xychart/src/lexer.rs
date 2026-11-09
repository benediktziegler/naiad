// Ported from mermaid 12.3.0, `src/diagrams/xychart/parser/xychart.jison` (its lexer, as
// jison generates it: rules tried in order, the first match wins, all case-insensitive).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The XY chart lexer: jison's start conditions and rules, one token at a time, as the parser
//! asks for them.

use naiad_core::preprocess::is_space;
use naiad_core::v12::jison::EOF;

/// Token numbers (the grammar's symbols).
pub mod sym {
    /// `xychart`, `xychart-beta`.
    pub const XYCHART: u16 = 5;
    /// `vertical`, `horizontal`.
    pub const CHART_ORIENTATION: u16 = 8;
    /// `title`.
    pub const TITLE: u16 = 10;
    /// `x-axis`.
    pub const X_AXIS: u16 = 12;
    /// `y-axis`.
    pub const Y_AXIS: u16 = 14;
    /// `line`.
    pub const LINE: u16 = 16;
    /// `bar`.
    pub const BAR: u16 = 18;
    /// `accTitle:`.
    pub const ACC_TITLE: u16 = 19;
    /// The accessible title.
    pub const ACC_TITLE_VALUE: u16 = 20;
    /// `accDescr:`.
    pub const ACC_DESCR: u16 = 21;
    /// The one-line accessible description.
    pub const ACC_DESCR_VALUE: u16 = 22;
    /// The `accDescr { … }` description.
    pub const ACC_DESCR_MULTILINE_VALUE: u16 = 23;
    /// `[`.
    pub const SQUARE_BRACES_START: u16 = 24;
    /// `]`.
    pub const SQUARE_BRACES_END: u16 = 26;
    /// `,`.
    pub const COMMA: u16 = 28;
    /// A number in data or an axis range.
    pub const NUMBER_WITH_DECIMAL: u16 = 29;
    /// A quoted string's content.
    pub const STR: u16 = 30;
    /// `-->`.
    pub const ARROW_DELIMITER: u16 = 33;
    /// A line break.
    pub const NEWLINE: u16 = 36;
    /// `;`.
    pub const SEMI: u16 = 37;
    /// The end of the text (before jison's own end of input).
    pub const EOF_TOKEN: u16 = 38;
    /// `&`.
    pub const AMP: u16 = 42;
    /// Digits.
    pub const NUM: u16 = 43;
    /// Letters.
    pub const ALPHA: u16 = 44;
    /// `+`.
    pub const PLUS: u16 = 45;
    /// `=`.
    pub const EQUALS: u16 = 46;
    /// `*`.
    pub const MULT: u16 = 47;
    /// `.`.
    pub const DOT: u16 = 48;
    /// `#`.
    pub const BRKT: u16 = 49;
    /// `-`.
    pub const MINUS: u16 = 50;
    /// `_`.
    pub const UNDERSCORE: u16 = 51;
}

/// A lexed token: the text it matched (jison's `yytext`) and where.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    /// What the rule matched.
    pub text: String,
    /// Its start in the lexed text.
    pub start: usize,
    /// Its end in the lexed text.
    pub end: usize,
}

/// No rule matches at this offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexError {
    /// The offset in the lexed text.
    pub at: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cond {
    Initial,
    AxisData,
    AxisBandData,
    Data,
    DataInner,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
    Str,
}

impl Cond {
    /// The rules of the condition, in order (jison's `conditions`).
    fn rules(self) -> &'static [u8] {
        match self {
            Cond::Initial => &[
                0, 1, 4, 5, 6, 7, 9, 11, 14, 15, 16, 17, 18, 21, 22, 26, 27, 30, 31, 32, 33, 34,
                35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46,
            ],
            Cond::AxisData => &[
                0, 1, 2, 4, 5, 6, 7, 9, 11, 14, 15, 16, 17, 18, 19, 20, 21, 22, 24, 26, 27, 30, 31,
                32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46,
            ],
            Cond::AxisBandData => &[
                0, 1, 4, 5, 6, 7, 9, 11, 14, 15, 16, 17, 18, 21, 22, 25, 26, 27, 30, 31, 32, 33,
                34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46,
            ],
            Cond::Data => &[
                0, 1, 3, 4, 5, 6, 7, 9, 11, 14, 15, 16, 17, 18, 21, 22, 23, 26, 27, 30, 31, 32, 33,
                34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46,
            ],
            Cond::DataInner => &[
                0, 1, 4, 5, 6, 7, 9, 11, 14, 15, 16, 17, 18, 21, 22, 24, 25, 26, 27, 30, 31, 32,
                33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46,
            ],
            Cond::AccTitle => &[8],
            Cond::AccDescr => &[10],
            Cond::AccDescrMultiline => &[12, 13],
            Cond::Str => &[28, 29],
        }
    }
}

/// Rule 26 as jison wrote it: a broken markdown-string rule whose regex is one long literal.
const MD_RULE: &str = "`)                                    { this.pushState(md_string); }\n<md_string>(?:(?!`\").)+                  { return MD_STR; }\n<md_string>(?:`";

/// What a rule does after it matches.
enum Effect {
    Skip,
    Token(Option<u16>),
}

/// jison's lexer over `text`.
pub struct Lexer<'a> {
    text: &'a str,
    pos: usize,
    stack: Vec<Cond>,
    done: bool,
}

fn word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

impl<'a> Lexer<'a> {
    /// A lexer at the start of `text`.
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            pos: 0,
            stack: vec![Cond::Initial],
            done: false,
        }
    }

    fn rest(&self) -> &'a str {
        &self.text[self.pos..]
    }

    /// `kw` (ASCII, case-insensitive) at the start of the rest, followed by a word boundary.
    fn keyword(&self, kw: &str) -> Option<usize> {
        let r = self.rest().as_bytes();
        if r.len() < kw.len() || !r[..kw.len()].eq_ignore_ascii_case(kw.as_bytes()) {
            return None;
        }
        let last = word(kw.as_bytes()[kw.len() - 1]);
        let next = r.get(kw.len()).is_some_and(|&c| word(c));
        (last != next).then_some(kw.len())
    }

    fn literal(&self, s: &str) -> Option<usize> {
        let r = self.rest().as_bytes();
        (r.len() >= s.len() && r[..s.len()].eq_ignore_ascii_case(s.as_bytes())).then_some(s.len())
    }

    /// `\s*` from `i` (bytes into the rest).
    fn spaces(&self, mut i: usize) -> usize {
        let r = self.rest();
        while let Some(c) = r[i..].chars().next() {
            if !is_space(c) {
                break;
            }
            i += c.len_utf8();
        }
        i
    }

    /// `<kw>\s*<punct>\s*`.
    fn label(&self, kw: &str, punct: u8) -> Option<usize> {
        let n = self.literal(kw)?;
        let i = self.spaces(n);
        (self.rest().as_bytes().get(i) == Some(&punct)).then(|| self.spaces(i + 1))
    }

    fn until(&self, stop: impl Fn(u8) -> bool) -> usize {
        self.rest()
            .bytes()
            .position(stop)
            .unwrap_or(self.rest().len())
    }

    /// The length rule `rule` matches at the current position, if it does.
    fn try_rule(&self, rule: u8) -> Option<usize> {
        let r = self.rest();
        let b = r.as_bytes();
        let first = b.first().copied();
        match rule {
            // `%%(?!\{)[^\n]*`
            0 => {
                (r.starts_with("%%") && b.get(2) != Some(&b'{')).then(|| self.until(|c| c == b'\n'))
            }
            // `[^\}]%%[^\n]*`
            1 => {
                let c = r.chars().next()?;
                let n = c.len_utf8();
                (c != '}' && r[n..].starts_with("%%")).then(|| {
                    n + r[n..]
                        .bytes()
                        .position(|c| c == b'\n')
                        .unwrap_or(r.len() - n)
                })
            }
            // `(\r?\n)`
            2 | 3 => {
                if r.starts_with("\r\n") {
                    Some(2)
                } else {
                    (first == Some(b'\n')).then_some(1)
                }
            }
            // `[\n\r]+`
            4 => {
                let n = b.iter().take_while(|&&c| c == b'\n' || c == b'\r').count();
                (n > 0).then_some(n)
            }
            // `%%[^\n]*`
            5 => r.starts_with("%%").then(|| self.until(|c| c == b'\n')),
            6 => self.keyword("title"),
            7 => self.label("accTitle", b':'),
            // `(?!\n||)*[^\n]*`: the lookahead never matches, so this is `[^\n]*`.
            8 | 10 => Some(self.until(|c| c == b'\n')),
            9 => self.label("accDescr", b':'),
            11 => self.label("accDescr", b'{'),
            12 => (first == Some(b'}')).then_some(1),
            13 => Some(self.until(|c| c == b'}')),
            14 => self.keyword("xychart-beta"),
            15 => self.keyword("xychart"),
            16 => self
                .literal("vertical")
                .or_else(|| self.literal("horizontal")),
            17 => self.keyword("x-axis"),
            18 => self.keyword("y-axis"),
            19 | 23 | 30 => (first == Some(b'[')).then_some(1),
            20 => self.literal("-->"),
            21 => self.keyword("line"),
            22 => self.keyword("bar"),
            // `[+-]?(?:\d+(?:\.\d+)?|\.\d+)`
            24 => {
                let mut i = usize::from(matches!(first, Some(b'+' | b'-')));
                let digits =
                    |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
                let d = digits(i);
                if d > 0 {
                    i += d;
                    if b.get(i) == Some(&b'.') {
                        let f = digits(i + 1);
                        if f > 0 {
                            i += 1 + f;
                        }
                    }
                    Some(i)
                } else if b.get(i) == Some(&b'.') {
                    let f = digits(i + 1);
                    (f > 0).then_some(i + 1 + f)
                } else {
                    None
                }
            }
            25 | 31 => (first == Some(b']')).then_some(1),
            26 => self.literal(MD_RULE),
            27 | 28 => (first == Some(b'"')).then_some(1),
            29 => Some(self.until(|c| c == b'"')),
            32 => {
                let n = b.iter().take_while(|c| c.is_ascii_alphabetic()).count();
                (n > 0).then_some(n)
            }
            33 => (first == Some(b':')).then_some(1),
            34 => (first == Some(b'+')).then_some(1),
            35 => (first == Some(b',')).then_some(1),
            36 => (first == Some(b'=')).then_some(1),
            37 => (first == Some(b'*')).then_some(1),
            38 => (first == Some(b'#')).then_some(1),
            39 => (first == Some(b'_')).then_some(1),
            40 => (first == Some(b'.')).then_some(1),
            41 => (first == Some(b'&')).then_some(1),
            42 => (first == Some(b'-')).then_some(1),
            43 => {
                let n = b.iter().take_while(|c| c.is_ascii_digit()).count();
                (n > 0).then_some(n)
            }
            44 => {
                let n = self.spaces(0);
                (n > 0).then_some(n)
            }
            45 => (first == Some(b';')).then_some(1),
            46 => r.is_empty().then_some(0),
            _ => None,
        }
    }

    fn pop(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }

    fn act(&mut self, rule: u8) -> Effect {
        use Effect::{Skip, Token as T};
        use sym::*;
        match rule {
            0 | 1 | 5 | 44 => Skip,
            2 | 3 => {
                self.pop();
                T(Some(NEWLINE))
            }
            4 => T(Some(NEWLINE)),
            6 => T(Some(TITLE)),
            7 => {
                self.stack.push(Cond::AccTitle);
                T(Some(ACC_TITLE))
            }
            8 => {
                self.pop();
                T(Some(ACC_TITLE_VALUE))
            }
            9 => {
                self.stack.push(Cond::AccDescr);
                T(Some(ACC_DESCR))
            }
            10 => {
                self.pop();
                T(Some(ACC_DESCR_VALUE))
            }
            11 => {
                self.stack.push(Cond::AccDescrMultiline);
                Skip
            }
            12 | 26 | 28 => {
                self.pop();
                Skip
            }
            13 => T(Some(ACC_DESCR_MULTILINE_VALUE)),
            14 | 15 => T(Some(XYCHART)),
            16 => T(Some(CHART_ORIENTATION)),
            17 => {
                self.stack.push(Cond::AxisData);
                T(Some(X_AXIS))
            }
            18 => {
                self.stack.push(Cond::AxisData);
                T(Some(Y_AXIS))
            }
            19 => {
                self.stack.push(Cond::AxisBandData);
                T(Some(SQUARE_BRACES_START))
            }
            20 => T(Some(ARROW_DELIMITER)),
            21 => {
                self.stack.push(Cond::Data);
                T(Some(LINE))
            }
            22 => {
                self.stack.push(Cond::Data);
                T(Some(BAR))
            }
            23 => {
                self.stack.push(Cond::DataInner);
                T(Some(SQUARE_BRACES_START))
            }
            24 => T(Some(NUMBER_WITH_DECIMAL)),
            25 => {
                self.pop();
                T(Some(SQUARE_BRACES_END))
            }
            27 => {
                self.stack.push(Cond::Str);
                Skip
            }
            29 => T(Some(STR)),
            30 => T(Some(SQUARE_BRACES_START)),
            31 => T(Some(SQUARE_BRACES_END)),
            32 => T(Some(ALPHA)),
            // `COLON` is not one of the grammar's symbols.
            33 => T(None),
            34 => T(Some(PLUS)),
            35 => T(Some(COMMA)),
            36 => T(Some(EQUALS)),
            37 => T(Some(MULT)),
            38 => T(Some(BRKT)),
            39 => T(Some(UNDERSCORE)),
            40 => T(Some(DOT)),
            41 => T(Some(AMP)),
            42 => T(Some(MINUS)),
            43 => T(Some(NUM)),
            45 => T(Some(SEMI)),
            46 => T(Some(EOF_TOKEN)),
            _ => Skip,
        }
    }

    /// The next token: its symbol (`None` for one the grammar does not know) and text.
    ///
    /// # Errors
    ///
    /// No rule matches.
    pub fn next_token(&mut self) -> Result<(Option<u16>, Token), LexError> {
        loop {
            if self.done {
                let at = self.text.len();
                return Ok((
                    Some(EOF),
                    Token {
                        text: String::new(),
                        start: at,
                        end: at,
                    },
                ));
            }
            if self.rest().is_empty() {
                self.done = true;
            }
            let cond = *self.stack.last().expect("never empty");
            let found = cond
                .rules()
                .iter()
                .find_map(|&rule| self.try_rule(rule).map(|n| (rule, n)));
            let Some((rule, n)) = found else {
                if self.rest().is_empty() {
                    continue;
                }
                return Err(LexError { at: self.pos });
            };
            let start = self.pos;
            self.pos += n;
            if let Effect::Token(symbol) = self.act(rule) {
                return Ok((
                    symbol,
                    Token {
                        text: self.text[start..self.pos].to_owned(),
                        start,
                        end: self.pos,
                    },
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sym::*;

    fn symbols(text: &str) -> Vec<Option<u16>> {
        let mut l = Lexer::new(text);
        let mut out = Vec::new();
        loop {
            let (s, _) = l.next_token().unwrap();
            out.push(s);
            if s == Some(EOF) {
                return out;
            }
        }
    }

    #[test]
    fn conditions() {
        assert_eq!(
            symbols("xychart\nbar [1, -2.5]\n"),
            [
                Some(XYCHART),
                Some(NEWLINE),
                Some(BAR),
                Some(SQUARE_BRACES_START),
                Some(NUMBER_WITH_DECIMAL),
                Some(COMMA),
                Some(NUMBER_WITH_DECIMAL),
                Some(SQUARE_BRACES_END),
                Some(NEWLINE),
                Some(EOF_TOKEN),
                Some(EOF)
            ]
        );
        // Outside data, numbers are digits and dots.
        assert_eq!(
            symbols("1.5"),
            [Some(NUM), Some(DOT), Some(NUM), Some(EOF_TOKEN), Some(EOF)]
        );
        // White space before a line break swallows it.
        assert_eq!(
            symbols("a  \nb"),
            [Some(ALPHA), Some(ALPHA), Some(EOF_TOKEN), Some(EOF)]
        );
        assert_eq!(
            symbols("a:"),
            [Some(ALPHA), None, Some(EOF_TOKEN), Some(EOF)]
        );
        assert_eq!(
            symbols("titles title"),
            [Some(ALPHA), Some(TITLE), Some(EOF_TOKEN), Some(EOF)]
        );
        assert!(Lexer::new("`").next_token().is_err());
    }
}
