// Ported from @mermaid-js/diagram-gantt 13.0.0-alpha.2, `src/parser/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Gantt lexer: a state machine mirroring the start conditions and rule order of v12's
//! `gantt.jison`. It lexes the text v12 lexed (comments and directives cut out) and maps each
//! token back to its range in the source. Offsets are UTF-16.
//!
//! jison facts it reproduces: the first rule in order wins (no longest match), so keyword
//! prefixes beat task text; the lexer is case-insensitive (ASCII letters only), and keywords
//! ending in a word character end in `\b`; `[^\}]\%\%*[^\n]*` needs one `%` after any character
//! but `}`; a `%` at a token start takes the rest of the line (and, unless it is `%%`, the line
//! breaks after it); `\n` in a rule is LF only, while `\s` takes every line terminator; `%%{` at
//! a token start begins a start condition the grammar never declares, the only lexical error.

use naiad_core::parser_kit::{
    HoleKind, QUOTE, SourceOffsets, SourceView, TokenStream, TokenWriter, cu, first_hole,
    index_of_unit, is_space, is_word, kind, local_offset,
};

use crate::tokens as t;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum S {
    Initial,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
    Click,
    Href,
    CallbackName,
    CallbackArgs,
}

const LF: u32 = 10;
const CR: u32 = 13;
const COLON: u32 = b':' as u32;
const DASH: u32 = b'-' as u32;
const DQUOTE: u32 = b'"' as u32;
const HASH: u32 = b'#' as u32;
const LBRACE: u32 = b'{' as u32;
const LPAREN: u32 = b'(' as u32;
const PERCENT: u32 = b'%' as u32;
const RBRACE: u32 = b'}' as u32;
const RPAREN: u32 = b')' as u32;
const SEMI: u32 = b';' as u32;

fn lower(c: u32) -> u32 {
    if (65..=90).contains(&c) { c + 32 } else { c }
}

/// A JS regex word character (`\w`, ASCII only): what jison's appended `\b` tests.
fn is_ascii_word(c: u32) -> bool {
    is_word(c)
}

fn is_digit(c: u32) -> bool {
    (48..=57).contains(&c)
}

/// The statement keywords whose value is `\s[^#\n;]+` (`todayMarker` allows `#`), in rule
/// order; `inclusiveEndDates` and `topAxis` (`\b`, `bare`) sit between them.
const VALUE_KEYWORDS: [(&str, u16, bool, bool); 8] = [
    ("dateformat", t::DATE_FORMAT, false, false),
    ("inclusiveenddates", t::INCLUSIVE_END_DATES, false, true),
    ("topaxis", t::TOP_AXIS, false, true),
    ("axisformat", t::AXIS_FORMAT, false, false),
    ("tickinterval", t::TICK_INTERVAL, false, false),
    ("includes", t::INCLUDES, false, false),
    ("excludes", t::EXCLUDES, false, false),
    ("todaymarker", t::TODAY_MARKER, true, false),
];

const WEEKDAYS: [(&str, u16); 7] = [
    ("monday", t::WEEKDAY_MONDAY),
    ("tuesday", t::WEEKDAY_TUESDAY),
    ("wednesday", t::WEEKDAY_WEDNESDAY),
    ("thursday", t::WEEKDAY_THURSDAY),
    ("friday", t::WEEKDAY_FRIDAY),
    ("saturday", t::WEEKDAY_SATURDAY),
    ("sunday", t::WEEKDAY_SUNDAY),
];

const WEEKENDS: [(&str, u16); 2] = [
    ("friday", t::WEEKEND_FRIDAY),
    ("saturday", t::WEEKEND_SATURDAY),
];

/// The text the lexer reads, of the view's length: a CRLF reads as two LFs and a lone CR as
/// LF; each `#name;` entity is `ﬂname¶` (v12's placeholders); a `"` v12 turned into `'` (an
/// HTML attribute quote) is `'`.
fn lexer_text(view: &SourceView) -> Vec<u16> {
    let text = &view.text;
    let mut out: Vec<u16> = text.iter().map(|&c| if c == 13 { 10 } else { c }).collect();
    let mut i = 0;
    while i < out.len() {
        if out[i] == u16::from(b'#') {
            let mut j = i + 1;
            while j < out.len() && is_word(out[j].into()) {
                j += 1;
            }
            if j > i + 1 && out.get(j) == Some(&u16::from(b';')) {
                out[i] = 0xfb02;
                out[j] = 0xb6;
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    if let Some(mask) = &view.mask {
        let mut offsets = view.runs.as_deref().map(|r| SourceOffsets::new(r, 0));
        for (i, c) in out.iter_mut().enumerate() {
            if *c != u16::from(b'"') {
                continue;
            }
            let at = offsets.as_mut().map_or(i, |o| o.source(i));
            if mask.get(at).copied().unwrap_or(0) & QUOTE != 0 {
                *c = u16::from(b'\'');
            }
        }
    }
    out
}

/// Lexes the gantt body `src[from…]`; `view` is its source view.
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> TokenStream {
    GanttLexer::new(src, from, view).run()
}

struct GanttLexer<'a> {
    src: &'a [u16],
    text: Vec<u16>,
    raw: &'a [u16],
    len: usize,
    n: usize,
    offsets: Option<SourceOffsets<'a>>,
    view: &'a SourceView,
    hole: usize,
    /// The end of the last token's source range (dropped `;` before it belong to a token).
    covered: usize,
    w: TokenWriter,
    stack: Vec<S>,
    state: S,
    p: usize,
}

impl<'a> GanttLexer<'a> {
    fn new(src: &'a [u16], from: usize, view: &'a SourceView) -> Self {
        let mut text = lexer_text(view);
        let len = text.len();
        text.push(10);
        let n = text.len();
        let p = local_offset(view, from);
        Self {
            src,
            text,
            raw: &view.text,
            len,
            n,
            offsets: view.runs.as_deref().map(|r| SourceOffsets::new(r, 0)),
            view,
            hole: first_hole(view, from),
            covered: 0,
            w: TokenWriter::new((len.saturating_sub(p) >> 3) + 8),
            stack: Vec::new(),
            state: S::Initial,
            p,
        }
    }

    #[inline]
    fn ch(&self, i: usize) -> u32 {
        cu(&self.text, i)
    }

    fn run(mut self) -> TokenStream {
        // v12 trimmed leading blanks (after removing comments) before lexing.
        while self.p < self.len && is_space(self.ch(self.p)) {
            self.p += 1;
        }
        while self.p < self.n {
            let c = self.ch(self.p);
            self.step(c);
        }
        // At the end jison tries the rules once more on the empty input.
        let k = self.end_kind();
        self.emit(k, self.len, self.len);
        self.trivia(self.src.len() + 1);
        let len = self.src.len();
        self.w.finish(len)
    }

    /// The token a rule matching the empty input at the end gives in the current state.
    fn end_kind(&self) -> u16 {
        match self.state {
            S::AccTitle => t::ACC_TITLE_VALUE,
            S::AccDescr => t::ACC_DESCR_VALUE,
            S::AccDescrMultiline => t::ACC_DESCR_MULTILINE_VALUE,
            S::Click => t::CLICK_ID,
            S::Href => t::HREF,
            S::CallbackName => t::CALLBACK_NAME,
            S::CallbackArgs => t::CALLBACK_ARGS,
            S::Initial => t::EOF,
        }
    }

    // --- offsets and output -----------------------------------------------------------------

    fn source(&mut self, i: usize) -> usize {
        if i >= self.len {
            return self.src.len();
        }
        match self.offsets.as_mut() {
            Some(o) => o.source(i),
            None => i,
        }
    }

    /// Writes the removed spans that start before `at` as trivia. A dropped `;` that no
    /// token's range took is a `Space` token of its own.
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

    /// Writes the token `text[s, e)` with its source range and moves to `next`.
    fn emit_to(&mut self, k: u16, s: usize, e: usize, next: usize) {
        let mut a = self.source(s);
        let last = e.min(self.len);
        let mut b = if last > s {
            self.source(last - 1) + 1
        } else {
            a
        };
        // A line break starts at the CR of its CRLF.
        if b > a && a > 0 && cu(self.src, a) == LF && cu(self.src, a - 1) == CR {
            a -= 1;
        }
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
        self.p = next;
    }

    fn emit(&mut self, k: u16, s: usize, e: usize) {
        self.emit_to(k, s, e, e);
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

    fn push(&mut self, s: S) {
        self.stack.push(self.state);
        self.state = s;
    }

    fn pop(&mut self) {
        self.state = self.stack.pop().unwrap_or(S::Initial);
    }

    // --- scans ------------------------------------------------------------------------------

    fn line_end(&self, q: usize) -> usize {
        index_of_unit(&self.text, 10, q).unwrap_or(self.n)
    }

    /// The first `c` at or after `q`, else the end.
    fn until(&self, c: u8, q: usize) -> usize {
        index_of_unit(&self.text, u16::from(c), q).unwrap_or(self.n)
    }

    fn blanks(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && is_space(self.ch(j)) {
            j += 1;
        }
        j
    }

    /// The end of the run of `[^#\n;]` (`[^\n;]` with `hash`) from `q`.
    fn values(&self, q: usize, hash: bool) -> usize {
        let mut j = q;
        while j < self.n {
            let c = self.ch(j);
            if c == LF || c == SEMI || (c == HASH && !hash) {
                break;
            }
            j += 1;
        }
        j
    }

    /// The end of the one character v12 saw at `q`: a CRLF in the source is one LF to v12. A
    /// CR and an LF that a removed span left side by side are two.
    fn char_end(&mut self, q: usize) -> usize {
        if cu(self.raw, q) != CR || cu(self.raw, q + 1) != LF {
            return q + 1;
        }
        match self.offsets.as_mut() {
            None => q + 2,
            Some(o) => {
                let a = o.source(q);
                if o.source(q + 1) == a + 1 {
                    q + 2
                } else {
                    q + 1
                }
            }
        }
    }

    /// The end of one `\s` at `q`.
    fn space(&mut self, q: usize) -> Option<usize> {
        is_space(self.ch(q)).then(|| self.char_end(q))
    }

    fn literal(&self, word: &str, q: usize) -> bool {
        if q + word.len() > self.n {
            return false;
        }
        word.bytes()
            .enumerate()
            .all(|(k, b)| lower(self.ch(q + k)) == u32::from(b))
    }

    /// Whether `word` is at `q`, followed by jison's `\b`.
    fn keyword(&self, word: &str, q: usize) -> bool {
        self.literal(word, q) && !is_ascii_word(self.ch(q + word.len()))
    }

    // --- states -----------------------------------------------------------------------------

    fn step(&mut self, c: u32) {
        match self.state {
            S::Initial => self.initial(c),
            S::AccTitle | S::AccDescr => self.acc_value(),
            S::AccDescrMultiline => self.acc_descr_multiline(c),
            S::Click => self.click(c),
            S::Href => self.href(c),
            S::CallbackName => self.callback_name(c),
            S::CallbackArgs => self.callback_args(c),
        }
    }

    /// INITIAL: the rules in `gantt.jison`'s order.
    fn initial(&mut self, c: u32) {
        if self.skipped(c) || self.keywords(c, lower(c)) {
            return;
        }
        let p = self.p;
        if c == COLON {
            // `:[^#\n;]+` and `:`.
            let e = self.values(p + 1, false);
            if e > p + 1 {
                self.emit(t::TASK_DATA, p, e);
            } else {
                self.emit(t::COLON, p, p + 1);
            }
            return;
        }
        // `[^:\n]+`.
        let mut e = p + 1;
        while e < self.n {
            let d = self.ch(e);
            if d == COLON || d == LF {
                break;
            }
            e += 1;
        }
        self.emit(t::TASK_TEXT, p, e);
    }

    /// The rules up to `\s+`: `%%{`, the accessibility openers, the three comment rules,
    /// `[\n]+` and `\s+`. True when one matched.
    fn skipped(&mut self, c: u32) -> bool {
        let p = self.p;
        // `%%\{`: a start condition jison never declares; the next token throws.
        if c == PERCENT && self.ch(p + 1) == PERCENT && self.ch(p + 2) == LBRACE {
            self.emit(t::OPEN_DIRECTIVE, p, p + 3);
            let e = self.line_end(p + 3);
            self.emit(kind::ERROR, p + 3, e);
            return true;
        }
        if lower(c) == u32::from(b'a') && self.acc() {
            return true;
        }
        if c == PERCENT {
            let mut e = self.line_end(p);
            if self.ch(p + 1) != PERCENT {
                while self.ch(e) == LF {
                    e += 1;
                }
            }
            self.emit(kind::COMMENT, p, e);
            return true;
        }
        let q = self.char_end(p);
        if c != RBRACE && self.ch(q) == PERCENT {
            let e = self.line_end(q);
            self.emit(kind::COMMENT, p, e);
            return true;
        }
        if c == LF {
            let mut e = p + 1;
            while self.ch(e) == LF {
                e += 1;
            }
            self.emit(kind::NEWLINE, p, e);
            return true;
        }
        if !is_space(c) {
            return false;
        }
        self.p = self.blanks(p);
        true
    }

    /// The keyword rules, `href[\s]+["]` to `section\s[^\n]+`. `l` is `c` in lower case.
    fn keywords(&mut self, c: u32, l: u32) -> bool {
        let p = self.p;
        if l == u32::from(b'h') {
            return self.href_keyword();
        }
        if l == u32::from(b'c') {
            return self.opener("call", t::CALL_KEYWORD, S::CallbackName)
                || self.opener("click", t::CLICK_KEYWORD, S::Click);
        }
        if l == u32::from(b'g') && self.keyword("gantt", p) {
            self.emit(t::GANTT, p, p + 5);
            return true;
        }
        if self.value_keyword(l) {
            return true;
        }
        if l == u32::from(b'w') {
            return self.week();
        }
        if is_digit(c) {
            return self.date();
        }
        if l == u32::from(b't') {
            return self.line("title", t::TITLE);
        }
        if l == u32::from(b'a') {
            return self.acc_description();
        }
        if l == u32::from(b's') {
            return self.line("section", t::SECTION);
        }
        false
    }

    /// `href[\s]+["]`.
    fn href_keyword(&mut self) -> bool {
        let p = self.p;
        if !self.literal("href", p) {
            return false;
        }
        let j = self.blanks(p + 4);
        if j == p + 4 || self.ch(j) != DQUOTE {
            return false;
        }
        self.emit(t::HREF_KEYWORD, p, j + 1);
        self.push(S::Href);
        true
    }

    /// `call[\s]+` and `click[\s]+`: the keyword and its blanks, one token.
    fn opener(&mut self, word: &str, k: u16, state: S) -> bool {
        let p = self.p;
        if !self.literal(word, p) {
            return false;
        }
        let j = self.blanks(p + word.len());
        if j == p + word.len() {
            return false;
        }
        self.emit(k, p, j);
        self.push(state);
        true
    }

    /// `dateFormat\s[^#\n;]+` … `todayMarker\s[^\n;]+`, in rule order.
    fn value_keyword(&mut self, l: u32) -> bool {
        let p = self.p;
        for (word, k, hash, bare) in VALUE_KEYWORDS {
            if u32::from(word.as_bytes()[0]) != l {
                continue;
            }
            if bare {
                if !self.keyword(word, p) {
                    continue;
                }
                self.emit(k, p, p + word.len());
                return true;
            }
            if !self.literal(word, p) {
                continue;
            }
            let Some(after) = self.space(p + word.len()) else {
                continue;
            };
            let e = self.values(after, hash);
            if e == after {
                continue;
            }
            self.emit(k, p, e);
            return true;
        }
        false
    }

    /// `weekday\s+<day>\b` and `weekend\s+(friday|saturday)\b`.
    fn week(&mut self) -> bool {
        let p = self.p;
        let weekday = self.literal("weekday", p);
        if !weekday && !self.literal("weekend", p) {
            return false;
        }
        let j = self.blanks(p + 7);
        if j == p + 7 {
            return false;
        }
        let days: &[(&str, u16)] = if weekday { &WEEKDAYS } else { &WEEKENDS };
        for &(day, k) in days {
            if !self.keyword(day, j) {
                continue;
            }
            self.emit(k, p, j + day.len());
            return true;
        }
        false
    }

    /// `\d\d\d\d-\d\d-\d\d\b`.
    fn date(&mut self) -> bool {
        let p = self.p;
        for k in 0..10 {
            let c = self.ch(p + k);
            let ok = if k == 4 || k == 7 {
                c == DASH
            } else {
                is_digit(c)
            };
            if !ok {
                return false;
            }
        }
        if is_ascii_word(self.ch(p + 10)) {
            return false;
        }
        self.emit(t::DATE, p, p + 10);
        true
    }

    /// `title\s[^\n]+` and `section\s[^\n]+`.
    fn line(&mut self, word: &str, k: u16) -> bool {
        let p = self.p;
        if !self.literal(word, p) {
            return false;
        }
        let Some(after) = self.space(p + word.len()) else {
            return false;
        };
        let e = self.line_end(after);
        if e == after {
            return false;
        }
        self.emit(k, p, e);
        true
    }

    /// `accDescription\s[^#\n;]+`.
    fn acc_description(&mut self) -> bool {
        let p = self.p;
        if !self.literal("accdescription", p) {
            return false;
        }
        let Some(after) = self.space(p + 14) else {
            return false;
        };
        let e = self.values(after, false);
        if e == after {
            return false;
        }
        self.emit(t::ACC_DESCRIPTION, p, e);
        true
    }

    /// `accTitle\s*:\s*`, `accDescr\s*:\s*` and `accDescr\s*\{\s*`.
    fn acc(&mut self) -> bool {
        let p = self.p;
        let title = self.literal("acctitle", p);
        if !title && !self.literal("accdescr", p) {
            return false;
        }
        let j = self.blanks(p + 8);
        let d = self.ch(j);
        if d == COLON {
            let e = self.blanks(j + 1);
            self.emit(if title { t::ACC_TITLE } else { t::ACC_DESCR }, p, e);
            self.push(if title { S::AccTitle } else { S::AccDescr });
            return true;
        }
        if title || d != LBRACE {
            return false;
        }
        let next = self.blanks(j + 1);
        self.emit_to(t::ACC_DESCR_MULTILINE, p, j + 1, next);
        self.push(S::AccDescrMultiline);
        true
    }

    /// `[^\n]*`: the accessible title or one-line description.
    fn acc_value(&mut self) {
        let k = if self.state == S::AccTitle {
            t::ACC_TITLE_VALUE
        } else {
            t::ACC_DESCR_VALUE
        };
        self.pop();
        let p = self.p;
        let e = self.line_end(p);
        self.emit(k, p, e);
    }

    /// `[\}]` and `[^\}]*`.
    fn acc_descr_multiline(&mut self, c: u32) {
        let p = self.p;
        if c == RBRACE {
            self.pop();
            return self.emit(t::ACC_DESCR_MULTILINE_END, p, p + 1);
        }
        let e = self.until(b'}', p);
        self.emit(t::ACC_DESCR_MULTILINE_VALUE, p, e);
    }

    /// `[\s\n]` (one character) and `[^\s\n]*`.
    fn click(&mut self, c: u32) {
        let p = self.p;
        if is_space(c) {
            self.pop();
            let e = self.char_end(p);
            return self.emit(t::CLICK_END, p, e);
        }
        let mut e = p + 1;
        while e < self.n && !is_space(self.ch(e)) {
            e += 1;
        }
        self.emit(t::CLICK_ID, p, e);
    }

    /// `["]` and `[^"]*`.
    fn href(&mut self, c: u32) {
        let p = self.p;
        if c == DQUOTE {
            self.pop();
            return self.emit(t::HREF_END, p, p + 1);
        }
        let e = self.until(b'"', p);
        self.emit(t::HREF, p, e);
    }

    /// `\([\s]*\)`, `\(` and `[^(]*`.
    fn callback_name(&mut self, c: u32) {
        let p = self.p;
        if c == LPAREN {
            let j = self.blanks(p + 1);
            self.pop();
            if self.ch(j) == RPAREN {
                return self.emit(t::CALLBACK_EMPTY_ARGS, p, j + 1);
            }
            self.push(S::CallbackArgs);
            return self.emit(t::CALLBACK_ARGS_OPEN, p, p + 1);
        }
        let e = self.until(b'(', p);
        self.emit(t::CALLBACK_NAME, p, e);
    }

    /// `\)` and `[^)]*`.
    fn callback_args(&mut self, c: u32) {
        let p = self.p;
        if c == RPAREN {
            self.pop();
            return self.emit(t::CALLBACK_ARGS_CLOSE, p, p + 1);
        }
        let e = self.until(b')', p);
        self.emit(t::CALLBACK_ARGS, p, e);
    }
}
