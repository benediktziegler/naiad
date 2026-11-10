// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/preprocess/{preprocess,frontmatter,
// directives,diagram-start}.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Preprocessing: find the front matter and the `%%{…}%%` directives and read them, without
//! rewriting the source. Every range is a byte offset into the original text. Merging their
//! config into a render's is [`crate::config`]'s job.

use crate::error::{Diagnostic, Range};
use crate::yaml::{YamlMap, YamlValue, get, parse_yaml_range};
use serde_json::{Map, Value};

/// The front matter block.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FrontMatter {
    /// The whole block, fences included.
    pub range: Range,
    /// The YAML between the fences.
    pub yaml_range: Range,
    /// `title:`, when set and truthy, as JavaScript's `String()` writes it.
    pub title: Option<String>,
    /// `config:`, when it is a mapping, with a truthy `displayMode:` moved into
    /// `gantt.displayMode` as v12 moved it.
    pub config: Option<YamlMap>,
}

/// A `%%{name: args}%%` directive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directive {
    /// The word after `%%{`.
    pub name: String,
    /// The directive, `%%{` to `}%%`.
    pub range: Range,
    /// The argument after the name and an optional `:`: a bare word as a string, otherwise
    /// the JSON value (`'` and `"` both quote strings, as v12 read them). `None` when there is
    /// none, the directive is not closed, or the JSON is not valid (an `INVALID_DIRECTIVE`
    /// warning).
    pub args: Option<Value>,
}

impl Directive {
    /// Whether it is an `init` (or `initialize`) directive.
    pub fn is_init(&self) -> bool {
        matches!(self.name.as_str(), "init" | "initialize")
    }
}

/// What [`preprocess`] found.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Preprocessed {
    /// Where the diagram text starts: after the front matter, or 0.
    pub body_start: usize,
    /// The front matter, if any.
    pub front_matter: Option<FrontMatter>,
    /// Directives after the front matter, in source order.
    pub directives: Vec<Directive>,
    /// Problems found.
    pub diagnostics: Vec<Diagnostic>,
}

/// White space as JavaScript's `\s` sees it.
pub fn is_space(c: char) -> bool {
    matches!(c, '\t'..='\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

/// JavaScript `String.prototype.trim`.
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(is_space)
}

fn is_hspace(c: char) -> bool {
    c != '\n' && c != '\r' && is_space(c)
}

/// Length of the line break at `at`: 2 for CRLF, 1 for LF or CR, else 0.
pub fn newline_at(src: &str, at: usize) -> usize {
    match src.as_bytes().get(at) {
        Some(b'\n') => 1,
        Some(b'\r') if src.as_bytes().get(at + 1) == Some(&b'\n') => 2,
        Some(b'\r') => 1,
        _ => 0,
    }
}

/// The offset of the next line break at or after `at`, or the end.
pub fn line_end(src: &str, at: usize) -> usize {
    src[at..].find(['\n', '\r']).map_or(src.len(), |i| at + i)
}

fn hspace(src: &str, at: usize) -> usize {
    src[at..]
        .char_indices()
        .find(|(_, c)| !is_hspace(*c))
        .map_or(src.len(), |(i, _)| at + i)
}

fn is_fence(src: &str, start: usize, end: usize, indent: &str) -> bool {
    let Some(rest) = src[start..].strip_prefix(indent) else {
        return false;
    };
    rest.starts_with("---") && hspace(src, start + indent.len() + 3) == end
}

/// Preprocess one diagram source. Linear in its length; never fails.
pub fn preprocess(src: &str) -> Preprocessed {
    let mut diagnostics = Vec::new();
    let (body_start, front_matter) = scan_front_matter(src, &mut diagnostics);
    let directives = scan_directives(src, body_start, &mut diagnostics);
    Preprocessed {
        body_start,
        front_matter,
        directives,
        diagnostics,
    }
}

fn scan_front_matter(src: &str, diagnostics: &mut Vec<Diagnostic>) -> (usize, Option<FrontMatter>) {
    // The opening fence is on the first non-blank line.
    let mut line_start = 0;
    loop {
        let first = hspace(src, line_start);
        let nl = newline_at(src, first);
        if nl == 0 {
            break;
        }
        line_start = first + nl;
    }
    let dash = hspace(src, line_start);
    let open_end = line_end(src, dash);
    let indent = &src[line_start..dash];
    if !is_fence(src, line_start, open_end, indent) {
        return (0, None);
    }
    let yaml_start = open_end + newline_at(src, open_end);
    let mut at = yaml_start;
    while at < src.len() {
        let end = line_end(src, at);
        if is_fence(src, at, end, indent) {
            let body_start = end + newline_at(src, end);
            let mut yaml_end = at;
            if yaml_end > yaml_start && src.as_bytes()[yaml_end - 1] == b'\n' {
                yaml_end -= 1;
            }
            if yaml_end > yaml_start && src.as_bytes()[yaml_end - 1] == b'\r' {
                yaml_end -= 1;
            }
            let fm = interpret(
                src,
                Range::new(line_start, body_start),
                Range::new(yaml_start, yaml_end),
                indent,
                diagnostics,
            );
            return (body_start, Some(fm));
        }
        if end >= src.len() {
            break;
        }
        at = end + newline_at(src, end);
    }
    let more = if indent.is_empty() {
        ""
    } else {
        "the same indent and "
    };
    diagnostics.push(Diagnostic::error(
        "UNCLOSED_FRONT_MATTER",
        format!("The front matter is never closed. Add a line with {more}`---` after it."),
        Range::new(src.len(), src.len()),
    ));
    (src.len(), None)
}

/// Reads the front matter's YAML: its diagnostics, `title` and `config`.
fn interpret(
    src: &str,
    range: Range,
    yaml_range: Range,
    indent: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> FrontMatter {
    let yaml = parse_yaml_range(src, yaml_range.start, yaml_range.end, indent);
    diagnostics.extend(yaml.diagnostics);
    let mut fm = FrontMatter {
        range,
        yaml_range,
        title: None,
        config: None,
    };
    let map = match &yaml.value {
        YamlValue::Null => return fm,
        YamlValue::Map(map) => map,
        _ => {
            diagnostics.push(Diagnostic::warning(
                "FRONT_MATTER_NOT_A_MAPPING",
                "The front matter should be a YAML mapping such as `title: …`; it was ignored.",
                yaml_range,
            ));
            return fm;
        }
    };
    // v12 keeps `title` only when truthy, as a string.
    if let Some(title) = get(map, "title").filter(|t| t.truthy()) {
        fm.title = Some(js_string(title));
    }
    match get(map, "config") {
        None | Some(YamlValue::Null) => {}
        Some(YamlValue::Map(config)) => fm.config = Some(config.clone()),
        Some(_) => diagnostics.push(Diagnostic::warning(
            "FRONT_MATTER_CONFIG",
            "The front matter `config` should be a mapping of config keys; it was ignored.",
            yaml_range,
        )),
    }
    // v12 keeps `displayMode` only when truthy, as a string, in the `gantt` section.
    if let Some(mode) = get(map, "displayMode").filter(|m| m.truthy()) {
        let mode = YamlValue::String(js_string(mode));
        let config = fm.config.get_or_insert_with(Vec::new);
        match config.iter_mut().find(|(k, _)| k == "gantt") {
            None => config.push((
                "gantt".into(),
                YamlValue::Map(vec![("displayMode".into(), mode)]),
            )),
            Some((_, gantt @ YamlValue::Null)) => {
                *gantt = YamlValue::Map(vec![("displayMode".into(), mode)]);
            }
            Some((_, YamlValue::Map(gantt))) => {
                match gantt.iter_mut().find(|(k, _)| k == "displayMode") {
                    Some((_, v)) => *v = mode,
                    None => gantt.push(("displayMode".into(), mode)),
                }
            }
            Some(_) => {}
        }
    }
    fm
}

/// JavaScript's `String(value)` for a YAML value.
fn js_string(value: &YamlValue) -> String {
    match value {
        YamlValue::Null => "null".into(),
        YamlValue::Bool(b) => b.to_string(),
        YamlValue::Number(n) => crate::jsnum::to_string(*n),
        YamlValue::String(s) => s.clone(),
        // `Array.prototype.join`: `null` items are empty.
        YamlValue::Seq(items) => items
            .iter()
            .map(|v| match v {
                YamlValue::Null => String::new(),
                v => js_string(v),
            })
            .collect::<Vec<_>>()
            .join(","),
        YamlValue::Map(_) => "[object Object]".into(),
    }
}

fn is_json_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn scan_directives(src: &str, from: usize, diagnostics: &mut Vec<Diagnostic>) -> Vec<Directive> {
    let b = src.as_bytes();
    let find = |pat: &str, at: usize| src.get(at..).and_then(|s| s.find(pat)).map(|i| at + i);
    let mut out = Vec::new();
    // Each search result is kept while later openers are still before it, and once a search
    // for `}%%` fails no later opener can close either: the scan stays linear.
    let mut closable = true;
    let mut close = 0;
    let mut eol = 0;
    let mut at = find("%%{", from);
    while let Some(open) = at {
        if closable && close < open + 3 {
            match find("}%%", open + 3) {
                Some(c) => close = c,
                None => closable = false,
            }
        }
        if !closable && eol < open {
            eol = line_end(src, open);
        }
        // An unclosed directive ends at the end of its line; its name must be inside it.
        let content_end = if closable { close } else { eol };
        let mut i = open + 3;
        while i < content_end && is_json_space(b[i]) {
            i += 1;
        }
        let name_start = i;
        while i < content_end && is_word(b[i]) {
            i += 1;
        }
        if name_start == i {
            at = find("%%{", open + 3);
            continue;
        }
        if closable {
            out.push(read_directive(
                src,
                open,
                (name_start, i),
                close,
                true,
                diagnostics,
            ));
            at = find("%%{", close + 3);
        } else {
            diagnostics.push(Diagnostic::error(
                "UNCLOSED_DIRECTIVE",
                "This directive is never closed. Add `}%%` after it.",
                Range::new(open, open + 3),
            ));
            out.push(read_directive(
                src,
                open,
                (name_start, i),
                content_end,
                false,
                diagnostics,
            ));
            at = find("%%{", content_end);
        }
    }
    out
}

/// Reads the directive at `open` whose name is `name` and whose content ends at
/// `content_end` (the `}%%` when `closed`).
fn read_directive(
    src: &str,
    open: usize,
    name: (usize, usize),
    content_end: usize,
    closed: bool,
    diagnostics: &mut Vec<Diagnostic>,
) -> Directive {
    let b = src.as_bytes();
    let end = if closed { content_end + 3 } else { content_end };
    let mut directive = Directive {
        name: src[name.0..name.1].to_owned(),
        range: Range::new(open, end),
        args: None,
    };
    let mut a = name.1;
    while a < content_end && is_json_space(b[a]) {
        a += 1;
    }
    if a < content_end && b[a] == b':' {
        a += 1;
    }
    while a < content_end && is_json_space(b[a]) {
        a += 1;
    }
    let mut z = content_end;
    while z > a && is_json_space(b[z - 1]) {
        z -= 1;
    }
    if z <= a || !closed {
        return directive;
    }
    if b[a..z].iter().all(|&c| is_word(c)) {
        directive.args = Some(Value::String(src[a..z].to_owned()));
        return directive;
    }
    let reader = JsonReader {
        src,
        end: z,
        name: &directive.name,
    };
    let mut unsafe_keys = Vec::new();
    match reader
        .value(a, 1, &mut unsafe_keys)
        .and_then(|(value, next)| {
            if next < z {
                Err(reader.fail("unexpected text after the value", reader.skip(next)))
            } else {
                Ok(value)
            }
        }) {
        Ok(value) => {
            diagnostics.append(&mut unsafe_keys);
            directive.args = Some(value);
        }
        Err(e) => {
            diagnostics.append(&mut unsafe_keys);
            let to = src[e.at..]
                .chars()
                .next()
                .map_or(e.at, |c| e.at + c.len_utf8());
            diagnostics.push(Diagnostic::warning(e.code, e.message, Range::new(e.at, to)));
        }
    }
    directive
}

/// Maximum nesting of arrays and objects in a directive argument.
pub const MAX_DIRECTIVE_DEPTH: usize = 64;

const UNSAFE_KEYS: [&str; 3] = ["__proto__", "constructor", "prototype"];

/// Why a directive's JSON does not read.
struct JsonError {
    code: &'static str,
    message: String,
    at: usize,
}

/// Strict JSON, with one v12 quirk kept: `'` and `"` are the same quote character, so a
/// string may open and close with either. Duplicate keys keep the last value, as `JSON.parse`
/// does.
struct JsonReader<'a> {
    src: &'a str,
    end: usize,
    name: &'a str,
}

impl JsonReader<'_> {
    fn fail(&self, detail: &str, at: usize) -> JsonError {
        self.fail_with("INVALID_DIRECTIVE", detail, at)
    }

    fn fail_with(&self, code: &'static str, detail: &str, at: usize) -> JsonError {
        JsonError {
            code,
            message: format!("The `{}` directive is not valid JSON: {detail}.", self.name),
            at,
        }
    }

    fn got(&self, at: usize) -> String {
        if at >= self.end {
            "the end of the directive".into()
        } else {
            format!("`{}`", char_at(self.src, at))
        }
    }

    fn byte(&self, at: usize) -> Option<u8> {
        self.src.as_bytes().get(at).copied()
    }

    fn skip(&self, mut at: usize) -> usize {
        while at < self.end && is_json_space(self.src.as_bytes()[at]) {
            at += 1;
        }
        at
    }

    fn is_quote(&self, at: usize) -> bool {
        at < self.end && matches!(self.byte(at), Some(b'"' | b'\''))
    }

    fn value(
        &self,
        at: usize,
        depth: usize,
        unsafe_keys: &mut Vec<Diagnostic>,
    ) -> Result<(Value, usize), JsonError> {
        let at = self.skip(at);
        let c = self.byte(at);
        if at < self.end && matches!(c, Some(b'{' | b'[')) {
            if depth > MAX_DIRECTIVE_DEPTH {
                return Err(self.fail_with(
                    "DIRECTIVE_TOO_DEEP",
                    &format!("nesting is deeper than {MAX_DIRECTIVE_DEPTH} levels"),
                    at,
                ));
            }
            return if c == Some(b'{') {
                self.object(at, depth, unsafe_keys)
            } else {
                self.array(at, depth, unsafe_keys)
            };
        }
        if self.is_quote(at) {
            return self.string(at).map(|(s, next)| (Value::String(s), next));
        }
        for (word, value) in [
            ("true", Value::Bool(true)),
            ("false", Value::Bool(false)),
            ("null", Value::Null),
        ] {
            if self.src[at..].starts_with(word) && at + word.len() <= self.end {
                return Ok((value, at + word.len()));
            }
        }
        if matches!(c, Some(b'-' | b'0'..=b'9')) {
            return self.number(at);
        }
        Err(self.fail(&format!("expected a value, got {}", self.got(at)), at))
    }

    fn object(
        &self,
        open: usize,
        depth: usize,
        unsafe_keys: &mut Vec<Diagnostic>,
    ) -> Result<(Value, usize), JsonError> {
        let mut out = Map::new();
        let mut at = self.skip(open + 1);
        if at < self.end && self.byte(at) == Some(b'}') {
            return Ok((Value::Object(out), at + 1));
        }
        loop {
            at = self.skip(at);
            if !self.is_quote(at) {
                return Err(self.fail(&format!("expected a string key, got {}", self.got(at)), at));
            }
            let key_at = at;
            let (key, next) = self.string(at)?;
            at = self.skip(next);
            if at >= self.end || self.byte(at) != Some(b':') {
                return Err(self.fail(&format!("expected `:`, got {}", self.got(at)), at));
            }
            let (value, next) = self.value(at + 1, depth + 1, unsafe_keys)?;
            at = next;
            if UNSAFE_KEYS.contains(&key.as_str()) {
                unsafe_keys.push(Diagnostic::warning(
                    "DIRECTIVE_UNSAFE_KEY",
                    format!("The key `{key}` is not allowed and was ignored."),
                    Range::new(key_at, key_at + key.len() + 2),
                ));
            } else {
                js_insert(&mut out, key, value);
            }
            at = self.skip(at);
            match self.byte(at).filter(|_| at < self.end) {
                Some(b'}') => return Ok((Value::Object(out), at + 1)),
                Some(b',') => at += 1,
                _ => {
                    return Err(
                        self.fail(&format!("expected `,` or `}}`, got {}", self.got(at)), at)
                    );
                }
            }
        }
    }

    fn array(
        &self,
        open: usize,
        depth: usize,
        unsafe_keys: &mut Vec<Diagnostic>,
    ) -> Result<(Value, usize), JsonError> {
        let mut out = Vec::new();
        let mut at = self.skip(open + 1);
        if at < self.end && self.byte(at) == Some(b']') {
            return Ok((Value::Array(out), at + 1));
        }
        loop {
            let (value, next) = self.value(at, depth + 1, unsafe_keys)?;
            out.push(value);
            at = self.skip(next);
            match self.byte(at).filter(|_| at < self.end) {
                Some(b']') => return Ok((Value::Array(out), at + 1)),
                Some(b',') => at += 1,
                _ => {
                    return Err(
                        self.fail(&format!("expected `,` or `]`, got {}", self.got(at)), at)
                    );
                }
            }
        }
    }

    fn string(&self, open: usize) -> Result<(String, usize), JsonError> {
        let s = self.src.as_bytes();
        // UTF-16 code units, as JavaScript builds the string: `\u` escapes may pair up.
        let mut out: Vec<u16> = Vec::new();
        let mut at = open + 1;
        let mut run = at;
        loop {
            if at >= self.end {
                return Err(self.fail("the string is never closed", open));
            }
            let c = s[at];
            if c == b'"' || c == b'\'' {
                out.extend(self.src[run..at].encode_utf16());
                return Ok((String::from_utf16_lossy(&out), at + 1));
            }
            if c == b'\n' || c == b'\r' {
                return Err(self.fail("line breaks in strings must be written as `\\n`", at));
            }
            if c < b' ' {
                return Err(self.fail("control characters in strings must be escaped", at));
            }
            if c != b'\\' {
                at += 1;
                continue;
            }
            out.extend(self.src[run..at].encode_utf16());
            let e = s.get(at + 1).copied();
            if e == Some(b'u') {
                let hex = s
                    .get(at + 2..at + 6)
                    .filter(|h| at + 6 <= self.end && h.iter().all(u8::is_ascii_hexdigit));
                let Some(hex) = hex else {
                    return Err(self.fail("`\\u` needs four hex digits", at));
                };
                let hex = std::str::from_utf8(hex).expect("ASCII hex digits");
                out.push(u16::from_str_radix(hex, 16).expect("four hex digits"));
                at += 6;
            } else if let Some(unit) = e.and_then(escape).filter(|_| at + 1 < self.end) {
                out.push(unit);
                at += 2;
            } else {
                return Err(self.fail("unknown escape sequence", at));
            }
            run = at;
        }
    }

    fn number(&self, start: usize) -> Result<(Value, usize), JsonError> {
        let s = self.src.as_bytes();
        let digits = |mut at: usize| {
            while at < self.end && s[at].is_ascii_digit() {
                at += 1;
            }
            at
        };
        let mut at = start;
        if s[at] == b'-' {
            at += 1;
        }
        let int_start = at;
        if s.get(at) == Some(&b'0') {
            at += 1;
        } else {
            at = digits(at);
        }
        if at == int_start || at > self.end {
            return Err(self.fail("expected a digit", at));
        }
        if at < self.end && s[at] == b'.' {
            let frac = digits(at + 1);
            if frac == at + 1 {
                return Err(self.fail("expected a digit", frac));
            }
            at = frac;
        }
        if at < self.end && matches!(s[at], b'e' | b'E') {
            at += 1;
            if at < self.end && matches!(s[at], b'+' | b'-') {
                at += 1;
            }
            let exp = digits(at);
            if exp == at {
                return Err(self.fail("expected a digit", at));
            }
            at = exp;
        }
        let n: f64 = self.src[start..at].parse().unwrap_or(f64::NAN);
        Ok((js_number(n), at))
    }
}

/// What a JSON escape after `\\` stands for (`\\'` is `"`, as v12 swapped quotes).
fn escape(c: u8) -> Option<u16> {
    Some(match c {
        b'"' | b'\'' => '"' as u16,
        b'\\' => '\\' as u16,
        b'/' => '/' as u16,
        b'b' => 0x08,
        b'f' => 0x0c,
        b'n' => '\n' as u16,
        b'r' => '\r' as u16,
        b't' => '\t' as u16,
        _ => return None,
    })
}

/// The character at byte `at` (which may be inside one: the rest of it then).
fn char_at(src: &str, at: usize) -> &str {
    let mut end = at + 1;
    while end < src.len() && !src.is_char_boundary(end) {
        end += 1;
    }
    let mut start = at;
    while start > 0 && !src.is_char_boundary(start) {
        start -= 1;
    }
    &src[start..end.min(src.len())]
}

/// A JavaScript number as JSON holds it: whole numbers as integers, `Infinity` and `NaN`,
/// which JSON cannot hold, as `null`.
pub fn js_number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
        // `-0` is `0` once written, as JSON.stringify writes it.
        #[allow(clippy::cast_possible_truncation)]
        return Value::from(n as i64);
    }
    serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)
}

/// Whether `key` is an array index, which JavaScript objects list first, in numeric order.
fn is_index(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 10
        && key.bytes().all(|c| c.is_ascii_digit())
        && (key == "0" || !key.starts_with('0'))
        && key.parse::<u64>().is_ok_and(|n| n < u64::from(u32::MAX))
}

/// Sets `key` in a JavaScript object: an existing key keeps its place, a new array index goes
/// before the other keys, in numeric order, and any other new key last.
pub fn js_insert(map: &mut Map<String, Value>, key: String, value: Value) {
    if map.contains_key(&key) || !is_index(&key) {
        map.insert(key, value);
        return;
    }
    let n: u64 = key.parse().expect("an index");
    let at = map
        .keys()
        .position(|k| !is_index(k) || k.parse::<u64>().is_ok_and(|m| m > n))
        .unwrap_or(map.len());
    map.shift_insert(at, key, value);
}

/// Skip white space and `%%` comments. A `%%{` stops the skip only where a directive starts.
fn skip_trivia(src: &str, from: usize, directive_at: &[usize]) -> usize {
    let mut i = from;
    loop {
        i = src[i..]
            .char_indices()
            .find(|(_, c)| !is_space(*c))
            .map_or(src.len(), |(k, _)| i + k);
        let rest = &src[i..];
        if !rest.starts_with("%%") || (rest[2..].starts_with('{') && directive_at.contains(&i)) {
            return i;
        }
        match rest.find('\n') {
            Some(k) => i += k,
            None => return src.len(),
        }
    }
}

/// Offset of the diagram keyword: after front matter, directives, `%%` comments and white
/// space.
pub fn diagram_start(src: &str, pre: &Preprocessed) -> usize {
    let starts: Vec<usize> = pre.directives.iter().map(|d| d.range.start).collect();
    let mut i = skip_trivia(src, pre.body_start, &starts);
    for d in &pre.directives {
        if d.range.end <= i {
            continue;
        }
        if d.range.start > i {
            break;
        }
        i = skip_trivia(src, d.range.end, &starts);
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_matter_reads_yaml() {
        let pre = preprocess("---\ntitle: >\n  folded\n  title\nconfig:\n  pie: {}\n---\npie");
        let fm = pre.front_matter.unwrap();
        assert_eq!(fm.title.as_deref(), Some("folded title\n"));
        assert_eq!(fm.config.unwrap()[0].0, "pie");
        let pre = preprocess("---\ntitle: 'Pets' # a comment\n---\npie");
        assert_eq!(pre.front_matter.unwrap().title.as_deref(), Some("Pets"));
        let pre = preprocess("---\ntitle: 12\nconfig: 3\n---\npie");
        assert_eq!(pre.front_matter.unwrap().title.as_deref(), Some("12"));
        assert_eq!(pre.diagnostics[0].code, "FRONT_MATTER_CONFIG");
        let pre = preprocess("---\n- a\n---\npie");
        assert_eq!(pre.diagnostics[0].code, "FRONT_MATTER_NOT_A_MAPPING");
    }

    #[test]
    fn front_matter_title_and_start() {
        let src = "---\ntitle: \"Pets\"\n---\n%%{init: {}}%%\n%% hi\n  pie\n";
        let pre = preprocess(src);
        assert_eq!(
            pre.front_matter.as_ref().unwrap().title.as_deref(),
            Some("Pets")
        );
        assert_eq!(pre.directives.len(), 1);
        assert!(src[diagram_start(src, &pre)..].starts_with("pie"));
    }

    #[test]
    fn unclosed_front_matter_swallows_the_body() {
        let pre = preprocess("---\ntitle: x\npie");
        assert_eq!(pre.body_start, 16);
        assert_eq!(pre.diagnostics[0].code, "UNCLOSED_FRONT_MATTER");
    }
}
