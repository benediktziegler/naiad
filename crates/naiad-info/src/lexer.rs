// Ported from @mermaid-js/parser 2.0.1 (the parser mermaid 12.3.0 uses),
// `src/language/info/info.langium`, `src/language/info/tokenBuilder.ts` and
// `src/language/common/common.langium`, with the token order Langium 4 and Chevrotain give
// them.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The info lexer. Mermaid 12 lexes with Chevrotain: at each position the first token type
//! whose pattern matches wins, in this order: the keywords `showInfo` and `info` (each needs
//! `%%`, white space or the end after it), then `ACC_DESCR`, `ACC_TITLE`, `TITLE`, `NEWLINE`,
//! and the hidden white space, YAML, directives and comments.

use naiad_core::preprocess::is_space;
use naiad_core::v12::langium::{
    acc_descr, acc_title, comment, directive, directive_ends, hspace, title, yaml,
};

/// A token's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `info`.
    Info,
    /// `showInfo`.
    ShowInfo,
    /// `accDescr: …` or `accDescr { … }`.
    AccDescr,
    /// `accTitle: …`.
    AccTitle,
    /// `title …`.
    Title,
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

/// A keyword of the token builder: the word, then `%%`, white space or the end.
fn keyword(rest: &str, word: &str) -> bool {
    rest.strip_prefix(word)
        .is_some_and(|after| after.starts_with("%%") || after.chars().next().is_none_or(is_space))
}

/// What matches at `i`: the token (`None` for hidden text) and its end.
fn next(text: &str, i: usize, ends: &[(usize, usize)]) -> Option<(Option<Kind>, usize)> {
    let s = text.as_bytes();
    let rest = &text[i..];
    if keyword(rest, "showInfo") {
        return Some((Some(Kind::ShowInfo), i + 8));
    }
    if keyword(rest, "info") {
        return Some((Some(Kind::Info), i + 4));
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

    fn kinds(text: &str) -> Vec<Kind> {
        lex(text).unwrap().into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn lexes_keywords() {
        use Kind::*;
        assert_eq!(
            kinds("info showInfo %% c\ntitle T\n"),
            [Info, ShowInfo, Newline, Title, Newline, Eof]
        );
        assert_eq!(kinds("info%%x"), [Info, Eof]);
        assert!(lex("information").is_err());
        assert!(lex("info x").is_err());
    }
}
