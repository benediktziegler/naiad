// Ported from @mermaid-js/diagram-json 13.0.0-beta.5, `src/parser/path.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Paths (D793): how a value is named, written the way a box header shows it. `$` is the
//! document, `fruits[0].details` goes through a key, an index and a key, and a key that is not
//! an identifier is written `["first name"]`, in double quotes with JSON string escapes.

use crate::text::{Problem, json_quote, read_string};

/// The document's path.
pub const ROOT_PATH: &str = "$";

const BAD_PATH: &str = "this is not a path; write it as the headers do: `key`, `key[0].other`, \
                        `[\"a key\"]` or `$` for the document";

fn ident_start(c: u16) -> bool {
    matches!(c, 0x41..=0x5a | 0x61..=0x7a | 0x5f | 0x24)
}

fn ident_part(c: u16) -> bool {
    ident_start(c) || (0x30..=0x39).contains(&c)
}

/// `/^[A-Za-z_$][A-Za-z0-9_$]*$/`.
fn is_identifier(key: &[u16]) -> bool {
    key.first().is_some_and(|&c| ident_start(c)) && key.iter().all(|&c| ident_part(c))
}

/// The path of key `key` of the object at `parent`.
pub fn key_path(parent: &str, key: &[u16]) -> String {
    let base = if parent == ROOT_PATH { "" } else { parent };
    // A top-level key `$` is quoted, or its path would be the document's.
    if !is_identifier(key) || (base.is_empty() && key == [0x24]) {
        return format!("{base}[{}]", json_quote(key));
    }
    let key = String::from_utf16_lossy(key);
    if base.is_empty() {
        key
    } else {
        format!("{base}.{key}")
    }
}

/// The path of item `index` of the array at `parent`.
pub fn index_path(parent: &str, index: usize) -> String {
    format!("{parent}[{index}]")
}

fn bad(at: usize, len: usize) -> Problem {
    Problem {
        at,
        length: len - at,
        message: BAD_PATH,
    }
}

/// The end of the bare key at `at`, if one starts there.
fn bare_end(text: &[u16], at: usize) -> Option<usize> {
    if !text.get(at).is_some_and(|&c| ident_start(c)) {
        return None;
    }
    let mut j = at + 1;
    while text.get(j).is_some_and(|&c| ident_part(c)) {
        j += 1;
    }
    Some(j)
}

/// The end of the quoted key that opens at `at`, after its closing quote.
fn quoted_end(text: &[u16], at: usize) -> Option<usize> {
    let mut j = at + 1;
    while j < text.len() {
        match text[j] {
            0x22 => return Some(j + 1),
            0x5c => j += 1,
            _ => {}
        }
        j += 1;
    }
    None
}

/// The segment at `i` (`.key`, `[0]` or `["key"]`) after `path`: the longer path and where the
/// segment ends.
fn segment(text: &[u16], i: usize, path: &str) -> Result<(String, usize), Problem> {
    let n = text.len();
    if text[i] == u16::from(b'.') {
        let end = bare_end(text, i + 1).ok_or_else(|| bad(i, n))?;
        return Ok((key_path(path, &text[i + 1..end]), end));
    }
    if text[i] != u16::from(b'[') {
        return Err(bad(i, n));
    }
    if text.get(i + 1) == Some(&0x22) {
        let end = quoted_end(text, i + 1)
            .filter(|&e| text.get(e) == Some(&0x5d))
            .ok_or_else(|| bad(i, n))?;
        let key = read_string(&text[i + 1..end]).map_err(|p| Problem {
            at: p.at + i + 1,
            ..p
        })?;
        return Ok((key_path(path, &key), end + 1));
    }
    // `(?:0|[1-9][0-9]*)\]`
    let mut j = i + 1;
    match text.get(j) {
        Some(&0x30) => j += 1,
        Some(&c) if (0x31..=0x39).contains(&c) => {
            while text.get(j).is_some_and(|c| (0x30..=0x39).contains(c)) {
                j += 1;
            }
        }
        _ => return Err(bad(i, n)),
    }
    if text.get(j) != Some(&0x5d) {
        return Err(bad(i, n));
    }
    // `Number(…)` of the digits, written back as JavaScript writes the number.
    let digits = String::from_utf16_lossy(&text[i + 1..j]);
    let index = naiad_core::jsnum::parse_number(&digits);
    Ok((
        format!("{path}[{}]", naiad_core::jsnum::to_string(index)),
        j + 1,
    ))
}

/// The path `text` names, as the model writes it (D793), or its first problem: `$` alone, or
/// followed by `.key` or `[…]`, is the document; a path that starts with a key or `[…]` starts
/// at the document. A quoted key is decoded, so `["first name"]` is `["first name"]` and
/// `["fruits"]` is `fruits`.
pub fn read_path(text: &[u16]) -> Result<String, Problem> {
    let n = text.len();
    let (mut path, mut end) = if text.first() == Some(&0x24)
        && (n == 1 || text[1] == u16::from(b'.') || text[1] == u16::from(b'['))
    {
        (ROOT_PATH.to_owned(), 1)
    } else if text.first() == Some(&u16::from(b'[')) {
        (ROOT_PATH.to_owned(), 0)
    } else {
        let end = bare_end(text, 0).ok_or_else(|| bad(0, n))?;
        (key_path(ROOT_PATH, &text[..end]), end)
    };
    while end < n {
        (path, end) = segment(text, end, &path)?;
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Result<String, usize> {
        read_path(&s.encode_utf16().collect::<Vec<_>>()).map_err(|e| e.at)
    }

    #[test]
    fn reads_paths() {
        assert_eq!(p("$"), Ok("$".into()));
        assert_eq!(p("fruits[0].name"), Ok("fruits[0].name".into()));
        assert_eq!(p("$.a"), Ok("a".into()));
        assert_eq!(p(r#"["fruits"]"#), Ok("fruits".into()));
        assert_eq!(p(r#"["first name"]"#), Ok(r#"["first name"]"#.into()));
        assert_eq!(p(r#"["$"]"#), Ok(r#"["$"]"#.into()));
        assert_eq!(p("a[01]"), Err(1));
        assert_eq!(p("1a"), Err(0));
        assert_eq!(p("a."), Err(1));
    }
}
