// Ported from @mermaid-js/diagram-eventmodeling 13.0.0-alpha.1, `src/parser/convert.ts` and
// `src/tabs.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Value conversion. Every input is a token's text as v12's lexer read it. `title`,
//! `accTitle` and `accDescr` are converted as `common/valueConverter.ts` converts every other
//! Langium type's; data is the text between its braces or quotes, dedented and trimmed. The
//! scans are linear.

use naiad_core::parser_kit::{SourceView, cook, string};
use naiad_core::preprocess::{is_space, js_trim};
use naiad_core::text::entity_at;
use naiad_core::v12::langium;

const AMP: u16 = b'&' as u16;
const HASH: u16 = b'#' as u16;

/// Columns between tab stops in data text.
pub const TAB_STOP: usize = 4;

/// The text of the source range `[start, end)` as v12 drew it: v12's lexer's text (`cook()`),
/// with each `#name;` / `#123;` code written as its character. An `&name;` the author wrote
/// shows as written, so the range is cooked in pieces between the author's `&`s, and only the
/// references inside a piece (`cook()`'s) are decoded.
pub fn display_text(src: &[u16], start: usize, end: usize, view: &SourceView) -> String {
    let end = end.min(src.len());
    let start = start.min(end);
    let piece = |a: usize, b: usize| string(&cook(src, a, b, view));
    if !src[start..end].contains(&HASH) {
        return piece(start, end);
    }
    let mut out = String::new();
    let mut from = start;
    for (p, &unit) in src.iter().enumerate().take(end).skip(start) {
        if unit != AMP {
            continue;
        }
        // The `&` itself through cook(), which drops it inside a removed span.
        out.push_str(&decode_references(&piece(from, p)));
        out.push_str(&piece(p, p + 1));
        from = p + 1;
    }
    out.push_str(&decode_references(&piece(from, end)));
    out
}

/// Every character reference core knows in `text`, as its character.
fn decode_references(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    let mut i = 0;
    while let Some(k) = text[i..].find('&') {
        let at = i + k;
        match entity_at(text, at) {
            Some((ch, len)) => {
                out.push_str(&text[from..at]);
                out.push_str(&ch);
                from = at + len;
                i = from;
            }
            None => i = at + 1,
        }
    }
    out.push_str(&text[from..]);
    out
}

/// `line` with each tab as the blanks up to the next tab stop (columns in UTF-16 units).
pub fn expand_tabs(line: &str) -> String {
    if !line.contains('\t') {
        return line.to_owned();
    }
    let mut out = String::with_capacity(line.len() + 8);
    let mut units = 0;
    for c in line.chars() {
        if c == '\t' {
            let n = TAB_STOP - units % TAB_STOP;
            out.extend(std::iter::repeat_n(' ', n));
            units += n;
        } else {
            out.push(c);
            units += c.len_utf16();
        }
    }
    out
}

/// A data token's text: between the braces (the first and the last) or the quotes, without
/// its blank first and last lines, each line's trailing blanks, and the indentation its lines
/// share. Tabs are expanded first.
pub fn data_text(image: &str) -> String {
    let inner = if image.starts_with('{') {
        let close = image.rfind('}').unwrap_or(0);
        image.get(1..close.max(1)).unwrap_or("")
    } else {
        // `slice(1, -1)`: without the first and the last UTF-16 unit.
        let mut cs = image.char_indices();
        let from = cs.next().map_or(0, |(_, c)| c.len_utf8());
        let to = image
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
            .max(from);
        &image[from..to]
    };
    let lines: Vec<String> = inner.split('\n').map(expand_tabs).collect();
    let blank = |l: &str| js_trim(l).is_empty();
    let mut first = 0;
    let mut last = lines.len();
    while first < last && blank(&lines[first]) {
        first += 1;
    }
    while last > first && blank(&lines[last - 1]) {
        last -= 1;
    }
    let mut indent = usize::MAX;
    for line in &lines[first..last] {
        let body = line.trim_start_matches(is_space);
        if !body.is_empty() {
            indent = indent.min(line.chars().count() - body.chars().count());
        }
    }
    let mut out: Vec<&str> = Vec::with_capacity(last - first);
    for line in &lines[first..last] {
        // The indent is white space, one UTF-16 unit (and one char) each.
        let cut = line
            .char_indices()
            .nth(indent)
            .map_or(line.len(), |(i, _)| i);
        out.push(line[cut..].trim_end_matches(is_space));
    }
    out.join("\n")
}

/// `match[1].trim().replace(/[\t ]{2,}/gm, ' ')`: the one-line value.
fn one_line(text: &str) -> String {
    langium::single_line(text)
}

/// JavaScript's `image.indexOf(word) + word.length`, as a slice start.
fn after(image: &str, word: &str) -> usize {
    match image.find(word) {
        Some(i) => i + word.len(),
        None => word.len().saturating_sub(1).min(image.len()),
    }
}

fn slice_from(s: &str, at: usize) -> &str {
    s.get(at.min(s.len())..).unwrap_or("")
}

/// `title …`: the text after the keyword, trimmed, blank runs as one space.
pub fn title_value(image: &str) -> String {
    one_line(slice_from(image, after(image, "title")))
}

/// `accTitle: …`: the text after the colon, as [`title_value`].
pub fn acc_title_value(image: &str) -> String {
    let from = image.find("accTitle").unwrap_or(0);
    let colon = image[from..].find(':').map_or(0, |k| from + k + 1);
    one_line(slice_from(image, colon))
}

/// `accDescr: …` as [`title_value`], or `accDescr { … }`: each line trimmed, blank lines
/// dropped, blank runs as one space.
pub fn acc_descr_value(image: &str) -> String {
    let mut j = after(image, "accDescr");
    let b = image.as_bytes();
    while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
        j += 1;
    }
    if b.get(j) == Some(&b':') {
        return one_line(&image[j + 1..]);
    }
    let open = image[j..].find('{').map_or(0, |k| j + k + 1);
    let close = image.rfind('}').unwrap_or(0);
    let body = if close >= open {
        &image[open..close]
    } else {
        ""
    };
    langium::block_value(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values() {
        assert_eq!(title_value("title  a   b "), "a b");
        assert_eq!(acc_title_value("accTitle :  x  y"), "x y");
        assert_eq!(acc_descr_value("accDescr: d"), "d");
        assert_eq!(data_text("{ a }"), "a");
        assert_eq!(data_text("{\n    a\n      b\n  }"), "a\n  b");
        assert_eq!(data_text("\"x\""), "x");
        assert_eq!(data_text("\"é\""), "é");
        assert_eq!(data_text("{}"), "");
        assert_eq!(expand_tabs("a\tb"), "a   b");
        assert_eq!(decode_references("a &amp; &#9829; &y;"), "a & ♥ &y;");
    }
}
