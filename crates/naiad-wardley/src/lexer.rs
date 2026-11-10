// Ported from @mermaid-js/parser 2.0.1 (the parser mermaid 12.3.0 uses),
// `src/language/wardley/wardley.langium` (as its generated grammar has it) and
// `src/language/common/common.langium`, with the token order Langium 4 and Chevrotain give them.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The wardley lexer. Mermaid 12 lexes with Chevrotain: at each position the first token type
//! whose pattern matches wins, in this order: the keywords `[ , ] @ / ( ) - { }` (`-` gives
//! way to a longer `->`, `-->`, `-.->` or front matter), `WARDLEY_NUMBER`, `ARROW`,
//! `LINK_PORT`, `LINK_ARROW`, `LINK_LABEL`, `STRATEGY`, the `KW_*` words (plain prefixes:
//! `components` lexes as `component` and the name `s`), `NAME_WITH_SPACES`, white space
//! (hidden), `ACC_DESCR`, `ACC_TITLE`, `TITLE`, `INT`, `STRING`, `ID`, `NEWLINE`, and the
//! hidden YAML, directives and comments.

use naiad_core::preprocess::is_space;
use naiad_core::v12::langium::{
    acc_descr, acc_title, comment, directive, directive_ends, hspace, int, string, title, yaml,
};

/// A token's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `[`.
    LBracket,
    /// `,`.
    Comma,
    /// `]`.
    RBracket,
    /// `@`.
    At,
    /// `/`.
    Slash,
    /// `(`.
    LParen,
    /// `)`.
    RParen,
    /// `-`.
    Minus,
    /// `{`.
    LBrace,
    /// `}`.
    RBrace,
    /// `WARDLEY_NUMBER`: `/[0-9]+\.[0-9]+/`.
    Number,
    /// `->`.
    Arrow,
    /// `+<>`, `+>` or `+<`.
    LinkPort,
    /// `-->`, `-.->`, `>`, or `+'label'` with `<>`, `<` or `>`.
    LinkArrow,
    /// `;` and the rest of the line.
    LinkLabel,
    /// `build`, `buy`, `outsource` or `market`.
    Strategy,
    /// `wardley-beta`.
    KwWardley,
    /// `size`.
    KwSize,
    /// `evolution`.
    KwEvolution,
    /// `anchor`.
    KwAnchor,
    /// `component`.
    KwComponent,
    /// `label`.
    KwLabel,
    /// `inertia`.
    KwInertia,
    /// `evolve`.
    KwEvolve,
    /// `pipeline`.
    KwPipeline,
    /// `note`.
    KwNote,
    /// `annotations`.
    KwAnnotations,
    /// `annotation`.
    KwAnnotation,
    /// `accelerator`.
    KwAccelerator,
    /// `deaccelerator`.
    KwDeaccelerator,
    /// `NAME_WITH_SPACES`: words separated by blanks.
    Name,
    /// `accDescr: …` or `accDescr { … }`.
    AccDescr,
    /// `accTitle: …`.
    AccTitle,
    /// `title …`.
    Title,
    /// An integer.
    Int,
    /// A quoted string.
    Str,
    /// `ID`: `/[\w]([-\w]*\w)?/`.
    Id,
    /// A line break.
    Newline,
    /// The end of the text.
    Eof,
}

/// A token: its type and its byte span in the lexed text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    /// The type.
    pub kind: Kind,
    /// Start and end, in bytes.
    pub span: (usize, usize),
}

/// A character no token starts with: Chevrotain reports it and the parse fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexError {
    /// Where the unexpected character is.
    pub at: usize,
}

/// The `KW_*` terminals, in Chevrotain's order.
const WORDS: [(&str, Kind); 14] = [
    ("wardley-beta", Kind::KwWardley),
    ("size", Kind::KwSize),
    ("evolution", Kind::KwEvolution),
    ("anchor", Kind::KwAnchor),
    ("component", Kind::KwComponent),
    ("label", Kind::KwLabel),
    ("inertia", Kind::KwInertia),
    ("evolve", Kind::KwEvolve),
    ("pipeline", Kind::KwPipeline),
    ("note", Kind::KwNote),
    ("annotations", Kind::KwAnnotations),
    ("annotation", Kind::KwAnnotation),
    ("accelerator", Kind::KwAccelerator),
    ("deaccelerator", Kind::KwDeaccelerator),
];

/// `STRATEGY`, the first alternative that matches.
pub const STRATEGIES: [&str; 4] = ["build", "buy", "outsource", "market"];

fn digits(s: &[u8], mut i: usize) -> usize {
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
    }
    i
}

/// `/[0-9]+\.[0-9]+/`.
fn number(s: &[u8], i: usize) -> Option<usize> {
    let j = digits(s, i);
    if j == i || s.get(j) != Some(&b'.') {
        return None;
    }
    let k = digits(s, j + 1);
    (k > j + 1).then_some(k)
}

/// `LINK_ARROW`: `-->`, `-.->`, `>`, `/\+'[^']*'<>/`, `/\+'[^']*'</` or `/\+'[^']*'>/`.
fn link_arrow(text: &str, i: usize) -> Option<usize> {
    let rest = &text[i..];
    if rest.starts_with("-->") {
        return Some(i + 3);
    }
    if rest.starts_with("-.->") {
        return Some(i + 4);
    }
    if rest.starts_with('>') {
        return Some(i + 1);
    }
    let body = rest.strip_prefix("+'")?;
    let close = i + 2 + body.find('\'')? + 1;
    let after = &text[close..];
    if after.starts_with("<>") {
        Some(close + 2)
    } else if after.starts_with('<') || after.starts_with('>') {
        Some(close + 1)
    } else {
        None
    }
}

/// `[A-Za-z0-9_()&]|-(?!>)`, repeated from `j`.
fn word(s: &[u8], mut j: usize) -> usize {
    while j < s.len() {
        let c = s[j];
        let plain = c.is_ascii_alphanumeric() || matches!(c, b'_' | b'(' | b')' | b'&');
        if !plain && (c != b'-' || s.get(j + 1) == Some(&b'>')) {
            break;
        }
        j += 1;
    }
    j
}

/// `NAME_WITH_SPACES`: `/(?!title\s|accTitle|accDescr)[A-Za-z](?:[A-Za-z0-9_()&]|-(?!>))*
/// (?:[ \t]+[A-Za-z(](?:[A-Za-z0-9_()&]|-(?!>))*)*/`.
fn name(text: &str, i: usize) -> Option<usize> {
    let s = text.as_bytes();
    if !s[i].is_ascii_alphabetic() {
        return None;
    }
    let rest = &text[i..];
    if rest.starts_with("accTitle") || rest.starts_with("accDescr") {
        return None;
    }
    if let Some(after) = rest.strip_prefix("title")
        && after.chars().next().is_some_and(is_space)
    {
        return None;
    }
    let mut j = word(s, i + 1);
    loop {
        let k = hspace(s, j);
        if k > j && k < s.len() && (s[k].is_ascii_alphabetic() || s[k] == b'(') {
            j = word(s, k + 1);
        } else {
            return Some(j);
        }
    }
}

/// `ID`: `/[\w]([-\w]*\w)?/`.
fn id(s: &[u8], i: usize) -> Option<usize> {
    let w = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    if !w(s[i]) {
        return None;
    }
    let mut end = i + 1;
    let mut j = i + 1;
    while j < s.len() && (w(s[j]) || s[j] == b'-') {
        j += 1;
        if w(s[j - 1]) {
            end = j;
        }
    }
    Some(end)
}

/// What matches at `i`: the token (`None` for hidden text) and its end.
fn next(text: &str, i: usize, ends: &[(usize, usize)]) -> Option<(Option<Kind>, usize)> {
    let s = text.as_bytes();
    let rest = &text[i..];
    let single = match s[i] {
        b'[' => Some(Kind::LBracket),
        b',' => Some(Kind::Comma),
        b']' => Some(Kind::RBracket),
        b'@' => Some(Kind::At),
        b'/' => Some(Kind::Slash),
        b'(' => Some(Kind::LParen),
        b')' => Some(Kind::RParen),
        b'{' => Some(Kind::LBrace),
        b'}' => Some(Kind::RBrace),
        _ => None,
    };
    if let Some(kind) = single {
        return Some((Some(kind), i + 1));
    }
    if s[i] == b'-' {
        // The keyword's longer alternatives, the first that matches more: `ARROW`,
        // `LINK_ARROW`, `YAML`.
        if rest.starts_with("->") {
            return Some((Some(Kind::Arrow), i + 2));
        }
        if let Some(e) = link_arrow(text, i) {
            return Some((Some(Kind::LinkArrow), e));
        }
        if let Some(e) = yaml(text, i) {
            return Some((None, e));
        }
        return Some((Some(Kind::Minus), i + 1));
    }
    if let Some(e) = number(s, i) {
        return Some((Some(Kind::Number), e));
    }
    for port in ["+<>", "+>", "+<"] {
        if rest.starts_with(port) {
            return Some((Some(Kind::LinkPort), i + port.len()));
        }
    }
    if let Some(e) = link_arrow(text, i) {
        return Some((Some(Kind::LinkArrow), e));
    }
    if s[i] == b';' {
        let mut e = i + 1;
        while e < s.len() && s[e] != b'\n' && s[e] != b'\r' {
            e += 1;
        }
        if e > i + 1 {
            return Some((Some(Kind::LinkLabel), e));
        }
    }
    if let Some(st) = STRATEGIES.iter().find(|st| rest.starts_with(**st)) {
        return Some((Some(Kind::Strategy), i + st.len()));
    }
    if let Some((w, kind)) = WORDS.iter().find(|(w, _)| rest.starts_with(*w)) {
        return Some((Some(*kind), i + w.len()));
    }
    if let Some(e) = name(text, i) {
        return Some((Some(Kind::Name), e));
    }
    if s[i] == b' ' || s[i] == b'\t' {
        return Some((None, hspace(s, i)));
    }
    if let Some(e) = acc_descr(text, i) {
        return Some((Some(Kind::AccDescr), e));
    }
    if let Some(e) = acc_title(s, i) {
        return Some((Some(Kind::AccTitle), e));
    }
    if let Some(e) = title(s, i) {
        return Some((Some(Kind::Title), e));
    }
    if let Some(e) = int(s, i) {
        return Some((Some(Kind::Int), e));
    }
    if let Some(e) = string(text, i) {
        return Some((Some(Kind::Str), e));
    }
    if let Some(e) = id(s, i) {
        return Some((Some(Kind::Id), e));
    }
    if s[i] == b'\n' {
        return Some((Some(Kind::Newline), i + 1));
    }
    if s[i] == b'\r' && s.get(i + 1) == Some(&b'\n') {
        return Some((Some(Kind::Newline), i + 2));
    }
    if let Some(e) = yaml(text, i) {
        return Some((None, e));
    }
    if let Some(e) = directive(text, i, ends) {
        return Some((None, e));
    }
    comment(s, i).map(|e| (None, e))
}

/// Lexes `text`, ending with [`Kind::Eof`]. Fails at the first character no token matches.
pub fn lex(text: &str) -> Result<Vec<Token>, LexError> {
    let ends = directive_ends(text);
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let (kind, end) = next(text, i, &ends).ok_or(LexError { at: i })?;
        if let Some(kind) = kind {
            tokens.push(Token {
                kind,
                span: (i, end),
            });
        }
        i = end;
    }
    tokens.push(Token {
        kind: Kind::Eof,
        span: (text.len(), text.len()),
    });
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<Kind> {
        lex(text).unwrap().into_iter().map(|t| t.kind).collect()
    }

    fn images(text: &str) -> Vec<&str> {
        lex(text)
            .unwrap()
            .into_iter()
            .map(|t| &text[t.span.0..t.span.1])
            .collect()
    }

    #[test]
    fn lexes() {
        use Kind::*;
        assert_eq!(
            kinds("wardley-beta\ncomponent Cup of Tea [0.79, 0.61] label [-19, 4] (build)\n"),
            [
                KwWardley,
                Newline,
                KwComponent,
                Name,
                LBracket,
                Number,
                Comma,
                Number,
                RBracket,
                KwLabel,
                LBracket,
                Minus,
                Int,
                Comma,
                Int,
                RBracket,
                LParen,
                Strategy,
                RParen,
                Newline,
                Eof
            ]
        );
        assert_eq!(
            images("A +<> B ; x\nA +'fast'<> B\nA-->B\nC -.-> D\n"),
            [
                "A",
                "+<>",
                "B",
                "; x",
                "\n",
                "A",
                "+'fast'<>",
                "B",
                "\n",
                "A-",
                "->",
                "B",
                "\n",
                "C",
                "-.->",
                "D",
                "\n",
                ""
            ]
        );
        assert_eq!(images("buyer notes"), ["buy", "er notes", ""]);
        assert_eq!(
            images("title\naccDescription _x-"),
            ["title", "\n", "accDescription", "_x", "-", ""]
        );
        assert_eq!(images("12 1.5"), ["12", "1.5", ""]);
        assert!(lex("A . B").is_err());
        assert!(lex("12.x").is_err());
    }
}
