// Ported from mermaid 12.3.0, `src/diagrams/sankey/parser/sankey.jison` (its lexer, as jison
// generates it: rules tried in order, the first match wins, case-insensitive).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The sankey lexer: RFC 4180 CSV after a `sankey-beta` line, one token at a time, as the
//! parser asks for them.

use naiad_core::v12::jison::EOF;

/// Token numbers (the grammar's symbols).
pub mod sym {
    /// `sankey-beta`, `sankey`.
    pub const SANKEY: u16 = 4;
    /// A line break.
    pub const NEWLINE: u16 = 5;
    /// The end of the text (before jison's own end of input).
    pub const EOF_TOKEN: u16 = 10;
    /// `,`.
    pub const COMMA: u16 = 12;
    /// `"`.
    pub const DQUOTE: u16 = 18;
    /// A quoted field's content.
    pub const ESCAPED_TEXT: u16 = 19;
    /// An unquoted field.
    pub const NON_ESCAPED_TEXT: u16 = 20;
}

/// A token: its text and its byte span in the lexed text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// The matched text.
    pub text: String,
    /// Start.
    pub start: usize,
    /// End.
    pub end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Initial,
    Csv,
    Escaped,
}

/// jison's lexer over the sankey rules.
pub struct Lexer<'a> {
    text: &'a str,
    at: usize,
    states: Vec<State>,
    done: bool,
}

/// `[\x20-\x21\x23-\x2B\x2D-\x7E]`: printable ASCII but `"` and `,`.
fn text_char(b: u8) -> bool {
    matches!(b, 0x20..=0x21 | 0x23..=0x2b | 0x2d..=0x7e)
}

fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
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

    /// `keyword\b`, case-insensitive, at the current position.
    fn keyword(&self, keyword: &str) -> bool {
        let b = &self.text.as_bytes()[self.at..];
        b.len() >= keyword.len()
            && b[..keyword.len()].eq_ignore_ascii_case(keyword.as_bytes())
            && !b.get(keyword.len()).is_some_and(|&c| word(c))
    }

    /// The next token: its symbol and text. Never fails: every state has a rule that matches
    /// the empty text (and jison hands out its empty token without moving on).
    pub fn next_token(&mut self) -> (Option<u16>, Token) {
        let start = self.at;
        let token = |s: &Self, end: usize| Token {
            text: s.text[start..end].to_owned(),
            start,
            end,
        };
        if self.done {
            return (Some(EOF), token(self, start));
        }
        let rest = &self.text.as_bytes()[start..];
        if rest.is_empty() {
            self.done = true;
        }
        let state = *self.states.last().expect("never empty");
        let (symbol, len) = match state {
            State::Initial | State::Csv => {
                if state == State::Initial && self.keyword("sankey-beta") {
                    self.states.push(State::Csv);
                    (sym::SANKEY, 11)
                } else if state == State::Initial && self.keyword("sankey") {
                    self.states.push(State::Csv);
                    (sym::SANKEY, 6)
                } else if rest.is_empty() {
                    (sym::EOF_TOKEN, 0)
                } else if rest.starts_with(b"\r\n") {
                    (sym::NEWLINE, 2)
                } else if rest[0] == b'\n' {
                    (sym::NEWLINE, 1)
                } else if rest[0] == b',' {
                    (sym::COMMA, 1)
                } else if rest[0] == b'"' {
                    self.states.push(State::Escaped);
                    (sym::DQUOTE, 1)
                } else {
                    // Matches the empty text too, so the rules after it never run here.
                    let n = rest.iter().take_while(|&&b| text_char(b)).count();
                    (sym::NON_ESCAPED_TEXT, n)
                }
            }
            State::Escaped => {
                if rest.first() == Some(&b'"') && rest.get(1) != Some(&b'"') {
                    // jison's `popState` takes no argument; this one pops `escaped_text`.
                    self.states.pop();
                    (sym::DQUOTE, 1)
                } else {
                    let mut n = 0;
                    loop {
                        match rest.get(n) {
                            Some(&b) if text_char(b) || matches!(b, b',' | b'\r' | b'\n') => {
                                n += 1;
                            }
                            Some(b'"') if rest.get(n + 1) == Some(&b'"') => n += 2,
                            _ => break,
                        }
                    }
                    (sym::ESCAPED_TEXT, n)
                }
            }
        };
        self.at = start + len;
        (Some(symbol), token(self, start + len))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbols(text: &str) -> Vec<u16> {
        let mut l = Lexer::new(text);
        let mut out = Vec::new();
        for _ in 0..40 {
            let (s, _) = l.next_token();
            let s = s.unwrap();
            out.push(s);
            if s == EOF {
                break;
            }
        }
        out
    }

    #[test]
    fn lexes_as_jison_does() {
        use sym::*;
        assert_eq!(
            symbols("Sankey-Beta\na,\"b \"\"c\"\"\",1\n"),
            [
                SANKEY,
                NEWLINE,
                NON_ESCAPED_TEXT,
                COMMA,
                DQUOTE,
                ESCAPED_TEXT,
                DQUOTE,
                COMMA,
                NON_ESCAPED_TEXT,
                NEWLINE,
                EOF_TOKEN,
                EOF
            ]
        );
        // `sankey-betas` starts with `sankey` and a word boundary; a non-ASCII character is
        // an empty field.
        assert_eq!(symbols("sankey-betas")[..2], [SANKEY, NON_ESCAPED_TEXT]);
        assert_eq!(
            symbols("sankey\né")[2..4],
            [NON_ESCAPED_TEXT, NON_ESCAPED_TEXT]
        );
    }
}
