// Ported from @mermaid-js/core 13.0.0, `src/preprocess/{yaml,yaml-text,yaml-scalar}.ts`,
// which upstream ported from Pele's `src/util/yaml.ts` @ 3a2f075.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).

//! A small YAML reader covering what Mermaid feeds to js-yaml with the JSON schema: block and
//! flow collections, quoted and plain scalars, and block scalars. Used for front matter and for
//! flowchart shape data (`@{ … }`).
//!
//! It reads a range of the original source in place, so every diagnostic has a real (byte)
//! range. The first error stops the read, as in js-yaml. Upstream's editor tree mode is not
//! ported.

use crate::error::{Diagnostic, Range};

/// YAML's blanks and breaks (upstream's `isSpaceOrBreak`). Since 13.0.0 the reader trims and
/// splits on these only: U+00A0, U+3000 and other Unicode spaces are text to js-yaml.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

/// `s` without the YAML blanks around it (upstream's `trimBlanks`).
pub(crate) fn js_trim(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// Maximum nesting of collections. Deeper input is an error instead of a stack overflow.
pub const MAX_YAML_DEPTH: usize = 64;

const UNSAFE_KEYS: [&str; 3] = ["__proto__", "constructor", "prototype"];
const END_EXPECTED: &str = "end of the stream or a document separator is expected";

/// A YAML value, as js-yaml's JSON schema reads it.
#[derive(Debug, Clone, PartialEq)]
pub enum YamlValue {
    /// `null`, `~` or nothing.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number.
    Number(f64),
    /// A string.
    String(String),
    /// A sequence.
    Seq(Vec<YamlValue>),
    /// A mapping, in the order its keys were written.
    Map(YamlMap),
}

/// A mapping's entries, in the order they were written.
pub type YamlMap = Vec<(String, YamlValue)>;

impl YamlValue {
    /// The mapping, when this is one.
    pub fn as_map(&self) -> Option<&YamlMap> {
        match self {
            YamlValue::Map(m) => Some(m),
            _ => None,
        }
    }

    /// JavaScript truthiness.
    pub fn truthy(&self) -> bool {
        match self {
            YamlValue::Null => false,
            YamlValue::Bool(b) => *b,
            YamlValue::Number(n) => *n != 0.0 && !n.is_nan(),
            YamlValue::String(s) => !s.is_empty(),
            YamlValue::Seq(_) | YamlValue::Map(_) => true,
        }
    }

    /// JavaScript `String(value)`.
    pub fn to_js_string(&self) -> String {
        match self {
            YamlValue::Null => "null".into(),
            YamlValue::Bool(b) => b.to_string(),
            YamlValue::Number(n) => crate::jsnum::to_string(*n),
            YamlValue::String(s) => s.clone(),
            YamlValue::Seq(items) => items
                .iter()
                .map(|v| match v {
                    YamlValue::Null => String::new(),
                    v => v.to_js_string(),
                })
                .collect::<Vec<_>>()
                .join(","),
            YamlValue::Map(_) => "[object Object]".into(),
        }
    }

    /// JavaScript `Number(value)`.
    pub fn to_number(&self) -> f64 {
        match self {
            YamlValue::Null => 0.0,
            YamlValue::Bool(b) => f64::from(u8::from(*b)),
            YamlValue::Number(n) => *n,
            YamlValue::String(s) => crate::jsnum::parse_number(s),
            YamlValue::Seq(items) => match items.as_slice() {
                [] => 0.0,
                [_] => crate::jsnum::parse_number(&self.to_js_string()),
                _ => f64::NAN,
            },
            YamlValue::Map(_) => f64::NAN,
        }
    }
}

impl serde::Serialize for YamlValue {
    /// As JSON would hold it: maps keep their key order, and non-finite numbers are `null`.
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{SerializeMap, SerializeSeq};
        match self {
            YamlValue::Null => serializer.serialize_unit(),
            YamlValue::Bool(b) => serializer.serialize_bool(*b),
            YamlValue::Number(n) if n.is_finite() => serializer.serialize_f64(*n),
            YamlValue::Number(_) => serializer.serialize_unit(),
            YamlValue::String(s) => serializer.serialize_str(s),
            YamlValue::Seq(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            YamlValue::Map(entries) => {
                let mut map = serializer.serialize_map(Some(entries.len()))?;
                for (k, v) in entries {
                    map.serialize_entry(k, v)?;
                }
                map.end()
            }
        }
    }
}

/// Serializes an optional [`YamlMap`] as a map (for `#[serde(serialize_with)]`).
pub fn serialize_map<S: serde::Serializer>(
    map: &Option<YamlMap>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap;
    let Some(entries) = map else {
        return serializer.serialize_none();
    };
    let mut out = serializer.serialize_map(Some(entries.len()))?;
    for (k, v) in entries {
        out.serialize_entry(k, v)?;
    }
    out.end()
}

/// The value `key` has in `map`, if any.
pub fn get<'a>(map: &'a YamlMap, key: &str) -> Option<&'a YamlValue> {
    map.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// What [`parse_yaml`] read.
#[derive(Debug, Clone, PartialEq)]
pub struct YamlResult {
    /// The value (`Null` after an error).
    pub value: YamlValue,
    /// Errors (`YAML_SYNTAX`, `YAML_TOO_DEEP`) and warnings (`YAML_UNSAFE_KEY`).
    pub diagnostics: Vec<Diagnostic>,
}

struct YamlError {
    code: &'static str,
    message: String,
    start: usize,
    end: usize,
}

type R<T> = Result<T, YamlError>;

fn fail<T>(message: impl Into<String>, start: usize, end: usize) -> R<T> {
    Err(YamlError {
        code: "YAML_SYNTAX",
        message: message.into(),
        start,
        end: end.max(start),
    })
}

fn fail1<T>(message: impl Into<String>, start: usize) -> R<T> {
    fail(message, start, start + 1)
}

// ---- text helpers ------------------------------------------------------------------------

fn byte(s: &str, i: usize) -> Option<u8> {
    s.as_bytes().get(i).copied()
}

fn is_space_or_break(c: Option<u8>) -> bool {
    matches!(c, Some(b' ' | b'\t' | b'\n' | b'\r'))
}

fn js_trim_start(s: &str) -> &str {
    s.trim_start_matches(is_space)
}

fn js_trim_end(s: &str) -> &str {
    s.trim_end_matches(is_space)
}

/// What `scalar` and `anchors_mapping` fail with.
const NO_ANCHORS: &str = "tags, anchors and aliases (`!`, `&`, `*`) are not supported";

/// The leading white space's length in bytes, for offsets.
fn leading(s: &str) -> usize {
    s.len() - js_trim_start(s).len()
}

/// The leading white space's length in UTF-16 code units: upstream's indent column.
fn leading_units(s: &str) -> usize {
    s[..leading(s)].encode_utf16().count()
}

/// The byte offset of the first `units` code units of `s`'s leading white space.
fn units_to_bytes(s: &str, units: usize) -> usize {
    let mut n = 0;
    for (b, c) in s.char_indices() {
        if n >= units {
            return b;
        }
        n += c.len_utf16();
    }
    s.len()
}

/// Whether the character ending at byte `i` (exclusive) is `\s`.
fn space_before(s: &str, i: usize) -> bool {
    s.get(..i)
        .and_then(|h| h.chars().next_back())
        .is_some_and(is_space)
}

/// Whether the character starting at byte `i` is `\s`.
fn space_at(s: &str, i: usize) -> bool {
    s.get(i..)
        .and_then(|t| t.chars().next())
        .is_some_and(is_space)
}

fn line_end(s: &str, at: usize) -> usize {
    let b = s.as_bytes();
    let mut i = at;
    while i < b.len() && b[i] != b'\n' && b[i] != b'\r' {
        i += 1;
    }
    i
}

fn newline_at(s: &str, at: usize) -> usize {
    match byte(s, at) {
        Some(b'\n') => 1,
        Some(b'\r') if byte(s, at + 1) == Some(b'\n') => 2,
        Some(b'\r') => 1,
        _ => 0,
    }
}

fn is_seq_item(line: &str) -> bool {
    line == "-" || line.starts_with("- ")
}

fn lf(text: &str) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_owned()
    }
}

/// `key: rest` at the start of a line: the raw key and the offset where the value starts.
fn split_key(line: &str) -> Option<(&str, usize)> {
    let b = line.as_bytes();
    let at = |i: usize| b.get(i).copied();
    let first = at(0)?;
    let end;
    let mut colon;
    if first == b'"' || first == b'\'' {
        let mut i = 1;
        loop {
            if i >= b.len() {
                return None;
            }
            let c = b[i];
            if first == b'"' && c == b'\\' {
                i += 2;
            } else if c == first {
                if first == b'"' || at(i + 1) != Some(b'\'') {
                    break;
                }
                i += 2;
            } else {
                i += 1;
            }
        }
        end = i + 1;
        colon = end;
        while is_space_or_break(at(colon)) {
            colon += 1;
        }
        if at(colon) != Some(b':') {
            return None;
        }
    } else {
        let indicator = first == b'-' || first == b'?' || first == b':';
        let first_char = line.chars().next()?;
        let key_start = is_space(first_char) || "#:,[]{}&*!|>'\"%@`".contains(first_char);
        if !indicator && key_start {
            return None;
        }
        if indicator
            && (b.len() < 2
                || is_space_or_break(at(1))
                || at(1) == Some(b':')
                || at(1) == Some(b'#'))
        {
            return None;
        }
        colon = 1;
        while colon < b.len() {
            let c = b[colon];
            if c == b':' && (colon + 1 >= b.len() || is_space_or_break(at(colon + 1))) {
                break;
            }
            if c == b'#' && is_space_or_break(at(colon - 1)) {
                return None;
            }
            colon += 1;
        }
        if at(colon) != Some(b':') {
            return None;
        }
        let mut e = colon;
        while e > 0 && is_space_or_break(at(e - 1)) {
            e -= 1;
        }
        end = e;
    }
    let mut length = colon + 1;
    if length < b.len() && !is_space_or_break(at(length)) {
        return None;
    }
    while is_space_or_break(at(length)) {
        length += 1;
    }
    Some((&line[..end], length))
}

/// Folds the line breaks of a scalar: blanks around a break go, one break becomes a space, and
/// each further break stays.
fn fold(raw: &str) -> String {
    let text = lf(raw);
    if !text.contains('\n') {
        return text;
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let last = lines.len() - 1;
    let mut trimmed = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        let mut l: &str = line;
        if i > 0 {
            l = js_trim_start(l);
        }
        if i < last {
            l = js_trim_end(l);
        }
        trimmed.push(l);
    }
    let joined = trimmed.join("\n");
    let mut out = String::with_capacity(joined.len());
    let mut run = 0;
    for c in joined.chars() {
        if c == '\n' {
            run += 1;
            continue;
        }
        flush_breaks(&mut out, run);
        run = 0;
        out.push(c);
    }
    flush_breaks(&mut out, run);
    out
}

fn flush_breaks(out: &mut String, run: usize) {
    match run {
        0 => {}
        1 => out.push(' '),
        n => out.push_str(&"\n".repeat(n - 1)),
    }
}

fn strip_comment(s: &str) -> &str {
    let b = s.as_bytes();
    let mut quote = 0u8;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if quote != 0 {
            if c == b'\\' && quote == b'"' {
                i += 1;
            } else if c == quote {
                quote = 0;
            }
        } else if c == b'"' || c == b'\'' {
            quote = c;
        } else if c == b'#' && (i == 0 || b[i - 1] == b' ' || b[i - 1] == b'\t') {
            return &s[..i];
        }
        i += 1;
    }
    s
}

fn mapping_indicator(s: &str, value: bool) -> Option<usize> {
    let b = s.as_bytes();
    if value && matches!(b.first(), Some(b'"' | b'\'' | b'{' | b'[')) {
        return None;
    }
    (0..b.len())
        .find(|&i| b[i] == b':' && (i + 1 == b.len() || is_space_or_break(b.get(i + 1).copied())))
}

/// The first character in `[start, end)` that js-yaml refuses as non-printable, or `None`.
fn non_printable(src: &str, start: usize, end: usize) -> Option<usize> {
    let s = src.get(start..end)?;
    s.char_indices()
        .find(|&(_, c)| {
            let c = c as u32;
            (c < 0x20 && c != 0x09 && c != 0x0a && c != 0x0d)
                || ((0x7f..=0x9f).contains(&c) && c != 0x85)
                || c == 0xfffe
                || c == 0xffff
        })
        .map(|(i, _)| start + i)
}

fn plain_number(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let (sign, body) = match b.first() {
        Some(b'-' | b'+') => (b[0], &s[1..]),
        _ => (b'+', s),
    };
    let digits = |t: &str, ok: fn(u8) -> bool| !t.is_empty() && t.bytes().all(ok);
    let int = body == "0"
        || (body
            .as_bytes()
            .first()
            .is_some_and(|c| (b'1'..=b'9').contains(c))
            && digits(body, |c| c.is_ascii_digit()));
    if int || is_float(body) {
        return Some(crate::jsnum::parse_number(s));
    }
    let radix = |prefix: &str, ok: fn(u8) -> bool| -> Option<f64> {
        let rest = body.strip_prefix(prefix)?;
        if !digits(rest, ok) {
            return None;
        }
        let v = crate::jsnum::parse_number(body);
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
    if matches!(s, ".nan" | ".NaN" | ".NAN") {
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

fn unescape_double(body: &str, at: usize) -> R<String> {
    if !body.contains('\\') {
        return Ok(fold(body));
    }
    // `\\\n[ \t]*` (an escaped line break) goes first.
    let l = lf(body);
    let mut joined = String::with_capacity(l.len());
    let lb = l.as_bytes();
    let mut i = 0;
    while i < lb.len() {
        if lb[i] == b'\\' && lb.get(i + 1) == Some(&b'\n') {
            i += 2;
            while matches!(lb.get(i), Some(b' ' | b'\t')) {
                i += 1;
            }
            continue;
        }
        let c = l[i..].chars().next().unwrap_or('\0');
        joined.push(c);
        i += c.len_utf8();
    }
    let s = fold(&joined);
    let chars: Vec<char> = s.chars().collect();
    // UTF-16, as upstream builds it: escaped surrogate halves join into one character.
    let mut out: Vec<u16> = Vec::new();
    let push = |out: &mut Vec<u16>, c: char| out.extend(c.encode_utf16(&mut [0; 2]).iter());
    let mut k = 0;
    while k < chars.len() {
        let ch = chars[k];
        if ch != '\\' {
            push(&mut out, ch);
            k += 1;
            continue;
        }
        k += 1;
        let e = chars.get(k).copied();
        let len = match e {
            Some('x') => Some(2),
            Some('u') => Some(4),
            Some('U') => Some(8),
            _ => None,
        };
        if let Some(len) = len {
            let hex: String = chars.iter().skip(k + 1).take(len).collect();
            let code = if hex.len() == len && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                u32::from_str_radix(&hex, 16).ok()
            } else {
                None
            };
            match code.filter(|c| *c <= 0x10ffff) {
                Some(c) => match char::from_u32(c) {
                    Some(c) => push(&mut out, c),
                    // A lone surrogate half; String::from_utf16_lossy joins a pair.
                    None => out.push(c as u16),
                },
                None => return fail1("invalid escape sequence in a double quoted value", at),
            }
            k += len + 1;
            continue;
        }
        let rep = match e {
            Some('0') => '\0',
            Some('a') => '\x07',
            Some('b') => '\x08',
            Some('t') => '\t',
            Some('n') => '\n',
            Some('v') => '\x0b',
            Some('f') => '\x0c',
            Some('r') => '\r',
            Some('e') => '\x1b',
            Some(' ') => ' ',
            Some('"') => '"',
            Some('/') => '/',
            Some('\\') => '\\',
            Some('N') => '\u{85}',
            Some('_') => '\u{a0}',
            Some('L') => '\u{2028}',
            Some('P') => '\u{2029}',
            _ => return fail1("unknown escape sequence in a double quoted value", at),
        };
        push(&mut out, rep);
        k += 1;
    }
    Ok(String::from_utf16_lossy(&out))
}

// ---- the reader --------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Slot {
    AfterKey,
    AfterDash,
    Alone,
}

struct Reader<'a> {
    src: &'a str,
    start: usize,
    end: usize,
    warnings: Vec<Diagnostic>,
    lines: Vec<String>,
    at: Vec<usize>,
    raw: Vec<usize>,
    i: usize,
    /// The range of the last value read (upstream's tree mode node range).
    span: (usize, usize),
    /// The offset of a root flow collection, whose pairs go to `pairs`.
    root_flow: Option<usize>,
    /// The root mapping's keys and the ranges of their values, when asked for.
    pairs: Option<Vec<(String, Range)>>,
}

impl<'a> Reader<'a> {
    fn new(src: &'a str, start: usize, end: usize, indent: &str) -> Self {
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
            lines.push(text.to_owned());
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
            warnings: Vec::new(),
            lines,
            at,
            raw,
            i: 0,
            span: (start, start),
            root_flow: None,
            pairs: None,
        }
    }

    /// `at` moved on by as many UTF-16 code units as `text` has.
    fn shift(&self, at: usize, text: &str) -> usize {
        let mut units = text.encode_utf16().count();
        let mut i = at;
        for c in self.src[at.min(self.src.len())..].chars() {
            if units == 0 {
                break;
            }
            units = units.saturating_sub(c.len_utf16());
            i += c.len_utf8();
        }
        i + units
    }

    fn line(&self, i: usize) -> &str {
        self.lines.get(i).map_or("", String::as_str)
    }

    fn line_range(&self, i: usize) -> (usize, usize) {
        let text = self.line(i);
        let at = self.at.get(i).copied().unwrap_or(self.end);
        (at + leading(text), at + text.len())
    }

    fn skip_blank(&mut self) {
        while self.i < self.lines.len() {
            let line = self.line(self.i);
            let t = js_trim(line);
            // `---` is a document marker only at the start of a line, with at most blanks after
            // it (13.0.0-beta.6); indented, it is text.
            if !t.is_empty() && !t.starts_with('#') && (t != "---" || !line.starts_with('-')) {
                break;
            }
            self.i += 1;
        }
    }

    fn indent(&self) -> R<usize> {
        let line = self.line(self.i).as_bytes();
        let mut k = 0;
        while k < line.len() && line[k] == b' ' {
            k += 1;
        }
        if line.get(k) == Some(&b'\t') {
            return fail1(
                "tabs are not allowed for indentation",
                self.at.get(self.i).copied().unwrap_or(0) + k,
            );
        }
        Ok(k)
    }

    fn line_of(&self, offset: usize, from: usize) -> usize {
        // `raw` line starts: the offset before the fence indent is removed.
        let mut i = from;
        while i + 1 < self.raw.len() && self.raw[i + 1] <= offset {
            i += 1;
        }
        i
    }

    fn assign(
        &mut self,
        target: &mut YamlMap,
        seen: &mut std::collections::HashSet<String>,
        key: String,
        value: YamlValue,
        start: usize,
        end: usize,
    ) -> R<bool> {
        if UNSAFE_KEYS.contains(&key.as_str()) {
            self.warnings.push(Diagnostic::warning(
                "YAML_UNSAFE_KEY",
                format!("The key `{key}` is not allowed and was ignored."),
                Range::new(start, end),
            ));
            return Ok(false);
        }
        if !seen.insert(key.clone()) {
            return fail(format!("duplicated mapping key `{key}`"), start, end);
        }
        target.push((key, value));
        Ok(true)
    }

    fn depth(&self, depth: usize, at: usize) -> R<()> {
        if depth > MAX_YAML_DEPTH {
            return Err(YamlError {
                code: "YAML_TOO_DEEP",
                message: format!("nesting is deeper than {MAX_YAML_DEPTH} levels"),
                start: at,
                end: at + 1,
            });
        }
        Ok(())
    }

    fn scalar(&self, raw: &str, at: usize) -> R<YamlValue> {
        let s = js_trim(raw);
        match s {
            "" | "~" | "null" | "Null" | "NULL" => return Ok(YamlValue::Null),
            "true" | "True" | "TRUE" => return Ok(YamlValue::Bool(true)),
            "false" | "False" | "FALSE" => return Ok(YamlValue::Bool(false)),
            _ => {}
        }
        let c = s.as_bytes()[0];
        if matches!(c, b'!' | b'&' | b'*') {
            return fail1(NO_ANCHORS, at);
        }
        if c == b'@' || c == b'`' {
            return fail1(
                format!("`{}` is reserved and cannot start a plain value", c as char),
                at,
            );
        }
        if c != b'-' && c != b'+' && c != b'.' && !c.is_ascii_digit() {
            return Ok(YamlValue::String(s.to_owned()));
        }
        Ok(plain_number(s).map_or_else(|| YamlValue::String(s.to_owned()), YamlValue::Number))
    }

    fn plain_start(&self, text: &str, at: usize, slot: Slot) -> R<()> {
        let b = text.as_bytes();
        let c = b.first().copied();
        if (c == Some(b'-') || (c == Some(b'?') && slot == Slot::AfterKey)) && b.len() == 1 {
            return fail1("bad indentation of a mapping entry", at);
        }
        if matches!(c, Some(b']' | b'}' | b',' | b'%')) {
            return fail1("bad indentation of a mapping entry", at);
        }
        if matches!(c, Some(b'?' | b'-')) && is_space_or_break(b.get(1).copied()) {
            return fail1("bad indentation of a mapping entry", at);
        }
        if matches!(c, Some(b'|' | b'>')) {
            return fail1("a line break is expected", at);
        }
        Ok(())
    }

    fn printable(&self, start: usize, end: usize) -> R<()> {
        match non_printable(self.src, start, end) {
            Some(bad) => fail1("the stream contains non-printable characters", bad),
            None => Ok(()),
        }
    }

    fn printable_quoted(&self, start: usize, end: usize) -> R<()> {
        let b = self.src.as_bytes();
        for (i, &c) in b.iter().enumerate().take(end).skip(start) {
            if c < 0x20 && c != b'\t' && c != b'\n' && c != b'\r' {
                return fail1("expected valid JSON character", i);
            }
        }
        Ok(())
    }

    fn skip(&self, mut pos: usize, limit: usize) -> usize {
        let s = self.src;
        while pos < limit {
            match byte(s, pos) {
                Some(b' ' | b'\n' | b'\t' | b'\r') => pos += 1,
                Some(b'#') if pos == self.start || space_before(s, pos) => {
                    pos = line_end(s, pos).min(limit);
                }
                _ => break,
            }
        }
        pos
    }

    fn entry_start(&self, pos: usize, separated: bool) -> R<()> {
        if !separated {
            return fail1("missed comma between flow collection entries", pos);
        }
        if byte(self.src, pos) == Some(b',') {
            return fail1("expected the node content, but found ','", pos);
        }
        Ok(())
    }

    fn flow(
        &mut self,
        mut pos: usize,
        limit: usize,
        stops: &str,
        depth: usize,
    ) -> R<(YamlValue, usize)> {
        let s = self.src;
        pos = self.skip(pos, limit);
        let ch = byte(s, pos);
        let open = pos;
        if pos < limit && matches!(ch, Some(b'{' | b'[')) {
            self.depth(depth + 1, pos)?;
            let is_map = ch == Some(b'{');
            let close = if is_map { b'}' } else { b']' };
            let mut map = YamlMap::new();
            let mut seen = std::collections::HashSet::new();
            let mut list = Vec::new();
            pos += 1;
            let mut separated = true;
            let root = self.root_flow == Some(open) && is_map;
            loop {
                pos = self.skip(pos, limit);
                if pos >= limit {
                    return fail1(
                        format!(
                            "this `{}` is never closed with `{}`",
                            ch.unwrap_or(b'{') as char,
                            close as char
                        ),
                        open,
                    );
                }
                if byte(s, pos) == Some(close) {
                    self.span = (open, pos + 1);
                    let v = if is_map {
                        YamlValue::Map(map)
                    } else {
                        YamlValue::Seq(list)
                    };
                    return Ok((v, pos + 1));
                }
                self.entry_start(pos, separated)?;
                if is_map {
                    let key_at = pos;
                    let (key, p) = self.flow(pos, limit, ":,}", depth + 1)?;
                    pos = p;
                    let key_end = pos;
                    let name = key.to_js_string();
                    pos = self.skip(pos, limit);
                    let mut value = YamlValue::Null;
                    self.span = (pos, pos);
                    if byte(s, pos) == Some(b':') {
                        let (v, p) = self.flow(pos + 1, limit, ",}", depth + 1)?;
                        value = v;
                        pos = p;
                    }
                    let span = self.span;
                    if self.assign(&mut map, &mut seen, name.clone(), value, key_at, key_end)?
                        && root
                    {
                        self.record(name, span);
                    }
                } else {
                    let (value, p) = self.flow(pos, limit, ",]", depth + 1)?;
                    list.push(value);
                    pos = p;
                }
                pos = self.skip(pos, limit);
                separated = byte(s, pos) == Some(b',');
                if separated {
                    pos += 1;
                }
            }
        }
        if ch == Some(b'"') {
            let mut end = pos + 1;
            while end < limit && byte(s, end) != Some(b'"') {
                end += if byte(s, end) == Some(b'\\') { 2 } else { 1 };
            }
            if end >= limit {
                return fail1("this double quoted value is never closed", open);
            }
            self.printable_quoted(pos + 1, end)?;
            let value = unescape_double(&s[pos + 1..end], open)?;
            self.span = (open, end + 1);
            return Ok((YamlValue::String(value), end + 1));
        }
        if ch == Some(b'\'') {
            let mut end = pos + 1;
            while end < limit {
                if byte(s, end) == Some(b'\'') {
                    if byte(s, end + 1) != Some(b'\'') {
                        break;
                    }
                    end += 1;
                }
                end += 1;
            }
            if end >= limit {
                return fail1("this single quoted value is never closed", open);
            }
            self.printable_quoted(pos + 1, end)?;
            let value = fold(&s[pos + 1..end]).replace("''", "'");
            self.span = (open, end + 1);
            return Ok((YamlValue::String(value), end + 1));
        }
        let mut end = pos;
        let in_flow = !stops.is_empty();
        if in_flow && matches!(ch, Some(b'>' | b'|' | b'%')) {
            return fail1(
                format!(
                    "`{}` cannot start a plain value inside `{{…}}` or `[…]`",
                    ch.unwrap_or(b'>') as char
                ),
                pos,
            );
        }
        let flow_indicator = |c: Option<u8>| matches!(c, Some(b',' | b'[' | b']' | b'{' | b'}'));
        if in_flow && matches!(ch, Some(b'-' | b'?')) {
            let next = byte(s, pos + 1);
            if pos + 1 >= limit
                || flow_indicator(next)
                || (ch == Some(b'-') && is_space_or_break(next))
            {
                return fail1("missed comma between flow collection entries", pos);
            }
        }
        let stop_bytes = stops.as_bytes();
        while end < limit {
            let c = byte(s, end);
            let stop = c.is_some_and(|c| stop_bytes.contains(&c))
                || (in_flow
                    && ((c == Some(b':') && stop_bytes.contains(&b'}')) || flow_indicator(c)));
            let key_end = |i: usize| space_at(s, i) || flow_indicator(byte(s, i));
            if stop && (c != Some(b':') || end + 1 >= limit || key_end(end + 1)) {
                break;
            }
            if c == Some(b'#') && end > pos && space_before(s, end) {
                self.printable(pos, end)?;
                let value = self.scalar(&fold(js_trim(&s[pos..end])), pos)?;
                self.plain_span(pos, end);
                return Ok((value, line_end(s, end).min(limit)));
            }
            end += 1;
        }
        let end = floor_char(s, end);
        self.printable(pos, end)?;
        let value = self.scalar(&fold(js_trim(&s[pos..end])), pos)?;
        self.plain_span(pos, end);
        Ok((value, end))
    }

    /// The span of a plain flow scalar in `[start, end)`, without the blanks after it.
    fn plain_span(&mut self, start: usize, mut end: usize) {
        while end > start && is_space_or_break(byte(self.src, end - 1)) {
            end -= 1;
        }
        self.span = (start, end);
    }

    /// Records a root mapping pair, when pairs are asked for.
    fn record(&mut self, key: String, (start, end): (usize, usize)) {
        if let Some(pairs) = &mut self.pairs {
            pairs.push((key, Range::new(start, end)));
        }
    }

    fn block_scalar(&mut self, header: &str, parent_indent: isize) -> R<String> {
        let folded = header.starts_with('>');
        let chomp = if header.contains('-') {
            '-'
        } else if header.contains('+') {
            '+'
        } else {
            ' '
        };
        let explicit = header
            .bytes()
            .find(|c| (b'1'..=b'9').contains(c))
            .map(|c| isize::from(c - b'0'));
        let mut indent = explicit.map(|e| parent_indent + e);
        let mut out: Vec<String> = Vec::new();
        while self.i < self.lines.len() {
            let line = self.line(self.i).to_owned();
            if js_trim(&line).is_empty() {
                out.push(String::new());
                self.i += 1;
                continue;
            }
            let k = leading_units(&line) as isize;
            let ind = match indent {
                Some(ind) => ind,
                None => {
                    if k <= parent_indent {
                        break;
                    }
                    indent = Some(k);
                    k
                }
            };
            if k < ind {
                break;
            }
            let line_at = self.at[self.i];
            self.printable(line_at, line_at + line.len())?;
            out.push(line[units_to_bytes(&line, ind as usize)..].to_owned());
            self.i += 1;
        }
        let mut trailing = 0;
        while out.last().is_some_and(String::is_empty) {
            out.pop();
            trailing += 1;
        }
        let text = if folded {
            let mut text = String::new();
            let blank = |s: &str| s.starts_with([' ', '\t']);
            for i in 0..out.len() {
                let cur = &out[i];
                if i > 0 {
                    let prev = &out[i - 1];
                    if cur.is_empty() {
                        text.push('\n');
                    } else if !prev.is_empty() {
                        text.push(if blank(prev) || blank(cur) { '\n' } else { ' ' });
                    }
                }
                text.push_str(cur);
            }
            text
        } else {
            out.join("\n")
        };
        if out.is_empty() {
            return Ok(if chomp == '+' {
                "\n".repeat(trailing)
            } else {
                String::new()
            });
        }
        Ok(match chomp {
            '-' => text,
            '+' => text + &"\n".repeat(trailing + 1),
            _ => text + "\n",
        })
    }

    /// Whether `text`, the plain value on line `self.i - 1`, is an anchor over a nested block
    /// mapping (`k: &a` above `  x: 1`). `scalar` would reject the anchor, but the mapping's
    /// first line is read as the value's continuation and fails first, on its indentation (#774).
    fn anchors_mapping(&self, text: &str, indent: isize) -> bool {
        // `^&[^ \t\n\r]+$`
        let anchor = text
            .strip_prefix('&')
            .is_some_and(|r| !r.is_empty() && !r.chars().any(is_space));
        if !anchor {
            return false;
        }
        let mut j = self.i;
        while j < self.lines.len() && js_trim(self.line(j)).is_empty() {
            j += 1;
        }
        let line = if j < self.lines.len() {
            self.line(j)
        } else {
            ""
        };
        leading_units(line) as isize > indent && split_key(js_trim(line)).is_some()
    }

    fn inline_value(
        &mut self,
        rest: &str,
        at: usize,
        indent: isize,
        depth: usize,
        slot: Slot,
    ) -> R<YamlValue> {
        let first = rest.as_bytes().first().copied();
        if matches!(first, Some(b'|' | b'>')) && is_block_header(rest) {
            let header = self.i - 1;
            let value = self.block_scalar(rest, indent)?;
            // The range runs to the end of the last line with text (or of the header).
            let mut last = self.i - 1;
            while last > header && js_trim(self.line(last)).is_empty() {
                last -= 1;
            }
            let end = if last > header {
                self.at[last] + js_trim_end(self.line(last)).len()
            } else {
                at + js_trim_end(strip_comment(rest)).len()
            };
            self.span = (at, end);
            return Ok(YamlValue::String(value));
        }
        if matches!(first, Some(b'{' | b'[' | b'"' | b'\'')) {
            let (value, end) = self.flow(at, self.end, "", depth)?;
            let line = self.line_of(end, self.i - 1);
            let tail_end = line_end(self.src, end).min(self.end);
            let tail = strip_comment(&self.src[end..tail_end]);
            if !js_trim(tail).is_empty() {
                let from = end + leading(tail);
                return fail(
                    "unexpected content after a value",
                    from,
                    end + js_trim_end(tail).len(),
                );
            }
            self.i = line + 1;
            return Ok(value);
        }
        let body = strip_comment(rest);
        let mut text = js_trim(body).to_owned();
        // Upstream adds lengths in the trimmed text to `at`, the untrimmed start, in code units.
        let text_end = self.shift(at, &text);
        let mut last_end = text_end;
        self.printable(at, text_end)?;
        if self.anchors_mapping(&text, indent) {
            return fail1(NO_ANCHORS, at);
        }
        self.plain_start(&text, at, slot)?;
        if let Some(ind) = mapping_indicator(&text, true) {
            return fail1(
                "bad indentation of a mapping entry",
                self.shift(at, &text[..ind]),
            );
        }
        let mut commented = body.len() < rest.len();
        let mut broken = false;
        while self.i < self.lines.len() {
            let line = self.line(self.i).to_owned();
            if js_trim(&line).is_empty() {
                let mut j = self.i;
                while j < self.lines.len() && js_trim(self.line(j)).is_empty() {
                    j += 1;
                }
                if j >= self.lines.len() || leading_units(self.line(j)) as isize <= indent {
                    break;
                }
                text.push_str(&"\n".repeat(j - self.i));
                broken = true;
                self.i = j;
                continue;
            }
            if leading_units(&line) as isize <= indent {
                break;
            }
            let from = self.line_range(self.i).0;
            if line.starts_with('\t') {
                return fail1("tab characters must not be used in indentation", from - 1);
            }
            if js_trim_start(&line).starts_with('#') {
                commented = true;
                self.i += 1;
                continue;
            }
            if commented {
                return fail1("bad indentation of a mapping entry", from);
            }
            let line_body = strip_comment(&line);
            let more = js_trim(line_body);
            if line_body.len() < line.len() {
                commented = true;
            }
            if let Some(colon) = mapping_indicator(more, false) {
                let where_ = if split_key(more).is_some() {
                    from
                } else {
                    from + colon
                };
                return fail1("bad indentation of a mapping entry", where_);
            }
            self.printable(from, from + more.len())?;
            if !broken {
                text.push(' ');
            }
            text.push_str(more);
            broken = false;
            last_end = from + more.len();
            self.i += 1;
        }
        let cut = text.trim_end_matches('\n').len();
        text.truncate(cut);
        let value = self.scalar(&text, at)?;
        self.span = (at, last_end);
        Ok(value)
    }

    fn block(&mut self, min_indent: usize, depth: usize) -> R<YamlValue> {
        self.skip_blank();
        if self.i >= self.lines.len() {
            return Ok(YamlValue::Null);
        }
        let indent = self.indent()?;
        if indent < min_indent {
            return Ok(YamlValue::Null);
        }
        let line_at = self.at[self.i] + indent;
        self.depth(depth + 1, line_at)?;
        let line = self.line(self.i).get(indent..).unwrap_or("").to_owned();
        if is_seq_item(&line) {
            let mut out = Vec::new();
            let mut seq_end = line_at + 1;
            while self.i < self.lines.len() {
                self.skip_blank();
                if self.i >= self.lines.len() {
                    break;
                }
                if self.indent()? != indent {
                    break;
                }
                let cur = self.line(self.i).get(indent..).unwrap_or("").to_owned();
                if !is_seq_item(&cur) {
                    break;
                }
                let rest = &cur[1..];
                let pad = leading_units(rest) + 1;
                let rest_at = self.at[self.i] + indent + leading(rest) + 1;
                let dash_end = self.at[self.i] + indent + 1;
                self.span = (dash_end, dash_end);
                let body = js_trim(strip_comment(rest));
                if body.is_empty() {
                    self.i += 1;
                    out.push(self.block(indent + 1, depth + 1)?);
                } else if split_key(body).is_some() || is_seq_item(body) {
                    self.lines[self.i] = " ".repeat(indent + pad) + js_trim_start(rest);
                    // The rewritten line's columns count code units, but its offsets are bytes:
                    // white space such as U+00A0 is one unit and two bytes. Keep the body's
                    // offset (found by fuzzing).
                    self.at[self.i] = rest_at - (indent + pad);
                    out.push(self.block(indent + pad, depth + 1)?);
                } else {
                    self.i += 1;
                    out.push(self.inline_value(
                        js_trim(rest),
                        rest_at,
                        indent as isize,
                        depth + 1,
                        Slot::AfterDash,
                    )?);
                }
                seq_end = seq_end.max(dash_end).max(self.span.1);
            }
            self.span = (line_at, seq_end);
            return Ok(YamlValue::Seq(out));
        }
        if split_key(&line).is_none() {
            self.i += 1;
            return self.inline_value(
                js_trim(&line),
                line_at,
                min_indent as isize - 1,
                depth,
                Slot::Alone,
            );
        }
        let mut out = YamlMap::new();
        let mut seen = std::collections::HashSet::new();
        let mut map_end = line_at;
        while self.i < self.lines.len() {
            self.skip_blank();
            if self.i >= self.lines.len() {
                break;
            }
            let k = self.indent()?;
            if k < indent {
                break;
            }
            if k > indent {
                let (a, b) = self.line_range(self.i);
                return fail("bad indentation of a mapping entry", a, b);
            }
            let cur = self.line(self.i).get(indent..).unwrap_or("").to_owned();
            let Some((key_text, length)) = split_key(&cur) else {
                let (a, b) = self.line_range(self.i);
                return fail("can not read a block mapping entry", a, b);
            };
            let key_at = self.at[self.i] + indent;
            let key_end = key_at + key_text.len();
            let key = self.flow(key_at, key_end, "", depth)?.0.to_js_string();
            let rest = cur[length..].to_owned();
            let rest_at = key_at + length;
            self.i += 1;
            let mut value = YamlValue::Null;
            self.span = (rest_at, rest_at);
            if js_trim(strip_comment(&rest)).is_empty() {
                self.skip_blank();
                if self.i < self.lines.len() {
                    let next = self.indent()?;
                    let seq = is_seq_item(self.line(self.i).get(next..).unwrap_or(""));
                    if next > indent || (seq && next == indent) {
                        value = self.block(if seq { indent } else { indent + 1 }, depth + 1)?;
                    }
                }
            } else {
                value = self.inline_value(
                    js_trim(&rest),
                    rest_at,
                    indent as isize,
                    depth + 1,
                    Slot::AfterKey,
                )?;
            }
            let span = self.span;
            if self.assign(&mut out, &mut seen, key.clone(), value, key_at, key_end)? && depth == 0
            {
                self.record(key, span);
            }
            map_end = map_end.max(key_end + 1).max(span.1);
        }
        self.span = (line_at, map_end);
        Ok(YamlValue::Map(out))
    }

    fn read(&mut self) -> R<YamlValue> {
        let mut from = self.skip(self.start, self.end);
        // A document-start marker is not the document: what follows it says whether this is a
        // root flow document (D894, 13.0.0-beta.6). `skip_blank` passes the marker for a block
        // document.
        let l = self.line_of(from, 0);
        if self.at.get(l) == Some(&from) && l < self.lines.len() && js_trim(self.line(l)) == "---" {
            from = self.skip(from + 3, self.end);
        }
        if from < self.end && matches!(byte(self.src, from), Some(b'{' | b'[')) {
            self.root_flow = Some(from);
            let (value, end) = self.flow(from, self.end, "", 0)?;
            self.root_flow = None;
            let rest = self.skip(end, self.end);
            if rest >= self.end {
                return Ok(value);
            }
            // Read again as a block: the pairs come from that read.
            if let Some(pairs) = &mut self.pairs {
                pairs.clear();
            }
        }
        let value = self.block(0, 0)?;
        self.skip_blank();
        if self.i < self.lines.len() && js_trim(self.line(self.i)) != "..." {
            let (a, b) = self.line_range(self.i);
            return fail(END_EXPECTED, a, b);
        }
        Ok(value)
    }
}

fn ceil_char(s: &str, mut i: usize) -> usize {
    i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

fn floor_char(s: &str, mut i: usize) -> usize {
    i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// `^[|>][-+0-9]*[ \t]*(?:#.*)?$` (dot-all).
fn is_block_header(rest: &str) -> bool {
    let b = rest.as_bytes();
    let mut i = 1;
    while i < b.len() && (b[i] == b'-' || b[i] == b'+' || b[i].is_ascii_digit()) {
        i += 1;
    }
    let tail = rest[i..].trim_start_matches([' ', '\t']);
    tail.is_empty() || tail.starts_with('#')
}

/// Reads the YAML in `src[start..end]` (lines with `indent` removed from their starts).
pub fn parse_yaml_range(src: &str, start: usize, end: usize, indent: &str) -> YamlResult {
    read_range(src, start, end, indent, false).0
}

/// [`parse_yaml_range`], also returning the root mapping's keys with the byte ranges of their
/// values, as upstream's tree mode gives them for a valid document (a plain scalar without
/// the blanks after it, a quoted one with its quotes, a collection from its first character to
/// its last). Empty when the root is no mapping or the read failed.
pub fn parse_yaml_spans(src: &str, start: usize, end: usize) -> (YamlResult, Vec<(String, Range)>) {
    read_range(src, start, end, "", true)
}

fn read_range(
    src: &str,
    start: usize,
    end: usize,
    indent: &str,
    spans: bool,
) -> (YamlResult, Vec<(String, Range)>) {
    let mut reader = Reader::new(src, start, end, indent);
    if spans {
        reader.pairs = Some(Vec::new());
    }
    let result = match src[start..end].find('\0') {
        Some(i) => fail1("null byte is not allowed in input", start + i),
        None => reader.read(),
    };
    let mut diagnostics = reader.warnings;
    let pairs = reader.pairs.unwrap_or_default();
    match result {
        Ok(value) => (YamlResult { value, diagnostics }, pairs),
        Err(e) => {
            diagnostics.push(Diagnostic::error(
                e.code,
                format!("Invalid YAML: {}.", e.message),
                Range::new(floor_char(src, e.start), ceil_char(src, e.end)),
            ));
            (
                YamlResult {
                    value: YamlValue::Null,
                    diagnostics,
                },
                Vec::new(),
            )
        }
    }
}

/// Reads all of `src` as YAML.
pub fn parse_yaml(src: &str) -> YamlResult {
    parse_yaml_range(src, 0, src.len(), "")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(src: &str) -> YamlMap {
        let r = parse_yaml(src);
        assert!(r.diagnostics.is_empty(), "{:?}", r.diagnostics);
        r.value.as_map().cloned().expect("a map")
    }

    #[test]
    fn block_and_flow() {
        let m = map("shape: rect\nlabel: \"a\\tb\"\nw: 0x10\nlist: [1, two, 'th''ree']\n");
        assert_eq!(get(&m, "shape"), Some(&YamlValue::String("rect".into())));
        assert_eq!(get(&m, "label"), Some(&YamlValue::String("a\tb".into())));
        assert_eq!(get(&m, "w"), Some(&YamlValue::Number(16.0)));
        assert_eq!(
            get(&m, "list"),
            Some(&YamlValue::Seq(vec![
                YamlValue::Number(1.0),
                YamlValue::String("two".into()),
                YamlValue::String("th'ree".into())
            ]))
        );
        let f = map("{ shape: circle, label: \"x y\" }");
        assert_eq!(get(&f, "label"), Some(&YamlValue::String("x y".into())));
    }

    #[test]
    fn nested_and_block_scalars() {
        let m = map(
            "config:\n  flowchart:\n    curve: linear\ntext: |\n  a\n  b\nseq:\n  - 1\n  - k: v\n",
        );
        let config = get(&m, "config").and_then(YamlValue::as_map).unwrap();
        let flow = get(config, "flowchart")
            .and_then(YamlValue::as_map)
            .unwrap();
        assert_eq!(
            get(flow, "curve"),
            Some(&YamlValue::String("linear".into()))
        );
        assert_eq!(get(&m, "text"), Some(&YamlValue::String("a\nb\n".into())));
    }

    #[test]
    fn errors() {
        let r = parse_yaml("a: 1\na: 2\n");
        assert_eq!(r.diagnostics[0].code, "YAML_SYNTAX");
        assert_eq!(r.value, YamlValue::Null);
        let r = parse_yaml("{a: 1");
        assert_eq!(r.diagnostics[0].code, "YAML_SYNTAX");
        let r = parse_yaml("__proto__: 1\n");
        assert_eq!(r.diagnostics[0].code, "YAML_UNSAFE_KEY");
    }
}
