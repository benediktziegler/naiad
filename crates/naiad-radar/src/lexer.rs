// Ported from @mermaid-js/diagram-radar 13.0.0, `src/parser/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Radar lexer: the token rules of v12's Chevrotain lexer (`@mermaid-js/parser@2.0.1`, built
//! from `radar.langium` and `common.langium`), in its order:
//!
//!   `radar-beta:`, `radar-beta`, `showLegend`, `graticule`, `curve`, `ticks`, `axis`, `max`,
//!   `min`, `:`, `,`, `[`, `]`, `{`, `}`, GRATICULE, BOOLEAN, ACC_DESCR, ACC_TITLE, TITLE,
//!   NUMBER, STRING, ID, NEWLINE, WHITESPACE (skipped), YAML, DIRECTIVE, SINGLE_LINE_COMMENT.
//!
//! The first rule in order wins, except that the word keywords (all but `radar-beta:`) have ID
//! as their longer alternative, so `maxi` and `axisB` are names; GRATICULE, BOOLEAN and TITLE
//! have none, so `circles` is `circle` then the name `s`. `radar-beta` needs a blank, `%%` or the
//! end after it. A regex backtracks inside a rule (`12.` is `1`, then the name `2`, then an
//! error); `\w`, `\s` and `\S` are JavaScript's (ASCII `\w`); `[^\n\r]` stops at LF and CR
//! only. Where no rule matches it writes one `Error` token over the characters up to the next
//! offset where one does. It lexes the text v12 lexed (the source view cuts the comment lines,
//! directives and dropped `;` v12 removed, and tag quotes read as `'`); every token maps back
//! to its range in the source, and each removed span is a trivia token in source order. A CRLF
//! is one line break and a lone CR is one. Offsets are UTF-16.
//!
//! Every scan is linear in the text: a digit run is scanned once, and a string, `}`, YAML or
//! directive scan that failed is not repeated for a start it covered.

use naiad_core::parser_kit::{
    HoleKind, QUOTE, SourceOffsets, SourceView, TokenStream, TokenWriter, code_point_end, cu,
    first_hole, index_of, is_digit, is_line_end, is_space, is_word, kind, local_offset,
    starts_with,
};

use crate::tokens as t;

const LF: u32 = 10;
const CR: u32 = 13;
const COLON: u32 = b':' as u32;
const DASH: u32 = b'-' as u32;
const PERCENT: u32 = b'%' as u32;
const LBRACE: u32 = b'{' as u32;
const DOT: u32 = b'.' as u32;
const DIGIT_0: u32 = b'0' as u32;

const HEADER_BETA: &str = "radar-beta";
const HEADER: &str = "radar";

/// The word keywords after the header, in Chevrotain's order; each yields to a longer ID.
const WORDS: [(&str, u16); 7] = [
    ("showLegend", t::SHOW_LEGEND),
    ("graticule", t::GRATICULE),
    ("curve", t::CURVE),
    ("ticks", t::TICKS),
    ("axis", t::AXIS),
    ("max", t::MAX),
    ("min", t::MIN),
];

/// The terminals GRATICULE and BOOLEAN: literal alternatives with no boundary.
const TERMINALS: [(&str, u16); 4] = [
    ("circle", t::GRATICULE_VALUE),
    ("polygon", t::GRATICULE_VALUE),
    ("true", t::BOOLEAN),
    ("false", t::BOOLEAN),
];

/// The one-character keywords.
fn punctuation(c: u32) -> Option<u16> {
    Some(match char::from_u32(c)? {
        ':' => t::COLON,
        ',' => t::COMMA,
        '[' => t::LBRACKET,
        ']' => t::RBRACKET,
        '{' => t::LBRACE,
        '}' => t::RBRACE,
        _ => return None,
    })
}
const DQUOTE: u32 = b'"' as u32;
const APOSTROPHE: u32 = b'\'' as u32;
const BACKSLASH: u32 = b'\\' as u32;

/// The `kind` of a rule that matched and writes no token (WHITESPACE).
const SKIP: u16 = u16::MAX;

fn is_break(c: u32) -> bool {
    c == LF || c == CR
}

fn is_blank(c: u32) -> bool {
    c == 32 || c == 9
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

/// Lexes the radar body `src[from…]`; `view` is its source view.
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> TokenStream {
    RadarLexer::new(src, from, view).run()
}

struct RadarLexer<'a> {
    src: &'a [u16],
    /// The text v12 lexed (tag quotes as `'`), plus the line break v12 appended.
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
    /// The digit run `[from, to)` last scanned.
    digits: (usize, usize),
    /// A `"` (`[0]`) or `'` (`[1]`) string starting before this fails.
    string_fails: [usize; 2],
    /// Where the last `}` search started and what it found.
    brace: Option<(usize, Option<usize>)>,
    /// A YAML block whose body starts at or after this has no closing line.
    yaml_fails: usize,
    /// A directive whose body starts at or after this has no closing `}%%`.
    directive_fails: usize,
    /// Whether anything other than blanks, line breaks and trivia has been scanned yet (an
    /// unmatched character counts). The bare `radar` header is only a header before that.
    seen_token: bool,
}

impl<'a> RadarLexer<'a> {
    fn new(src: &'a [u16], from: usize, view: &'a SourceView) -> Self {
        let mut text = tag_quotes(view);
        let len = text.len();
        text.push(10);
        let n = text.len();
        let p = local_offset(view, from);
        Self {
            src,
            text,
            len,
            n,
            offsets: view.runs.as_deref().map(|r| SourceOffsets::new(r, 0)),
            view,
            hole: first_hole(view, from),
            w: TokenWriter::new(len.saturating_sub(p).div_ceil(8) + 8),
            p,
            kind: SKIP,
            digits: (usize::MAX, 0),
            string_fails: [0, 0],
            brace: None,
            yaml_fails: usize::MAX,
            directive_fails: usize::MAX,
            seen_token: false,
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
            match self.scan(p) {
                None => {
                    // No rule matches: skip to the next offset where one does.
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
                    if self.kind != SKIP && self.kind != kind::NEWLINE && !t::TRIVIA.has(self.kind)
                    {
                        self.seen_token = true;
                    }
                    self.p = end;
                }
            }
        }
        self.trivia(self.src.len() + 1);
        self.w.finish(self.src.len())
    }

    /// The end of the rule that matches at `p` (its kind in `self.kind`), or `None`.
    fn scan(&mut self, p: usize) -> Option<usize> {
        let c = self.ch(p);
        let mut e = self.keywords(p);
        if e.is_none()
            && let Some(k) = punctuation(c)
        {
            e = self.matched(k, p + 1);
        }
        if e.is_none() {
            e = self.terminal(p);
        }
        if e.is_none() {
            e = self.accessibility(p);
        }
        if e.is_none() && is_digit(c) {
            e = self.number(p);
        }
        if e.is_none() && (c == DQUOTE || c == APOSTROPHE) {
            e = self.string(p, c);
        }
        if e.is_none() && is_word(c) {
            let end = self.id(p);
            e = self.matched(t::ID, end);
        }
        if e.is_none() && is_break(c) {
            e = self.matched(kind::NEWLINE, p + newline_at(&self.text, p));
        }
        if e.is_none() && is_blank(c) {
            e = self.matched(SKIP, self.blanks(p));
        }
        if e.is_none() && c == DASH {
            e = self.yaml(p);
        }
        if e.is_none() && c == PERCENT && self.ch(p + 1) == PERCENT {
            e = self.directive(p);
            if e.is_none() {
                e = self.matched(kind::COMMENT, self.line_end(p + 2));
            }
        }
        e
    }

    fn matched(&mut self, k: u16, end: usize) -> Option<usize> {
        self.kind = k;
        Some(end)
    }

    // --- rules ------------------------------------------------------------------------------

    /// `radar-beta:`; `radar-beta(?:(?=%%)|(?!\S))`; bare `radar` at the start only (D946);
    /// then the word keywords, each of which gives way to an ID that matches longer
    /// (Chevrotain's `LONGER_ALT`).
    fn keywords(&mut self, p: usize) -> Option<usize> {
        if starts_with(&self.text, p, HEADER_BETA) {
            let q = p + HEADER_BETA.len();
            let c = self.ch(q);
            if c == COLON {
                return self.matched(t::HEADER_COLON, q + 1);
            }
            let ok = q >= self.n || is_space(c) || (c == PERCENT && self.ch(q + 1) == PERCENT);
            return if ok { self.matched(t::HEADER, q) } else { None };
        }
        if !self.seen_token && starts_with(&self.text, p, HEADER) {
            let q = p + HEADER.len();
            let c = self.ch(q);
            let ok = q >= self.n
                || c == COLON
                || is_space(c)
                || (c == PERCENT && self.ch(q + 1) == PERCENT);
            if ok {
                return self.matched(t::RADAR, q);
            }
        }
        for (word, k) in WORDS {
            if !starts_with(&self.text, p, word) {
                continue;
            }
            let q = p + word.len();
            let end = self.id(p);
            return if end > q {
                self.matched(t::ID, end)
            } else {
                self.matched(k, q)
            };
        }
        None
    }

    /// GRATICULE (`circle|polygon`) and BOOLEAN (`true|false`): no boundary, no longer name.
    fn terminal(&mut self, p: usize) -> Option<usize> {
        let (word, k) = TERMINALS
            .iter()
            .find(|(w, _)| starts_with(&self.text, p, w))?;
        self.matched(*k, p + word.len())
    }

    /// NUMBER: `[0-9]+\.[0-9]+(?!\.)` (FLOAT) or `0|[1-9][0-9]*(?!\.)` (INT), with the regex's
    /// backtracking: a digit run before a `.` gives up its last digit (`1.23.` is `1.2`, `12.`
    /// is `1`); the `(?!\.)` is not on the `0` (`0.` is `0`, then an error; `01` is `0`, `1`).
    fn number(&mut self, p: usize) -> Option<usize> {
        let d = self.digit_run(p);
        if self.ch(d) == DOT && is_digit(self.ch(d + 1)) {
            let f = self.digit_run(d + 1);
            if self.ch(f) != DOT {
                return self.matched(t::NUMBER, f);
            }
            if f - (d + 1) >= 2 {
                return self.matched(t::NUMBER, f - 1);
            }
        }
        if self.ch(p) == DIGIT_0 {
            return self.matched(t::NUMBER, p + 1);
        }
        if self.ch(d) != DOT {
            return self.matched(t::NUMBER, d);
        }
        if d - p >= 2 {
            self.matched(t::NUMBER, d - 1)
        } else {
            None
        }
    }

    /// ID: `[\w]([-\w]*\w)?` from `p` (a `\w`): the `[-\w]` run without its trailing dashes.
    fn id(&self, p: usize) -> usize {
        let mut j = p + 1;
        let mut end = j;
        while j < self.n {
            let c = self.ch(j);
            if is_word(c) {
                j += 1;
                end = j;
            } else if c == DASH {
                j += 1;
            } else {
                break;
            }
        }
        end
    }

    /// ACC_DESCR, ACC_TITLE and TITLE, which all start `[\t ]*` and a keyword.
    fn accessibility(&mut self, p: usize) -> Option<usize> {
        let q = if is_blank(self.ch(p)) {
            self.blanks(p)
        } else {
            p
        };
        if starts_with(&self.text, q, "accDescr")
            && let Some(e) = self.acc_descr(q + 8)
        {
            return self.matched(t::ACC_DESCR, e);
        }
        if starts_with(&self.text, q, "accTitle") {
            let r = self.blanks(q + 8);
            if self.ch(r) == COLON {
                let e = self.line_tail(r + 1);
                return self.matched(t::ACC_TITLE, e);
            }
        }
        if starts_with(&self.text, q, "title") {
            let r = q + 5;
            let e = if is_blank(self.ch(r)) {
                self.line_tail(r + 1)
            } else {
                r
            };
            return self.matched(t::TITLE, e);
        }
        None
    }

    /// STRING: `"([^"\\]|\\.)*"` or the same with `'`. A scan fails at the end of the text or
    /// at a `\` before a line end. Every quote of its kind it passed was escaped, so the scan
    /// from one of them reads the same characters from there on and fails at the same place: a
    /// start before a failure of its kind fails at once.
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

    /// After `accDescr`: `[\t ]*:` and a line tail, or `\s*{[^}]*}`.
    fn acc_descr(&mut self, r: usize) -> Option<usize> {
        let colon = self.blanks(r);
        if self.ch(colon) == COLON {
            return Some(self.line_tail(colon + 1));
        }
        let mut b = r;
        while b < self.n && is_space(self.ch(b)) {
            b += 1;
        }
        if self.ch(b) != LBRACE {
            return None;
        }
        self.close_brace(b + 1).map(|c| c + 1)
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

    /// `(?:\r?\n|(?!\S))` at `q`: its end.
    fn closer(&self, q: usize) -> Option<usize> {
        let nl = newline_at(&self.text, q);
        if nl > 0 {
            return Some(q + nl);
        }
        (q >= self.n || is_space(self.ch(q))).then_some(q)
    }

    // --- scans ------------------------------------------------------------------------------

    /// The end of the run of `[\t ]` from `q`.
    fn blanks(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && is_blank(self.ch(j)) {
            j += 1;
        }
        j
    }

    /// The end of the run of `[0-9]` from `q`, a run scanned once.
    fn digit_run(&mut self, q: usize) -> usize {
        let (from, to) = self.digits;
        if q >= from && q < to {
            return to;
        }
        let mut j = q;
        while j < self.n && is_digit(self.ch(j)) {
            j += 1;
        }
        self.digits = (q, j);
        j
    }

    /// The end of the run of `[^\n\r]` from `q`.
    fn line_end(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && !is_break(self.ch(j)) {
            j += 1;
        }
        j
    }

    /// `[^\n\r]*?(?=%%)|[^\n\r]*` from `q`: the first `%%` on the line, else the line end.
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
            .position(|&c| c == u16::from(b'}'))
            .map(|k| q + k);
        self.brace = Some((q, at));
        at
    }

    // --- offsets and output -----------------------------------------------------------------

    /// Source offset of `text[i]`; the end of the source from the appended line break on.
    fn source(&mut self, i: usize) -> usize {
        if i >= self.len {
            return self.src.len();
        }
        match self.offsets.as_mut() {
            Some(o) => o.source(i),
            None => i,
        }
    }

    /// Writes the removed spans that start before `at` (a source offset) as trivia.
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

    /// Writes the token `text[s, e)` with its source range.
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
