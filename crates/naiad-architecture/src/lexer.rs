// Ported from @mermaid-js/diagram-architecture 13.0.0-beta.4, `src/parser/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Architecture lexer: the token rules of v12's Chevrotain lexer (`@mermaid-js/parser@2.0.1`,
//! built from `architecture.langium`, `arch.langium` and `common.langium`), in its order:
//!
//!   architecture-beta, junction, service, column, group, align, row, `--`, in, `:`, `-`,
//!   ARROW_DIRECTION, ARROW_GROUP, ARROW_INTO, ACC_DESCR, ACC_TITLE, TITLE, STRING, ID, NEWLINE,
//!   WHITESPACE (skipped), YAML, DIRECTIVE, SINGLE_LINE_COMMENT (hidden), ARCH_ICON, ARCH_TITLE.
//!
//! The first rule in order wins, except that the word keywords have ID as their longer
//! alternative (`services`, `rows` and `architecture-betax` are names) and `--` and `-` have
//! YAML. ARROW_DIRECTION has none and comes before ID, so a name that starts with a capital
//! `L`, `R`, `T` or `B` splits (`Backend` is `B` then the name `ackend`); so does one that
//! starts with `title`. ACC_DESCR, ACC_TITLE and TITLE start `[\t ]*`, so they take the blanks
//! before them. Where no rule matches it writes one `Error` token over the characters up to
//! the next offset where one does. It lexes the text v12 lexed (the source view cuts the
//! comment lines, directives and dropped `;` v12 removed, and tag quotes read as `'`); every
//! token maps back to its range in the source. Offsets are UTF-16.
//!
//! Every scan is linear in the text: a string, `}`, YAML or directive scan that failed is not
//! repeated for a start it covered, and a label's run stops at the next bracket.

use naiad_core::parser_kit::{
    HoleKind, QUOTE, SourceOffsets, SourceView, TokenStream, TokenWriter, code_point_end, cu,
    first_hole, index_of, is_line_end, is_space, is_word, kind, local_offset, starts_with,
};

use crate::tokens as t;

const LF: u32 = 10;
const CR: u32 = 13;
const COLON: u32 = b':' as u32;
const DASH: u32 = b'-' as u32;
const PERCENT: u32 = b'%' as u32;
const LBRACE: u32 = b'{' as u32;
const LBRACKET: u32 = b'[' as u32;
const RBRACKET: u32 = b']' as u32;
const LPAREN: u32 = b'(' as u32;
const RPAREN: u32 = b')' as u32;
const LT: u32 = b'<' as u32;
const GT: u32 = b'>' as u32;
const DQUOTE: u32 = b'"' as u32;
const APOSTROPHE: u32 = b'\'' as u32;
const BACKSLASH: u32 = b'\\' as u32;

const ARROW_GROUP: &str = "{group}";

/// The `kind` of a rule that matched and writes no token (WHITESPACE).
const SKIP: u16 = u16::MAX;

fn is_break(c: u32) -> bool {
    c == LF || c == CR
}

fn is_blank(c: u32) -> bool {
    c == 32 || c == 9
}

/// ARROW_DIRECTION's characters: `L`, `R`, `T`, `B`.
fn is_direction(c: u32) -> bool {
    matches!(c, 0x4c | 0x52 | 0x54 | 0x42)
}

/// ARCH_ICON's `[\w-:]`.
fn is_icon_char(c: u32) -> bool {
    is_word(c) || c == DASH || c == COLON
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

/// Lexes the architecture body `src[from…]`; `view` is its source view.
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> TokenStream {
    ArchitectureLexer::new(src, from, view).run()
}

struct ArchitectureLexer<'a> {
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
    /// A `"` (`[0]`) or `'` (`[1]`) string starting before this fails.
    string_fails: [usize; 2],
    /// Where the last `}` search started and what it found.
    brace: Option<(usize, Option<usize>)>,
    /// A YAML block whose body starts at or after this has no closing line.
    yaml_fails: usize,
    /// A directive whose body starts at or after this has no closing `}%%`.
    directive_fails: usize,
    /// Whether anything but line breaks, blanks and trivia was scanned (an unmatched character
    /// counts): only before that is `architecture` the header (D902).
    started: bool,
}

impl<'a> ArchitectureLexer<'a> {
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
            w: TokenWriter::new(len.saturating_sub(p) / 4 + 8),
            p,
            kind: SKIP,
            string_fails: [0, 0],
            brace: None,
            yaml_fails: usize::MAX,
            directive_fails: usize::MAX,
            started: false,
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
        let e = self.rules(p);
        if e.is_none() || !self.blank() {
            self.started = true;
        }
        e
    }

    /// Whether the last match is a line break, blanks or trivia: what may come before the header.
    fn blank(&self) -> bool {
        let k = self.kind;
        k == SKIP || k == kind::NEWLINE || t::TRIVIA.has(k)
    }

    /// The rules in their order, the first that matches at `p` winning.
    fn rules(&mut self, p: usize) -> Option<usize> {
        let c = self.ch(p);
        let mut e = self.keywords(p, c);
        if e.is_none() && is_direction(c) {
            e = self.matched(t::DIRECTION, p + 1);
        }
        if e.is_none() && c == LBRACE && starts_with(&self.text, p, ARROW_GROUP) {
            e = self.matched(t::ARROW_GROUP, p + ARROW_GROUP.len());
        }
        if e.is_none() && (c == LT || c == GT) {
            e = self.matched(t::ARROW_INTO, p + 1);
        }
        if e.is_none() {
            e = self.accessibility(p);
        }
        if e.is_none() {
            e = self.common(p, c);
        }
        if e.is_none() && c == LPAREN {
            e = self.icon(p);
        }
        if e.is_none() && c == LBRACKET {
            e = self.label(p);
        }
        e
    }

    /// `common`'s rules after TITLE: STRING, ID, NEWLINE, WHITESPACE, DIRECTIVE, comments.
    fn common(&mut self, p: usize, c: u32) -> Option<usize> {
        let mut e = None;
        if (c == DQUOTE || c == APOSTROPHE)
            && let Some(q) = self.quoted(p, c)
        {
            e = self.matched(t::STRING, q);
        }
        if e.is_none() && is_word(c) {
            let end = self.id(p);
            e = self.matched(t::ID, end);
        }
        if e.is_none() && is_break(c) {
            e = self.matched(kind::NEWLINE, p + self.newline(p));
        }
        if e.is_none() && is_blank(c) {
            e = self.matched(SKIP, self.blanks(p));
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

    /// The keywords: the word keywords, each of which gives way to an ID that matches longer;
    /// `--` and `-`, which give way to a YAML block; `:`.
    fn keywords(&mut self, p: usize, c: u32) -> Option<usize> {
        if c == DASH {
            if let Some(e) = self.yaml(p) {
                return Some(e);
            }
            return if self.ch(p + 1) == DASH {
                self.matched(t::DASH_DASH, p + 2)
            } else {
                self.matched(t::DASH, p + 1)
            };
        }
        if c == COLON {
            return self.matched(t::COLON, p + 1);
        }
        for (word, k) in t::KEYWORDS {
            if !starts_with(&self.text, p, word) {
                continue;
            }
            let q = p + word.len();
            let end = self.id(p);
            // `architecture` is the header only as the first word of the text; after it, the id
            // v12 lexed (D902).
            if k == t::ARCHITECTURE && self.started {
                return self.matched(t::ID, end.max(q));
            }
            return if end > q {
                self.matched(t::ID, end)
            } else {
                self.matched(k, q)
            };
        }
        None
    }

    /// `"([^"\\]|\\.)*"` or the same with `'` from `p`: its end. STRING, and the quoted forms
    /// of ARCH_TITLE after its `[`. A scan fails at the end of the text or at a `\` before a
    /// line end; a start before a failure of its kind fails at once.
    fn quoted(&mut self, p: usize, quote: u32) -> Option<usize> {
        let k = usize::from(quote != DQUOTE);
        if p < self.string_fails[k] {
            return None;
        }
        let n = self.n;
        let mut j = p + 1;
        while j < n {
            let c = self.ch(j);
            if c == quote {
                return Some(j + 1);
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

    /// ARCH_ICON: `\([\w-:]+\)`.
    fn icon(&mut self, p: usize) -> Option<usize> {
        let mut j = p + 1;
        while j < self.n && is_icon_char(self.ch(j)) {
            j += 1;
        }
        if j > p + 1 && self.ch(j) == RPAREN {
            self.matched(t::ICON, j + 1)
        } else {
            None
        }
    }

    /// ARCH_TITLE: `\[(?:"([^"\\]|\\.)*"|'([^'\\]|\\.)*'|[^\[\]\r\n]+)\]`. A quoted form needs
    /// the `]` right after its closing quote; else the run, which ends at the first bracket or
    /// line break, needs that to be `]`.
    fn label(&mut self, p: usize) -> Option<usize> {
        let q = p + 1;
        let c = self.ch(q);
        if (c == DQUOTE || c == APOSTROPHE)
            && let Some(e) = self.quoted(q, c)
            && self.ch(e) == RBRACKET
        {
            return self.matched(t::LABEL, e + 1);
        }
        let mut j = q;
        while j < self.n {
            let d = self.ch(j);
            if d == LBRACKET || d == RBRACKET || is_break(d) {
                break;
            }
            j += 1;
        }
        if j > q && self.ch(j) == RBRACKET {
            self.matched(t::LABEL, j + 1)
        } else {
            None
        }
    }

    /// The length of the line break at `q` (`\r?\n` or a lone CR), or 0. A CR that ends the
    /// source is one break on its own, not a CRLF with the appended line break.
    fn newline(&self, q: usize) -> usize {
        let nl = newline_at(&self.text, q);
        if nl == 2 && q + 1 == self.len { 1 } else { nl }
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
        let nl = self.newline(b);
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
        let nl = self.newline(q);
        if nl > 0 {
            return Some(q + nl);
        }
        (q >= self.n || is_space(self.ch(q))).then_some(q)
    }

    /// The end of the run of `[\t ]` from `q`.
    fn blanks(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && is_blank(self.ch(j)) {
            j += 1;
        }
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
