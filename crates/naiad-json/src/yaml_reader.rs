// Ported from @mermaid-js/core 13.0.0-beta.5, `src/preprocess/{yaml,yaml-text,yaml-scalar,
// yaml-nodes}.ts` (the reader's tree mode), and from @mermaid-js/diagram-json 13.0.0-beta.5,
// `src/parser/yaml-reader/{reader,nodes}.ts` (anchors, aliases and duplicate keys).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Upstream ported the reader from Pele's `src/util/yaml.ts` @ 3a2f075.
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).

//! The YAML reader of YAML diagrams: core's YAML subset reader in its editor tree mode, as the
//! diagram configures it (`tree: true, anchors: true, duplicateKeys: true`, D871).
//!
//! It reads UTF-16 code units, as upstream does, so every offset is a UTF-16 offset into the
//! source. Besides the values it builds a tree of nodes with a range for every key and value,
//! and it keeps reading after an error: per entry in block collections and in a root flow
//! document. `&anchor` and `*alias` are resolved (an alias node points at its anchor's node), a
//! repeated mapping key is kept with a `YAML_DUPLICATE_KEY` warning, and tags (`!`) are errors.
//!
//! naiad-core's front matter reader is the same subset without tree mode; this one is kept
//! apart so the front matter path stays as it is.

use std::collections::{HashMap, HashSet};

use naiad_core::Severity;
use naiad_core::parser_kit::is_space as re_space;

use crate::model::Span;

/// Maximum nesting of collections. Deeper input is an error instead of a stack overflow.
pub const MAX_YAML_DEPTH: usize = 64;

const END_EXPECTED: &str = "end of the stream or a document separator is expected";
const DUP_ANCHOR: &str = "duplication of an anchor property";
const ALIAS_PROPS: &str = "alias node should not have any properties";

const SP: u16 = b' ' as u16;
const TAB: u16 = b'\t' as u16;
const LF: u16 = b'\n' as u16;
const CR: u16 = b'\r' as u16;

/// Index of a node in [`YamlDocument::nodes`].
pub type NodeId = usize;

/// How a scalar is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalarStyle {
    Plain,
    Double,
    Single,
    Literal,
    Folded,
}

/// A scalar's value.
#[derive(Debug, Clone, PartialEq)]
pub enum Scalar {
    Null,
    Bool(bool),
    Number(f64),
    String(Vec<u16>),
}

/// A key of a mapping node; `value` is missing when the entry failed after its key.
#[derive(Debug, Clone)]
pub struct Pair {
    pub key: Vec<u16>,
    pub key_range: Span,
    pub value: Option<NodeId>,
}

/// What a node is.
#[derive(Debug, Clone)]
pub enum NodeKind {
    Scalar { value: Scalar, style: ScalarStyle },
    Map { pairs: Vec<Pair> },
    Seq { items: Vec<NodeId> },
    Alias { name: Vec<u16>, target: NodeId },
}

/// A node of the tree.
#[derive(Debug, Clone)]
pub struct Node {
    pub kind: NodeKind,
    pub range: Span,
}

/// A diagnostic of the read, in UTF-16 offsets.
#[derive(Debug, Clone)]
pub struct YamlDiagnostic {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    pub range: Span,
}

/// What [`parse_yaml_document`] read.
#[derive(Debug, Clone)]
pub struct YamlDocument {
    /// The root node, if the read got one.
    pub root: Option<NodeId>,
    pub nodes: Vec<Node>,
    /// Sorted by start after a read that kept going; a read that stopped ends with its error.
    pub diagnostics: Vec<YamlDiagnostic>,
}

// ---- values --------------------------------------------------------------------------------

/// A value as the reader returns it. Collections live in the reader's arenas, so an alias is
/// the same collection (cycles included), as upstream's object references are.
#[derive(Debug, Clone)]
enum V {
    Null,
    Bool(bool),
    Num(f64),
    Str(Vec<u16>),
    Seq(usize),
    Map(usize),
}

struct YErr {
    code: &'static str,
    message: String,
    start: usize,
    end: usize,
}

type R<T> = Result<T, YErr>;

// ---- text helpers (yaml-text.ts) -------------------------------------------------------------

fn ch(s: &[u16], i: usize) -> Option<u16> {
    s.get(i).copied()
}

fn is(s: &[u16], i: usize, c: u8) -> bool {
    ch(s, i) == Some(u16::from(c))
}

fn is_space_or_break(c: Option<u16>) -> bool {
    matches!(c, Some(SP | TAB | LF | CR))
}

fn js_space(c: u16) -> bool {
    re_space(u32::from(c))
}

fn trim_start(s: &[u16]) -> &[u16] {
    let k = s.iter().position(|&c| !js_space(c)).unwrap_or(s.len());
    &s[k..]
}

fn trim_end(s: &[u16]) -> &[u16] {
    let k = s.iter().rposition(|&c| !js_space(c)).map_or(0, |k| k + 1);
    &s[..k]
}

fn trim(s: &[u16]) -> &[u16] {
    trim_end(trim_start(s))
}

fn leading(s: &[u16]) -> usize {
    s.len() - trim_start(s).len()
}

fn starts(s: &[u16], lit: &str) -> bool {
    lit.len() <= s.len() && lit.bytes().zip(s).all(|(a, &b)| u16::from(a) == b)
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn lossy(s: &[u16]) -> String {
    String::from_utf16_lossy(s)
}

fn is_seq_item(line: &[u16]) -> bool {
    (line.len() == 1 && line[0] == u16::from(b'-')) || starts(line, "- ")
}

/// The end of the line at `at`: the offset of its `\n` or `\r`, or the text's end.
pub(crate) fn line_end(s: &[u16], at: usize) -> usize {
    let mut i = at;
    while i < s.len() && s[i] != LF && s[i] != CR {
        i += 1;
    }
    i
}

/// The length of the line break at `at` (0 when there is none).
pub(crate) fn newline_at(s: &[u16], at: usize) -> usize {
    match ch(s, at) {
        Some(LF) => 1,
        Some(CR) if ch(s, at + 1) == Some(LF) => 2,
        Some(CR) => 1,
        _ => 0,
    }
}

fn lf(text: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i] == CR {
            out.push(LF);
            if ch(text, i + 1) == Some(LF) {
                i += 1;
            }
        } else {
            out.push(text[i]);
        }
        i += 1;
    }
    out
}

/// `[\s#:,[\]{}&*!|>'"%@`]`.
fn key_start(c: u16) -> bool {
    js_space(c) || u8::try_from(c).is_ok_and(|b| b"#:,[]{}&*!|>'\"%@`".contains(&b))
}

/// `key: rest` at the start of a line: the raw key's length and the offset where the value
/// starts.
pub(crate) fn split_key(line: &[u16]) -> Option<(usize, usize)> {
    let first = ch(line, 0)?;
    let end;
    let mut colon;
    if first == u16::from(b'"') || first == u16::from(b'\'') {
        let mut i = 1;
        loop {
            if i >= line.len() {
                return None;
            }
            let c = line[i];
            if first == u16::from(b'"') && c == u16::from(b'\\') {
                i += 2;
            } else if c == first {
                if first == u16::from(b'"') || !is(line, i + 1, b'\'') {
                    break;
                }
                i += 2;
            } else {
                i += 1;
            }
        }
        end = i + 1;
        colon = end;
        while is_space_or_break(ch(line, colon)) {
            colon += 1;
        }
        if !is(line, colon, b':') {
            return None;
        }
    } else {
        let indicator = matches!(first, 0x2d | 0x3f | 0x3a); // - ? :
        if !indicator && key_start(first) {
            return None;
        }
        if indicator
            && (line.len() < 2
                || is_space_or_break(ch(line, 1))
                || is(line, 1, b':')
                || is(line, 1, b'#'))
        {
            return None;
        }
        colon = 1;
        while colon < line.len() {
            let c = line[colon];
            if c == u16::from(b':')
                && (colon + 1 >= line.len() || is_space_or_break(ch(line, colon + 1)))
            {
                break;
            }
            if c == u16::from(b'#') && is_space_or_break(ch(line, colon - 1)) {
                return None;
            }
            colon += 1;
        }
        if !is(line, colon, b':') {
            return None;
        }
        let mut e = colon;
        while e > 0 && is_space_or_break(ch(line, e - 1)) {
            e -= 1;
        }
        end = e;
    }
    let mut length = colon + 1;
    if length < line.len() && !is_space_or_break(ch(line, length)) {
        return None;
    }
    while is_space_or_break(ch(line, length)) {
        length += 1;
    }
    Some((end, length))
}

/// Folds the line breaks of a scalar: blanks around a break go, one break becomes a space, and
/// each further break stays.
fn fold(raw: &[u16]) -> Vec<u16> {
    let text = lf(raw);
    if !text.contains(&LF) {
        return text;
    }
    let lines: Vec<&[u16]> = text.split(|&c| c == LF).collect();
    let last = lines.len() - 1;
    let mut joined: Vec<u16> = Vec::with_capacity(text.len());
    for (i, line) in lines.iter().enumerate() {
        let mut from = 0;
        let mut to = line.len();
        if i > 0 {
            while from < to && (line[from] == SP || line[from] == TAB) {
                from += 1;
            }
        }
        if i < last {
            while to > from && (line[to - 1] == SP || line[to - 1] == TAB) {
                to -= 1;
            }
        }
        if i > 0 {
            joined.push(LF);
        }
        joined.extend_from_slice(&line[from..to]);
    }
    let mut out = Vec::with_capacity(joined.len());
    let mut run = 0;
    let flush = |out: &mut Vec<u16>, run: usize| match run {
        0 => {}
        1 => out.push(SP),
        n => out.extend(std::iter::repeat_n(LF, n - 1)),
    };
    for &c in &joined {
        if c == LF {
            run += 1;
            continue;
        }
        flush(&mut out, run);
        run = 0;
        out.push(c);
    }
    flush(&mut out, run);
    out
}

pub(crate) fn strip_comment(s: &[u16]) -> &[u16] {
    let mut quote = 0u16;
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if quote != 0 {
            if c == u16::from(b'\\') && quote == u16::from(b'"') {
                i += 1;
            } else if c == quote {
                quote = 0;
            }
        } else if c == u16::from(b'"') || c == u16::from(b'\'') {
            quote = c;
        } else if c == u16::from(b'#') && (i == 0 || s[i - 1] == SP || s[i - 1] == TAB) {
            return &s[..i];
        }
        i += 1;
    }
    s
}

fn mapping_indicator(s: &[u16], value: bool) -> Option<usize> {
    if value && matches!(ch(s, 0), Some(0x22 | 0x27 | 0x7b | 0x5b)) {
        return None;
    }
    (0..s.len())
        .find(|&i| s[i] == u16::from(b':') && (i + 1 == s.len() || is_space_or_break(ch(s, i + 1))))
}

/// The first unit in `[start, end)` js-yaml refuses as non-printable, if any.
fn non_printable(src: &[u16], start: usize, end: usize) -> Option<usize> {
    let mut i = start;
    while i < end {
        let c = src[i];
        if c < 0x20 {
            if c != TAB && c != LF && c != CR {
                return Some(i);
            }
        } else if (0x7f..=0x9f).contains(&c) {
            if c != 0x85 {
                return Some(i);
            }
        } else if c == 0xfffe || c == 0xffff {
            return Some(i);
        } else if (0xd800..=0xdbff).contains(&c) {
            let next = if i + 1 < end { src[i + 1] } else { 0 };
            if !(0xdc00..=0xdfff).contains(&next) {
                return Some(i);
            }
            i += 1;
        } else if (0xdc00..=0xdfff).contains(&c) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// The offset after the quoted value opening at `at`, or `None` when it is not closed before
/// `limit`.
fn quoted_end(s: &[u16], at: usize, limit: usize) -> Option<usize> {
    let q = s[at];
    let mut i = at + 1;
    while i < limit {
        // A backslash escape in double quotes, or `''` in single quotes, skips a unit.
        let escaped = (q == u16::from(b'"') && s[i] == u16::from(b'\\'))
            || (s[i] == q && q == u16::from(b'\'') && ch(s, i + 1) == Some(q));
        if escaped {
            i += 1;
        } else if s[i] == q {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

fn space_before(s: &[u16], pos: usize) -> bool {
    pos > 0 && js_space(s[pos - 1])
}

/// Where a flow collection's read goes on after an error at `pos`: the next `,` or closing
/// bracket outside nested collections and quotes.
fn flow_resync(s: &[u16], mut pos: usize, limit: usize, start: usize) -> usize {
    let mut depth = 0usize;
    while pos < limit {
        let c = s[pos];
        if c == u16::from(b'"') || c == u16::from(b'\'') {
            if let Some(end) = quoted_end(s, pos, limit) {
                pos = end - 1;
            }
        } else if c == u16::from(b'#') && (pos == start || space_before(s, pos)) {
            pos = line_end(s, pos).min(limit) - 1;
        } else if c == u16::from(b'{') || c == u16::from(b'[') {
            depth += 1;
        } else if c == u16::from(b'}') || c == u16::from(b']') {
            if depth == 0 {
                return pos;
            }
            depth -= 1;
        } else if c == u16::from(b',') && depth == 0 {
            return pos;
        }
        pos += 1;
    }
    limit
}

fn trim_back(s: &[u16], mut end: usize, floor: usize) -> usize {
    while end > floor && is_space_or_break(ch(s, end - 1)) {
        end -= 1;
    }
    end
}

/// `^[|>][-+0-9]*\s*(?:#.*)?$`.
fn is_block_header(rest: &[u16]) -> bool {
    if !matches!(ch(rest, 0), Some(0x7c | 0x3e)) {
        return false;
    }
    let mut i = 1;
    while i < rest.len() && (rest[i] == 0x2d || rest[i] == 0x2b || (0x30..=0x39).contains(&rest[i]))
    {
        i += 1;
    }
    let tail = trim_start(&rest[i..]);
    tail.is_empty()
        || (tail[0] == u16::from(b'#')
            && !tail.iter().any(|&c| matches!(c, LF | CR | 0x2028 | 0x2029)))
}

// ---- scalars (yaml-scalar.ts) ----------------------------------------------------------------

/// The number a plain scalar spells (YAML 1.2 core schema ints, floats, .inf, .nan), if any.
fn plain_number(s: &[u16]) -> Option<f64> {
    if !s.iter().all(|&c| c < 0x80) {
        return None;
    }
    let s = lossy(s);
    let (sign, body) = match s.as_bytes().first() {
        Some(b'-' | b'+') => (s.as_bytes()[0], &s[1..]),
        _ => (b'+', s.as_str()),
    };
    let all = |t: &str, ok: fn(u8) -> bool| !t.is_empty() && t.bytes().all(ok);
    let int = body == "0"
        || (body
            .as_bytes()
            .first()
            .is_some_and(|c| (b'1'..=b'9').contains(c))
            && all(body, |c| c.is_ascii_digit()));
    if int || is_float(body) {
        return Some(naiad_core::jsnum::parse_number(&s));
    }
    let radix = |prefix: &str, ok: fn(u8) -> bool| -> Option<f64> {
        let rest = body.strip_prefix(prefix)?;
        if !all(rest, ok) {
            return None;
        }
        let v = naiad_core::jsnum::parse_number(body);
        Some(if sign == b'-' { -v } else { v })
    };
    if let Some(v) = radix("0x", |c| c.is_ascii_hexdigit())
        .or_else(|| radix("0o", |c| (b'0'..=b'7').contains(&c)))
        .or_else(|| radix("0b", |c| c == b'0' || c == b'1'))
    {
        return Some(v);
    }
    if matches!(body, ".inf" | ".Inf" | ".INF") {
        return Some(if sign == b'-' {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        });
    }
    if matches!(s.as_str(), ".nan" | ".NaN" | ".NAN") {
        return Some(f64::NAN);
    }
    None
}

/// `(?:[0-9][0-9]*(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][-+]?[0-9]+)?`, whole.
fn is_float(t: &str) -> bool {
    let b = t.as_bytes();
    let mut i = 0;
    let digits = |i: &mut usize| {
        let s = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - s
    };
    if b.first().is_some_and(u8::is_ascii_digit) {
        digits(&mut i);
        if b.get(i) == Some(&b'.') {
            i += 1;
            digits(&mut i);
        }
    } else if b.first() == Some(&b'.') {
        i += 1;
        if digits(&mut i) == 0 {
            return false;
        }
    } else {
        return false;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'-' | b'+')) {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return false;
        }
    }
    i == b.len()
}

/// The value of a double-quoted scalar's body: folded, with escapes resolved.
fn unescape_double(body: &[u16]) -> Result<Vec<u16>, &'static str> {
    if !body.contains(&u16::from(b'\\')) {
        return Ok(fold(body));
    }
    // `\\\n[ \t]*` (an escaped line break) goes first.
    let l = lf(body);
    let mut joined = Vec::with_capacity(l.len());
    let mut i = 0;
    while i < l.len() {
        if l[i] == u16::from(b'\\') && ch(&l, i + 1) == Some(LF) {
            i += 2;
            while matches!(ch(&l, i), Some(SP | TAB)) {
                i += 1;
            }
            continue;
        }
        joined.push(l[i]);
        i += 1;
    }
    let s = fold(&joined);
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c != u16::from(b'\\') {
            out.push(c);
            i += 1;
            continue;
        }
        i += 1;
        let e = ch(&s, i).and_then(|e| u8::try_from(e).ok());
        let len = match e {
            Some(b'x') => Some(2),
            Some(b'u') => Some(4),
            Some(b'U') => Some(8),
            _ => None,
        };
        if let Some(len) = len {
            let hex = &s[(i + 1).min(s.len())..(i + 1 + len).min(s.len())];
            let code = if hex.len() == len
                && hex
                    .iter()
                    .all(|&c| c < 0x80 && (c as u8).is_ascii_hexdigit())
            {
                u32::from_str_radix(&lossy(hex), 16).ok()
            } else {
                None
            };
            match code.filter(|c| *c <= 0x10ffff) {
                Some(c) => match char::from_u32(c) {
                    Some(c) => out.extend(c.encode_utf16(&mut [0; 2]).iter()),
                    // A lone surrogate half.
                    None => out.push(c as u16),
                },
                None => return Err("invalid escape sequence in a double quoted value"),
            }
            i += len + 1;
            continue;
        }
        let rep: u16 = match e {
            Some(b'0') => 0,
            Some(b'a') => 0x07,
            Some(b'b') => 0x08,
            Some(b't') => 0x09,
            Some(b'n') => 0x0a,
            Some(b'v') => 0x0b,
            Some(b'f') => 0x0c,
            Some(b'r') => 0x0d,
            Some(b'e') => 0x1b,
            Some(b' ') => 0x20,
            Some(b'"') => 0x22,
            Some(b'/') => 0x2f,
            Some(b'\\') => 0x5c,
            Some(b'N') => 0x85,
            Some(b'_') => 0xa0,
            Some(b'L') => 0x2028,
            Some(b'P') => 0x2029,
            _ => return Err("unknown escape sequence in a double quoted value"),
        };
        out.push(rep);
        i += 1;
    }
    Ok(out)
}

/// `UNSAFE_KEYS`: keys that could reach an object prototype. They are dropped.
fn unsafe_key(key: &[u16]) -> bool {
    ["__proto__", "constructor", "prototype"]
        .iter()
        .any(|k| key.len() == k.len() && starts(key, k))
}

/// `^&\S+$`.
fn anchor_only(text: &[u16]) -> bool {
    text.len() > 1 && text[0] == u16::from(b'&') && !text[1..].iter().any(|&c| js_space(c))
}

/// `[,[\]{}]`.
fn flow_indicator(c: Option<u16>) -> bool {
    matches!(c, Some(0x2c | 0x5b | 0x5d | 0x7b | 0x7d))
}

/// Where an anchor or alias name that starts at `pos` (its `&` or `*`) ends.
fn ref_name_end(s: &[u16], pos: usize, limit: usize) -> usize {
    let mut end = pos + 1;
    while end < limit && !is_space_or_break(ch(s, end)) && !flow_indicator(ch(s, end)) {
        end += 1;
    }
    end
}

// ---- the reader ------------------------------------------------------------------------------

/// The start of a flow collection: its value, its node and, in a mapping, the key read last.
struct FlowOut {
    value: V,
    node: NodeId,
    is_map: bool,
    key: Option<(Vec<u16>, Span)>,
}

struct Anchor {
    name: Vec<u16>,
    end: usize,
}

struct Reader<'a> {
    src: &'a [u16],
    start: usize,
    end: usize,
    diags: Vec<YamlDiagnostic>,
    /// Line text, with the fence indent removed.
    lines: Vec<Vec<u16>>,
    /// Offset of `lines[i][0]` in the source.
    at: Vec<usize>,
    /// Offset where the raw line `i` starts (before the indent is removed).
    raw: Vec<usize>,
    i: usize,
    /// The node of the value read last, taken by the collection that holds it.
    node: Option<NodeId>,
    /// Lines that already have an error (one error per line).
    error_lines: HashSet<usize>,
    /// Reading a root flow document, which an unclosed collection runs to the end of.
    root_flow: bool,
    nodes: Vec<Node>,
    seqs: Vec<Vec<V>>,
    maps: Vec<HashSet<Vec<u16>>>,
    dup_starts: HashSet<usize>,
    anchors: HashMap<Vec<u16>, (V, NodeId)>,
    pending: Option<Anchor>,
}

impl<'a> Reader<'a> {
    fn new(src: &'a [u16], start: usize, end: usize, indent: &[u16]) -> Self {
        let mut lines = Vec::new();
        let mut at = Vec::new();
        let mut raw = Vec::new();
        let mut pos = start;
        loop {
            let e = line_end(src, pos).min(end);
            let mut text = &src[pos..e];
            let mut off = pos;
            if !indent.is_empty() && text.starts_with(indent) {
                text = &text[indent.len()..];
                off += indent.len();
            }
            lines.push(text.to_vec());
            at.push(off);
            raw.push(pos);
            if e >= end {
                break;
            }
            pos = e + newline_at(src, e).max(1);
        }
        Self {
            src,
            start,
            end,
            diags: Vec::new(),
            lines,
            at,
            raw,
            i: 0,
            node: None,
            error_lines: HashSet::new(),
            root_flow: false,
            nodes: Vec::new(),
            seqs: Vec::new(),
            maps: Vec::new(),
            dup_starts: HashSet::new(),
            anchors: HashMap::new(),
            pending: None,
        }
    }

    fn line(&self, i: usize) -> &[u16] {
        self.lines.get(i).map_or(&[], Vec::as_slice)
    }

    fn at_of(&self, i: usize) -> usize {
        self.at.get(i).copied().unwrap_or(0)
    }

    fn push_node(&mut self, kind: NodeKind, range: Span) -> NodeId {
        self.nodes.push(Node { kind, range });
        self.nodes.len() - 1
    }

    fn warning(&mut self, code: &'static str, message: String, range: Span) {
        self.diags.push(YamlDiagnostic {
            severity: Severity::Warning,
            code,
            message,
            range,
        });
    }

    fn fail<T>(&mut self, message: impl Into<String>, start: usize, end: Option<usize>) -> R<T> {
        self.fail_code("YAML_SYNTAX", message, start, end)
    }

    fn fail_code<T>(
        &mut self,
        code: &'static str,
        message: impl Into<String>,
        start: usize,
        end: Option<usize>,
    ) -> R<T> {
        // The anchor reader drops an anchor that waits for its node.
        self.pending = None;
        let end = end.unwrap_or(start + 1);
        Err(YErr {
            code,
            message: message.into(),
            start,
            end: end.max(start),
        })
    }

    /// Records a scalar node for the value just read (the base reader's `leaf`).
    fn leaf_base(&mut self, value: Scalar, start: usize, end: usize, style: ScalarStyle) {
        let id = self.push_node(NodeKind::Scalar { value, style }, (start, end));
        self.node = Some(id);
    }

    /// `leaf`, binding an anchor that waits for this scalar.
    fn leaf(&mut self, value: &V, start: usize, end: usize, style: ScalarStyle) {
        let scalar = match value {
            V::Null => Scalar::Null,
            V::Bool(b) => Scalar::Bool(*b),
            V::Num(n) => Scalar::Number(*n),
            V::Str(s) => Scalar::String(s.clone()),
            // Never: scalars only.
            V::Seq(_) | V::Map(_) => Scalar::Null,
        };
        self.leaf_base(scalar, start, end, style);
        if let Some(pending) = self.pending.take()
            && let Some(node) = self.node
        {
            self.save_anchor(pending.name, value.clone(), node);
        }
    }

    /// The node of the value just read (an empty `null` at `at` if there is none).
    fn take(&mut self, at: usize) -> NodeId {
        match self.node.take() {
            Some(n) => n,
            None => self.push_node(
                NodeKind::Scalar {
                    value: Scalar::Null,
                    style: ScalarStyle::Plain,
                },
                (at, at),
            ),
        }
    }

    /// The range of line `i` without its indent.
    fn line_range(&self, i: usize) -> Span {
        let text = self.line(i);
        let at = self.at.get(i).copied().unwrap_or(self.end);
        (at + leading(text), at + text.len())
    }

    fn skip_blank(&mut self) {
        while self.i < self.lines.len() {
            let line = self.line(self.i);
            let t = trim(line);
            // `---` is a document marker only at the start of a line; indented, it is text.
            if !t.is_empty() && t[0] != u16::from(b'#') && !(line.len() == 3 && starts(line, "---"))
            {
                break;
            }
            self.i += 1;
        }
    }

    /// The indent of line `i`. A tab in it is an error, but for the `root` line of a document
    /// that is one scalar: the indent is then all the blanks before it.
    fn indent(&mut self, root: bool) -> R<usize> {
        let line = self.line(self.i);
        let mut k = 0;
        while ch(line, k) == Some(SP) {
            k += 1;
        }
        if ch(line, k) == Some(TAB) {
            let text = trim_start(line);
            if root && !is_seq_item(text) && split_key(text).is_none() && !is_block_header(text) {
                return Ok(leading(line));
            }
            let at = self.at_of(self.i) + k;
            return self.fail("tabs are not allowed for indentation", at, None);
        }
        Ok(k)
    }

    /// Reports `err` unless its line already has an error. Returns its line.
    fn report(&mut self, err: YErr) -> usize {
        let mut lo = 0usize;
        let mut hi = self.raw.len() - 1;
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if self.raw[mid] <= err.start {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        if self.error_lines.insert(lo) {
            self.diags.push(YamlDiagnostic {
                severity: Severity::Error,
                code: err.code,
                message: format!("Invalid YAML: {}.", err.message),
                range: (err.start, err.end),
            });
        }
        lo
    }

    /// After an error in an entry of a collection at `indent`, goes on at the first line from
    /// `from` that can start the next entry.
    fn resync(&mut self, from: usize, indent: usize) {
        self.i = from;
        while self.i < self.lines.len() {
            let line = self.line(self.i);
            let c = trim(line).first().copied();
            if let Some(c) = c
                && c != u16::from(b'#')
                && c != u16::from(b'}')
                && c != u16::from(b']')
                && leading(line) <= indent
            {
                break;
            }
            self.i += 1;
        }
    }

    /// Index of the line that contains `offset`.
    fn line_of(&self, offset: usize, from: usize) -> usize {
        let mut i = from;
        while i + 1 < self.raw.len() && self.raw[i + 1] <= offset {
            i += 1;
        }
        i
    }

    /// Stores `key` in the mapping `target`, refusing prototype keys. A repeated key is kept,
    /// with a warning. Returns whether it was stored.
    fn assign(&mut self, target: usize, key: &[u16], start: usize, end: usize) -> bool {
        if unsafe_key(key) {
            let message = format!("The key `{}` is not allowed and was ignored.", lossy(key));
            self.warning("YAML_UNSAFE_KEY", message, (start, end));
            return false;
        }
        if self.maps[target].contains(key) {
            return self.on_dup(key, start, end);
        }
        self.maps[target].insert(key.to_vec());
        true
    }

    fn on_dup(&mut self, key: &[u16], start: usize, end: usize) -> bool {
        if self.dup_starts.insert(start) {
            let message = format!("Duplicate mapping key `{}`.", lossy(key));
            self.warning("YAML_DUPLICATE_KEY", message, (start, end));
        }
        true
    }

    fn on_tag<T>(&mut self, at: usize) -> R<T> {
        self.fail("tags (`!`) are not supported", at, None)
    }

    /// `keyString`: a mapping key value as a string, bounded on cyclic and shared sequences.
    fn key_name(&self, key: &V) -> Vec<u16> {
        match key {
            V::Seq(_) => self.join_key(key, &mut HashSet::new()),
            _ => self.scalar_string(key),
        }
    }

    fn scalar_string(&self, v: &V) -> Vec<u16> {
        match v {
            V::Null => units("null"),
            V::Bool(b) => units(if *b { "true" } else { "false" }),
            V::Num(n) => units(&naiad_core::jsnum::to_string(*n)),
            V::Str(s) => s.clone(),
            V::Map(_) => units("[object Object]"),
            V::Seq(_) => Vec::new(),
        }
    }

    fn join_key(&self, v: &V, seen: &mut HashSet<usize>) -> Vec<u16> {
        let V::Seq(id) = v else {
            return self.scalar_string(v);
        };
        if !seen.insert(*id) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (k, item) in self.seqs[*id].iter().enumerate() {
            if k > 0 {
                out.push(u16::from(b','));
            }
            out.extend(self.join_key(item, seen));
        }
        out
    }

    fn flow_at(&self, from: usize) -> usize {
        if !is(self.src, from, b'&') {
            return from;
        }
        self.skip(ref_name_end(self.src, from, self.end), self.end)
    }

    /// Binds an anchor that waits for the collection `node`, whose value is `value`.
    fn bind(&mut self, value: &V, node: NodeId) {
        if let Some(pending) = self.pending.take() {
            self.save_anchor(pending.name, value.clone(), node);
        }
    }

    fn save_anchor(&mut self, name: Vec<u16>, value: V, node: NodeId) {
        if matches!(self.nodes[node].kind, NodeKind::Alias { .. }) {
            return;
        }
        self.anchors.insert(name, (value, node));
    }

    fn depth(&mut self, depth: usize, at: usize) -> R<()> {
        if depth > MAX_YAML_DEPTH {
            return self.fail_code(
                "YAML_TOO_DEEP",
                format!("nesting is deeper than {MAX_YAML_DEPTH} levels"),
                at,
                Some(at + 1),
            );
        }
        Ok(())
    }

    /// A plain scalar starting at `at`.
    fn scalar(&mut self, raw: &[u16], at: usize) -> R<V> {
        let s = trim(raw);
        let word = |w: &[&str]| w.iter().any(|w| s.len() == w.len() && starts(s, w));
        if s.is_empty() || word(&["~", "null", "Null", "NULL"]) {
            return Ok(V::Null);
        }
        if word(&["true", "True", "TRUE"]) {
            return Ok(V::Bool(true));
        }
        if word(&["false", "False", "FALSE"]) {
            return Ok(V::Bool(false));
        }
        let c = s[0];
        if c == u16::from(b'!') || c == u16::from(b'&') || c == u16::from(b'*') {
            return self.on_tag(at);
        }
        if c == u16::from(b'@') || c == u16::from(b'`') {
            let message = format!(
                "`{}` is reserved and cannot start a plain value",
                char::from(c as u8)
            );
            return self.fail(message, at, None);
        }
        if c != u16::from(b'-')
            && c != u16::from(b'+')
            && c != u16::from(b'.')
            && !(0x30..=0x39).contains(&c)
        {
            return Ok(V::Str(s.to_vec()));
        }
        Ok(plain_number(s).map_or_else(|| V::Str(s.to_vec()), V::Num))
    }

    fn unquote_double(&mut self, body: &[u16], at: usize) -> R<Vec<u16>> {
        match unescape_double(body) {
            Ok(v) => Ok(v),
            Err(message) => self.fail(message, at, None),
        }
    }

    /// Characters that cannot start a plain value in a block (js-yaml readPlainScalar).
    fn plain_start(&mut self, text: &[u16], at: usize, after_key: bool) -> R<()> {
        let c = ch(text, 0);
        if matches!(c, Some(0x7c | 0x3e)) {
            return self.fail("a line break is expected", at, None);
        }
        if matches!(c, Some(0x5d | 0x7b | 0x7d | 0x2c | 0x25)) {
            return self.fail("bad indentation of a mapping entry", at, None);
        }
        if matches!(c, Some(0x2d | 0x3f))
            && (is_space_or_break(ch(text, 1))
                || ((c == Some(0x2d) || after_key) && text.len() == 1))
        {
            return self.fail("bad indentation of a mapping entry", at, None);
        }
        Ok(())
    }

    /// js-yaml: plain and block scalar text must be printable.
    fn printable(&mut self, start: usize, end: usize) -> R<()> {
        match non_printable(self.src, start, end) {
            Some(bad) => self.fail("the stream contains non-printable characters", bad, None),
            None => Ok(()),
        }
    }

    /// js-yaml: quoted text may hold any character but C0 controls other than tab.
    fn printable_quoted(&mut self, start: usize, end: usize) -> R<()> {
        for i in start..end {
            let c = self.src[i];
            if c < 0x20 && c != TAB && c != LF && c != CR {
                return self.fail("expected valid JSON character", i, None);
            }
        }
        Ok(())
    }

    fn skip(&self, mut pos: usize, limit: usize) -> usize {
        let s = self.src;
        while pos < limit {
            let c = ch(s, pos);
            if is_space_or_break(c) {
                pos += 1;
            } else if c == Some(u16::from(b'#')) && (pos == self.start || space_before(s, pos)) {
                pos = line_end(s, pos).min(limit);
            } else {
                break;
            }
        }
        pos
    }

    /// Entries of a flow collection are separated by exactly one comma, as js-yaml requires.
    fn entry_start(&mut self, pos: usize, separated: bool) -> R<()> {
        if !separated {
            return self.fail("missed comma between flow collection entries", pos, None);
        }
        if is(self.src, pos, b',') {
            return self.fail("expected the node content, but found ','", pos, None);
        }
        Ok(())
    }

    /// One entry of a flow collection at `pos`. Returns the offset after it.
    fn flow_entry(
        &mut self,
        out: &mut FlowOut,
        mut pos: usize,
        limit: usize,
        depth: usize,
        separated: bool,
    ) -> R<usize> {
        out.key = None;
        self.entry_start(pos, separated)?;
        if !out.is_map {
            let (value, p) = self.flow(pos, limit, b",]", depth + 1)?;
            pos = p;
            let V::Seq(list) = out.value else {
                unreachable!()
            };
            self.seqs[list].push(value);
            let item = self.take(pos);
            if let NodeKind::Seq { items } = &mut self.nodes[out.node].kind {
                items.push(item);
            }
            return Ok(pos);
        }
        let key_at = pos;
        let (key, p) = self.flow(pos, limit, b":,}", depth + 1)?;
        pos = p;
        let key_end = pos;
        let key_range = self.node.map(|n| self.nodes[n].range);
        self.node = None;
        let name = self.key_name(&key);
        if let Some(r) = key_range {
            out.key = Some((name.clone(), r));
        }
        pos = self.skip(pos, limit);
        if is(self.src, pos, b':') {
            let (_, p) = self.flow(pos + 1, limit, b",}", depth + 1)?;
            pos = p;
        }
        let V::Map(map) = out.value else {
            unreachable!()
        };
        if self.assign(map, &name, key_at, key_end)
            && let Some(r) = key_range
        {
            let value = self.take(r.1);
            if let NodeKind::Map { pairs } = &mut self.nodes[out.node].kind {
                pairs.push(Pair {
                    key: name,
                    key_range: r,
                    value: Some(value),
                });
            }
        }
        Ok(pos)
    }

    /// Opens a collection node at `start` before its entries are read.
    fn open_col(&mut self, is_map: bool, start: usize) -> (V, NodeId) {
        let value = if is_map {
            self.maps.push(HashSet::new());
            V::Map(self.maps.len() - 1)
        } else {
            self.seqs.push(Vec::new());
            V::Seq(self.seqs.len() - 1)
        };
        let kind = if is_map {
            NodeKind::Map { pairs: Vec::new() }
        } else {
            NodeKind::Seq { items: Vec::new() }
        };
        let node = self.push_node(kind, (start, start));
        self.bind(&value, node);
        self.node = Some(node);
        (value, node)
    }

    fn end_node(&mut self, node: NodeId, end: usize) {
        self.nodes[node].range.1 = end;
        self.node = Some(node);
    }

    fn push_key_only(&mut self, node: NodeId, key: Vec<u16>, key_range: Span) {
        if let NodeKind::Map { pairs } = &mut self.nodes[node].kind {
            pairs.push(Pair {
                key,
                key_range,
                value: None,
            });
        }
    }

    /// In a root flow document: a flow collection at `open` that reads on after an error in
    /// one of its entries.
    fn flow_recovering(&mut self, open: usize, limit: usize, depth: usize) -> R<(V, usize)> {
        let s = self.src;
        let is_map = is(s, open, b'{');
        let (open_ch, close) = if is_map { ('{', b'}') } else { ('[', b']') };
        let (value, node) = self.open_col(is_map, open);
        let mut out = FlowOut {
            value: value.clone(),
            node,
            is_map,
            key: None,
        };
        let unclosed = |r: &mut Self| {
            let message = format!("this `{open_ch}` is never closed with `{}`", close as char);
            r.report(YErr {
                code: "YAML_SYNTAX",
                message,
                start: open,
                end: open + 1,
            });
        };
        let mut pos = open + 1;
        let mut last = pos;
        let mut separated = true;
        loop {
            pos = self.skip(pos, limit);
            if pos >= limit {
                unclosed(self);
                self.end_node(node, last);
                return Ok((value, limit));
            }
            if is(s, pos, close) {
                self.end_node(node, pos + 1);
                return Ok((value, pos + 1));
            }
            let entry_at = pos;
            match self.flow_entry(&mut out, pos, limit, depth, separated) {
                Ok(p) => {
                    pos = p;
                    last = pos;
                    pos = self.skip(pos, limit);
                }
                Err(err) => {
                    let err_start = err.start;
                    self.report(err);
                    self.node = None;
                    // A key read before the error stays, without a value.
                    if let Some((key, range)) = out.key.take()
                        && is_map
                        && !unsafe_key(&key)
                    {
                        self.push_key_only(node, key, range);
                    }
                    pos = flow_resync(s, entry_at.max(err_start), limit, self.start);
                    last = last.max(trim_back(s, pos, entry_at));
                    if pos < limit && !is(s, pos, b',') && !is(s, pos, close) {
                        // A closing bracket of an outer collection: this one ends here.
                        unclosed(self);
                        self.end_node(node, last);
                        return Ok((value, pos));
                    }
                }
            }
            separated = is(s, pos, b',');
            if separated {
                pos += 1;
            }
        }
    }

    /// `flow` of the anchor reader: an alias, an anchored value, or a plain flow value.
    fn flow(&mut self, pos: usize, limit: usize, stops: &[u8], depth: usize) -> R<(V, usize)> {
        let at = self.skip(pos, limit);
        if at >= limit {
            return self.flow_base(at, limit, stops, depth);
        }
        if is(self.src, at, b'*') {
            return self.resolve_alias(at, limit);
        }
        if !is(self.src, at, b'&') {
            return self.flow_base(at, limit, stops, depth);
        }
        self.flow_anchored(at, limit, stops, depth)
    }

    fn flow_anchored(
        &mut self,
        at: usize,
        limit: usize,
        stops: &[u8],
        depth: usize,
    ) -> R<(V, usize)> {
        let (anchor, end) = self.take_anchor(at, limit)?;
        let cur = self.skip(end, limit);
        let c = if cur < limit { ch(self.src, cur) } else { None };
        if c == Some(u16::from(b'&')) {
            return self.fail(DUP_ANCHOR, cur, None);
        }
        if c == Some(u16::from(b'*')) {
            return self.fail(ALIAS_PROPS, cur, None);
        }
        let stop = c.is_none_or(|c| u8::try_from(c).is_ok_and(|b| stops.contains(&b)));
        if stop {
            return Ok((self.empty_scalar_anchor(anchor), cur));
        }
        self.pending = Some(anchor);
        self.flow_base(cur, limit, stops, depth)
    }

    fn read_ref(&mut self, pos: usize, limit: usize, kind: &str) -> R<(Vec<u16>, usize)> {
        let end = ref_name_end(self.src, pos, limit);
        if end == pos + 1 {
            let message = format!("name of an {kind} node must contain at least one character");
            return self.fail(message, pos, None);
        }
        self.printable(pos + 1, end)?;
        Ok((self.src[pos + 1..end].to_vec(), end))
    }

    fn take_anchor(&mut self, pos: usize, limit: usize) -> R<(Anchor, usize)> {
        if self.pending.is_some() {
            return self.fail(DUP_ANCHOR, pos, None);
        }
        let (name, end) = self.read_ref(pos, limit, "anchor")?;
        Ok((Anchor { name, end }, end))
    }

    fn empty_scalar_anchor(&mut self, anchor: Anchor) -> V {
        self.leaf_base(Scalar::Null, anchor.end, anchor.end, ScalarStyle::Plain);
        if let Some(node) = self.node {
            self.save_anchor(anchor.name, V::Null, node);
        }
        V::Null
    }

    fn resolve_alias(&mut self, pos: usize, limit: usize) -> R<(V, usize)> {
        if self.pending.is_some() {
            return self.fail(ALIAS_PROPS, pos, None);
        }
        let (name, end) = self.read_ref(pos, limit, "alias")?;
        let Some((value, target)) = self.anchors.get(&name).cloned() else {
            let message = format!("unidentified alias `{}`", lossy(&name));
            return self.fail(message, pos, Some(end));
        };
        let alias = self.push_node(NodeKind::Alias { name, target }, (pos, end));
        self.node = Some(alias);
        Ok((value, end))
    }

    /// Parses a flow value starting at `pos`, up to `limit`; returns the value and the offset
    /// after it.
    fn flow_base(
        &mut self,
        mut pos: usize,
        limit: usize,
        stops: &[u8],
        depth: usize,
    ) -> R<(V, usize)> {
        let s = self.src;
        pos = self.skip(pos, limit);
        let c0 = ch(s, pos);
        let open = pos;
        if pos < limit && matches!(c0, Some(0x7b | 0x5b)) {
            self.depth(depth + 1, pos)?;
            if self.root_flow {
                return self.flow_recovering(pos, limit, depth);
            }
            let is_map = c0 == Some(0x7b);
            let (open_ch, close) = if is_map { ('{', b'}') } else { ('[', b']') };
            let (value, node) = self.open_col(is_map, open);
            let mut out = FlowOut {
                value: value.clone(),
                node,
                is_map,
                key: None,
            };
            pos += 1;
            let mut separated = true;
            loop {
                pos = self.skip(pos, limit);
                if pos >= limit {
                    let message =
                        format!("this `{open_ch}` is never closed with `{}`", close as char);
                    return self.fail(message, open, None);
                }
                if is(s, pos, close) {
                    self.end_node(node, pos + 1);
                    return Ok((value, pos + 1));
                }
                pos = self.flow_entry(&mut out, pos, limit, depth, separated)?;
                pos = self.skip(pos, limit);
                separated = is(s, pos, b',');
                if separated {
                    pos += 1;
                }
            }
        }
        if matches!(c0, Some(0x22 | 0x27)) {
            let dbl = c0 == Some(0x22);
            let kind = if dbl { "double" } else { "single" };
            let Some(next) = quoted_end(s, pos, limit) else {
                return self.fail(
                    format!("this {kind} quoted value is never closed"),
                    open,
                    None,
                );
            };
            let raw = &s[pos + 1..next - 1];
            self.printable_quoted(pos + 1, next - 1)?;
            let value = if dbl {
                self.unquote_double(raw, open)?
            } else {
                let folded = fold(raw);
                let mut out = Vec::with_capacity(folded.len());
                let mut k = 0;
                while k < folded.len() {
                    out.push(folded[k]);
                    if folded[k] == 0x27 && ch(&folded, k + 1) == Some(0x27) {
                        k += 1;
                    }
                    k += 1;
                }
                out
            };
            let value = V::Str(value);
            let style = if dbl {
                ScalarStyle::Double
            } else {
                ScalarStyle::Single
            };
            self.leaf(&value, open, next, style);
            return Ok((value, next));
        }
        let mut end = pos;
        // Inside a flow collection a plain value ends at any flow indicator (and in a mapping at
        // `: `), and cannot start with a block indicator.
        let in_flow = !stops.is_empty();
        if in_flow && matches!(c0, Some(0x3e | 0x7c | 0x25)) {
            let message = format!(
                "`{}` cannot start a plain value inside `{{…}}` or `[…]`",
                char::from(c0.unwrap_or(0x3e) as u8)
            );
            return self.fail(message, pos, None);
        }
        // `-` or `?` before a blank or flow indicator is no value to js-yaml.
        if in_flow && matches!(c0, Some(0x2d | 0x3f)) {
            let next = ch(s, pos + 1);
            if pos + 1 >= limit
                || flow_indicator(next)
                || (c0 == Some(0x2d) && is_space_or_break(next))
            {
                return self.fail("missed comma between flow collection entries", pos, None);
            }
        }
        let in_stops = |c: Option<u16>| {
            c.and_then(|c| u8::try_from(c).ok())
                .is_some_and(|b| stops.contains(&b))
        };
        while end < limit {
            let c = ch(s, end);
            let stop = in_stops(c)
                || (in_flow && ((c == Some(0x3a) && stops.contains(&b'}')) || flow_indicator(c)));
            // `[\s,[\]{}]`
            let key_end = |i: usize| ch(s, i).is_some_and(js_space) || flow_indicator(ch(s, i));
            if stop && (c != Some(0x3a) || end + 1 >= limit || key_end(end + 1)) {
                break;
            }
            if c == Some(u16::from(b'#')) && end > pos && space_before(s, end) {
                self.printable(pos, end)?;
                let value = self.scalar(&fold(trim(&s[pos..end])), pos)?;
                self.plain_leaf(&value, pos, end);
                return Ok((value, line_end(s, end).min(limit)));
            }
            end += 1;
        }
        self.printable(pos, end)?;
        let value = self.scalar(&fold(trim(&s[pos..end])), pos)?;
        self.plain_leaf(&value, pos, end);
        Ok((value, end))
    }

    /// A plain flow scalar in `[start, end)`, without the blanks around it.
    fn plain_leaf(&mut self, value: &V, start: usize, mut end: usize) {
        while end > start && is_space_or_break(ch(self.src, end - 1)) {
            end -= 1;
        }
        self.leaf(value, start, end, ScalarStyle::Plain);
    }

    fn block_scalar(&mut self, header: &[u16], parent_indent: isize) -> R<Vec<u16>> {
        let folded = header[0] == u16::from(b'>');
        let chomp = if header.contains(&0x2d) {
            '-'
        } else if header.contains(&0x2b) {
            '+'
        } else {
            ' '
        };
        let explicit = header
            .iter()
            .find(|&&c| (0x31..=0x39).contains(&c))
            .map(|&c| c as isize - 0x30);
        let mut indent = explicit.map_or(-1, |e| parent_indent + e);
        let mut out: Vec<Vec<u16>> = Vec::new();
        while self.i < self.lines.len() {
            let line = self.line(self.i).to_vec();
            if trim(&line).is_empty() {
                out.push(Vec::new());
                self.i += 1;
                continue;
            }
            let k = leading(&line) as isize;
            if indent == -1 {
                if k <= parent_indent {
                    break;
                }
                indent = k;
            }
            if k < indent {
                break;
            }
            let line_at = self.at_of(self.i);
            self.printable(line_at, line_at + line.len())?;
            out.push(line[(indent as usize).min(line.len())..].to_vec());
            self.i += 1;
        }
        let mut trailing = 0;
        while out.last().is_some_and(Vec::is_empty) {
            out.pop();
            trailing += 1;
        }
        let blank = |s: &[u16]| matches!(ch(s, 0), Some(SP | TAB));
        let mut text: Vec<u16> = Vec::new();
        if folded {
            for i in 0..out.len() {
                let cur = &out[i];
                if i > 0 {
                    let prev = &out[i - 1];
                    if cur.is_empty() {
                        text.push(LF);
                    } else if !prev.is_empty() {
                        text.push(if blank(prev) || blank(cur) { LF } else { SP });
                    }
                }
                text.extend_from_slice(cur);
            }
        } else {
            for (i, l) in out.iter().enumerate() {
                if i > 0 {
                    text.push(LF);
                }
                text.extend_from_slice(l);
            }
        }
        if out.is_empty() {
            return Ok(if chomp == '+' {
                vec![LF; trailing]
            } else {
                Vec::new()
            });
        }
        match chomp {
            '-' => {}
            '+' => text.extend(std::iter::repeat_n(LF, trailing + 1)),
            _ => text.push(LF),
        }
        Ok(text)
    }

    /// Whether `text`, the plain value on line `self.i - 1`, is an anchor over a nested block
    /// mapping (`k: &a` above `  x: 1`).
    fn anchors_mapping(&self, text: &[u16], indent: isize) -> bool {
        if !anchor_only(text) {
            return false;
        }
        let mut j = self.i;
        while j < self.lines.len() && trim(self.line(j)).is_empty() {
            j += 1;
        }
        let line = self.line(j);
        leading(line) as isize > indent && split_key(trim(line)).is_some()
    }

    /// `inlineValue` of the anchor reader.
    fn inline_value(
        &mut self,
        rest: &[u16],
        at: usize,
        indent: isize,
        depth: usize,
        after_key: bool,
    ) -> R<V> {
        if rest.first() == Some(&u16::from(b'&')) {
            return self.inline_anchored(at, indent, depth, after_key);
        }
        if rest.first() == Some(&u16::from(b'*')) {
            return self.inline_alias(at);
        }
        self.inline_value_base(rest, at, indent, depth, after_key)
    }

    fn inline_alias(&mut self, at: usize) -> R<V> {
        let (value, end) = self.resolve_alias(at, self.end)?;
        self.end_flow(value, end)
    }

    fn inline_anchored(&mut self, at: usize, indent: isize, depth: usize, after_key: bool) -> R<V> {
        let line_end_pos = self.at_of(self.i - 1) + self.line(self.i - 1).len();
        let (anchor, end) = self.take_anchor(at, line_end_pos)?;
        let after = &self.src[end.min(line_end_pos)..line_end_pos];
        let next_at = end + leading(after);
        let next_rest = trim(after).to_vec();
        if next_rest.first() == Some(&u16::from(b'&')) {
            return self.fail(DUP_ANCHOR, next_at, None);
        }
        if trim(strip_comment(&next_rest)).is_empty() {
            return self.anchor_block_or_empty(anchor, indent, depth, after_key);
        }
        self.pending = Some(anchor);
        if next_rest.first() == Some(&u16::from(b'*')) {
            return self.inline_alias(next_at);
        }
        self.inline_value_base(&next_rest, next_at, indent, depth, after_key)
    }

    fn anchor_block_or_empty(
        &mut self,
        anchor: Anchor,
        indent: isize,
        depth: usize,
        after_key: bool,
    ) -> R<V> {
        self.skip_blank();
        let next = if self.i < self.lines.len() {
            self.indent(false)? as isize
        } else {
            -1
        };
        let seq = after_key
            && next >= 0
            && is_seq_item(&self.line(self.i)[(next as usize).min(self.line(self.i).len())..]);
        if next > indent || (seq && next == indent) {
            self.pending = Some(anchor);
            return self.block(if seq { indent } else { indent + 1 }, depth);
        }
        Ok(self.empty_scalar_anchor(anchor))
    }

    /// The value starting at offset `at` (`after_key`: it follows `key:`); line `self.i - 1`
    /// holds it.
    fn inline_value_base(
        &mut self,
        rest: &[u16],
        at: usize,
        indent: isize,
        depth: usize,
        after_key: bool,
    ) -> R<V> {
        let first = rest.first().copied();
        if matches!(first, Some(0x7c | 0x3e)) && is_block_header(rest) {
            let header = self.i - 1;
            let value = V::Str(self.block_scalar(rest, indent)?);
            // The range runs to the end of the last line with text (or of the header).
            let mut last = self.i - 1;
            while last > header && trim(self.line(last)).is_empty() {
                last -= 1;
            }
            let end = if last > header {
                self.at_of(last) + trim_end(self.line(last)).len()
            } else {
                at + trim_end(strip_comment(rest)).len()
            };
            let style = if first == Some(0x7c) {
                ScalarStyle::Literal
            } else {
                ScalarStyle::Folded
            };
            self.leaf(&value, at, end, style);
            return Ok(value);
        }
        if matches!(first, Some(0x7b | 0x5b | 0x22 | 0x27)) {
            // The value may continue on later lines: read it straight from the source.
            let (value, end) = self.flow(at, self.end, b"", depth)?;
            return self.end_flow(value, end);
        }
        let body = strip_comment(rest);
        let mut text = trim(body).to_vec();
        let mut text_end = at + text.len();
        self.printable(at, text_end)?;
        if self.anchors_mapping(&text, indent) {
            return self.on_tag(at);
        }
        self.plain_start(&text, at, after_key)?;
        // `k: a: b` or `k: a:` at a line end: js-yaml reads a second mapping entry and fails.
        if let Some(ind) = mapping_indicator(&text, true) {
            return self.fail("bad indentation of a mapping entry", at + ind, None);
        }
        // js-yaml: a comment ends a plain value; more of it after the comment is an error.
        let mut commented = body.len() < rest.len();
        let mut broken = false;
        // js-yaml: a root scalar that starts in column 0 or after a tab continues on a line
        // that starts with a tab; below a key or an item, or a space-indented root, it does not.
        let tabs = indent < 0 && ch(self.line(self.i - 1), 0) != Some(SP);
        while self.i < self.lines.len() {
            let line = self.line(self.i).to_vec();
            if trim(&line).is_empty() {
                let mut j = self.i;
                while j < self.lines.len() && trim(self.line(j)).is_empty() {
                    j += 1;
                }
                if j >= self.lines.len() || leading(self.line(j)) as isize <= indent {
                    break;
                }
                text.extend(std::iter::repeat_n(LF, j - self.i));
                broken = true;
                self.i = j;
                continue;
            }
            if leading(&line) as isize <= indent {
                break;
            }
            let from = self.line_range(self.i).0;
            if trim_start(&line).first() == Some(&u16::from(b'#')) {
                commented = true;
                self.i += 1;
                continue;
            }
            if !tabs && line.first() == Some(&TAB) {
                return self.fail(
                    "tab characters must not be used in indentation",
                    from - 1,
                    None,
                );
            }
            if commented {
                return self.fail("bad indentation of a mapping entry", from, None);
            }
            let line_body = strip_comment(&line);
            let more = trim(line_body).to_vec();
            if line_body.len() < line.len() {
                commented = true;
            }
            if let Some(colon) = mapping_indicator(&more, false) {
                // A `key:` line is reported from its start, other text at the `:`.
                let at = if split_key(&more).is_some() {
                    from
                } else {
                    from + colon
                };
                return self.fail("bad indentation of a mapping entry", at, None);
            }
            self.printable(from, from + more.len())?;
            if !broken {
                text.push(SP);
            }
            text.extend_from_slice(&more);
            broken = false;
            text_end = from + more.len();
            self.i += 1;
        }
        // Blank lines kept for a continuation that never came are not part of the value.
        while text.last() == Some(&LF) {
            text.pop();
        }
        let value = self.scalar(&text, at)?;
        self.leaf(&value, at, text_end, ScalarStyle::Plain);
        Ok(value)
    }

    fn end_flow(&mut self, value: V, end: usize) -> R<V> {
        let line = self.line_of(end, self.i - 1);
        let tail_end = line_end(self.src, end).min(self.end);
        let tail = strip_comment(&self.src[end.min(tail_end)..tail_end]);
        if !trim(tail).is_empty() {
            let from = end + leading(tail);
            let to = end + trim_end(tail).len();
            return self.fail("unexpected content after a value", from, Some(to));
        }
        self.i = line + 1;
        Ok(value)
    }

    /// `block` of the anchor reader.
    fn block(&mut self, min_indent: isize, depth: usize) -> R<V> {
        self.skip_blank();
        if let Some(out) = self.less_indented(min_indent, depth)? {
            return Ok(out);
        }
        let indent = self.indent(depth == 0)?;
        let line = self.line(self.i);
        let line = &line[indent.min(line.len())..];
        if split_key(line).is_none() && !is_seq_item(line) && line.first() == Some(&u16::from(b'&'))
        {
            let line_at = self.at_of(self.i) + indent;
            return self.block_anchor_line(indent, depth, line_at);
        }
        self.block_base(min_indent, depth)
    }

    fn less_indented(&mut self, min_indent: isize, depth: usize) -> R<Option<V>> {
        if self.i < self.lines.len() && self.indent(depth == 0)? as isize >= min_indent {
            return Ok(None);
        }
        Ok(Some(match self.pending.take() {
            Some(pending) => self.empty_scalar_anchor(pending),
            None => self.block_base(min_indent, depth)?,
        }))
    }

    fn block_anchor_line(&mut self, indent: usize, depth: usize, line_at: usize) -> R<V> {
        let line_end_pos = self.at_of(self.i) + self.line(self.i).len();
        let (anchor, end) = self.take_anchor(line_at, line_end_pos)?;
        if trim(strip_comment(
            &self.src[end.min(line_end_pos)..line_end_pos],
        ))
        .is_empty()
        {
            self.i += 1;
            self.pending = Some(anchor);
            return self.block(indent as isize, depth);
        }
        self.block_base(indent as isize, depth)
    }

    fn block_base(&mut self, min_indent: isize, depth: usize) -> R<V> {
        self.node = None;
        self.skip_blank();
        if self.i >= self.lines.len() {
            return Ok(V::Null);
        }
        let indent = self.indent(depth == 0)?;
        if (indent as isize) < min_indent {
            return Ok(V::Null);
        }
        let line_at = self.at_of(self.i) + indent;
        self.depth(depth + 1, line_at)?;
        let raw = self.line(self.i).to_vec();
        let line = raw[indent.min(raw.len())..].to_vec();
        if is_seq_item(&line) {
            let (out, seq_node) = self.open_col(false, line_at);
            let V::Seq(list) = out else { unreachable!() };
            let mut seq_end = line_at + 1;
            while self.i < self.lines.len() {
                self.skip_blank();
                if self.i >= self.lines.len() {
                    break;
                }
                let item_line = self.i;
                match self.seq_item(indent, depth, list, seq_node, &mut seq_end) {
                    Ok(true) => {}
                    Ok(false) => break,
                    Err(err) => {
                        let bad = self.report(err);
                        self.resync(self.i.max(bad + 1).max(item_line + 1), indent);
                    }
                }
            }
            self.end_node(seq_node, seq_end);
            return Ok(out);
        }
        if split_key(&line).is_none() {
            self.i += 1;
            // A plain scalar continues on any line indented more than its parent node. After a
            // tab in the indent, js-yaml takes the spaces before the tab as the indent.
            let tab = raw[..indent.min(raw.len())]
                .iter()
                .position(|&c| c == TAB)
                .map_or(-1, |k| k as isize);
            let min = min_indent.max(tab);
            return self.inline_value(trim(&line), line_at, min - 1, depth, false);
        }
        let (out, map_node) = self.open_col(true, line_at);
        let V::Map(map) = out else { unreachable!() };
        let mut map_end = line_at;
        while self.i < self.lines.len() {
            self.skip_blank();
            if self.i >= self.lines.len() {
                break;
            }
            let entry_line = self.i;
            let mut key: Option<(Vec<u16>, usize, usize)> = None;
            match self.map_entry(indent, depth, map, map_node, &mut map_end, &mut key) {
                Ok(true) => {}
                Ok(false) => break,
                Err(err) => {
                    let bad = self.report(err);
                    // The key stays (without a value) when it was read and is not a prototype
                    // key.
                    if let Some((key, key_at, key_end)) = key
                        && !unsafe_key(&key)
                    {
                        self.push_key_only(map_node, key, (key_at, key_end));
                    }
                    map_end = map_end.max(self.line_range(entry_line).1);
                    self.resync(self.i.max(bad + 1).max(entry_line + 1), indent);
                }
            }
        }
        self.end_node(map_node, map_end);
        Ok(out)
    }

    /// One item of a block sequence at `indent`; `false` when the sequence ends.
    fn seq_item(
        &mut self,
        indent: usize,
        depth: usize,
        list: usize,
        seq_node: NodeId,
        seq_end: &mut usize,
    ) -> R<bool> {
        if self.indent(false)? != indent {
            return Ok(false);
        }
        let cur = self.line(self.i)[indent.min(self.line(self.i).len())..].to_vec();
        if !is_seq_item(&cur) {
            return Ok(false);
        }
        let rest = &cur[1..];
        let pad = leading(rest) + 1;
        let rest_at = self.at_of(self.i) + indent + pad;
        let body = trim(strip_comment(rest));
        let value = if body.is_empty() {
            self.i += 1;
            self.block(indent as isize + 1, depth + 1)?
        } else if split_key(body).is_some() || is_seq_item(body) {
            // `- key: value` and `- - x` open a collection at the column after `- ` (the
            // rewritten line keeps its length, so offsets stay valid).
            let mut line = vec![SP; indent + pad];
            line.extend_from_slice(trim_start(rest));
            self.lines[self.i] = line;
            self.block((indent + pad) as isize, depth + 1)?
        } else {
            self.i += 1;
            let rest = trim(rest).to_vec();
            self.inline_value(&rest, rest_at, indent as isize, depth + 1, false)?
        };
        self.seqs[list].push(value);
        let node = self.take(rest_at - pad + 1);
        if let NodeKind::Seq { items } = &mut self.nodes[seq_node].kind {
            items.push(node);
        }
        *seq_end = (*seq_end)
            .max(rest_at - pad + 1)
            .max(self.nodes[node].range.1);
        Ok(true)
    }

    /// One entry of a block mapping at `indent`; `false` when the mapping ends. `key` gets the
    /// key once it is read.
    #[allow(clippy::too_many_arguments)]
    fn map_entry(
        &mut self,
        indent: usize,
        depth: usize,
        map: usize,
        map_node: NodeId,
        map_end: &mut usize,
        key_out: &mut Option<(Vec<u16>, usize, usize)>,
    ) -> R<bool> {
        let k = self.indent(false)?;
        if k < indent {
            return Ok(false);
        }
        if k > indent {
            let (a, b) = self.line_range(self.i);
            return self.fail("bad indentation of a mapping entry", a, Some(b));
        }
        let cur = self.line(self.i)[indent.min(self.line(self.i).len())..].to_vec();
        let Some((key_len, length)) = split_key(&cur) else {
            let (a, b) = self.line_range(self.i);
            return self.fail("can not read a block mapping entry", a, Some(b));
        };
        let key_at = self.at_of(self.i) + indent;
        let key_end = key_at + key_len;
        let key_value = self.flow(key_at, key_end, b"", depth)?.0;
        let key = self.key_name(&key_value);
        *key_out = Some((key.clone(), key_at, key_end));
        let rest = cur[length..].to_vec();
        let rest_at = key_at + length;
        self.i += 1;
        self.node = None;
        if trim(strip_comment(&rest)).is_empty() {
            self.skip_blank();
            if self.i < self.lines.len() {
                let next = self.indent(false)?;
                let line = self.line(self.i);
                let seq = is_seq_item(&line[next.min(line.len())..]);
                if next > indent || (seq && next == indent) {
                    let min = if seq { indent } else { indent + 1 };
                    self.block(min as isize, depth + 1)?;
                }
            }
        } else {
            self.inline_value(trim(&rest), rest_at, indent as isize, depth + 1, true)?;
        }
        let node = self.take(rest_at);
        if self.assign(map, &key, key_at, key_end)
            && let NodeKind::Map { pairs } = &mut self.nodes[map_node].kind
        {
            pairs.push(Pair {
                key,
                key_range: (key_at, key_end),
                value: Some(node),
            });
        }
        // A dropped key still counts towards the span of the mapping.
        *map_end = (*map_end).max(key_end + 1).max(self.nodes[node].range.1);
        Ok(true)
    }

    fn read(&mut self) -> R<Option<V>> {
        let from = self.skip(self.start, self.end);
        let flow_at = self.flow_at(from);
        if flow_at < self.end && matches!(ch(self.src, flow_at), Some(0x7b | 0x5b)) {
            let errors = self.diags.len();
            self.root_flow = true;
            let (value, end) = self.flow(from, self.end, b"", 0)?;
            self.root_flow = false;
            let rest = self.skip(end, self.end);
            if rest >= self.end {
                return Ok(Some(value));
            }
            // A root flow document read with errors stays the root; the text after it is one
            // more error (else it is read again as a block).
            if self.diags.len() > errors {
                let (_, to) = self.line_range(self.line_of(rest, 0));
                self.report(YErr {
                    code: "YAML_SYNTAX",
                    message: END_EXPECTED.into(),
                    start: rest,
                    end: to,
                });
                return Ok(Some(value));
            }
        }
        self.dup_starts.clear();
        self.anchors.clear();
        self.pending = None;
        Ok(self.read_tree())
    }

    /// The root block, and after it ends early, each further block from the line where the last
    /// one stopped, with one error for that line. The root is the first block that is a mapping
    /// (else the first block); later mappings add their entries to it.
    fn read_tree(&mut self) -> Option<V> {
        let mut first: Option<(V, Option<NodeId>)> = None;
        let mut root: Option<(NodeId, usize)> = None;
        loop {
            self.skip_blank();
            if self.i >= self.lines.len() || trim(self.line(self.i)) == units("...").as_slice() {
                break;
            }
            let from = self.i;
            if first.is_some() {
                let (at, to) = self.line_range(from);
                self.report(YErr {
                    code: "YAML_SYNTAX",
                    message: END_EXPECTED.into(),
                    start: at,
                    end: to.max(at),
                });
            }
            let value = match self.block(0, 0) {
                Ok(v) => v,
                Err(err) => {
                    let bad = self.report(err);
                    self.i = self.i.max(bad + 1).max(from + 1);
                    continue;
                }
            };
            if self.i == from {
                self.i += 1;
            }
            let node = self.node;
            if first.is_none() {
                first = Some((value.clone(), node));
            }
            let Some(node) = node else { continue };
            if !matches!(self.nodes[node].kind, NodeKind::Map { .. }) {
                continue;
            }
            let V::Map(entries) = value else { continue };
            match root {
                Some((root_node, map)) => {
                    let NodeKind::Map { pairs } = &self.nodes[node].kind else {
                        continue;
                    };
                    for pair in pairs.clone() {
                        self.merge(map, root_node, pair, entries);
                    }
                }
                None => root = Some((node, entries)),
            }
        }
        match (root, first) {
            (Some((node, map)), _) => {
                self.node = Some(node);
                Some(V::Map(map))
            }
            (None, Some((value, node))) => {
                self.node = node;
                Some(value)
            }
            (None, None) => {
                self.node = None;
                None
            }
        }
    }

    /// Adds `pair` of a later root mapping (values in `from`) to the root.
    fn merge(&mut self, map: usize, root: NodeId, pair: Pair, from: usize) {
        let end = pair
            .value
            .map_or(pair.key_range.1, |v| self.nodes[v].range.1);
        let r = &mut self.nodes[root].range;
        r.1 = r.1.max(end);
        if self.maps[map].contains(&pair.key) {
            let (start, end) = pair.key_range;
            // Duplicate keys are kept.
            self.on_dup(&pair.key, start, end);
            if let NodeKind::Map { pairs } = &mut self.nodes[root].kind {
                pairs.push(pair);
            }
            return;
        }
        if pair.value.is_some() && self.maps[from].contains(&pair.key) {
            self.maps[map].insert(pair.key.clone());
        }
        if let NodeKind::Map { pairs } = &mut self.nodes[root].kind {
            pairs.push(pair);
        }
    }

    fn run(mut self) -> YamlDocument {
        for i in self.start..self.end {
            if self.src[i] == 0 {
                self.report(YErr {
                    code: "YAML_SYNTAX",
                    message: "null byte is not allowed in input".into(),
                    start: i,
                    end: i + 1,
                });
            }
        }
        match self.read() {
            Ok(_) => {
                // Errors of a flow collection can be reported after later ones.
                self.diags.sort_by_key(|d| d.range.0);
                YamlDocument {
                    root: self.node,
                    nodes: self.nodes,
                    diagnostics: self.diags,
                }
            }
            Err(err) => {
                self.diags.push(YamlDiagnostic {
                    severity: Severity::Error,
                    code: err.code,
                    message: format!("Invalid YAML: {}.", err.message),
                    range: (err.start, err.end),
                });
                YamlDocument {
                    root: None,
                    nodes: self.nodes,
                    diagnostics: self.diags,
                }
            }
        }
    }
}

/// Reads the YAML in `src[start..end]` (lines with `indent` removed from their starts) in tree
/// mode, with anchors, aliases and duplicate keys (`parseYamlDocument` as the diagram calls
/// it).
pub fn parse_yaml_document(src: &[u16], start: usize, end: usize, indent: &[u16]) -> YamlDocument {
    Reader::new(src, start, end, indent).run()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(s: &str) -> (YamlDocument, Vec<u16>) {
        let u = units(s);
        (parse_yaml_document(&u, 0, u.len(), &[]), u)
    }

    #[test]
    fn mapping_with_alias() {
        let (doc, _) = read("a: &x 1\nb: *x\nc:\n  - &l [1, 2]\n  - *l\n");
        assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
        let root = doc.root.unwrap();
        let NodeKind::Map { pairs } = &doc.nodes[root].kind else {
            panic!()
        };
        assert_eq!(pairs.len(), 3);
        let b = pairs[1].value.unwrap();
        assert!(matches!(doc.nodes[b].kind, NodeKind::Alias { .. }));
    }

    #[test]
    fn errors_keep_reading() {
        let (doc, _) = read("a: 1\nb: [\nc: *nope\nd: 2\n");
        assert!(doc.root.is_some());
        assert!(!doc.diagnostics.is_empty());
    }
}
