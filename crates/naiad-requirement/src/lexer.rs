// Ported from @mermaid-js/diagram-requirement 13.0.0-alpha.1, `src/parser/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Requirement lexer: a state machine mirroring the start conditions and rule order of v12's
//! `requirementDiagram.jison`. It lexes the text v12 lexed (comments and directives cut out,
//! line breaks as LF, each `#name;` entity as an opaque run, each `"` v12 turned into `'` as
//! `'`) and maps each token back to its range in the source. Offsets are UTF-16.
//!
//! The first rule in order wins; the lexer is case-insensitive (ASCII letters only) and each
//! keyword ends in `\b`; the `#…` and `%…` comment rules apply only at a token start; `title\s`
//! takes one `\s` of any kind. In the style state (after `style`, `classDef`, `class`) a space
//! is skipped, a line break ends the state, and any other character no rule takes is an error.
//! Two rules follow upstream's decisions instead of v12: a blank run after other text on its
//! line ends at its first line break, which is then a `NEWLINE_AFTER_BLANK` run (D431), and a
//! direction is only `direction`, blanks and `TB`, `BT`, `RL` or `LR` at the start of a line
//! (D432). Where no rule matches, the lexer writes a one-code-point error token and goes on in
//! the same state.

use naiad_core::parser_kit::{
    HoleKind, QUOTE, SourceOffsets, SourceView, TokenStream, TokenWriter, code_point_end, cu,
    first_hole, is_line_end, is_space, is_word, kind, local_offset,
};

use crate::tokens as t;

/// jison's start conditions that rules enter.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum S {
    Initial,
    String,
    Style,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
}

const LF: u32 = 10;
const CR: u16 = 13;
const SPACE: u32 = b' ' as u32;
const DQUOTE: u32 = b'"' as u32;
const PERCENT: u32 = b'%' as u32;
const LBRACE: u32 = b'{' as u32;
const RBRACE: u32 = b'}' as u32;
const HASH: u32 = b'#' as u32;
const SEMI: u32 = b';' as u32;
const DASH: u32 = b'-' as u32;
const COMMA: u32 = b',' as u32;
const COLON: u32 = b':' as u32;
const LT: u32 = b'<' as u32;
const GT: u32 = b'>' as u32;
const EQUALS: u32 = b'=' as u32;

fn lower(c: u32) -> u32 {
    if (65..=90).contains(&c) { c + 32 } else { c }
}

/// Not in `[^#\n;]` (a title).
fn is_title_stop(c: u32) -> bool {
    c == HASH || c == LF || c == SEMI
}

/// Not in `[^:,\r\n\{\<\>\-\=]` (an unquoted string).
fn is_unq_stop(c: u32) -> bool {
    matches!(
        c,
        COLON | COMMA | 13 | LF | LBRACE | LT | GT | DASH | EQUALS
    )
}

/// Blanks within a line: `\s` less the line terminators.
fn is_line_blank(c: u32) -> bool {
    is_space(c) && !is_line_end(c)
}

const DIRECTIONS: [(&str, u16); 4] = [
    ("tb", t::DIRECTION_TB),
    ("bt", t::DIRECTION_BT),
    ("rl", t::DIRECTION_RL),
    ("lr", t::DIRECTION_LR),
];

/// Lexes the requirement body `src[from…]`; `view` is its source view.
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> TokenStream {
    let mut lexer = RequirementLexer::new(src, from, view);
    lexer.run();
    lexer.w.finish(src.len())
}

struct RequirementLexer<'a> {
    src: &'a [u16],
    /// The text v12 lexed (see the module comment), plus the line break v12 appended.
    text: Vec<u16>,
    /// The length of v12's text without the appended line break.
    len: usize,
    n: usize,
    /// `at[i]` is the view-text offset of `text[i]`, when a CR made the two differ.
    at: Option<Vec<u32>>,
    offsets: Option<SourceOffsets<'a>>,
    view: &'a SourceView,
    hole: usize,
    /// The end of the last token's source range.
    covered: usize,
    w: TokenWriter,
    /// jison's condition stack.
    stack: Vec<S>,
    p: usize,
    /// Whether everything consumed since the last line break (or the start) is blank.
    clean: bool,
    /// The next `"` at or after the last lookup (-2: not looked up; -1: none).
    next_quote: i64,
    /// The next `}` at or after the last lookup (-2: not looked up; -1: none).
    next_brace: i64,
}

impl<'a> RequirementLexer<'a> {
    fn new(src: &'a [u16], from: usize, view: &'a SourceView) -> Self {
        let offsets = view.runs.as_deref().map(|r| SourceOffsets::new(r, 0));
        let start = local_offset(view, from);
        let mut lexer = Self {
            src,
            text: Vec::new(),
            len: 0,
            n: 0,
            at: None,
            offsets,
            view,
            hole: first_hole(view, from),
            covered: 0,
            w: TokenWriter::new(8),
            stack: vec![S::Initial],
            p: start,
            clean: true,
            next_quote: -2,
            next_brace: -2,
        };
        let (text, at) = lexer.v12_text(&view.text, start);
        lexer.at = at;
        lexer.len = text.len();
        let mut text = lexer.placeholders(text);
        text.push(10);
        lexer.n = text.len();
        lexer.text = text;
        lexer.w = TokenWriter::new((lexer.len.saturating_sub(start) >> 2) + 8);
        lexer
    }

    /// `raw` with every CRLF and lone CR as one LF, as v12 had it, and where each character
    /// came from. A CR and an LF that a removed span left side by side are two line ends.
    fn v12_text(&mut self, raw: &[u16], start: usize) -> (Vec<u16>, Option<Vec<u32>>) {
        if !raw[start.min(raw.len())..].contains(&CR) {
            return (raw.to_vec(), None);
        }
        let mut at = Vec::with_capacity(raw.len() + 1);
        let mut out = Vec::with_capacity(raw.len());
        let mut q = 0;
        while q < raw.len() {
            at.push(q as u32);
            if raw[q] != CR {
                out.push(raw[q]);
                q += 1;
                continue;
            }
            out.push(10);
            if q >= start && raw.get(q + 1) == Some(&10) && self.adjacent(q) {
                q += 1;
            }
            q += 1;
        }
        at.push(raw.len() as u32);
        (out, Some(at))
    }

    /// Whether view-text offsets `q` and `q + 1` are next to each other in the source.
    fn adjacent(&mut self, q: usize) -> bool {
        match self.offsets.as_mut() {
            None => true,
            Some(o) => {
                let b = o.source(q + 1);
                let a = o.source(q);
                b == a + 1
            }
        }
    }

    /// `text` with v12's other rewrites, each in place: a `"` that v12's `cleanupText` turned
    /// into `'` reads `'`, and each `#name;` entity reads `ﬂname¶`.
    fn placeholders(&mut self, mut text: Vec<u16>) -> Vec<u16> {
        if self.view.mask.is_some() {
            let quotes: Vec<usize> = (0..text.len())
                .filter(|&i| text[i] == u16::from(b'"'))
                .collect();
            for i in quotes {
                let s = self.source(i);
                if self
                    .view
                    .mask
                    .as_ref()
                    .and_then(|m| m.get(s))
                    .is_some_and(|&m| m & QUOTE != 0)
                {
                    text[i] = u16::from(b'\'');
                }
            }
        }
        let mut i = 0;
        while i < text.len() {
            if text[i] == u16::from(b'#') {
                let mut j = i + 1;
                while j < text.len() && is_word(text[j].into()) {
                    j += 1;
                }
                if j > i + 1 && text.get(j) == Some(&u16::from(b';')) {
                    text[i] = 0xfb02;
                    text[j] = 0xb6;
                    i = j + 1;
                    continue;
                }
            }
            i += 1;
        }
        text
    }

    #[inline]
    fn ch(&self, i: usize) -> u32 {
        cu(&self.text, i)
    }

    fn state(&self) -> S {
        self.stack.last().copied().unwrap_or(S::Initial)
    }

    fn run(&mut self) {
        // v12 trimmed leading blanks (after removing comments) before lexing.
        while self.p < self.len && is_space(self.ch(self.p)) {
            self.p += 1;
        }
        while self.p < self.n {
            self.step();
        }
        // jison's last match, on the empty rest of the input.
        let end = self.len;
        match self.state() {
            S::Initial => self.emit(t::EOF, end, end),
            S::String => self.emit(t::Q_STRING, end, end),
            S::AccTitle => self.emit(t::ACC_TITLE_VALUE, end, end),
            S::AccDescr => self.emit(t::ACC_DESCR_VALUE, end, end),
            S::AccDescrMultiline => self.emit(t::ACC_DESCR_MULTILINE_VALUE, end, end),
            // The style state has no rule for the empty input.
            S::Style => {}
        }
        self.trivia(self.src.len() + 1);
    }

    // --- offsets and output -----------------------------------------------------------------

    fn view_at(&self, i: usize) -> usize {
        match &self.at {
            Some(at) => at.get(i).map_or(0, |&v| v as usize),
            None => i,
        }
    }

    /// The source offset of `text[i]`; the end of the source from the appended line break on.
    fn source(&mut self, i: usize) -> usize {
        if i >= self.len {
            return self.src.len();
        }
        let v = self.view_at(i);
        match self.offsets.as_mut() {
            Some(o) => o.source(v),
            None => v,
        }
    }

    /// The source offset just past the last source character of `text[i]` (a CRLF's LF).
    fn source_end(&mut self, i: usize) -> usize {
        let v = self.view_at(i + 1) - 1;
        (match self.offsets.as_mut() {
            Some(o) => o.source(v),
            None => v,
        }) + 1
    }

    /// Writes the removed spans that start before `at` as trivia; a dropped `;` no token's
    /// range took is a `Space` token of its own.
    fn trivia(&mut self, at: usize) {
        let hs = &self.view.holes;
        while let Some(h) = hs.get(self.hole) {
            if h.start >= at {
                break;
            }
            match h.kind {
                HoleKind::Comment => self.w.push(kind::COMMENT, h.start, h.end),
                HoleKind::Directive => self.w.push(kind::DIRECTIVE, h.start, h.end),
                HoleKind::Drop => {
                    if h.start >= self.covered {
                        self.w.push(kind::SPACE, h.start, h.end);
                    }
                }
            }
            self.hole += 1;
        }
    }

    /// Writes the token `text[s, end)` with its source range and moves to `end`.
    fn emit(&mut self, k: u16, s: usize, end: usize) {
        self.emit_to(k, s, end, end);
    }

    /// Writes the token `text[s, end)` and moves to `consumed` (past text the rule matched but
    /// the token leaves out: an unquoted string's trailing blanks).
    fn emit_to(&mut self, k: u16, s: usize, end: usize, consumed: usize) {
        let a = self.source(s);
        let last = end.min(self.len);
        let mut b = if last > s {
            self.source_end(last - 1)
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
        if b > self.covered {
            self.covered = b;
        }
        self.advance(consumed);
    }

    /// Moves to `to`, keeping `clean` up to date with the text passed.
    fn advance(&mut self, to: usize) {
        let mut i = to;
        while i > self.p {
            i -= 1;
            let c = self.ch(i);
            if c == LF {
                self.clean = true;
                break;
            }
            if !is_space(c) {
                self.clean = false;
                break;
            }
        }
        self.p = to;
    }

    /// The end of the `;` v12 dropped at `b`, which belongs to the token before it; else `b`.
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

    // --- scans ------------------------------------------------------------------------------

    /// The end of the run of `\s` from `q`.
    fn spaces(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && is_space(self.ch(j)) {
            j += 1;
        }
        j
    }

    /// The first LF at or after `q` (the appended one at the latest).
    fn line_end(&self, q: usize) -> usize {
        let mut e = q;
        while e < self.n && self.ch(e) != LF {
            e += 1;
        }
        e
    }

    /// The first `"` at or after `q`, or the end. `q` never decreases between calls.
    fn quote(&mut self, q: usize) -> usize {
        let mut e = self.next_quote;
        if e == -2 || (e != -1 && e < q as i64) {
            e = self.text[q.min(self.n)..]
                .iter()
                .position(|&c| u32::from(c) == DQUOTE)
                .map_or(-1, |i| (q + i) as i64);
            self.next_quote = e;
        }
        if e == -1 { self.n } else { e as usize }
    }

    /// The first `}` at or after `q`, or the end. `q` never decreases between calls.
    fn brace(&mut self, q: usize) -> usize {
        let mut e = self.next_brace;
        if e == -2 || (e != -1 && e < q as i64) {
            e = self.text[q.min(self.n)..]
                .iter()
                .position(|&c| u32::from(c) == RBRACE)
                .map_or(-1, |i| (q + i) as i64);
            self.next_brace = e;
        }
        if e == -1 { self.n } else { e as usize }
    }

    /// Whether the case-insensitive literal `word` (lower case) is at `q`.
    fn literal(&self, word: &str, q: usize) -> bool {
        if q + word.len() > self.n {
            return false;
        }
        word.bytes()
            .enumerate()
            .all(|(k, b)| lower(self.ch(q + k)) == u32::from(b))
    }

    // --- rules ------------------------------------------------------------------------------

    fn step(&mut self) {
        let p = self.p;
        let c = self.ch(p);
        match self.state() {
            S::Initial => self.initial(c),
            S::String => {
                // `["]` pops; `[^"]*` is the string.
                if c == DQUOTE {
                    self.stack.pop();
                    self.emit(t::QUOTE, p, p + 1);
                } else {
                    let e = self.quote(p);
                    self.emit(t::Q_STRING, p, e);
                }
            }
            S::Style => self.style(c),
            S::AccTitle | S::AccDescr => {
                let k = if self.state() == S::AccTitle {
                    t::ACC_TITLE_VALUE
                } else {
                    t::ACC_DESCR_VALUE
                };
                self.stack.pop();
                let e = self.line_end(p);
                self.emit(k, p, e);
            }
            S::AccDescrMultiline => {
                if c == RBRACE {
                    self.stack.pop();
                    self.emit(t::ACC_DESCR_CLOSE, p, p + 1);
                } else {
                    let e = self.brace(p);
                    self.emit(t::ACC_DESCR_MULTILINE_VALUE, p, e);
                }
            }
        }
    }

    /// The initial state's rules, in jison's order.
    fn initial(&mut self, c: u32) {
        let p = self.p;
        let lc = lower(c);
        if lc == 0x74 && self.title() {
            return;
        }
        if lc == 0x61 && self.acc() {
            return;
        }
        if self.clean && lc == 0x64 && self.direction() {
            return;
        }
        if c == LF {
            let e = self.newlines(p);
            self.emit(kind::NEWLINE, p, e);
            return;
        }
        if is_space(c) {
            self.blanks();
            return;
        }
        if c == HASH || c == PERCENT {
            let e = self.line_end(p);
            self.emit(kind::COMMENT, p, e);
            return;
        }
        if self.keyword(lc) || self.punctuation(c) {
            return;
        }
        // `[\w][^:,\r\n\{\<\>\-\=]*`, trimmed.
        if is_word(c) {
            let mut e = p + 1;
            while e < self.n && !is_unq_stop(self.ch(e)) {
                e += 1;
            }
            let mut t = e;
            while t > p && is_space(self.ch(t - 1)) {
                t -= 1;
            }
            self.emit_to(t::UNQ_STRING, p, t, e);
            return;
        }
        let e = code_point_end(&self.text, p);
        self.emit(kind::ERROR, p, e);
    }

    /// `{`, `}`, `:::`, `:`, then `<-`, `->`, `-`, `"` and `,`, in jison's order.
    fn punctuation(&mut self, c: u32) -> bool {
        let p = self.p;
        match c {
            LBRACE => self.emit(t::STRUCT_START, p, p + 1),
            RBRACE => self.emit(t::STRUCT_STOP, p, p + 1),
            COLON => {
                if self.ch(p + 1) == COLON && self.ch(p + 2) == COLON {
                    self.emit(t::STYLE_SEPARATOR, p, p + 3);
                } else {
                    self.emit(t::COLON_SEP, p, p + 1);
                }
            }
            LT => {
                if self.ch(p + 1) != DASH {
                    return false;
                }
                self.emit(t::END_ARROW_L, p, p + 2);
            }
            DASH => {
                if self.ch(p + 1) == GT {
                    self.emit(t::END_ARROW_R, p, p + 2);
                } else {
                    self.emit(t::LINE, p, p + 1);
                }
            }
            DQUOTE => {
                self.stack.push(S::String);
                self.emit(t::QUOTE, p, p + 1);
            }
            COMMA => self.emit(t::COMMA, p, p + 1),
            _ => return false,
        }
        true
    }

    /// The end of the run of LFs from `q`.
    fn newlines(&self, q: usize) -> usize {
        let mut e = q + 1;
        while self.ch(e) == LF {
            e += 1;
        }
        e
    }

    /// `\s+` (D431): skipped whole at a line start; after other text on the line it ends at its
    /// first line break, and the run of line breaks there is a `NEWLINE_AFTER_BLANK`.
    fn blanks(&mut self) {
        let p = self.p;
        if self.clean {
            let e = self.spaces(p);
            self.advance(e);
            return;
        }
        let mut e = p + 1;
        while e < self.n && is_space(self.ch(e)) && self.ch(e) != LF {
            e += 1;
        }
        self.advance(e);
        if self.ch(e) == LF {
            let end = self.newlines(e);
            self.emit(t::NEWLINE_AFTER_BLANK, e, end);
        }
    }

    /// `"title"\s[^#\n;]+`, at a `t`.
    fn title(&mut self) -> bool {
        let p = self.p;
        if !self.literal("title", p) || !is_space(self.ch(p + 5)) {
            return false;
        }
        let mut e = p + 6;
        while e < self.n && !is_title_stop(self.ch(e)) {
            e += 1;
        }
        if e == p + 6 {
            return false;
        }
        self.emit(t::TITLE, p, e);
        true
    }

    /// The three `acc…` openers, at an `a`.
    fn acc(&mut self) -> bool {
        let p = self.p;
        let title = self.literal("acctitle", p);
        if !title && !self.literal("accdescr", p) {
            return false;
        }
        let j = self.spaces(p + 8);
        let mark = self.ch(j);
        if mark == COLON {
            self.stack
                .push(if title { S::AccTitle } else { S::AccDescr });
            let e = self.spaces(j + 1);
            self.emit(if title { t::ACC_TITLE } else { t::ACC_DESCR }, p, e);
            return true;
        }
        if mark == LBRACE && !title {
            self.stack.push(S::AccDescrMultiline);
            let e = self.spaces(j + 1);
            self.emit(t::ACC_DESCR_OPEN, p, e);
            return true;
        }
        false
    }

    /// A direction at a line start (D432): `direction`, blanks (no line break), one of the
    /// four directions and `\b`, case-insensitive.
    fn direction(&mut self) -> bool {
        let p = self.p;
        if !self.literal("direction", p) {
            return false;
        }
        let mut w = p + 9;
        while is_line_blank(self.ch(w)) {
            w += 1;
        }
        if w == p + 9 || is_word(self.ch(w + 2)) {
            return false;
        }
        let pair = [lower(self.ch(w)), lower(self.ch(w + 1))];
        let Some(&(_, k)) = DIRECTIONS.iter().find(|(d, _)| {
            let b = d.as_bytes();
            pair == [u32::from(b[0]), u32::from(b[1])]
        }) else {
            return false;
        };
        self.emit(k, p, w + 2);
        true
    }

    /// The keyword rules, each with `\b`, in jison's order.
    fn keyword(&mut self, lc: u32) -> bool {
        let p = self.p;
        for &(word, k) in t::KEYWORDS {
            if u32::from(word.as_bytes()[0]) != lc
                || !self.literal(word, p)
                || is_word(self.ch(p + word.len()))
            {
                continue;
            }
            if matches!(k, t::STYLE | t::CLASS_DEF | t::CLASS) {
                self.stack.push(S::Style);
            }
            self.emit(k, p, p + word.len());
            return true;
        }
        false
    }

    /// The style state's rules (and the `<*>` ones), in jison's order.
    fn style(&mut self, c: u32) {
        let p = self.p;
        if is_word(c) {
            let mut e = p + 1;
            while is_word(self.ch(e)) {
                e += 1;
            }
            self.emit(t::ALPHA, p, e);
            return;
        }
        match c {
            COLON => self.emit(t::COLON, p, p + 1),
            SEMI => self.emit(t::SEMICOLON, p, p + 1),
            PERCENT => self.emit(t::PERCENT, p, p + 1),
            DASH => self.emit(t::MINUS, p, p + 1),
            HASH => self.emit(t::BRKT, p, p + 1),
            SPACE => {
                let mut e = p + 1;
                while self.ch(e) == SPACE {
                    e += 1;
                }
                self.advance(e);
            }
            DQUOTE => {
                self.stack.push(S::String);
                self.emit(t::QUOTE, p, p + 1);
            }
            LF => {
                self.stack.pop();
                self.emit(t::STYLE_END, p, p + 1);
            }
            COMMA => self.emit(t::COMMA, p, p + 1),
            _ => {
                let e = code_point_end(&self.text, p);
                self.emit(kind::ERROR, p, e);
            }
        }
    }
}
