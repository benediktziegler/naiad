// Ported from mermaid 12.3.0, `src/diagrams/mindmap/parser/mindmap.jison` (its lexer, as jison
// generates it: the rules of the current start condition tried in order, the first match wins,
// case-insensitive).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// jison: Copyright (c) 2009-2014 Zachary Carter. MIT License (see THIRD_PARTY_NOTICES).

//! The mindmap lexer, one token at a time, as the parser asks for them.

use naiad_core::preprocess::is_space;
use naiad_core::v12::jison::EOF;

/// Token numbers (the grammar's symbols).
pub mod sym {
    /// A blank line, white space before a line break, or a `%%` comment.
    pub const SPACELINE: u16 = 6;
    /// Line breaks.
    pub const NL: u16 = 7;
    /// `mindmap`.
    pub const MINDMAP: u16 = 8;
    /// The end of the text (before jison's own end of input).
    pub const EOF_TOKEN: u16 = 11;
    /// Indentation.
    pub const SPACELIST: u16 = 13;
    /// The text of `::icon(...)`.
    pub const ICON: u16 = 15;
    /// The text after `:::`.
    pub const CLASS: u16 = 16;
    /// A shape's opening bracket.
    pub const NODE_DSTART: u16 = 19;
    /// A node's description.
    pub const NODE_DESCR: u16 = 20;
    /// A shape's closing bracket.
    pub const NODE_DEND: u16 = 21;
    /// A node's id.
    pub const NODE_ID: u16 = 22;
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

/// A lexical error: no rule of the current start condition matches at this byte offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexError(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Initial,
    Class,
    Icon,
    Nstr2,
    Nstr,
    Node,
}

/// JavaScript's `.`: anything but a line terminator.
fn dot(c: char) -> bool {
    !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// jison's lexer over the mindmap rules.
pub struct Lexer<'a> {
    text: &'a str,
    at: usize,
    states: Vec<State>,
    done: bool,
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

    /// The length of the longest run at the start of the rest whose characters satisfy `f`.
    fn run(&self, f: impl Fn(char) -> bool) -> usize {
        self.rest()
            .char_indices()
            .find(|&(_, c)| !f(c))
            .map_or(self.rest().len(), |(i, _)| i)
    }

    fn starts(&self, s: &str) -> bool {
        self.rest().starts_with(s)
    }

    /// `\s*%%.*`.
    fn comment(&self) -> Option<usize> {
        let ws = self.run(is_space);
        let after = &self.rest()[ws..];
        if !after.starts_with("%%") {
            return None;
        }
        let tail = &after[2..];
        let line = tail.find(|c| !dot(c)).unwrap_or(tail.len());
        Some(ws + 2 + line)
    }

    /// `mindmap\b`, case-insensitive.
    fn keyword(&self) -> Option<usize> {
        let b = self.rest().as_bytes();
        let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
        (b.len() >= 7
            && b[..7].eq_ignore_ascii_case(b"mindmap")
            && !b.get(7).is_some_and(|&c| word(c)))
        .then_some(7)
    }

    /// `[\s]+[\n]`: the white space run up to its last line break, at least two characters.
    fn space_line(&self) -> Option<usize> {
        let ws = &self.rest()[..self.run(is_space)];
        let last = ws.rfind('\n')?;
        (last > 0).then_some(last + 1)
    }

    /// `.+`, at least one character.
    fn line(&self) -> Option<usize> {
        let n = self.run(dot);
        (n > 0).then_some(n)
    }

    /// `[^chars]+`.
    fn none_of(&self, chars: &[char]) -> Option<usize> {
        let n = self.run(|c| !chars.contains(&c));
        (n > 0).then_some(n)
    }

    /// The next token: its symbol and text.
    ///
    /// # Errors
    ///
    /// When no rule matches, as jison's `Lexical error`.
    pub fn next_token(&mut self) -> Result<(Option<u16>, Token), LexError> {
        loop {
            let start = self.at;
            if self.done {
                return Ok((Some(EOF), self.token(start, start)));
            }
            if self.rest().is_empty() {
                self.done = true;
            }
            let state = *self.states.last().expect("never empty");
            let Some((len, symbol)) = self.rule(state) else {
                if self.rest().is_empty() {
                    return Ok((Some(EOF), self.token(start, start)));
                }
                return Err(LexError(start));
            };
            self.at = start + len;
            if len > 0 && self.done {
                self.done = false;
            }
            if let Some(symbol) = symbol {
                return Ok((Some(symbol), self.token(start, start + len)));
            }
        }
    }

    fn token(&self, start: usize, end: usize) -> Token {
        Token {
            text: self.text[start..end].to_owned(),
            start,
            end,
        }
    }

    /// The first rule of `state` that matches: its length and token (`None` for a rule that
    /// returns none), after running its state changes.
    fn rule(&mut self, state: State) -> Option<(usize, Option<u16>)> {
        use sym::*;
        match state {
            State::Initial => {
                if let Some(n) = self.comment() {
                    return Some((n, Some(SPACELINE)));
                }
                if let Some(n) = self.keyword() {
                    return Some((n, Some(MINDMAP)));
                }
                if self.starts(":::") {
                    self.states.push(State::Class);
                    return Some((3, None));
                }
                if self.rest().len() >= 7
                    && self.rest().as_bytes()[..7].eq_ignore_ascii_case(b"::icon(")
                {
                    self.states.push(State::Icon);
                    return Some((7, None));
                }
                if let Some(n) = self.space_line() {
                    return Some((n, Some(SPACELINE)));
                }
                if self.starts("\n") {
                    return Some((self.run(|c| c == '\n'), Some(NL)));
                }
                for open in ["-)", "(-", "))", ")", "((", "{{", "(", "["] {
                    if self.starts(open) {
                        self.states.push(State::Node);
                        return Some((open.len(), Some(NODE_DSTART)));
                    }
                }
                let ws = self.run(is_space);
                if ws > 0 {
                    return Some((ws, Some(SPACELIST)));
                }
                if let Some(n) = self.none_of(&['(', '[', '\n', ')', '{', '}']) {
                    return Some((n, Some(NODE_ID)));
                }
                self.rest().is_empty().then_some((0, Some(EOF_TOKEN)))
            }
            State::Class => {
                if let Some(n) = self.line() {
                    self.states.pop();
                    return Some((n, Some(CLASS)));
                }
                if self.starts("\n") {
                    self.states.pop();
                    return Some((1, None));
                }
                None
            }
            State::Icon => {
                if let Some(n) = self.none_of(&[')']) {
                    return Some((n, Some(ICON)));
                }
                if self.starts(")") {
                    self.states.pop();
                    return Some((1, None));
                }
                None
            }
            State::Nstr2 => {
                if let Some(n) = self.none_of(&['`', '"']) {
                    return Some((n, Some(NODE_DESCR)));
                }
                if self.starts("`\"") {
                    self.states.pop();
                    return Some((2, None));
                }
                None
            }
            State::Nstr => {
                if let Some(n) = self.none_of(&['"']) {
                    return Some((n, Some(NODE_DESCR)));
                }
                if self.starts("\"") {
                    self.states.pop();
                    return Some((1, None));
                }
                None
            }
            State::Node => {
                if self.starts("\"`") {
                    self.states.push(State::Nstr2);
                    return Some((2, None));
                }
                if self.starts("\"") {
                    self.states.push(State::Nstr);
                    return Some((1, None));
                }
                for close in ["))", ")", "]", "}}", "(-", "-)", "((", "("] {
                    if self.starts(close) {
                        self.states.pop();
                        return Some((close.len(), Some(NODE_DEND)));
                    }
                }
                if let Some(n) = self.none_of(&[')', ']', '(', '}']) {
                    return Some((n, Some(NODE_DESCR)));
                }
                // `.+(?!\(\()`: the rest of the line (a line break follows it).
                self.line().map(|n| (n, Some(NODE_DESCR)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbols(text: &str) -> Vec<(u16, String)> {
        let mut l = Lexer::new(text);
        let mut out = Vec::new();
        for _ in 0..60 {
            let (s, t) = l.next_token().unwrap();
            let s = s.unwrap();
            out.push((s, t.text));
            if s == EOF {
                break;
            }
        }
        out
    }

    #[test]
    fn lexes_as_jison_does() {
        use sym::*;
        let got: Vec<u16> =
            symbols("MindMap\n  root((The root))\n    A[\"`**b**`\"]:::c\n    ::icon(fa x)\n")
                .into_iter()
                .map(|(s, _)| s)
                .collect();
        assert_eq!(
            got,
            [
                MINDMAP,
                NL,
                SPACELIST,
                NODE_ID,
                NODE_DSTART,
                NODE_DESCR,
                NODE_DEND,
                NL,
                SPACELIST,
                NODE_ID,
                NODE_DSTART,
                NODE_DESCR,
                NODE_DEND,
                CLASS,
                NL,
                SPACELIST,
                ICON,
                NL,
                EOF_TOKEN,
                EOF
            ]
        );
        // White space before a line break is a SPACELINE; ids keep trailing blanks.
        let got = symbols("mindmap  \n a b \n");
        assert_eq!(got[1], (SPACELINE, "  \n".to_owned()));
        assert_eq!(got[3], (NODE_ID, "a b ".to_owned()));
        // `.+(?!\(\()` takes a lone `}`.
        let got = symbols("mindmap\n(a}b)\n");
        assert_eq!(got[3], (NODE_DESCR, "a".to_owned()));
        assert_eq!(got[4], (NODE_DESCR, "}b)".to_owned()));
    }

    #[test]
    fn lexical_errors() {
        let mut l = Lexer::new(":::\r");
        assert_eq!(l.next_token(), Err(LexError(3)));
    }
}
