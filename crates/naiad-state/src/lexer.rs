// Ported from @mermaid-js/diagram-state 13.0.0-beta.5, `src/parser/view.ts`,
// `src/parser/lexer.ts` and `src/parser/terminals.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! State lexer: a state machine mirroring the start conditions of v12's `stateDiagram.jison`,
//! run on the text v12 lexed, with every token mapped back to its source range.
//!
//! jison's matching, reproduced: per start condition the first rule that matches wins (no
//! longest match); every rule is case-insensitive; literals ending in a word character carry a
//! trailing `\b`; at the end of the text one more match is tried. Where v12's lexer threw, an
//! `Error` token is written and lexing goes on. Look-ahead scans keep their last answer as a
//! memo, so lexing stays linear.

use std::collections::HashSet;

use naiad_core::parser_kit::{
    HoleKind, QUOTE, SourceOffsets, SourceViewOptions, TokenStream, TokenWriter, code_point_end,
    cu, is_digit, is_line_end, is_space, is_word, kind, local_offset, source_view,
};

use crate::tokens as t;

const LF: u32 = 10;
const CR: u32 = 13;
const HASH: u32 = b'#' as u32;
const SEMI: u32 = b';' as u32;
const COLON: u32 = b':' as u32;
const COMMA: u32 = b',' as u32;
const DASH: u32 = b'-' as u32;
const DQUOTE: u32 = b'"' as u32;
const PERCENT: u32 = b'%' as u32;
const LBRACE: u32 = b'{' as u32;
const RBRACE: u32 = b'}' as u32;

/// No view offset: a comment or directive token.
pub const NO_VIEW: u32 = u32::MAX;

/// The text v12's state lexer saw.
pub struct View {
    /// The text, with the `\n` v12 appended.
    pub text: Vec<u16>,
    /// The source offset of each character, then the source length twice.
    pub at: Vec<u32>,
    /// The comments and directives cut out.
    pub removed: Vec<(usize, usize, HoleKind)>,
    /// Where the `;` v12 dropped were.
    pub drops: HashSet<usize>,
}

/// The state view of `src[from…]`; `directives` are the `%%{…}%%` ranges from preprocess.
pub fn state_view(src: &[u16], from: usize, directives: &[(usize, usize)]) -> View {
    let kit = source_view(src, from, directives, SourceViewOptions::default());
    let text = &kit.text;
    let mut offsets = kit.runs.as_deref().map(|r| SourceOffsets::new(r, 0));
    let mut source = |i: usize| match offsets.as_mut() {
        Some(o) => o.source(i),
        None => i,
    };
    let start = local_offset(&kit, from);
    let mut codes: Vec<u16> = Vec::with_capacity(text.len().saturating_sub(start) + 1);
    let mut at: Vec<u32> = Vec::with_capacity(text.len().saturating_sub(start) + 2);
    let mut lead = true;
    let mut i = start;
    while i < text.len() {
        let mut c = cu(text, i);
        if lead && is_space(c) {
            if c == CR && cu(text, i + 1) == LF {
                i += 1;
            }
            i += 1;
            continue;
        }
        lead = false;
        let s = source(i);
        if c == CR {
            c = LF;
            if cu(text, i + 1) == LF {
                i += 1;
            }
        } else if kit
            .mask
            .as_ref()
            .is_some_and(|m| m.get(s).is_some_and(|&b| b & QUOTE != 0))
        {
            c = u32::from(b'\'');
        }
        codes.push(c as u16);
        at.push(s as u32);
        i += 1;
    }
    codes.push(10);
    at.push(src.len() as u32);
    at.push(src.len() as u32);
    let mut removed = Vec::new();
    let mut drops = HashSet::new();
    for h in &kit.holes {
        if h.kind == HoleKind::Drop {
            drops.insert(h.start);
        } else {
            removed.push((h.start, h.end, h.kind));
        }
    }
    View {
        text: codes,
        at,
        removed,
        drops,
    }
}

// Start conditions of stateDiagram.jison.
const INITIAL: u8 = 0;
const STRUCT: u8 = 1;
const STATE: u8 = 2;
const STATE_STRING: u8 = 3;
const STATE_ID: u8 = 4;
const SCALE: u8 = 5;
const ACC_TITLE: u8 = 6;
const ACC_DESCR: u8 = 7;
const ACC_DESCR_MULTILINE: u8 = 8;
const CLASSDEF: u8 = 9;
const CLASSDEFID: u8 = 10;
const CLASS: u8 = 11;
const CLASS_STYLE: u8 = 12;
const STYLE: u8 = 13;
const STYLEDEF_STYLES: u8 = 14;
const NOTE: u8 = 15;
const NOTE_ID: u8 = 16;
const NOTE_TEXT: u8 = 17;
const FLOATING_NOTE: u8 = 18;
const FLOATING_NOTE_ID: u8 = 19;

/// The states whose one rule is `[^\n]*` (pop, return the value), with the value's kind.
fn line_value(state: u8) -> Option<u16> {
    Some(match state {
        ACC_TITLE => t::ACC_TITLE_VALUE,
        ACC_DESCR => t::ACC_DESCR_VALUE,
        CLASSDEFID => t::CLASS_DEF_STYLE_OPTS,
        CLASS_STYLE => t::STYLE_CLASS,
        STYLEDEF_STYLES => t::STYLE_DEF_STYLE_OPTS,
        _ => return None,
    })
}

const DIRECTIONS: [&str; 4] = ["tb", "bt", "rl", "lr"];
const DIRECTION_KINDS: [u16; 4] = [
    t::DIRECTION_TB,
    t::DIRECTION_BT,
    t::DIRECTION_RL,
    t::DIRECTION_LR,
];
const MARKERS: [&str; 6] = [
    "<<fork>>",
    "<<join>>",
    "<<choice>>",
    "[[fork]]",
    "[[join]]",
    "[[choice]]",
];
const MARKER_KINDS: [u16; 6] = [t::FORK, t::JOIN, t::CHOICE, t::FORK, t::JOIN, t::CHOICE];

/// What [`lex`] gives: the tokens (source ranges) and each token's view range.
pub struct Lexed {
    /// The tokens, comments and directives included.
    pub tokens: TokenStream,
    /// View start of each token ([`NO_VIEW`] for comments and directives).
    pub view_start: Vec<u32>,
    /// View end of each token.
    pub view_end: Vec<u32>,
}

/// Lexes the state source `src` whose v12 text is `view`.
pub fn lex(src: &[u16], view: &View) -> Lexed {
    let mut l = Lexer::new(src, view);
    while l.p < l.n {
        l.step();
    }
    l.at_end();
    l.flush_removed(src.len() + 1);
    Lexed {
        tokens: l.w.finish(src.len()),
        view_start: l.vs,
        view_end: l.ve,
    }
}

/// Memo values: not searched yet, and searched with no match.
const UNSET: i64 = -1;
const NONE: i64 = -2;

struct Lexer<'a> {
    src: &'a [u16],
    view: &'a View,
    t: &'a [u16],
    /// `t` with ASCII letters lower-cased.
    lower: Vec<u16>,
    n: usize,
    w: TokenWriter,
    vs: Vec<u32>,
    ve: Vec<u32>,
    stack: Vec<u8>,
    state: u8,
    p: usize,
    removed: usize,
    line_end_at: i64,
    direction_at: [i64; 4],
    marker_at: [i64; 6],
    no_end_note_from: i64,
    brace_at: i64,
    quote_at: i64,
    percent_at: i64,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a [u16], view: &'a View) -> Self {
        let t = &view.text[..];
        Self {
            src,
            view,
            t,
            lower: t
                .iter()
                .map(|&c| {
                    if (u16::from(b'A')..=u16::from(b'Z')).contains(&c) {
                        c + 32
                    } else {
                        c
                    }
                })
                .collect(),
            n: t.len(),
            w: TokenWriter::new(64),
            vs: Vec::new(),
            ve: Vec::new(),
            stack: vec![INITIAL],
            state: INITIAL,
            p: 0,
            removed: 0,
            line_end_at: UNSET,
            direction_at: [UNSET; 4],
            marker_at: [UNSET; 6],
            no_end_note_from: UNSET,
            brace_at: UNSET,
            quote_at: UNSET,
            percent_at: UNSET,
        }
    }

    // ---- output ---------------------------------------------------------------------------

    fn source_start(&self, a: usize) -> usize {
        self.view.at.get(a).map_or(self.src.len(), |&s| s as usize)
    }

    fn source_end(&self, a: usize, b: usize) -> usize {
        if b <= a {
            return self.source_start(a);
        }
        let s = self
            .view
            .at
            .get(b - 1)
            .map_or(self.src.len(), |&s| s as usize);
        if s >= self.src.len() {
            return self.src.len();
        }
        s + if cu(self.src, s) == CR && cu(self.src, s + 1) == LF {
            2
        } else {
            1
        }
    }

    /// Writes the removed spans that start before `at` as trivia.
    fn flush_removed(&mut self, at: usize) {
        let r = &self.view.removed;
        while self.removed < r.len() && r[self.removed].0 < at {
            let (s, e, k) = r[self.removed];
            self.removed += 1;
            let kind = if k == HoleKind::Comment {
                kind::COMMENT
            } else {
                kind::DIRECTIVE
            };
            self.w.push(kind, s, e);
            self.vs.push(NO_VIEW);
            self.ve.push(NO_VIEW);
        }
    }

    fn emit(&mut self, kind: u16, a: usize, b: usize) {
        let start = self.source_start(a);
        self.flush_removed(start);
        let end = start.max(self.source_end(a, b));
        self.w.push(kind, start, end);
        self.vs.push(a as u32);
        self.ve.push(b as u32);
    }

    /// Writes `[a, b)` trimmed of blanks.
    fn emit_trimmed(&mut self, kind: u16, a: usize, b: usize) {
        let mut x = a;
        let mut y = b;
        while x < y && is_space(self.code(x)) {
            x += 1;
        }
        while y > x && is_space(self.code(y - 1)) {
            y -= 1;
        }
        self.emit(kind, x, y);
    }

    fn push(&mut self, state: u8) {
        self.stack.push(state);
        self.state = state;
    }

    fn pop(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
        self.state = *self.stack.last().unwrap_or(&INITIAL);
    }

    // ---- scanning helpers -----------------------------------------------------------------

    fn code(&self, i: usize) -> u32 {
        cu(self.t, i)
    }

    /// Whether `lit` (lower case) is at `i`, ignoring ASCII case.
    fn ci(&self, i: usize, lit: &str) -> bool {
        let b = lit.as_bytes();
        i + b.len() <= self.n
            && b.iter()
                .enumerate()
                .all(|(k, &c)| self.lower[i + k] == u16::from(c))
    }

    /// `\s*` from `i`.
    fn spaces(&self, mut i: usize) -> usize {
        while is_space(self.code(i)) {
            i += 1;
        }
        i
    }

    /// `\s+` from `i`, or `None`.
    fn spaces1(&self, i: usize) -> Option<usize> {
        let e = self.spaces(i);
        (e > i).then_some(e)
    }

    /// `lit\b` at `p`.
    fn word(&self, lit: &str) -> Option<usize> {
        let e = self.p + lit.len();
        (self.ci(self.p, lit) && !is_word(self.code(e))).then_some(e)
    }

    /// `lit\s+` at `p`.
    fn word_spaces(&self, lit: &str) -> Option<usize> {
        if !self.ci(self.p, lit) {
            return None;
        }
        self.spaces1(self.p + lit.len())
    }

    /// `lit\s*<ch>\s*` at `p`.
    fn lit_ch(&self, lit: &str, ch: u8) -> Option<usize> {
        if !self.ci(self.p, lit) {
            return None;
        }
        let i = self.spaces(self.p + lit.len());
        (self.code(i) == u32::from(ch)).then(|| self.spaces(i + 1))
    }

    fn index_of(&self, hay: &[u16], lit: &str, from: usize) -> Option<usize> {
        let b: Vec<u16> = lit.encode_utf16().collect();
        if b.is_empty() || from > hay.len() {
            return None;
        }
        (from..=hay.len().saturating_sub(b.len())).find(|&k| hay[k..].starts_with(&b))
    }

    fn index_of_unit(&self, c: u16, from: usize) -> Option<usize> {
        self.t
            .get(from..)
            .and_then(|s| s.iter().position(|&x| x == c))
            .map(|k| from + k)
    }

    /// The first offset at or after `from` that regex `.` does not match.
    fn line_end(&mut self, from: usize) -> usize {
        if self.line_end_at < from as i64 {
            let mut i = from;
            while i < self.n && !is_line_end(self.code(i)) {
                i += 1;
            }
            self.line_end_at = i as i64;
        }
        self.line_end_at as usize
    }

    /// The next `\n` at or after `i`.
    fn next_lf(&self, i: usize) -> usize {
        self.index_of_unit(10, i).unwrap_or(self.n)
    }

    /// End of the entity `#name;` at `i`.
    fn entity_end(&self, i: usize) -> Option<usize> {
        if self.code(i) != HASH {
            return None;
        }
        let mut j = i + 1;
        while is_word(self.code(j)) {
            j += 1;
        }
        (j > i + 1 && self.code(j) == SEMI).then_some(j + 1)
    }

    /// After `i`, the end of one unit of `[^:\n;]` (an entity counts as one).
    fn text_unit(&self, i: usize) -> Option<usize> {
        let c = self.code(i);
        if i >= self.n || c == COLON || c == LF || c == SEMI {
            return None;
        }
        Some(self.entity_end(i).unwrap_or(i + 1))
    }

    /// `#…` and `%%(?!{)…` comments: the end of the comment at `p`.
    fn comment(&self) -> Option<usize> {
        let p = self.p;
        let c = self.code(p);
        let hash = c == HASH && self.entity_end(p).is_none();
        let percent = c == PERCENT && self.code(p + 1) == PERCENT && self.code(p + 2) != LBRACE;
        (hash || percent).then(|| self.next_lf(p))
    }

    /// Same-line blanks at `p`.
    fn blanks(&self) -> Option<usize> {
        let mut i = self.p;
        while i < self.n && self.code(i) != LF && is_space(self.code(i)) {
            i += 1;
        }
        (i > self.p).then_some(i)
    }

    /// jison's `processId`: an id holding `%%` ends before it; one that starts with `%%` is
    /// dropped (false).
    fn process_id(&mut self, kind: u16, a: usize, b: usize) -> bool {
        if self.percent_at != NONE && self.percent_at < a as i64 {
            self.percent_at = self.index_of(self.t, "%%", a).map_or(NONE, |k| k as i64);
        }
        let k = self.percent_at;
        if k == a as i64 && b > a {
            self.p = b;
            return false;
        }
        let end = if k >= 0 && (k as usize) < b {
            k as usize
        } else {
            b
        };
        self.emit(kind, a, end);
        self.p = end;
        true
    }

    /// `.*direction\s+XX[^\n]*`: the kind and end at `p`.
    fn direction(&mut self) -> Option<(u16, usize)> {
        let le = self.line_end(self.p);
        for (d, &kind) in DIRECTION_KINDS.iter().enumerate() {
            let Some(mut q) = self.next_direction(d, self.p) else {
                continue;
            };
            if q >= le {
                continue;
            }
            while let Some(r) = self.next_direction(d, q + 1) {
                if r >= le {
                    break;
                }
                q = r;
            }
            let i = self.spaces(q + 9);
            return Some((kind, self.next_lf(i + 2)));
        }
        None
    }

    fn next_direction(&mut self, d: usize, from: usize) -> Option<usize> {
        let memo = self.direction_at[d];
        if memo == NONE {
            return None;
        }
        if memo >= from as i64 {
            return Some(memo as usize);
        }
        let mut k = self.index_of(&self.lower, "direction", from);
        while let Some(at) = k {
            let i = at + 9;
            if is_space(self.code(i)) {
                let i = self.spaces(i);
                if self.ci(i, DIRECTIONS[d]) {
                    self.direction_at[d] = at as i64;
                    return Some(at);
                }
            }
            k = self.index_of(&self.lower, "direction", at + 1);
        }
        self.direction_at[d] = NONE;
        None
    }

    fn next_marker(&mut self, m: usize, from: usize) -> Option<usize> {
        let memo = self.marker_at[m];
        if memo == NONE {
            return None;
        }
        if memo >= from as i64 {
            return Some(memo as usize);
        }
        let k = self.index_of(&self.lower, MARKERS[m], from);
        self.marker_at[m] = k.map_or(NONE, |k| k as i64);
        k
    }

    // ---- rules per start condition ------------------------------------------------------

    fn step(&mut self) {
        match self.state {
            INITIAL => self.initial(),
            STRUCT => self.structure(),
            STATE => self.state_rules(),
            _ => self.leaf(),
        }
    }

    /// No rule matched. In a value state, leave it; else skip one character.
    fn error(&mut self) {
        if !matches!(self.state, INITIAL | STRUCT | STATE) {
            self.emit(kind::ERROR, self.p, self.p);
            self.pop();
            return;
        }
        let end = code_point_end(self.t, self.p);
        self.emit(kind::ERROR, self.p, end);
        self.p = end;
    }

    fn token(&mut self, kind: u16, end: usize) {
        self.emit(kind, self.p, end);
        self.p = end;
    }

    /// `classDef`, `class` and `style`.
    fn statements(&mut self) -> bool {
        if let Some(e) = self.word_spaces("classdef") {
            self.token(t::CLASS_DEF, e);
            self.push(CLASSDEF);
        } else if let Some(e) = self.word_spaces("class") {
            self.token(t::CLASS, e);
            self.push(CLASS);
        } else if let Some(e) = self.word_spaces("style") {
            self.token(t::STYLE, e);
            self.push(STYLE);
        } else {
            return false;
        }
        true
    }

    fn state_keyword(&mut self) -> bool {
        let Some(e) = self.word_spaces("state") else {
            return false;
        };
        self.token(t::STATE, e);
        self.push(STATE);
        true
    }

    fn note(&mut self) -> bool {
        let Some(e) = self.word_spaces("note") else {
            return false;
        };
        self.token(t::NOTE, e);
        self.push(NOTE);
        true
    }

    /// `[*]`, the id, the description, `-->`, (`--` in struct), `:::`, in that order.
    fn edges(&mut self, in_struct: bool) -> bool {
        let p = self.p;
        let c = self.code(p);
        if self.t[p..].starts_with(&[u16::from(b'['), u16::from(b'*'), u16::from(b']')]) {
            self.token(t::EDGE_STATE, p + 3);
            return true;
        }
        let mut i = p;
        while i < self.n {
            let x = self.code(i);
            if x == COLON || x == LF || x == DASH || x == LBRACE || is_space(x) {
                break;
            }
            i += 1;
        }
        if i > p {
            self.process_id(t::ID, p, i);
            return true;
        }
        if let Some(e) = self.descr() {
            self.emit_trimmed(t::DESCR, p, e);
            self.p = e;
            return true;
        }
        let dash = |k: usize| self.code(p + k) == DASH;
        if c == DASH && dash(1) && self.code(p + 2) == u32::from(b'>') {
            self.token(t::ARROW, p + 3);
        } else if in_struct && c == DASH && dash(1) {
            self.token(t::CONCURRENT, p + 2);
        } else if c == COLON && self.code(p + 1) == COLON && self.code(p + 2) == COLON {
            self.token(t::STYLE_SEPARATOR, p + 3);
        } else {
            return false;
        }
        true
    }

    /// `\s*:(?:[^:\n;]|:[^:\n;])+`: its end at `p`.
    fn descr(&self) -> Option<usize> {
        let mut i = self.spaces(self.p);
        if self.code(i) != COLON {
            return None;
        }
        i += 1;
        let mut units = 0;
        loop {
            let mut e = self.text_unit(i);
            if e.is_none() && self.code(i) == COLON {
                e = self.text_unit(i + 1);
            }
            let Some(e) = e else { break };
            i = e;
            units += 1;
        }
        (units > 0).then_some(i)
    }

    /// INITIAL's first rules: `click`, `href`, a string, `default`, the `direction` lines.
    fn initial_head(&mut self) -> bool {
        let p = self.p;
        if let Some(e) = self.word("click") {
            self.token(t::CLICK, e);
        } else if let Some(e) = self.word("href") {
            self.token(t::HREF, e);
        } else if let Some(e) = self.string() {
            self.token(t::STRING, e);
        } else if let Some(e) = self.word("default") {
            self.token(t::DEFAULT, e);
        } else if let Some((k, e)) = self.direction() {
            self.token(k, e);
        } else {
            return false;
        }
        self.p > p
    }

    /// `"[^"]*"`: its end at `p`.
    fn string(&mut self) -> Option<usize> {
        let p = self.p;
        if self.code(p) != DQUOTE {
            return None;
        }
        if self.quote_at != NONE && self.quote_at <= p as i64 {
            self.quote_at = self
                .index_of_unit(u16::from(b'"'), p + 1)
                .map_or(NONE, |k| k as i64);
        }
        (self.quote_at >= 0).then(|| self.quote_at as usize + 1)
    }

    fn initial(&mut self) {
        let p = self.p;
        let c = self.code(p);
        if self.initial_head() {
            return;
        }
        if c == LF {
            let mut i = p;
            while self.code(i) == LF {
                i += 1;
            }
            return self.token(kind::NEWLINE, i);
        }
        if is_space(c) {
            self.p = self.spaces(p);
            return;
        }
        if let Some(e) = self.comment() {
            return self.token(kind::COMMENT, e);
        }
        if let Some(e) = self.word_spaces("scale") {
            self.token(t::SCALE, e);
            return self.push(SCALE);
        }
        if let Some(e) = self.lit_ch("acctitle", b':') {
            self.token(t::ACC_TITLE, e);
            return self.push(ACC_TITLE);
        }
        if let Some(e) = self.lit_ch("accdescr", b':') {
            self.token(t::ACC_DESCR, e);
            return self.push(ACC_DESCR);
        }
        if let Some(e) = self.lit_ch("accdescr", b'{') {
            self.token(t::ACC_DESCR_OPEN, e);
            return self.push(ACC_DESCR_MULTILINE);
        }
        if self.statements() || self.state_keyword() {
            return;
        }
        if c == LBRACE {
            self.token(t::STRUCT_START, p + 1);
            self.pop();
            return self.push(STRUCT);
        }
        if self.note() {
            return;
        }
        if let Some(e) = self
            .word_spaces("statediagram")
            .or_else(|| self.word_spaces("statediagram-v2"))
        {
            return self.token(t::SD, e);
        }
        if let Some(e) = self.word("hide empty description") {
            return self.token(t::HIDE_EMPTY, e);
        }
        if self.edges(false) {
            return;
        }
        self.token(t::INVALID, p + 1);
    }

    fn structure(&mut self) {
        let p = self.p;
        let c = self.code(p);
        if let Some(e) = self.blanks() {
            self.p = e;
            return;
        }
        if let Some(e) = self.comment() {
            return self.token(kind::COMMENT, e);
        }
        if self.statements() || self.state_keyword() {
            return;
        }
        if let Some((k, e)) = self.direction() {
            return self.token(k, e);
        }
        if c == RBRACE {
            self.token(t::STRUCT_STOP, p + 1);
            return self.pop();
        }
        if c == LF {
            self.p += 1;
            return;
        }
        if self.note() || self.edges(true) {
            return;
        }
        self.error();
    }

    fn state_rules(&mut self) {
        let p = self.p;
        let c = self.code(p);
        if let Some(e) = self.blanks() {
            self.p = e;
            return;
        }
        if let Some(e) = self.comment() {
            return self.token(kind::COMMENT, e);
        }
        let le = self.line_end(p);
        for m in 0..MARKERS.len() {
            let Some(mut q) = self.next_marker(m, p) else {
                continue;
            };
            if q >= le {
                continue;
            }
            while let Some(r) = self.next_marker(m, q + 1) {
                if r >= le {
                    break;
                }
                q = r;
            }
            let end = q + MARKERS[m].len();
            self.emit_trimmed(MARKER_KINDS[m], p, q);
            self.emit(t::MARKER, q, end);
            self.p = end;
            return self.pop();
        }
        if c == DQUOTE {
            self.token(t::QUOTE, p + 1);
            return self.push(STATE_STRING);
        }
        if let Some(e) = self.as_word(true) {
            self.token(t::AS, e);
            return self.push(STATE_ID);
        }
        if let Some(e) = self.multi_word() {
            return self.token(t::MULTI_WORD_STATE, e);
        }
        let mut i = p;
        while i < self.n && self.code(i) != LBRACE && !is_space(self.code(i)) {
            i += 1;
        }
        if i > p {
            return self.token(t::COMPOSITE_STATE, i);
        }
        if c == LF {
            self.p += 1;
            return self.pop();
        }
        if c == LBRACE {
            self.token(t::STRUCT_START, p + 1);
            self.pop();
            return self.push(STRUCT);
        }
        self.error();
    }

    /// `\s*as\s+` (or `\s*as\s*` when `need_space` is false) at `p`.
    fn as_word(&self, need_space: bool) -> Option<usize> {
        let i = self.spaces(self.p);
        if !self.ci(i, "as") {
            return None;
        }
        if need_space {
            self.spaces1(i + 2)
        } else {
            Some(self.spaces(i + 2))
        }
    }

    /// `\w+\s+\w+.*?\{`: the offset of the `{`, which is left to open the struct.
    fn multi_word(&mut self) -> Option<usize> {
        let mut i = self.p;
        while is_word(self.code(i)) {
            i += 1;
        }
        if i == self.p || !is_space(self.code(i)) {
            return None;
        }
        i = self.spaces(i);
        if !is_word(self.code(i)) {
            return None;
        }
        if self.brace_at != NONE && self.brace_at <= i as i64 {
            self.brace_at = self
                .index_of_unit(u16::from(b'{'), i + 1)
                .map_or(NONE, |k| k as i64);
        }
        // Short-circuit as upstream does: `line_end` keeps a memo.
        if self.brace_at < 0 {
            return None;
        }
        let le = self.line_end(i) as i64;
        (self.brace_at < le).then_some(self.brace_at as usize)
    }

    /// The states that read one value, a keyword or a name.
    fn leaf(&mut self) {
        if let Some(line) = line_value(self.state) {
            let e = self.next_lf(self.p);
            self.token(line, e);
            return self.pop();
        }
        let p = self.p;
        let c = self.code(p);
        match self.state {
            STATE_ID => {
                let mut i = p;
                while i < self.n && self.code(i) != LF && self.code(i) != LBRACE {
                    i += 1;
                }
                if self.process_id(t::ID, p, i) {
                    self.pop();
                }
            }
            STATE_STRING => {
                if c == DQUOTE {
                    self.token(t::QUOTE, p + 1);
                    return self.pop();
                }
                let e = self.up_to(b'"');
                self.token(t::STATE_DESCR, e);
            }
            SCALE => self.scale(),
            ACC_DESCR_MULTILINE => {
                if c == RBRACE {
                    self.token(t::ACC_DESCR_CLOSE, p + 1);
                    return self.pop();
                }
                let e = self.up_to(b'}');
                self.token(t::ACC_DESCR_MULTILINE_VALUE, e);
            }
            CLASSDEF | CLASS | STYLE => self.style_names(),
            NOTE => self.note_side(),
            NOTE_ID => self.note_id(),
            NOTE_TEXT => self.note_text(),
            FLOATING_NOTE => {
                if let Some(e) = self.as_word(false) {
                    self.token(t::AS, e);
                    self.pop();
                    return self.push(FLOATING_NOTE_ID);
                }
                if c == DQUOTE {
                    return self.token(t::QUOTE, p + 1);
                }
                let e = self.up_to(b'"');
                self.token(t::NOTE_TEXT, e);
            }
            FLOATING_NOTE_ID => {
                let e = self.next_lf(p);
                if self.process_id(t::ID, p, e) {
                    self.pop();
                }
            }
            _ => self.error(),
        }
    }

    /// SCALE: `\d+` (WIDTH), or `\s+width\b`, which leaves it.
    fn scale(&mut self) {
        if is_digit(self.code(self.p)) {
            let mut i = self.p;
            while is_digit(self.code(i)) {
                i += 1;
            }
            return self.token(t::WIDTH, i);
        }
        let e = self
            .spaces1(self.p)
            .filter(|&i| self.ci(i, "width") && !is_word(self.code(i + 5)))
            .map(|i| i + 5);
        let Some(e) = e else {
            return self.error();
        };
        self.token(t::SCALE_WIDTH, e);
        self.pop();
    }

    /// `[\w,]+\s+` (or `\w+\s+` when `comma` is false) at `p`.
    fn ids_spaces(&self, comma: bool) -> Option<usize> {
        let mut i = self.p;
        while is_word(self.code(i)) || (comma && self.code(i) == COMMA) {
            i += 1;
        }
        if i == self.p {
            return None;
        }
        self.spaces1(i)
    }

    /// The names after `classDef`, `class` and `style`; then the rest of the line.
    fn style_names(&mut self) {
        let next;
        if self.state == CLASSDEF {
            next = CLASSDEFID;
            if let Some(e) = self.word_spaces("default") {
                self.token(t::DEFAULT_CLASS_DEF_ID, e);
            } else if let Some(e) = self.ids_spaces(false) {
                self.token(t::CLASS_DEF_ID, e);
            } else {
                return self.error();
            }
        } else if self.state == CLASS {
            next = CLASS_STYLE;
            let Some(e) = self.class_ids() else {
                return self.error();
            };
            self.token(t::CLASS_ENTITY_IDS, e);
        } else {
            next = STYLEDEF_STYLES;
            let Some(e) = self.ids_spaces(true) else {
                return self.error();
            };
            self.token(t::STYLE_IDS, e);
        }
        self.pop();
        self.push(next);
    }

    /// `[^x]*` from `p`: the next `x`, or the end.
    fn up_to(&self, x: u8) -> usize {
        self.index_of_unit(u16::from(x), self.p).unwrap_or(self.n)
    }

    /// `(\w+)+((,\s*\w+)*)`: its end at `p`.
    fn class_ids(&self) -> Option<usize> {
        let mut i = self.p;
        while is_word(self.code(i)) {
            i += 1;
        }
        if i == self.p {
            return None;
        }
        loop {
            if self.code(i) != COMMA {
                return Some(i);
            }
            let mut j = self.spaces(i + 1);
            if !is_word(self.code(j)) {
                return Some(i);
            }
            while is_word(self.code(j)) {
                j += 1;
            }
            i = j;
        }
    }

    fn note_side(&mut self) {
        if let Some(e) = self.word("left of") {
            self.token(t::LEFT_OF, e);
        } else if let Some(e) = self.word("right of") {
            self.token(t::RIGHT_OF, e);
        } else if self.code(self.p) == DQUOTE {
            self.token(t::QUOTE, self.p + 1);
            self.pop();
            return self.push(FLOATING_NOTE);
        } else {
            return self.error();
        }
        self.pop();
        self.push(NOTE_ID);
    }

    /// `\s*[^:\n\s\-]+`, then `processId`.
    fn note_id(&mut self) {
        let p = self.p;
        let s = self.spaces(p);
        let mut i = s;
        while i < self.n {
            let x = self.code(i);
            if x == COLON || x == LF || x == DASH || is_space(x) {
                break;
            }
            i += 1;
        }
        if i == s {
            return self.error();
        }
        if !self.process_id(t::ID, p, i) {
            return;
        }
        self.pop();
        self.push(NOTE_TEXT);
    }

    fn note_text(&mut self) {
        let p = self.p;
        // `\s*:[^:\n;]+`, image `substr(2).trim()`.
        let i = self.spaces(p);
        if self.code(i) == COLON {
            let mut j = i + 1;
            while let Some(e) = self.text_unit(j) {
                j = e;
            }
            if j > i + 1 {
                self.emit_trimmed(t::NOTE_TEXT, p + 2, j);
                self.p = j;
                return self.pop();
            }
        }
        // `[\s\S]*?\n\s*end note\b`, image `slice(0, -8).trim()`.
        let Some(k) = self.end_note() else {
            return self.error();
        };
        self.emit_trimmed(t::NOTE_TEXT, p, k);
        self.emit(t::END_NOTE, k, k + 8);
        self.p = k + 8;
        self.pop();
    }

    /// The first `end note\b` at or after `p` with a `\n` in the blanks before it.
    fn end_note(&mut self) -> Option<usize> {
        let p = self.p;
        if self.no_end_note_from >= 0 && self.no_end_note_from <= p as i64 {
            return None;
        }
        let mut k = self.index_of(&self.lower, "end note", p);
        while let Some(at) = k {
            if !is_word(self.code(at + 8)) {
                let mut j = at;
                while j > p && is_space(self.code(j - 1)) {
                    j -= 1;
                    if self.code(j) == LF {
                        return Some(at);
                    }
                }
            }
            k = self.index_of(&self.lower, "end note", at + 1);
        }
        self.no_end_note_from = p as i64;
        None
    }

    /// The one match jison tries on the empty rest of the text.
    fn at_end(&mut self) {
        let n = self.n;
        if let Some(line) = line_value(self.state) {
            return self.emit(line, n, n);
        }
        match self.state {
            INITIAL => self.emit(t::END_OF_INPUT, n, n),
            STATE_ID | FLOATING_NOTE_ID => self.emit(t::ID, n, n),
            STATE_STRING => self.emit(t::STATE_DESCR, n, n),
            ACC_DESCR_MULTILINE => self.emit(t::ACC_DESCR_MULTILINE_VALUE, n, n),
            FLOATING_NOTE => self.emit(t::NOTE_TEXT, n, n),
            _ => {}
        }
    }
}

// ---- terminals ---------------------------------------------------------------------------

/// The parser's tokens: the jison terminals, each with its image (entities read as v12's
/// renderer read them) and the range it covers, widened over the text jison consumed without a
/// terminal and over a `;` v12 dropped.
#[derive(Debug, Default)]
pub struct Terminals {
    /// Kinds.
    pub kind: Vec<u16>,
    /// Own starts.
    pub start: Vec<usize>,
    /// Own ends.
    pub end: Vec<usize>,
    /// Widened starts.
    pub from: Vec<usize>,
    /// Widened ends.
    pub to: Vec<usize>,
    /// Images.
    pub text: Vec<String>,
}

impl Terminals {
    /// The number of tokens.
    pub fn len(&self) -> usize {
        self.kind.len()
    }
}

fn no_terminal(k: u16) -> bool {
    matches!(
        k,
        t::STATE
            | t::QUOTE
            | t::MARKER
            | t::END_NOTE
            | t::ACC_DESCR_OPEN
            | t::ACC_DESCR_CLOSE
            | t::SCALE_WIDTH
    )
}

/// `#name;` and `#123;` as v12's renderer read them.
fn decode_entities(text: &[u16]) -> String {
    let s = String::from_utf16_lossy(text);
    if !s.contains('#') {
        return s;
    }
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut last = 0;
    while i < b.len() {
        if b[i] == b'#' {
            let mut j = i + 1;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            if j > i + 1 && j < b.len() && b[j] == b';' {
                out.push_str(&s[last..i]);
                let w = &s[i + 1..j];
                if w.bytes().all(|c| c.is_ascii_digit()) {
                    out.push_str("&#");
                } else if naiad_core::text::entity_at(&format!("&{w};"), 0).is_some() {
                    out.push('&');
                } else {
                    // A name core cannot decode stays `#name;`, as written (D561).
                    out.push('#');
                }
                out.push_str(w);
                out.push(';');
                i = j + 1;
                last = i;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&s[last..]);
    out
}

/// The terminals of `src` (UTF-16), lexed from the body at `from`.
pub fn terminals(src: &[u16], from: usize, directives: &[(usize, usize)]) -> Terminals {
    let view = state_view(src, from, directives);
    let lexed = lex(src, &view);
    let last = view.text.len() - 1;
    let mut out = Terminals::default();
    let mut lead: Option<usize> = None;
    let mut prev = kind::EOF;
    let tk = &lexed.tokens;
    for j in 0..tk.len() {
        let k = tk.kind[j];
        let a = lexed.view_start.get(j).copied().unwrap_or(NO_VIEW);
        if k == kind::EOF || a == NO_VIEW || k == kind::COMMENT || k == kind::DIRECTIVE {
            continue;
        }
        let s = tk.start[j] as usize;
        let e = tk.end[j] as usize;
        if no_terminal(k) {
            let trailing = !matches!(k, t::STATE | t::ACC_DESCR_OPEN)
                && !(k == t::QUOTE && prev != t::STATE_DESCR && prev != t::NOTE_TEXT);
            if trailing && let Some(to) = out.to.last_mut() {
                *to = (*to).max(e);
            } else if lead.is_none() {
                lead = Some(s);
            }
            prev = k;
            continue;
        }
        let a = a as usize;
        let b = (lexed.view_end[j] as usize).min(last);
        out.kind.push(k);
        out.start.push(s);
        out.end.push(e);
        out.from.push(lead.unwrap_or(s));
        out.to.push(if view.drops.contains(&e) { e + 1 } else { e });
        out.text.push(decode_entities(&view.text[a.min(b)..b]));
        lead = None;
        prev = k;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<(u16, String)> {
        let u: Vec<u16> = src.encode_utf16().collect();
        let tm = terminals(&u, 0, &[]);
        tm.kind.iter().copied().zip(tm.text).collect()
    }

    #[test]
    fn transitions() {
        let k = kinds("stateDiagram-v2\n  [*] --> A : go\n");
        let ks: Vec<u16> = k.iter().map(|x| x.0).collect();
        assert_eq!(
            ks,
            vec![
                t::SD,
                t::EDGE_STATE,
                t::ARROW,
                t::ID,
                t::DESCR,
                kind::NEWLINE,
                t::END_OF_INPUT
            ]
        );
        assert_eq!(k[4].1, ": go");
    }

    #[test]
    fn entities() {
        assert_eq!(
            decode_entities(&"a #quot; #35; #".encode_utf16().collect::<Vec<_>>()),
            "a &quot; &#35; #"
        );
    }
}
