// Ported from @mermaid-js/diagram-sequence 13.0.0-beta.5, `src/parser/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Sequence lexer: a state machine mirroring the start conditions and rule order of v12's
//! `sequenceDiagram.jison`. It lexes the text v12 lexed (comments and directives cut out) and
//! maps each token back to its range in the source. Offsets are UTF-16. The first rule in
//! order wins; the lexer is case-insensitive for ASCII letters.

use naiad_core::parser_kit::{
    HoleKind, SourceOffsets, SourceView, TokenStream, TokenWriter, code_point_end, cu, first_hole,
    index_of_unit, is_digit, is_space, is_word, kind, local_offset,
};

use crate::tokens as t;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum S {
    Initial,
    Id,
    Alias,
    Line,
    Config,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
    /// Entered after an arrow: v12 added it after 12.4.1 (mermaid-js/mermaid#8830, D875).
    ArrowEnd,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum B {
    Word,
    Menu,
}

struct Kw {
    word: &'static str,
    kind: u16,
    begin: Option<S>,
    boundary: B,
}

const fn kw(word: &'static str, kind: u16, begin: Option<S>) -> Kw {
    Kw {
        word,
        kind,
        begin,
        boundary: B::Word,
    }
}

const fn menu(word: &'static str, kind: u16) -> Kw {
    Kw {
        word,
        kind,
        begin: None,
        boundary: B::Menu,
    }
}

const KEYWORDS: [Kw; 27] = [
    kw("box", t::BOX, Some(S::Line)),
    kw("participant", t::PARTICIPANT, Some(S::Id)),
    kw("actor", t::PARTICIPANT_ACTOR, Some(S::Id)),
    kw("create", t::CREATE, None),
    kw("destroy", t::DESTROY, Some(S::Id)),
    kw("loop", t::LOOP, Some(S::Line)),
    kw("rect", t::RECT, Some(S::Line)),
    kw("opt", t::OPT, Some(S::Line)),
    kw("alt", t::ALT, Some(S::Line)),
    kw("else", t::ELSE, Some(S::Line)),
    kw("par", t::PAR, Some(S::Line)),
    kw("par_over", t::PAR_OVER, Some(S::Line)),
    kw("and", t::AND, Some(S::Line)),
    kw("critical", t::CRITICAL, Some(S::Line)),
    kw("option", t::OPTION, Some(S::Line)),
    kw("break", t::BREAK, Some(S::Line)),
    kw("end", t::END, None),
    kw("left of", t::LEFT_OF, None),
    kw("right of", t::RIGHT_OF, None),
    menu("links", t::LINKS),
    menu("link", t::LINK),
    menu("properties", t::PROPERTIES),
    menu("details", t::DETAILS),
    kw("over", t::OVER, None),
    kw("note", t::NOTE, None),
    kw("activate", t::ACTIVATE, Some(S::Id)),
    kw("deactivate", t::DEACTIVATE, Some(S::Id)),
];

const LATE_KEYWORDS: [Kw; 3] = [
    kw("sequencediagram", t::SD, None),
    kw("autonumber", t::AUTONUMBER, None),
    kw("off", t::OFF, None),
];

const ARROWS: [(&str, u16); 26] = [
    ("->>", t::SOLID_ARROW),
    ("<<->>", t::BIDIRECTIONAL_SOLID_ARROW),
    ("-->>", t::DOTTED_ARROW),
    ("<<-->>", t::BIDIRECTIONAL_DOTTED_ARROW),
    ("->", t::SOLID_OPEN_ARROW),
    ("-->", t::DOTTED_OPEN_ARROW),
    ("-x", t::SOLID_CROSS),
    ("--x", t::DOTTED_CROSS),
    ("-)", t::SOLID_POINT),
    ("--)", t::DOTTED_POINT),
    ("--|\\", t::SOLID_ARROW_TOP_DOTTED),
    ("--|/", t::SOLID_ARROW_BOTTOM_DOTTED),
    ("--\\\\", t::STICK_ARROW_TOP_DOTTED),
    ("--//", t::STICK_ARROW_BOTTOM_DOTTED),
    ("/|--", t::SOLID_ARROW_TOP_REVERSE_DOTTED),
    ("\\|--", t::SOLID_ARROW_BOTTOM_REVERSE_DOTTED),
    ("//--", t::STICK_ARROW_TOP_REVERSE_DOTTED),
    ("\\\\--", t::STICK_ARROW_BOTTOM_REVERSE_DOTTED),
    ("-|\\", t::SOLID_ARROW_TOP),
    ("-|/", t::SOLID_ARROW_BOTTOM),
    ("-\\\\", t::STICK_ARROW_TOP),
    ("-//", t::STICK_ARROW_BOTTOM),
    ("/|-", t::SOLID_ARROW_TOP_REVERSE),
    ("\\|-", t::SOLID_ARROW_BOTTOM_REVERSE),
    ("//-", t::STICK_ARROW_TOP_REVERSE),
    ("\\\\-", t::STICK_ARROW_BOTTOM_REVERSE),
];

const fn c(b: u8) -> u32 {
    b as u32
}

const LF: u32 = 10;
const CR: u32 = 13;
const TAB: u32 = 9;
const SPACE: u32 = 32;
const AT: u32 = c(b'@');
const BACKSLASH: u32 = c(b'\\');
const COLON: u32 = c(b':');
const COMMA: u32 = c(b',');
const DASH: u32 = c(b'-');
const DOT: u32 = c(b'.');
const GT: u32 = c(b'>');
const HASH: u32 = c(b'#');
const LBRACE: u32 = c(b'{');
const LPAREN: u32 = c(b'(');
const LT: u32 = c(b'<');
const PERCENT: u32 = c(b'%');
const PIPE: u32 = c(b'|');
const PLUS: u32 = c(b'+');
const RBRACE: u32 = c(b'}');
const RPAREN: u32 = c(b')');
const SEMI: u32 = c(b';');
const SLASH: u32 = c(b'/');
const LOWER_X: u32 = c(b'x');

fn is_arrow_start(c: u32) -> bool {
    c == DASH || c == LT || c == SLASH || c == BACKSLASH
}

fn lower(c: u32) -> u32 {
    if (65..=90).contains(&c) { c + 32 } else { c }
}

fn is_actor_stop(c: u32) -> bool {
    c == SLASH || c == BACKSLASH || c == LPAREN || c == RPAREN || is_actor_tail_stop(c)
}

fn is_actor_tail_stop(c: u32) -> bool {
    matches!(c, PLUS | LT | DASH | GT | COLON | LF | COMMA | SEMI)
}

fn is_id_stop(c: u32) -> bool {
    matches!(c, LT | GT | COLON | LF | COMMA | SEMI | AT)
}

fn is_line_stop(c: u32) -> bool {
    c == HASH || c == LF || c == SEMI
}

fn is_menu_stop(c: u32) -> bool {
    c == u32::MAX
        || is_space(c)
        || matches!(
            c,
            SLASH | BACKSLASH | PLUS | LPAREN | RPAREN | LT | GT | COLON | COMMA | SEMI | DASH
        )
}

fn is_line_blank(c: u32) -> bool {
    c != LF && is_space(c)
}

/// The text the lexer reads, of the view's length: CRLF reads as two LFs, a lone CR as LF and
/// each `#name;` entity as `ﬂname¶` (v12's placeholders).
fn lexer_text(text: &[u16]) -> Vec<u16> {
    let mut out = text.to_vec();
    let mut i = 0;
    while i < out.len() {
        if out[i] == 13 {
            out[i] = 10;
            if out.get(i + 1) == Some(&10) {
                i += 1;
            }
        }
        i += 1;
    }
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
    out
}

/// Lexes the sequence body `src[from…]`; `view` is its source view.
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> TokenStream {
    SequenceLexer::new(src, from, view).run()
}

struct SequenceLexer<'a> {
    src: &'a [u16],
    text: Vec<u16>,
    raw: &'a [u16],
    len: usize,
    n: usize,
    offsets: Option<SourceOffsets<'a>>,
    view: &'a SourceView,
    hole: usize,
    w: TokenWriter,
    stack: Vec<S>,
    state: S,
    p: usize,
}

impl<'a> SequenceLexer<'a> {
    fn new(src: &'a [u16], from: usize, view: &'a SourceView) -> Self {
        let mut text = lexer_text(&view.text);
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
            w: TokenWriter::new((len.saturating_sub(p) >> 2) + 8),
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
        while self.p < self.len && is_space(self.ch(self.p)) {
            self.p += 1;
        }
        while self.p < self.n {
            self.next();
        }
        let end = match self.state {
            S::Initial => Some(t::EOF),
            S::Alias => Some(t::ALIAS_END),
            S::Line => Some(t::REST_OF_LINE),
            S::AccTitle => Some(t::ACC_TITLE_VALUE),
            S::AccDescr => Some(t::ACC_DESCR_VALUE),
            S::AccDescrMultiline => Some(t::ACC_DESCR_MULTILINE_VALUE),
            _ => None,
        };
        if let Some(k) = end {
            self.emit(k, self.len, self.len);
        }
        self.trivia(self.src.len() + 1);
        let len = self.src.len();
        self.w.finish(len)
    }

    fn next(&mut self) {
        let c = self.ch(self.p);
        if !self.step(c) {
            let e = if c == LF {
                self.p
            } else {
                code_point_end(&self.text, self.p)
            };
            // On a line break the token is empty and the initial state takes the LF next.
            self.emit(kind::ERROR, self.p, e);
            self.stack.clear();
            self.state = S::Initial;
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

    fn emit_to(&mut self, k: u16, s: usize, e: usize, next: usize) -> bool {
        let mut a = self.source(s);
        let last = e.min(self.len);
        let mut b = if last > s {
            self.source(last - 1) + 1
        } else {
            a
        };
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
        self.p = next;
        true
    }

    fn emit(&mut self, k: u16, s: usize, e: usize) -> bool {
        self.emit_to(k, s, e, e)
    }

    fn trimmed(&mut self, k: u16, s: usize, e: usize) -> bool {
        let mut a = s;
        let mut b = e;
        while a < b && is_space(self.ch(a)) {
            a += 1;
        }
        while b > a && is_space(self.ch(b - 1)) {
            b -= 1;
        }
        self.emit_to(k, a, b, e)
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

    fn find(&self, ch: u8, q: usize) -> usize {
        index_of_unit(&self.text, ch.into(), q).unwrap_or(self.n)
    }

    fn blanks(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && is_space(self.ch(j)) {
            j += 1;
        }
        j
    }

    fn line_blanks(&self, q: usize) -> usize {
        let mut j = q;
        while is_line_blank(self.ch(j)) {
            j += 1;
        }
        j
    }

    fn line_run(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && !is_line_stop(self.ch(j)) {
            j += 1;
        }
        j
    }

    fn literal(&self, word: &str, q: usize) -> bool {
        if q + word.len() > self.n {
            return false;
        }
        word.bytes()
            .enumerate()
            .all(|(k, b)| lower(self.ch(q + k)) == u32::from(b))
    }

    fn as_at(&self, q: usize) -> bool {
        self.literal("as", q) && is_space(self.ch(q + 2))
    }

    // --- states -----------------------------------------------------------------------------

    fn step(&mut self, c: u32) -> bool {
        match self.state {
            S::Initial => self.initial(c),
            S::Id => self.id(c),
            S::Alias => self.alias(c),
            S::Line => self.line(c),
            S::Config => self.config(c),
            S::AccTitle | S::AccDescr => self.acc_value(),
            S::AccDescrMultiline => self.acc_descr_multiline(c),
            S::ArrowEnd => self.arrow_end(c),
        }
    }

    /// Right after an arrow (D875): a `-` or `+` is the activation shortcut, never the start of
    /// another arrow (`B-->>-xA` deactivates `B` and sends to `xA`). A run of blanks that does
    /// not start with a line break is skipped whole, as the initial state skips it. Anything
    /// else, a line break directly after the arrow included, leaves the state without reading a
    /// character (jison's empty rule), and the initial state reads it.
    fn arrow_end(&mut self, c: u32) -> bool {
        let p = self.p;
        if is_line_blank(c) {
            let mut e = p;
            while e < self.n && is_space(self.ch(e)) {
                e += 1;
            }
            self.p = e;
            return true;
        }
        self.pop();
        if c == DASH {
            return self.emit(t::MINUS, p, p + 1);
        }
        if c == PLUS {
            return self.emit(t::PLUS, p, p + 1);
        }
        true
    }

    fn initial(&mut self, c: u32) -> bool {
        let p = self.p;
        if c == LF {
            let mut e = p + 1;
            while self.ch(e) == LF {
                e += 1;
            }
            return self.emit(kind::NEWLINE, p, e);
        }
        if is_space(c) {
            self.p = self.blanks(p);
            return true;
        }
        if c == HASH
            || (c == PERCENT && self.ch(p + 1) != LBRACE)
            || (c != RBRACE && self.ch(p + 1) == PERCENT && self.ch(p + 2) == PERCENT)
        {
            let e = self.line_end(p);
            return self.emit(kind::COMMENT, p, e);
        }
        if self.num(c) || self.keyword(&KEYWORDS) || self.titles(c) || self.acc(c) {
            return true;
        }
        if self.keyword(&LATE_KEYWORDS) {
            return true;
        }
        if c == COMMA {
            return self.emit(t::COMMA, p, p + 1);
        }
        if c == SEMI {
            return self.emit(t::SEMI, p, p + 1);
        }
        if self.actor(c) {
            return true;
        }
        if is_arrow_start(c) && self.arrow() {
            return true;
        }
        if c == COLON {
            let e = self.line_run(p + 1);
            return self.emit(t::TXT, p, e);
        }
        if c == PLUS {
            return self.emit(t::PLUS, p, p + 1);
        }
        if c == DASH {
            return self.emit(t::MINUS, p, p + 1);
        }
        if c == LPAREN && self.ch(p + 1) == RPAREN {
            return self.emit(t::PARENS, p, p + 2);
        }
        self.emit(t::INVALID, p, p + 1)
    }

    /// `([0-9]+(\.[0-9]{1,2})?|\.[0-9]{1,2})(?=[ \n]+)`
    fn num(&mut self, c: u32) -> bool {
        let p = self.p;
        let mut e = p;
        while is_digit(self.ch(e)) {
            e += 1;
        }
        if e == p && c != DOT {
            return false;
        }
        if self.ch(e) == DOT && is_digit(self.ch(e + 1)) {
            e += 2;
            if is_digit(self.ch(e)) {
                e += 1;
            }
        } else if e == p {
            return false;
        }
        let d = self.ch(e);
        if d != SPACE && d != LF {
            return false;
        }
        self.emit(t::NUM, p, e)
    }

    fn keyword(&mut self, list: &[Kw]) -> bool {
        let p = self.p;
        let c = lower(self.ch(p));
        for k in list {
            if u32::from(k.word.as_bytes()[0]) != c || !self.literal(k.word, p) {
                continue;
            }
            let e = p + k.word.len();
            if k.boundary == B::Word {
                if is_word(self.ch(e)) {
                    continue;
                }
            } else {
                let mut j = e;
                while self.ch(j) == SPACE || self.ch(j) == TAB {
                    j += 1;
                }
                if j == e || is_menu_stop(self.ch(j)) {
                    continue;
                }
            }
            self.emit(k.kind, p, e);
            if let Some(s) = k.begin {
                self.push(s);
            }
            return true;
        }
        false
    }

    /// `title\s[^#\n;]+` and `title:\s[^#\n;]+`.
    fn titles(&mut self, ch: u32) -> bool {
        if lower(ch) != c(b't') || !self.literal("title", self.p) {
            return false;
        }
        let q = self.p + 5;
        let colon = usize::from(self.ch(q) == COLON);
        if !is_space(self.ch(q + colon)) {
            return false;
        }
        let after = q + colon + if cu(self.raw, q + colon) == CR { 2 } else { 1 };
        let e = self.line_run(after);
        if e == after {
            return false;
        }
        let k = if colon == 1 {
            t::LEGACY_TITLE
        } else {
            t::TITLE
        };
        self.emit(k, self.p, e)
    }

    /// `accTitle\s*:\s*`, `accDescr\s*:\s*` and `accDescr\s*\{\s*`.
    fn acc(&mut self, ch: u32) -> bool {
        let p = self.p;
        if lower(ch) != c(b'a') {
            return false;
        }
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

    /// The generic ACTOR rule, trimmed.
    fn actor(&mut self, c: u32) -> bool {
        let p = self.p;
        if is_actor_stop(c) {
            return false;
        }
        let mut q = p + 1;
        while q < self.n && !is_actor_stop(self.ch(q)) {
            q += 1;
        }
        loop {
            if self.arrow_prefix(q) {
                break;
            }
            let mut j = q;
            while self.ch(j) == DASH {
                j += 1;
            }
            if j >= self.n || is_actor_tail_stop(self.ch(j)) {
                break;
            }
            while j < self.n && !is_actor_tail_stop(self.ch(j)) {
                j += 1;
            }
            q = j;
        }
        self.trimmed(t::ACTOR, p, q)
    }

    fn arrow_prefix(&self, q: usize) -> bool {
        let c = self.ch(q);
        let d = self.ch(q + 1);
        if c == DASH {
            if lower(d) == LOWER_X || d == RPAREN || d == BACKSLASH || d == SLASH || d == DASH {
                return true;
            }
            let e = self.ch(q + 2);
            return d == PIPE && (e == BACKSLASH || e == SLASH);
        }
        if c == SLASH || c == BACKSLASH {
            return (d == PIPE || d == c) && self.ch(q + 2) == DASH;
        }
        c == LPAREN && d == RPAREN
    }

    fn arrow(&mut self) -> bool {
        let p = self.p;
        for (word, k) in ARROWS {
            if self.literal(word, p) {
                self.emit(k, p, p + word.len());
                self.push(S::ArrowEnd);
                return true;
            }
        }
        false
    }

    fn id(&mut self, c: u32) -> bool {
        let p = self.p;
        if is_line_blank(c) {
            self.p = self.line_blanks(p + 1);
            return true;
        }
        if c == HASH {
            let e = self.line_end(p);
            return self.emit(kind::COMMENT, p, e);
        }
        if c == AT && self.ch(p + 1) == LBRACE {
            self.emit(t::CONFIG_START, p, p + 2);
            self.push(S::Config);
            return true;
        }
        let mut e = p;
        while e < self.n && !is_id_stop(self.ch(e)) && !is_space(self.ch(e)) {
            e += 1;
        }
        if e > p {
            let j = self.blanks(e);
            if self.ch(j) == AT && self.ch(j + 1) == LBRACE {
                return self.emit(t::ACTOR, p, e);
            }
            if j > e && self.as_at(j) {
                self.emit(t::ACTOR, p, e);
                self.push(S::Alias);
                return true;
            }
        }
        self.id_run(c, e)
    }

    fn id_run(&mut self, c: u32, from: usize) -> bool {
        let p = self.p;
        let mut e = from;
        while e < self.n && !is_id_stop(self.ch(e)) {
            e += 1;
        }
        let d = self.ch(e);
        if e > p {
            let mut end = (d == LF || d == SEMI || e >= self.n).then_some(e);
            let mut h = e - 1;
            while end.is_none() && h > p {
                if self.ch(h) == HASH {
                    end = Some(h);
                }
                h -= 1;
            }
            if let Some(end) = end {
                self.trimmed(t::ACTOR, p, end);
                self.pop();
                return true;
            }
        }
        if d == LT {
            let le = self.line_end(e);
            self.emit(t::INVALID, p, le);
            self.pop();
            return true;
        }
        if c == LF {
            return false;
        }
        let le = self.line_end(p);
        self.trimmed(t::INVALID, p, le);
        self.pop();
        true
    }

    fn alias(&mut self, c: u32) -> bool {
        let p = self.p;
        if is_line_blank(c) {
            self.p = self.line_blanks(p + 1);
            return true;
        }
        if c == HASH {
            let e = self.line_end(p);
            return self.emit(kind::COMMENT, p, e);
        }
        self.pop();
        self.pop();
        if self.literal("as", p) && !is_word(self.ch(p + 2)) {
            self.emit(t::AS, p, p + 2);
            self.push(S::Line);
            return true;
        }
        self.emit(t::ALIAS_END, p, p)
    }

    fn line(&mut self, c: u32) -> bool {
        let p = self.p;
        if is_line_blank(c) {
            self.p = self.line_blanks(p + 1);
            return true;
        }
        if c == HASH {
            let e = self.line_end(p);
            return self.emit(kind::COMMENT, p, e);
        }
        self.pop();
        let e = self.line_run(p);
        self.emit(t::REST_OF_LINE, p, e)
    }

    fn config(&mut self, c: u32) -> bool {
        let p = self.p;
        if c != RBRACE {
            let e = self.find(b'}', p);
            return self.emit(t::CONFIG_CONTENT, p, e);
        }
        self.emit(t::CONFIG_END, p, p + 1);
        self.pop();
        let j = self.blanks(p + 1);
        if j > p + 1 && self.as_at(j) {
            self.push(S::Alias);
        } else {
            self.pop();
        }
        true
    }

    fn acc_value(&mut self) -> bool {
        let k = if self.state == S::AccTitle {
            t::ACC_TITLE_VALUE
        } else {
            t::ACC_DESCR_VALUE
        };
        self.pop();
        let e = self.line_end(self.p);
        self.emit(k, self.p, e)
    }

    fn acc_descr_multiline(&mut self, c: u32) -> bool {
        let p = self.p;
        if c == RBRACE {
            self.pop();
            return self.emit(t::ACC_DESCR_MULTILINE_END, p, p + 1);
        }
        let e = self.find(b'}', p);
        self.emit(t::ACC_DESCR_MULTILINE_VALUE, p, e)
    }
}
