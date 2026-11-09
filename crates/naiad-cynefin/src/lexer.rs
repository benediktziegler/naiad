// Ported from @mermaid-js/parser 2.0.1 (the parser mermaid 12.3.0 uses),
// `src/language/cynefin/cynefin.langium` (as its generated grammar has it),
// `src/language/cynefin/tokenBuilder.ts` and `src/language/common/common.langium`, with the
// token order Langium 4 and Chevrotain give them.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The cynefin lexer. Mermaid 12 lexes with Chevrotain: at each position the first token type
//! whose pattern matches wins, in this order: white space (hidden), the keywords from longest
//! to shortest (`cynefin-beta:`, `cynefin-beta`, which needs `%%`, white space or the end
//! after it, `-->` and `:`), then `DOMAIN_NAME`, `ACC_DESCR`, `ACC_TITLE`, `TITLE`, `STRING`,
//! `NEWLINE`, and the hidden YAML, directives and comments. The grammar's other terminals
//! (`ID`, `INT`, …) are not reachable from its rules, so they are not tokens: a word that is
//! not a domain is an unexpected character.

use naiad_core::preprocess::is_space;
use naiad_core::v12::langium::{
    acc_descr, acc_title, comment, directive, directive_ends, hspace, string, title, yaml,
};

/// A token's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `cynefin-beta`.
    Header,
    /// `cynefin-beta:`.
    HeaderColon,
    /// `-->`.
    Arrow,
    /// `:`.
    Colon,
    /// `complex`, `complicated`, `clear`, `chaotic` or `confusion`.
    Domain,
    /// `accDescr: …` or `accDescr { … }`.
    AccDescr,
    /// `accTitle: …`.
    AccTitle,
    /// `title …`.
    Title,
    /// A quoted string.
    Str,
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

/// `DOMAIN_NAME`: `/complex|complicated|clear|chaotic|confusion/`, the first that matches.
pub const DOMAINS: [&str; 5] = ["complex", "complicated", "clear", "chaotic", "confusion"];

/// What matches at `i`: the token (`None` for hidden text) and its end.
fn next(text: &str, i: usize, ends: &[(usize, usize)]) -> Option<(Option<Kind>, usize)> {
    let s = text.as_bytes();
    let rest = &text[i..];
    if s[i] == b' ' || s[i] == b'\t' {
        return Some((None, hspace(s, i)));
    }
    if rest.starts_with("cynefin-beta:") {
        return Some((Some(Kind::HeaderColon), i + 13));
    }
    if let Some(after) = rest.strip_prefix("cynefin-beta")
        && (after.starts_with("%%") || after.chars().next().is_none_or(is_space))
    {
        return Some((Some(Kind::Header), i + 12));
    }
    if rest.starts_with("-->") {
        return Some((Some(Kind::Arrow), i + 3));
    }
    if s[i] == b':' {
        return Some((Some(Kind::Colon), i + 1));
    }
    if let Some(d) = DOMAINS.iter().find(|d| rest.starts_with(**d)) {
        return Some((Some(Kind::Domain), i + d.len()));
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

    #[test]
    fn lexes() {
        use Kind::*;
        assert_eq!(
            kinds("cynefin-beta\ncomplex --> clear : \"x\" %% c\n"),
            [
                Header, Newline, Domain, Arrow, Domain, Colon, Str, Newline, Eof
            ]
        );
        assert_eq!(kinds("cynefin-beta: chaotic"), [HeaderColon, Domain, Eof]);
        assert!(lex("cynefin-betax").is_err());
        assert!(lex("complexity").is_err());
    }
}
