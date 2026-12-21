// Ported from @mermaid-js/diagram-railroad 13.0.0, `src/parser/lexer.ts`,
// `src/parser/ir/lexer.ts`, `src/parser/ebnf/lexer.ts`, `src/parser/abnf/lexer.ts` and
// `src/parser/peg/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The four railroad lexers: the token types of v12's Chevrotain lexers for
//! `railroad.langium`, `railroad-ebnf.langium`, `railroad-abnf.langium` and
//! `railroad-peg.langium` (`@mermaid-js/parser@2.0.1`), each in its grammar's order.
//!
//! The first token type in order wins, except that a longer match of the type's longer
//! alternative replaces it (`choiceX` is a name, EBNF `(*…*)` a comment, not `(`); a keyword
//! written as a string has no boundary (`titleCase` is TITLE `title`, then a name); `\s` and `\S`
//! are JavaScript's; whitespace is `[\t \r\n]+`. Where no rule matches it writes one `Error`
//! token over the characters up to the next offset where one does. It lexes the text v12 lexed
//! (the source view cuts the comment lines, directives and dropped `;` v12 removed, tag quotes
//! read as `'`, and each `#name;` entity reads as `ﬂ`, the name and `¶`); every token maps back
//! to its range in the source. Offsets are UTF-16. Every scan is linear in the text.

use naiad_core::parser_kit::{
    HoleKind, QUOTE, SourceOffsets, SourceView, TokenStream, TokenWriter, code_point_end, cu,
    first_hole, index_of, is_digit, is_line_end, is_space, is_word, kind, local_offset,
    starts_with,
};

use crate::model::Notation;
use crate::tokens as t;

const TAB: u32 = 9;
const LF: u32 = 10;
const CR: u32 = 13;
const SPACE: u32 = 32;
const BANG: u32 = b'!' as u32;
const DQUOTE: u32 = b'"' as u32;
const HASH: u32 = b'#' as u32;
const PERCENT: u32 = b'%' as u32;
const AMP: u32 = b'&' as u32;
const APOSTROPHE: u32 = b'\'' as u32;
const LPAREN: u32 = b'(' as u32;
const RPAREN: u32 = b')' as u32;
const STAR: u32 = b'*' as u32;
const PLUS: u32 = b'+' as u32;
const COMMA: u32 = b',' as u32;
const DASH: u32 = b'-' as u32;
const DOT: u32 = b'.' as u32;
const SLASH: u32 = b'/' as u32;
const COLON: u32 = b':' as u32;
const SEMI: u32 = b';' as u32;
const LT: u32 = b'<' as u32;
const EQUALS: u32 = b'=' as u32;
const QUESTION: u32 = b'?' as u32;
const LBRACKET: u32 = b'[' as u32;
const BACKSLASH: u32 = b'\\' as u32;
const RBRACKET: u32 = b']' as u32;
const UNDERSCORE: u32 = b'_' as u32;
const LBRACE: u32 = b'{' as u32;
const PIPE: u32 = b'|' as u32;
const RBRACE: u32 = b'}' as u32;

/// The `kind` of a rule that matched and writes no token (whitespace).
const SKIP: u16 = u16::MAX;

/// The IR keywords, in the grammar's order.
const IR_KEYWORDS: [(&str, u16); 8] = [
    ("nonterminal", t::KW_NONTERMINAL),
    ("zeroOrMore", t::KW_ZERO_OR_MORE),
    ("oneOrMore", t::KW_ONE_OR_MORE),
    ("sequence", t::KW_SEQUENCE),
    ("optional", t::KW_OPTIONAL),
    ("terminal", t::KW_TERMINAL),
    ("special", t::KW_SPECIAL),
    ("choice", t::KW_CHOICE),
];

fn is_break(c: u32) -> bool {
    c == LF || c == CR
}

fn is_white(c: u32) -> bool {
    c == SPACE || c == TAB || c == LF || c == CR
}

fn is_blank(c: u32) -> bool {
    c == SPACE || c == TAB
}

fn is_letter(c: u32) -> bool {
    (u32::from(b'A')..=u32::from(b'Z')).contains(&c)
        || (u32::from(b'a')..=u32::from(b'z')).contains(&c)
}

fn is_hex(c: u32) -> bool {
    is_digit(c)
        || (u32::from(b'A')..=u32::from(b'F')).contains(&c)
        || (u32::from(b'a')..=u32::from(b'f')).contains(&c)
}

/// In `[A-Z_a-z]`.
fn is_id_start(c: u32) -> bool {
    is_letter(c) || c == UNDERSCORE
}

/// In `[\w-]`.
fn is_id_part(c: u32) -> bool {
    is_word(c) || c == DASH
}

/// The length of the line break at `p`: 2 for CRLF, 1 for LF or CR, else 0.
fn newline_at(s: &[u16], p: usize) -> usize {
    match cu(s, p) {
        LF => 1,
        CR if cu(s, p + 1) == LF => 2,
        CR => 1,
        _ => 0,
    }
}

/// Lexes the body `src[from…]` in `notation`; `view` is its source view (default options).
pub fn lex(notation: Notation, src: &[u16], from: usize, view: &SourceView) -> TokenStream {
    RailroadLexer::new(notation, src, from, view).run()
}

struct RailroadLexer<'a> {
    notation: Notation,
    src: &'a [u16],
    /// The text v12 lexed (tag quotes as `'`, entities as placeholders), plus v12's `\n`.
    text: Vec<u16>,
    /// Length of `text` without the appended line break.
    len: usize,
    n: usize,
    offsets: Option<SourceOffsets<'a>>,
    view: &'a SourceView,
    hole: usize,
    w: TokenWriter,
    p: usize,
    /// The kind of the last match of `scan`.
    kind: u16,
    /// Whether anything other than blanks, line breaks and trivia has been scanned yet (an
    /// unmatched character counts). The bare header keyword is only a header before that.
    seen_token: bool,
    /// A `"` (`[0]`) or `'` (`[1]`) string starting before this fails.
    string_fails: [usize; 2],
    /// Where the last `}` search started and what it found.
    brace: Option<(usize, Option<usize>)>,
    /// A YAML block whose body starts at or after this has no closing line.
    yaml_fails: usize,
    /// A directive whose body starts at or after this has no closing `}%%`.
    directive_fails: usize,
    /// A `/*` (`[0]`) or `(*` (`[1]`) comment whose body starts at or after this is never closed.
    comment_fails: [usize; 2],
}

impl<'a> RailroadLexer<'a> {
    fn new(notation: Notation, src: &'a [u16], from: usize, view: &'a SourceView) -> Self {
        let mut text = placeholders(tag_quotes(view));
        let len = text.len();
        text.push(10);
        let n = text.len();
        let p = local_offset(view, from);
        Self {
            notation,
            src,
            text,
            len,
            n,
            offsets: view.runs.as_deref().map(|r| SourceOffsets::new(r, 0)),
            view,
            hole: first_hole(view, from),
            w: TokenWriter::new(len.saturating_sub(p).div_ceil(4) + 8),
            p,
            kind: SKIP,
            seen_token: false,
            string_fails: [0, 0],
            brace: None,
            yaml_fails: usize::MAX,
            directive_fails: usize::MAX,
            comment_fails: [usize::MAX, usize::MAX],
        }
    }

    #[inline]
    fn ch(&self, i: usize) -> u32 {
        cu(&self.text, i)
    }

    fn run(mut self) -> TokenStream {
        // v12 trimmed leading blanks (after removing comment lines) before lexing.
        while self.p < self.len && is_space(self.ch(self.p)) {
            self.p += 1;
        }
        let mut error: Option<usize> = None;
        while self.p < self.n {
            let p = self.p;
            let c = self.ch(p);
            match self.scan(p, c) {
                None => {
                    self.seen_token = true;
                    error.get_or_insert(p);
                    self.p = code_point_end(&self.text, p);
                }
                Some(end) => {
                    if let Some(e) = error.take() {
                        self.emit(kind::ERROR, e, p);
                    }
                    if self.kind != SKIP {
                        self.emit(self.kind, p, end);
                    }
                    if self.kind != SKIP && !t::TRIVIA.has(self.kind) {
                        self.seen_token = true;
                    }
                    self.p = end;
                }
            }
        }
        self.trivia(self.src.len() + 1);
        self.w.finish(self.src.len())
    }

    fn matched(&mut self, k: u16, end: usize) -> Option<usize> {
        self.kind = k;
        Some(end)
    }

    fn scan(&mut self, p: usize, c: u32) -> Option<usize> {
        match self.notation {
            Notation::Ir => self.scan_ir(p, c),
            Notation::Ebnf => self.scan_ebnf(p, c),
            Notation::Abnf => self.scan_abnf(p, c),
            Notation::Peg => self.scan_peg(p, c),
        }
    }

    // --- IR -----------------------------------------------------------------------------------

    fn scan_ir(&mut self, p: usize, c: u32) -> Option<usize> {
        if is_id_start(c) {
            if let Some(e) = self.header("railroad", p) {
                return Some(e);
            }
            for (word, k) in IR_KEYWORDS {
                if !starts_with(&self.text, p, word) {
                    continue;
                }
                // RR_ID is the longer alternative.
                let id = self.id_end(p);
                return if id > p + word.len() {
                    self.matched(t::ID, id)
                } else {
                    self.matched(k, p + word.len())
                };
            }
        }
        let k = match c {
            EQUALS => Some(t::EQUALS),
            SEMI => Some(t::SEMI),
            LPAREN => Some(t::LPAREN),
            COMMA => Some(t::COMMA),
            RPAREN => Some(t::RPAREN),
            _ => None,
        };
        if let Some(k) = k {
            return self.matched(k, p + 1);
        }
        if is_id_start(c) {
            if let Some(e) = self.accessibility(p) {
                return Some(e);
            }
            let e = self.id_end(p);
            return self.matched(t::ID, e);
        }
        if (c == DQUOTE || c == APOSTROPHE)
            && let Some(e) = self.string(p, c)
        {
            return Some(e);
        }
        if let Some(e) = self.hidden(p, c, true) {
            return Some(e);
        }
        self.comment(p, SLASH, t::BLOCK_COMMENT)
    }

    // --- EBNF ---------------------------------------------------------------------------------

    fn scan_ebnf(&mut self, p: usize, c: u32) -> Option<usize> {
        if is_id_start(c)
            && let Some(e) = self.header("railroad-ebnf", p)
        {
            return Some(e);
        }
        if c == COLON && starts_with(&self.text, p, "::=") {
            return self.matched(t::DEFINE, p + 3);
        }
        if c == LPAREN {
            if let Some(e) = self.comment(p, LPAREN, t::ISO_COMMENT) {
                return Some(e);
            }
            return self.matched(t::LPAREN, p + 1);
        }
        if c == QUESTION {
            if let Some(e) = self.special(p) {
                return Some(e);
            }
            return self.matched(t::QUESTION, p + 1);
        }
        if c == DASH {
            if let Some(e) = self.yaml(p) {
                return Some(e);
            }
            return self.matched(t::MINUS, p + 1);
        }
        let k = match c {
            EQUALS => Some(t::EQUALS),
            SEMI => Some(t::SEMI),
            PIPE => Some(t::PIPE),
            COMMA => Some(t::COMMA),
            RPAREN => Some(t::RPAREN),
            LBRACKET => Some(t::LBRACKET),
            RBRACKET => Some(t::RBRACKET),
            LBRACE => Some(t::LBRACE),
            RBRACE => Some(t::RBRACE),
            STAR => Some(t::STAR),
            PLUS => Some(t::PLUS),
            _ => None,
        };
        if let Some(k) = k {
            return self.matched(k, p + 1);
        }
        if is_id_start(c) {
            if let Some(e) = self.accessibility(p) {
                return Some(e);
            }
            let e = self.id_end(p);
            return self.matched(t::ID, e);
        }
        if (c == DQUOTE || c == APOSTROPHE)
            && let Some(e) = self.string(p, c)
        {
            return Some(e);
        }
        if let Some(e) = self.hidden(p, c, false) {
            return Some(e);
        }
        self.comment(p, SLASH, t::BLOCK_COMMENT)
    }

    /// EBNF_SPECIAL_SEQUENCE: `\?(?=[^?;]*[^?\s;][^?;]*\?)[^?;]*\?`.
    fn special(&mut self, p: usize) -> Option<usize> {
        let mut filled = false;
        let mut j = p + 1;
        while j < self.n {
            let c = self.ch(j);
            if c == SEMI {
                return None;
            }
            if c == QUESTION {
                return if filled {
                    self.matched(t::SPECIAL, j + 1)
                } else {
                    None
                };
            }
            if !filled && !is_space(c) {
                filled = true;
            }
            j += 1;
        }
        None
    }

    // --- ABNF ---------------------------------------------------------------------------------

    fn scan_abnf(&mut self, p: usize, c: u32) -> Option<usize> {
        if is_letter(c)
            && let Some(e) = self.header("railroad-abnf", p)
        {
            return Some(e);
        }
        if c == SEMI {
            // ABNF_COMMENT `;[^\n\r]*` is the longer alternative.
            let end = self.line_end(p + 1);
            return if end > p + 1 {
                self.matched(t::SEMI_COMMENT, end)
            } else {
                self.matched(t::SEMI, p + 1)
            };
        }
        let k = match c {
            EQUALS => Some(t::EQUALS),
            SLASH => Some(t::SLASH),
            LPAREN => Some(t::LPAREN),
            RPAREN => Some(t::RPAREN),
            LBRACKET => Some(t::LBRACKET),
            RBRACKET => Some(t::RBRACKET),
            _ => None,
        };
        if let Some(k) = k {
            return self.matched(k, p + 1);
        }
        if is_letter(c) {
            if let Some(e) = self.accessibility(p) {
                return Some(e);
            }
            let mut j = p + 1;
            while j < self.n && {
                let d = self.ch(j);
                is_letter(d) || is_digit(d) || d == DASH
            } {
                j += 1;
            }
            return self.matched(t::ID, j);
        }
        if c == DQUOTE
            && let Some(close) = index_of(&self.text, "\"", p + 1)
        {
            return self.matched(t::STRING, close + 1);
        }
        if c == PERCENT
            && let Some(e) = self.num_val(p)
        {
            return Some(e);
        }
        if is_digit(c) || c == STAR {
            return self.repeat(p);
        }
        self.hidden(p, c, true)
    }

    /// ABNF_NUMVAL: `%[xXdDbB][0-9A-Fa-f]+(?:-[0-9A-Fa-f]+|\.[0-9A-Fa-f]+)*`.
    fn num_val(&mut self, p: usize) -> Option<usize> {
        let lower = self.ch(p + 1) | 0x20;
        if lower != 0x78 && lower != 0x64 && lower != 0x62 {
            return None;
        }
        let mut j = self.hex(p + 2);
        if j == p + 2 {
            return None;
        }
        loop {
            let c = self.ch(j);
            if c != DASH && c != DOT {
                break;
            }
            let k = self.hex(j + 1);
            if k == j + 1 {
                break;
            }
            j = k;
        }
        self.matched(t::NUM_VAL, j)
    }

    fn hex(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && is_hex(self.ch(j)) {
            j += 1;
        }
        j
    }

    /// ABNF_REPEAT `[0-9]*\*[0-9]*`, else ABNF_EXACT_REPEAT `[0-9]+`, at a digit or `*`.
    fn repeat(&mut self, p: usize) -> Option<usize> {
        let mut j = p;
        while j < self.n && is_digit(self.ch(j)) {
            j += 1;
        }
        if self.ch(j) != STAR {
            return self.matched(t::EXACT_REPEAT, j);
        }
        j += 1;
        while j < self.n && is_digit(self.ch(j)) {
            j += 1;
        }
        self.matched(t::REPEAT, j)
    }

    // --- PEG ----------------------------------------------------------------------------------

    fn scan_peg(&mut self, p: usize, c: u32) -> Option<usize> {
        if is_id_start(c)
            && let Some(e) = self.header("railroad-peg", p)
        {
            return Some(e);
        }
        if c == LT && self.ch(p + 1) == DASH {
            return self.matched(t::ARROW, p + 2);
        }
        let k = match c {
            SEMI => Some(t::SEMI),
            SLASH => Some(t::SLASH),
            AMP => Some(t::AMP),
            BANG => Some(t::BANG),
            QUESTION => Some(t::QUESTION),
            STAR => Some(t::STAR),
            PLUS => Some(t::PLUS),
            LPAREN => Some(t::LPAREN),
            RPAREN => Some(t::RPAREN),
            DOT => Some(t::DOT),
            _ => None,
        };
        if let Some(k) = k {
            return self.matched(k, p + 1);
        }
        if is_id_start(c) {
            if let Some(e) = self.accessibility(p) {
                return Some(e);
            }
            let e = self.id_end(p);
            return self.matched(t::ID, e);
        }
        if (c == DQUOTE || c == APOSTROPHE)
            && let Some(e) = self.string(p, c)
        {
            return Some(e);
        }
        if let Some(e) = self.hidden(p, c, true) {
            return Some(e);
        }
        if c == HASH {
            let e = self.line_end(p + 1);
            return self.matched(t::HASH_COMMENT, e);
        }
        None
    }

    // --- rules every grammar has --------------------------------------------------------------

    /// The header keyword: `{bare}-beta(?:(?=%%)|(?!\S))`, or the bare `{bare}` the same way
    /// only before any other token (D946, where the bare keyword is also an identifier).
    fn header(&mut self, bare: &str, p: usize) -> Option<usize> {
        let beta = format!("{bare}-beta");
        if let Some(e) = self.header_word(&beta, p) {
            return Some(e);
        }
        if self.seen_token {
            return None;
        }
        self.header_word(bare, p)
    }

    /// The header keyword `word(?:(?=%%)|(?!\S))`.
    fn header_word(&mut self, word: &str, p: usize) -> Option<usize> {
        if !starts_with(&self.text, p, word) {
            return None;
        }
        let q = p + word.len();
        let c = self.ch(q);
        let ok = q >= self.n || is_space(c) || (c == PERCENT && self.ch(q + 1) == PERCENT);
        if ok { self.matched(t::HEADER, q) } else { None }
    }

    /// TITLE, ACC_TITLE and ACC_DESCR at `p`.
    fn accessibility(&mut self, p: usize) -> Option<usize> {
        if starts_with(&self.text, p, "title") {
            let r = p + 5;
            let e = if is_blank(self.ch(r)) {
                self.line_tail(r + 1)
            } else {
                r
            };
            return self.matched(t::TITLE, e);
        }
        if starts_with(&self.text, p, "accTitle") {
            let r = self.blanks(p + 8);
            if self.ch(r) == COLON {
                let e = self.line_tail(r + 1);
                return self.matched(t::ACC_TITLE, e);
            }
            return None;
        }
        if starts_with(&self.text, p, "accDescr")
            && let Some(e) = self.acc_descr(p + 8)
        {
            return self.matched(t::ACC_DESCR, e);
        }
        None
    }

    /// After `accDescr`: `[\t ]*:` and a line tail, or `\s*{[^}]*}`.
    fn acc_descr(&mut self, r: usize) -> Option<usize> {
        let colon = self.blanks(r);
        if self.ch(colon) == COLON {
            return Some(self.line_tail(colon + 1));
        }
        let mut b = colon;
        while b < self.n && is_space(self.ch(b)) {
            b += 1;
        }
        if self.ch(b) != LBRACE {
            return None;
        }
        self.close_brace(b + 1).map(|c| c + 1)
    }

    /// `[A-Z_a-z][\w-]*` at `p`: its end.
    fn id_end(&self, p: usize) -> usize {
        let mut j = p + 1;
        while j < self.n && is_id_part(self.ch(j)) {
            j += 1;
        }
        j
    }

    /// STRING in IR, EBNF and PEG: `"([^"\\]|\\.)*"` or the same with `'`.
    fn string(&mut self, p: usize, quote: u32) -> Option<usize> {
        let k = usize::from(quote != DQUOTE);
        if p < self.string_fails[k] {
            return None;
        }
        let n = self.n;
        let mut j = p + 1;
        while j < n {
            let c = self.ch(j);
            if c == quote {
                return self.matched(t::STRING, j + 1);
            }
            if c == BACKSLASH {
                if j + 1 >= n || is_line_end(self.ch(j + 1)) {
                    break;
                }
                j += 2;
            } else {
                j += 1;
            }
        }
        self.string_fails[k] = j;
        None
    }

    /// Whitespace (skipped), then YAML (when `yaml`), DIRECTIVE and the `%%` comment.
    fn hidden(&mut self, p: usize, c: u32, yaml: bool) -> Option<usize> {
        if is_white(c) {
            let mut j = p + 1;
            while j < self.n && is_white(self.ch(j)) {
                j += 1;
            }
            return self.matched(SKIP, j);
        }
        if yaml
            && c == DASH
            && let Some(e) = self.yaml(p)
        {
            return Some(e);
        }
        if c == PERCENT && self.ch(p + 1) == PERCENT {
            if let Some(e) = self.directive(p) {
                return Some(e);
            }
            let e = self.line_end(p + 2);
            return self.matched(kind::COMMENT, e);
        }
        None
    }

    /// YAML: `---[\t ]*\r?\n(?:[\S\s]*?\r?\n)?---(?:\r?\n|(?!\S))`.
    fn yaml(&mut self, p: usize) -> Option<usize> {
        if !starts_with(&self.text, p, "---") {
            return None;
        }
        let b = self.blanks(p + 3);
        let nl = newline_at(&self.text, b);
        if nl == 0 {
            return None;
        }
        let body = b + nl;
        if body >= self.yaml_fails {
            return None;
        }
        let mut k = body + 1;
        while k < self.n {
            if is_break(self.ch(k - 1))
                && starts_with(&self.text, k, "---")
                && let Some(e) = self.closer(k + 3)
            {
                return self.matched(t::YAML, e);
            }
            k += 1;
        }
        if starts_with(&self.text, body, "---")
            && let Some(e) = self.closer(body + 3)
        {
            return self.matched(t::YAML, e);
        }
        self.yaml_fails = body;
        None
    }

    /// DIRECTIVE: `%%{[\S\s]*?}%%(?:\r?\n|(?!\S))`.
    fn directive(&mut self, p: usize) -> Option<usize> {
        if self.ch(p + 2) != LBRACE {
            return None;
        }
        let body = p + 3;
        if body >= self.directive_fails {
            return None;
        }
        let mut from = body;
        while let Some(k) = index_of(&self.text, "}%%", from) {
            if let Some(e) = self.closer(k + 3) {
                return self.matched(kind::DIRECTIVE, e);
            }
            from = k + 1;
        }
        self.directive_fails = body;
        None
    }

    /// `/* … */` (`open` `/`) or `(* … *)` (`open` `(`) at `p`, as `k`.
    fn comment(&mut self, p: usize, open: u32, k: u16) -> Option<usize> {
        if self.ch(p) != open || self.ch(p + 1) != STAR {
            return None;
        }
        let i = usize::from(open != SLASH);
        let body = p + 2;
        if body >= self.comment_fails[i] {
            return None;
        }
        let close = index_of(&self.text, if open == SLASH { "*/" } else { "*)" }, body);
        if let Some(c) = close {
            return self.matched(k, c + 2);
        }
        self.comment_fails[i] = body;
        None
    }

    /// `(?:\r?\n|(?!\S))` at `q`: its end.
    fn closer(&self, q: usize) -> Option<usize> {
        let nl = newline_at(&self.text, q);
        if nl > 0 {
            return Some(q + nl);
        }
        (q >= self.n || is_space(self.ch(q))).then_some(q)
    }

    // --- scans --------------------------------------------------------------------------------

    fn blanks(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && is_blank(self.ch(j)) {
            j += 1;
        }
        j
    }

    fn line_end(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && !is_break(self.ch(j)) {
            j += 1;
        }
        j
    }

    /// `[^\n\r]*?(?=%%)|[^\n\r]*` from `q`.
    fn line_tail(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n {
            let c = self.ch(j);
            if is_break(c) || (c == PERCENT && self.ch(j + 1) == PERCENT) {
                break;
            }
            j += 1;
        }
        j
    }

    /// The first `}` at or after `q`; one search serves every start before what it found.
    fn close_brace(&mut self, q: usize) -> Option<usize> {
        if let Some((from, at)) = self.brace
            && q >= from
            && at.is_none_or(|a| q <= a)
        {
            return at;
        }
        let at = self.text[q.min(self.n)..]
            .iter()
            .position(|&c| u32::from(c) == RBRACE)
            .map(|k| q + k);
        self.brace = Some((q, at));
        at
    }

    // --- offsets and output -------------------------------------------------------------------

    fn source(&mut self, i: usize) -> usize {
        if i >= self.len {
            return self.src.len();
        }
        match self.offsets.as_mut() {
            Some(o) => o.source(i),
            None => i,
        }
    }

    fn trivia(&mut self, at: usize) {
        let hs = &self.view.holes;
        while let Some(h) = hs.get(self.hole) {
            if h.start >= at {
                break;
            }
            match h.kind {
                HoleKind::Comment => self.w.push(kind::COMMENT, h.start, h.end),
                HoleKind::Directive => self.w.push(kind::DIRECTIVE, h.start, h.end),
                HoleKind::Drop => {}
            }
            self.hole += 1;
        }
    }

    fn emit(&mut self, k: u16, s: usize, e: usize) {
        let a = self.source(s);
        let last = e.min(self.len);
        let mut b = if last > s {
            self.source(last - 1) + 1
        } else {
            a
        };
        if !self.view.holes.is_empty() {
            self.trivia(a);
            if b > a {
                b = self.drop_at(b);
            }
        }
        self.w.push(k, a, b);
    }

    fn drop_at(&self, b: usize) -> usize {
        let hs = &self.view.holes;
        let mut k = self.hole;
        while k < hs.len() && hs[k].start < b {
            k += 1;
        }
        match hs.get(k) {
            Some(h) if h.start == b && h.kind == HoleKind::Drop => h.end,
            _ => b,
        }
    }
}

/// The view's text with the tag-attribute quotes v12 turned into `'` turned so too.
fn tag_quotes(view: &SourceView) -> Vec<u16> {
    let mut text = view.text.clone();
    let Some(mask) = &view.mask else {
        return text;
    };
    let mut at = view.runs.as_deref().map(|r| SourceOffsets::new(r, 0));
    for (i, c) in text.iter_mut().enumerate() {
        if *c != u16::from(b'"') {
            continue;
        }
        let s = match at.as_mut() {
            Some(o) => o.source(i),
            None => i,
        };
        if mask.get(s).is_some_and(|&m| m & QUOTE != 0) {
            *c = u16::from(b'\'');
        }
    }
    text
}

/// Each `#name;` (`/#(\w+);/g`) as `ﬂ`, the name and `¶`, of the same length.
fn placeholders(mut text: Vec<u16>) -> Vec<u16> {
    let mut i = 0;
    while i < text.len() {
        if u32::from(text[i]) != HASH {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < text.len() && is_word(u32::from(text[j])) {
            j += 1;
        }
        if j > i + 1 && j < text.len() && u32::from(text[j]) == SEMI {
            text[i] = 0xFB02;
            text[j] = 0x00B6;
            i = j + 1;
        } else {
            i += 1;
        }
    }
    text
}
