// Ported from @mermaid-js/parser 2.0.1 (the parser mermaid 12.3.0 uses),
// `src/language/treemap/treemap.langium` and `src/language/common/common.langium`, with the
// token order Langium 4 and Chevrotain give them.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The treemap lexer. Mermaid 12 lexes with Chevrotain: at each position the first token
//! type whose pattern matches wins, in this order: `ACC_DESCR`, `ACC_TITLE` and `TITLE`
//! (which take the white space before them), `treemap-beta` or `treemap` (no word boundary
//! after it), `CLASS_DEF`, `:::`, `:`, `,`, `INDENTATION` (`[ \t]+`, which is not hidden, so
//! every run of spaces or tabs is a token), the hidden comments (`%%` to the end of the line)
//! and line breaks, `ID2`, `NUMBER2` (`[0-9_.,]+`) and `STRING2` (quoted, no escapes).

use naiad_core::preprocess::is_space;
use naiad_core::v12::langium::{acc_descr, acc_title, hspace, title};

/// A token's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `accDescr: …` or `accDescr { … }`.
    AccDescr,
    /// `accTitle: …`.
    AccTitle,
    /// `title …`.
    Title,
    /// `treemap` or `treemap-beta`.
    Header,
    /// `classDef name styles;`.
    ClassDef,
    /// `:::`.
    StyleSeparator,
    /// `:`.
    Colon,
    /// `,`.
    Comma,
    /// Spaces and tabs.
    Indentation,
    /// A name: `[a-zA-Z_][a-zA-Z0-9_]*`.
    Id,
    /// A number: `[0-9_.,]+`.
    Number,
    /// A quoted string.
    Str,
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

/// The end of a run of JavaScript `\s` from `i`.
fn spaces(text: &str, i: usize) -> usize {
    let mut j = i;
    for c in text[i..].chars() {
        if !is_space(c) {
            break;
        }
        j += c.len_utf8();
    }
    j
}

/// A byte span `(start, end)`.
pub type Span = (usize, usize);

/// `CLASS_DEF`: `/classDef\s+([a-zA-Z_][a-zA-Z0-9_]+)(?:\s+([^;\r\n]*))?(?:;)?/`. Returns the
/// end, the name's span and the styles' span.
pub fn class_def(text: &str, i: usize) -> Option<(usize, Span, Option<Span>)> {
    let s = text.as_bytes();
    if !s[i..].starts_with(b"classDef") {
        return None;
    }
    let name_start = spaces(text, i + 8);
    if name_start == i + 8 {
        return None;
    }
    let first = *s.get(name_start)?;
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return None;
    }
    let mut j = name_start + 1;
    while j < s.len() && word(s[j]) {
        j += 1;
    }
    // At least two characters.
    if j < name_start + 2 {
        return None;
    }
    let name = (name_start, j);
    let mut end = j;
    let mut styles = None;
    let after = spaces(text, j);
    if after > j {
        let mut k = after;
        while k < s.len() && !matches!(s[k], b';' | b'\r' | b'\n') {
            k += 1;
        }
        styles = Some((after, k));
        end = k;
    }
    if s.get(end) == Some(&b';') {
        end += 1;
    }
    Some((end, name, styles))
}

/// `STRING2`: `/"[^"]*"|'[^']*'/` (across lines).
fn string(s: &[u8], i: usize) -> Option<usize> {
    let quote = *s.get(i)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    s[i + 1..]
        .iter()
        .position(|&c| c == quote)
        .map(|p| i + 1 + p + 1)
}

/// What matches at `i`: the token (`None` for hidden text) and its end.
fn next(text: &str, i: usize) -> Option<(Option<Kind>, usize)> {
    let s = text.as_bytes();
    if let Some(e) = acc_descr(text, i) {
        return Some((Some(Kind::AccDescr), e));
    }
    if let Some(e) = acc_title(s, i) {
        return Some((Some(Kind::AccTitle), e));
    }
    if let Some(e) = title(s, i) {
        return Some((Some(Kind::Title), e));
    }
    let rest = &s[i..];
    if rest.starts_with(b"treemap-beta") {
        return Some((Some(Kind::Header), i + 12));
    }
    if rest.starts_with(b"treemap") {
        return Some((Some(Kind::Header), i + 7));
    }
    if let Some((e, _, _)) = class_def(text, i) {
        return Some((Some(Kind::ClassDef), e));
    }
    if rest.starts_with(b":::") {
        return Some((Some(Kind::StyleSeparator), i + 3));
    }
    match s[i] {
        b':' => return Some((Some(Kind::Colon), i + 1)),
        b',' => return Some((Some(Kind::Comma), i + 1)),
        b' ' | b'\t' => return Some((Some(Kind::Indentation), hspace(s, i))),
        b'%' if s.get(i + 1) == Some(&b'%') => {
            let end = s[i..]
                .iter()
                .position(|&c| c == b'\n')
                .map_or(s.len(), |p| i + p);
            return Some((None, end));
        }
        b'\n' => return Some((None, i + 1)),
        b'\r' if s.get(i + 1) == Some(&b'\n') => return Some((None, i + 2)),
        c if c.is_ascii_alphabetic() || c == b'_' => {
            let mut j = i + 1;
            while j < s.len() && word(s[j]) {
                j += 1;
            }
            return Some((Some(Kind::Id), j));
        }
        c if c.is_ascii_digit() || c == b'.' => {
            let mut j = i + 1;
            while j < s.len() && (s[j].is_ascii_digit() || matches!(s[j], b'_' | b'.' | b',')) {
                j += 1;
            }
            return Some((Some(Kind::Number), j));
        }
        _ => {}
    }
    string(s, i).map(|e| (Some(Kind::Str), e))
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
            images("treemapX \"a b\": 1,000.5:::hot_1 %% c\n  title t\n\t'x',_1"),
            [
                (Header, "treemap"),
                (Id, "X"),
                (Indentation, " "),
                (Str, "\"a b\""),
                (Colon, ":"),
                (Indentation, " "),
                (Number, "1,000.5"),
                (StyleSeparator, ":::"),
                (Id, "hot_1"),
                (Indentation, " "),
                (Title, "  title t"),
                (Indentation, "\t"),
                (Str, "'x'"),
                (Comma, ","),
                (Id, "_1"),
                (Eof, ""),
            ]
        );
    }

    #[test]
    fn class_defs_cross_lines() {
        let t = "classDef\n  cc fill:#abc;x";
        let (end, name, styles) = class_def(t, 0).unwrap();
        assert_eq!(&t[name.0..name.1], "cc");
        assert_eq!(&t[styles.unwrap().0..styles.unwrap().1], "fill:#abc");
        assert_eq!(&t[end..], "x");
        assert_eq!(class_def("classDef c fill", 0), None);
        let t = "classDef bare\n\"A\": 1";
        let (_, _, styles) = class_def(t, 0).unwrap();
        assert_eq!(&t[styles.unwrap().0..styles.unwrap().1], "\"A\": 1");
    }

    #[test]
    fn stray_characters_fail() {
        assert_eq!(lex("treemap\n#"), Err(LexError { at: 8 }));
        assert_eq!(lex("\"open"), Err(LexError { at: 0 }));
        assert_eq!(lex("a\rb"), Err(LexError { at: 1 }));
    }
}
