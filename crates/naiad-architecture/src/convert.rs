// Ported from @mermaid-js/diagram-architecture 13.0.0-beta.5, `src/parser/convert.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Value conversion as v12 ran it: `ArchitectureValueConverter` for icons and labels,
//! Langium's default string converter for a text icon, and `common/valueConverter.ts` for
//! `title`, `accTitle` and `accDescr`. Every input is a token's text as v12's lexer read it.
//! The scans are linear.

use naiad_core::parser_kit::{is_line_end, is_space};
use naiad_core::preprocess::js_trim;

/// A text icon: a `"…"` or `'…'` string without its quotes, with `\x` unescaped (`\n` is a
/// line feed, `\q` is `q`; Langium's `convertEscapeCharacter`). Not trimmed.
pub fn string_value(image: &str) -> String {
    let body = image.get(1..image.len().saturating_sub(1)).unwrap_or("");
    if !body.contains('\\') {
        return body.to_owned();
    }
    let mut out = String::with_capacity(body.len());
    let mut chars = body.chars();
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
            Some(e) => out.push(e),
            None => {}
        }
    }
    out
}

/// `/^"`[^`]*`"$/`.
fn quoted_markdown(s: &str) -> bool {
    s.strip_prefix("\"`")
        .and_then(|t| t.strip_suffix("`\""))
        .is_some_and(|t| !t.contains('`'))
}

/// Whether an ARCH_TITLE (`[…]`) or a text icon's STRING (`"…"`) is written as a quoted
/// markdown string, `"`…`"` (#1368). Its conversion takes the quotes off and leaves bare
/// backticks, which are drawn as written, so the parser marks it.
pub fn is_markdown_string(image: &str) -> bool {
    quoted_markdown(js_trim(image))
        || quoted_markdown(js_trim(
            image.get(1..image.len().saturating_sub(1)).unwrap_or(""),
        ))
}

/// ARCH_ICON, `(name)`: the name without its parentheses.
pub fn icon_value(image: &str) -> String {
    image
        .get(1..image.len().saturating_sub(1))
        .unwrap_or("")
        .to_owned()
}

/// ARCH_TITLE, `[…]`: the brackets off and trimmed; then, when it starts and ends with the
/// same quote, those off (a lone `"` too) and `\"` and `\'` unescaped; trimmed again.
pub fn label_value(image: &str) -> String {
    let inner = image.get(1..image.len().saturating_sub(1)).unwrap_or("");
    let result = js_trim(inner);
    let quoted = (result.starts_with('"') && result.ends_with('"'))
        || (result.starts_with('\'') && result.ends_with('\''));
    if !quoted {
        return result.to_owned();
    }
    // `slice(1, -1)`: empty for a lone quote.
    let body = if result.len() >= 2 {
        &result[1..result.len() - 1]
    } else {
        ""
    };
    let body = body.replace("\\\"", "\"").replace("\\'", "'");
    js_trim(&body).to_owned()
}

fn space(c: char) -> bool {
    is_space(c as u32)
}

fn line_end(c: char) -> bool {
    is_line_end(c as u32)
}

/// `s.replace(/[\t ]{2,}/g, ' ')`.
fn fold_blanks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = 0usize;
    let mut pending = String::new();
    for c in s.chars() {
        if c == ' ' || c == '\t' {
            run += 1;
            pending.push(c);
            continue;
        }
        if run >= 2 {
            out.push(' ');
        } else {
            out.push_str(&pending);
        }
        run = 0;
        pending.clear();
        out.push(c);
    }
    if run >= 2 {
        out.push(' ');
    } else {
        out.push_str(&pending);
    }
    out
}

/// `s.replace(/[\n\r]{2,}/g, '\n')`.
fn fold_breaks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = String::new();
    for c in s.chars() {
        if c == '\n' || c == '\r' {
            run.push(c);
            continue;
        }
        if run.chars().count() >= 2 {
            out.push('\n');
        } else {
            out.push_str(&run);
        }
        run.clear();
        out.push(c);
    }
    if run.chars().count() >= 2 {
        out.push('\n');
    } else {
        out.push_str(&run);
    }
    out
}

/// `match[1].trim().replace(/[\t ]{2,}/gm, ' ')`: the one-line value.
fn one_line(text: &str) -> String {
    fold_blanks(js_trim(text))
}

/// The text after the first `word` in `image` (or all of it when there is none).
fn after(image: &str, word: &str) -> usize {
    // JavaScript's `indexOf(word) + word.length`, where -1 + len is the start of a slice.
    match image.find(word) {
        Some(i) => i + word.len(),
        None => word.len().saturating_sub(1).min(image.len()),
    }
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
    fold_breaks(&fold_blanks(&drop_line_ends(&drop_line_starts(body))))
}

fn slice_from(s: &str, at: usize) -> &str {
    s.get(at.min(s.len())..).unwrap_or("")
}

/// `.replace(/^\s*/gm, '')`: the white space at each line start goes, and a run of it takes
/// the empty lines after it along.
fn drop_line_starts(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    loop {
        while i < n && space(chars[i]) {
            i += 1;
        }
        let from = i;
        while i < n && !line_end(chars[i]) {
            i += 1;
        }
        if i >= n {
            out.extend(&chars[from..]);
            return out;
        }
        i += 1;
        out.extend(&chars[from..i]);
    }
}

/// `.replace(/\s+$/gm, '')`: in each white space run, the part before its last line end goes
/// (all of it at the end of the text). A run with no line end after its first character stays.
fn drop_line_ends(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < n {
        let from = i;
        while i < n && !space(chars[i]) {
            i += 1;
        }
        out.extend(&chars[from..i]);
        if i >= n {
            break;
        }
        let a = i;
        let mut last = None;
        while i < n && space(chars[i]) {
            if i > a && line_end(chars[i]) {
                last = Some(i);
            }
            i += 1;
        }
        if i == n {
            break;
        }
        out.extend(&chars[last.unwrap_or(a)..i]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(label_value("[ a ]"), "a");
        assert_eq!(label_value("[\" a \\\" b \"]"), "a \" b");
        assert_eq!(label_value("[\"]"), "");
        assert_eq!(icon_value("(logos:aws)"), "logos:aws");
        assert_eq!(string_value("\"a\\tb\""), "a\tb");
    }

    #[test]
    fn values() {
        assert_eq!(title_value("title  a   b "), "a b");
        assert_eq!(acc_title_value("  accTitle :  x  y"), "x y");
        assert_eq!(acc_descr_value("accDescr: d"), "d");
        assert_eq!(
            acc_descr_value("accDescr {\n  one   two\n\n   three  \n}"),
            "one two\nthree"
        );
    }
}
