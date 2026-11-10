// Ported from @mermaid-js/diagram-gitgraph 13.0.0-alpha.1, `src/parser/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! gitGraph lexer: the token rules of v12's Chevrotain lexer (`@mermaid-js/parser@2.0.1`, built
//! from `gitGraph.langium`, `common.langium` and `reference.langium`), in its order:
//!
//!   cherry-pick, gitGraph:, HIGHLIGHT, gitGraph, checkout, REVERSE, parent:, commit, NORMAL,
//!   branch, order:, switch, type:, merge, msg:, tag:, id:, LR, TB, BT, `:`, ACC_DESCR,
//!   ACC_TITLE, TITLE, INT, STRING, NEWLINE, WHITESPACE (skipped), YAML, DIRECTIVE,
//!   SINGLE_LINE_COMMENT (hidden), REFERENCE.
//!
//! The first rule in order wins, except that a word keyword (not the `…:` ones) yields to
//! REFERENCE where REFERENCE matches more (`commits`, `cherry-pick03`); TITLE has none, so
//! `titled` is TITLE `title` and REFERENCE `d`; `gitGraph` needs a blank, `%%` or the end after
//! it; a regex backtracks inside a rule (`10.5` is INT `1`, INT `0`, then an error); `\s` and
//! `\S` are JavaScript's and `\w` is ASCII; `[^\n\r]` stops at LF and CR only. Where no rule
//! matches it writes one `Error` token over the characters up to the next offset where one
//! does. It lexes the text v12 lexed (the source view cuts the comment lines, directives and
//! dropped `;` v12 removed, and tag quotes read as `'`); every token maps back to its range in
//! the source, and each removed span is a trivia token in source order. Offsets are UTF-16.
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
const SLASH: u32 = b'/' as u32;
const DIGIT_0: u32 = b'0' as u32;
const DQUOTE: u32 = b'"' as u32;
const APOSTROPHE: u32 = b'\'' as u32;
const BACKSLASH: u32 = b'\\' as u32;

/// The keyword rules in Chevrotain's order: word, kind, and whether REFERENCE is its longer
/// alternative (every word keyword; not the `…:` ones).
const KEYWORDS: [(&str, u16, bool); 20] = [
    ("cherry-pick", t::CHERRY_PICK, true),
    ("gitGraph:", t::GIT_GRAPH_COLON, false),
    ("HIGHLIGHT", t::HIGHLIGHT, true),
    ("gitGraph", t::GIT_GRAPH, true),
    ("checkout", t::CHECKOUT, true),
    ("REVERSE", t::REVERSE, true),
    ("parent:", t::PARENT, false),
    ("commit", t::COMMIT, true),
    ("NORMAL", t::NORMAL, true),
    ("branch", t::BRANCH, true),
    ("order:", t::ORDER, false),
    ("switch", t::SWITCH, true),
    ("type:", t::TYPE, false),
    ("merge", t::MERGE, true),
    ("msg:", t::MSG, false),
    ("tag:", t::TAG, false),
    ("id:", t::ID, false),
    ("LR", t::LR, true),
    ("TB", t::TB, true),
    ("BT", t::BT, true),
];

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

/// Lexes the gitGraph body `src[from…]`; `view` is its source view.
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> TokenStream {
    GitLexer::new(src, from, view).run()
}

struct GitLexer<'a> {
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
}

impl<'a> GitLexer<'a> {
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
            w: TokenWriter::new(len.saturating_sub(p) / 6 + 8),
            p,
            kind: SKIP,
            digits: (usize::MAX, 0),
            string_fails: [0, 0],
            brace: None,
            yaml_fails: usize::MAX,
            directive_fails: usize::MAX,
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
        let mut e = if is_letter(c) {
            self.keyword(p, c)
        } else {
            None
        };
        if e.is_none() && c == COLON {
            e = self.matched(t::COLON, p + 1);
        }
        if e.is_none() {
            e = self.accessibility(p);
        }
        if e.is_none() && is_digit(c) {
            e = self.int(p);
        }
        if e.is_none() && (c == DQUOTE || c == APOSTROPHE) {
            e = self.string(p, c);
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
        if e.is_none() && is_word(c) {
            let end = self.reference(p);
            e = self.matched(t::REFERENCE, end);
        }
        e
    }

    fn matched(&mut self, k: u16, end: usize) -> Option<usize> {
        self.kind = k;
        Some(end)
    }

    // --- rules ------------------------------------------------------------------------------

    /// The keyword rules, in order: the first whose word is at `p` (and, for `gitGraph`,
    /// followed by `(?:(?=%%)|(?!\S))`), unless it is a word keyword and REFERENCE matches more
    /// there.
    fn keyword(&mut self, p: usize, c: u32) -> Option<usize> {
        for (word, k, longer) in KEYWORDS {
            if u32::from(word.as_bytes()[0]) != c || !starts_with(&self.text, p, word) {
                continue;
            }
            let q = p + word.len();
            if k == t::GIT_GRAPH && !self.boundary(q) {
                continue;
            }
            if longer {
                let r = self.reference(p);
                if r > q {
                    return self.matched(t::REFERENCE, r);
                }
            }
            return self.matched(k, q);
        }
        None
    }

    /// `(?:(?=%%)|(?!\S))` at `q`.
    fn boundary(&self, q: usize) -> bool {
        let c = self.ch(q);
        q >= self.n || is_space(c) || (c == PERCENT && self.ch(q + 1) == PERCENT)
    }

    /// INT: `0|[1-9][0-9]*(?!\.)`, with the regex's backtracking: a digit run before a `.`
    /// gives up its last digit (`12.` is `1`; `1.` is no INT).
    fn int(&mut self, p: usize) -> Option<usize> {
        if self.ch(p) == DIGIT_0 {
            return self.matched(t::INT, p + 1);
        }
        let d = self.digit_run(p);
        if self.ch(d) != DOT {
            return self.matched(t::INT, d);
        }
        if d - p >= 2 {
            self.matched(t::INT, d - 1)
        } else {
            None
        }
    }

    /// REFERENCE from a `\w` at `p`: `\w([-./\w]*[-\w])?`, the run to its last `[-\w]`.
    fn reference(&self, p: usize) -> usize {
        let mut last = p + 1;
        let mut j = p + 1;
        while j < self.n {
            let c = self.ch(j);
            if is_word(c) || c == DASH {
                last = j + 1;
            } else if c != DOT && c != SLASH {
                break;
            }
            j += 1;
        }
        last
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

/// An ASCII letter.
fn is_letter(c: u32) -> bool {
    (u32::from(b'a')..=u32::from(b'z')).contains(&c)
        || (u32::from(b'A')..=u32::from(b'Z')).contains(&c)
}
