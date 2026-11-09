// Ported from @mermaid-js/parser 2.0.1 (the parser mermaid 12.3.0 uses),
// `src/language/gitGraph/gitGraph.langium`, `src/language/common/common.langium` and
// `src/language/common/tokenBuilder.ts`, with the token order Langium 4 and Chevrotain give
// them.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The git graph lexer. Mermaid 12 lexes with Chevrotain: at each position the first token
//! type (in Langium's order) whose pattern matches wins, except that a keyword gives way to a
//! longer `REFERENCE` (`commits` is a name, `commit` the keyword). The order is the keywords,
//! longest first, then `ACC_DESCR`, `ACC_TITLE`, `TITLE`, `INT`, `STRING`, `NEWLINE`, the
//! hidden white space, YAML, directives and comments, and `REFERENCE` last.

use naiad_core::preprocess::is_space;
use naiad_core::v12::langium::{
    acc_descr, acc_title, comment, directive, directive_ends, hspace, int, string, title, yaml,
};

/// A token's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A keyword: `commit`, `id:`, `LR`, `:`, …
    Keyword(&'static str),
    /// `accDescr: …` or `accDescr { … }`.
    AccDescr,
    /// `accTitle: …`.
    AccTitle,
    /// `title …`.
    Title,
    /// A decimal integer.
    Int,
    /// A quoted string.
    Str,
    /// A line break.
    Newline,
    /// A name: `\w([-./\w]*[-\w])?`.
    Reference,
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

/// Characters no token starts with: Chevrotain reports them and the parse fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexError {
    /// Where the unexpected character is.
    pub at: usize,
}

/// The keywords, longest first, and whether a longer `REFERENCE` beats them.
const KEYWORDS: &[(&str, bool)] = &[
    ("cherry-pick", true),
    ("gitGraph:", false),
    ("HIGHLIGHT", true),
    ("gitGraph", true),
    ("checkout", true),
    ("REVERSE", true),
    ("parent:", false),
    ("commit", true),
    ("NORMAL", true),
    ("branch", true),
    ("order:", false),
    ("switch", true),
    ("type:", false),
    ("merge", true),
    ("msg:", false),
    ("tag:", false),
    ("id:", false),
    ("LR", true),
    ("TB", true),
    ("BT", true),
    (":", false),
];

fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// `/gitGraph(?:(?=%%)|(?!\S))/` after the keyword at `end`.
fn ends_keyword(text: &str, end: usize) -> bool {
    let rest = &text[end..];
    rest.starts_with("%%") || rest.chars().next().is_none_or(is_space)
}

/// `REFERENCE` at `i`: `\w([-./\w]*[-\w])?`.
fn reference(s: &[u8], i: usize) -> Option<usize> {
    if !s.get(i).copied().is_some_and(word) {
        return None;
    }
    let mut j = i + 1;
    let mut last = i + 1;
    while j < s.len() && (word(s[j]) || matches!(s[j], b'-' | b'.' | b'/')) {
        j += 1;
        if s[j - 1] != b'.' && s[j - 1] != b'/' {
            last = j;
        }
    }
    Some(last)
}

/// What matches at `i`: the token (`None` for hidden text) and its end.
fn next(text: &str, i: usize, ends: &[(usize, usize)]) -> Option<(Option<Kind>, usize)> {
    let s = text.as_bytes();
    for &(kw, longer) in KEYWORDS {
        if !text[i..].starts_with(kw) {
            continue;
        }
        let end = i + kw.len();
        if kw == "gitGraph" && !ends_keyword(text, end) {
            continue;
        }
        if longer && let Some(r) = reference(s, i).filter(|&r| r > end) {
            return Some((Some(Kind::Reference), r));
        }
        return Some((Some(Kind::Keyword(kw)), end));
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
    reference(s, i).map(|e| (Some(Kind::Reference), e))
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

    #[test]
    fn keywords_give_way_to_longer_names() {
        use Kind::*;
        assert_eq!(
            kinds("commit commits gitGraphX gitGraph:"),
            [
                Keyword("commit"),
                Reference,
                Reference,
                Keyword("gitGraph:"),
                Eof
            ]
        );
        assert_eq!(kinds("id: x"), [Keyword("id:"), Reference, Eof]);
        assert_eq!(kinds("1.0 007"), [Reference, Int, Int, Int, Eof]);
        // `[1-9][0-9]*(?!\.)` backtracks before a `.`.
        assert_eq!(kinds("12.5"), [Int, Reference, Eof]);
        assert_eq!(kinds("a/b-1 %% c"), [Reference, Eof]);
        assert!(lex("a.").is_err());
    }

    #[test]
    fn strings_and_titles() {
        use Kind::*;
        assert_eq!(kinds(r#""a\"b" 'c'"#), [Str, Str, Eof]);
        assert!(lex("\"a\\\nb\"").is_err());
        assert_eq!(kinds("  title x %% y\n"), [Title, Newline, Eof]);
        assert_eq!(kinds("titles"), [Title, Reference, Eof]);
        assert_eq!(kinds("accDescr {\n a\n}"), [AccDescr, Eof]);
    }

    #[test]
    fn directives() {
        use Kind::*;
        assert_eq!(kinds("%%{a}%%\ncommit"), [Keyword("commit"), Eof]);
        assert_eq!(kinds("%%{a}%%x}%% commit"), [Keyword("commit"), Eof]);
        // Unclosed directives are comments, found without rescanning the text.
        let text = "%%{ a\n".repeat(100_000);
        assert_eq!(kinds(&text).len(), 100_001);
    }
}
