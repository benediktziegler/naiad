// Ported from mermaid 12.3.0, `src/diagrams/venn/parser/venn.jison` (its lexer, as jison
// generates it: rules tried in order, the first match wins, case-insensitive, with the `bol`
// start condition after each line break).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The venn lexer, one token at a time, as the parser asks for them. The lexer and the
//! parser share the DB's indent mode: a `set` or `union` statement turns it on, and an
//! indented `text` line after it then reads as a text node of that set.

use std::cell::Cell;

use naiad_core::preprocess::{is_space, js_trim};
use naiad_core::v12::jison::EOF;

/// Token numbers (the grammar's symbols).
pub mod sym {
    /// `venn-beta`.
    pub const VENN: u16 = 5;
    /// The end of the text (before jison's own end of input).
    pub const EOF_TOKEN: u16 = 7;
    /// Line breaks.
    pub const NEWLINE: u16 = 8;
    /// `title …`, to the end of the line.
    pub const TITLE: u16 = 11;
    /// `set`.
    pub const SET: u16 = 12;
    /// A label in brackets (the brackets dropped).
    pub const BRACKET_LABEL: u16 = 14;
    /// `:`.
    pub const COLON: u16 = 15;
    /// A number.
    pub const NUMERIC: u16 = 16;
    /// `union`.
    pub const UNION: u16 = 17;
    /// `text`.
    pub const TEXT: u16 = 19;
    /// A name.
    pub const IDENTIFIER: u16 = 20;
    /// A string in double quotes (the quotes kept).
    pub const STRING: u16 = 21;
    /// The indentation before `text`, in indent mode.
    pub const INDENT_TEXT: u16 = 22;
    /// `style`.
    pub const STYLE: u16 = 24;
    /// `,`.
    pub const COMMA: u16 = 27;
    /// `#` and three to eight hex digits.
    pub const HEXCOLOR: u16 = 31;
    /// `rgb(…)`.
    pub const RGBCOLOR: u16 = 32;
    /// `rgba(…)`.
    pub const RGBACOLOR: u16 = 33;
}

/// A token: its text (as the lexer's action leaves it) and its byte span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// The text.
    pub text: String,
    /// Start.
    pub start: usize,
    /// End.
    pub end: usize,
}

/// jison's lexer over the venn rules.
pub struct Lexer<'a> {
    text: &'a str,
    at: usize,
    done: bool,
    /// In the `bol` start condition (at the start of a line).
    bol: bool,
    /// The DB's indent mode, which the parser's actions set.
    indent_mode: &'a Cell<bool>,
    /// `yy.consumeIndentText`: the next `text` keyword follows an `INDENT_TEXT`.
    consume_indent_text: bool,
}

/// The length of the longest prefix of `s` whose characters satisfy `f`.
fn run(s: &str, f: impl Fn(char) -> bool) -> usize {
    s.find(|c| !f(c)).unwrap_or(s.len())
}

fn word_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// `<word>\b`, case-insensitive (ASCII only, as JavaScript's `/i` without `u`).
fn keyword(s: &str, word: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= word.len()
        && b[..word.len()].eq_ignore_ascii_case(word.as_bytes())
        && !b.get(word.len()).copied().is_some_and(word_char)
}

fn tabs(s: &str) -> usize {
    run(s, |c| c == ' ' || c == '\t')
}

/// `%%(?!\{)[^\n]*`.
fn comment(s: &str) -> Option<usize> {
    (s.starts_with("%%") && !s[2..].starts_with('{')).then(|| 2 + run(&s[2..], |c| c != '\n'))
}

/// `[^\}]%%[^\n]*` (the class matches one UTF-16 unit, so not a character outside the BMP).
fn glued_comment(s: &str) -> Option<usize> {
    let c = s
        .chars()
        .next()
        .filter(|&c| c != '}' && c.len_utf16() == 1)?;
    let rest = &s[c.len_utf8()..];
    rest.starts_with("%%")
        .then(|| c.len_utf8() + 2 + run(&rest[2..], |c| c != '\n'))
}

/// `title\s[^#\n;]+`.
fn title(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.len() < 5 || !b[..5].eq_ignore_ascii_case(b"title") {
        return None;
    }
    let c = s[5..].chars().next().filter(|&c| is_space(c))?;
    let start = 5 + c.len_utf8();
    let n = run(&s[start..], |c| !matches!(c, '#' | '\n' | ';'));
    (n > 0).then_some(start + n)
}

/// `\["[^\"]*"\]` and `\[[^\]\"]+\]`: the length and the label.
fn bracket(s: &str) -> Option<(usize, String)> {
    let rest = s.strip_prefix('[')?;
    if let Some(inner) = rest.strip_prefix('"') {
        let n = run(inner, |c| c != '"');
        if inner[n..].starts_with("\"]") {
            return Some((n + 4, inner[..n].to_owned()));
        }
    }
    let n = run(rest, |c| c != ']' && c != '"');
    (n > 0 && rest[n..].starts_with(']')).then(|| (n + 2, js_trim(&rest[..n]).to_owned()))
}

fn digits(s: &str) -> usize {
    run(s, |c| c.is_ascii_digit())
}

/// `[+-]?(\d+(\.\d+)?|\.\d+)`.
fn number(s: &str) -> Option<usize> {
    let sign = usize::from(s.starts_with(['+', '-']));
    let rest = &s[sign..];
    let int = digits(rest);
    if int > 0 {
        let frac = rest[int..]
            .strip_prefix('.')
            .map_or(0, |f| match digits(f) {
                0 => 0,
                n => n + 1,
            });
        return Some(sign + int + frac);
    }
    let f = rest.strip_prefix('.')?;
    let n = digits(f);
    (n > 0).then_some(sign + 1 + n)
}

/// `#[0-9a-fA-F]{3,8}`.
fn hex(s: &str) -> Option<usize> {
    let rest = s.strip_prefix('#')?;
    let n = run(rest, |c| c.is_ascii_hexdigit()).min(8);
    (n >= 3).then_some(n + 1)
}

/// `rgb\(\s*[0-9.]+\s*[,]\s*[0-9.]+\s*[,]\s*[0-9.]+\s*\)` with `n` numbers (`rgba` for 4).
fn rgb(s: &str, name: &str, n: usize) -> Option<usize> {
    let b = s.as_bytes();
    if b.len() < name.len() + 1
        || !b[..name.len()].eq_ignore_ascii_case(name.as_bytes())
        || b[name.len()] != b'('
    {
        return None;
    }
    let mut at = name.len() + 1;
    for i in 0..n {
        at += run(&s[at..], is_space);
        let k = run(&s[at..], |c| c.is_ascii_digit() || c == '.');
        if k == 0 {
            return None;
        }
        at += k;
        at += run(&s[at..], is_space);
        let sep = if i + 1 == n { ')' } else { ',' };
        if !s[at..].starts_with(sep) {
            return None;
        }
        at += 1;
    }
    Some(at)
}

/// `[A-Za-z_][A-Za-z0-9\-_]*`.
fn identifier(s: &str) -> Option<usize> {
    let first = *s.as_bytes().first()?;
    (first.is_ascii_alphabetic() || first == b'_').then(|| {
        1 + run(&s[1..], |c| {
            c.is_ascii_alphanumeric() || c == '-' || c == '_'
        })
    })
}

/// `"[^\"]*"`.
fn string(s: &str) -> Option<usize> {
    let rest = s.strip_prefix('"')?;
    let n = run(rest, |c| c != '"');
    rest[n..].starts_with('"').then_some(n + 2)
}

/// What a rule does with its match.
enum Rule {
    /// Skips it.
    Skip(usize),
    /// Returns a token (with the text the action leaves).
    Token(usize, u16, Option<String>),
    /// `[^ \t\n\r]` at the start of a line: indent mode off, back to `INITIAL`, and the
    /// character put back.
    LineStart,
    /// `[ \t]+(?=text\b)`.
    IndentText(usize),
    /// `text`.
    Text(usize),
    /// `[\n\r]+`.
    Newline(usize),
}

impl<'a> Lexer<'a> {
    /// A lexer at the start of `text`, sharing the DB's indent mode.
    pub fn new(text: &'a str, indent_mode: &'a Cell<bool>) -> Self {
        Self {
            text,
            at: 0,
            done: false,
            bol: false,
            indent_mode,
            consume_indent_text: false,
        }
    }

    /// The next token: its symbol and text.
    ///
    /// # Errors
    ///
    /// The byte offset of the text no rule matches (jison's lexical error).
    pub fn next_token(&mut self) -> Result<(Option<u16>, Token), usize> {
        loop {
            let start = self.at;
            if self.done {
                return Ok((Some(EOF), self.token(start, start, None)));
            }
            let rest = &self.text[start..];
            if rest.is_empty() {
                self.done = true;
            }
            let Some(rule) = self.rule(rest) else {
                return Err(start);
            };
            match rule {
                Rule::Skip(n) => self.at += n,
                Rule::Token(n, symbol, text) => {
                    self.at += n;
                    return Ok((Some(symbol), self.token(start, start + n, text)));
                }
                Rule::LineStart => {
                    self.indent_mode.set(false);
                    self.bol = false;
                }
                Rule::IndentText(n) => {
                    self.at += n;
                    if self.indent_mode.get() {
                        self.consume_indent_text = true;
                        self.bol = false;
                        return Ok((Some(sym::INDENT_TEXT), self.token(start, start + n, None)));
                    }
                }
                Rule::Text(n) => {
                    self.at += n;
                    if self.consume_indent_text {
                        self.consume_indent_text = false;
                    } else {
                        return Ok((Some(sym::TEXT), self.token(start, start + n, None)));
                    }
                }
                Rule::Newline(n) => {
                    self.at += n;
                    self.bol = true;
                    return Ok((Some(sym::NEWLINE), self.token(start, start + n, None)));
                }
            }
        }
    }

    fn token(&self, start: usize, end: usize, text: Option<String>) -> Token {
        Token {
            text: text.unwrap_or_else(|| self.text[start..end].to_owned()),
            start,
            end,
        }
    }

    /// The first rule of the current start condition that matches at `rest`.
    fn rule(&self, rest: &str) -> Option<Rule> {
        use sym::*;
        if let Some(n) = comment(rest).or_else(|| glued_comment(rest)) {
            return Some(Rule::Skip(n));
        }
        if self.bol {
            let n = tabs(rest);
            if n > 0 {
                if rest[n..].starts_with(['\n', '\r']) {
                    return Some(Rule::Skip(n));
                }
                if keyword(&rest[n..], "text") {
                    return Some(Rule::IndentText(n));
                }
                return Some(Rule::Skip(n));
            }
            if rest
                .chars()
                .next()
                .is_some_and(|c| !matches!(c, ' ' | '\t' | '\n' | '\r'))
            {
                return Some(Rule::LineStart);
            }
        }
        let n = run(rest, |c| c == '\n' || c == '\r');
        if n > 0 {
            return Some(Rule::Newline(n));
        }
        if let Some(after) = rest.strip_prefix("%%") {
            return Some(Rule::Skip(2 + run(after, |c| c != '\n')));
        }
        let n = tabs(rest);
        if n > 0 {
            return Some(Rule::Skip(n));
        }
        if rest.is_empty() {
            return Some(Rule::Token(0, EOF_TOKEN, None));
        }
        let token = |n: usize, s: u16| Some(Rule::Token(n, s, None));
        if let Some(n) = title(rest) {
            return token(n, TITLE);
        }
        if keyword(rest, "venn-beta") {
            return token(9, VENN);
        }
        if keyword(rest, "set") {
            return token(3, SET);
        }
        if keyword(rest, "union") {
            return token(5, UNION);
        }
        if keyword(rest, "text") {
            return Some(Rule::Text(4));
        }
        if keyword(rest, "style") {
            return token(5, STYLE);
        }
        if let Some((n, label)) = bracket(rest) {
            return Some(Rule::Token(n, BRACKET_LABEL, Some(label)));
        }
        if let Some(n) = number(rest) {
            return token(n, NUMERIC);
        }
        if let Some(n) = hex(rest) {
            return token(n, HEXCOLOR);
        }
        if let Some(n) = rgb(rest, "rgba", 4) {
            return token(n, RGBACOLOR);
        }
        if let Some(n) = rgb(rest, "rgb", 3) {
            return token(n, RGBCOLOR);
        }
        if let Some(n) = identifier(rest) {
            return token(n, IDENTIFIER);
        }
        if let Some(n) = string(rest) {
            return token(n, STRING);
        }
        match rest.as_bytes()[0] {
            b',' => token(1, COMMA),
            b':' => token(1, COLON),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbols(text: &str, indent: bool) -> Vec<(u16, String)> {
        let mode = Cell::new(indent);
        let mut l = Lexer::new(text, &mode);
        let mut out = Vec::new();
        for _ in 0..60 {
            let (s, t) = l.next_token().unwrap();
            let s = s.unwrap();
            out.push((s, t.text));
            if s == EOF {
                break;
            }
            // The parser turns indent mode on after a set.
            if s == sym::NEWLINE {
                mode.set(indent);
            }
        }
        out
    }

    #[test]
    fn lexes_as_jison_does() {
        use sym::*;
        let s: Vec<u16> = symbols(
            "VENN-BETA\nset A[\"x\"]:1.5\n  text t1\nunion A,\"B\" [ y ]\n",
            true,
        )
        .into_iter()
        .map(|(s, _)| s)
        .collect();
        assert_eq!(
            s,
            [
                VENN,
                NEWLINE,
                SET,
                IDENTIFIER,
                BRACKET_LABEL,
                COLON,
                NUMERIC,
                NEWLINE,
                INDENT_TEXT,
                IDENTIFIER,
                NEWLINE,
                UNION,
                IDENTIFIER,
                COMMA,
                STRING,
                BRACKET_LABEL,
                NEWLINE,
                EOF_TOKEN,
                EOF
            ]
        );
        let t = symbols("venn-beta\nunion A [ y ]", false);
        assert_eq!(t[4], (BRACKET_LABEL, "y".to_owned()));
        // A comment glued to a character eats it (here the line break before it).
        let t = symbols("venn-beta\n%% c\nset A", false);
        assert_eq!(t[1].0, NEWLINE);
        let t = symbols("venn-beta\nset A%%x\n", false);
        assert_eq!(t[2].0, SET);
        assert_eq!(t[3].0, NEWLINE);
        // Without indent mode, an indented `text` is a plain `text` statement.
        let t = symbols("venn-beta\n  text A x\n", false);
        assert_eq!(t[2].0, TEXT);
        assert_eq!(number("1."), Some(1));
        assert_eq!(number("-.5x"), Some(3));
        assert_eq!(hex("#abcdef0123"), Some(9));
        assert_eq!(rgb("RGBA( 1 ,2,3, .5 )x", "rgba", 4), Some(18));
        assert_eq!(title("title\nx"), Some(7));
    }
}
