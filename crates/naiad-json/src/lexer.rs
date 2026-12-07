// Ported from @mermaid-js/diagram-json 13.0.0-beta.5, `src/parser/lexer.ts` and
// `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The JSON diagram lexer (spec #1519, D793): the token rules of `grammar/json.ebnf`, in its
//! two modes. Outside the JSON value (`INITIAL`) a line break is a token, blanks are skipped,
//! and a `%%` comment or a `%%{…}%%` directive is trivia. Inside `{…}` or `[…]` (`body`) all
//! white space is skipped, as RFC 8259 reads it, and a `%%` is no token: JSON has no comments.
//!
//! It lexes the source as written, in UTF-16 code units. The lexer is loose where the parser
//! is exact: a string runs to its closing quote or the end of its line, a number is a run of
//! number characters and a name a run of letters. The parser checks each against RFC 8259.
//!
//! Not ported: the YAML body's kinds (the second PR) and the language service's probe.

use std::collections::HashMap;

use naiad_core::parser_kit::{FIRST_DIAGRAM_KIND, KindSet, TokenStream, TokenWriter, kind};

const F: u16 = FIRST_DIAGRAM_KIND;

/// The `json` or `json-beta` header.
pub const HEADER: u16 = F;
/// `{`.
pub const LBRACE: u16 = F + 1;
/// `}`.
pub const RBRACE: u16 = F + 2;
/// `[`.
pub const LBRACKET: u16 = F + 3;
/// `]`.
pub const RBRACKET: u16 = F + 4;
/// `:`, between a key and its value.
pub const COLON: u16 = F + 5;
/// `,`, between members or items.
pub const COMMA: u16 = F + 6;
/// A `"…"` string, quotes included: a key or a value.
pub const STRING: u16 = F + 7;
/// A number, as written.
pub const NUMBER: u16 = F + 8;
/// `true`.
pub const TRUE: u16 = F + 9;
/// `false`.
pub const FALSE: u16 = F + 10;
/// `null`.
pub const NULL: u16 = F + 11;
/// `direction`, before `TB`, `BT`, `LR` or `RL` (#1524).
pub const DIRECTION: u16 = F + 12;
/// `TB`, `BT`, `LR` or `RL`: the value of a `direction` statement.
pub const DIRECTION_VALUE: u16 = F + 13;
/// `classDef`, before class names and styles (#1525).
pub const CLASS_DEF: u16 = F + 14;
/// `class`, before paths and a class name.
pub const CLASS: u16 = F + 15;
/// `style`, before a path and styles.
pub const STYLE: u16 = F + 16;
/// The names a `classDef` defines, `hot` or `hot,cold`: one token.
pub const CLASS_NAMES: u16 = F + 17;
/// The paths a `class` statement names, `fruits[1],address.city`: one token.
pub const PATHS: u16 = F + 18;
/// The path a `style` statement names.
pub const PATH: u16 = F + 19;
/// The class a `class` statement applies.
pub const CLASS_NAME: u16 = F + 20;
/// The styles of a `classDef` or `style`: the rest of the line, `fill:#f96,stroke:#333`.
pub const STYLES: u16 = F + 21;
/// The path before `@{` in a fold, `fruits[2].nutrients@{ view: collapsed }` (#1527).
pub const FOLD_PATH: u16 = F + 22;
/// The `@{ … }` of a fold, to its `}` or the end of the line.
pub const FOLD_DATA: u16 = F + 23;
/// `accTitle: …`, to a `%%` comment or the end of the line: one token.
pub const ACC_TITLE: u16 = F + 24;
/// `accDescr: …`, or `accDescr { … }` over several lines: one token.
pub const ACC_DESCR: u16 = F + 25;

/// Trivia for the JSON parser: `%%` comments and directives outside the JSON value.
pub const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE]);

const SPACE: u16 = 0x20;
const TAB: u16 = 0x09;
const LF: u16 = 0x0a;
const CR: u16 = 0x0d;
const PERCENT: u16 = 0x25;
const DQUOTE: u16 = 0x22;
const BACKSLASH: u16 = 0x5c;
const COLON_CH: u16 = 0x3a;
const LBRACE_CH: u16 = 0x7b;
const RBRACE_CH: u16 = 0x7d;
const AT: u16 = 0x40;
const DASH: u16 = 0x2d;

/// The kind a word is by its text.
fn word_kind(w: &[u16]) -> Option<u16> {
    let s = String::from_utf16(w).ok()?;
    Some(match s.as_str() {
        "json" | "json-beta" => HEADER,
        "true" => TRUE,
        "false" => FALSE,
        "null" => NULL,
        "direction" => DIRECTION,
        "TB" | "TD" | "BT" | "LR" | "RL" => DIRECTION_VALUE,
        "classDef" => CLASS_DEF,
        "class" => CLASS,
        "style" => STYLE,
        "accTitle" => ACC_TITLE,
        "accDescr" => ACC_DESCR,
        _ => return None,
    })
}

fn is_blank(c: u16) -> bool {
    c == SPACE || c == TAB
}

fn is_letter(c: u16) -> bool {
    matches!(c, 0x41..=0x5a | 0x61..=0x7a)
}

fn is_digit(c: u16) -> bool {
    (0x30..=0x39).contains(&c)
}

/// White space as RFC 8259 defines it.
fn is_json_space(c: u16) -> bool {
    c == SPACE || c == TAB || c == LF || c == CR
}

/// A character of a number, valid or not.
fn is_number_char(c: u16) -> bool {
    is_digit(c) || matches!(c, 0x2d | 0x2b | 0x2e | 0x45 | 0x65)
}

/// A character of a name.
fn is_word_char(c: u16) -> bool {
    is_letter(c) || is_digit(c) || c == DASH || c == 0x5f
}

/// A character a path may hold outside a quoted key.
fn is_path_char(c: u16) -> bool {
    is_letter(c) || is_digit(c) || matches!(c, 0x5f | 0x24 | 0x2e | 0x5b | 0x5d)
}

/// Whether `c` ends a name or a path: a blank or a line break.
fn is_gap(c: u16) -> bool {
    is_blank(c) || c == LF || c == CR
}

fn scan_while(src: &[u16], at: usize, pred: impl Fn(u16) -> bool) -> usize {
    let mut i = at;
    while i < src.len() && pred(src[i]) {
        i += 1;
    }
    i
}

/// The next `\n` or `\r` at or after `at`, or the end.
fn line_end(src: &[u16], at: usize) -> usize {
    scan_while(src, at, |c| c != LF && c != CR)
}

/// The length of the line break at `at`.
fn newline_at(src: &[u16], at: usize) -> usize {
    match src.get(at) {
        Some(&LF) => 1,
        Some(&CR) if src.get(at + 1) == Some(&LF) => 2,
        Some(&CR) => 1,
        _ => 0,
    }
}

/// The end of the code point at `i`.
fn code_point_end(src: &[u16], i: usize) -> usize {
    if (0xd800..0xdc00).contains(&src[i])
        && src.get(i + 1).is_some_and(|c| (0xdc00..0xe000).contains(c))
    {
        i + 2
    } else {
        i + 1
    }
}

/// The end of the string that opens at `i`: after its closing quote, or the end of its line.
fn string_end(src: &[u16], i: usize) -> usize {
    let stop = line_end(src, i);
    let mut j = i + 1;
    while j < stop {
        let c = src[j];
        if c == DQUOTE {
            return j + 1;
        }
        j += if c == BACKSLASH { 2 } else { 1 };
    }
    stop
}

/// The first `c` in `src[i…stop)`, or `stop`.
fn index_before(src: &[u16], c: u16, i: usize, stop: usize) -> usize {
    let mut j = i;
    while j < stop && src[j] != c {
        j += 1;
    }
    j
}

/// Where a `%%` comment starts on the line of `i`, from `i`; or the end of the line.
fn comment_or_line_end(src: &[u16], i: usize) -> usize {
    let stop = line_end(src, i);
    let mut j = index_before(src, PERCENT, i, stop);
    while j < stop && src.get(j + 1) != Some(&PERCENT) {
        j = index_before(src, PERCENT, j + 1, stop);
    }
    j
}

fn styles_end(src: &[u16], i: usize) -> usize {
    let mut end = comment_or_line_end(src, i);
    while end > i && is_blank(src[end - 1]) {
        end -= 1;
    }
    end
}

/// Where the path at `i` ends when `@{` follows it right away, the start of a fold (#1527).
fn fold_path_end(src: &[u16], i: usize) -> Option<usize> {
    let mut j = i;
    while j < src.len() {
        let c = src[j];
        if c == DQUOTE {
            j = string_end(src, j);
        } else if is_path_char(c) {
            j += 1;
        } else {
            break;
        }
    }
    (j > i && src.get(j) == Some(&AT) && src.get(j + 1) == Some(&LBRACE_CH)).then_some(j)
}

/// Where the `accTitle` or `accDescr` statement whose keyword ends at `i` ends, if either form
/// follows the keyword.
fn accessibility_end(src: &[u16], i: usize, kind: u16) -> Option<usize> {
    let j = scan_while(src, i, is_blank);
    match src.get(j) {
        Some(&COLON_CH) => Some(comment_or_line_end(src, j + 1)),
        Some(&LBRACE_CH) if kind == ACC_DESCR => {
            let close = index_before(src, RBRACE_CH, j, src.len());
            Some(if close < src.len() { close + 1 } else { close })
        }
        _ => None,
    }
}

/// The end of the name at `i`: the next blank or line break.
fn word_end(src: &[u16], i: usize) -> usize {
    scan_while(src, i, |c| !is_gap(c))
}

/// The end of the path at `i`: the next blank or line break outside a quoted key.
fn path_end(src: &[u16], i: usize) -> usize {
    let mut j = i;
    while j < src.len() {
        let c = src[j];
        if is_gap(c) {
            break;
        }
        j = if c == DQUOTE {
            string_end(src, j)
        } else {
            j + 1
        };
    }
    j
}

/// The part of a statement line that comes next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    ClassDef,
    Class,
    Style,
    ClassName,
    Styles,
    Fold,
    FoldEnd,
    /// After `direction` on a statement line before a YAML body.
    Direction,
}

/// One lex: `kind` and `end` hold the token the last [`Lexer::scan`] read.
struct Lexer<'a> {
    src: &'a [u16],
    /// The kind read; `None` for skipped white space.
    kind: Option<u16>,
    end: usize,
    /// How many `{` and `[` are open.
    depth: usize,
    statement: Option<Mode>,
    directive_end: HashMap<usize, usize>,
    /// Statement lines before a YAML body: no header word, brackets open nothing, and
    /// `direction` takes its value as a statement token.
    statement_only: bool,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a [u16], directives: &[(usize, usize)], statement_only: bool) -> Self {
        Lexer {
            src,
            kind: None,
            end: 0,
            depth: 0,
            statement: None,
            directive_end: directives.iter().copied().collect(),
            statement_only,
        }
    }

    fn take(&mut self, kind: Option<u16>, end: usize) {
        self.kind = kind;
        self.end = end;
    }

    fn scan(&mut self, i: usize) {
        let c = self.src[i];
        if self.statement.is_some() {
            return self.statement_token(i, c);
        }
        let inside = self.depth > 0;
        let space: fn(u16) -> bool = if inside { is_json_space } else { is_blank };
        if space(c) {
            let end = scan_while(self.src, i, space);
            self.take(None, end);
        } else if inside || !(self.outside(i, c) || self.fold_path(i)) {
            self.value(i, c);
        }
    }

    fn fold_path(&mut self, i: usize) -> bool {
        let Some(end) = fold_path_end(self.src, i) else {
            return false;
        };
        self.statement = Some(Mode::Fold);
        self.take(Some(FOLD_PATH), end);
        true
    }

    fn statement_token(&mut self, i: usize, c: u16) {
        let src = self.src;
        let nl = newline_at(src, i);
        if nl > 0 {
            self.statement = None;
            return self.take(Some(kind::NEWLINE), i + nl);
        }
        if is_blank(c) {
            return self.take(None, scan_while(src, i, is_blank));
        }
        // A `%%` after a blank ends the statement: the rest of the line is a comment.
        if c == PERCENT && src.get(i + 1) == Some(&PERCENT) {
            return self.take(Some(kind::COMMENT), line_end(src, i));
        }
        match self.statement {
            Some(Mode::Direction) => {
                let end = word_end(src, i);
                let k = word_kind(&src[i..end]).filter(|&k| k == DIRECTION_VALUE);
                self.take(Some(k.unwrap_or(kind::ERROR)), end);
            }
            Some(Mode::Fold | Mode::FoldEnd) => self.fold_token(i),
            Some(Mode::Styles) => self.take(Some(STYLES), styles_end(src, i)),
            Some(Mode::ClassDef) => {
                self.statement = Some(Mode::Styles);
                self.take(Some(CLASS_NAMES), word_end(src, i));
            }
            Some(Mode::Class) => {
                self.statement = Some(Mode::ClassName);
                self.take(Some(PATHS), path_end(src, i));
            }
            Some(Mode::Style) => {
                self.statement = Some(Mode::Styles);
                self.take(Some(PATH), path_end(src, i));
            }
            Some(Mode::ClassName) | None => {
                self.statement = None;
                self.take(Some(CLASS_NAME), word_end(src, i));
            }
        }
    }

    fn fold_token(&mut self, i: usize) {
        let src = self.src;
        if self.statement == Some(Mode::FoldEnd) {
            return self.take(Some(kind::ERROR), word_end(src, i));
        }
        self.statement = Some(Mode::FoldEnd);
        let stop = line_end(src, i);
        let close = index_before(src, RBRACE_CH, i, stop);
        self.take(Some(FOLD_DATA), if close < stop { close + 1 } else { stop });
    }

    fn outside(&mut self, i: usize, c: u16) -> bool {
        let src = self.src;
        let nl = newline_at(src, i);
        if nl > 0 {
            self.take(Some(kind::NEWLINE), i + nl);
            return true;
        }
        if c != PERCENT || src.get(i + 1) != Some(&PERCENT) {
            return false;
        }
        match self.directive_end.get(&i) {
            None => self.take(Some(kind::COMMENT), line_end(src, i)),
            Some(&end) => self.take(Some(kind::DIRECTIVE), end),
        }
        true
    }

    fn value(&mut self, i: usize, c: u16) {
        let src = self.src;
        let punctuation = match c {
            0x7b => Some(LBRACE),
            0x7d => Some(RBRACE),
            0x5b => Some(LBRACKET),
            0x5d => Some(RBRACKET),
            0x3a => Some(COLON),
            0x2c => Some(COMMA),
            _ => None,
        };
        if c == DQUOTE {
            self.take(Some(STRING), string_end(src, i));
        } else if let Some(p) = punctuation {
            if self.statement_only {
            } else if p == LBRACE || p == LBRACKET {
                self.depth += 1;
            } else if (p == RBRACE || p == RBRACKET) && self.depth > 0 {
                self.depth -= 1;
            }
            self.take(Some(p), i + 1);
        } else if is_digit(c) || c == DASH {
            self.take(Some(NUMBER), scan_while(src, i, is_number_char));
        } else if is_letter(c) {
            self.word(i);
        } else {
            self.take(Some(kind::ERROR), code_point_end(src, i));
        }
    }

    fn word(&mut self, i: usize) {
        let end = scan_while(self.src, i, is_word_char);
        let k = word_kind(&self.src[i..end]);
        let fits = k.is_some_and(|k| {
            !(self.statement_only && k == HEADER)
                && (self.depth == 0 || matches!(k, TRUE | FALSE | NULL))
        });
        let Some(k) = k.filter(|_| fits) else {
            return self.take(Some(kind::ERROR), end);
        };
        if k == ACC_TITLE || k == ACC_DESCR {
            return match accessibility_end(self.src, end, k) {
                Some(stop) => self.take(Some(k), stop),
                None => self.take(Some(kind::ERROR), end),
            };
        }
        self.take(Some(k), end);
        self.statement = match k {
            CLASS_DEF => Some(Mode::ClassDef),
            CLASS => Some(Mode::Class),
            STYLE => Some(Mode::Style),
            DIRECTION if self.statement_only => Some(Mode::Direction),
            _ => None,
        };
    }
}

/// Lexes `src[from…]`. `directives` are the preprocess layer's directive ranges (in UTF-16
/// units): one that starts outside the JSON value is one trivia token.
pub fn lex(src: &[u16], from: usize, directives: &[(usize, usize)]) -> TokenStream {
    let mut w = TokenWriter::new(src.len() / 4 + 4);
    let mut lexer = Lexer::new(src, directives, false);
    let mut i = from;
    while i < src.len() {
        lexer.scan(i);
        if let Some(k) = lexer.kind {
            w.push(k, i, lexer.end);
        }
        i = lexer.end;
    }
    w.finish(src.len())
}

// ---- YAML diagrams ---------------------------------------------------------------------------
// Ported from @mermaid-js/diagram-json 13.0.0-beta.5, `src/parser/yaml-lexer.ts` and
// `src/parser/lexer.ts` (`scanYamlStatementLines`, `scanToLineEnd`).

/// `yaml(?:-beta)?(?![\w-])` at `i`: where it ends.
fn yaml_header_end(src: &[u16], i: usize) -> Option<usize> {
    if !naiad_core::parser_kit::starts_with(src, i, "yaml") {
        return None;
    }
    let mut end = i + 4;
    if naiad_core::parser_kit::starts_with(src, end, "-beta") {
        end += 5;
    }
    let word = |c: u16| c == DASH || c == 0x5f || (c < 0x80 && (c as u8).is_ascii_alphanumeric());
    // `/^yaml(?:-beta)?(?![\w-])/`: backing off `-beta` leaves a `-`, so it cannot help.
    (!src.get(end).is_some_and(|&c| word(c))).then_some(end)
}

/// The tokens of the rest of the line from `from` (statement tokens), its line break included.
fn scan_to_line_end(lexer: &mut Lexer, w: &mut TokenWriter, from: usize) -> usize {
    let mut i = from;
    while i < lexer.src.len() {
        lexer.scan(i);
        if let Some(k) = lexer.kind {
            w.push(k, i, lexer.end);
        }
        i = lexer.end;
        if lexer.kind == Some(kind::NEWLINE) {
            break;
        }
    }
    i
}

/// The header of a YAML diagram and the tokens before it: blank lines, comments and
/// directives; any other text is an `Error` token. Returns where the header's line ends.
fn scan_preamble_to_header(
    src: &[u16],
    from: usize,
    directives: &[(usize, usize)],
    w: &mut TokenWriter,
    fallback: Option<(usize, usize)>,
) -> usize {
    let dir_end: HashMap<usize, usize> = directives.iter().copied().collect();
    let mut lexer = Lexer::new(src, directives, true);
    let mut i = from;
    while i < src.len() {
        let c = src[i];
        if is_blank(c) {
            i = scan_while(src, i, is_blank);
            continue;
        }
        let nl = newline_at(src, i);
        if nl > 0 {
            w.push(kind::NEWLINE, i, i + nl);
            i += nl;
            continue;
        }
        if c == PERCENT && src.get(i + 1) == Some(&PERCENT) {
            let (k, end) = match dir_end.get(&i) {
                Some(&d) => (kind::DIRECTIVE, d),
                None => (kind::COMMENT, line_end(src, i)),
            };
            w.push(k, i, end);
            i = end;
            continue;
        }
        if let Some(end) = yaml_header_end(src, i) {
            w.push(HEADER, i, end);
            return scan_to_line_end(&mut lexer, w, end);
        }
        if let Some((start, end)) = fallback
            && i == start
        {
            w.push(HEADER, start, end);
            return scan_to_line_end(&mut lexer, w, end);
        }
        let end = code_point_end(src, i);
        w.push(kind::ERROR, i, end);
        i = end;
    }
    i
}

/// Whether the remainder after a statement keyword ending at `end` begins an operand (not a
/// YAML key or comment).
fn has_keyword_operand(src: &[u16], end: usize) -> bool {
    if end == src.len()
        || newline_at(src, end) > 0
        || (src[end] == PERCENT && src.get(end + 1) == Some(&PERCENT))
    {
        return true;
    }
    if !is_blank(src[end]) {
        return false;
    }
    let c = src.get(scan_while(src, end, is_blank)).copied();
    c != Some(COLON_CH) && c != Some(0x23)
}

/// Whether the non-blank text at `i` begins a statement line before a YAML body.
fn is_yaml_statement_start(src: &[u16], i: usize) -> bool {
    if fold_path_end(src, i).is_some() {
        return true;
    }
    let end = scan_while(src, i, is_word_char);
    let word = String::from_utf16_lossy(&src[i..end]);
    if word == "accTitle" || word == "accDescr" {
        let c = src.get(scan_while(src, end, is_blank)).copied();
        return c == Some(COLON_CH) || (word == "accDescr" && c == Some(LBRACE_CH));
    }
    matches!(word.as_str(), "direction" | "classDef" | "class" | "style")
        && has_keyword_operand(src, end)
}

/// The statement lines from `from` on, up to the YAML body. Returns where the body starts.
fn scan_yaml_statement_lines(
    src: &[u16],
    from: usize,
    lexer: &mut Lexer,
    w: &mut TokenWriter,
) -> usize {
    let mut line_start = from;
    while line_start < src.len() {
        let mut pos = line_start;
        let mut has_directive = false;
        while pos < src.len() {
            if is_blank(src[pos]) {
                pos = scan_while(src, pos, is_blank);
                continue;
            }
            let dir = if src[pos] == PERCENT && src.get(pos + 1) == Some(&PERCENT) {
                lexer.directive_end.get(&pos).copied()
            } else {
                None
            };
            let Some(dir) = dir else { break };
            w.push(kind::DIRECTIVE, pos, dir);
            pos = dir;
            has_directive = true;
        }
        if pos >= src.len() {
            return src.len();
        }
        let nl = newline_at(src, pos);
        if nl > 0 {
            w.push(kind::NEWLINE, pos, pos + nl);
            line_start = pos + nl;
            continue;
        }
        let comment = src[pos] == PERCENT && src.get(pos + 1) == Some(&PERCENT);
        if !comment && !is_yaml_statement_start(src, pos) {
            return if has_directive { pos } else { line_start };
        }
        line_start = scan_to_line_end(lexer, w, pos);
    }
    src.len()
}

/// Lexes a YAML diagram from `from` (after front matter): the header and the statement lines
/// before the YAML body, which the parser reads from the source. Returns the tokens (ending at
/// the body) and where the body starts. `fallback` is the header's range as the header scan
/// found it.
pub fn lex_yaml(
    src: &[u16],
    from: usize,
    directives: &[(usize, usize)],
    fallback: Option<(usize, usize)>,
) -> (TokenStream, usize) {
    let mut w = TokenWriter::new(64);
    let after_header = scan_preamble_to_header(src, from, directives, &mut w, fallback);
    let mut lexer = Lexer::new(src, directives, true);
    let body_start = scan_yaml_statement_lines(src, after_header, &mut lexer, &mut w);
    (w.finish(src.len()), body_start)
}
