// Ported from @mermaid-js/diagram-usecase 13.0.0-alpha.1, `src/parser/json.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The objects of `json id @{ … }`: read with the order their properties were written in, as
//! v12's `PropertyOrderCollector` and `JSON.parse` did together (a repeated key keeps its first
//! place and its last value), and the rows of the table they are drawn as.

use std::collections::HashMap;

use naiad_core::jsnum;

/// How deeply a JSON value may nest. Upstream has no limit (its recursion fails far deeper);
/// deeper input is invalid here.
pub const DEPTH_LIMIT: usize = 500;

/// A JSON value. An object keeps its properties in the order they were first written.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Json {
    /// `null`.
    #[default]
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

/// Where a JSON text goes wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonError {
    /// Invalid: the UTF-16 offset in the text, and what was expected there.
    Invalid(usize, &'static str),
    /// Nested deeper than [`DEPTH_LIMIT`].
    TooDeep,
}

struct Walk<'a> {
    text: &'a [u16],
    offset: usize,
    depth: usize,
}

type R<T> = Result<T, JsonError>;

const fn u(c: u8) -> u16 {
    c as u16
}

fn is_digit(c: Option<u16>) -> bool {
    c.is_some_and(|c| (u(b'0')..=u(b'9')).contains(&c))
}

impl Walk<'_> {
    fn at(&self) -> Option<u16> {
        self.text.get(self.offset).copied()
    }

    fn bad<T>(&self, at: usize, expected: &'static str) -> R<T> {
        Err(JsonError::Invalid(at, expected))
    }

    fn blanks(&mut self) {
        while matches!(self.at(), Some(32 | 9 | 10 | 13)) {
            self.offset += 1;
        }
    }

    fn value(&mut self) -> R<Json> {
        self.blanks();
        match self.at() {
            Some(c) if c == u(b'{') || c == u(b'[') => {
                self.depth += 1;
                if self.depth > DEPTH_LIMIT {
                    return Err(JsonError::TooDeep);
                }
                let v = if c == u(b'{') {
                    self.object()
                } else {
                    self.array()
                };
                self.depth -= 1;
                v
            }
            Some(c) if c == u(b'"') => self.string().map(Json::Str),
            Some(c) if c == u(b't') => self.literal("true", Json::Bool(true)),
            Some(c) if c == u(b'f') => self.literal("false", Json::Bool(false)),
            Some(c) if c == u(b'n') => self.literal("null", Json::Null),
            c if c == Some(u(b'-')) || is_digit(c) => self.number(),
            _ => self.bad(self.offset, "a value"),
        }
    }

    fn object(&mut self) -> R<Json> {
        self.offset += 1;
        let mut props: Vec<(String, Json)> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        self.blanks();
        if self.at() == Some(u(b'}')) {
            self.offset += 1;
            return Ok(Json::Obj(props));
        }
        while self.offset < self.text.len() {
            if self.at() != Some(u(b'"')) {
                return self.bad(self.offset, "a key in double quotes");
            }
            let key = self.string()?;
            self.blanks();
            if self.at() != Some(u(b':')) {
                return self.bad(self.offset, "`:` after the key");
            }
            self.offset += 1;
            let v = self.value()?;
            match index.get(&key) {
                Some(&i) => props[i].1 = v,
                None => {
                    index.insert(key.clone(), props.len());
                    props.push((key, v));
                }
            }
            self.blanks();
            if self.at() == Some(u(b'}')) {
                self.offset += 1;
                return Ok(Json::Obj(props));
            }
            if self.at() != Some(u(b',')) {
                return self.bad(self.offset, "`,` or `}`");
            }
            self.offset += 1;
            self.blanks();
        }
        self.bad(self.offset, "a key in double quotes")
    }

    fn array(&mut self) -> R<Json> {
        self.offset += 1;
        let mut items = Vec::new();
        self.blanks();
        if self.at() == Some(u(b']')) {
            self.offset += 1;
            return Ok(Json::Arr(items));
        }
        while self.offset < self.text.len() {
            items.push(self.value()?);
            self.blanks();
            if self.at() == Some(u(b']')) {
                self.offset += 1;
                return Ok(Json::Arr(items));
            }
            if self.at() != Some(u(b',')) {
                return self.bad(self.offset, "`,` or `]`");
            }
            self.offset += 1;
            self.blanks();
        }
        self.bad(self.offset, "a value")
    }

    /// A string from its opening quote, decoded.
    fn string(&mut self) -> R<String> {
        self.offset += 1;
        let mut out: Vec<u16> = Vec::new();
        while self.offset < self.text.len() {
            let at = self.offset;
            let c = self.text[self.offset];
            self.offset += 1;
            if c == u(b'"') {
                return Ok(String::from_utf16_lossy(&out));
            }
            if c < 0x20 {
                return self.bad(at, "no line break or control character");
            }
            if c != u(b'\\') {
                out.push(c);
                continue;
            }
            let escape_at = self.offset;
            let e = self.at();
            self.offset += 1;
            match e.and_then(|e| u8::try_from(e).ok()) {
                Some(b'"') => out.push(u(b'"')),
                Some(b'\\') => out.push(u(b'\\')),
                Some(b'/') => out.push(u(b'/')),
                Some(b'b') => out.push(8),
                Some(b'f') => out.push(12),
                Some(b'n') => out.push(10),
                Some(b'r') => out.push(13),
                Some(b't') => out.push(9),
                Some(b'u') => {
                    let unit = self.text.get(self.offset..self.offset + 4);
                    let hex = unit.and_then(|h| String::from_utf16(h).ok()).and_then(|h| {
                        if h.chars().all(|c| c.is_ascii_hexdigit()) {
                            u16::from_str_radix(&h, 16).ok()
                        } else {
                            None
                        }
                    });
                    match hex {
                        Some(v) => out.push(v),
                        None => return self.bad(self.offset, "four hex digits"),
                    }
                    self.offset += 4;
                }
                _ => return self.bad(escape_at, "an escape such as `\\n` or `\\\"`"),
            }
        }
        self.bad(self.offset, "the closing `\"`")
    }

    fn literal(&mut self, word: &str, v: Json) -> R<Json> {
        for (k, ch) in word.bytes().enumerate() {
            if self.text.get(self.offset + k) != Some(&u(ch)) {
                return self.bad(
                    self.offset + k,
                    match word {
                        "true" => "`true`",
                        "false" => "`false`",
                        _ => "`null`",
                    },
                );
            }
        }
        self.offset += word.len();
        Ok(v)
    }

    fn number(&mut self) -> R<Json> {
        let start = self.offset;
        if self.at() == Some(u(b'-')) {
            self.offset += 1;
        }
        if self.at() == Some(u(b'0')) {
            self.offset += 1;
        } else if is_digit(self.at()) {
            while is_digit(self.at()) {
                self.offset += 1;
            }
        } else {
            return self.bad(self.offset, "a digit");
        }
        if self.at() == Some(u(b'.')) {
            self.offset += 1;
            if !is_digit(self.at()) {
                return self.bad(self.offset, "a digit");
            }
            while is_digit(self.at()) {
                self.offset += 1;
            }
        }
        if matches!(self.at(), Some(c) if c == u(b'e') || c == u(b'E')) {
            self.offset += 1;
            if matches!(self.at(), Some(c) if c == u(b'+') || c == u(b'-')) {
                self.offset += 1;
            }
            if !is_digit(self.at()) {
                return self.bad(self.offset, "a digit");
            }
            while is_digit(self.at()) {
                self.offset += 1;
            }
        }
        let s = String::from_utf16_lossy(&self.text[start..self.offset]);
        Ok(Json::Num(s.parse().unwrap_or(f64::NAN)))
    }
}

/// The value the JSON text `text` (UTF-16) holds, or where it goes wrong.
pub fn parse_ordered_json(text: &[u16]) -> Result<Json, JsonError> {
    let mut w = Walk {
        text,
        offset: 0,
        depth: 0,
    };
    w.blanks();
    let v = w.value()?;
    w.blanks();
    if w.offset != text.len() {
        return w.bad(w.offset, "the end of the object");
    }
    Ok(v)
}

/// A JSON scalar's cell text.
fn scalar(v: &Json) -> String {
    match v {
        Json::Str(s) => s.clone(),
        Json::Null => "null".into(),
        Json::Bool(b) => b.to_string(),
        Json::Num(n) => jsnum::to_string(*n),
        Json::Arr(_) | Json::Obj(_) => String::new(),
    }
}

/// One row as v12 made it: the key, the accessible key and the value.
pub type Row = (String, String, String);

/// The table rows of a JSON object (v12's `flattenJsonRows`): one row per scalar, keyed by
/// its dotted path (`items[0].name`); a scalar array is one row per item, the key on the
/// first only; an empty array or object is one row (`[]`, `{}`).
pub fn json_rows(value: &Json) -> Vec<Row> {
    let mut rows = Vec::new();
    visit(value, String::new(), &mut rows);
    rows
}

fn visit(current: &Json, path: String, rows: &mut Vec<Row>) {
    match current {
        Json::Arr(items) => {
            if items.is_empty() {
                rows.push((path.clone(), path, "[]".into()));
                return;
            }
            let scalars = items
                .iter()
                .all(|i| !matches!(i, Json::Arr(_) | Json::Obj(_)));
            for (index, item) in items.iter().enumerate() {
                if scalars {
                    let key = if index == 0 {
                        path.clone()
                    } else {
                        String::new()
                    };
                    rows.push((key, path.clone(), scalar(item)));
                } else {
                    visit(item, format!("{path}[{index}]"), rows);
                }
            }
        }
        Json::Obj(props) => {
            if props.is_empty() {
                rows.push((path.clone(), path, "{}".into()));
                return;
            }
            for (key, v) in props {
                let p = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                visit(v, p, rows);
            }
        }
        _ => rows.push((path.clone(), path, scalar(current))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Result<Json, JsonError> {
        parse_ordered_json(&s.encode_utf16().collect::<Vec<_>>())
    }

    #[test]
    fn keeps_first_place_and_last_value() {
        let v = p(r#"{ "b": 1, "a": 2, "b": 3 }"#).unwrap();
        assert_eq!(
            v,
            Json::Obj(vec![
                ("b".into(), Json::Num(3.0)),
                ("a".into(), Json::Num(2.0))
            ])
        );
    }

    #[test]
    fn reports_where_and_what() {
        assert_eq!(p(r#"{ "a": }"#), Err(JsonError::Invalid(7, "a value")));
        assert_eq!(
            p(r#"{ "a" 1 }"#),
            Err(JsonError::Invalid(6, "`:` after the key"))
        );
    }

    #[test]
    fn stops_deep_nesting() {
        let deep = "[".repeat(DEPTH_LIMIT + 1);
        assert_eq!(p(&format!("{{\"a\":{deep}}}")), Err(JsonError::TooDeep));
    }

    #[test]
    fn rows() {
        let v = p(r#"{ "a": [1, 2], "b": { "c": null }, "d": [], "e": [{ "f": true }] }"#).unwrap();
        let r = json_rows(&v);
        assert_eq!(r[0], ("a".into(), "a".into(), "1".into()));
        assert_eq!(r[1], ("".into(), "a".into(), "2".into()));
        assert_eq!(r[2], ("b.c".into(), "b.c".into(), "null".into()));
        assert_eq!(r[3], ("d".into(), "d".into(), "[]".into()));
        assert_eq!(r[4], ("e[0].f".into(), "e[0].f".into(), "true".into()));
    }
}
