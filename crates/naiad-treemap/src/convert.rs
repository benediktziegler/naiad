// Ported from @mermaid-js/diagram-treemap 13.0.0-beta.5, `src/parser/convert.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Value conversion as v12 ran it: treemap's `valueConverter.ts` for names, values and
//! `classDef`, `common/valueConverter.ts` for `title`, `accTitle` and `accDescr`, then the DB's
//! setters. Every input is a token's text as v12's lexer read it. The scans are linear.

use naiad_core::jsnum;
use naiad_core::parser_kit::{is_line_end, is_space};
use naiad_core::preprocess::js_trim;

/// A name: the `"…"` or `'…'` string without its first and last character (no escapes).
pub fn name_value(image: &str) -> String {
    let mut chars = image.chars();
    chars.next();
    chars.next_back();
    chars.as_str().to_owned()
}

/// Whether a name as written (`image`, quotes included) is a markdown string (#1368):
/// backticks just inside double quotes, with no backtick between them. Its name keeps the
/// backticks; the layout reads the text between them as markdown.
pub fn markdown_name(image: &str) -> bool {
    image.len() >= 4
        && image.starts_with("\"`")
        && image.ends_with("`\"")
        && !image[2..image.len() - 2].contains('`')
}

/// A value: `parseFloat` with every comma removed (`1,234` is 1234, `.` is NaN).
pub fn number_value(image: &str) -> f64 {
    jsnum::parse_float(&image.replace(',', ""))
}

/// Whether v12's conversion reads `image` (a value token, `[0-9_.,]+`) as written: digits, with
/// `,` only between groups of three (`1,000`) or at the end (`1,`), and at most one `.`.
pub fn is_plain_number(image: &str) -> bool {
    let b = image.as_bytes();
    let n = b.len();
    let mut i = 0;
    let mut digits = 0usize;
    let mut group: i64 = -1;
    while i < n {
        let c = b[i];
        if c.is_ascii_digit() {
            digits += 1;
            if group >= 0 {
                group += 1;
            }
            i += 1;
            continue;
        }
        if c != b',' {
            break;
        }
        // The first group has 1 to 3 digits, each later one exactly 3.
        if digits == 0 || (if group < 0 { digits > 3 } else { group != 3 }) {
            return false;
        }
        group = 0;
        i += 1;
    }
    // A comma at the end (`1,`) changes nothing.
    if group == 0 && i == n {
        return digits > 0;
    }
    if group >= 0 && group != 3 {
        return false;
    }
    if i < n && b[i] == b'.' {
        i += 1;
        let mut decimals = 0;
        while i < n && b[i].is_ascii_digit() {
            i += 1;
            decimals += 1;
        }
        if digits + decimals == 0 {
            return false;
        }
    } else if digits == 0 {
        return false;
    }
    i == n
}

/// The parts of a `classDef` token's text.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassDefParts {
    /// The class name.
    pub name: String,
    /// Where the name starts (a byte offset into the text).
    pub name_at: usize,
    /// The style text, when there is any.
    pub style_text: Option<String>,
    /// Where the style text starts.
    pub styles_at: Option<usize>,
}

/// Reads a `classDef` token's text (which the lexer matched with the same expression).
pub fn class_def_parts(image: &str) -> ClassDefParts {
    let chars: Vec<(usize, char)> = image.char_indices().collect();
    let n = chars.len();
    let at = |k: usize| chars.get(k).map_or(image.len(), |c| c.0);
    let mut i = "classDef".len().min(n);
    while i < n && space(chars[i].1) {
        i += 1;
    }
    let name_at = i;
    while i < n && (chars[i].1.is_ascii_alphanumeric() || chars[i].1 == '_') {
        i += 1;
    }
    let name = image[at(name_at)..at(i)].to_owned();
    let gap = i;
    while i < n && space(chars[i].1) {
        i += 1;
    }
    let none = ClassDefParts {
        name: name.clone(),
        name_at: at(name_at),
        style_text: None,
        styles_at: None,
    };
    if i == gap {
        return none;
    }
    let from = i;
    while i < n && !matches!(chars[i].1, ';' | '\n' | '\r') {
        i += 1;
    }
    let style_text = &image[at(from)..at(i)];
    if style_text.is_empty() {
        return none;
    }
    ClassDefParts {
        style_text: Some(style_text.to_owned()),
        styles_at: Some(at(from)),
        ..none
    }
}

/// The style properties v12's `isLabelStyle` names.
const LABEL_STYLES: [&str; 18] = [
    "color",
    "font-size",
    "font-family",
    "font-weight",
    "font-style",
    "text-decoration",
    "text-align",
    "text-transform",
    "line-height",
    "letter-spacing",
    "word-spacing",
    "text-shadow",
    "text-overflow",
    "white-space",
    "word-wrap",
    "word-break",
    "overflow-wrap",
    "hyphens",
];

/// An entity placeholder `#name;` at byte `i` of `s`: its decoded text and its end.
fn placeholder(s: &str, i: usize) -> Option<(String, usize)> {
    let b = s.as_bytes();
    let mut j = i + 1;
    while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
        j += 1;
    }
    if j > i + 1 && b.get(j) == Some(&b';') {
        let name = &s[i + 1..j];
        let text = if name.bytes().all(|c| c.is_ascii_digit()) {
            format!("&#{name};")
        } else {
            format!("&{name};")
        };
        return Some((text, j + 1));
    }
    None
}

/// v12 `db.ts` `addClass` on a `classDef`'s styles: `\,` is a comma, `,` and `;` separate
/// styles; nothing is trimmed. The `;` of a `#name;` entity separates nothing. Returns the
/// styles and the text styles among them.
pub fn split_styles(style_text: &str) -> (Vec<String>, Vec<String>) {
    let mut styles = Vec::new();
    let mut current = String::new();
    let b = style_text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'#'
            && let Some((text, end)) = placeholder(style_text, i)
        {
            current.push_str(&text);
            i = end;
            continue;
        }
        if c == b'\\' && b.get(i + 1) == Some(&b',') {
            current.push(',');
            i += 2;
        } else if c == b',' || c == b';' {
            styles.push(std::mem::take(&mut current));
            i += 1;
        } else {
            let ch = style_text[i..].chars().next().unwrap_or(' ');
            current.push(ch);
            i += ch.len_utf8();
        }
    }
    styles.push(current);
    let text = styles
        .iter()
        .filter(|s| LABEL_STYLES.contains(&s.as_str()))
        .cloned()
        .collect();
    (styles, text)
}

/// `#name;` and `#123;` as v12's renderer read its placeholders: `&name;` and `&#123;`.
pub fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text.as_bytes()[i] == b'#'
            && let Some((t, end)) = placeholder(text, i)
        {
            out.push_str(&t);
            i = end;
            continue;
        }
        let ch = text[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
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
    fn values() {
        assert_eq!(title_value("title  a   b "), "a b");
        assert_eq!(acc_title_value("  accTitle :  x  y"), "x y");
        assert_eq!(acc_descr_value("accDescr: d"), "d");
        assert!(is_plain_number("1,000.5"));
        assert!(is_plain_number("1,"));
        assert!(!is_plain_number("1_000"));
        assert!(!is_plain_number("1,2,3"));
        assert!(!is_plain_number("1.2.3"));
        assert!(!is_plain_number("."));
        assert_eq!(number_value("1,234"), 1234.0);
        assert_eq!(
            split_styles("fill:#f00,color:red;stroke:a\\,b"),
            (
                vec!["fill:#f00".into(), "color:red".into(), "stroke:a,b".into()],
                vec![]
            )
        );
        assert_eq!(split_styles("a#amp;b,color").0, vec!["a&amp;b", "color"]);
        let p = class_def_parts("classDef  abc fill:red;");
        assert_eq!(
            (p.name.as_str(), p.style_text.as_deref()),
            ("abc", Some("fill:red"))
        );
    }
}
