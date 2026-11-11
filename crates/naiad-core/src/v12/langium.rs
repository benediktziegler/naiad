// Ported from @mermaid-js/parser 2.0.1 (the parser mermaid 12.3.0 uses),
// `src/language/common/common.langium` (the common terminals, as Chevrotain matches them) and
// `src/language/common/valueConverter.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The terminals every Mermaid 12 Langium grammar shares, and their value converters. Each
//! matcher takes the text and a byte offset and returns where its match ends, or `None`.

use crate::preprocess::{is_space, js_trim};

/// One of the common text tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Common {
    /// `title …`.
    Title,
    /// `accTitle: …`.
    AccTitle,
    /// `accDescr: …` or `accDescr { … }`.
    AccDescr,
}

/// `[\t ]*` from `i`.
pub fn hspace(s: &[u8], mut i: usize) -> usize {
    while i < s.len() && (s[i] == b' ' || s[i] == b'\t') {
        i += 1;
    }
    i
}

/// The end of the line at `i` (`[^\n\r]*`).
pub fn line_end(s: &[u8], mut i: usize) -> usize {
    while i < s.len() && s[i] != b'\n' && s[i] != b'\r' {
        i += 1;
    }
    i
}

/// `[^\n\r]*?(?=%%)|[^\n\r]*` from `i`: up to the first `%%` on the line, or the line's end.
pub fn until_comment(s: &[u8], i: usize) -> usize {
    let end = line_end(s, i);
    s[i..end]
        .windows(2)
        .position(|w| w == b"%%")
        .map_or(end, |p| i + p)
}

/// `/[\t ]*accDescr(?:[\t ]*:(…)|\s*{([^}]*)})/`.
pub fn acc_descr(text: &str, i: usize) -> Option<usize> {
    let s = text.as_bytes();
    let j = hspace(s, i);
    if !s[j..].starts_with(b"accDescr") {
        return None;
    }
    let k = j + 8;
    let colon = hspace(s, k);
    if s.get(colon) == Some(&b':') {
        return Some(until_comment(s, colon + 1));
    }
    let mut b = k;
    for c in text[k..].chars() {
        if !is_space(c) {
            break;
        }
        b += c.len_utf8();
    }
    if s.get(b) != Some(&b'{') {
        return None;
    }
    let close = s[b + 1..].iter().position(|&c| c == b'}')?;
    Some(b + 1 + close + 1)
}

/// `/[\t ]*accTitle[\t ]*:(…)/`.
pub fn acc_title(s: &[u8], i: usize) -> Option<usize> {
    let j = hspace(s, i);
    if !s[j..].starts_with(b"accTitle") {
        return None;
    }
    let k = hspace(s, j + 8);
    (s.get(k) == Some(&b':')).then(|| until_comment(s, k + 1))
}

/// `/[\t ]*title(?:[\t ][^\n\r]*?(?=%%)|[\t ][^\n\r]*|)/`.
pub fn title(s: &[u8], i: usize) -> Option<usize> {
    let j = hspace(s, i);
    if !s[j..].starts_with(b"title") {
        return None;
    }
    let k = j + 5;
    if matches!(s.get(k), Some(b' ' | b'\t')) {
        Some(until_comment(s, k + 1))
    } else {
        Some(k)
    }
}

/// `/0|[1-9][0-9]*(?!\.)/`.
pub fn int(s: &[u8], i: usize) -> Option<usize> {
    match s.get(i)? {
        b'0' => Some(i + 1),
        b'1'..=b'9' => {
            let mut j = i + 1;
            while j < s.len() && s[j].is_ascii_digit() {
                j += 1;
            }
            // Before a `.`, `[0-9]*` backtracks one digit: that shorter match is followed by
            // a digit, so `12.5` lexes `1`.
            if s.get(j) != Some(&b'.') {
                Some(j)
            } else {
                (j > i + 1).then_some(j - 1)
            }
        }
        _ => None,
    }
}

/// `/"([^"\\]|\\.)*"|'([^'\\]|\\.)*'/`.
pub fn string(text: &str, i: usize) -> Option<usize> {
    let quote = *text.as_bytes().get(i)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let mut chars = text[i + 1..].char_indices();
    while let Some((k, c)) = chars.next() {
        if c == quote as char {
            return Some(i + 1 + k + 1);
        }
        if c == '\\' {
            // `.` does not match a line terminator.
            match chars.next() {
                Some((_, '\n' | '\r' | '\u{2028}' | '\u{2029}')) | None => return None,
                Some(_) => {}
            }
        }
    }
    None
}

/// `/---[\t ]*\r?\n(?:[\S\s]*?\r?\n)?---(?:\r?\n|(?!\S))/`.
pub fn yaml(text: &str, i: usize) -> Option<usize> {
    let s = text.as_bytes();
    if !s[i..].starts_with(b"---") {
        return None;
    }
    let mut j = hspace(s, i + 3);
    if s.get(j) == Some(&b'\r') {
        j += 1;
    }
    if s.get(j) != Some(&b'\n') {
        return None;
    }
    // The closing `---` starts right after the opening line or after a later line break.
    let mut at = j + 1;
    loop {
        if s[at..].starts_with(b"---") {
            let e = at + 3;
            if s.get(e) == Some(&b'\n') {
                return Some(e + 1);
            }
            if s.get(e) == Some(&b'\r') && s.get(e + 1) == Some(&b'\n') {
                return Some(e + 2);
            }
            if text[e..].chars().next().is_none_or(is_space) {
                return Some(e);
            }
        }
        let nl = s[at..].iter().position(|&c| c == b'\n')?;
        at += nl + 1;
    }
}

/// `/[\t ]*%%{[\S\s]*?}%%(?:\r?\n|(?!\S))/`, given [`directive_ends`].
pub fn directive(text: &str, i: usize, ends: &[(usize, usize)]) -> Option<usize> {
    let s = text.as_bytes();
    let j = hspace(s, i);
    if !s[j..].starts_with(b"%%{") {
        return None;
    }
    let k = ends.partition_point(|&(close, _)| close < j + 3);
    ends.get(k).map(|&(_, end)| end)
}

/// Every `}%%` that can end a directive (followed by a line break, white space or the end),
/// with the directive's end, so each directive is found without scanning the text again.
pub fn directive_ends(text: &str) -> Vec<(usize, usize)> {
    let s = text.as_bytes();
    text.match_indices("}%%")
        .filter_map(|(close, _)| {
            let e = close + 3;
            if s.get(e) == Some(&b'\n') {
                Some((close, e + 1))
            } else if s.get(e) == Some(&b'\r') && s.get(e + 1) == Some(&b'\n') {
                Some((close, e + 2))
            } else {
                text[e..]
                    .chars()
                    .next()
                    .is_none_or(is_space)
                    .then_some((close, e))
            }
        })
        .collect()
}

/// `/[\t ]*%%[^\n\r]*/`.
pub fn comment(s: &[u8], i: usize) -> Option<usize> {
    let j = hspace(s, i);
    s[j..].starts_with(b"%%").then(|| line_end(s, j))
}

/// Langium's `convertString`: the quotes dropped and backslash escapes read. `image` is a
/// [`string`] token; anything shorter than two bytes reads as empty.
pub fn convert_string(image: &str) -> String {
    let inner = image.get(1..image.len().saturating_sub(1)).unwrap_or("");
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('b') => out.push('\u{8}'),
            Some('f') => out.push('\u{c}'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('v') => out.push('\u{b}'),
            Some('0') => out.push('\0'),
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}

/// `[\t ]{2,}` replaced by one space.
fn collapse_blanks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = 0;
    let mut first = ' ';
    for c in s.chars() {
        if c == ' ' || c == '\t' {
            if run == 0 {
                first = c;
            }
            run += 1;
            continue;
        }
        flush_blanks(&mut out, run, first);
        run = 0;
        out.push(c);
    }
    flush_blanks(&mut out, run, first);
    out
}

fn flush_blanks(out: &mut String, run: usize, first: char) {
    match run {
        0 => {}
        1 => out.push(first),
        _ => out.push(' '),
    }
}

fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `s.replace(/^\s*/gm, '')`.
fn drop_line_indents(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let line_start = i == 0 || is_line_terminator(chars[i - 1]);
        if line_start {
            let mut j = i;
            while j < chars.len() && is_space(chars[j]) {
                j += 1;
            }
            if j > i {
                i = j;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// `s.replace(/\s+$/gm, '')`.
fn drop_line_ends(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < n {
        if is_space(chars[i]) {
            let mut r = i;
            while r < n && is_space(chars[r]) {
                r += 1;
            }
            // The longest `\s+` from `i` that ends at the end or before a line terminator.
            let end = if r == n {
                Some(n)
            } else {
                (i + 1..r).rev().find(|&q| is_line_terminator(chars[q]))
            };
            if let Some(q) = end {
                i = q;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// `[\n\r]{2,}` replaced by `\n`.
fn collapse_breaks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = 0;
    let mut first = '\n';
    for c in s.chars() {
        if c == '\n' || c == '\r' {
            if run == 0 {
                first = c;
            }
            run += 1;
            continue;
        }
        match run {
            0 => {}
            1 => out.push(first),
            _ => out.push('\n'),
        }
        run = 0;
        out.push(c);
    }
    match run {
        0 => {}
        1 => out.push(first),
        _ => out.push('\n'),
    }
    out
}

/// `AbstractMermaidValueConverter`'s single-line value: trimmed, blanks collapsed.
pub fn single_line(v: &str) -> String {
    collapse_blanks(js_trim(v))
}

/// The value of an `ACC_DESCR`, `ACC_TITLE` or `TITLE` token (`image` is the token's text, as
/// [`acc_descr`], [`acc_title`] or [`title`] matched it; other text gives an empty or partial
/// value, never a panic).
pub fn common_value(kind: Common, image: &str) -> String {
    match kind {
        Common::Title => {
            let at = image.find("title").map_or(image.len(), |i| i + 5);
            single_line(&image[at..])
        }
        Common::AccTitle => {
            let at = image.find(':').map_or(image.len(), |i| i + 1);
            single_line(&image[at..])
        }
        Common::AccDescr => {
            let at = image.find("accDescr").map_or(image.len(), |i| i + 8);
            let rest = &image[at..];
            let t = rest.trim_start_matches([' ', '\t']);
            if let Some(v) = t.strip_prefix(':') {
                return single_line(v);
            }
            let body = rest
                .find('{')
                .and_then(|open| rest.get(open + 1..rest.len().saturating_sub(1)))
                .unwrap_or("");
            block_value(body)
        }
    }
}

/// The body of an `accDescr { … }` block as Langium reads it: line indents and line ends
/// dropped, blank runs as one space, runs of line breaks as one.
pub fn block_value(body: &str) -> String {
    collapse_breaks(&collapse_blanks(&drop_line_ends(&drop_line_indents(body))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_as_langium_does() {
        assert_eq!(convert_string(r#""a\"b\tc\\""#), "a\"b\tc\\");
        assert_eq!(common_value(Common::Title, "  title   a  b "), "a b");
        assert_eq!(common_value(Common::Title, "title"), "");
        assert_eq!(common_value(Common::AccTitle, "accTitle :  x"), "x");
        assert_eq!(
            common_value(Common::AccDescr, "accDescr {\n  a  b \n\n\n  c\n}"),
            "a b\nc"
        );
    }

    #[test]
    fn other_text_does_not_panic() {
        for image in ["", "\"", "x", "accDescr {", "accDescr x", "ü"] {
            let _ = convert_string(image);
            for kind in [Common::Title, Common::AccTitle, Common::AccDescr] {
                let _ = common_value(kind, image);
            }
        }
    }
}
