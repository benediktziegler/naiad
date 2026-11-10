// Ported from mermaid 12.3.0, `src/diagrams/usecase/parser/usecase.tokens.ts` and
// `usecase.lexer.ts` (a Chevrotain 13 lexer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The use case lexer. Mermaid 12 lexes with Chevrotain: at each position the first token type
//! of the current mode whose pattern matches wins, in the order of [`DEFAULT_MODE`], except that
//! a keyword gives way to a longer identifier (its `longer_alt`) and an identifier to a longer
//! number. `json <id> @` pushes the JSON mode (one balanced `{…}`), `<<` the stereotype mode.
//! Patterns are ASCII: `\w` is `[A-Za-z0-9_]`, and every other character is a `LABEL_SYMBOL`.

use naiad_core::preprocess::js_trim;

/// A token's type, named as Chevrotain names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `"`…`"` (a markdown label).
    MarkdownString,
    /// `"` and a backtick without the closing pair: the rest of the text.
    UnclosedMarkdownString,
    /// `%%…` at the start of a line.
    Comment,
    /// A line break.
    NewLine,
    /// `accDescr { … }` at the start of a line.
    AccDescrBlock,
    /// `accTitle: …` at the start of a line.
    AccTitleLine,
    /// `accDescr: …` at the start of a line.
    AccDescrLine,
    /// `json <id> @` before a `{`.
    JsonDeclarationStart,
    /// `usecase-beta`.
    Usecase,
    /// `actor`.
    Actor,
    /// `systemBoundary`.
    SystemBoundary,
    /// `end`.
    End,
    /// `direction`.
    Direction,
    /// `TD`.
    Td,
    /// `TB`.
    Tb,
    /// `BT`.
    Bt,
    /// `LR`.
    Lr,
    /// `RL`.
    Rl,
    /// `note`.
    Note,
    /// `for`.
    For,
    /// `json`.
    Json,
    /// `classDef`.
    ClassDef,
    /// `class`.
    Class,
    /// `style`.
    Style,
    /// `include`, in any case.
    Include,
    /// `extend`, in any case.
    Extend,
    /// `true`.
    True,
    /// `false`.
    False,
    /// `--|>`.
    Generalization,
    /// `..>`.
    DependencyArrow,
    /// `<<`.
    StereotypeStart,
    /// `:::`.
    ClassSeparator,
    /// `--+>`.
    ForwardSolid,
    /// `<--+`.
    BackwardSolid,
    /// `--o`.
    ForwardCircle,
    /// `o--`.
    BackwardCircle,
    /// `--x`.
    ForwardCross,
    /// `x--`.
    BackwardCross,
    /// `--+`.
    MarkerlessSolid,
    /// `@{`.
    MetadataStart,
    /// `@`.
    At,
    /// `{`.
    LeftBrace,
    /// `}`.
    RightBrace,
    /// `[`.
    LeftBracket,
    /// `]`.
    RightBracket,
    /// `(`.
    LeftParen,
    /// `)`.
    RightParen,
    /// `,`.
    Comma,
    /// `:`.
    Colon,
    /// `#` and hex digits.
    HashColor,
    /// `"…"` or `'…'` on one line.
    PlainString,
    /// `--name` or `a-b`.
    CssIdentifier,
    /// `\w+`.
    Identifier,
    /// `1`, `1.5`, `.5`, with a unit.
    Number,
    /// `\,`.
    CssEscapedComma,
    /// `-`.
    Dash,
    /// `.`.
    Dot,
    /// `%`.
    Percent,
    /// One of `!#$&*+/=?^_|~`.
    CssPunctuation,
    /// One of `` ;<>\` ``.
    LabelPunctuation,
    /// Characters outside printable ASCII.
    LabelSymbol,
    /// The JSON object after `json <id> @`.
    JsonObjectLiteral,
    /// A `{` whose object does not close: the rest of the text.
    UnclosedJsonObjectLiteral,
    /// `>>`.
    StereotypeEnd,
    /// A stereotype's text, up to `>>` on its line.
    StereotypeText,
    /// The rest of the line after `<<` without `>>`.
    UnclosedStereotypeText,
    /// The end of the text.
    Eof,
}

impl Kind {
    /// The keywords: in Chevrotain's `WORD` category.
    pub fn is_keyword(self) -> bool {
        use Kind::*;
        matches!(
            self,
            Usecase
                | Actor
                | SystemBoundary
                | End
                | Direction
                | Td
                | Tb
                | Bt
                | Lr
                | Rl
                | Note
                | For
                | Json
                | ClassDef
                | Class
                | Style
                | Include
                | Extend
                | True
                | False
        )
    }

    /// In the `WORD` category: an identifier or a keyword.
    pub fn is_word(self) -> bool {
        self == Kind::Identifier || self.is_keyword()
    }

    /// In the `LABEL_TEXT` category: what an unquoted label is made of.
    pub fn is_label_text(self) -> bool {
        use Kind::*;
        self.is_word()
            || matches!(
                self,
                Number
                    | At
                    | Comma
                    | Colon
                    | HashColor
                    | CssIdentifier
                    | CssEscapedComma
                    | Dash
                    | Dot
                    | Percent
                    | CssPunctuation
                    | LabelPunctuation
                    | LabelSymbol
            )
    }

    /// `isLabelToken`: label text or a string.
    pub fn is_label(self) -> bool {
        self.is_label_text() || matches!(self, Kind::PlainString | Kind::MarkdownString)
    }
}

/// A token: its type and its byte span in the lexed text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    /// The type.
    pub kind: Kind,
    /// Start, in bytes.
    pub start: usize,
    /// End, in bytes.
    pub end: usize,
}

/// A character no token of the current mode matches: Chevrotain reports it and the parse
/// fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexError {
    /// Where the unexpected character is.
    pub at: usize,
}

const fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The keywords, in Chevrotain's order, with their pattern and whether it ignores case.
const KEYWORDS: [(Kind, &str, bool); 20] = [
    (Kind::Usecase, "usecase-beta", false),
    (Kind::Actor, "actor", false),
    (Kind::SystemBoundary, "systemBoundary", false),
    (Kind::End, "end", false),
    (Kind::Direction, "direction", false),
    (Kind::Td, "TD", false),
    (Kind::Tb, "TB", false),
    (Kind::Bt, "BT", false),
    (Kind::Lr, "LR", false),
    (Kind::Rl, "RL", false),
    (Kind::Note, "note", false),
    (Kind::For, "for", false),
    (Kind::Json, "json", false),
    (Kind::ClassDef, "classDef", false),
    (Kind::Class, "class", false),
    (Kind::Style, "style", false),
    (Kind::Include, "include", true),
    (Kind::Extend, "extend", true),
    (Kind::True, "true", false),
    (Kind::False, "false", false),
];

/// `\w+` at `i`.
fn identifier(s: &[u8], i: usize) -> usize {
    s[i..].iter().take_while(|&&b| word(b)).count()
}

/// `(?:\d+\.\d+|\d+|\.\d+)(?:[A-Za-z]+)?` at `i`.
fn number(s: &[u8], i: usize) -> usize {
    let digits = |j: usize| {
        s[j.min(s.len())..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    let d = digits(i);
    let mut j = if d > 0 {
        if s.get(i + d) == Some(&b'.') && digits(i + d + 1) > 0 {
            i + d + 1 + digits(i + d + 1)
        } else {
            i + d
        }
    } else if s.get(i) == Some(&b'.') && digits(i + 1) > 0 {
        i + 1 + digits(i + 1)
    } else {
        return 0;
    };
    while j < s.len() && s[j].is_ascii_alphabetic() {
        j += 1;
    }
    j - i
}

/// `--[A-Z_a-z][\w-]*|[A-Z_a-z]\w*(?:-\w+)+` at `i`.
fn css_identifier(s: &[u8], i: usize) -> usize {
    let first = |b: u8| b.is_ascii_alphabetic() || b == b'_';
    if s[i..].starts_with(b"--") && s.get(i + 2).is_some_and(|&b| first(b)) {
        let j = i + 3;
        return 3 + s[j..].iter().take_while(|&&b| word(b) || b == b'-').count();
    }
    if !first(s[i]) {
        return 0;
    }
    let mut j = i + 1 + s[i + 1..].iter().take_while(|&&b| word(b)).count();
    let mut groups = 0;
    while s.get(j) == Some(&b'-') && s.get(j + 1).is_some_and(|&b| word(b)) {
        j += 1 + s[j + 1..].iter().take_while(|&&b| word(b)).count();
        groups += 1;
    }
    if groups == 0 { 0 } else { j - i }
}

/// Whether only spaces and tabs stand between the start of `i`'s line and `i`
/// (`isIndentedLineStart`).
fn indented_line_start(s: &[u8], i: usize) -> bool {
    for &b in s[..i].iter().rev() {
        match b {
            b'\n' | b'\r' => return true,
            b' ' | b'\t' => {}
            _ => return false,
        }
    }
    true
}

/// `^<keyword>[\t ]*<sep>` at `i`: the length up to and with `sep`.
fn keyword_then(s: &[u8], i: usize, keyword: &[u8], sep: u8) -> Option<usize> {
    if !s[i..].starts_with(keyword) {
        return None;
    }
    let mut j = i + keyword.len();
    while matches!(s.get(j), Some(b' ' | b'\t')) {
        j += 1;
    }
    (s.get(j) == Some(&sep)).then_some(j + 1 - i)
}

/// The length of the line from `i` (up to a line break).
fn rest_of_line(s: &[u8], i: usize) -> usize {
    s[i..]
        .iter()
        .take_while(|&&b| b != b'\n' && b != b'\r')
        .count()
}

/// `matchJsonObject`: a `{` and its balanced `}`, quotes and escapes respected.
fn json_object(s: &[u8], i: usize) -> usize {
    if s.get(i) != Some(&b'{') {
        return 0;
    }
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    for (j, &b) in s.iter().enumerate().skip(i) {
        if quoted {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                quoted = false;
            }
            continue;
        }
        if b == b'"' {
            quoted = true;
        } else if b == b'{' {
            depth += 1;
        } else if b == b'}' {
            depth -= 1;
            if depth == 0 {
                return j + 1 - i;
            }
        }
    }
    0
}

/// `json[\t ]+\w+[\t ]*@[\t ]*(?={)` at `i`.
fn json_declaration(s: &[u8], i: usize) -> usize {
    if !s[i..].starts_with(b"json") {
        return 0;
    }
    let spaces = |j: usize| {
        s[j..]
            .iter()
            .take_while(|&&b| b == b' ' || b == b'\t')
            .count()
    };
    let mut j = i + 4;
    let sp = spaces(j);
    if sp == 0 {
        return 0;
    }
    j += sp;
    let id = identifier(s, j);
    if id == 0 {
        return 0;
    }
    // `\w+[\t ]*@` backtracks into the id only if the id could end earlier, which a `@` after
    // the whole id makes moot: `\w+` is followed by spaces or `@`, never a word character.
    j += id;
    j += spaces(j);
    if s.get(j) != Some(&b'@') {
        return 0;
    }
    j += 1;
    j += spaces(j);
    if s.get(j) == Some(&b'{') { j - i } else { 0 }
}

/// The token of the default mode at `i` (not past the end).
fn default_token(s: &[u8], i: usize) -> Option<(Kind, usize)> {
    let b = s[i];
    let at = |p: &[u8]| s[i..].starts_with(p);
    // White space is skipped by the caller; markdown strings.
    if at(b"\"`") {
        let mut j = i + 2;
        while j + 1 < s.len() {
            if s[j] == b'`' && s[j + 1] == b'"' {
                return Some((Kind::MarkdownString, j + 2 - i));
            }
            j += 1;
        }
        return Some((Kind::UnclosedMarkdownString, s.len() - i));
    }
    if at(b"%%") && indented_line_start(s, i) {
        return Some((Kind::Comment, 2 + rest_of_line(s, i + 2)));
    }
    if b == b'\r' {
        return Some((
            Kind::NewLine,
            if s.get(i + 1) == Some(&b'\n') { 2 } else { 1 },
        ));
    }
    if b == b'\n' {
        return Some((Kind::NewLine, 1));
    }
    if b == b'a' && indented_line_start(s, i) {
        if let Some(open) = keyword_then(s, i, b"accDescr", b'{')
            && let Some(close) = s[i + open..].iter().position(|&c| c == b'}')
        {
            return Some((Kind::AccDescrBlock, open + close + 1));
        }
        if let Some(n) = keyword_then(s, i, b"accTitle", b':') {
            return Some((Kind::AccTitleLine, n + rest_of_line(s, i + n)));
        }
        if let Some(n) = keyword_then(s, i, b"accDescr", b':') {
            return Some((Kind::AccDescrLine, n + rest_of_line(s, i + n)));
        }
    }
    let n = json_declaration(s, i);
    if n > 0 {
        return Some((Kind::JsonDeclarationStart, n));
    }
    for (kind, pattern, fold) in KEYWORDS {
        let p = pattern.as_bytes();
        let hit = if fold {
            s.len() >= i + p.len() && s[i..i + p.len()].eq_ignore_ascii_case(p)
        } else {
            at(p)
        };
        if hit {
            // `longer_alt: IDENTIFIER`.
            let id = if word(b) { identifier(s, i) } else { 0 };
            return Some(if id > p.len() {
                (Kind::Identifier, id)
            } else {
                (kind, p.len())
            });
        }
    }
    let fixed: [(&[u8], Kind); 4] = [
        (b"--|>", Kind::Generalization),
        (b"..>", Kind::DependencyArrow),
        (b"<<", Kind::StereotypeStart),
        (b":::", Kind::ClassSeparator),
    ];
    for (p, kind) in fixed {
        if at(p) {
            return Some((kind, p.len()));
        }
    }
    let dashes = |j: usize| s[j..].iter().take_while(|&&c| c == b'-').count();
    if at(b"--") {
        let d = dashes(i);
        if s.get(i + d) == Some(&b'>') {
            return Some((Kind::ForwardSolid, d + 1));
        }
    }
    if at(b"<--") {
        return Some((Kind::BackwardSolid, 1 + dashes(i + 1)));
    }
    let fixed: [(&[u8], Kind); 4] = [
        (b"--o", Kind::ForwardCircle),
        (b"o--", Kind::BackwardCircle),
        (b"--x", Kind::ForwardCross),
        (b"x--", Kind::BackwardCross),
    ];
    for (p, kind) in fixed {
        if at(p) {
            return Some((kind, p.len()));
        }
    }
    if at(b"--") {
        return Some((Kind::MarkerlessSolid, dashes(i)));
    }
    let single = match b {
        b'@' if s.get(i + 1) == Some(&b'{') => return Some((Kind::MetadataStart, 2)),
        b'@' => Some(Kind::At),
        b'{' => Some(Kind::LeftBrace),
        b'}' => Some(Kind::RightBrace),
        b'[' => Some(Kind::LeftBracket),
        b']' => Some(Kind::RightBracket),
        b'(' => Some(Kind::LeftParen),
        b')' => Some(Kind::RightParen),
        b',' => Some(Kind::Comma),
        b':' => Some(Kind::Colon),
        _ => None,
    };
    if let Some(kind) = single {
        return Some((kind, 1));
    }
    if b == b'#' {
        let n = s[i + 1..]
            .iter()
            .take_while(|c| c.is_ascii_hexdigit())
            .count();
        if n > 0 {
            return Some((Kind::HashColor, n + 1));
        }
    }
    if b == b'"' || b == b'\'' {
        let n = s[i + 1..]
            .iter()
            .take_while(|&&c| c != b && c != b'\n' && c != b'\r')
            .count();
        if s.get(i + 1 + n) == Some(&b) {
            return Some((Kind::PlainString, n + 2));
        }
    }
    let n = css_identifier(s, i);
    if n > 0 {
        return Some((Kind::CssIdentifier, n));
    }
    if word(b) {
        // `longer_alt: NUMBER`.
        let id = identifier(s, i);
        let num = number(s, i);
        return Some(if num > id {
            (Kind::Number, num)
        } else {
            (Kind::Identifier, id)
        });
    }
    let num = number(s, i);
    if num > 0 {
        return Some((Kind::Number, num));
    }
    if at(b"\\,") {
        return Some((Kind::CssEscapedComma, 2));
    }
    let kind = match b {
        b'-' => Kind::Dash,
        b'.' => Kind::Dot,
        b'%' => Kind::Percent,
        b'!' | b'#' | b'$' | b'&' | b'*' | b'+' | b'/' | b'=' | b'?' | b'^' | b'_' | b'|'
        | b'~' => Kind::CssPunctuation,
        b';' | b'<' | b'>' | b'\\' | b'`' => Kind::LabelPunctuation,
        _ => {
            // `[^\t\n\r !-~]+`: control characters and everything outside ASCII.
            let symbol = |c: u8| !matches!(c, b'\t' | b'\n' | b'\r' | b' '..=b'~');
            if symbol(b) {
                let n = s[i..].iter().take_while(|&&c| symbol(c)).count();
                return Some((Kind::LabelSymbol, n));
            }
            return None;
        }
    };
    Some((kind, 1))
}

/// The lexer's modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Default,
    JsonBody,
    Stereotype,
}

/// Lexes `text` (the cleaned diagram text) into tokens, white space dropped, ending with
/// [`Kind::Eof`].
///
/// # Errors
///
/// The first character no token of the current mode matches.
pub fn lex(text: &str) -> Result<Vec<Token>, LexError> {
    let s = text.as_bytes();
    let mut tokens = Vec::new();
    let mut modes = vec![Mode::Default];
    let mut i = 0;
    while i < s.len() {
        let mode = *modes.last().unwrap_or(&Mode::Default);
        let (kind, len) = match mode {
            Mode::Default => {
                if matches!(s[i], b' ' | b'\t') {
                    i += s[i..]
                        .iter()
                        .take_while(|&&b| b == b' ' || b == b'\t')
                        .count();
                    continue;
                }
                default_token(s, i).ok_or(LexError { at: i })?
            }
            Mode::JsonBody => {
                let n = json_object(s, i);
                if n > 0 {
                    (Kind::JsonObjectLiteral, n)
                } else if s[i] == b'{' {
                    (Kind::UnclosedJsonObjectLiteral, s.len() - i)
                } else {
                    return Err(LexError { at: i });
                }
            }
            Mode::Stereotype => {
                if s[i..].starts_with(b">>") {
                    (Kind::StereotypeEnd, 2)
                } else {
                    let line = rest_of_line(s, i);
                    let close = s[i..i + line].windows(2).position(|w| w == b">>");
                    let text = close.filter(|&n| !js_trim(&text[i..i + n]).is_empty());
                    match text {
                        Some(n) => (Kind::StereotypeText, n),
                        None if line > 0 => (Kind::UnclosedStereotypeText, line),
                        None => return Err(LexError { at: i }),
                    }
                }
            }
        };
        // Lengths always end on character boundaries: every pattern stops at ASCII or runs to
        // the end of a run of non-ASCII bytes.
        match kind {
            Kind::JsonDeclarationStart => modes.push(Mode::JsonBody),
            Kind::StereotypeStart => modes.push(Mode::Stereotype),
            Kind::JsonObjectLiteral
            | Kind::UnclosedJsonObjectLiteral
            | Kind::StereotypeEnd
            | Kind::UnclosedStereotypeText => {
                modes.pop();
            }
            _ => {}
        }
        tokens.push(Token {
            kind,
            start: i,
            end: i + len,
        });
        i += len;
    }
    tokens.push(Token {
        kind: Kind::Eof,
        start: s.len(),
        end: s.len(),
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
    fn keywords_give_way_to_longer_identifiers() {
        use Kind::*;
        assert_eq!(kinds("actor actors"), [Actor, Identifier, Eof]);
        assert_eq!(kinds("INCLUDE Include"), [Include, Include, Eof]);
        assert_eq!(kinds("1.5px 1mg 12"), [Number, Identifier, Identifier, Eof]);
        assert_eq!(
            kinds("max-width --x --y"),
            [
                CssIdentifier,
                ForwardCross,
                MarkerlessSolid,
                Identifier,
                Eof
            ]
        );
        assert_eq!(
            kinds("o-- x--> a"),
            [
                BackwardCircle,
                BackwardCross,
                LabelPunctuation,
                Identifier,
                Eof
            ]
        );
    }

    #[test]
    fn modes() {
        use Kind::*;
        assert_eq!(
            kinds("json a @ {\"x\": \"}\"} <<s>>"),
            [
                JsonDeclarationStart,
                JsonObjectLiteral,
                StereotypeStart,
                StereotypeText,
                StereotypeEnd,
                Eof
            ]
        );
        assert!(lex("<<\n").is_err());
        assert!(lex("\"abc").is_err());
    }
}
