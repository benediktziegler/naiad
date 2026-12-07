// Ported from @mermaid-js/diagram-wardley 13.0.0-beta.5, `src/parser/convert.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Value conversion as v12 ran it: Langium's default string converter for quoted names,
//! notes and annotations, wardley's own converter for a link's `; label`, and
//! `common/valueConverter.ts` for `title`, `accTitle` and `accDescr`. Every input is a token's
//! text as v12's lexer read it. The scans are linear.

use naiad_core::parser_kit::{SourceView, cook, string};
use naiad_core::preprocess::js_trim;
use naiad_core::text::entity_at;
use naiad_core::v12::langium;

const AMP: u16 = b'&' as u16;
const HASH: u16 = b'#' as u16;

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

/// A quoted name, note or annotation: a `"…"` or `'…'` string without its quotes, with `\x`
/// unescaped (Langium's `convertEscapeCharacter`). Not trimmed.
pub fn string_value(image: &str) -> String {
    langium::convert_string(image)
}

/// A quoted string as the label rule reads it (#1368): the value of the cooked token (whose
/// codes are character references), and, for a double-quoted markdown string (`"`…`"`), the
/// mark and the text without its backticks. A single-quoted one is no markdown string.
pub fn quoted_label(cooked: &str, double: bool) -> crate::model::Drawn {
    let text = string_value(cooked);
    let inner = text
        .strip_prefix('`')
        .and_then(|t| t.strip_suffix('`'))
        .filter(|t| !t.contains('`'));
    match inner {
        Some(md) if double => crate::model::Drawn {
            text: md.to_owned(),
            markdown: true,
        },
        _ => crate::model::Drawn::plain(text),
    }
}

/// `;` and the rest of the line: v12's wardley value converter, `substring(1).trim()`.
pub fn link_label_value(image: &str) -> String {
    js_trim(image.get(1..).unwrap_or("")).to_owned()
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

/// A coordinate as the model holds it (v12 `toPercent`): up to 1 a fraction of the axis,
/// above it a percentage; outside 0–100 out of range and kept as 100. Returns the percent,
/// whether the value was a fraction and whether it was in range.
pub fn to_percent(value: f64) -> (f64, bool, bool) {
    let fraction = value <= 1.0;
    let percent = if fraction { value * 100.0 } else { value };
    if !(0.0..=100.0).contains(&percent) {
        (100.0, fraction, false)
    } else {
        (percent, fraction, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values() {
        assert_eq!(title_value("title  a   b "), "a b");
        assert_eq!(acc_title_value("accTitle :  x  y"), "x y");
        assert_eq!(acc_descr_value("accDescr: d"), "d");
        assert_eq!(
            acc_descr_value("accDescr {\n  one   two\n\n   three  \n}"),
            "one two\nthree"
        );
        assert_eq!(string_value(r#""a\"b\n""#), "a\"b\n");
        assert_eq!(link_label_value("; x y "), "x y");
        assert_eq!(decode_references("a &amp; &#9829; &y;"), "a & ♥ &y;");
    }
}
