// Ported from @mermaid-js/diagram-c4 13.0.0-alpha.4, `src/parser/lexer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! C4 lexer: a state machine mirroring the start conditions and rule order of v12's
//! `c4Diagram.jison`. It lexes the text v12 lexed (comments and directives cut out, line breaks
//! as LF, tag quotes as `'`, each `#name;` entity as a placeholder no rule stops at) and maps
//! each token back to its range in the source. Offsets are UTF-16.
//!
//! jison facts it reproduces: the first rule in order wins; every keyword ends in `\b`; the four
//! `.*direction\s+(TB|BT|RL|LR)[^\n]*` rules come first; `\s*(\r?\n)+` takes the blanks before
//! the last line break of a blank run; the macro states have no blank rule. Where no rule
//! matches, a one-unit error token, and lexing goes on in the same state, except at a line break
//! in a macro's states: a zero-width error there leaves them. The `direction` rules are looked
//! up once per line, so every scan is linear.

use naiad_core::parser_kit::{
    HoleKind, QUOTE, SourceOffsets, SourceView, TokenStream, TokenWriter, cu, first_hole, is_space,
    is_word, kind, local_offset, starts_with,
};

use crate::tokens as t;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum S {
    Initial,
    Macro,
    Attribute,
    String,
    StringKv,
    StringKvKey,
    StringKvValue,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
}

const LF: u16 = 10;
const CR: u16 = 13;
const SPACE: u32 = 32;
const DQUOTE: u32 = b'"' as u32;
const DOLLAR: u32 = b'$' as u32;
const COLON: u32 = b':' as u32;
const COMMA: u32 = b',' as u32;
const EQUALS: u32 = b'=' as u32;
const SEMI: u32 = b';' as u32;
const PERCENT: u32 = b'%' as u32;
const LPAREN: u32 = b'(' as u32;
const RPAREN: u32 = b')' as u32;
const LBRACE: u32 = b'{' as u32;
const RBRACE: u32 = b'}' as u32;
const LOWER_T: u32 = b't' as u32;
const LOWER_A: u32 = b'a' as u32;

/// The four `direction` rules, in order.
const DIRECTIONS: [(&str, u16); 4] = [
    ("TB", t::DIRECTION_TB),
    ("BT", t::DIRECTION_BT),
    ("RL", t::DIRECTION_RL),
    ("LR", t::DIRECTION_LR),
];
const DIRECTION: &str = "direction";

/// `title\s[^#\n;]+` and `accDescription\s[^#\n;]+`, in order.
const TITLES: [(&str, u16); 2] = [("title", t::TITLE), ("accDescription", t::ACC_DESCRIPTION)];

/// Stands for the `#` of an entity v12 encoded.
const ENTITY: u16 = 0xfb02;
/// Stands for the entity's `;`.
const ENTITY_END: u16 = 0x00b6;

/// The token each state's rules give on the empty text at the end.
fn end_kind(state: S) -> Option<u16> {
    Some(match state {
        S::Initial => t::EOF,
        S::Macro => t::EOF_IN_STRUCT,
        S::String => t::STR,
        S::AccTitle => t::ACC_TITLE_VALUE,
        S::AccDescr => t::ACC_DESCR_VALUE,
        S::AccDescrMultiline => t::ACC_DESCR_BLOCK_VALUE,
        _ => return None,
    })
}

/// Lexes the C4 body `src[from…]`; `view` is its source view.
pub fn lex(src: &[u16], from: usize, view: &SourceView) -> TokenStream {
    let mut lexer = C4Lexer::new(src, from, view);
    lexer.go();
    let len = lexer.src.len();
    lexer.w.finish(len)
}

/// Whether `c` is a word character (`\w`, ASCII).
fn word_unit(c: u16) -> bool {
    is_word(u32::from(c))
}

/// The view's text as v12's lexer read it, of the same length: tag quotes v12 turned into `'`
/// are `'`, and the `#` and `;` of each `#name;` entity are [`ENTITY`] and [`ENTITY_END`].
fn rewritten(view: &SourceView, offsets: &mut Option<SourceOffsets<'_>>) -> Vec<u16> {
    let mut out = view.text.clone();
    let n = out.len();
    let mut i = 0;
    while i < n {
        if out[i] == b'#' as u16 {
            let mut j = i + 1;
            while j < n && word_unit(out[j]) {
                j += 1;
            }
            if j > i + 1 && j < n && out[j] == b';' as u16 {
                out[i] = ENTITY;
                out[j] = ENTITY_END;
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    if let Some(mask) = view.mask.as_ref() {
        for (q, c) in out.iter_mut().enumerate() {
            if *c != b'"' as u16 {
                continue;
            }
            let s = match offsets.as_mut() {
                Some(o) => o.source(q),
                None => q,
            };
            if mask.get(s).is_some_and(|&b| b & QUOTE != 0) {
                *c = b'\'' as u16;
            }
        }
    }
    out
}

struct C4Lexer<'a> {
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
    /// The last quote search: where it started and the quote (or the end) it found. No `"`
    /// lies between the two, so a later search from inside that stretch reuses the answer;
    /// without it, a line of unclosed strings each scans to the end of the text.
    quote: std::cell::Cell<(usize, usize)>,
}

impl<'a> C4Lexer<'a> {
    fn new(src: &'a [u16], from: usize, view: &'a SourceView) -> Self {
        let mut offsets = view.runs.as_deref().map(|r| SourceOffsets::new(r, 0));
        let start = local_offset(view, from);
        let raw = rewritten(view, &mut offsets);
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
            quote: std::cell::Cell::new((usize::MAX, 0)),
        };
        let (mut text, at) = lexer.v12_text(&raw, start);
        lexer.at = at;
        lexer.len = text.len();
        text.push(LF);
        lexer.n = text.len();
        lexer.text = text;
        lexer.w = TokenWriter::new((lexer.len.saturating_sub(start) / 5) + 8);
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
            out.push(LF);
            if q >= start && raw.get(q + 1) == Some(&LF) && self.adjacent(q) {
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

    #[inline]
    fn ch(&self, i: usize) -> u32 {
        cu(&self.text, i)
    }

    fn go(&mut self) {
        // v12 trimmed leading blanks before lexing.
        let start = self.p;
        while self.p < self.len && is_space(self.ch(self.p)) {
            self.p += 1;
        }
        if self.p > start {
            let p = self.p;
            self.emit(kind::SPACE, start, p);
        }
        while self.p < self.n {
            let c = self.ch(self.p);
            self.step(c);
        }
        if let Some(k) = end_kind(self.state) {
            let len = self.len;
            self.emit(k, len, len);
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

    /// Writes the token `text[p, end)` and enters `state` (jison `begin`).
    fn begin(&mut self, k: u16, end: usize, state: S) {
        self.emit(k, self.p, end);
        self.stack.push(self.state);
        self.state = state;
    }

    /// jison `popState`: the state below; the bottom one stays.
    fn pop_state(&mut self) {
        self.state = self.stack.pop().unwrap_or(S::Initial);
    }

    /// Writes the token `text[p, end)` and leaves the current state.
    fn pop(&mut self, k: u16, end: usize) {
        self.emit(k, self.p, end);
        self.pop_state();
    }

    // --- scans ------------------------------------------------------------------------------

    /// The end of the run of `\s` from `q`.
    fn blanks(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && is_space(self.ch(j)) {
            j += 1;
        }
        j
    }

    /// The end of the run of U+0020 from `q`.
    fn spaces(&self, q: usize) -> usize {
        let mut j = q;
        while self.ch(j) == SPACE {
            j += 1;
        }
        j
    }

    fn find_opt(&self, c: u16, q: usize) -> Option<usize> {
        self.text
            .get(q..)
            .and_then(|s| s.iter().position(|&x| x == c))
            .map(|i| q + i)
    }

    /// The first `c` at or after `q`, or the end of the text.
    fn find(&self, c: u16, q: usize) -> usize {
        self.find_opt(c, q).unwrap_or(self.n)
    }

    /// [`find`](Self::find) for `"`, reusing the last search when `q` lies within it.
    fn find_quote(&self, q: usize) -> usize {
        let (from, at) = self.quote.get();
        if from <= q && q <= at {
            return at;
        }
        let at = self.find(b'"' as u16, q);
        self.quote.set((q, at));
        at
    }

    /// The end of the run of `[\t ]` from `q`.
    fn tabs(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && (self.ch(j) == SPACE || self.ch(j) == u32::from(b'\t')) {
            j += 1;
        }
        j
    }

    /// `direction[ \t]+(TB|BT|RL|LR)\b` at `p` (its first unit `c`): emits the token and says
    /// so. Only a token that starts with the word is one, so a label that holds it stays text.
    fn direction_token(&mut self, c: u32, p: usize) -> bool {
        if c != u32::from(b'd') || !starts_with(&self.text, p, DIRECTION) {
            return false;
        }
        let value = self.tabs(p + DIRECTION.len());
        if value == p + DIRECTION.len() || word_unit(self.text.get(value + 2).copied().unwrap_or(0))
        {
            return false;
        }
        let Some(&(_, k)) = DIRECTIONS
            .iter()
            .find(|(name, _)| starts_with(&self.text, value, name))
        else {
            return false;
        };
        self.emit(k, p, value + 2);
        true
    }

    /// The end of the text a quoted value takes, `[^"]*` from `q` (`end`, the next quote or the
    /// end of the text), unless a line in it starts a statement: that is where an unclosed
    /// string stops, at the line break before it.
    fn string_end(&self, q: usize, end: usize) -> usize {
        let mut l = self.find_opt(LF, q);
        while let Some(at) = l {
            if at >= end {
                break;
            }
            if self.starts_macro(at + 1) {
                return at;
            }
            l = self.find_opt(LF, at + 1);
        }
        end
    }

    /// Whether a macro's name and its `(` follow the blanks at `q`.
    fn starts_macro(&self, q: usize) -> bool {
        let s = self.tabs(q);
        let mut e = s;
        while e <= s + t::KEYWORD_MAX && e < self.n && is_word(self.ch(e)) {
            e += 1;
        }
        let word: String = self.text[s..e].iter().map(|&u| u as u8 as char).collect();
        t::keyword(&word).is_some_and(|k| !t::is_header(k)) && self.ch(e) == LPAREN
    }

    /// A line break ended the arguments: the macro stays open, for the parser to report.
    fn leave_arguments(&mut self) {
        self.stack.clear();
        self.state = S::Initial;
    }

    /// The end of `[^\n;]+` from `q`.
    fn title_text(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n {
            let c = self.ch(j);
            if c == u32::from(LF) || c == SEMI {
                break;
            }
            j += 1;
        }
        j
    }

    // --- states -----------------------------------------------------------------------------

    fn step(&mut self, c: u32) {
        match self.state {
            S::Initial => self.initial(c),
            S::Macro => self.macro_(c),
            S::Attribute => self.attribute(c),
            S::String => self.string(c),
            S::StringKv => {
                let e = self.find(b'=' as u16, self.p);
                self.begin(t::STR_KEY, e, S::StringKvKey);
            }
            S::StringKvKey => self.string_kv_key(c),
            S::StringKvValue => self.string_kv_value(c),
            S::AccTitle => {
                let e = self.find(LF, self.p);
                self.pop(t::ACC_TITLE_VALUE, e);
            }
            S::AccDescr => {
                let e = self.find(LF, self.p);
                self.pop(t::ACC_DESCR_VALUE, e);
            }
            S::AccDescrMultiline => self.acc_descr_multiline(c),
        }
    }

    fn initial(&mut self, c: u32) {
        let p = self.p;
        // `direction[ \t]+(TB|BT|RL|LR)\b`, before every other rule.
        if self.direction_token(c, p) {
            return;
        }
        if (c == LOWER_T || c == LOWER_A) && self.title(p) {
            return;
        }
        if starts_with(&self.text, p, "acc") && self.accessibility(p) {
            return;
        }
        if c == PERCENT && self.ch(p + 1) == PERCENT {
            let e = self.find(LF, p + 2);
            self.emit(kind::COMMENT, p, e);
            return;
        }
        if is_space(c) {
            let b = self.blanks(p);
            let mut l = b;
            while l > p && self.text[l - 1] != LF {
                l -= 1;
            }
            if l > p {
                self.emit(kind::NEWLINE, p, l);
            } else {
                self.emit(kind::SPACE, p, b);
            }
            return;
        }
        if is_word(c) {
            let mut e = p + 1;
            while e < self.n && e <= p + t::KEYWORD_MAX && is_word(self.ch(e)) {
                e += 1;
            }
            let word: String = self.text[p..e].iter().map(|&u| u as u8 as char).collect();
            if let Some(k) = t::keyword(&word) {
                if t::is_header(k) {
                    self.emit(k, p, e);
                } else {
                    self.begin(k, e, S::Macro);
                }
                return;
            }
        }
        if c == LBRACE {
            self.emit(t::LBRACE, p, p + 1);
        } else if c == RBRACE {
            self.emit(t::RBRACE, p, p + 1);
        } else {
            self.emit(kind::ERROR, p, p + 1);
        }
    }

    /// The `title` and `accDescription` rules at `p`; whether one matched.
    fn title(&mut self, p: usize) -> bool {
        for (word, k) in TITLES {
            let q = p + word.len();
            let at = starts_with(&self.text, p, word);
            if k == t::TITLE && at && self.ch(q) == u32::from(LF) {
                self.emit(k, p, q);
                return true;
            }
            if at && is_space(self.ch(q)) {
                let e = self.title_text(q + 1);
                if e > q + 1 {
                    self.emit(k, p, e);
                    return true;
                }
            }
        }
        false
    }

    /// The `accTitle` and `accDescr` rules at `p`; whether one matched.
    fn accessibility(&mut self, p: usize) -> bool {
        let title = starts_with(&self.text, p, "accTitle");
        if !title && !starts_with(&self.text, p, "accDescr") {
            return false;
        }
        let b = self.blanks(p + "accTitle".len());
        let c = self.ch(b);
        if c == COLON {
            let e = self.blanks(b + 1);
            if title {
                self.begin(t::ACC_TITLE, e, S::AccTitle);
            } else {
                self.begin(t::ACC_DESCR, e, S::AccDescr);
            }
            return true;
        }
        if c == LBRACE && !title {
            let e = self.blanks(b + 1);
            self.begin(t::ACC_DESCR_BLOCK_START, e, S::AccDescrMultiline);
            return true;
        }
        false
    }

    /// `(` (with blanks and `,`: an empty first argument) opens the arguments; `)` closes.
    fn macro_(&mut self, c: u32) {
        let p = self.p;
        if c == LPAREN {
            let e = self.spaces(p + 1);
            if self.ch(e) == COMMA {
                self.begin(t::ATTRIBUTE_EMPTY, e + 1, S::Attribute);
            } else {
                self.begin(t::ARGS_OPEN, p + 1, S::Attribute);
            }
            return;
        }
        if c == RPAREN {
            self.close();
        } else {
            self.error(c);
        }
    }

    /// No rule matches at `p`: a one-unit error, lexing on in the same state. At a line break
    /// the error is zero-width and the macro's states are left.
    fn error(&mut self, c: u32) {
        let p = self.p;
        if c != u32::from(LF) {
            self.emit(kind::ERROR, p, p + 1);
            return;
        }
        self.emit(kind::ERROR, p, p);
        self.leave_arguments();
    }

    /// `)` in a macro state or the arguments: jison pops two states.
    fn close(&mut self) {
        self.pop(t::ARGS_CLOSE, self.p + 1);
        self.pop_state();
    }

    fn attribute(&mut self, c: u32) {
        let p = self.p;
        if c == RPAREN {
            self.close();
            return;
        }
        if c == COMMA {
            if self.ch(p + 1) == COMMA {
                self.emit(t::ATTRIBUTE_EMPTY, p, p + 2);
            } else {
                self.emit(t::COMMA, p, p + 1);
            }
            return;
        }
        // `[ \t]*""`, `[ \t]*"`, `[ ]*\$`.
        let q = self.tabs(p);
        if self.ch(q) == DQUOTE {
            if self.ch(q + 1) == DQUOTE {
                self.emit(t::ATTRIBUTE_EMPTY, p, q + 2);
            } else {
                self.begin(t::QUOTE_OPEN, q + 1, S::String);
            }
            return;
        }
        let e = self.spaces(p);
        if self.ch(e) == DOLLAR {
            self.begin(t::KEY_START, e + 1, S::StringKv);
            return;
        }
        if c == u32::from(LF) {
            self.leave_arguments();
            return;
        }
        let e = self.unquoted(p);
        self.emit(t::STR, p, e);
    }

    /// The end of `[^,)\n]+` from `p` (at least one past `p`).
    fn unquoted(&self, p: usize) -> usize {
        let mut j = p + 1;
        while j < self.n {
            let c = self.ch(j);
            if c == COMMA || c == RPAREN || c == u32::from(LF) {
                break;
            }
            j += 1;
        }
        j
    }

    /// `"` closes; `[^"]*` is the text, line breaks included, up to the line break before a
    /// line that starts a statement; the arguments end there, open.
    fn string(&mut self, c: u32) {
        if c == DQUOTE {
            self.pop(t::QUOTE_CLOSE, self.p + 1);
            return;
        }
        let end = self.string_end(self.p, self.find_quote(self.p));
        if end > self.p {
            self.emit(t::STR, self.p, end);
        }
        if self.ch(end) == u32::from(LF) {
            self.leave_arguments();
        }
    }

    /// `=[ ]*"` opens the value.
    fn string_kv_key(&mut self, c: u32) {
        let p = self.p;
        let e = if c == EQUALS { self.spaces(p + 1) } else { p };
        if c == EQUALS && self.ch(e) == DQUOTE {
            self.emit(t::KEY_EQUALS, p, e + 1);
            self.state = S::StringKvValue;
            return;
        }
        self.error(c);
    }

    /// `[^"]+` is the value; `"` closes it and the named argument (two pops).
    fn string_kv_value(&mut self, c: u32) {
        if c == DQUOTE {
            self.pop(t::VALUE_CLOSE, self.p + 1);
            self.pop_state();
        } else {
            let end = self.string_end(self.p, self.find_quote(self.p));
            if end > self.p {
                self.emit(t::STR_VALUE, self.p, end);
            }
            if self.ch(end) == u32::from(LF) {
                self.leave_arguments();
            }
        }
    }

    /// `}` closes; `[^\}]*` is the text, line breaks included.
    fn acc_descr_multiline(&mut self, c: u32) {
        if c == RBRACE {
            self.pop(t::ACC_DESCR_BLOCK_END, self.p + 1);
        } else {
            let e = self.find(b'}' as u16, self.p);
            self.emit(t::ACC_DESCR_BLOCK_VALUE, self.p, e);
        }
    }
}
