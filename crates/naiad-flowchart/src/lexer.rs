// Ported from @mermaid-js/diagram-flowchart 13.0.0, `src/parser/lexer.ts`, which
// upstream ported from Pele's `src/diagrams/flowchart/lexer.ts` @ 3a2f075.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).

//! Flowchart lexer: a state machine mirroring the start conditions of v12's `flow.jison`. It
//! lexes the text v12 lexed (comments and directives cut out) and maps each token back to its
//! range in the source. Offsets are UTF-16. The sticky regexes of upstream are matched by hand,
//! with the same backtracking.

use naiad_core::parser_kit::{
    CharTable, HoleKind, QUOTE, SourceOffsets, SourceView, SourceViewOptions, TokenStream,
    TokenWriter, code_point_end, cu, first_hole, index_of, index_of_unit, is_digit, is_line_end,
    is_space, is_unicode_letter, is_word, kind, local_offset, source_view, starts_with,
};

use crate::tokens as t;

/// Flowchart's v12 source view: the shared rewrites plus flowParser's `}\s*\n` → `}\n`.
pub fn flow_source_view(src: &[u16], from: usize, directives: &[(usize, usize)]) -> SourceView {
    source_view(
        src,
        from,
        directives,
        SourceViewOptions {
            brace_newline: true,
            ..SourceViewOptions::default()
        },
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum S {
    Initial,
    String,
    MdString,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
    Dir,
    Text,
    EllipseText,
    TrapText,
    EdgeText,
    ThickEdgeText,
    DottedEdgeText,
    Click,
    CallbackName,
    CallbackArgs,
    ShapeData,
    ShapeDataStr,
}

fn eof_value_kind(state: S) -> Option<u16> {
    match state {
        S::AccTitle => Some(t::ACC_TITLE_VALUE),
        S::AccDescr => Some(t::ACC_DESCR_VALUE),
        S::AccDescrMultiline => Some(t::ACC_DESCR_MULTILINE_VALUE),
        S::Click => Some(t::CLICK),
        S::CallbackName => Some(t::CALLBACK_NAME),
        S::CallbackArgs => Some(t::CALLBACK_ARGS),
        _ => None,
    }
}

const NODE: u8 = 1;
const TEXT_STOP: u8 = 2;
const ELLIPSE_STOP: u8 = 4;
const TRAP_STOP: u8 = 8;
const SHAPE_DATA_STOP: u8 = 16;

fn chars() -> CharTable {
    CharTable::new(&[
        (
            NODE,
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!\"#$%&'*+.`?\\_/",
        ),
        (TEXT_STOP, "[](){}|"),
        (ELLIPSE_STOP, "()[]{}"),
        (TRAP_STOP, "\\[](){}/"),
        (SHAPE_DATA_STOP, "}^"),
    ])
}

const LINK_TARGETS: [&str; 4] = ["_self", "_blank", "_parent", "_top"];

const fn c(b: u8) -> u32 {
    b as u32
}

const LF: u32 = 10;
const CR: u32 = 13;
const DASH: u32 = c(b'-');
const EQUALS: u32 = c(b'=');
const DOT: u32 = c(b'.');
const DQUOTE: u32 = c(b'"');
const BACKTICK: u32 = c(b'`');
const LPAREN: u32 = c(b'(');
const RPAREN: u32 = c(b')');
const LBRACKET: u32 = c(b'[');
const RBRACKET: u32 = c(b']');
const LBRACE: u32 = c(b'{');
const RBRACE: u32 = c(b'}');
const PIPE: u32 = c(b'|');
const SLASH: u32 = c(b'/');
const BACKSLASH: u32 = c(b'\\');
const TILDE: u32 = c(b'~');
const LOWER_X: u32 = c(b'x');
const LOWER_O: u32 = c(b'o');
const LT: u32 = c(b'<');
const GT: u32 = c(b'>');
const HASH: u32 = c(b'#');
const AT: u32 = c(b'@');
const CARET: u32 = c(b'^');
const QUESTION: u32 = c(b'?');

fn is_nl(c: u32) -> bool {
    c == LF || c == CR
}

/// Lexes the flowchart body `src[from…]`. With `graph_keyword` false, a `graph` keyword no
/// longer opens the direction state (when lexing restarts mid-document after an error).
pub fn lex(src: &[u16], from: usize, view: &SourceView, graph_keyword: bool) -> TokenStream {
    FlowLexer::new(src, from, view, graph_keyword).run()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LinkRe {
    Link,
    Thick,
    Dotted,
}

struct FlowLexer<'a> {
    src_len: usize,
    text: Vec<u16>,
    len: usize,
    n: usize,
    offsets: Option<SourceOffsets<'a>>,
    view: &'a SourceView,
    hole: usize,
    w: TokenWriter,
    stack: Vec<S>,
    state: S,
    p: usize,
    from: usize,
    first_graph: bool,
    chars: CharTable,
    dir_next: Option<usize>,
    at_next: Option<usize>,
    line_end_at: Option<usize>,
    dir_failed: usize,
    run_end: usize,
    run_at: Option<usize>,
    ws_from: Option<usize>,
    ws_to: usize,
}

impl<'a> FlowLexer<'a> {
    fn new(src: &[u16], from: usize, view: &'a SourceView, graph_keyword: bool) -> Self {
        let mut text = view.text.clone();
        text.push(10);
        let len = view.text.len();
        let n = text.len();
        let p = local_offset(view, from);
        let dir_next = index_of(&text, "direction", p);
        let at_next = index_of_unit(&text, b'@'.into(), p);
        Self {
            src_len: src.len(),
            text,
            len,
            n,
            offsets: view.runs.as_deref().map(|r| SourceOffsets::new(r, 0)),
            view,
            hole: first_hole(view, from),
            w: TokenWriter::new(((len.saturating_sub(p)) >> 2) + 8),
            stack: Vec::new(),
            state: S::Initial,
            p,
            from: p,
            first_graph: graph_keyword,
            chars: chars(),
            dir_next,
            at_next,
            line_end_at: None,
            dir_failed: 0,
            run_end: 0,
            run_at: None,
            ws_from: None,
            ws_to: 0,
        }
    }

    #[inline]
    fn ch(&self, i: usize) -> u32 {
        cu(&self.text, i)
    }

    fn run(mut self) -> TokenStream {
        if self.first_graph {
            while self.p < self.len && is_space(self.ch(self.p)) {
                self.p += 1;
            }
        }
        while self.p < self.n {
            let before = self.p;
            let c = self.ch(self.p);
            if !self.step(c) || self.p == before {
                self.no_match();
            }
        }
        if let Some(k) = eof_value_kind(self.state) {
            self.emit(k, self.len, self.len);
        }
        if self.state == S::Initial {
            self.emit(t::EOF, self.len, self.len);
        }
        self.trivia(self.src_len + 1);
        let len = self.src_len;
        self.w.finish(len)
    }

    fn no_match(&mut self) {
        let e = code_point_end(&self.text, self.p).min(self.n);
        self.emit(kind::ERROR, self.p, e);
        self.stack.clear();
        self.state = S::Initial;
    }

    // --- offsets and output -----------------------------------------------------------------

    fn source(&mut self, i: usize) -> usize {
        if i >= self.len {
            return self.src_len;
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
            if h.kind != HoleKind::Drop {
                let k = if h.kind == HoleKind::Comment {
                    kind::COMMENT
                } else {
                    kind::DIRECTIVE
                };
                self.w.push(k, h.start, h.end);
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
        self.p = e;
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

    // --- character tests and scans ----------------------------------------------------------

    fn is_quote(&mut self, i: usize) -> bool {
        if self.ch(i) != DQUOTE {
            return false;
        }
        let at = self.source(i);
        self.view
            .mask
            .as_ref()
            .is_none_or(|m| m.get(at).is_none_or(|b| b & QUOTE == 0))
    }

    fn find(&self, ch: u8, start: usize) -> usize {
        index_of_unit(&self.text, ch.into(), start).unwrap_or(self.n)
    }

    fn next_quote(&mut self, from: usize) -> usize {
        let mut e = self.find(b'"', from);
        while e < self.n && !self.is_quote(e) {
            e = self.find(b'"', e + 1);
        }
        e
    }

    fn blank_run_end(&self, q: usize) -> usize {
        let mut j = q;
        while j + 1 < self.n && is_space(self.ch(j + 1)) {
            j += 1;
        }
        j
    }

    fn spaces(&self, mut q: usize) -> usize {
        while is_space(self.ch(q)) {
            q += 1;
        }
        q
    }

    fn lit(&self, q: usize, s: &str) -> bool {
        starts_with(&self.text, q, s)
    }

    /// `word\s*:\s*` (or `\{`) at `q`.
    fn word_sep_at(&self, q: usize, word: &str, sep: u32) -> Option<usize> {
        if !self.lit(q, word) {
            return None;
        }
        let j = self.spaces(q + word.len());
        (self.ch(j) == sep).then(|| self.spaces(j + 1))
    }

    /// `word\s+` at `q`.
    fn word_spaces_at(&self, q: usize, word: &str) -> Option<usize> {
        if !self.lit(q, word) || !is_space(self.ch(q + word.len())) {
            return None;
        }
        Some(self.spaces(q + word.len()))
    }

    /// `\s*(?:LR|RL|TB|BT|TD|BR)\b`.
    fn dir_at(&self, q: usize) -> Option<usize> {
        let j = self.spaces(q);
        let ok = ["LR", "RL", "TB", "BT", "TD", "BR"]
            .iter()
            .any(|d| self.lit(j, d));
        (ok && !is_word(self.ch(j + 2))).then_some(j + 2)
    }

    /// `\s*[<>^]`.
    fn dir_sym_at(&self, q: usize) -> Option<usize> {
        let j = self.spaces(q);
        matches!(self.ch(j), LT | GT | CARET).then_some(j + 1)
    }

    /// `\s*v\b`.
    fn dir_v_at(&self, q: usize) -> Option<usize> {
        let j = self.spaces(q);
        (self.ch(j) == c(b'v') && !is_word(self.ch(j + 1))).then_some(j + 1)
    }

    /// `.*direction\s+XX[^\n\r]*` at `q`.
    fn direction_at(&self, q: usize, dir: &str) -> Option<usize> {
        let mut le = q;
        while le < self.n && !is_line_end(self.ch(le)) {
            le += 1;
        }
        // Greedy `.*`: the last start that matches wins.
        let mut j = le;
        loop {
            if self.lit(j, "direction") {
                let k = j + 9;
                if is_space(self.ch(k)) {
                    let m = self.spaces(k);
                    if self.lit(m, dir) {
                        let mut e = m + 2;
                        while e < self.n && !is_nl(self.ch(e)) {
                            e += 1;
                        }
                        return Some(e);
                    }
                }
            }
            if j == q {
                return None;
            }
            j -= 1;
        }
    }

    /// `\s*[xo<]?` then the rest of a link pattern.
    fn link_at(&self, q: usize, re: LinkRe) -> Option<usize> {
        let mut j = self.spaces(q);
        if matches!(self.ch(j), LOWER_X | LOWER_O | LT) {
            j += 1;
        }
        let end = match re {
            LinkRe::Link | LinkRe::Thick => {
                let a = if re == LinkRe::Link { DASH } else { EQUALS };
                let mut k = j;
                while self.ch(k) == a {
                    k += 1;
                }
                let run = k - j;
                if run >= 2 && matches!(self.ch(k), LOWER_X | LOWER_O | GT) {
                    k + 1
                } else if run >= 3 {
                    k
                } else {
                    return None;
                }
            }
            LinkRe::Dotted => {
                let mut k = j;
                if self.ch(k) == DASH {
                    k += 1;
                }
                let dots = k;
                while self.ch(k) == DOT {
                    k += 1;
                }
                if k == dots || self.ch(k) != DASH {
                    return None;
                }
                k += 1;
                if matches!(self.ch(k), LOWER_X | LOWER_O | GT) {
                    k += 1;
                }
                k
            }
        };
        Some(self.spaces(end))
    }

    /// `\s*[xo<]?` then `--`, `==` or `-.`, then blanks.
    fn start_link_at(&self, q: usize, a: u32, b: u32) -> Option<usize> {
        let mut j = self.spaces(q);
        if matches!(self.ch(j), LOWER_X | LOWER_O | LT) {
            j += 1;
        }
        (self.ch(j) == a && self.ch(j + 1) == b).then(|| self.spaces(j + 2))
    }

    /// `\s*~~~+\s*`.
    fn invis_at(&self, q: usize) -> Option<usize> {
        let j = self.spaces(q);
        let mut k = j;
        while self.ch(k) == TILDE {
            k += 1;
        }
        (k - j >= 3).then(|| self.spaces(k))
    }

    /// `[^\S\n\r]+`.
    fn space_at(&self, q: usize) -> Option<usize> {
        let mut j = q;
        while is_space(self.ch(j)) && !is_nl(self.ch(j)) {
            j += 1;
        }
        (j > q).then_some(j)
    }

    fn no_dir_end(&self, q: usize) -> Option<usize> {
        let mut last = None;
        let mut j = q;
        while j < self.n && is_space(self.ch(j)) {
            let ch = self.ch(j);
            if ch == LF || (ch == CR && self.ch(j + 1) != LF) {
                last = Some(j);
            }
            j += 1;
        }
        last.map(|l| l + 1)
    }

    fn newline_end(&self, q: usize) -> Option<usize> {
        let mut j = q;
        while j < self.n && is_nl(self.ch(j)) {
            j += 1;
        }
        (j > q).then_some(j)
    }

    /// `#\w+;`.
    fn entity_at(&self, q: usize) -> bool {
        if self.ch(q) != HASH {
            return false;
        }
        let mut j = q + 1;
        while is_word(self.ch(j)) {
            j += 1;
        }
        j > q + 1 && self.ch(j) == c(b';')
    }

    /// Whether the text at the cursor is a bare `swimlane` followed by a blank, `;`, `<`, `>`,
    /// `^` or the end.
    fn bare_swimlane_header(&self) -> bool {
        if !self.lit(self.p, "swimlane") {
            return false;
        }
        let after = self.p + "swimlane".len();
        after >= self.n
            || is_space(self.ch(after))
            || matches!(self.ch(after), LT | GT | CARET)
            || self.ch(after) == c(b';')
    }

    fn kw(&self, word: &str) -> bool {
        self.lit(self.p, word) && !is_word(self.ch(self.p + word.len()))
    }

    fn skip_ws(&mut self, q: usize) -> usize {
        if let Some(from) = self.ws_from
            && q >= from
            && q <= self.ws_to
        {
            return self.ws_to;
        }
        let mut j = q;
        if is_space(self.ch(q)) {
            while j < self.n && is_space(self.ch(j)) {
                j += 1;
            }
            self.ws_from = Some(q);
            self.ws_to = j;
        }
        j
    }

    fn link_char(&mut self, q: usize) -> u32 {
        let j = self.skip_ws(q);
        let d = self.ch(j);
        if matches!(d, LOWER_X | LOWER_O | LT) {
            self.ch(j + 1)
        } else {
            d
        }
    }

    fn invis_ahead(&mut self, q: usize) -> bool {
        let j = self.skip_ws(q);
        self.ch(j) == TILDE
    }

    // --- rules shared by several states -----------------------------------------------------

    fn quote(&mut self) {
        if self.ch(self.p + 1) == BACKTICK {
            self.push(S::MdString);
            self.p += 2;
        } else {
            self.push(S::String);
            self.p += 1;
        }
    }

    fn invis_link(&mut self) -> bool {
        if !self.invis_ahead(self.p) {
            return false;
        }
        match self.invis_at(self.p) {
            Some(e) => {
                self.emit(t::LINK, self.p, e);
                true
            }
            None => false,
        }
    }

    fn opener(&mut self, ch: u32) -> bool {
        let d = self.ch(self.p + 1);
        match ch {
            LPAREN => {
                if d == DASH {
                    return self.open(S::EllipseText, t::ELLIPSE_START, 2);
                }
                if d == LBRACKET {
                    return self.open(S::Text, t::STADIUM_START, 2);
                }
                if d == LPAREN && self.ch(self.p + 2) == LPAREN {
                    return self.open(S::Text, t::DOUBLE_CIRCLE_START, 3);
                }
                self.open(S::Text, t::PS, 1)
            }
            LBRACKET => {
                if d == LBRACKET {
                    return self.open(S::Text, t::SUBROUTINE_START, 2);
                }
                if d == LPAREN {
                    return self.open(S::Text, t::CYLINDER_START, 2);
                }
                if d == SLASH {
                    return self.open(S::TrapText, t::TRAP_START, 2);
                }
                if d == BACKSLASH {
                    return self.open(S::TrapText, t::INV_TRAP_START, 2);
                }
                self.open(S::Text, t::SQS, 1)
            }
            PIPE => self.open(S::Text, t::PIPE, 1),
            LBRACE => self.open(S::Text, t::DIAMOND_START, 1),
            _ => false,
        }
    }

    fn open(&mut self, state: S, k: u16, length: usize) -> bool {
        self.push(state);
        self.token(k, length)
    }

    fn graph_word(&mut self, length: usize) -> bool {
        if self.first_graph {
            self.first_graph = false;
            self.push(S::Dir);
        }
        self.emit(t::GRAPH, self.p, self.p + length);
        true
    }

    fn node_string(&mut self) -> bool {
        let p = self.p;
        let mut q = p;
        while q < self.n {
            let ch = self.ch(q);
            if ch == HASH && self.entity_at(q) {
                break;
            }
            if self.chars.has(ch, NODE) {
                q += 1;
            } else if ch == DASH && q + 1 < self.n {
                let d = self.ch(q + 1);
                if d == GT || d == DASH || d == DOT {
                    break;
                }
                q += 1;
            } else {
                break;
            }
        }
        if q == p {
            return false;
        }
        self.emit(t::NODE_STRING, p, q);
        true
    }

    fn link(&mut self, ch: u32) -> bool {
        let p = self.p;
        let d = self.link_char(p);
        if d == DASH {
            if let Some(e) = self.link_at(p, LinkRe::Link) {
                return self.link_token(p, e);
            }
            if let Some(e) = self.start_link_at(p, DASH, DASH) {
                return self.start_link(S::EdgeText, p, e);
            }
            if let Some(e) = self.link_at(p, LinkRe::Dotted) {
                return self.link_token(p, e);
            }
            if let Some(e) = self.start_link_at(p, DASH, DOT) {
                return self.start_link(S::DottedEdgeText, p, e);
            }
        } else if d == EQUALS {
            if let Some(e) = self.link_at(p, LinkRe::Thick) {
                return self.link_token(p, e);
            }
            if let Some(e) = self.start_link_at(p, EQUALS, EQUALS) {
                return self.start_link(S::ThickEdgeText, p, e);
            }
        } else if d == DOT
            && let Some(e) = self.link_at(p, LinkRe::Dotted)
        {
            return self.link_token(p, e);
        }
        ch != DASH && ch != EQUALS && ch != DOT && self.invis_link()
    }

    fn link_token(&mut self, s: usize, e: usize) -> bool {
        self.emit(t::LINK, s, e);
        true
    }

    fn start_link(&mut self, state: S, s: usize, e: usize) -> bool {
        self.push(state);
        self.emit(t::START_LINK, s, e);
        true
    }

    fn is_run_break(&mut self, ch: u32, q: usize) -> bool {
        (ch == DQUOTE && self.is_quote(q)) || is_space(ch)
    }

    // --- states -----------------------------------------------------------------------------

    fn step(&mut self, ch: u32) -> bool {
        match self.state {
            S::Initial => self.initial(ch),
            S::String => self.string(ch),
            S::MdString => self.md_string(ch),
            S::AccTitle | S::AccDescr => self.acc_value(),
            S::AccDescrMultiline => self.acc_descr_multiline(ch),
            S::Dir => self.dir(ch),
            S::Text => self.text_state(ch),
            S::EllipseText => self.ellipse_text(ch),
            S::TrapText => self.trap_text(ch),
            S::EdgeText => self.edge_text(ch, LinkRe::Link, DASH, None),
            S::ThickEdgeText => self.edge_text(ch, LinkRe::Thick, EQUALS, None),
            S::DottedEdgeText => self.edge_text(ch, LinkRe::Dotted, DOT, Some(DASH)),
            S::Click => self.click(ch),
            S::CallbackName => self.callback_name(ch),
            S::CallbackArgs => self.callback_args(ch),
            S::ShapeData => self.shape_data(ch),
            S::ShapeDataStr => self.shape_data_str(ch),
        }
    }

    fn initial(&mut self, ch: u32) -> bool {
        // Bare `swimlane` is the header only once (before a direction state); after, node text
        // (`/^swimlane(?=[\s;<>^]|$)/` while the header is still due, D946).
        if self.first_graph && self.bare_swimlane_header() {
            return self.graph_word(8);
        }
        self.keyword(ch)
            || self.direction()
            || self.link_id(ch)
            || self.punctuation(ch)
            || self.blanks(ch)
            || self.word(ch)
    }

    fn keyword(&mut self, ch: u32) -> bool {
        let p = self.p;
        match ch {
            x if x == c(b'a') => {
                if self.lit(p, "acc") {
                    if let Some(e) = self.word_sep_at(p, "accTitle", c(b':')) {
                        self.push(S::AccTitle);
                        self.emit(t::ACC_TITLE, p, e);
                        return true;
                    }
                    if let Some(e) = self.word_sep_at(p, "accDescr", c(b':')) {
                        self.push(S::AccDescr);
                        self.emit(t::ACC_DESCR, p, e);
                        return true;
                    }
                    if let Some(e) = self.word_sep_at(p, "accDescr", LBRACE) {
                        self.push(S::AccDescrMultiline);
                        self.p = e;
                        return true;
                    }
                }
                false
            }
            AT => {
                if self.ch(p + 1) != LBRACE {
                    return false;
                }
                self.push(S::ShapeData);
                self.emit(t::SHAPE_DATA, p, p + 2);
                true
            }
            x if x == c(b'c') => {
                if let Some(e) = self.word_spaces_at(p, "call") {
                    self.push(S::CallbackName);
                    self.p = e;
                    return true;
                }
                if self.kw("classDef") {
                    return self.token(t::CLASS_DEF, 8);
                }
                if self.kw("class") {
                    return self.token(t::CLASS, 5);
                }
                if let Some(e) = self.word_spaces_at(p, "click") {
                    self.push(S::Click);
                    self.emit(t::CLICK_KEYWORD, p, p + 5);
                    self.p = e;
                    return true;
                }
                false
            }
            DQUOTE => {
                if !self.is_quote(p) {
                    return false;
                }
                self.quote();
                true
            }
            x if x == c(b's') => {
                if self.kw("style") {
                    return self.token(t::STYLE, 5);
                }
                if self.kw("swimlane-beta") {
                    return self.graph_word(13);
                }
                if self.kw("subgraph") {
                    return self.token(t::SUBGRAPH, 8);
                }
                false
            }
            x if x == c(b'd') => self.kw("default") && self.token(t::DEFAULT, 7),
            x if x == c(b'l') => self.kw("linkStyle") && self.token(t::LINK_STYLE, 9),
            x if x == c(b'i') => self.kw("interpolate") && self.token(t::INTERPOLATE, 11),
            x if x == c(b'h') => {
                if !self.lit(p, "href") || !is_space(self.ch(p + 4)) {
                    return false;
                }
                let e = if self.ch(p + 4) == CR && self.ch(p + 5) == LF {
                    6
                } else {
                    5
                };
                self.emit(t::HREF, p, p + e);
                true
            }
            x if x == c(b'f') => {
                if self.kw("flowchart-elk") {
                    return self.graph_word(13);
                }
                self.kw("flowchart") && self.graph_word(9)
            }
            x if x == c(b'g') => self.kw("graph") && self.graph_word(5),
            x if x == c(b'e') => {
                if !self.kw("end") {
                    return false;
                }
                let e = self.spaces(p + 3);
                self.emit(t::END, p, e.max(p + 3));
                true
            }
            x if x == c(b'_') => {
                for target in LINK_TARGETS {
                    if self.kw(target) {
                        return self.token(t::LINK_TARGET, target.len());
                    }
                }
                false
            }
            _ => false,
        }
    }

    fn token(&mut self, k: u16, length: usize) -> bool {
        self.emit(k, self.p, self.p + length);
        true
    }

    fn direction(&mut self) -> bool {
        let p = self.p;
        let Some(mut next) = self.dir_next else {
            return false;
        };
        if p < self.dir_failed {
            return false;
        }
        if next < p {
            self.dir_next = index_of(&self.text, "direction", p);
            match self.dir_next {
                Some(x) => next = x,
                None => return false,
            }
        }
        if self.line_end_at.is_none_or(|l| l < p) {
            let mut l = p;
            while l < self.n && !is_line_end(self.ch(l)) {
                l += 1;
            }
            self.line_end_at = Some(l);
        }
        let line_end = self.line_end_at.unwrap_or(p);
        if next >= line_end {
            return false;
        }
        let dirs = [
            (t::DIRECTION_TB, "TB"),
            (t::DIRECTION_BT, "BT"),
            (t::DIRECTION_RL, "RL"),
            (t::DIRECTION_LR, "LR"),
            (t::DIRECTION_TD, "TD"),
        ];
        for (k, d) in dirs {
            if let Some(e) = self.direction_at(p, d) {
                self.emit(k, p, e);
                return true;
            }
        }
        self.dir_failed = line_end;
        false
    }

    fn link_id(&mut self, ch: u32) -> bool {
        let p = self.p;
        if self.at_next.is_none() || self.is_run_break(ch, p) {
            return false;
        }
        if p >= self.run_end {
            if self.at_next.is_some_and(|a| a < p) {
                self.at_next = index_of_unit(&self.text, b'@'.into(), p);
            }
            let mut q = p;
            while q < self.n {
                let cq = self.ch(q);
                if self.is_run_break(cq, q) {
                    break;
                }
                q += 1;
            }
            self.run_end = q;
            self.run_at = None;
            if let Some(at) = self.at_next
                && at < q
            {
                let mut k = q.min(self.n - 1);
                while k > at {
                    k -= 1;
                    if self.ch(k) != AT {
                        continue;
                    }
                    let after = self.ch(k + 1);
                    if after != LBRACE && !(after == DQUOTE && self.is_quote(k + 1)) {
                        self.run_at = Some(k);
                        break;
                    }
                }
            }
        }
        match self.run_at {
            Some(r) if r > p => {
                self.emit(t::LINK_ID, p, r + 1);
                true
            }
            _ => false,
        }
    }

    fn punctuation(&mut self, ch: u32) -> bool {
        let p = self.p;
        if is_digit(ch) {
            let mut e = p + 1;
            while is_digit(self.ch(e)) {
                e += 1;
            }
            self.emit(t::NUM, p, e);
            return true;
        }
        match ch {
            HASH => {
                if self.entity_at(p) {
                    return false;
                }
                self.token(t::BRKT, 1)
            }
            x if x == c(b':') => {
                if self.ch(p + 1) == c(b':') && self.ch(p + 2) == c(b':') {
                    return self.token(t::STYLE_SEPARATOR, 3);
                }
                self.token(t::COLON, 1)
            }
            x if x == c(b'&') => self.token(t::AMP, 1),
            x if x == c(b';') => self.token(t::SEMI, 1),
            x if x == c(b',') => self.token(t::COMMA, 1),
            x if x == c(b'*') => self.token(t::MULT, 1),
            LOWER_X | LOWER_O => self.link(ch) || self.node_string(),
            LT => self.link(ch) || self.token(t::TAG_START, 1),
            DASH => self.link(ch) || self.node_string() || self.token(t::MINUS, 1),
            EQUALS => self.link(ch),
            DOT => self.link(ch) || self.node_string(),
            TILDE => self.invis_link(),
            LBRACKET => {
                if self.ch(p + 1) == PIPE {
                    return self.token(t::VERTEX_WITH_PROPS_START, 2);
                }
                self.opener(ch)
            }
            LPAREN | PIPE | LBRACE => self.opener(ch),
            GT => {
                self.push(S::Text);
                self.token(t::TAG_END, 1)
            }
            CARET => self.token(t::UP, 1),
            BACKSLASH => {
                if self.ch(p + 1) == PIPE {
                    return self.token(t::SEP, 2);
                }
                self.node_string()
            }
            x if x == c(b'v') => {
                if !is_word(self.ch(p + 1)) {
                    return self.token(t::DOWN, 1);
                }
                self.node_string()
            }
            _ => false,
        }
    }

    fn blanks(&mut self, mut ch: u32) -> bool {
        if !is_space(ch) {
            return false;
        }
        if self.p > self.from && self.ch(self.p - 1) == RBRACE {
            let mut nl = None;
            let mut j = self.p;
            while j < self.n && is_space(self.ch(j)) {
                if is_nl(self.ch(j)) {
                    nl = Some(j);
                }
                j += 1;
            }
            if let Some(mut nl) = nl
                && nl > self.p
            {
                if self.ch(nl) == LF && self.ch(nl - 1) == CR {
                    nl -= 1;
                }
                self.p = nl;
                self.ws_from = None;
                ch = self.ch(nl);
            }
        }
        if self.link(ch) {
            return true;
        }
        if let Some(e) = self.newline_end(self.p) {
            self.emit(kind::NEWLINE, self.p, e);
            return true;
        }
        if let Some(e) = self.space_at(self.p) {
            self.emit(t::SPACE, self.p, e);
            return true;
        }
        false
    }

    fn word(&mut self, ch: u32) -> bool {
        if ch <= 127 {
            return self.node_string();
        }
        if !is_unicode_letter(ch) {
            return false;
        }
        self.token(t::UNICODE_TEXT, 1)
    }

    fn string(&mut self, ch: u32) -> bool {
        if ch == DQUOTE && self.is_quote(self.p) {
            if self.ch(self.p + 1) == BACKTICK {
                self.push(S::MdString);
                self.p += 2;
            } else {
                self.pop();
                self.p += 1;
            }
        } else {
            let e = self.next_quote(self.p);
            self.emit(t::STR, self.p, e);
        }
        true
    }

    fn md_string(&mut self, ch: u32) -> bool {
        if ch == BACKTICK {
            if !self.is_quote(self.p + 1) {
                return false;
            }
            self.pop();
            self.p += 2;
            return true;
        }
        if ch == DQUOTE && self.is_quote(self.p) {
            self.quote();
            return true;
        }
        let mut q = self.p + 1;
        while q < self.n {
            let cq = self.ch(q);
            if cq == BACKTICK || (cq == DQUOTE && self.is_quote(q)) {
                break;
            }
            q += 1;
        }
        self.emit(t::MD_STR, self.p, q);
        true
    }

    fn acc_value(&mut self) -> bool {
        let mut e = self.p;
        while e < self.n && !is_nl(self.ch(e)) {
            e += 1;
        }
        let k = if self.state == S::AccTitle {
            t::ACC_TITLE_VALUE
        } else {
            t::ACC_DESCR_VALUE
        };
        self.pop();
        self.emit(k, self.p, e);
        true
    }

    fn acc_descr_multiline(&mut self, ch: u32) -> bool {
        if ch == RBRACE {
            self.pop();
            self.p += 1;
        } else {
            let e = self.find(b'}', self.p);
            self.emit(t::ACC_DESCR_MULTILINE_VALUE, self.p, e);
        }
        true
    }

    fn dir(&mut self, ch: u32) -> bool {
        let p = self.p;
        if ch == DQUOTE && self.is_quote(p) {
            self.quote();
        } else if let Some(e) = self.no_dir_end(p) {
            self.pop();
            self.emit(t::NO_DIR, p, e);
        } else if let Some(e) = self
            .dir_at(p)
            .or_else(|| self.dir_sym_at(p))
            .or_else(|| self.dir_v_at(p))
        {
            self.pop();
            self.emit(t::DIR, p, e);
        } else {
            return self.invis_link() || self.opener(ch);
        }
        true
    }

    fn text_state(&mut self, ch: u32) -> bool {
        let p = self.p;
        let d = self.ch(p + 1);
        match ch {
            LPAREN | LBRACKET | LBRACE => return self.opener(ch),
            RBRACKET => {
                self.pop();
                if d == RPAREN {
                    return self.token(t::STADIUM_END, 2);
                }
                if d == RBRACKET {
                    return self.token(t::SUBROUTINE_END, 2);
                }
                return self.token(t::SQE, 1);
            }
            RPAREN => {
                self.pop();
                if d == RBRACKET {
                    return self.token(t::CYLINDER_END, 2);
                }
                if d == RPAREN && self.ch(p + 2) == RPAREN {
                    return self.token(t::DOUBLE_CIRCLE_END, 3);
                }
                return self.token(t::PE, 1);
            }
            PIPE => {
                self.pop();
                return self.token(t::PIPE, 1);
            }
            RBRACE => {
                self.pop();
                return self.token(t::DIAMOND_STOP, 1);
            }
            _ => {}
        }
        if ch == DQUOTE && self.is_quote(p) {
            self.quote();
            return true;
        }
        if (ch == TILDE || is_space(ch)) && self.invis_link() {
            return true;
        }
        let mut q = p + 1;
        while q < self.n {
            let cq = self.ch(q);
            if self.chars.has(cq, TEXT_STOP) || (cq == DQUOTE && self.is_quote(q)) {
                break;
            }
            q += 1;
        }
        self.emit(t::TEXT, p, q);
        true
    }

    fn ellipse_text(&mut self, ch: u32) -> bool {
        let p = self.p;
        let d = self.ch(p + 1);
        if ch == DQUOTE && self.is_quote(p) {
            self.quote();
            return true;
        }
        if (ch == TILDE || is_space(ch)) && self.invis_link() {
            return true;
        }
        if (ch == DASH || ch == SLASH || ch == RPAREN) && d == RPAREN {
            self.pop();
            return self.token(t::ELLIPSE_END, 2);
        }
        if ch == LPAREN || ch == LBRACKET || ch == LBRACE {
            return self.opener(ch);
        }
        if ch == RPAREN || ch == RBRACKET || ch == RBRACE {
            return false;
        }
        let mut q = p + 1;
        while q < self.n {
            let cq = self.ch(q);
            if self.chars.has(cq, ELLIPSE_STOP) || (cq == DQUOTE && self.is_quote(q)) {
                break;
            }
            if (cq == DASH || cq == SLASH) && self.ch(q + 1) == RPAREN {
                break;
            }
            if (cq == TILDE || is_space(cq)) && self.invis_ahead(q) && self.invis_at(q).is_some() {
                break;
            }
            if is_space(cq) {
                q = self.blank_run_end(q);
            }
            q += 1;
        }
        self.emit(t::TEXT, p, q);
        true
    }

    fn trap_text(&mut self, ch: u32) -> bool {
        let p = self.p;
        let d = self.ch(p + 1);
        if ch == DQUOTE && self.is_quote(p) {
            self.quote();
            return true;
        }
        if (ch == TILDE || is_space(ch)) && self.invis_link() {
            return true;
        }
        let end = d == RBRACKET;
        match ch {
            LPAREN => {
                if !end {
                    return self.opener(ch);
                }
                self.pop();
                return self.token(t::TRAP_END, 2);
            }
            LBRACKET | LBRACE => return self.opener(ch),
            BACKSLASH => {
                if !end {
                    return self.token(t::TEXT, 1);
                }
                self.pop();
                return self.token(t::TRAP_END, 2);
            }
            SLASH => {
                if !end {
                    return self.token(t::TEXT, 1);
                }
                self.pop();
                return self.token(t::INV_TRAP_END, 2);
            }
            RBRACKET | RPAREN => {
                if !end {
                    return false;
                }
                self.pop();
                return self.token(t::TRAP_END, 2);
            }
            RBRACE => return false,
            _ => {}
        }
        if (ch == QUESTION || ch == EQUALS) && end {
            self.pop();
            return self.token(t::TRAP_END, 2);
        }
        let mut q = p + 1;
        while q < self.n && !self.chars.has(self.ch(q), TRAP_STOP) {
            q += 1;
        }
        self.emit(t::TEXT, p, q);
        true
    }

    fn edge_text(&mut self, ch: u32, re: LinkRe, a: u32, b: Option<u32>) -> bool {
        let p = self.p;
        if ch == DQUOTE && self.is_quote(p) {
            self.quote();
            return true;
        }
        let is_b = |x: u32| b == Some(x);
        let d = self.link_char(p);
        if (d == a || is_b(d))
            && let Some(e) = self.link_at(p, re)
        {
            self.pop();
            return self.link_token(p, e);
        }
        if ch == a && (a != DASH || self.ch(p + 1) == DASH) {
            return false;
        }
        let mut q = p + 1;
        while q < self.n {
            let cq = self.ch(q);
            if cq == DQUOTE && self.is_quote(q) {
                break;
            }
            if cq == a {
                if a != DASH || self.ch(q + 1) == DASH {
                    break;
                }
            } else if cq == LOWER_X || cq == LOWER_O || cq == LT || is_b(cq) || is_space(cq) {
                let dd = self.link_char(q);
                if (dd == a || is_b(dd)) && self.link_at(q, re).is_some() {
                    break;
                }
                if is_space(cq) {
                    q = self.blank_run_end(q);
                }
            }
            q += 1;
        }
        self.emit(t::EDGE_TEXT, p, q);
        true
    }

    fn click(&mut self, ch: u32) -> bool {
        if ch == DQUOTE && self.is_quote(self.p) {
            self.quote();
        } else if is_space(ch) {
            self.pop();
            self.p += if ch == CR && self.ch(self.p + 1) == LF {
                2
            } else {
                1
            };
        } else {
            let mut q = self.p + 1;
            while q < self.n && !is_space(self.ch(q)) {
                q += 1;
            }
            self.emit(t::CLICK, self.p, q);
        }
        true
    }

    /// `\(\s*\)` at `q`.
    fn empty_call_at(&self, q: usize) -> Option<usize> {
        if self.ch(q) != LPAREN {
            return None;
        }
        let j = self.spaces(q + 1);
        (self.ch(j) == RPAREN).then_some(j + 1)
    }

    fn callback_name(&mut self, ch: u32) -> bool {
        if ch == LPAREN {
            let e = self.empty_call_at(self.p);
            self.pop();
            match e {
                Some(e) => self.p = e,
                None => {
                    self.push(S::CallbackArgs);
                    self.p += 1;
                }
            }
        } else {
            let e = self.find(b'(', self.p);
            self.emit(t::CALLBACK_NAME, self.p, e);
        }
        true
    }

    fn callback_args(&mut self, ch: u32) -> bool {
        if ch == RPAREN {
            self.pop();
            self.p += 1;
        } else {
            let e = self.find(b')', self.p);
            self.emit(t::CALLBACK_ARGS, self.p, e);
        }
        true
    }

    fn shape_data(&mut self, ch: u32) -> bool {
        if ch == DQUOTE && self.is_quote(self.p) {
            self.push(S::ShapeDataStr);
            return self.token(t::SHAPE_DATA, 1);
        }
        if ch == RBRACE {
            self.pop();
            return self.token(t::SHAPE_DATA_END, 1);
        }
        if ch == CARET {
            return false;
        }
        let mut q = self.p + 1;
        while q < self.n {
            let cq = self.ch(q);
            if self.chars.has(cq, SHAPE_DATA_STOP) || (cq == DQUOTE && self.is_quote(q)) {
                break;
            }
            q += 1;
        }
        self.emit(t::SHAPE_DATA, self.p, q);
        true
    }

    fn shape_data_str(&mut self, ch: u32) -> bool {
        if ch == DQUOTE && self.is_quote(self.p) {
            self.pop();
            return self.token(t::SHAPE_DATA, 1);
        }
        let e = self.next_quote(self.p);
        self.emit(t::SHAPE_DATA, self.p, e);
        true
    }
}
