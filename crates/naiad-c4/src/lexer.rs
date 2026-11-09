// Ported from mermaid 12.3.0, `src/diagrams/c4/parser/c4Diagram.jison` (its lexer, as jison
// generates it: the rules of the current start condition tried in order, the first match
// wins).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The C4 lexer: one token at a time, as the parser asks for them, with jison's stack of
//! start conditions.

use naiad_core::preprocess::is_space;
use naiad_core::v12::jison::EOF;

/// Token numbers (the grammar's symbols).
pub mod sym {
    /// `direction TB` (anywhere on a line); `BT`, `RL` and `LR` follow it (7, 8, 9).
    pub const DIRECTION_TB: u16 = 6;
    /// `C4Context`.
    pub const C4_CONTEXT: u16 = 11;
    /// A line break.
    pub const NEWLINE: u16 = 12;
    /// The end of the text.
    pub const EOF_TOKEN: u16 = 14;
    /// `C4Container`.
    pub const C4_CONTAINER: u16 = 15;
    /// `C4Component`.
    pub const C4_COMPONENT: u16 = 16;
    /// `C4Dynamic`.
    pub const C4_DYNAMIC: u16 = 17;
    /// `C4Deployment`.
    pub const C4_DEPLOYMENT: u16 = 18;
    /// `title …`.
    pub const TITLE: u16 = 22;
    /// `accDescription …`.
    pub const ACC_DESCRIPTION: u16 = 23;
    /// `accTitle:`.
    pub const ACC_TITLE: u16 = 24;
    /// The accessible title.
    pub const ACC_TITLE_VALUE: u16 = 25;
    /// `accDescr:`.
    pub const ACC_DESCR: u16 = 26;
    /// The accessible description.
    pub const ACC_DESCR_VALUE: u16 = 27;
    /// The accessible description in braces.
    pub const ACC_DESCR_MULTILINE_VALUE: u16 = 28;
    /// `{`.
    pub const LBRACE: u16 = 33;
    /// `}`.
    pub const RBRACE: u16 = 42;
    /// A quoted or bare attribute.
    pub const STR: u16 = 76;
    /// The key of `$key="value"`.
    pub const STR_KEY: u16 = 77;
    /// The value of `$key="value"`.
    pub const STR_VALUE: u16 = 78;
    /// An empty attribute.
    pub const ATTRIBUTE_EMPTY: u16 = 80;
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

/// The lexer's start conditions. Every element keyword has its own in v12; they all have the
/// same rules, so naiad keeps one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Initial,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
    /// After an element, relation or style keyword.
    Element,
    Attribute,
    String,
    StringKv,
    StringKvKey,
    StringKvValue,
}

/// The element keywords (rules 22 to 64): the text, the token and whether it is followed by
/// attributes in parentheses (all of them are).
const KEYWORDS: &[(&str, u16)] = &[
    ("Person_Ext", 45),
    ("Person", 44),
    ("SystemQueue_Ext", 51),
    ("SystemDb_Ext", 50),
    ("System_Ext", 49),
    ("SystemQueue", 48),
    ("SystemDb", 47),
    ("System", 46),
    ("Boundary", 37),
    ("Enterprise_Boundary", 34),
    ("System_Boundary", 36),
    ("ContainerQueue_Ext", 57),
    ("ContainerDb_Ext", 56),
    ("Container_Ext", 55),
    ("ContainerQueue", 54),
    ("ContainerDb", 53),
    ("Container", 52),
    ("Container_Boundary", 38),
    ("ComponentQueue_Ext", 63),
    ("ComponentDb_Ext", 62),
    ("Component_Ext", 61),
    ("ComponentQueue", 60),
    ("ComponentDb", 59),
    ("Component", 58),
    ("Deployment_Node", 39),
    ("Node", 39),
    ("Node_L", 40),
    ("Node_R", 41),
    ("Rel", 64),
    ("BiRel", 65),
    ("Rel_Up", 66),
    ("Rel_U", 66),
    ("Rel_Down", 67),
    ("Rel_D", 67),
    ("Rel_Left", 68),
    ("Rel_L", 68),
    ("Rel_Right", 69),
    ("Rel_R", 69),
    ("Rel_Back", 70),
    ("RelIndex", 71),
    ("UpdateElementStyle", 72),
    ("UpdateRelStyle", 73),
    ("UpdateLayoutConfig", 74),
];

const DIAGRAM_KEYWORDS: &[(&str, u16)] = &[
    ("C4Context", sym::C4_CONTEXT),
    ("C4Container", sym::C4_CONTAINER),
    ("C4Component", sym::C4_COMPONENT),
    ("C4Dynamic", sym::C4_DYNAMIC),
    ("C4Deployment", sym::C4_DEPLOYMENT),
];

/// JavaScript's `\w`.
fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// What JavaScript's `.` does not match.
fn line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// The rightmost `direction\s+<XX>` that starts on one line, per direction.
#[derive(Debug, Clone, Copy, Default)]
struct DirectionLine {
    /// The line's start and the end of its `.` run.
    start: usize,
    end: usize,
    /// For TB, BT, RL and LR: the rightmost start of a match on the line, and where the
    /// match ends.
    found: [Option<(usize, usize)>; 4],
}

/// jison's lexer over the C4 rules.
pub struct Lexer<'a> {
    text: &'a str,
    at: usize,
    states: Vec<State>,
    done: bool,
    direction: Option<DirectionLine>,
}

impl<'a> Lexer<'a> {
    /// A lexer at the start of `text`.
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            at: 0,
            states: vec![State::Initial],
            done: false,
            direction: None,
        }
    }

    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    /// `keyword\b` at the current position.
    fn keyword(&self, keyword: &str) -> bool {
        let b = self.rest().as_bytes();
        b.starts_with(keyword.as_bytes()) && !b.get(keyword.len()).is_some_and(|&c| word(c))
    }

    /// `\s+` at `i`: where it ends.
    fn spaces(&self, i: usize) -> usize {
        let rest = &self.text[i..];
        i + rest.len() - rest.trim_start_matches(is_space).len()
    }

    /// The `.*direction\s+(TB|BT|RL|LR)[^\n]*` rules (0 to 3) at the current position: the
    /// first that matches, and its length. `.*` is greedy, so the match starts at the
    /// rightmost `direction` of the line that has one.
    fn direction_rule(&mut self) -> Option<(u16, usize)> {
        let at = self.at;
        let line = match self.direction {
            Some(l) if l.start <= at && at <= l.end => l,
            _ => {
                let l = self.scan_direction_line(at);
                self.direction = Some(l);
                l
            }
        };
        for (k, found) in line.found.iter().enumerate() {
            if let Some((start, end)) = *found
                && start >= at
            {
                return Some((sym::DIRECTION_TB + k as u16, end - at));
            }
        }
        None
    }

    fn scan_direction_line(&self, at: usize) -> DirectionLine {
        let end = self.text[at..]
            .char_indices()
            .find(|&(_, c)| line_end(c))
            .map_or(self.text.len(), |(i, _)| at + i);
        let mut found = [None; 4];
        // The `\n` after a match; the same for every match before it, so found once.
        let mut newline: Option<usize> = None;
        let mut from = at;
        while let Some(i) = self.text[from..end].find("direction") {
            let start = from + i;
            let after = start + "direction".len();
            let ws = self.spaces(after);
            if ws > after {
                for (k, dir) in ["TB", "BT", "RL", "LR"].iter().enumerate() {
                    if self.text[ws..].starts_with(dir) {
                        let tail = ws + 2;
                        let stop = match newline {
                            Some(n) if n >= tail => n,
                            _ => {
                                let n = self.text[tail..]
                                    .find('\n')
                                    .map_or(self.text.len(), |n| tail + n);
                                newline = Some(n);
                                n
                            }
                        };
                        found[k] = Some((start, stop));
                    }
                }
            }
            from = start + 1;
        }
        DirectionLine {
            start: at,
            end,
            found,
        }
    }

    /// The next token: its symbol (`None` for one the grammar does not know) and text.
    ///
    /// # Errors
    ///
    /// The byte offset of text no rule matches.
    pub fn next_token(&mut self) -> Result<(Option<u16>, Token), usize> {
        loop {
            let start = self.at;
            if self.done {
                return Ok((Some(EOF), self.token(start, start)));
            }
            if self.rest().is_empty() {
                self.done = true;
            }
            match self.rule()? {
                (Some(symbol), len) => {
                    self.at = start + len;
                    return Ok((symbol, self.token(start, start + len)));
                }
                (None, len) => self.at = start + len,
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

    fn pop(&mut self) {
        if self.states.len() > 1 {
            self.states.pop();
        }
    }

    /// The first rule of the current state that matches: its token (`None` for a rule that
    /// returns nothing, `Some(None)` for a token the grammar lacks) and length.
    #[allow(clippy::too_many_lines)]
    fn rule(&mut self) -> Result<(Option<Option<u16>>, usize), usize> {
        let rest = self.rest();
        let b = rest.as_bytes();
        let state = *self.states.last().expect("never empty");
        let some = |s: u16, len: usize| Ok((Some(Some(s)), len));
        match state {
            State::Initial => {
                if let Some((s, len)) = self.direction_rule() {
                    return some(s, len);
                }
                // `title\s[^#\n;]+` and `accDescription\s[^#\n;]+`.
                for (word, symbol) in [
                    ("title", sym::TITLE),
                    ("accDescription", sym::ACC_DESCRIPTION),
                ] {
                    if rest.starts_with(word)
                        && let Some(c) = rest[word.len()..].chars().next()
                        && is_space(c)
                    {
                        let head = word.len() + c.len_utf8();
                        let body = &rest[head..];
                        let n = body.find(['#', '\n', ';']).unwrap_or(body.len());
                        if n > 0 {
                            return some(symbol, head + n);
                        }
                    }
                }
                if rest.starts_with("accTitle") {
                    let i = self.spaces(self.at + 8);
                    if self.text[i..].starts_with(':') {
                        let end = self.spaces(i + 1);
                        self.states.push(State::AccTitle);
                        return some(sym::ACC_TITLE, end - self.at);
                    }
                }
                if rest.starts_with("accDescr") {
                    let i = self.spaces(self.at + 8);
                    if self.text[i..].starts_with(':') {
                        let end = self.spaces(i + 1);
                        self.states.push(State::AccDescr);
                        return some(sym::ACC_DESCR, end - self.at);
                    }
                    if self.text[i..].starts_with('{') {
                        let end = self.spaces(i + 1);
                        self.states.push(State::AccDescrMultiline);
                        return Ok((None, end - self.at));
                    }
                }
                if rest.starts_with("%%") {
                    // `%%(?!\{)*[^\n]*(\r?\n?)+`: the rest of the line and the line breaks
                    // after it.
                    let line = rest.find('\n').unwrap_or(rest.len());
                    let tail = rest[line..]
                        .bytes()
                        .take_while(|&c| c == b'\n' || c == b'\r')
                        .count();
                    return Ok((None, line + tail));
                }
                let ws = self.spaces(self.at) - self.at;
                if ws > 0 {
                    // `\s*(\r?\n)+`: the white space up to its last line feed.
                    return match rest[..ws].rfind('\n') {
                        Some(i) => some(sym::NEWLINE, i + 1),
                        None => Ok((None, ws)),
                    };
                }
                for &(word, symbol) in DIAGRAM_KEYWORDS {
                    if self.keyword(word) {
                        return some(symbol, word.len());
                    }
                }
                for &(word, symbol) in KEYWORDS {
                    if self.keyword(word) {
                        self.states.push(State::Element);
                        return some(symbol, word.len());
                    }
                }
                match b.first() {
                    Some(b'{') => some(sym::LBRACE, 1),
                    Some(b'}') => some(sym::RBRACE, 1),
                    None => some(sym::EOF_TOKEN, 0),
                    _ => Err(self.at),
                }
            }
            State::AccTitle | State::AccDescr => {
                let n = rest.find('\n').unwrap_or(rest.len());
                self.pop();
                let s = if state == State::AccTitle {
                    sym::ACC_TITLE_VALUE
                } else {
                    sym::ACC_DESCR_VALUE
                };
                some(s, n)
            }
            State::AccDescrMultiline => {
                if b.first() == Some(&b'}') {
                    self.pop();
                    return Ok((None, 1));
                }
                some(
                    sym::ACC_DESCR_MULTILINE_VALUE,
                    rest.find('}').unwrap_or(rest.len()),
                )
            }
            State::Element => {
                if rest.is_empty() {
                    // `EOF_IN_STRUCT`, which the grammar does not know.
                    return Ok((Some(None), 0));
                }
                if b[0] == b'(' {
                    let spaces = b[1..].iter().take_while(|&&c| c == b' ').count();
                    self.states.push(State::Attribute);
                    if b.get(1 + spaces) == Some(&b',') {
                        return some(sym::ATTRIBUTE_EMPTY, 2 + spaces);
                    }
                    return Ok((None, 1));
                }
                if b[0] == b')' {
                    self.pop();
                    self.pop();
                    return Ok((None, 1));
                }
                Err(self.at)
            }
            State::Attribute => {
                let spaces = b.iter().take_while(|&&c| c == b' ').count();
                match b.first() {
                    Some(b')') => {
                        self.pop();
                        self.pop();
                        Ok((None, 1))
                    }
                    Some(b',') if b.get(1) == Some(&b',') => some(sym::ATTRIBUTE_EMPTY, 2),
                    Some(b',') => Ok((None, 1)),
                    _ if b.get(spaces) == Some(&b'"') && b.get(spaces + 1) == Some(&b'"') => {
                        some(sym::ATTRIBUTE_EMPTY, spaces + 2)
                    }
                    _ if b.get(spaces) == Some(&b'"') => {
                        self.states.push(State::String);
                        Ok((None, spaces + 1))
                    }
                    _ if b.get(spaces) == Some(&b'$') => {
                        self.states.push(State::StringKv);
                        Ok((None, spaces + 1))
                    }
                    Some(_) => some(sym::STR, rest.find(',').unwrap_or(rest.len())),
                    None => Ok((Some(Some(EOF)), 0)),
                }
            }
            State::String => {
                if b.first() == Some(&b'"') {
                    self.pop();
                    return Ok((None, 1));
                }
                some(sym::STR, rest.find('"').unwrap_or(rest.len()))
            }
            State::StringKv => {
                self.states.push(State::StringKvKey);
                some(sym::STR_KEY, rest.find('=').unwrap_or(rest.len()))
            }
            State::StringKvKey => {
                if b.first() == Some(&b'=') {
                    let spaces = b[1..].iter().take_while(|&&c| c == b' ').count();
                    if b.get(1 + spaces) == Some(&b'"') {
                        self.pop();
                        self.states.push(State::StringKvValue);
                        return Ok((None, 2 + spaces));
                    }
                }
                if rest.is_empty() {
                    return Ok((Some(Some(EOF)), 0));
                }
                Err(self.at)
            }
            State::StringKvValue => {
                if b.first() == Some(&b'"') {
                    self.pop();
                    self.pop();
                    return Ok((None, 1));
                }
                if rest.is_empty() {
                    return Ok((Some(Some(EOF)), 0));
                }
                some(sym::STR_VALUE, rest.find('"').unwrap_or(rest.len()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbols(text: &str) -> Vec<Option<u16>> {
        let mut l = Lexer::new(text);
        let mut out = Vec::new();
        for _ in 0..60 {
            let Ok((s, _)) = l.next_token() else {
                out.push(Some(999));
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
            symbols("C4Context\nPerson(a, \"B c\", $tags=\"x\")\n"),
            s(&[
                C4_CONTEXT, NEWLINE, 44, STR, STR, STR_KEY, STR_VALUE, NEWLINE, EOF_TOKEN, EOF
            ])
        );
        // An unquoted last attribute runs to the next comma.
        assert_eq!(
            symbols("C4Context\nPerson(a, b)\n"),
            s(&[C4_CONTEXT, NEWLINE, 44, STR, STR, EOF])
        );
        assert_eq!(symbols("x")[0], Some(999));
        assert_eq!(
            symbols("C4Context\n  direction  TB x\n")[2],
            Some(DIRECTION_TB)
        );
    }
}
