// Ported from @mermaid-js/parser 2.0.1 (the parser mermaid 12.3.0 uses),
// `src/language/radar/radar.langium`, `src/language/radar/tokenBuilder.ts` and
// `src/language/common/common.langium`, with the token order Langium 4 and Chevrotain give
// them.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The radar lexer. Mermaid 12 lexes with Chevrotain: at each position the first token type
//! whose pattern matches wins, in this order: the keywords, longest first (`radar-beta:`,
//! `radar-beta`, which needs `%%`, white space or the end after it, `showLegend`,
//! `graticule`, `curve`, `ticks`, `axis`, `max`, `min`, `:`, `,`, `[`, `]`, `{`, `}`; a
//! keyword that is the start of a longer `ID` gives way to it), then `GRATICULE`
//! (`circle|polygon`), `BOOLEAN` (`true|false`), `ACC_DESCR`, `ACC_TITLE`, `TITLE`, `NUMBER`,
//! `STRING`, `ID`, `NEWLINE`, and the hidden white space, YAML, directives and comments.

use naiad_core::preprocess::is_space;
use naiad_core::v12::langium::{
    acc_descr, acc_title, comment, directive, directive_ends, hspace, string, title, yaml,
};

/// A token's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `radar-beta`.
    Header,
    /// `radar-beta:`.
    HeaderColon,
    /// `axis`.
    Axis,
    /// `curve`.
    Curve,
    /// `showLegend`.
    ShowLegend,
    /// `ticks`.
    Ticks,
    /// `max`.
    Max,
    /// `min`.
    Min,
    /// `graticule`.
    Graticule,
    /// `:`.
    Colon,
    /// `,`.
    Comma,
    /// `[`.
    LBracket,
    /// `]`.
    RBracket,
    /// `{`.
    LBrace,
    /// `}`.
    RBrace,
    /// `circle` or `polygon`.
    GraticuleValue,
    /// `true` or `false`.
    Boolean,
    /// `accDescr: …` or `accDescr { … }`.
    AccDescr,
    /// `accTitle: …`.
    AccTitle,
    /// `title …`.
    Title,
    /// A number: `[0-9]+\.[0-9]+` or an integer, neither followed by `.`.
    Number,
    /// A quoted string.
    Str,
    /// A name: `[\w]([-\w]*\w)?`.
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

const KEYWORDS: &[(&str, Kind)] = &[
    ("showLegend", Kind::ShowLegend),
    ("graticule", Kind::Graticule),
    ("curve", Kind::Curve),
    ("ticks", Kind::Ticks),
    ("axis", Kind::Axis),
    ("max", Kind::Max),
    ("min", Kind::Min),
];

fn word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// `ID`: `/[\w]([-\w]*\w)?/` (ASCII word characters).
fn id(s: &[u8], i: usize) -> Option<usize> {
    if !word(*s.get(i)?) {
        return None;
    }
    let mut j = i + 1;
    while j < s.len() && (word(s[j]) || s[j] == b'-') {
        j += 1;
    }
    while s[j - 1] == b'-' {
        j -= 1;
    }
    Some(j)
}

fn digits(s: &[u8], i: usize) -> usize {
    let mut j = i;
    while j < s.len() && s[j].is_ascii_digit() {
        j += 1;
    }
    j
}

/// `NUMBER`: `/(?:[0-9]+\.[0-9]+(?!\.))|(?:0|[1-9][0-9]*(?!\.))/`, with the regex's
/// backtracking.
fn number(s: &[u8], i: usize) -> Option<usize> {
    let int_end = digits(s, i);
    if int_end == i {
        return None;
    }
    // FLOAT: the whole integer part, a dot, then the longest fraction not followed by a dot.
    if s.get(int_end) == Some(&b'.') {
        let frac_end = digits(s, int_end + 1);
        let frac = frac_end - (int_end + 1);
        if frac >= 1 && s.get(frac_end) != Some(&b'.') {
            return Some(frac_end);
        }
        if frac >= 2 {
            return Some(frac_end - 1);
        }
    }
    // INT: `0` (no lookahead), or the longest run of digits not followed by a dot.
    if s[i] == b'0' {
        return Some(i + 1);
    }
    if s.get(int_end) != Some(&b'.') {
        Some(int_end)
    } else if int_end - i >= 2 {
        Some(int_end - 1)
    } else {
        None
    }
}

/// What matches at `i`: the token (`None` for hidden text) and its end.
fn next(text: &str, i: usize, ends: &[(usize, usize)]) -> Option<(Option<Kind>, usize)> {
    let s = text.as_bytes();
    let rest = &text[i..];
    let longer = |kind: Kind, end: usize| match id(s, i) {
        Some(e) if e > end => (Some(Kind::Id), e),
        _ => (Some(kind), end),
    };
    if rest.starts_with("radar-beta:") {
        return Some((Some(Kind::HeaderColon), i + 11));
    }
    if let Some(after) = rest.strip_prefix("radar-beta")
        && (after.starts_with("%%") || after.chars().next().is_none_or(is_space))
    {
        return Some(longer(Kind::Header, i + 10));
    }
    for &(k, kind) in KEYWORDS {
        if rest.starts_with(k) {
            return Some(longer(kind, i + k.len()));
        }
    }
    let punct = match s[i] {
        b':' => Some(Kind::Colon),
        b',' => Some(Kind::Comma),
        b'[' => Some(Kind::LBracket),
        b']' => Some(Kind::RBracket),
        b'{' => Some(Kind::LBrace),
        b'}' => Some(Kind::RBrace),
        _ => None,
    };
    if let Some(kind) = punct {
        return Some((Some(kind), i + 1));
    }
    for (k, kind) in [
        ("circle", Kind::GraticuleValue),
        ("polygon", Kind::GraticuleValue),
        ("true", Kind::Boolean),
        ("false", Kind::Boolean),
    ] {
        if rest.starts_with(k) {
            return Some((Some(kind), i + k.len()));
        }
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
    if let Some(e) = number(s, i) {
        return Some((Some(Kind::Number), e));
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
    if s[i] == b' ' || s[i] == b'\t' {
        return Some((None, hspace(s, i)));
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

    fn images(text: &str) -> Vec<(Kind, &str)> {
        lex(text)
            .unwrap()
            .into_iter()
            .map(|t| (t.kind, &text[t.span.0..t.span.1]))
            .collect()
    }

    #[test]
    fn lexes_as_chevrotain_does() {
        use Kind::*;
        assert_eq!(
            images("radar-beta axis maxV, circle1, true 1.5 2 01 a-b titlex"),
            [
                (Header, "radar-beta"),
                (Axis, "axis"),
                (Id, "maxV"),
                (Comma, ","),
                (GraticuleValue, "circle"),
                (Number, "1"),
                (Comma, ","),
                (Boolean, "true"),
                (Number, "1.5"),
                (Number, "2"),
                (Number, "0"),
                (Number, "1"),
                (Id, "a-b"),
                (Title, " title"),
                (Id, "x"),
                (Eof, ""),
            ]
        );
    }

    #[test]
    fn numbers_backtrack() {
        fn n(t: &str) -> Option<&str> {
            number(t.as_bytes(), 0).map(|e| &t[..e])
        }
        assert_eq!(n("1.2.3"), None);
        assert_eq!(n("1.23."), Some("1.2"));
        assert_eq!(n("12.5."), Some("1"));
        assert_eq!(n("0.x"), Some("0"));
        assert_eq!(n("7."), None);
        assert_eq!(n("12."), Some("1"));
    }

    #[test]
    fn stray_characters_fail() {
        assert_eq!(lex("radar-beta\n  axis Ä"), Err(LexError { at: 18 }));
        assert_eq!(lex("a."), Err(LexError { at: 1 }));
    }
}
