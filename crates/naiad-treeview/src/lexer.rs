// Ported from @mermaid-js/parser 2.0.1 (the parser mermaid 12.3.0 uses),
// `src/language/treeView/treeView.langium` and `src/language/common/common.langium`, with the
// token order Langium 4 and Chevrotain give them.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The tree view lexer. Mermaid 12 lexes with Chevrotain: at each position the first token
//! type whose pattern matches wins, in this order: `treeView-beta` (followed by white space,
//! `%%` or the end; a longer `BARE_NAME` wins over it), `ACC_DESCR`, `ACC_TITLE` and `TITLE`
//! (which take the white space before them), `CLASS_ANNOTATION`, `ICON_ANNOTATION` and
//! `DESC_ANNOTATION` (which also start with white space), `INDENTATION` (`[ \t]+`, not hidden,
//! so the grammar's hidden `WS` never matches), `QUOTED_NAME`, the hidden comments and line
//! breaks, and `BARE_NAME`, which runs to the end of the line or an annotation.

use naiad_core::preprocess::is_space;
use naiad_core::v12::langium::{acc_descr, acc_title, hspace, title};

/// A token's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `treeView-beta`.
    Header,
    /// `accDescr: …` or `accDescr { … }`.
    AccDescr,
    /// `accTitle: …`.
    AccTitle,
    /// `title …`.
    Title,
    /// ` :::class`.
    Class,
    /// ` icon(pack:name)`.
    Icon,
    /// ` ## description`.
    Desc,
    /// Spaces and tabs.
    Indentation,
    /// A quoted name.
    Quoted,
    /// A name without quotes.
    Bare,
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

fn word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn word_or_dash(s: &[u8], mut j: usize) -> usize {
    while j < s.len() && (word(s[j]) || s[j] == b'-') {
        j += 1;
    }
    j
}

/// `[ \t]+:::[ \t]*[A-Za-z_][\w-]*`, or with `head_only` its lookahead in `BARE_NAME`, which
/// stops at the first letter.
fn class_annotation(s: &[u8], i: usize, head_only: bool) -> Option<usize> {
    let j = hspace(s, i);
    if j == i || !s[j..].starts_with(b":::") {
        return None;
    }
    let k = hspace(s, j + 3);
    let c = *s.get(k)?;
    if !(c.is_ascii_alphabetic() || c == b'_') {
        return None;
    }
    Some(if head_only {
        k + 1
    } else {
        word_or_dash(s, k + 1)
    })
}

/// `[ \t]+icon\([\w-]*(?::[\w-]+)?\)`.
fn icon_annotation(s: &[u8], i: usize) -> Option<usize> {
    let j = hspace(s, i);
    if j == i || !s[j..].starts_with(b"icon(") {
        return None;
    }
    let mut k = word_or_dash(s, j + 5);
    if s.get(k) == Some(&b':') {
        let l = word_or_dash(s, k + 1);
        if l > k + 1 {
            k = l;
        }
    }
    (s.get(k) == Some(&b')')).then_some(k + 1)
}

/// `[ \t]+##[^\n\r]*`.
fn desc_annotation(s: &[u8], i: usize) -> Option<usize> {
    let j = hspace(s, i);
    if j == i || !s[j..].starts_with(b"##") {
        return None;
    }
    let mut k = j + 2;
    while k < s.len() && !matches!(s[k], b'\n' | b'\r') {
        k += 1;
    }
    Some(k)
}

/// `"[^"]*"|'[^']*'` (across lines).
fn quoted(s: &[u8], i: usize) -> Option<usize> {
    let quote = *s.get(i)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    s[i + 1..]
        .iter()
        .position(|&c| c == quote)
        .map(|p| i + 1 + p + 1)
}

/// `BARE_NAME`: `(?!:::|icon\(|##)[^ \t\n\r"'](?:(?![ \t]+:::[ \t]*[A-Za-z_]|[ \t]+icon\(|
/// [ \t]+##)[^\n\r])*`.
pub fn bare_name(text: &str, i: usize) -> Option<usize> {
    let s = text.as_bytes();
    let rest = &s[i..];
    if rest.starts_with(b":::") || rest.starts_with(b"icon(") || rest.starts_with(b"##") {
        return None;
    }
    let first = text[i..].chars().next()?;
    if matches!(first, ' ' | '\t' | '\n' | '\r' | '"' | '\'') {
        return None;
    }
    let mut j = i + first.len_utf8();
    while j < s.len() {
        if matches!(s[j], b'\n' | b'\r') {
            break;
        }
        if matches!(s[j], b' ' | b'\t') {
            let k = hspace(s, j);
            if class_annotation(s, j, true).is_some()
                || s[k..].starts_with(b"icon(")
                || s[k..].starts_with(b"##")
            {
                break;
            }
        }
        j += text[j..].chars().next().map_or(1, char::len_utf8);
    }
    Some(j)
}

/// `treeView-beta(?:(?=%%)|(?!\S))`, unless `BARE_NAME` matches more.
fn header(text: &str, i: usize) -> Option<usize> {
    let s = text.as_bytes();
    if !s[i..].starts_with(b"treeView-beta") {
        return None;
    }
    let e = i + 13;
    let after = text[e..].chars().next();
    if !(after.is_none_or(is_space) || s[e..].starts_with(b"%%")) {
        return None;
    }
    match bare_name(text, i) {
        Some(b) if b > e => None,
        _ => Some(e),
    }
}

/// What matches at `i`: the token (`None` for hidden text) and its end.
fn next(text: &str, i: usize) -> Option<(Option<Kind>, usize)> {
    let s = text.as_bytes();
    if let Some(e) = header(text, i) {
        return Some((Some(Kind::Header), e));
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
    if let Some(e) = class_annotation(s, i, false) {
        return Some((Some(Kind::Class), e));
    }
    if let Some(e) = icon_annotation(s, i) {
        return Some((Some(Kind::Icon), e));
    }
    if let Some(e) = desc_annotation(s, i) {
        return Some((Some(Kind::Desc), e));
    }
    match s[i] {
        b' ' | b'\t' => return Some((Some(Kind::Indentation), hspace(s, i))),
        b'"' | b'\'' => return quoted(s, i).map(|e| (Some(Kind::Quoted), e)),
        b'%' if s.get(i + 1) == Some(&b'%') => {
            let end = s[i..]
                .iter()
                .position(|&c| c == b'\n')
                .map_or(s.len(), |p| i + p);
            return Some((None, end));
        }
        b'\n' => return Some((None, i + 1)),
        b'\r' if s.get(i + 1) == Some(&b'\n') => return Some((None, i + 2)),
        _ => {}
    }
    bare_name(text, i).map(|e| (Some(Kind::Bare), e))
}

/// Lexes `text`, ending with [`Kind::Eof`]. Fails at the first character no token matches.
pub fn lex(text: &str) -> Result<Vec<Token>, LexError> {
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let (kind, end) = next(text, i).ok_or(LexError { at: i })?;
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
            images("treeView-beta\n  my file.txt :::hot icon(fa:x) ## a b\n\t'q r' %% c\n"),
            [
                (Header, "treeView-beta"),
                (Indentation, "  "),
                (Bare, "my file.txt"),
                (Class, " :::hot"),
                (Icon, " icon(fa:x)"),
                (Desc, " ## a b"),
                (Indentation, "\t"),
                (Quoted, "'q r'"),
                (Indentation, " "),
                (Eof, ""),
            ]
        );
    }

    #[test]
    fn names_run_to_the_annotations() {
        use Kind::*;
        assert_eq!(
            images("a b ::: 1 icon x"),
            [(Bare, "a b ::: 1 icon x"), (Eof, "")]
        );
        assert_eq!(
            images("treeView-beta x"),
            [(Bare, "treeView-beta x"), (Eof, "")]
        );
        assert_eq!(images("titles"), [(Title, "title"), (Bare, "s"), (Eof, "")]);
    }

    #[test]
    fn stray_characters_fail() {
        assert_eq!(lex("a icon(x y)"), Err(LexError { at: 2 }));
        assert_eq!(lex("\"open"), Err(LexError { at: 0 }));
        assert_eq!(lex("a\rb"), Err(LexError { at: 1 }));
    }
}
