// Ported from @mermaid-js/diagram-pie 13.0.0-alpha.1, `src/parser/lexer.ts` and
// `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The pie lexer: v12's Chevrotain token rules, in order, where the first rule that matches
//! wins. Where no rule matches it writes one `Error` token over the characters up to the next
//! offset where one does.
//!
//! Not ported yet: upstream's source view (v12 removed `%%` comment lines and directives
//! before lexing, dropped some `;` and rewrote tag quotes). Here comments and directives are
//! lexed in place as trivia, which gives the same tokens for everything but `%%` lines inside
//! an `accDescr { … }` block.

use naiad_core::preprocess::{is_space, newline_at};

/// Token kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    ShowData,
    Pie,
    Colon,
    Number,
    AccDescr,
    AccTitle,
    Title,
    String,
    Yaml,
    Newline,
    Comment,
    Directive,
    Error,
    Eof,
}

impl Kind {
    /// Trivia the parser skips.
    pub(crate) fn is_trivia(self) -> bool {
        matches!(self, Kind::Comment | Kind::Directive | Kind::Yaml)
    }
}

/// A token: its kind and byte range in the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Token {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
}

fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

fn is_break(c: u8) -> bool {
    c == b'\n' || c == b'\r'
}

/// Lex the pie body `src[from..]`.
pub(crate) fn lex(src: &str, from: usize) -> Vec<Token> {
    Lexer::new(src).run(from)
}

struct Lexer<'a> {
    /// The source plus the line break v12 appended.
    text: String,
    src: &'a str,
    out: Vec<Token>,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            text: format!("{src}\n"),
            src,
            out: Vec::new(),
        }
    }

    fn b(&self, i: usize) -> u8 {
        self.text.as_bytes().get(i).copied().unwrap_or(0)
    }

    fn n(&self) -> usize {
        self.text.len()
    }

    fn char_at(&self, i: usize) -> Option<char> {
        self.text.get(i..).and_then(|s| s.chars().next())
    }

    fn is_space_at(&self, i: usize) -> bool {
        self.char_at(i).is_some_and(is_space)
    }

    fn run(mut self, from: usize) -> Vec<Token> {
        let len = self.src.len();
        let mut p = from;
        // v12 trimmed leading white space before lexing.
        while p < len && self.is_space_at(p) {
            p += self.char_at(p).map_or(1, char::len_utf8);
        }
        let mut error: Option<usize> = None;
        while p < self.n() {
            match self.scan(p) {
                None => {
                    error.get_or_insert(p);
                    p += self.char_at(p).map_or(1, char::len_utf8);
                }
                Some((kind, end)) => {
                    if let Some(e) = error.take() {
                        self.emit(Kind::Error, e, p);
                    }
                    if let Some(kind) = kind {
                        self.emit(kind, p, end);
                    }
                    p = end;
                }
            }
        }
        if let Some(e) = error {
            self.emit(Kind::Error, e, p);
        }
        self.out
    }

    fn emit(&mut self, kind: Kind, s: usize, e: usize) {
        let len = self.src.len();
        self.out.push(Token {
            kind,
            start: s.min(len),
            end: e.min(len),
        });
    }

    /// The rule that matches at `p`: its kind (`None` for skipped white space) and end.
    fn scan(&self, p: usize) -> Option<(Option<Kind>, usize)> {
        let c = self.b(p);
        let tok = |k: Kind, e: usize| Some((Some(k), e));
        if let Some(e) = self.keyword("showData", p) {
            return tok(Kind::ShowData, e);
        }
        if let Some(e) = self.keyword("pie", p) {
            return tok(Kind::Pie, e);
        }
        if c == b':' {
            return tok(Kind::Colon, p + 1);
        }
        if c == b'-' || c.is_ascii_digit() {
            if let Some(e) = self.number(p) {
                return tok(Kind::Number, e);
            }
        }
        if let Some(r) = self.accessibility(p) {
            return Some((Some(r.0), r.1));
        }
        if c == b'"' || c == b'\'' {
            if let Some(e) = self.string(p, c) {
                return tok(Kind::String, e);
            }
        }
        if is_break(c) {
            return tok(Kind::Newline, p + newline_at(&self.text, p));
        }
        if is_blank(c) {
            return Some((None, self.blanks(p)));
        }
        if c == b'-' {
            if let Some(e) = self.yaml(p) {
                return tok(Kind::Yaml, e);
            }
        }
        if c == b'%' && self.b(p + 1) == b'%' {
            if let Some(e) = self.directive(p) {
                return tok(Kind::Directive, e);
            }
            return tok(Kind::Comment, self.line_end(p + 2));
        }
        None
    }

    /// `word(?:(?=%%)|(?!\S))`.
    fn keyword(&self, word: &str, p: usize) -> Option<usize> {
        if !self.text[p..].starts_with(word) {
            return None;
        }
        let q = p + word.len();
        let ok =
            q >= self.n() || self.is_space_at(q) || (self.b(q) == b'%' && self.b(q + 1) == b'%');
        ok.then_some(q)
    }

    fn digits(&self, q: usize) -> usize {
        let mut j = q;
        while self.b(j).is_ascii_digit() {
            j += 1;
        }
        j
    }

    /// NUMBER_PIE: `-?[0-9]+\.[0-9]+(?!\.)` or `-?(0|[1-9][0-9]*)(?!\.)`, with the regex's
    /// backtracking (`1.23.` is `1.2`, `12.` is `1`).
    fn number(&self, p: usize) -> Option<usize> {
        let s = if self.b(p) == b'-' { p + 1 } else { p };
        if !self.b(s).is_ascii_digit() {
            return None;
        }
        let d = self.digits(s);
        if self.b(d) == b'.' && self.b(d + 1).is_ascii_digit() {
            let f = self.digits(d + 1);
            if self.b(f) != b'.' {
                return Some(f);
            }
            if f - (d + 1) >= 2 {
                return Some(f - 1);
            }
        }
        if self.b(s) == b'0' {
            return if self.b(s + 1) == b'.' {
                None
            } else {
                Some(s + 1)
            };
        }
        if self.b(d) != b'.' {
            return Some(d);
        }
        (d - s >= 2).then(|| d - 1)
    }

    /// ACC_DESCR, ACC_TITLE and TITLE, which all start `[\t ]*` and a keyword.
    fn accessibility(&self, p: usize) -> Option<(Kind, usize)> {
        let q = self.blanks(p);
        let rest = &self.text[q..];
        if rest.starts_with("accDescr") {
            if let Some(e) = self.acc_descr(q + 8) {
                return Some((Kind::AccDescr, e));
            }
        }
        if rest.starts_with("accTitle") {
            let r = self.blanks(q + 8);
            if self.b(r) == b':' {
                return Some((Kind::AccTitle, self.line_tail(r + 1)));
            }
        }
        if rest.starts_with("title") {
            let r = q + 5;
            let e = if is_blank(self.b(r)) {
                self.line_tail(r + 1)
            } else {
                r
            };
            return Some((Kind::Title, e));
        }
        None
    }

    /// After `accDescr`: `[\t ]*:` and a line tail, or `\s*{[^}]*}`.
    fn acc_descr(&self, r: usize) -> Option<usize> {
        let colon = self.blanks(r);
        if self.b(colon) == b':' {
            return Some(self.line_tail(colon + 1));
        }
        let mut b = r;
        while b < self.n() && self.is_space_at(b) {
            b += self.char_at(b).map_or(1, char::len_utf8);
        }
        if self.b(b) != b'{' {
            return None;
        }
        self.text[b + 1..].find('}').map(|k| b + 1 + k + 1)
    }

    /// STRING: `"([^"\\]|\\.)*"` or the same with `'`. Fails at the end of the text or at a
    /// `\` before a line end.
    fn string(&self, p: usize, quote: u8) -> Option<usize> {
        let mut j = p + 1;
        while j < self.n() {
            let c = self.b(j);
            if c == quote {
                return Some(j + 1);
            }
            if c == b'\\' {
                if j + 1 >= self.n() || is_break(self.b(j + 1)) {
                    return None;
                }
                j += 1 + self.char_at(j + 1).map_or(1, char::len_utf8);
            } else {
                j += 1;
            }
        }
        None
    }

    /// YAML: `---[\t ]*\r?\n(?:[\S\s]*?\r?\n)?---(?:\r?\n|(?!\S))`.
    fn yaml(&self, p: usize) -> Option<usize> {
        if !self.text[p..].starts_with("---") {
            return None;
        }
        let b = self.blanks(p + 3);
        let nl = newline_at(&self.text, b);
        if nl == 0 {
            return None;
        }
        let body = b + nl;
        for k in body + 1..self.n() {
            if !is_break(self.b(k - 1)) || !self.text[k..].starts_with("---") {
                continue;
            }
            if let Some(e) = self.closer(k + 3) {
                return Some(e);
            }
        }
        if self.text[body..].starts_with("---") {
            return self.closer(body + 3);
        }
        None
    }

    /// DIRECTIVE: `%%{[\S\s]*?}%%(?:\r?\n|(?!\S))`.
    fn directive(&self, p: usize) -> Option<usize> {
        if self.b(p + 2) != b'{' {
            return None;
        }
        let mut from = p + 3;
        while let Some(k) = self.text[from..].find("}%%") {
            let k = from + k;
            if let Some(e) = self.closer(k + 3) {
                return Some(e);
            }
            from = k + 1;
        }
        None
    }

    /// `(?:\r?\n|(?!\S))` at `q`.
    fn closer(&self, q: usize) -> Option<usize> {
        let nl = newline_at(&self.text, q);
        if nl > 0 {
            return Some(q + nl);
        }
        (q >= self.n() || self.is_space_at(q)).then_some(q)
    }

    fn blanks(&self, q: usize) -> usize {
        let mut j = q;
        while is_blank(self.b(j)) {
            j += 1;
        }
        j
    }

    fn line_end(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n() && !is_break(self.b(j)) {
            j += 1;
        }
        j
    }

    /// `[^\n\r]*?(?=%%)|[^\n\r]*`: to the first `%%` on the line, else the line end.
    fn line_tail(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n() {
            let c = self.b(j);
            if is_break(c) || (c == b'%' && self.b(j + 1) == b'%') {
                break;
            }
            j += 1;
        }
        j
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<Kind> {
        lex(src, 0).iter().map(|t| t.kind).collect()
    }

    #[test]
    fn lexes_a_section() {
        use Kind::*;
        assert_eq!(
            kinds("pie showData\n  \"Dogs\" : 42.5 %% hi\n"),
            [
                Pie, ShowData, Newline, String, Colon, Number, Comment, Newline, Newline
            ]
        );
    }

    #[test]
    fn number_backtracks() {
        let t = lex("12.", 0);
        assert_eq!((t[0].kind, t[0].end), (Kind::Number, 1));
        assert_eq!(t[1].kind, Kind::Error);
    }
}
