// Ported from @mermaid-js/diagram-sankey 13.0.0-alpha.1, `src/parser/values.ts`,
// `src/parser/names.ts` and `src/parser/ids.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Sankey values as v12 read them (`parseFloat` of the trimmed value field), node names as its
//! record action read them, and the AST ids of nodes and links.

use std::collections::HashMap;

use naiad_core::jsnum;

fn is_digit(c: u8) -> bool {
    c.is_ascii_digit()
}

fn is_sign(c: Option<&u8>) -> bool {
    matches!(c, Some(b'+' | b'-'))
}

fn digits_end(s: &[u8], i: usize) -> usize {
    let mut j = i;
    while j < s.len() && is_digit(s[j]) {
        j += 1;
    }
    j
}

/// The length of the prefix of `s` that `parseFloat` reads: an optional sign, then `Infinity`
/// or digits with an optional fraction and exponent; 0 when it reads none. `s` is trimmed.
pub fn number_end(s: &str) -> usize {
    let b = s.as_bytes();
    let from = usize::from(is_sign(b.first()));
    if b[from..].starts_with(b"Infinity") {
        return from + 8;
    }
    let mut i = digits_end(b, from);
    let mut digits = i - from;
    if b.get(i) == Some(&b'.') {
        let j = digits_end(b, i + 1);
        digits += j - i - 1;
        if digits > 0 {
            i = j;
        }
    }
    if digits == 0 {
        return 0;
    }
    if !matches!(b.get(i), Some(b'e' | b'E')) {
        return i;
    }
    let at = if is_sign(b.get(i + 1)) { i + 2 } else { i + 1 };
    let end = digits_end(b, at);
    if end > at { end } else { i }
}

/// A value field as v12 read it: the number, and the text after it when there is any.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    /// `parseFloat` of the field.
    pub value: f64,
    /// What `parseFloat` left, blanks before it trimmed.
    pub rest: Option<String>,
}

/// Reads a (trimmed) value field as v12 did.
pub fn read_value(text: &str) -> Read {
    let end = number_end(text);
    let value = if end == 0 {
        f64::NAN
    } else {
        jsnum::parse_number(&text[..end])
    };
    if end == 0 || end == text.len() {
        Read { value, rest: None }
    } else {
        Read {
            value,
            rest: Some(
                text[end..]
                    .trim_start_matches(|c: char| naiad_core::parser_kit::is_space(c as u32))
                    .to_owned(),
            ),
        }
    }
}

/// The `SANKEY_VALUE_TRAILING_TEXT` message for a value with text after its number.
pub fn trailing_text_message(text: &str, read: &Read) -> String {
    format!(
        "Only the number at the start of the value \"{text}\" is read ({}): the text \"{}\" after it is ignored.",
        jsnum::to_string(read.value),
        read.rest.as_deref().unwrap_or("")
    )
}

/// Whether the layout draws `value` as it is: a finite number of 0 or more.
pub fn drawable(value: f64) -> bool {
    value >= 0.0 && value != f64::INFINITY
}

/// Why the layout does not draw `value` as it is, for messages.
pub fn invalidity(value: f64) -> &'static str {
    if value.is_nan() {
        "is not a number"
    } else if value == f64::INFINITY {
        "is not a finite number"
    } else if value < 0.0 {
        "is negative"
    } else {
        ""
    }
}

/// A node name as v12's record action read its field: trimmed, and `""` read as `"`.
pub fn field_name(raw: &str) -> String {
    let trimmed = naiad_core::preprocess::js_trim(raw);
    trimmed.replace("\"\"", "\"")
}

/// `node:<name>`, the name escaped as core's AST ids escape it.
pub fn node_ast_id(name: &str) -> String {
    format!("node:{}", naiad_core::parser_kit::esc_name(name))
}

/// Hands out the link ids of one parse, counting rows per source and target.
#[derive(Debug, Default)]
pub struct LinkIds {
    seen: HashMap<(usize, usize), usize>,
}

impl LinkIds {
    /// `link:<source>-><target>`, then `@2`, `@3`, … for later rows between the same nodes.
    pub fn next(&mut self, source: &str, target: &str, from: usize, to: usize) -> String {
        let n = self.seen.entry((from, to)).or_insert(0);
        *n += 1;
        let id = format!(
            "link:{}->{}",
            naiad_core::parser_kit::esc_name(source),
            naiad_core::parser_kit::esc_name(target)
        );
        if *n == 1 { id } else { format!("{id}@{n}") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_float_prefixes() {
        assert_eq!(number_end("12.5"), 4);
        assert_eq!(number_end("-.5e3x"), 5);
        assert_eq!(number_end("1e"), 1);
        assert_eq!(number_end("."), 0);
        assert_eq!(number_end("+Infinityx"), 9);
        let r = read_value("1 2");
        assert_eq!((r.value, r.rest.as_deref()), (1.0, Some("2")));
        assert!(read_value("x").value.is_nan());
    }
}
