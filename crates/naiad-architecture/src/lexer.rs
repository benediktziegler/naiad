// Ported from @mermaid-js/parser 2.0.1 (the parser mermaid 12.3.0 uses),
// `src/language/architecture/architecture.langium`, `src/language/architecture/tokenBuilder.ts`
// and `src/language/common/common.langium`, with the token order Langium 4 and Chevrotain give
// them.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The architecture lexer. Mermaid 12 lexes with Chevrotain: at each position the first token
//! type whose pattern matches wins (not the longest), in this order: the keywords, longest
//! first (`architecture-beta`, `junction`, `service`, `column`, `group`, `align`, `row`, `--`,
//! `in`, `:`, `-`; a word keyword that is the start of a longer `ID` gives way to it, and `--`
//! and `-` give way to front matter), then `ARROW_DIRECTION` (one of `L`, `R`, `T`, `B`, so a
//! name such as `Lambda` lexes as `L` and `ambda`), `ARROW_GROUP` (`{group}`), `ARROW_INTO`
//! (`<` or `>`), `ACC_DESCR`, `ACC_TITLE`, `TITLE`, `STRING`, `ID`, `NEWLINE`, the hidden white
//! space, YAML, directives and comments, `ARCH_ICON` (`(name)`) and `ARCH_TITLE` (`[text]`).

use naiad_core::v12::langium::{
    acc_descr, acc_title, comment, directive, directive_ends, hspace, string, title, yaml,
};

/// A token's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `architecture-beta`.
    Header,
    /// `junction`.
    Junction,
    /// `service`.
    Service,
    /// `column`.
    Column,
    /// `group`.
    Group,
    /// `align`.
    Align,
    /// `row`.
    Row,
    /// `--`.
    DoubleDash,
    /// `in`.
    In,
    /// `:`.
    Colon,
    /// `-`.
    Dash,
    /// `L`, `R`, `T` or `B`.
    Direction,
    /// `{group}`.
    ArrowGroup,
    /// `<` or `>`.
    ArrowInto,
    /// `accDescr: …` or `accDescr { … }`.
    AccDescr,
    /// `accTitle: …`.
    AccTitle,
    /// `title …`.
    Title,
    /// A quoted string.
    Str,
    /// A name: `[\w]([-\w]*\w)?`.
    Id,
    /// A line break.
    Newline,
    /// `(name)`: an icon.
    Icon,
    /// `[text]`: a title.
    ArchTitle,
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

const WORDS: &[(&str, Kind)] = &[
    ("architecture-beta", Kind::Header),
    ("junction", Kind::Junction),
    ("service", Kind::Service),
    ("column", Kind::Column),
    ("group", Kind::Group),
    ("align", Kind::Align),
    ("row", Kind::Row),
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

/// `ARCH_ICON`: `/\([\w-:]+\)/`.
fn icon(s: &[u8], i: usize) -> Option<usize> {
    if s.get(i) != Some(&b'(') {
        return None;
    }
    let mut j = i + 1;
    while j < s.len() && (word(s[j]) || s[j] == b'-' || s[j] == b':') {
        j += 1;
    }
    (j > i + 1 && s.get(j) == Some(&b')')).then_some(j + 1)
}

/// `ARCH_TITLE`: `/\[(?:"([^"\\]|\\.)*"|'([^'\\]|\\.)*'|[^\[\]\r\n]+)\]/`, with the regex's
/// backtracking from a quoted string to the plain text.
fn arch_title(text: &str, i: usize) -> Option<usize> {
    let s = text.as_bytes();
    if s.get(i) != Some(&b'[') {
        return None;
    }
    if let Some(e) = string(text, i + 1)
        && s.get(e) == Some(&b']')
    {
        return Some(e + 1);
    }
    let mut j = i + 1;
    while j < s.len() && !matches!(s[j], b'[' | b']' | b'\r' | b'\n') {
        j += 1;
    }
    (j > i + 1 && s.get(j) == Some(&b']')).then_some(j + 1)
}

/// What matches at `i`: the token (`None` for hidden text) and its end.
fn next(text: &str, i: usize, ends: &[(usize, usize)]) -> Option<(Option<Kind>, usize)> {
    let s = text.as_bytes();
    let rest = &text[i..];
    for &(k, kind) in WORDS {
        if rest.starts_with(k) {
            let end = i + k.len();
            return Some(match id(s, i) {
                Some(e) if e > end => (Some(Kind::Id), e),
                _ => (Some(kind), end),
            });
        }
    }
    if rest.starts_with('-') {
        if let Some(e) = yaml(text, i) {
            return Some((None, e));
        }
        return Some(if rest.starts_with("--") {
            (Some(Kind::DoubleDash), i + 2)
        } else {
            (Some(Kind::Dash), i + 1)
        });
    }
    if rest.starts_with("in") {
        return Some(match id(s, i) {
            Some(e) if e > i + 2 => (Some(Kind::Id), e),
            _ => (Some(Kind::In), i + 2),
        });
    }
    match s[i] {
        b':' => return Some((Some(Kind::Colon), i + 1)),
        b'L' | b'R' | b'T' | b'B' => return Some((Some(Kind::Direction), i + 1)),
        b'<' | b'>' => return Some((Some(Kind::ArrowInto), i + 1)),
        _ => {}
    }
    if rest.starts_with("{group}") {
        return Some((Some(Kind::ArrowGroup), i + 7));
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
    if let Some(e) = comment(s, i) {
        return Some((None, e));
    }
    if let Some(e) = icon(s, i) {
        return Some((Some(Kind::Icon), e));
    }
    arch_title(text, i).map(|e| (Some(Kind::ArchTitle), e))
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
            images("service Lambda(server)[A] in Top"),
            [
                (Service, "service"),
                (Direction, "L"),
                (Id, "ambda"),
                (Icon, "(server)"),
                (ArchTitle, "[A]"),
                (In, "in"),
                (Direction, "T"),
                (Id, "op"),
                (Eof, ""),
            ]
        );
        assert_eq!(
            images("a{group}:L <-[x]-> R:b"),
            [
                (Id, "a"),
                (ArrowGroup, "{group}"),
                (Colon, ":"),
                (Direction, "L"),
                (ArrowInto, "<"),
                (Dash, "-"),
                (ArchTitle, "[x]"),
                (Dash, "-"),
                (ArrowInto, ">"),
                (Direction, "R"),
                (Colon, ":"),
                (Id, "b"),
                (Eof, ""),
            ]
        );
        assert_eq!(
            images("titleX inX in"),
            [
                (Title, "title"),
                (Id, "X"),
                (Id, "inX"),
                (In, "in"),
                (Eof, "")
            ]
        );
    }

    #[test]
    fn titles_backtrack_to_plain_text() {
        fn t(s: &str) -> Option<&str> {
            arch_title(s, 0).map(|e| &s[..e])
        }
        assert_eq!(t(r#"["a"]"#), Some(r#"["a"]"#));
        assert_eq!(t(r#"["a"b]"#), Some(r#"["a"b]"#));
        assert_eq!(t("[a[b]"), None);
        assert_eq!(t("[]"), None);
    }
}
