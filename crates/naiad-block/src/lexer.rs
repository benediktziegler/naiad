// Ported from @mermaid-js/diagram-block 13.0.0-alpha.1, `src/parser/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Block lexer: a state machine mirroring the start conditions and rule order of v12's
//! `block.jison`, on the kanban lexer's source mapping. It lexes the text v12 lexed (comments
//! and directives cut out, line breaks as LF, each `"` v12 turned into `'` as `'`) and maps each
//! token back to its range in the source. Offsets are UTF-16.
//!
//! jison facts it reproduces: the first rule in order wins; the lexer is case-sensitive; a rule
//! whose pattern ends in a word character gets `\b`; `[\s]+` comes before every rule but the
//! header ones; the id rule comes before the edge rules. At the end of the text INITIAL's
//! `<<EOF>>` gives `EOF`, and a `[^"]*`, `[^\n]*` or `[^}]*` state gives one empty token.
//! Where no rule matches, a one-code-point error token, and lexing goes on in the same state.
//! The blank, dot and `\w` runs at a position are cached, so every scan is linear.

use naiad_core::parser_kit::{
    HoleKind, QUOTE, SourceOffsets, SourceView, TokenStream, TokenWriter, code_point_end, cu,
    first_hole, is_digit, is_space, is_word, kind, local_offset,
};

use crate::tokens as t;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum S {
    Initial,
    String,
    MdString,
    Node,
    BlockArrow,
    ArrowDir,
    LLabel,
    ClassDef,
    ClassDefId,
    Class,
    ClassStyle,
    StyleStmnt,
    StyleDefinition,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
}

const LF: u32 = 10;
const CR: u16 = 13;
const DQUOTE: u32 = b'"' as u32;
const BACKTICK: u32 = b'`' as u32;
const COLON: u32 = b':' as u32;
const COMMA: u32 = b',' as u32;
const DASH: u32 = b'-' as u32;
const DOT: u32 = b'.' as u32;
const EQUALS: u32 = b'=' as u32;
const GT: u32 = b'>' as u32;
const LT: u32 = b'<' as u32;
const LPAREN: u32 = b'(' as u32;
const RPAREN: u32 = b')' as u32;
const LBRACKET: u32 = b'[' as u32;
const RBRACKET: u32 = b']' as u32;
const LBRACE: u32 = b'{' as u32;
const RBRACE: u32 = b'}' as u32;
const PIPE: u32 = b'|' as u32;
const SLASH: u32 = b'/' as u32;
const BACKSLASH: u32 = b'\\' as u32;
const LOWER_O: u32 = b'o' as u32;
const LOWER_X: u32 = b'x' as u32;

/// The arrow directions, in rule order.
const DIRECTIONS: [&str; 6] = ["right", "left", "x", "y", "up", "down"];

/// The token a `[^\n]*` (or `[^}]*`) state ends in, and whether it stops at a `}`.
fn rest_of(state: S) -> Option<(u16, bool)> {
    Some(match state {
        S::ClassDefId => (t::CLASS_DEF_STYLE_OPTS, false),
        S::ClassStyle => (t::STYLE_CLASS, false),
        S::StyleDefinition => (t::STYLE_DEFINITION_DATA, false),
        S::AccTitle => (t::ACC_TITLE_VALUE, false),
        S::AccDescr => (t::ACC_DESCR_VALUE, false),
        S::AccDescrMultiline => (t::ACC_DESCR_MULTILINE_VALUE, true),
        _ => return None,
    })
}

/// The text of a token of `kind` whose cooked source text is `text`, as jison's action left it.
pub fn rewrite(k: u16, text: String) -> String {
    match k {
        t::COLUMNS => {
            let rest = text.strip_prefix("columns").unwrap_or(&text);
            let value = rest.trim_start_matches(|c: char| is_space(c as u32));
            if value == "auto" {
                "-1".into()
            } else {
                value.to_owned()
            }
        }
        t::SPACE_BLOCK => {
            if text == "space" {
                "1".into()
            } else {
                text.get("space:".len()..).unwrap_or("").to_owned()
            }
        }
        t::SIZE => text.get(1..).unwrap_or("").to_owned(),
        t::DIR => match text.strip_prefix(',') {
            Some(rest) => rest
                .trim_start_matches(|c: char| is_space(c as u32))
                .to_owned(),
            None => text,
        },
        t::BLOCK_ARROW_END => "]>".into(),
        _ => text,
    }
}

/// Lexes the block body `src[from…]`; `view` is its source view.
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> TokenStream {
    let mut lexer = BlockLexer::new(src, from, view);
    lexer.go();
    let len = lexer.src.len();
    lexer.w.finish(len)
}

/// The last run of one class looked up: `[from, to)` is all of it, and it ends at `to`.
#[derive(Clone, Copy)]
struct Run {
    from: usize,
    to: usize,
}

impl Run {
    const NONE: Run = Run {
        from: usize::MAX,
        to: 0,
    };

    fn get(self, q: usize) -> Option<usize> {
        (q >= self.from && q <= self.to).then_some(self.to)
    }
}

struct BlockLexer<'a> {
    src: &'a [u16],
    /// The text v12 lexed, plus the line break v12 appended.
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
    stack: Vec<S>,
    state: S,
    p: usize,
    spaces: Run,
    dots: Run,
    words: Run,
}

impl<'a> BlockLexer<'a> {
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
            stack: Vec::new(),
            state: S::Initial,
            p: start,
            spaces: Run::NONE,
            dots: Run::NONE,
            words: Run::NONE,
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

    /// `text` with each `"` that v12's `cleanupText` turned into `'` as `'`.
    fn placeholders(&mut self, mut text: Vec<u16>) -> Vec<u16> {
        if self.view.mask.is_none() {
            return text;
        }
        for (q, c) in text.iter_mut().enumerate() {
            if *c != b'"' as u16 {
                continue;
            }
            let s = self.source(q);
            let quote = self
                .view
                .mask
                .as_ref()
                .and_then(|m| m.get(s))
                .is_some_and(|&b| b & QUOTE != 0);
            if quote {
                *c = b'\'' as u16;
            }
        }
        text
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

    #[inline]
    fn ch(&self, i: usize) -> u32 {
        cu(&self.text, i)
    }

    fn go(&mut self) {
        while self.p < self.n {
            let c = self.ch(self.p);
            self.step(c);
        }
        // The rules jison tries once more on the empty input at the end of the text.
        let len = self.len;
        match self.state {
            S::Initial => self.emit(t::EOF, len, len),
            S::String => self.emit(t::STR, len, len),
            state => {
                if let Some((k, _)) = rest_of(state) {
                    self.emit(k, len, len);
                }
            }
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
        self.p = end;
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

    /// Writes the token `text[p, end)` and enters `state` (jison `pushState`).
    fn begin(&mut self, k: u16, end: usize, state: S) {
        self.emit(k, self.p, end);
        self.stack.push(self.state);
        self.state = state;
    }

    /// Writes the token `text[p, end)` and leaves the current state (jison `popState`).
    fn pop(&mut self, k: u16, end: usize) {
        self.emit(k, self.p, end);
        self.state = self.stack.pop().unwrap_or(S::Initial);
    }

    /// Writes the token `text[p, end)` and swaps the current state for `state`.
    fn swap(&mut self, k: u16, end: usize, state: S) {
        self.emit(k, self.p, end);
        self.state = state;
    }

    /// A one-code-point error at `p`: no rule matches there.
    fn error(&mut self) {
        let e = code_point_end(&self.text, self.p);
        self.emit(kind::ERROR, self.p, e);
    }

    // --- scans ------------------------------------------------------------------------------

    /// The end of the run of `\s` from `q` (cached).
    fn spaces(&mut self, q: usize) -> usize {
        if let Some(e) = self.spaces.get(q) {
            return e;
        }
        let mut j = q;
        while j < self.n && is_space(self.ch(j)) {
            j += 1;
        }
        self.spaces = Run { from: q, to: j };
        j
    }

    /// The end of the run of `.` from `q` (cached).
    fn dots(&mut self, q: usize) -> usize {
        if let Some(e) = self.dots.get(q) {
            return e;
        }
        let mut j = q;
        while self.ch(j) == DOT {
            j += 1;
        }
        self.dots = Run { from: q, to: j };
        j
    }

    /// The end of the run of `\w` from `q` (cached).
    fn word(&mut self, q: usize) -> usize {
        if let Some(e) = self.words.get(q) {
            return e;
        }
        let mut j = q;
        while is_word(self.ch(j)) {
            j += 1;
        }
        self.words = Run { from: q, to: j };
        j
    }

    /// The end of the run of `\d` from `q`.
    fn digits(&self, q: usize) -> usize {
        let mut j = q;
        while is_digit(self.ch(j)) {
            j += 1;
        }
        j
    }

    /// The first `c` at or after `q`, or the end.
    fn find(&self, c: u16, q: usize) -> usize {
        self.text[q.min(self.n)..]
            .iter()
            .position(|&x| x == c)
            .map_or(self.n, |i| q + i)
    }

    /// Whether the case-sensitive literal `word` is at `q`.
    fn literal(&self, word: &str, q: usize) -> bool {
        q + word.len() <= self.n
            && word
                .bytes()
                .enumerate()
                .all(|(k, b)| self.ch(q + k) == u32::from(b))
    }

    /// Whether the literal `word` is at `q`, followed by `\b`.
    fn keyword(&self, word: &str, q: usize) -> bool {
        self.literal(word, q) && !is_word(self.ch(q + word.len()))
    }

    /// The end of `word\s+` at `p`, if there.
    fn keyword_blanks(&mut self, word: &str) -> Option<usize> {
        let p = self.p;
        if !self.literal(word, p) {
            return None;
        }
        let e = self.spaces(p + word.len());
        (e > p + word.len()).then_some(e)
    }

    // --- rules ------------------------------------------------------------------------------

    fn step(&mut self, c: u32) {
        match self.state {
            S::Initial => self.initial(c),
            S::String => self.string(c),
            S::MdString => self.md_string(c),
            S::Node => self.node(c),
            S::BlockArrow => self.block_arrow(c),
            S::ArrowDir => self.arrow_dir(c),
            S::LLabel => self.link_label(c),
            S::ClassDef => self.class_def_id(),
            S::Class => self.entity_ids(t::CLASS_ENTITY_IDS, S::ClassStyle),
            S::StyleStmnt => self.entity_ids(t::STYLE_ENTITY_IDS, S::StyleDefinition),
            _ => self.rest(c),
        }
    }

    fn initial(&mut self, c: u32) {
        if self.keywords(c) {
            return;
        }
        let p = self.p;
        // `[\s]+`: skipped.
        if is_space(c) {
            self.p = self.spaces(p);
            return;
        }
        if self.quote(c, t::STRING_START) || self.statements(c) {
            return;
        }
        let open = opener(c, self.ch(p + 1), self.ch(p + 2));
        if open > 0 {
            return self.begin(t::NODE_DSTART, p + open, S::Node);
        }
        if c == LT && self.ch(p + 1) == LBRACKET {
            return self.begin(t::BLOCK_ARROW_START, p + 2, S::BlockArrow);
        }
        // `[^\(\[\n\-\)\{\}\s\<\>:=]+`.
        let mut e = p;
        while e < self.n && !is_id_stop(self.ch(e)) {
            e += 1;
        }
        if e > p {
            return self.emit(t::NODE_ID, p, e);
        }
        if self.link(true) {
            return;
        }
        // `':'\d+`.
        let d = if c == COLON { self.digits(p + 1) } else { p };
        if d > p + 1 {
            return self.emit(t::SIZE, p, d);
        }
        self.error();
    }

    /// The rules before `[\s]+`: `block-beta`, `block:` and `block`.
    fn keywords(&mut self, c: u32) -> bool {
        let p = self.p;
        if c != u32::from(b'b') || !self.literal("block", p) {
            return false;
        }
        let after = p + 5;
        if self.keyword("block-beta", p) {
            self.emit(t::BLOCK, p, p + 10);
        } else if self.ch(after) == COLON {
            self.emit(t::ID_BLOCK, p, after + 1);
        } else if !is_word(self.ch(after)) {
            self.emit(t::BLOCK, p, after);
        } else {
            return false;
        }
        true
    }

    /// The keyword rules between the strings and the shape openers, in jison's order.
    fn statements(&mut self, c: u32) -> bool {
        let p = self.p;
        match u8::try_from(c).unwrap_or(0) {
            b'c' => {
                self.columns()
                    || self.statement("classDef", t::CLASS_DEF, S::ClassDef)
                    || self.statement("class", t::CLASS, S::Class)
            }
            b's' => self.space() || self.statement("style", t::STYLE, S::StyleStmnt),
            b'd' => self.keyword_token("default", t::DEFAULT),
            b'l' => self.keyword_token("linkStyle", t::LINK_STYLE),
            b'i' => self.keyword_token("interpolate", t::INTERPOLATE),
            b'a' => self.accessibility(),
            b'e' => {
                if !self.keyword("end", p) {
                    return false;
                }
                let e = self.spaces(p + 3);
                self.emit(t::END, p, e);
                true
            }
            _ => false,
        }
    }

    /// `columns\s+auto\b`, then `columns\s+[\d]+`.
    fn columns(&mut self) -> bool {
        let p = self.p;
        let Some(s) = self.keyword_blanks("columns") else {
            return false;
        };
        if self.keyword("auto", s) {
            self.emit(t::COLUMNS, p, s + 4);
            return true;
        }
        let e = self.digits(s);
        if e == s {
            return false;
        }
        self.emit(t::COLUMNS, p, e);
        true
    }

    /// `space[:]\d+`, then `space\b`.
    fn space(&mut self) -> bool {
        let p = self.p;
        if !self.literal("space", p) {
            return false;
        }
        if self.literal("space:", p) {
            let from = p + 6;
            let e = self.digits(from);
            if e > from {
                self.emit(t::SPACE_BLOCK, p, e);
                return true;
            }
        }
        self.keyword_token("space", t::SPACE_BLOCK)
    }

    /// `word\s+`, entering `state`.
    fn statement(&mut self, word: &str, k: u16, state: S) -> bool {
        match self.keyword_blanks(word) {
            Some(e) => {
                self.begin(k, e, state);
                true
            }
            None => false,
        }
    }

    /// `accTitle\s*":"\s*`, `accDescr\s*":"\s*`, then `accDescr\s*"{"\s*`.
    fn accessibility(&mut self) -> bool {
        let p = self.p;
        let title = self.literal("accTitle", p);
        if !title && !self.literal("accDescr", p) {
            return false;
        }
        let s = self.spaces(p + 8);
        let c = self.ch(s);
        if c == COLON {
            let e = self.spaces(s + 1);
            if title {
                self.begin(t::ACC_TITLE, e, S::AccTitle);
            } else {
                self.begin(t::ACC_DESCR, e, S::AccDescr);
            }
            return true;
        }
        if title || c != LBRACE {
            return false;
        }
        let e = self.spaces(s + 1);
        self.begin(t::ACC_DESCR_MULTILINE, e, S::AccDescrMultiline);
        true
    }

    /// `word\b` at `p` as a token of `k`.
    fn keyword_token(&mut self, word: &str, k: u16) -> bool {
        let p = self.p;
        if !self.keyword(word, p) {
            return false;
        }
        self.emit(k, p, p + word.len());
        true
    }

    /// The edge rules at `p`: the three `LINK` forms, then (with `labelled`, in INITIAL) the
    /// three `START_LINK` forms, which enter LLABEL. In LLABEL a `LINK` leaves it.
    fn link(&mut self, labelled: bool) -> bool {
        let s = self.spaces(self.p);
        let c = self.ch(s);
        let q = if c == LOWER_X || c == LOWER_O || c == LT {
            s + 1
        } else {
            s
        };
        let dots = self.dots(q + usize::from(self.ch(q) == DASH));
        let end = link_end(&self.text, q, dots);
        if let Some(end) = end {
            let e = self.spaces(end);
            if labelled {
                self.emit(t::LINK, self.p, e);
            } else {
                self.pop(t::LINK, e);
            }
            return true;
        }
        if !labelled {
            return false;
        }
        let d = self.ch(q);
        let d2 = self.ch(q + 1);
        if (d == DASH && (d2 == DASH || d2 == DOT)) || (d == EQUALS && d2 == EQUALS) {
            let e = self.spaces(q + 2);
            self.begin(t::START_LINK, e, S::LLabel);
            return true;
        }
        false
    }

    /// `"` closes; `[^"]*` is the text.
    fn string(&mut self, c: u32) {
        let p = self.p;
        if c == DQUOTE {
            self.pop(t::STRING_END, p + 1);
        } else {
            let e = self.find(b'"' as u16, p);
            self.emit(t::STR, p, e);
        }
    }

    /// Not a backtick or quote: the text; a backtick then a quote closes.
    fn md_string(&mut self, c: u32) {
        let p = self.p;
        if c != BACKTICK && c != DQUOTE {
            let mut e = p + 1;
            while e < self.n && self.ch(e) != BACKTICK && self.ch(e) != DQUOTE {
                e += 1;
            }
            self.emit(t::MD_STR, p, e);
        } else if c == BACKTICK && self.ch(p + 1) == DQUOTE {
            self.pop(t::MD_STRING_END, p + 2);
        } else {
            self.error();
        }
    }

    /// The shape closers, then a markdown string or a string.
    fn node(&mut self, c: u32) {
        let p = self.p;
        let close = closer(c, self.ch(p + 1), self.ch(p + 2));
        if close > 0 {
            self.pop(t::NODE_DEND, p + close);
        } else if !self.quote(c, t::STRING_START) {
            self.error();
        }
    }

    /// A quote then a backtick enters the markdown string; else a quote enters the string as
    /// a `k` token.
    fn quote(&mut self, c: u32, k: u16) -> bool {
        if c != DQUOTE {
            return false;
        }
        let p = self.p;
        if self.ch(p + 1) == BACKTICK {
            self.begin(t::MD_STRING_START, p + 2, S::MdString);
        } else {
            self.begin(k, p + 1, S::String);
        }
        true
    }

    /// A markdown string or a string, then `"]>"\s*"("`, entering the directions.
    fn block_arrow(&mut self, c: u32) {
        if self.quote(c, t::STRING_START) {
            return;
        }
        let p = self.p;
        if c == RBRACKET && self.ch(p + 1) == GT {
            let s = self.spaces(p + 2);
            if self.ch(s) == LPAREN {
                return self.begin(t::ARROW_DIR_START, s + 1, S::ArrowDir);
            }
        }
        self.error();
    }

    /// `","?\s*<direction>\s*` for each direction in order, then `")"\s*`, leaving the arrow.
    fn arrow_dir(&mut self, c: u32) {
        let p = self.p;
        let s = self.spaces(if c == COMMA { p + 1 } else { p });
        for dir in DIRECTIONS {
            if self.literal(dir, s) {
                let e = self.spaces(s + dir.len());
                return self.emit(t::DIR, p, e);
            }
        }
        if c != RPAREN {
            return self.error();
        }
        // jison pops twice: out of ARROW_DIR, then out of BLOCK_ARROW.
        let e = self.spaces(p + 1);
        self.pop(t::BLOCK_ARROW_END, e);
        self.state = self.stack.pop().unwrap_or(S::Initial);
    }

    /// After `--`, `==` or `-.`: a markdown string, the label's quote, or the closing `LINK`.
    fn link_label(&mut self, c: u32) {
        if !self.quote(c, t::LINK_LABEL) && !self.link(false) {
            self.error();
        }
    }

    /// `DEFAULT\s+`, then `\w+\s+`, each entering the class definition's styles.
    fn class_def_id(&mut self) {
        let p = self.p;
        if let Some(d) = self.keyword_blanks("DEFAULT")
            && d > 0
        {
            return self.swap(t::DEFAULT_CLASS_DEF_ID, d, S::ClassDefId);
        }
        let w = self.word(p);
        let e = if w > p { self.spaces(w) } else { w };
        if e > w {
            self.swap(t::CLASS_DEF_ID, e, S::ClassDefId);
        } else {
            self.error();
        }
    }

    /// `(\w+)+((","\s*\w+)*)`, entering `next` (the rest of the line).
    fn entity_ids(&mut self, k: u16, next: S) {
        let p = self.p;
        let mut e = self.word(p);
        if e == p {
            return self.error();
        }
        while self.ch(e) == COMMA {
            let s = self.spaces(e + 1);
            let w = self.word(s);
            if w == s {
                break;
            }
            e = w;
        }
        self.swap(k, e, next);
    }

    /// The `[^\n]*` states and `accDescr {`'s `}` then `[^\}]*`. The match may be empty.
    fn rest(&mut self, c: u32) {
        let Some((k, to_brace)) = rest_of(self.state) else {
            // Every state has a rule; never reached.
            self.p = self.n;
            return;
        };
        let p = self.p;
        if !to_brace {
            let e = self.find(LF as u16, p);
            self.pop(k, e);
        } else if c == RBRACE {
            self.pop(t::ACC_DESCR_MULTILINE_END, p + 1);
        } else {
            let e = self.find(b'}' as u16, p);
            self.emit(k, p, e);
        }
    }
}

/// The characters `[^\(\[\n\-\)\{\}\s\<\>:=]` (an id) stops at.
fn is_id_stop(c: u32) -> bool {
    matches!(
        c,
        LPAREN | LBRACKET | DASH | RPAREN | LBRACE | RBRACE | LT | GT | COLON | EQUALS
    ) || is_space(c)
}

/// In `[-xo>]` with `-` replaced by `mark` (the `LINK` rules' last character).
fn is_link_tip(c: u32, mark: u32) -> bool {
    c == mark || c == LOWER_X || c == LOWER_O || c == GT
}

/// The end of `\-\-+[-xo>]`, `\=\=+[=xo>]` or `\-?\.+\-[xo>]?` at `q`, if there. `dots_end`
/// is the end of the run of `.` after `q`'s optional `-`.
fn link_end(text: &[u16], q: usize, dots_end: usize) -> Option<usize> {
    let c = cu(text, q);
    if c == DASH || c == EQUALS {
        let mut e = q;
        while cu(text, e) == c {
            e += 1;
        }
        if e - q >= 2 {
            if is_link_tip(cu(text, e), c) {
                return Some(e + 1);
            }
            if e - q >= 3 {
                return Some(e);
            }
        }
        if c == EQUALS {
            return None;
        }
    }
    let dots = if c == DASH { q + 1 } else { q };
    if dots_end == dots || cu(text, dots_end) != DASH {
        return None;
    }
    Some(if is_link_tip(cu(text, dots_end + 1), GT) {
        dots_end + 2
    } else {
        dots_end + 1
    })
}

/// The length of the shape opener at `c d e`, in rule order, or 0.
fn opener(c: u32, d: u32, e: u32) -> usize {
    match c {
        DASH => usize::from(d == RPAREN) * 2,
        LPAREN => {
            if d == DASH {
                2
            } else if d == LPAREN {
                if e == LPAREN { 3 } else { 2 }
            } else if d == LBRACKET {
                2
            } else {
                1
            }
        }
        RPAREN => {
            if d == RPAREN {
                2
            } else {
                1
            }
        }
        LBRACE => {
            if d == LBRACE {
                2
            } else {
                1
            }
        }
        GT => 1,
        LBRACKET => {
            if matches!(d, LBRACKET | PIPE | LPAREN | BACKSLASH | SLASH) {
                2
            } else {
                1
            }
        }
        _ => 0,
    }
}

/// The length of the shape closer at `c d e`, in rule order, or 0.
fn closer(c: u32, d: u32, e: u32) -> usize {
    match c {
        LPAREN => {
            if d == LPAREN {
                if e == LPAREN { 3 } else { 2 }
            } else if d == DASH {
                2
            } else {
                1
            }
        }
        RPAREN => {
            if d == RPAREN {
                if e == RPAREN { 3 } else { 2 }
            } else if d == RBRACKET {
                2
            } else {
                1
            }
        }
        RBRACE => {
            if d == RBRACE {
                2
            } else {
                1
            }
        }
        DASH => usize::from(d == RPAREN) * 2,
        RBRACKET => {
            if matches!(d, RBRACKET | RPAREN | GT) {
                2
            } else {
                1
            }
        }
        BACKSLASH | SLASH => usize::from(d == RBRACKET) * 2,
        _ => 0,
    }
}
