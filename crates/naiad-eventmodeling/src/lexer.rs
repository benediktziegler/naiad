// Ported from @mermaid-js/parser 2.0.1 (the parser mermaid 12.3.0 uses),
// `src/language/eventmodeling/eventmodeling.langium` and its token builder, with the token
// order Langium 4 and Chevrotain give them.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The event model lexer. Mermaid 12 lexes with Chevrotain: at each position the first token
//! type whose pattern matches wins, in this order: the keywords (each word keyword gives way
//! to a longer `EM_ID`; `eventmodeling` only before white space, `%%` or the end), `EM_ID`
//! (`[_a-zA-Z][\w_]*`), `EM_FID` (`\d{1,3}`), `EM_DATA_INLINE` (`{…}`, `"…"` or `'…'` on one
//! line), `EM_DATA_BLOCK`, `EM_ACC_DESCR`, `EM_ACC_TITLE` and `EM_TITLE` (which take the
//! spaces before them, so they only match after spaces on a line: a line break and the next
//! line's indentation go to the hidden `EM_WS` first), then the hidden white space, front
//! matter, directives and comments.

use naiad_core::preprocess::is_space;
use naiad_core::v12::langium::{acc_descr, acc_title, comment, directive, line_end, title, yaml};

/// A token's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A keyword (its text is the token's text).
    Keyword,
    /// `EM_ID`.
    Id,
    /// `EM_FID`: one to three digits.
    Fid,
    /// `EM_DATA_INLINE`.
    DataInline,
    /// `EM_DATA_BLOCK`.
    DataBlock,
    /// `EM_ACC_DESCR`.
    AccDescr,
    /// `EM_ACC_TITLE`.
    AccTitle,
    /// `EM_TITLE`.
    Title,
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

/// The grammar's word keywords.
const WORDS: &[&str] = &[
    "eventmodeling",
    "resetframe",
    "readmodel",
    "processor",
    "timeframe",
    "command",
    "entity",
    "event",
    "jsobj",
    "figma",
    "given",
    "json",
    "salt",
    "html",
    "text",
    "data",
    "note",
    "when",
    "then",
    "rmo",
    "cmd",
    "evt",
    "pcr",
    "uri",
    "gwt",
    "ui",
    "md",
    "tf",
    "rf",
];

/// The grammar's other keywords.
const MARKS: &[&str] = &["->>", "[[", "]]", "`", "."];

fn word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// A word keyword or `EM_ID` at `i` (which starts with a letter or `_`).
fn word_token(text: &str, i: usize) -> (Kind, usize) {
    let s = text.as_bytes();
    let mut e = i + 1;
    while e < s.len() && word(s[e]) {
        e += 1;
    }
    let w = &text[i..e];
    if w == "eventmodeling" {
        let followed = text[e..].chars().next().is_none_or(is_space) || s[e..].starts_with(b"%%");
        return (if followed { Kind::Keyword } else { Kind::Id }, e);
    }
    if WORDS.contains(&w) {
        (Kind::Keyword, e)
    } else {
        (Kind::Id, e)
    }
}

/// `\{(.*)\}|"(.*)"|'(.*)'`: from the opening character to the last closing one on its line.
fn data_inline(s: &[u8], i: usize) -> Option<usize> {
    let close = match s[i] {
        b'{' => b'}',
        b'"' => b'"',
        b'\'' => b'\'',
        _ => return None,
    };
    // `.` stops at `\n`, `\r`, U+2028 and U+2029.
    let mut end = i + 1;
    while end < s.len() && !matches!(s[end], b'\n' | b'\r') {
        if s[end..].starts_with("\u{2028}".as_bytes())
            || s[end..].starts_with("\u{2029}".as_bytes())
        {
            break;
        }
        end += 1;
    }
    s[i + 1..end]
        .iter()
        .rposition(|&c| c == close)
        .map(|p| i + 1 + p + 1)
}

/// `\{[\t ]*\r?\n(?:[\S\s]*?\r?\n)?\}(?:\r?\n|(?!\S))`. The optional group is tried first, so
/// the block ends at the first `}` that starts a line after the opening one and is followed by
/// white space or the end; only without one may it close right after the opening line.
fn data_block(text: &str, i: usize) -> Option<usize> {
    let s = text.as_bytes();
    if s[i] != b'{' {
        return None;
    }
    let mut j = i + 1;
    while j < s.len() && (s[j] == b' ' || s[j] == b'\t') {
        j += 1;
    }
    if s.get(j) == Some(&b'\r') {
        j += 1;
    }
    if s.get(j) != Some(&b'\n') {
        return None;
    }
    let start = j + 1;
    // The end of a closing `}` at `k`, if what follows lets it close.
    let close = |k: usize| -> Option<usize> {
        if s.get(k) != Some(&b'}') {
            return None;
        }
        let e = k + 1;
        if s.get(e) == Some(&b'\n') {
            return Some(e + 1);
        }
        if s.get(e) == Some(&b'\r') && s.get(e + 1) == Some(&b'\n') {
            return Some(e + 2);
        }
        text[e..].chars().next().is_none_or(is_space).then_some(e)
    };
    let mut at = start;
    while let Some(p) = s[at..].iter().position(|&c| c == b'\n') {
        if let Some(e) = close(at + p + 1) {
            return Some(e);
        }
        at += p + 1;
    }
    close(start)
}

/// `/\*[\s\S]*?\*/`.
fn block_comment(s: &[u8], i: usize) -> Option<usize> {
    if !s[i..].starts_with(b"/*") {
        return None;
    }
    s[i + 2..]
        .windows(2)
        .position(|w| w == b"*/")
        .map(|p| i + 2 + p + 2)
}

/// What matches at `i`: the token (`None` for hidden text) and its end.
fn next(text: &str, i: usize, directives: &[(usize, usize)]) -> Option<(Option<Kind>, usize)> {
    let s = text.as_bytes();
    let c = s[i];
    if let Some(m) = MARKS.iter().find(|m| s[i..].starts_with(m.as_bytes())) {
        return Some((Some(Kind::Keyword), i + m.len()));
    }
    if c.is_ascii_alphabetic() || c == b'_' {
        let (kind, e) = word_token(text, i);
        return Some((Some(kind), e));
    }
    if c.is_ascii_digit() {
        let mut e = i + 1;
        while e < s.len() && e < i + 3 && s[e].is_ascii_digit() {
            e += 1;
        }
        return Some((Some(Kind::Fid), e));
    }
    if let Some(e) = data_inline(s, i) {
        return Some((Some(Kind::DataInline), e));
    }
    if let Some(e) = data_block(text, i) {
        return Some((Some(Kind::DataBlock), e));
    }
    if c == b' ' || c == b'\t' {
        if let Some(e) = acc_descr(text, i) {
            return Some((Some(Kind::AccDescr), e));
        }
        if let Some(e) = acc_title(s, i) {
            return Some((Some(Kind::AccTitle), e));
        }
        if let Some(e) = title(s, i) {
            return Some((Some(Kind::Title), e));
        }
    }
    let first = text[i..].chars().next()?;
    if is_space(first) {
        let mut e = i;
        for ch in text[i..].chars() {
            if !is_space(ch) {
                break;
            }
            e += ch.len_utf8();
        }
        return Some((None, e));
    }
    if let Some(e) = yaml(text, i) {
        return Some((None, e));
    }
    if let Some(e) = directive(text, i, directives) {
        return Some((None, e));
    }
    if let Some(e) = comment(s, i) {
        return Some((None, e));
    }
    if let Some(e) = block_comment(s, i) {
        return Some((None, e));
    }
    if s[i..].starts_with(b"//") {
        return Some((None, line_end(s, i)));
    }
    None
}

/// Lexes `text`, ending with [`Kind::Eof`]. Fails at the first character no token matches.
pub fn lex(text: &str) -> Result<Vec<Token>, LexError> {
    let directives = naiad_core::v12::langium::directive_ends(text);
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let (kind, end) = next(text, i, &directives).ok_or(LexError { at: i })?;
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
            images("eventmodeling title A\n  tf 01 ui a.b ->> 1234 [[d]] `json` {x}"),
            [
                (Keyword, "eventmodeling"),
                (Title, " title A"),
                (Keyword, "tf"),
                (Fid, "01"),
                (Keyword, "ui"),
                (Id, "a"),
                (Keyword, "."),
                (Id, "b"),
                (Keyword, "->>"),
                (Fid, "123"),
                (Fid, "4"),
                (Keyword, "[["),
                (Id, "d"),
                (Keyword, "]]"),
                (Keyword, "`"),
                (Keyword, "json"),
                (Keyword, "`"),
                (DataInline, "{x}"),
                (Eof, ""),
            ]
        );
        assert_eq!(
            images("events tfx\n  title x"),
            [
                (Id, "events"),
                (Id, "tfx"),
                (Id, "title"),
                (Id, "x"),
                (Eof, "")
            ]
        );
        assert_eq!(
            images("eventmodeling."),
            [(Id, "eventmodeling"), (Keyword, "."), (Eof, "")]
        );
    }

    #[test]
    fn blocks_end_at_a_closing_line() {
        use Kind::*;
        assert_eq!(
            images("{\n}\n x\n}\n"),
            [(DataBlock, "{\n}\n x\n}\n"), (Eof, "")]
        );
        assert_eq!(images("{\n}\n"), [(DataBlock, "{\n}\n"), (Eof, "")]);
        assert_eq!(
            images("{ \n a }\n}"),
            [(DataBlock, "{ \n a }\n}"), (Eof, "")]
        );
        assert_eq!(lex("{\n  }"), Err(LexError { at: 0 }));
    }

    #[test]
    fn stray_characters_fail() {
        assert_eq!(lex("é"), Err(LexError { at: 0 }));
        assert_eq!(lex("a - b"), Err(LexError { at: 2 }));
    }
}
