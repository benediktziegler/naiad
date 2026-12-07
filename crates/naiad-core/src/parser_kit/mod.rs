// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/parser-kit/{tokens,chars,view,cursor,
// positions,ast}.ts`. The character classes upstream ported from Pele's `util/chars.ts` and
// `util/unicode.ts` @ 3a2f075.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).

//! Building blocks for hand-written lexers and recursive-descent parsers.
//!
//! Upstream lexers read UTF-16 code units (`charCodeAt`), and some of their rules depend on it
//! (a lone surrogate, the length of an astral character). So the kit works on `&[u16]`: offsets
//! are UTF-16 offsets, and [`Utf16`] maps them back to byte offsets at the boundary.

mod display_text;
mod source_view;
mod unicode;

pub use display_text::display_text;
pub use source_view::{
    DROP, Hole, HoleKind, QUOTE, SourceOffsets, SourceView, SourceViewOptions, cook, first_hole,
    local_offset, source_view,
};

/// The code unit at `i`, or `u32::MAX` past either end (JavaScript's NaN: in no class).
#[inline]
pub fn cu(s: &[u16], i: usize) -> u32 {
    s.get(i).map_or(u32::MAX, |&c| u32::from(c))
}

/// [`cu`] at `i - 1`, or `u32::MAX` when `i` is 0.
#[inline]
pub fn cu_before(s: &[u16], i: usize) -> u32 {
    if i == 0 { u32::MAX } else { cu(s, i - 1) }
}

/// A text as UTF-16 code units, with the byte offset of each.
#[derive(Debug, Clone)]
pub struct Utf16 {
    /// The code units.
    pub units: Vec<u16>,
    bytes: Vec<usize>,
}

impl Utf16 {
    /// `s` as code units.
    pub fn new(s: &str) -> Self {
        let mut units = Vec::with_capacity(s.len());
        let mut bytes = Vec::with_capacity(s.len() + 1);
        for (i, c) in s.char_indices() {
            let mut buf = [0u16; 2];
            for u in c.encode_utf16(&mut buf) {
                units.push(*u);
                bytes.push(i);
            }
        }
        bytes.push(s.len());
        Self { units, bytes }
    }

    /// The byte offset of the code unit at `i` (the end past the last one). An offset inside a
    /// surrogate pair maps to the start of its character.
    pub fn byte(&self, i: usize) -> usize {
        self.bytes[i.min(self.bytes.len() - 1)]
    }

    /// The UTF-16 offset of byte offset `b` (the first code unit at or after it).
    pub fn unit(&self, b: usize) -> usize {
        self.bytes.partition_point(|&x| x < b)
    }

    /// The byte offset of the code unit at `i`, where an offset inside a surrogate pair maps to
    /// the end of its character.
    pub fn byte_ceil(&self, i: usize) -> usize {
        let i = i.min(self.bytes.len() - 1);
        if i > 0 && self.bytes[i] == self.bytes[i - 1] {
            self.bytes[i + 1]
        } else {
            self.bytes[i]
        }
    }

    /// A byte range for the UTF-16 range `[start, end)`, widened to whole characters.
    pub fn range(&self, start: usize, end: usize) -> crate::Range {
        crate::Range::new(self.byte(start), self.byte_ceil(end))
    }
}

/// Code units back to a `String` (a lone surrogate becomes U+FFFD).
pub fn string(s: &[u16]) -> String {
    String::from_utf16_lossy(s)
}

/// Whether core decodes the named reference `&name;` (`entityAt`). A placeholder or `#name;`
/// whose name it cannot decode stays `#name;`, as the author wrote it (D561).
pub fn named_entity_known(name: &[u16]) -> bool {
    crate::text::entity_at(&format!("&{};", String::from_utf16_lossy(name)), 0).is_some()
}

/// Whether `s[at..]` starts with the ASCII text `lit`.
pub fn starts_with(s: &[u16], at: usize, lit: &str) -> bool {
    let b = lit.as_bytes();
    at + b.len() <= s.len()
        && b.iter()
            .enumerate()
            .all(|(k, &c)| s[at + k] == u16::from(c))
}

/// The first offset at or after `from` where the ASCII text `lit` starts.
pub fn index_of(s: &[u16], lit: &str, from: usize) -> Option<usize> {
    let n = lit.len();
    if n == 0 {
        return Some(from.min(s.len()));
    }
    let first = u16::from(lit.as_bytes()[0]);
    let mut i = from;
    while i + n <= s.len() {
        if s[i] == first && starts_with(s, i, lit) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// The first offset at or after `from` holding `c`.
pub fn index_of_unit(s: &[u16], c: u16, from: usize) -> Option<usize> {
    s.get(from..)?
        .iter()
        .position(|&x| x == c)
        .map(|k| from + k)
}

// ---- token kinds and streams -------------------------------------------------------------

/// Token kinds every lexer shares. A diagram's own kinds start at [`FIRST_DIAGRAM_KIND`].
pub mod kind {
    /// End of input: every stream ends with exactly one, zero-width at the source's end.
    pub const EOF: u16 = 0;
    /// A line break: `\n`, `\r\n` or `\r`.
    pub const NEWLINE: u16 = 1;
    /// `%% …` comment (trivia).
    pub const COMMENT: u16 = 2;
    /// `%%{ … }%%` directive (trivia).
    pub const DIRECTIVE: u16 = 3;
    /// Blanks between tokens, when a lexer keeps them (trivia).
    pub const SPACE: u16 = 4;
    /// Input the lexer could not match.
    pub const ERROR: u16 = 5;
}

/// The first kind number a diagram may use.
pub const FIRST_DIAGRAM_KIND: u16 = 16;

/// A set of token kinds (kinds below 128).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KindSet(pub u128);

impl KindSet {
    /// The set of `kinds`.
    pub const fn of(kinds: &[u16]) -> Self {
        let mut bits = 0u128;
        let mut i = 0;
        while i < kinds.len() {
            bits |= 1u128 << kinds[i];
            i += 1;
        }
        Self(bits)
    }

    /// Whether `kind` is in the set.
    #[inline]
    pub const fn has(self, kind: u16) -> bool {
        kind < 128 && (self.0 >> kind) & 1 == 1
    }
}

/// A lexed token stream: parallel arrays of kind, start and end (UTF-16 offsets).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenStream {
    /// Kinds.
    pub kind: Vec<u16>,
    /// Start offsets.
    pub start: Vec<u32>,
    /// End offsets.
    pub end: Vec<u32>,
}

impl TokenStream {
    /// Number of tokens.
    pub fn len(&self) -> usize {
        self.kind.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.kind.is_empty()
    }
}

/// Append-only builder of a [`TokenStream`].
#[derive(Debug, Default)]
pub struct TokenWriter(TokenStream);

impl TokenWriter {
    /// A writer with room for about `capacity` tokens.
    pub fn new(capacity: usize) -> Self {
        let c = capacity.max(4);
        Self(TokenStream {
            kind: Vec::with_capacity(c),
            start: Vec::with_capacity(c),
            end: Vec::with_capacity(c),
        })
    }

    /// Appends a token.
    pub fn push(&mut self, kind: u16, start: usize, end: usize) {
        self.0.kind.push(kind);
        self.0.start.push(start as u32);
        self.0.end.push(end as u32);
    }

    /// Appends the EOF token at `len` and returns the stream.
    pub fn finish(mut self, len: usize) -> TokenStream {
        self.push(kind::EOF, len, len);
        self.0
    }
}

/// The tokens of `stream` whose kind is not in `trivia`, in order.
pub fn significant_tokens(stream: TokenStream, trivia: KindSet) -> TokenStream {
    if !stream.kind.iter().any(|&k| trivia.has(k)) {
        return stream;
    }
    let mut out = TokenStream::default();
    for j in 0..stream.len() {
        if trivia.has(stream.kind[j]) {
            continue;
        }
        out.kind.push(stream.kind[j]);
        out.start.push(stream.start[j]);
        out.end.push(stream.end[j]);
    }
    out
}

/// The index of the first token at or after `i` whose kind is in `boundaries`, or the length.
pub fn skip_to(view: &TokenStream, i: usize, boundaries: KindSet) -> usize {
    let mut j = i;
    while j < view.len() && !boundaries.has(view.kind[j]) {
        j += 1;
    }
    j
}

// ---- character classes -------------------------------------------------------------------

/// A per-lexer ASCII class table: the OR of the flags of the classes holding each character.
#[derive(Debug, Clone, Copy)]
pub struct CharTable([u8; 128]);

impl CharTable {
    /// A table of `classes`: each a flag bit and the ASCII characters in it.
    pub fn new(classes: &[(u8, &str)]) -> Self {
        let mut t = [0u8; 128];
        for (flag, chars) in classes {
            for c in chars.bytes() {
                assert!(c < 128, "CharTable: non-ASCII character");
                t[usize::from(c)] |= flag;
            }
        }
        Self(t)
    }

    /// Whether `c` is ASCII and in any class of `flags`.
    #[inline]
    pub fn has(&self, c: u32, flags: u8) -> bool {
        c < 128 && self.0[c as usize] & flags != 0
    }
}

/// White space as regex `\s` sees it.
#[inline]
pub fn is_space(c: u32) -> bool {
    if c < 128 {
        return c == 32 || (9..=13).contains(&c);
    }
    matches!(
        c,
        0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff
    )
}

/// A line terminator: what regex `.` does not match.
#[inline]
pub fn is_line_end(c: u32) -> bool {
    matches!(c, 10 | 13 | 0x2028 | 0x2029)
}

/// An ASCII digit.
#[inline]
pub fn is_digit(c: u32) -> bool {
    (48..=57).contains(&c)
}

/// A character of regex `\w`.
#[inline]
pub fn is_word(c: u32) -> bool {
    (65..=90).contains(&c) || (97..=122).contains(&c) || is_digit(c) || c == 95
}

/// A non-ASCII letter that v12 flow.jison accepts in ids and text (`UNICODE_TEXT`).
pub fn is_unicode_letter(c: u32) -> bool {
    if !(0xaa..=0xffdc).contains(&c) {
        return false;
    }
    let t = unicode::UNICODE_LETTERS;
    let i = t.partition_point(|&(_, end)| u32::from(end) < c);
    i < t.len() && u32::from(t[i].0) <= c
}

/// The end of the code point at `s[i]`: `i + 2` on a surrogate pair, else `i + 1`.
pub fn code_point_end(s: &[u16], i: usize) -> usize {
    let hi = cu(s, i);
    if !(0xd800..=0xdbff).contains(&hi) {
        return i + 1;
    }
    let lo = cu(s, i + 1);
    if (0xdc00..=0xdfff).contains(&lo) {
        i + 2
    } else {
        i + 1
    }
}

// ---- line numbers ------------------------------------------------------------------------

/// Line table of one text: `\r\n`, `\n` and `\r` each end a line.
#[derive(Debug, Clone)]
pub struct LineIndex {
    starts: Vec<usize>,
    len: usize,
}

impl LineIndex {
    /// The table of `src`.
    pub fn new(src: &[u16]) -> Self {
        let mut starts = vec![0];
        let mut i = 0;
        while i < src.len() {
            let c = src[i];
            if c == 13 && src.get(i + 1) == Some(&10) {
                i += 1;
            }
            if c == 10 || c == 13 {
                starts.push(i + 1);
            }
            i += 1;
        }
        Self {
            starts,
            len: src.len(),
        }
    }

    /// The 0-based line holding `offset` (clamped to the text).
    pub fn line(&self, offset: usize) -> usize {
        let at = offset.min(self.len);
        self.starts.partition_point(|&s| s <= at) - 1
    }
}

// ---- semantic AST ids --------------------------------------------------------------------

/// `name` with `%`, `>`, `@` and `#` percent-encoded, as AST ids write it.
pub fn esc_name(name: &str) -> String {
    if !name.contains(['%', '>', '@', '#']) {
        return name.to_owned();
    }
    let mut out = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        match c {
            '%' => out.push_str("%25"),
            '>' => out.push_str("%3E"),
            '@' => out.push_str("%40"),
            '#' => out.push_str("%23"),
            c => out.push(c),
        }
    }
    out
}

/// `n:<name>`: the id of a node's first mention, which is also its vertex's id.
pub fn node_id(name: &str) -> String {
    format!("n:{}", esc_name(name))
}

/// Hands out the semantic AST ids of one parse (`data-ast` in the SVG).
#[derive(Debug, Default)]
pub struct AstIds {
    nodes: std::collections::HashMap<String, usize>,
    edges: std::collections::HashMap<(String, String), usize>,
    subgraphs: std::collections::HashMap<String, usize>,
    statements: std::collections::HashMap<String, usize>,
}

impl AstIds {
    /// `n:<name>`, then `n:<name>@2`, `@3`, … for later mentions.
    pub fn node(&mut self, name: &str) -> String {
        let n = self.nodes.entry(name.to_owned()).or_default();
        *n += 1;
        let id = node_id(name);
        if *n == 1 { id } else { format!("{id}@{n}") }
    }

    /// `e:<from>><to>`, then `#2`, `#3`, … for parallel edges.
    pub fn edge(&mut self, from: &str, to: &str) -> String {
        let n = self
            .edges
            .entry((from.to_owned(), to.to_owned()))
            .or_default();
        *n += 1;
        let id = format!("e:{}>{}", esc_name(from), esc_name(to));
        if *n == 1 { id } else { format!("{id}#{n}") }
    }

    /// `s:<id>`, then `@2`, … if the same subgraph id is opened again.
    pub fn subgraph(&mut self, name: &str) -> String {
        let n = self.subgraphs.entry(name.to_owned()).or_default();
        *n += 1;
        let id = format!("s:{}", esc_name(name));
        if *n == 1 { id } else { format!("{id}@{n}") }
    }

    /// `<kind>:<n>`: the 1-based ordinal among the statements of `kind` with no user name.
    pub fn statement(&mut self, kind: &str) -> String {
        let n = self.statements.entry(kind.to_owned()).or_default();
        *n += 1;
        format!("{kind}:{n}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_offsets() {
        let u = Utf16::new("a😀é");
        assert_eq!(u.units.len(), 4);
        assert_eq!(u.byte(1), 1);
        assert_eq!(u.byte(3), 5);
        assert_eq!(u.byte(4), 7);
        assert_eq!(u.unit(5), 3);
    }

    #[test]
    fn classes() {
        assert!(is_unicode_letter(u32::from('é')));
        assert!(is_unicode_letter(0xaa));
        assert!(!is_unicode_letter(0xab));
        assert!(!is_unicode_letter(u32::MAX));
        assert!(is_space(0x3000) && !is_space(u32::MAX));
        assert_eq!(code_point_end(&Utf16::new("😀").units, 0), 2);
    }

    #[test]
    fn ast_ids() {
        let mut ids = AstIds::default();
        assert_eq!(ids.edge("A", "B"), "e:A>B");
        assert_eq!(ids.edge("A", "B"), "e:A>B#2");
        assert_eq!(ids.subgraph("x>y"), "s:x%3Ey");
        assert_eq!(node_id("a@b"), "n:a%40b");
    }
}
