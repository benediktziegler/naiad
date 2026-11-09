// Ported from mermaid 12.3.0, `src/diagrams/block/parser/block.jison` (its lexer, as jison
// generates it: the rules of the current start condition tried in order, the first match wins,
// case-sensitive).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The block lexer: one token at a time, as the parser asks for them.

use naiad_core::preprocess::is_space;
use naiad_core::v12::jison::EOF;

/// Token numbers (the grammar's symbols).
pub mod sym {
    /// `block-beta`, `block`.
    pub const BLOCK_DIAGRAM_KEY: u16 = 10;
    /// A link without a label (`-->`, `==>`, `-.->`, `~~~`), or the end of a labelled one.
    pub const LINK: u16 = 15;
    /// The start of a labelled link (`--`, `==`, `-.`).
    pub const START_LINK: u16 = 16;
    /// The `"` opening a link's label.
    pub const LINK_LABEL: u16 = 17;
    /// A string's content.
    pub const STR: u16 = 18;
    /// `space` or `space:<n>`.
    pub const SPACE_BLOCK: u16 = 21;
    /// `:<n>` after a node.
    pub const SIZE: u16 = 27;
    /// `columns <n>` or `columns auto`.
    pub const COLUMNS: u16 = 28;
    /// `block:`.
    pub const ID_BLOCK: u16 = 29;
    /// `end`.
    pub const END: u16 = 30;
    /// A node id.
    pub const NODE_ID: u16 = 31;
    /// A block arrow's direction.
    pub const DIR: u16 = 34;
    /// A node shape's start (`[`, `((`, …).
    pub const NODE_DSTART: u16 = 35;
    /// A node shape's end (`]`, `))`, …).
    pub const NODE_DEND: u16 = 36;
    /// `<[`.
    pub const BLOCK_ARROW_START: u16 = 37;
    /// `)` after a block arrow's directions.
    pub const BLOCK_ARROW_END: u16 = 38;
    /// `classDef`.
    pub const CLASSDEF: u16 = 39;
    /// A class definition's name.
    pub const CLASSDEF_ID: u16 = 40;
    /// A class definition's styles.
    pub const CLASSDEF_STYLEOPTS: u16 = 41;
    /// `default`.
    pub const DEFAULT: u16 = 42;
    /// `class`.
    pub const CLASS: u16 = 43;
    /// The ids of a `class` statement.
    pub const CLASSENTITY_IDS: u16 = 44;
    /// The class of a `class` statement.
    pub const STYLECLASS: u16 = 45;
    /// `style`.
    pub const STYLE: u16 = 46;
    /// The ids of a `style` statement.
    pub const STYLE_ENTITY_IDS: u16 = 47;
    /// The styles of a `style` statement.
    pub const STYLE_DEFINITION_DATA: u16 = 48;
    /// The end of the text (before jison's own end of input).
    pub const EOF_TOKEN: u16 = 8;
}

/// A token: its text (as the lexer's action leaves it) and its byte span in the lexed text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// The token's text.
    pub text: String,
    /// Start.
    pub start: usize,
    /// End.
    pub end: usize,
}

/// The lexer could not read the text at this byte offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexError(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Initial,
    StyleDefinition,
    StyleStmnt,
    ClassDefId,
    ClassDef,
    ClassStyle,
    Class,
    LLabel,
    ArrowDir,
    BlockArrow,
    Node,
    MdString,
    String,
    AccDescrMultiline,
    AccDescr,
    AccTitle,
}

/// What a rule's action does with its match.
enum Out {
    /// Returns a token the grammar knows.
    Token(u16),
    /// Returns a token the grammar does not know (the parser rejects it).
    Unknown,
    /// Returns nothing: the lexer reads on.
    Skip,
}

/// jison's lexer over the block rules.
pub struct Lexer<'a> {
    text: &'a str,
    at: usize,
    states: Vec<State>,
    done: bool,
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

    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn push(&mut self, s: State) {
        self.states.push(s);
    }

    /// jison's `popState`: never pops the initial condition.
    fn pop(&mut self) {
        if self.states.len() > 1 {
            self.states.pop();
        }
    }

    /// The next token: its symbol (`None` for a token the grammar does not know) and its text.
    ///
    /// # Errors
    ///
    /// When no rule of the current condition matches.
    pub fn next_token(&mut self) -> Result<(Option<u16>, Token), LexError> {
        loop {
            let start = self.at;
            if self.done {
                return Ok((Some(EOF), self.token(start, start, None)));
            }
            if self.rest().is_empty() {
                self.done = true;
            }
            let Some((len, out, text)) = self.rule() else {
                if self.rest().is_empty() {
                    return Ok((Some(EOF), self.token(start, start, None)));
                }
                return Err(LexError(start));
            };
            self.at = start + len;
            match out {
                Out::Skip => {}
                Out::Token(s) => return Ok((Some(s), self.token(start, start + len, text))),
                Out::Unknown => return Ok((None, self.token(start, start + len, text))),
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

    /// Tries the current condition's rules in order and runs the first one that matches: its
    /// length, what it returns and the text it leaves (when it rewrites `yytext`).
    fn rule(&mut self) -> Option<(usize, Out, Option<String>)> {
        use Out::{Skip, Token as T, Unknown};
        use sym::*;
        let r = self.rest();
        let state = *self.states.last().expect("never empty");
        match state {
            State::Initial => self.initial(r),
            State::String => {
                if r.starts_with('"') {
                    self.pop();
                    Some((1, Skip, None))
                } else {
                    Some((r.find('"').unwrap_or(r.len()), T(STR), None))
                }
            }
            State::MdString => {
                let n = r.find(['`', '"']).unwrap_or(r.len());
                if n > 0 {
                    Some((n, Unknown, None))
                } else if r.starts_with("`\"") {
                    self.pop();
                    Some((2, Skip, None))
                } else {
                    None
                }
            }
            State::Node => {
                const ENDS: [&str; 17] = [
                    "(((", ")))", "))", "}}", "}", "(-", "-)", "((", "]]", "(", "])", "\\]", "/]",
                    ")]", ")", "]>", "]",
                ];
                if let Some(e) = ENDS.iter().find(|e| r.starts_with(**e)) {
                    self.pop();
                    Some((e.len(), T(NODE_DEND), None))
                } else if r.starts_with("\"`") {
                    self.push(State::MdString);
                    Some((2, Skip, None))
                } else if r.starts_with('"') {
                    self.push(State::String);
                    Some((1, Skip, None))
                } else {
                    None
                }
            }
            State::BlockArrow => {
                if r.starts_with("\"`") {
                    self.push(State::MdString);
                    Some((2, Skip, None))
                } else if r.starts_with('"') {
                    self.push(State::String);
                    Some((1, Skip, None))
                } else if let Some(rest) = r.strip_prefix("]>") {
                    // `\]>\s*\(`
                    let sp = space_len(rest);
                    if rest[sp..].starts_with('(') {
                        self.push(State::ArrowDir);
                        Some((2 + sp + 1, Skip, None))
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            State::ArrowDir => {
                for dir in ["right", "left", "x", "y", "up", "down"] {
                    // `,?\s*<dir>\s*`
                    let mut n = usize::from(r.starts_with(','));
                    n += space_len(&r[n..]);
                    if r[n..].starts_with(dir) {
                        n += dir.len();
                        n += space_len(&r[n..]);
                        let text = &r[..n];
                        // `replace(/^,\s*/, '')`
                        let t = match text.strip_prefix(',') {
                            Some(t) => &t[space_len(t)..],
                            None => text,
                        };
                        return Some((n, T(DIR), Some(t.to_owned())));
                    }
                }
                if let Some(rest) = r.strip_prefix(')') {
                    let n = 1 + space_len(rest);
                    self.pop();
                    self.pop();
                    return Some((n, T(BLOCK_ARROW_END), Some("]>".to_owned())));
                }
                None
            }
            State::LLabel => {
                if r.starts_with("\"`") {
                    self.push(State::MdString);
                    Some((2, Skip, None))
                } else if r.starts_with('"') {
                    self.push(State::String);
                    Some((1, T(LINK_LABEL), None))
                } else if let Some(n) = full_link(r) {
                    self.pop();
                    Some((n, T(LINK), None))
                } else {
                    None
                }
            }
            State::ClassDef => {
                // `DEFAULT\s+`, then `\w+\s+`.
                if r.starts_with("DEFAULT") && space_len(&r[7..]) > 0 {
                    let n = 7 + space_len(&r[7..]);
                    self.pop();
                    self.push(State::ClassDefId);
                    return Some((n, Unknown, None));
                }
                let w = r.bytes().take_while(|&b| word(b)).count();
                let sp = space_len(&r[w..]);
                if w > 0 && sp > 0 {
                    self.pop();
                    self.push(State::ClassDefId);
                    Some((w + sp, T(CLASSDEF_ID), None))
                } else {
                    None
                }
            }
            State::ClassDefId | State::ClassStyle | State::StyleDefinition => {
                let n = r.find('\n').unwrap_or(r.len());
                self.pop();
                let s = match state {
                    State::ClassDefId => CLASSDEF_STYLEOPTS,
                    State::ClassStyle => STYLECLASS,
                    _ => STYLE_DEFINITION_DATA,
                };
                Some((n, T(s), None))
            }
            State::Class | State::StyleStmnt => {
                let n = id_list(r)?;
                self.pop();
                if state == State::Class {
                    self.push(State::ClassStyle);
                    Some((n, T(CLASSENTITY_IDS), None))
                } else {
                    self.push(State::StyleDefinition);
                    Some((n, T(STYLE_ENTITY_IDS), None))
                }
            }
            State::AccTitle | State::AccDescr => {
                let n = r.find('\n').unwrap_or(r.len());
                self.pop();
                Some((n, Unknown, None))
            }
            State::AccDescrMultiline => {
                if r.starts_with('}') {
                    self.pop();
                    Some((1, Skip, None))
                } else {
                    Some((r.find('}').unwrap_or(r.len()), Unknown, None))
                }
            }
        }
    }

    fn initial(&mut self, r: &str) -> Option<(usize, Out, Option<String>)> {
        use Out::{Skip, Token as T, Unknown};
        use sym::*;
        // 0 `block-beta\b`, 1 `block:`, 2 `block\b`.
        if keyword(r, "block-beta") {
            return Some((10, T(BLOCK_DIAGRAM_KEY), None));
        }
        if r.starts_with("block:") {
            return Some((6, T(ID_BLOCK), None));
        }
        if keyword(r, "block") {
            return Some((5, T(BLOCK_DIAGRAM_KEY), None));
        }
        // 3 `[\s]+` (it also takes every line break, so 4 and 5 never match).
        let sp = space_len(r);
        if sp > 0 {
            return Some((sp, Skip, None));
        }
        // 6 `columns\s+auto\b`, 7 `columns\s+[\d]+`.
        if let Some(rest) = r.strip_prefix("columns") {
            let sp = space_len(rest);
            if sp > 0 {
                if keyword(&rest[sp..], "auto") {
                    return Some((7 + sp + 4, T(COLUMNS), Some("-1".to_owned())));
                }
                let d = digits(&rest[sp..]);
                if d > 0 {
                    let text = rest[sp..sp + d].to_owned();
                    return Some((7 + sp + d, T(COLUMNS), Some(text)));
                }
            }
        }
        // 8 `["][`]`, 11 `["]`.
        if r.starts_with("\"`") {
            self.push(State::MdString);
            return Some((2, Skip, None));
        }
        if r.starts_with('"') {
            self.push(State::String);
            return Some((1, Skip, None));
        }
        // 14 `space[:]\d+`, 15 `space\b`.
        if let Some(rest) = r.strip_prefix("space:") {
            let d = digits(rest);
            if d > 0 {
                return Some((6 + d, T(SPACE_BLOCK), Some(rest[..d].to_owned())));
            }
        }
        if keyword(r, "space") {
            return Some((5, T(SPACE_BLOCK), Some("1".to_owned())));
        }
        // 16 `default\b`, 17 `linkStyle\b`, 18 `interpolate\b`.
        if keyword(r, "default") {
            return Some((7, T(DEFAULT), None));
        }
        if keyword(r, "linkStyle") {
            return Some((9, Unknown, None));
        }
        if keyword(r, "interpolate") {
            return Some((11, Unknown, None));
        }
        // 19 `classDef\s+`, 23 `class\s+`, 26 `style\s+`.
        for (kw, state, s) in [
            ("classDef", State::ClassDef, CLASSDEF),
            ("class", State::Class, CLASS),
            ("style", State::StyleStmnt, STYLE),
        ] {
            if let Some(rest) = r.strip_prefix(kw) {
                let sp = space_len(rest);
                if sp > 0 {
                    self.push(state);
                    return Some((kw.len() + sp, T(s), None));
                }
            }
        }
        // 29 `accTitle\s*:\s*`, 31 `accDescr\s*:\s*`, 33 `accDescr\s*\{\s*`.
        if let Some(rest) = r.strip_prefix("accTitle") {
            let a = space_len(rest);
            if rest[a..].starts_with(':') {
                let b = space_len(&rest[a + 1..]);
                self.push(State::AccTitle);
                return Some((8 + a + 1 + b, Unknown, None));
            }
        }
        if let Some(rest) = r.strip_prefix("accDescr") {
            let a = space_len(rest);
            if rest[a..].starts_with(':') {
                let b = space_len(&rest[a + 1..]);
                self.push(State::AccDescr);
                return Some((8 + a + 1 + b, Unknown, None));
            }
            if rest[a..].starts_with('{') {
                let b = space_len(&rest[a + 1..]);
                self.push(State::AccDescrMultiline);
                return Some((8 + a + 1 + b, Skip, None));
            }
        }
        // 36 `end\b\s*`.
        if keyword(r, "end") {
            return Some((3 + space_len(&r[3..]), T(END), None));
        }
        // 54–72: a node shape's start; 73 `<[`.
        const STARTS: [&str; 19] = [
            "-)", "(-", "))", ")", "(((", "((", "{{", "{", ">", "([", "(", "[[", "[|", "[(", ")))",
            "[\\", "[/", "[\\", "[",
        ];
        if let Some(s) = STARTS.iter().find(|s| r.starts_with(**s)) {
            self.push(State::Node);
            return Some((s.len(), T(NODE_DSTART), None));
        }
        if r.starts_with("<[") {
            self.push(State::BlockArrow);
            return Some((2, T(BLOCK_ARROW_START), None));
        }
        // 74 `[^\(\[\n\-\)\{\}\s\<\>:=]+`.
        let id: usize = r
            .chars()
            .take_while(|&c| {
                !matches!(
                    c,
                    '(' | '[' | '\n' | '-' | ')' | '{' | '}' | '<' | '>' | ':' | '='
                ) && !is_space(c)
            })
            .map(char::len_utf8)
            .sum();
        if id > 0 {
            return Some((id, T(NODE_ID), None));
        }
        // 75 `$`.
        if r.is_empty() {
            return Some((0, T(EOF_TOKEN), None));
        }
        // 92–95: a link; 96–98: the start of a labelled one.
        if let Some(n) = full_link(r) {
            return Some((n, T(LINK), None));
        }
        if let Some(n) = squiggle(r) {
            return Some((n, T(LINK), None));
        }
        if let Some(n) = start_link(r) {
            self.push(State::LLabel);
            return Some((n, T(START_LINK), None));
        }
        // 104 `:\d+`.
        if let Some(rest) = r.strip_prefix(':') {
            let d = digits(rest);
            if d > 0 {
                return Some((1 + d, T(SIZE), Some(rest[..d].to_owned())));
            }
        }
        None
    }
}

/// `\s*` at the start of `s`: its length in bytes.
fn space_len(s: &str) -> usize {
    s.chars()
        .take_while(|&c| is_space(c))
        .map(char::len_utf8)
        .sum()
}

/// `\d*` at the start of `s`.
fn digits(s: &str) -> usize {
    s.bytes().take_while(u8::is_ascii_digit).count()
}

/// `<keyword>\b` at the start of `s`.
fn keyword(s: &str, kw: &str) -> bool {
    s.starts_with(kw) && {
        let last = kw.as_bytes()[kw.len() - 1];
        let next = s.as_bytes().get(kw.len()).copied();
        // A boundary between the keyword's last character and the next one.
        word(last) != next.is_some_and(word)
    }
}

/// `(\w+)+((,\s*\w+)*)` at the start of `s`.
fn id_list(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut n = b.iter().take_while(|&&c| word(c)).count();
    if n == 0 {
        return None;
    }
    loop {
        if b.get(n) != Some(&b',') {
            break;
        }
        let sp = space_len(&s[n + 1..]);
        let w = b[n + 1 + sp..].iter().take_while(|&&c| word(c)).count();
        if w == 0 {
            break;
        }
        n += 1 + sp + w;
    }
    Some(n)
}

/// `[xo<]?` at the start of `s`.
fn head(s: &str) -> usize {
    usize::from(s.starts_with(['x', 'o', '<']))
}

/// Rules 92–94 (and 101–103 in a label): `\s*[xo<]?--+[-xo>]\s*`, `\s*[xo<]?==+[=xo>]\s*`,
/// `\s*[xo<]?-?\.+-[xo>]?\s*`, the first that matches.
fn full_link(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let lead = space_len(s);
    let h = lead + head(&s[lead..]);
    let tail = |n: usize| n + space_len(&s[n..]);
    // `--+[-xo>]` and `==+[=xo>]`: the run backs off one character when nothing follows it.
    for (c, ends) in [(b'-', b"-xo>"), (b'=', b"=xo>")] {
        let run = b[h..].iter().take_while(|&&x| x == c).count();
        if run >= 2 {
            if b.get(h + run).is_some_and(|x| ends.contains(x)) {
                return Some(tail(h + run + 1));
            }
            if run >= 3 {
                // The last character of the run is the end.
                return Some(tail(h + run));
            }
        }
    }
    // `-?\.+-[xo>]?`
    let mut n = h;
    if b.get(n) == Some(&b'-') {
        n += 1;
    }
    let dots = b[n..].iter().take_while(|&&x| x == b'.').count();
    let try_from = |n: usize, dots: usize| -> Option<usize> {
        if dots == 0 || b.get(n + dots) != Some(&b'-') {
            return None;
        }
        let mut m = n + dots + 1;
        if b.get(m).is_some_and(|x| b"xo>".contains(x)) {
            m += 1;
        }
        Some(tail(m))
    };
    if let Some(m) = try_from(n, dots) {
        return Some(m);
    }
    // Without the optional `-`, when it was taken: the regex backtracks to it.
    if n > h {
        let dots = b[h..].iter().take_while(|&&x| x == b'.').count();
        return try_from(h, dots);
    }
    None
}

/// Rule 95: `\s*~~[\~]+\s*`.
fn squiggle(s: &str) -> Option<usize> {
    let lead = space_len(s);
    let run = s.as_bytes()[lead..]
        .iter()
        .take_while(|&&x| x == b'~')
        .count();
    (run >= 3).then(|| lead + run + space_len(&s[lead + run..]))
}

/// Rules 96–98: `\s*[xo<]?--\s*`, `\s*[xo<]?==\s*`, `\s*[xo<]?-\.\s*`.
fn start_link(s: &str) -> Option<usize> {
    let lead = space_len(s);
    let h = lead + head(&s[lead..]);
    for op in ["--", "==", "-."] {
        if s[h..].starts_with(op) {
            let n = h + 2;
            return Some(n + space_len(&s[n..]));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lex(text: &str) -> Vec<(Option<u16>, String)> {
        let mut l = Lexer::new(text);
        let mut out = Vec::new();
        for _ in 0..60 {
            match l.next_token() {
                Ok((s, t)) => {
                    out.push((s, t.text));
                    if s == Some(EOF) {
                        break;
                    }
                }
                Err(_) => {
                    out.push((Some(0), String::new()));
                    break;
                }
            }
        }
        out
    }

    #[test]
    fn lexes_as_jison_does() {
        use sym::*;
        let t = lex("block-beta\ncolumns 3\na[\"A\"]:2 --> b\nspace:2\nblock:g\nend\n");
        let syms: Vec<_> = t.iter().map(|(s, _)| s.unwrap()).collect();
        assert_eq!(
            syms,
            [
                BLOCK_DIAGRAM_KEY,
                COLUMNS,
                NODE_ID,
                NODE_DSTART,
                STR,
                NODE_DEND,
                SIZE,
                LINK,
                NODE_ID,
                SPACE_BLOCK,
                ID_BLOCK,
                NODE_ID,
                END,
                EOF_TOKEN,
                EOF
            ]
        );
        assert_eq!(t[1].1, "3");
        assert_eq!(t[6].1, "2");
        assert_eq!(t[7].1, "--> ");
        assert_eq!(t[9].1, "2");
    }

    #[test]
    fn links() {
        assert_eq!(full_link("-->"), Some(3));
        assert_eq!(full_link("---"), Some(3));
        assert_eq!(full_link("--"), None);
        assert_eq!(full_link("x--o "), Some(5));
        assert_eq!(full_link("==>"), Some(3));
        assert_eq!(full_link("-.->"), Some(4));
        assert_eq!(full_link("..-"), Some(3));
        assert_eq!(full_link("-.-"), Some(3));
        assert_eq!(full_link("-..-x"), Some(5));
        assert_eq!(start_link("-- "), Some(3));
        assert_eq!(squiggle("~~~"), Some(3));
    }

    #[test]
    fn arrows_and_dirs() {
        let t = lex("block\nr<[\"A\"]>(right, up)\n");
        let texts: Vec<_> = t.iter().map(|(_, s)| s.as_str()).collect();
        assert_eq!(texts[2..8], ["<[", "A", "right", "up", "]>", ""]);
    }
}
