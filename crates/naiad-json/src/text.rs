// Ported from @mermaid-js/diagram-json 13.0.0-beta.5, `src/parser/text.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Strings and numbers as RFC 8259 defines them (spec #1519). The lexer finds where each ends;
//! these say whether it is valid, and where the first problem is. Text is in UTF-16 code
//! units, as upstream reads it, so an escaped half of a surrogate pair is kept as written.

/// A problem inside a token: where it starts (from the token's start), its length and the
/// message, all in UTF-16 code units.
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub at: usize,
    pub length: usize,
    pub message: &'static str,
}

const UNCLOSED: &str = "this string has no closing `\"`";
const CONTROL: &str = "a string cannot hold a tab or another control character as written; write \
                       it as an escape such as `\\t` or `\\u0009`";
const BAD_ESCAPE: &str = "unknown escape; a `\\` is followed by one of `\"`, `\\`, `/`, `b`, `f`, \
                          `n`, `r`, `t` or `u` and four hex digits";
const BAD_NUMBER: &str = "this is not a JSON number; write it as `12`, `-0.5` or `1e3`, with no \
                          leading zero and digits on both sides of the point";

const BACKSLASH: u16 = b'\\' as u16;
const DQUOTE: u16 = b'"' as u16;

fn hex(c: u16) -> Option<u16> {
    match c {
        0x30..=0x39 => Some(c - 0x30),
        0x41..=0x46 => Some(c - 0x41 + 10),
        0x61..=0x66 => Some(c - 0x61 + 10),
        _ => None,
    }
}

/// The escape that starts with the backslash at `at`: its unit and where it ends.
fn escape_at(image: &[u16], at: usize) -> Option<(u16, usize)> {
    let letter = image.get(at + 1).copied()?;
    let one = |c: u8| Some((u16::from(c), at + 2));
    match u8::try_from(letter).ok()? {
        b'"' => one(b'"'),
        b'\\' => one(b'\\'),
        b'/' => one(b'/'),
        b'b' => one(8),
        b'f' => one(12),
        b'n' => one(b'\n'),
        b'r' => one(b'\r'),
        b't' => one(b'\t'),
        b'u' => {
            let mut v = 0u16;
            for k in at + 2..at + 6 {
                v = v * 16 + hex(*image.get(k)?)?;
            }
            Some((v, at + 6))
        }
        _ => None,
    }
}

/// The text of the string token `image` (quotes included), escapes decoded, or the first
/// problem in it.
pub fn read_string(image: &[u16]) -> Result<Vec<u16>, Problem> {
    let last = image.len().wrapping_sub(1);
    let mut out = Vec::with_capacity(image.len());
    let mut from = 1;
    let mut j = 1;
    while j < image.len() {
        let c = image[j];
        if c == DQUOTE && j == last {
            out.extend_from_slice(&image[from..j]);
            return Ok(out);
        }
        if c < 0x20 {
            return Err(Problem {
                at: j,
                length: 1,
                message: CONTROL,
            });
        }
        if c != BACKSLASH {
            j += 1;
            continue;
        }
        let Some((unit, end)) = escape_at(image, j) else {
            return Err(Problem {
                at: j,
                length: 2.min(image.len() - j),
                message: BAD_ESCAPE,
            });
        };
        out.extend_from_slice(&image[from..j]);
        out.push(unit);
        from = end;
        j = end;
    }
    Err(Problem {
        at: 0,
        length: 1,
        message: UNCLOSED,
    })
}

/// `^-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?$`.
fn is_number(s: &[u16]) -> bool {
    let digit = |c: Option<&u16>| c.is_some_and(|&c| (0x30..=0x39).contains(&c));
    let mut i = 0;
    if s.first() == Some(&(b'-' as u16)) {
        i += 1;
    }
    match s.get(i) {
        Some(&0x30) => i += 1,
        Some(&c) if (0x31..=0x39).contains(&c) => {
            while digit(s.get(i)) {
                i += 1;
            }
        }
        _ => return false,
    }
    if s.get(i) == Some(&(b'.' as u16)) {
        i += 1;
        if !digit(s.get(i)) {
            return false;
        }
        while digit(s.get(i)) {
            i += 1;
        }
    }
    if matches!(s.get(i), Some(&0x45 | &0x65)) {
        i += 1;
        if matches!(s.get(i), Some(&0x2b | &0x2d)) {
            i += 1;
        }
        if !digit(s.get(i)) {
            return false;
        }
        while digit(s.get(i)) {
            i += 1;
        }
    }
    i == s.len()
}

/// The first problem of the number token `image`, if it has one.
pub fn number_problem(image: &[u16]) -> Option<Problem> {
    (!is_number(image)).then_some(Problem {
        at: 0,
        length: image.len(),
        message: BAD_NUMBER,
    })
}

/// JavaScript's `JSON.stringify` of a string: quoted, with `"`, `\`, the control characters
/// and lone surrogates escaped.
pub fn json_quote(s: &[u16]) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    escape_into(&mut out, s);
    out.push('"');
    out
}

/// The text of `s` with every unit a line of text cannot hold escaped as JSON escapes it.
fn escape_into(out: &mut String, s: &[u16]) {
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if (0xd800..0xdc00).contains(&c)
            && s.get(i + 1).is_some_and(|d| (0xdc00..0xe000).contains(d))
        {
            out.extend(char::decode_utf16([c, s[i + 1]]).map(|r| r.unwrap_or('\u{fffd}')));
            i += 2;
            continue;
        }
        escape_unit(out, c);
        i += 1;
    }
}

/// One unit as `JSON.stringify` writes it inside a string.
pub fn escape_unit(out: &mut String, c: u16) {
    match c {
        0x22 => out.push_str("\\\""),
        0x5c => out.push_str("\\\\"),
        8 => out.push_str("\\b"),
        12 => out.push_str("\\f"),
        10 => out.push_str("\\n"),
        13 => out.push_str("\\r"),
        9 => out.push_str("\\t"),
        0..0x20 | 0xd800..0xe000 => out.push_str(&format!("\\u{c:04x}")),
        _ => out.push(char::from_u32(u32::from(c)).unwrap_or('\u{fffd}')),
    }
}

/// UTF-16 text as a Rust string; a lone surrogate becomes U+FFFD.
pub fn lossy(s: &[u16]) -> String {
    String::from_utf16_lossy(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn reads_strings() {
        assert_eq!(read_string(&u(r#""a\nb""#)), Ok(u("a\nb")));
        assert_eq!(read_string(&u(r#""A""#)), Ok(u("A")));
        assert_eq!(read_string(&u(r#""\x""#)).unwrap_err().at, 1);
        assert_eq!(read_string(&u("\"a")).unwrap_err().message, UNCLOSED);
        assert_eq!(read_string(&u("\"a\tb\"")).unwrap_err().at, 2);
    }

    #[test]
    fn checks_numbers() {
        for ok in ["0", "-0", "12", "-0.5", "1e3", "1.5E-7"] {
            assert!(number_problem(&u(ok)).is_none(), "{ok}");
        }
        for bad in ["01", "1.", ".5", "-", "1e", "+1", "1-2"] {
            assert!(number_problem(&u(bad)).is_some(), "{bad}");
        }
    }

    #[test]
    fn quotes_like_json_stringify() {
        assert_eq!(json_quote(&u("a\"b\\c\u{1}")), r#""a\"b\\c\u0001""#);
        assert_eq!(json_quote(&[0xd800]), r#""\ud800""#);
        assert_eq!(json_quote(&u("😀")), "\"😀\"");
    }
}
