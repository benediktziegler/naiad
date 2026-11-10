// Ported from mermaid 12.3.0, `src/diagrams/usecase/parser/usecaseJson.ts` and
// `flattenJsonRows` in `src/diagrams/usecase/usecaseDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The JSON objects of `json id @{ … }`: `JSON.parse` with the order the properties were
//! written in (v12 keeps it beside the value, as `propertyOrder`), and the rows of the table
//! they are drawn as.

use naiad_core::jsnum;

/// How deeply a JSON value may nest. `JSON.parse` has no limit; deeper input fails with
/// `DEPTH_LIMIT`.
pub const DEPTH_LIMIT: usize = 500;

/// A JSON value. An object keeps its properties in the order they were first written; a
/// repeated key replaces the value in place, as `JSON.parse` and v12's `propertyOrder` do.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number.
    Num(f64),
    /// A string.
    Str(String),
    /// An array.
    Arr(Vec<Json>),
    /// An object.
    Obj(Vec<(String, Json)>),
}

/// Why a JSON text does not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonError {
    /// Not JSON: the byte offset where it breaks.
    Invalid(usize),
    /// JSON, but its root is not an object.
    NotObject,
    /// Nested deeper than [`DEPTH_LIMIT`].
    TooDeep,
}

struct Reader<'a> {
    s: &'a [u8],
    text: &'a str,
    i: usize,
    depth: usize,
}

type R<T> = Result<T, JsonError>;

impl Reader<'_> {
    fn ws(&mut self) {
        while matches!(self.s.get(self.i), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn bad<T>(&self) -> R<T> {
        Err(JsonError::Invalid(self.i))
    }

    fn value(&mut self) -> R<Json> {
        self.ws();
        match self.s.get(self.i) {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => self.string().map(Json::Str),
            Some(b't') => self.literal("true", Json::Bool(true)),
            Some(b'f') => self.literal("false", Json::Bool(false)),
            Some(b'n') => self.literal("null", Json::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => self.bad(),
        }
    }

    fn enter(&mut self) -> R<()> {
        self.depth += 1;
        if self.depth > DEPTH_LIMIT {
            return Err(JsonError::TooDeep);
        }
        self.i += 1;
        self.ws();
        Ok(())
    }

    fn object(&mut self) -> R<Json> {
        self.enter()?;
        let mut props: Vec<(String, Json)> = Vec::new();
        if self.s.get(self.i) == Some(&b'}') {
            self.i += 1;
            self.depth -= 1;
            return Ok(Json::Obj(props));
        }
        loop {
            if self.s.get(self.i) != Some(&b'"') {
                return self.bad();
            }
            let key = self.string()?;
            self.ws();
            if self.s.get(self.i) != Some(&b':') {
                return self.bad();
            }
            self.i += 1;
            let value = self.value()?;
            match props.iter_mut().find(|(k, _)| *k == key) {
                Some(slot) => slot.1 = value,
                None => props.push((key, value)),
            }
            self.ws();
            match self.s.get(self.i) {
                Some(b'}') => {
                    self.i += 1;
                    self.depth -= 1;
                    return Ok(Json::Obj(props));
                }
                Some(b',') => {
                    self.i += 1;
                    self.ws();
                }
                _ => return self.bad(),
            }
        }
    }

    fn array(&mut self) -> R<Json> {
        self.enter()?;
        let mut items = Vec::new();
        if self.s.get(self.i) == Some(&b']') {
            self.i += 1;
            self.depth -= 1;
            return Ok(Json::Arr(items));
        }
        loop {
            items.push(self.value()?);
            self.ws();
            match self.s.get(self.i) {
                Some(b']') => {
                    self.i += 1;
                    self.depth -= 1;
                    return Ok(Json::Arr(items));
                }
                Some(b',') => {
                    self.i += 1;
                }
                _ => return self.bad(),
            }
        }
    }

    fn hex4(&mut self) -> R<u32> {
        let h = self
            .text
            .get(self.i..self.i + 4)
            .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
        let Some(h) = h else {
            return self.bad();
        };
        self.i += 4;
        Ok(u32::from_str_radix(h, 16).unwrap_or(0))
    }

    /// A string. A lone surrogate (which a Rust string cannot hold) reads as U+FFFD.
    fn string(&mut self) -> R<String> {
        self.i += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.text[self.i..].chars().next() else {
                return self.bad();
            };
            match c {
                '"' => {
                    self.i += 1;
                    return Ok(out);
                }
                c if (c as u32) < 32 => return self.bad(),
                '\\' => {
                    self.i += 1;
                    let e = self.s.get(self.i).copied();
                    self.i += 1;
                    match e {
                        Some(b'"') => out.push('"'),
                        Some(b'\\') => out.push('\\'),
                        Some(b'/') => out.push('/'),
                        Some(b'b') => out.push('\u{8}'),
                        Some(b'f') => out.push('\u{c}'),
                        Some(b'n') => out.push('\n'),
                        Some(b'r') => out.push('\r'),
                        Some(b't') => out.push('\t'),
                        Some(b'u') => {
                            let u = self.hex4()?;
                            if (0xD800..0xDC00).contains(&u)
                                && self.s.get(self.i) == Some(&b'\\')
                                && self.s.get(self.i + 1) == Some(&b'u')
                            {
                                let save = self.i;
                                self.i += 2;
                                let lo = self.hex4()?;
                                if (0xDC00..0xE000).contains(&lo) {
                                    let c = 0x10000 + ((u - 0xD800) << 10) + (lo - 0xDC00);
                                    out.push(char::from_u32(c).unwrap_or('\u{FFFD}'));
                                    continue;
                                }
                                self.i = save;
                            }
                            out.push(char::from_u32(u).unwrap_or('\u{FFFD}'));
                        }
                        _ => {
                            self.i -= 1;
                            return self.bad();
                        }
                    }
                }
                c => {
                    out.push(c);
                    self.i += c.len_utf8();
                }
            }
        }
    }

    fn literal(&mut self, word: &str, value: Json) -> R<Json> {
        for b in word.bytes() {
            if self.s.get(self.i) != Some(&b) {
                return self.bad();
            }
            self.i += 1;
        }
        Ok(value)
    }

    fn digits(&mut self) -> usize {
        let from = self.i;
        while self.s.get(self.i).is_some_and(u8::is_ascii_digit) {
            self.i += 1;
        }
        self.i - from
    }

    fn number(&mut self) -> R<Json> {
        let from = self.i;
        if self.s.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        match self.s.get(self.i) {
            Some(b'0') => self.i += 1,
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return self.bad(),
        }
        if self.s.get(self.i) == Some(&b'.') {
            self.i += 1;
            if self.digits() == 0 {
                return self.bad();
            }
        }
        if matches!(self.s.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.s.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if self.digits() == 0 {
                return self.bad();
            }
        }
        Ok(Json::Num(
            self.text[from..self.i].parse().unwrap_or(f64::NAN),
        ))
    }
}

/// `parseOrderedJsonObject`: the object `text` holds.
///
/// # Errors
///
/// When `text` is not JSON, its root is not an object, or it nests too deeply.
pub fn parse_object(text: &str) -> Result<Json, JsonError> {
    let mut r = Reader {
        s: text.as_bytes(),
        text,
        i: 0,
        depth: 0,
    };
    let v = r.value()?;
    r.ws();
    if r.i != text.len() {
        return r.bad();
    }
    match v {
        Json::Obj(_) => Ok(v),
        _ => Err(JsonError::NotObject),
    }
}

/// A row of a JSON table: its key (empty after the first element of a scalar array), the key
/// screen readers get, and the value.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonRow {
    /// The key shown.
    pub key: String,
    /// The full key.
    pub accessible_key: String,
    /// The value.
    pub value: String,
}

/// `displayJsonScalar`.
fn scalar(v: &Json) -> String {
    match v {
        Json::Str(s) => s.clone(),
        Json::Null => "null".to_owned(),
        Json::Bool(b) => b.to_string(),
        Json::Num(n) => jsnum::to_string(*n),
        Json::Arr(_) | Json::Obj(_) => String::new(),
    }
}

/// `flattenJsonRows`: one row per scalar, keyed by its path (`a.b[0].c`), every cell passed
/// through `sanitize`.
pub fn rows(value: &Json, sanitize: &dyn Fn(&str) -> String) -> Vec<JsonRow> {
    let mut out = Vec::new();
    visit(value, String::new(), &mut out, sanitize);
    out
}

fn push(
    out: &mut Vec<JsonRow>,
    key: &str,
    accessible: &str,
    value: &str,
    s: &dyn Fn(&str) -> String,
) {
    out.push(JsonRow {
        key: s(key),
        accessible_key: s(accessible),
        value: s(value),
    });
}

fn visit(v: &Json, path: String, out: &mut Vec<JsonRow>, s: &dyn Fn(&str) -> String) {
    match v {
        Json::Arr(items) => {
            if items.is_empty() {
                push(out, &path, &path, "[]", s);
                return;
            }
            if items
                .iter()
                .all(|i| !matches!(i, Json::Arr(_) | Json::Obj(_)))
            {
                for (i, item) in items.iter().enumerate() {
                    push(
                        out,
                        if i == 0 { &path } else { "" },
                        &path,
                        &scalar(item),
                        s,
                    );
                }
                return;
            }
            for (i, item) in items.iter().enumerate() {
                visit(item, format!("{path}[{i}]"), out, s);
            }
        }
        Json::Obj(props) => {
            if props.is_empty() {
                push(out, &path, &path, "{}", s);
                return;
            }
            for (k, item) in props {
                let child = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                visit(item, child, out, s);
            }
        }
        _ => push(out, &path, &path, &scalar(v), s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_written_order_and_replaces_repeated_keys() {
        let v = parse_object(r#"{"b": 1, "a": {"x": [1, "y"]}, "b": [], "c": {}}"#).unwrap();
        let rows = rows(&v, &|s| s.to_owned());
        let flat: Vec<_> = rows
            .iter()
            .map(|r| format!("{}|{}|{}", r.key, r.accessible_key, r.value))
            .collect();
        assert_eq!(flat, ["b|b|[]", "a.x|a.x|1", "|a.x|y", "c|c|{}"]);
    }

    #[test]
    fn rejects_what_json_parse_rejects() {
        assert_eq!(parse_object("[1]"), Err(JsonError::NotObject));
        assert!(matches!(
            parse_object("{\"a\": 01}"),
            Err(JsonError::Invalid(_))
        ));
        assert!(matches!(
            parse_object("{\"a\": 1,}"),
            Err(JsonError::Invalid(_))
        ));
        let deep = format!("{{\"a\":{}1{}}}", "[".repeat(600), "]".repeat(600));
        assert_eq!(parse_object(&deep), Err(JsonError::TooDeep));
    }

    #[test]
    fn writes_numbers_as_javascript() {
        let v = parse_object(r#"{"a": 1e21, "b": -0, "c": 1.50, "d": 1e400}"#).unwrap();
        let values: Vec<_> = rows(&v, &|s| s.to_owned())
            .into_iter()
            .map(|r| r.value)
            .collect();
        assert_eq!(values, ["1e+21", "0", "1.5", "Infinity"]);
    }
}
