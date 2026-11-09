// Ported from mermaid 12.3.0, `src/diagrams/kanban/parser/kanban.jison` (its lexer, as jison
// generates it: rules tried in order, the first match wins, case-insensitive).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The kanban lexer, one token at a time, as the parser asks for them.

use naiad_core::preprocess::is_space;
use naiad_core::v12::jison::EOF;

/// Token numbers (the grammar's symbols).
pub mod sym {
    /// A comment, or white space ending in a line break.
    pub const SPACELINE: u16 = 6;
    /// Line breaks.
    pub const NL: u16 = 7;
    /// `kanban`.
    pub const KANBAN: u16 = 8;
    /// The end of the text (before jison's own end of input).
    pub const EOF_TOKEN: u16 = 11;
    /// The white space before a node.
    pub const SPACELIST: u16 = 13;
    /// `::icon(…)`'s name.
    pub const ICON: u16 = 16;
    /// `:::`'s classes.
    pub const CLASS: u16 = 17;
    /// A node's opening bracket.
    pub const NODE_DSTART: u16 = 20;
    /// A node's text.
    pub const NODE_DESCR: u16 = 21;
    /// A node's closing bracket.
    pub const NODE_DEND: u16 = 22;
    /// A node's id.
    pub const NODE_ID: u16 = 23;
    /// A piece of `@{ … }` shape data.
    pub const SHAPE_DATA: u16 = 24;
}

/// A token: its text (which an action may have rewritten) and its byte span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// The text.
    pub text: String,
    /// Start.
    pub start: usize,
    /// End.
    pub end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Initial,
    ShapeData,
    ShapeDataStr,
    Class,
    Icon,
    Nstr2,
    Nstr,
    Node,
}

/// jison's lexer over the kanban rules.
pub struct Lexer<'a> {
    text: &'a str,
    at: usize,
    states: Vec<State>,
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

/// Whether `c` is in JavaScript's (ASCII) `\w`.
fn word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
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

    fn push(&mut self, s: State) {
        self.states.push(s);
    }

    /// jison's `popState`, which never pops the initial state.
    fn pop(&mut self) {
        if self.states.len() > 1 {
            self.states.pop();
        }
    }

    /// The next token: its symbol and text, or the offset of text no rule matches.
    ///
    /// # Errors
    ///
    /// The byte offset of the text no rule matches (jison's lexical error).
    pub fn next_token(&mut self) -> Result<(Option<u16>, Token), usize> {
        loop {
            let start = self.at;
            if self.done {
                return Ok((Some(EOF), self.token(start, start)));
            }
            let rest = &self.text[start..];
            if rest.is_empty() {
                self.done = true;
            }
            let Some((len, symbol)) = self.rule(rest) else {
                if rest.is_empty() {
                    return Ok((Some(EOF), self.token(start, start)));
                }
                return Err(start);
            };
            self.at = start + len;
            let Some((symbol, text)) = symbol else {
                // The rule returns no token: lex on.
                continue;
            };
            let text = text.unwrap_or_else(|| self.text[start..start + len].to_owned());
            return Ok((
                Some(symbol),
                Token {
                    text,
                    start,
                    end: start + len,
                },
            ));
        }
    }

    fn token(&self, start: usize, end: usize) -> Token {
        Token {
            text: self.text[start..end].to_owned(),
            start,
            end,
        }
    }

    /// Matches the rules of the current state at `rest`: the match's length, and its token
    /// (with rewritten text, if the action rewrites it), or `None` for an action that returns
    /// nothing.
    #[allow(clippy::type_complexity)]
    fn rule(&mut self, rest: &str) -> Option<(usize, Option<(u16, Option<String>)>)> {
        use sym::*;
        let b = rest.as_bytes();
        let first = rest.chars().next();
        let tok = |s: u16| Some((s, None));
        match *self.states.last().expect("never empty") {
            State::Initial => {
                if rest.starts_with("@{") {
                    self.push(State::ShapeData);
                    return Some((2, Some((SHAPE_DATA, Some(String::new())))));
                }
                if let Some(n) = comment(rest) {
                    return Some((n, tok(SPACELINE)));
                }
                if b.len() >= 6
                    && b[..6].eq_ignore_ascii_case(b"kanban")
                    && !b.get(6).is_some_and(|&c| word(c))
                {
                    return Some((6, tok(KANBAN)));
                }
                if rest.starts_with(":::") {
                    self.push(State::Class);
                    return Some((3, None));
                }
                if b.len() >= 7 && b[..7].eq_ignore_ascii_case(b"::icon(") {
                    self.push(State::Icon);
                    return Some((7, None));
                }
                if let Some(n) = space_line(rest) {
                    return Some((n, tok(SPACELINE)));
                }
                let n = run(rest, |c| c == '\n');
                if n > 0 {
                    return Some((n, tok(NL)));
                }
                for open in ["-)", "(-", "))", ")", "((", "{{", "(", "["] {
                    if rest.starts_with(open) {
                        self.push(State::Node);
                        return Some((open.len(), tok(NODE_DSTART)));
                    }
                }
                let n = run(rest, is_space);
                if n > 0 {
                    return Some((n, tok(SPACELIST)));
                }
                let n = run(rest, |c| {
                    !matches!(c, '(' | '[' | '\n' | ')' | '{' | '}' | '@')
                });
                if n > 0 {
                    return Some((n, tok(NODE_ID)));
                }
                if rest.is_empty() {
                    return Some((0, tok(EOF_TOKEN)));
                }
                None
            }
            State::ShapeData => {
                if first == Some('"') {
                    self.push(State::ShapeDataStr);
                    return Some((1, tok(SHAPE_DATA)));
                }
                let n = run(rest, |c| !matches!(c, '}' | '^' | '"'));
                if n > 0 {
                    return Some((n, tok(SHAPE_DATA)));
                }
                if first == Some('}') {
                    self.pop();
                    return Some((1, None));
                }
                None
            }
            State::ShapeDataStr => {
                if first == Some('"') {
                    self.pop();
                    return Some((1, tok(SHAPE_DATA)));
                }
                let n = run(rest, |c| c != '"');
                if n > 0 {
                    return Some((n, Some((SHAPE_DATA, Some(breaks(&rest[..n]))))));
                }
                None
            }
            State::Class => {
                let n = run(rest, dot);
                if n > 0 {
                    self.pop();
                    return Some((n, tok(CLASS)));
                }
                if first == Some('\n') {
                    self.pop();
                    return Some((1, None));
                }
                None
            }
            State::Icon => {
                let n = run(rest, |c| c != ')');
                if n > 0 {
                    return Some((n, tok(ICON)));
                }
                if first == Some(')') {
                    self.pop();
                    return Some((1, None));
                }
                None
            }
            State::Nstr2 => {
                let n = run(rest, |c| c != '`' && c != '"');
                if n > 0 {
                    return Some((n, tok(NODE_DESCR)));
                }
                if rest.starts_with("`\"") {
                    self.pop();
                    return Some((2, None));
                }
                None
            }
            State::Nstr => {
                let n = run(rest, |c| c != '"');
                if n > 0 {
                    return Some((n, tok(NODE_DESCR)));
                }
                if first == Some('"') {
                    self.pop();
                    return Some((1, None));
                }
                None
            }
            State::Node => {
                if rest.starts_with("\"`") {
                    self.push(State::Nstr2);
                    return Some((2, None));
                }
                if first == Some('"') {
                    self.push(State::Nstr);
                    return Some((1, None));
                }
                for close in ["))", ")", "]", "}}", "(-", "-)", "((", "("] {
                    if rest.starts_with(close) {
                        self.pop();
                        return Some((close.len(), tok(NODE_DEND)));
                    }
                }
                let n = run(rest, |c| !matches!(c, ')' | ']' | '(' | '}'));
                if n > 0 {
                    return Some((n, tok(NODE_DESCR)));
                }
                // `.+(?!\(\()`: the rest of the line (a line end is never `((`).
                let n = run(rest, dot);
                if n > 0 {
                    return Some((n, tok(NODE_DESCR)));
                }
                None
            }
        }
    }
}

/// `text.replace(/\n\s*/g, "<br/>")`.
fn breaks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('\n') {
        out.push_str(&rest[..i]);
        out.push_str("<br/>");
        rest = &rest[i + 1..];
        rest = &rest[run(rest, is_space)..];
    }
    out.push_str(rest);
    out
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
            symbols("Kanban\n  todo\n    id1[Write it]@{ ticket: 1 }\n"),
            [
                KANBAN,
                NL,
                SPACELIST,
                NODE_ID,
                NL,
                SPACELIST,
                NODE_ID,
                NODE_DSTART,
                NODE_DESCR,
                NODE_DEND,
                SHAPE_DATA,
                SHAPE_DATA,
                NL,
                EOF_TOKEN,
                EOF
            ]
        );
        assert_eq!(
            symbols("kanban\n  [\"a\"]:::c\n  %% c\n")[..5],
            [KANBAN, NL, SPACELIST, NODE_DSTART, NODE_DESCR]
        );
        assert_eq!(breaks("a\n   b\nc"), "a<br/>b<br/>c");
        assert_eq!(space_line("  \n  \nx"), Some(6));
        assert_eq!(space_line("\nx"), None);
        assert_eq!(comment("\n  %% x\ny"), Some(7));
        assert!(Lexer::new("kanban\n}").next_token().is_ok());
    }
}
