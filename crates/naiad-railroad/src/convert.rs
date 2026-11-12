// Ported from @mermaid-js/diagram-railroad 13.0.0-alpha.1, `src/parser/convert.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Value conversion as v12 ran it: each notation's Langium value converter on top of the common
//! one for `title`, `accTitle` and `accDescr`. Every input is a token's text as v12's lexer read
//! it. The scans are linear.

use naiad_core::preprocess::js_trim;

use crate::model::Notation;

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn is_space(c: char) -> bool {
    naiad_core::preprocess::is_space(c)
}

/// The text between the first and last character (`slice(1, -1)`); quotes are ASCII.
fn inner(image: &str) -> &str {
    if image.is_empty() {
        return "";
    }
    let start = image.chars().next().map_or(0, char::len_utf8);
    let end = image
        .char_indices()
        .last()
        .map_or(image.len(), |(i, _)| i)
        .max(start);
    &image[start..end]
}

/// v12's `decodeEscapedString`: the text between the quotes, with `\n`, `\r` and `\t` decoded
/// and any other `\c` read as `c`. A `\` that is the last character inside the quotes stays.
pub fn decode_escaped(image: &str) -> String {
    let body = inner(image);
    if !body.contains('\\') {
        return body.to_owned();
    }
    let cs: Vec<char> = body.chars().collect();
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c != '\\' || i + 1 >= cs.len() {
            out.push(c);
            i += 1;
            continue;
        }
        i += 1;
        let e = cs[i];
        out.push(match e {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            other => other,
        });
        i += 1;
    }
    out
}

/// A quoted string's value: decoded in IR, EBNF and PEG; the text between the quotes in ABNF.
pub fn string_value(notation: Notation, image: &str) -> String {
    if notation == Notation::Abnf {
        inner(image).to_owned()
    } else {
        decode_escaped(image)
    }
}

/// An EBNF special sequence `? … ?`: the text between the `?`s, trimmed.
pub fn special_value(image: &str) -> String {
    js_trim(inner(image)).to_owned()
}

/// Blank runs of two or more as one space.
fn squeeze_blanks(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let cs: Vec<char> = t.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if is_blank(cs[i]) {
            let mut j = i;
            while j < cs.len() && is_blank(cs[j]) {
                j += 1;
            }
            if j - i >= 2 {
                out.push(' ');
            } else {
                out.push(cs[i]);
            }
            i = j;
        } else {
            out.push(cs[i]);
            i += 1;
        }
    }
    out
}

/// `match[1].trim().replace(/[\t ]{2,}/gm, ' ')`.
fn one_line(text: &str) -> String {
    squeeze_blanks(js_trim(text))
}

/// Whether `text` starts and ends with the same quote (`"` alone counts).
fn quoted(text: &str) -> bool {
    match text.chars().next() {
        Some(q @ ('"' | '\'')) => text.ends_with(q),
        _ => false,
    }
}

/// `title …`: the text after the keyword, trimmed, blank runs as one space; then, when quoted,
/// without its quotes, decoded in IR, EBNF and PEG.
pub fn title_value(notation: Notation, image: &str) -> String {
    let at = image.find("title").map_or(0, |i| i + 5);
    let value = one_line(&image[at..]);
    if !quoted(&value) {
        return value;
    }
    string_value(notation, &value)
}

/// `accTitle: …`: the text after the colon, trimmed, blank runs as one space.
pub fn acc_title_value(image: &str) -> String {
    let k = image.find("accTitle").unwrap_or(0);
    let colon = image[k..].find(':').map_or(0, |c| k + c + 1);
    one_line(&image[colon..])
}

/// `accDescr: …` as [`acc_title_value`], or `accDescr { … }`: each line trimmed, blank lines
/// dropped, blank runs as one space.
pub fn acc_descr_value(image: &str) -> String {
    let mut j = image.find("accDescr").map_or(0, |i| i + 8);
    while image[j..].starts_with(is_blank) {
        j += 1;
    }
    if image[j..].starts_with(':') {
        return one_line(&image[j + 1..]);
    }
    let open = image[j..].find('{').map_or(0, |i| j + i + 1);
    let close = image.rfind('}').unwrap_or(image.len()).max(open);
    let body = &image[open..close];
    let text = squeeze_blanks(&drop_line_ends(&drop_line_starts(body)));
    squeeze_breaks(&text)
}

/// `.replace(/[\n\r]{2,}/g, '\n')`.
fn squeeze_breaks(t: &str) -> String {
    let cs: Vec<char> = t.chars().collect();
    let mut out = String::with_capacity(t.len());
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '\n' || cs[i] == '\r' {
            let mut j = i;
            while j < cs.len() && (cs[j] == '\n' || cs[j] == '\r') {
                j += 1;
            }
            if j - i >= 2 {
                out.push('\n');
            } else {
                out.push(cs[i]);
            }
            i = j;
        } else {
            out.push(cs[i]);
            i += 1;
        }
    }
    out
}

/// `.replace(/^\s*/gm, '')`.
fn drop_line_starts(text: &str) -> String {
    let cs: Vec<char> = text.chars().collect();
    let n = cs.len();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    loop {
        while i < n && is_space(cs[i]) {
            i += 1;
        }
        let from = i;
        while i < n && !is_line_end(cs[i]) {
            i += 1;
        }
        if i >= n {
            out.extend(&cs[from..]);
            return out;
        }
        i += 1;
        out.extend(&cs[from..i]);
    }
}

/// `.replace(/\s+$/gm, '')`.
fn drop_line_ends(text: &str) -> String {
    let cs: Vec<char> = text.chars().collect();
    let n = cs.len();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < n {
        let from = i;
        while i < n && !is_space(cs[i]) {
            i += 1;
        }
        out.extend(&cs[from..i]);
        if i >= n {
            break;
        }
        let a = i;
        let mut last: Option<usize> = None;
        while i < n && is_space(cs[i]) {
            if i > a && is_line_end(cs[i]) {
                last = Some(i);
            }
            i += 1;
        }
        if i == n {
            break;
        }
        out.extend(&cs[last.unwrap_or(a)..i]);
    }
    out
}

/// `Number.parseInt(text, 10)` on a run of ASCII digits (empty: NaN, here 0 is never asked).
fn parse_int(text: &str) -> f64 {
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    digits.parse::<f64>().unwrap_or(f64::NAN)
}

/// ABNF's `parseRepeat`: `n*m` (an empty `n` is 0, an empty `m` unbounded), or exactly `n`.
pub fn repeat_bounds(text: &str) -> (f64, f64) {
    match text.find('*') {
        None => {
            let n = parse_int(text);
            (n, n)
        }
        Some(star) => {
            let (lo, hi) = (&text[..star], &text[star + 1..]);
            (
                if lo.is_empty() { 0.0 } else { parse_int(lo) },
                if hi.is_empty() {
                    f64::INFINITY
                } else {
                    parse_int(hi)
                },
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_as_v12() {
        assert_eq!(decode_escaped(r#""a\nb\q\""#), "a\nbq\\");
        assert_eq!(string_value(Notation::Abnf, r#""a\n""#), "a\\n");
        assert_eq!(special_value("? any ?"), "any");
        assert_eq!(title_value(Notation::Ir, "title  \"a  b\" "), "a b");
        assert_eq!(acc_title_value("accTitle :  x   y"), "x y");
        assert_eq!(
            acc_descr_value("accDescr {\n  one\n\n  two  \n}"),
            "one\ntwo"
        );
        assert_eq!(repeat_bounds("2*"), (2.0, f64::INFINITY));
        assert_eq!(repeat_bounds("3"), (3.0, 3.0));
    }
}
