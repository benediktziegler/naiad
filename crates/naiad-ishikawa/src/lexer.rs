// Ported from mermaid 12.3.0, `src/diagrams/ishikawa/parser/ishikawa.jison` (its lexer, as
// jison generates it: rules tried in order, the first match wins, case-insensitive).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The ishikawa lexer, one token at a time, as the parser asks for them.

use naiad_core::preprocess::is_space;
use naiad_core::v12::jison::EOF;

/// Token numbers (the grammar's symbols).
pub mod sym {
    /// A comment, or white space ending in a line break.
    pub const SPACELINE: u16 = 6;
    /// Line breaks.
    pub const NL: u16 = 7;
    /// `ishikawa` or `ishikawa-beta`.
    pub const ISHIKAWA: u16 = 8;
    /// The end of the text (before jison's own end of input).
    pub const EOF_TOKEN: u16 = 11;
    /// The white space before a node.
    pub const SPACELIST: u16 = 13;
    /// A node's text: the rest of the line.
    pub const TEXT: u16 = 14;
}

/// A token: its text and its byte span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// The text.
    pub text: String,
    /// Start.
    pub start: usize,
    /// End.
    pub end: usize,
}

/// jison's lexer over the ishikawa rules.
pub struct Lexer<'a> {
    text: &'a str,
    at: usize,
    done: bool,
}

/// JavaScript's `.`: anything but a line terminator.
fn dot(c: char) -> bool {
    !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// The length of the longest prefix of `s` whose characters satisfy `f`.
fn run(s: &str, f: impl Fn(char) -> bool) -> usize {
    s.find(|c| !f(c)).unwrap_or(s.len())
}

/// `\s*%%.*`.
fn comment(s: &str) -> Option<usize> {
    let ws = run(s, is_space);
    s[ws..]
        .starts_with("%%")
        .then(|| ws + 2 + run(&s[ws + 2..], dot))
}

/// `[\s]+[\n]`: the longest run of white space that ends in a line break, at least two long.
fn space_line(s: &str) -> Option<usize> {
    let ws = run(s, is_space);
    s[..ws].rfind('\n').filter(|&k| k >= 1).map(|k| k + 1)
}

/// `<word>\b`, case-insensitive (ASCII only, as JavaScript's `/i` without `u`).
fn keyword(s: &str, word: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= word.len()
        && b[..word.len()].eq_ignore_ascii_case(word.as_bytes())
        && !b
            .get(word.len())
            .is_some_and(|&c| c.is_ascii_alphanumeric() || c == b'_')
}

impl<'a> Lexer<'a> {
    /// A lexer at the start of `text`.
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            at: 0,
            done: false,
        }
    }

    /// The next token: its symbol and text.
    ///
    /// # Errors
    ///
    /// The byte offset of the text no rule matches (jison's lexical error; with these rules
    /// only the end of the text after jison's end of input).
    pub fn next_token(&mut self) -> Result<(Option<u16>, Token), usize> {
        let start = self.at;
        let rest = &self.text[start..];
        if self.done {
            return Ok((Some(EOF), self.token(start, start)));
        }
        let (len, symbol) = Self::rule(rest);
        if len == 0 {
            self.done = true;
        }
        self.at = start + len;
        Ok((Some(symbol), self.token(start, start + len)))
    }

    fn token(&self, start: usize, end: usize) -> Token {
        Token {
            text: self.text[start..end].to_owned(),
            start,
            end,
        }
    }

    /// The first rule that matches at `rest`: its length and token.
    fn rule(rest: &str) -> (usize, u16) {
        use sym::*;
        if let Some(n) = comment(rest) {
            return (n, SPACELINE);
        }
        for word in ["ishikawa-beta", "ishikawa"] {
            if keyword(rest, word) {
                return (word.len(), ISHIKAWA);
            }
        }
        if let Some(n) = space_line(rest) {
            return (n, SPACELINE);
        }
        let n = run(rest, |c| c == '\n');
        if n > 0 {
            return (n, NL);
        }
        let n = run(rest, is_space);
        if n > 0 {
            return (n, SPACELIST);
        }
        let n = run(rest, |c| c != '\n');
        if n > 0 {
            return (n, TEXT);
        }
        // `$`: only the end of the text is left.
        (0, EOF_TOKEN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbols(text: &str) -> Vec<u16> {
        let mut l = Lexer::new(text);
        let mut out = Vec::new();
        for _ in 0..60 {
            let (s, _) = l.next_token().unwrap();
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
            symbols("Ishikawa-Beta\nRoot %% kept\n  A\n\n  %% c\n"),
            [
                ISHIKAWA, NL, TEXT, NL, SPACELIST, TEXT, SPACELINE, NL, EOF_TOKEN, EOF
            ]
        );
        assert_eq!(symbols("ishikawax")[0], TEXT);
        assert_eq!(symbols("ishikawa_")[0], TEXT);
        assert_eq!(symbols("ishikawa-x")[0], ISHIKAWA);
    }
}
