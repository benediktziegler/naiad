// Ported from @mermaid-js/parser 2.0.1 (the parser mermaid 12.3.0 uses),
// `src/language/railroad/railroad.langium`, `railroad-ebnf/railroad-ebnf.langium`,
// `railroad-abnf/railroad-abnf.langium` and `railroad-peg/railroad-peg.langium` (as their
// generated grammars have them) and `src/language/common/common.langium`, with the token
// order Langium 4 and Chevrotain give them.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The lexers of the four railroad dialects. Mermaid 12 lexes with Chevrotain: at each
//! position the first token type whose pattern matches wins, in this order: the keywords
//! (longest first; a keyword gives way to a longer match of its `LONGER_ALT`: the dialect's
//! identifier, or for EBNF's `(`, `?` and `-` a comment, a special sequence or front matter,
//! for ABNF's `;` a comment), `TITLE`, `ACC_TITLE`, `ACC_DESCR`, the dialect's terminals, white
//! space and the hidden YAML, directives and comments. So `title` starts a title wherever it
//! is (`titles` is the title `s`), and in ABNF a `;` followed by more text on its line is a
//! comment.

use naiad_core::preprocess::is_space;
use naiad_core::v12::langium::{
    acc_descr, acc_title, comment, directive, directive_ends, string, title, yaml,
};

/// The four dialects, one Mermaid 12 diagram type each.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Dialect {
    /// `railroad-beta`: rules written with `sequence(…)`, `choice(…)` and the like.
    #[default]
    Railroad,
    /// `railroad-ebnf-beta`: ISO EBNF (`=` or `::=`, `|`, `,`, `[…]`, `{…}`, `? … ?`).
    Ebnf,
    /// `railroad-abnf-beta`: ABNF (RFC 5234: `/`, `*`, `%x41`).
    Abnf,
    /// `railroad-peg-beta`: PEG (`<-`, `/`, `&`, `!`, `.`).
    Peg,
}

impl Dialect {
    /// The diagram's keyword.
    pub fn keyword(self) -> &'static str {
        match self {
            Dialect::Railroad => "railroad-beta",
            Dialect::Ebnf => "railroad-ebnf-beta",
            Dialect::Abnf => "railroad-abnf-beta",
            Dialect::Peg => "railroad-peg-beta",
        }
    }

    /// The diagram id, as Mermaid names it.
    pub fn id(self) -> &'static str {
        match self {
            Dialect::Railroad => "railroad",
            Dialect::Ebnf => "railroadEbnf",
            Dialect::Abnf => "railroadAbnf",
            Dialect::Peg => "railroadPeg",
        }
    }

    /// The keywords after the diagram's own, in Chevrotain's order.
    fn keywords(self) -> &'static [&'static str] {
        match self {
            Dialect::Railroad => &[
                "nonterminal",
                "zeroOrMore",
                "oneOrMore",
                "sequence",
                "optional",
                "terminal",
                "special",
                "choice",
                "=",
                ";",
                "(",
                ",",
                ")",
            ],
            Dialect::Ebnf => &[
                "::=", "=", ";", "|", ",", "(", ")", "[", "]", "{", "}", "?", "*", "+", "-",
            ],
            Dialect::Abnf => &["=", ";", "/", "(", ")", "[", "]"],
            Dialect::Peg => &["<-", ";", "/", "&", "!", "?", "*", "+", "(", ")", "."],
        }
    }
}

/// A token's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The diagram's keyword.
    Header,
    /// Another keyword or punctuation.
    Keyword(&'static str),
    /// `title …`.
    Title,
    /// `accTitle: …`.
    AccTitle,
    /// `accDescr: …` or `accDescr { … }`.
    AccDescr,
    /// An identifier (`RR_ID`, `EBNF_ID`, `ABNF_RULENAME`, `PEG_ID`).
    Id,
    /// A quoted string.
    Str,
    /// EBNF's `? … ?`.
    Special,
    /// ABNF's `%x41`, `%d65-90`, `%b1.0`.
    NumVal,
    /// ABNF's `2*5`, `*`, `1*`.
    Repeat,
    /// ABNF's `3`.
    ExactRepeat,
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

/// `[A-Z_a-z][\w-]*` (`RR_ID`, `EBNF_ID`, `PEG_ID`), or ABNF's `[A-Za-z][A-Za-z0-9-]*`.
fn id(dialect: Dialect, s: &[u8], i: usize) -> Option<usize> {
    let first = s[i].is_ascii_alphabetic() || (s[i] == b'_' && dialect != Dialect::Abnf);
    if !first {
        return None;
    }
    let mut j = i + 1;
    while j < s.len()
        && (s[j].is_ascii_alphanumeric()
            || s[j] == b'-'
            || (s[j] == b'_' && dialect != Dialect::Abnf))
    {
        j += 1;
    }
    Some(j)
}

/// `/\/\*[\s\S]*?\*\//`.
fn block_comment(text: &str, i: usize) -> Option<usize> {
    let rest = text[i..].strip_prefix("/*")?;
    rest.find("*/").map(|k| i + 2 + k + 2)
}

/// `/\(\*[\s\S]*?\*\)/`.
fn iso_comment(text: &str, i: usize) -> Option<usize> {
    let rest = text[i..].strip_prefix("(*")?;
    rest.find("*)").map(|k| i + 2 + k + 2)
}

/// `/\?(?=[^?;]*[^?\s;][^?;]*\?)[^?;]*\?/`: from a `?` to the next `?`, with no `;` between
/// and something other than white space.
fn special(text: &str, i: usize) -> Option<usize> {
    let rest = text[i..].strip_prefix('?')?;
    let close = rest.find(['?', ';'])?;
    if rest.as_bytes()[close] != b'?' || rest[..close].chars().all(is_space) {
        return None;
    }
    Some(i + 1 + close + 1)
}

/// `/"[^"]*"/`.
fn abnf_string(text: &str, i: usize) -> Option<usize> {
    let rest = text[i..].strip_prefix('"')?;
    rest.find('"').map(|k| i + 1 + k + 1)
}

/// `/%[xXdDbB][0-9A-Fa-f]+(?:-[0-9A-Fa-f]+|\.[0-9A-Fa-f]+)*/`.
fn num_val(s: &[u8], i: usize) -> Option<usize> {
    if s.get(i) != Some(&b'%')
        || !matches!(s.get(i + 1), Some(b'x' | b'X' | b'd' | b'D' | b'b' | b'B'))
    {
        return None;
    }
    let hex = |mut j: usize| {
        let start = j;
        while j < s.len() && s[j].is_ascii_hexdigit() {
            j += 1;
        }
        (j > start).then_some(j)
    };
    let mut j = hex(i + 2)?;
    while matches!(s.get(j), Some(b'-' | b'.')) {
        match hex(j + 1) {
            Some(k) => j = k,
            None => break,
        }
    }
    Some(j)
}

fn digits(s: &[u8], mut i: usize) -> usize {
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
    }
    i
}

/// `/[0-9]*\*[0-9]*/`.
fn repeat(s: &[u8], i: usize) -> Option<usize> {
    let j = digits(s, i);
    (s.get(j) == Some(&b'*')).then(|| digits(s, j + 1))
}

/// The diagram's keyword: `/<keyword>(?:(?=%%)|(?!\S))/`.
fn header(dialect: Dialect, text: &str, i: usize) -> Option<usize> {
    let kw = dialect.keyword();
    let after = text[i..].strip_prefix(kw)?;
    let ok = after.starts_with("%%") || after.chars().next().is_none_or(is_space);
    ok.then_some(i + kw.len())
}

/// What matches at `i`: the token (`None` for hidden text) and its end.
fn next(
    dialect: Dialect,
    text: &str,
    i: usize,
    ends: &[(usize, usize)],
) -> Option<(Option<Kind>, usize)> {
    let s = text.as_bytes();
    let rest = &text[i..];
    let longer_id = |end: usize| id(dialect, s, i).is_some_and(|e| e > end);
    if let Some(e) = header(dialect, text, i)
        && !longer_id(e)
    {
        return Some((Some(Kind::Header), e));
    }
    for &kw in dialect.keywords() {
        if !rest.starts_with(kw) {
            continue;
        }
        let e = i + kw.len();
        // The keyword's longer alternative, when it matches more.
        let longer = match (dialect, kw) {
            (Dialect::Ebnf, "(") => iso_comment(text, i).map(|e| (None, e)),
            (Dialect::Ebnf, "?") => special(text, i).map(|e| (Some(Kind::Special), e)),
            (Dialect::Ebnf, "-") => yaml(text, i).map(|e| (None, e)),
            (Dialect::Abnf, ";") => {
                Some((None, naiad_core::v12::langium::line_end(s, i))).filter(|&(_, e)| e > i + 1)
            }
            _ if kw.as_bytes()[0].is_ascii_alphabetic() => {
                id(dialect, s, i).map(|e| (Some(Kind::Id), e))
            }
            _ => None,
        };
        return Some(match longer {
            Some((kind, end)) if end > e => (kind, end),
            _ => (Some(Kind::Keyword(kw)), e),
        });
    }
    if let Some(e) = title(s, i) {
        return Some((Some(Kind::Title), e));
    }
    if let Some(e) = acc_title(s, i) {
        return Some((Some(Kind::AccTitle), e));
    }
    if let Some(e) = acc_descr(text, i) {
        return Some((Some(Kind::AccDescr), e));
    }
    if let Some(e) = id(dialect, s, i) {
        return Some((Some(Kind::Id), e));
    }
    match dialect {
        Dialect::Abnf => {
            if let Some(e) = abnf_string(text, i) {
                return Some((Some(Kind::Str), e));
            }
            if let Some(e) = num_val(s, i) {
                return Some((Some(Kind::NumVal), e));
            }
            if let Some(e) = repeat(s, i) {
                return Some((Some(Kind::Repeat), e));
            }
            if s[i].is_ascii_digit() {
                return Some((Some(Kind::ExactRepeat), digits(s, i)));
            }
        }
        _ => {
            if let Some(e) = string(text, i) {
                return Some((Some(Kind::Str), e));
            }
            if dialect == Dialect::Ebnf
                && let Some(e) = special(text, i)
            {
                return Some((Some(Kind::Special), e));
            }
        }
    }
    if matches!(s[i], b' ' | b'\t' | b'\r' | b'\n') {
        let mut e = i;
        while e < s.len() && matches!(s[e], b' ' | b'\t' | b'\r' | b'\n') {
            e += 1;
        }
        return Some((None, e));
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
    let hidden = match dialect {
        Dialect::Railroad => block_comment(text, i),
        Dialect::Ebnf => block_comment(text, i).or_else(|| iso_comment(text, i)),
        Dialect::Abnf => (s[i] == b';').then(|| naiad_core::v12::langium::line_end(s, i)),
        Dialect::Peg => (s[i] == b'#').then(|| naiad_core::v12::langium::line_end(s, i)),
    };
    hidden.map(|e| (None, e))
}

/// Lexes `text` in `dialect`, dropping the hidden tokens. The last token is [`Kind::Eof`].
///
/// # Errors
///
/// [`LexError`] at the first character no token starts with.
pub fn lex(dialect: Dialect, text: &str) -> Result<Vec<Token>, LexError> {
    let ends = directive_ends(text);
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        match next(dialect, text, i, &ends) {
            Some((kind, end)) if end > i => {
                if let Some(kind) = kind {
                    out.push(Token {
                        kind,
                        span: (i, end),
                    });
                }
                i = end;
            }
            _ => return Err(LexError { at: i }),
        }
    }
    out.push(Token {
        kind: Kind::Eof,
        span: (text.len(), text.len()),
    });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(dialect: Dialect, text: &str) -> Vec<Kind> {
        lex(dialect, text)
            .unwrap()
            .into_iter()
            .map(|t| t.kind)
            .collect()
    }

    #[test]
    fn keywords_give_way_to_longer_names() {
        use Kind::*;
        assert_eq!(
            kinds(
                Dialect::Railroad,
                "railroad-beta\nterminals terminal titles"
            ),
            [Header, Id, Keyword("terminal"), Title, Id, Eof]
        );
        assert_eq!(
            kinds(Dialect::Ebnf, "a = b? , c? (* x *) ;"),
            [Id, Keyword("="), Id, Special, Keyword(";"), Eof]
        );
        assert_eq!(
            kinds(Dialect::Abnf, "a = 1*2b %x41-5A ; note\n;"),
            [Id, Keyword("="), Repeat, Id, NumVal, Keyword(";"), Eof]
        );
        assert_eq!(
            kinds(Dialect::Peg, "a <- !b . # c\n;"),
            [
                Id,
                Keyword("<-"),
                Keyword("!"),
                Id,
                Keyword("."),
                Keyword(";"),
                Eof
            ]
        );
    }

    #[test]
    fn rejects_unknown_characters() {
        assert_eq!(lex(Dialect::Railroad, "a = @").unwrap_err().at, 4);
        assert!(lex(Dialect::Abnf, "a = %q").is_err());
    }
}
