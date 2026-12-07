// Ported from @mermaid-js/diagram-treeview 13.0.0-beta.5, `src/parser/convert.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Value conversion as v12 ran it: treeView's `valueConverter.ts` for the names and
//! annotations, `common/valueConverter.ts` for `title`, `accTitle` and `accDescr`, then
//! `parser.ts` `populate` and commonDb's setters. Every input is a token's text as v12's lexer
//! read it. The scans are linear.

use naiad_core::parser_kit::{is_line_end, is_space};
use naiad_core::preprocess::js_trim;

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

fn space(c: char) -> bool {
    is_space(c as u32)
}

/// `/[\t ]+$/` removed.
fn trim_blanks_end(text: &str) -> &str {
    text.trim_end_matches(is_blank)
}

/// INDENTATION: its length in UTF-16 units (a tab counts 1).
pub fn indent_value(image: &str) -> usize {
    image.encode_utf16().count()
}

/// QUOTED_NAME: the first and last character (the quotes) off; no escapes.
pub fn quoted_value(image: &str) -> String {
    let mut c = image.chars();
    c.next();
    c.next_back();
    c.as_str().to_owned()
}

/// BARE_NAME: the trailing blanks off; inner runs are kept.
pub fn bare_value(image: &str) -> String {
    trim_blanks_end(image).to_owned()
}

/// CLASS_ANNOTATION ` :::name`: trimmed, `:::` off, trimmed again.
pub fn class_value(image: &str) -> String {
    let t = js_trim(image);
    js_trim(t.get(3..).unwrap_or("")).to_owned()
}

/// ICON_ANNOTATION ` icon(name)`: trimmed, `icon(` and `)` off (`icon()` gives `''`).
pub fn icon_value(image: &str) -> String {
    let t = js_trim(image);
    t.get(5..t.len().saturating_sub(1).max(5))
        .unwrap_or("")
        .to_owned()
}

/// DESC_ANNOTATION ` ## text`: trimmed, `##` off, trimmed again.
pub fn desc_value(image: &str) -> String {
    let t = js_trim(image);
    js_trim(t.get(2..).unwrap_or("")).to_owned()
}

/// What `populate` stored for a name: the trailing `/` cut off and read as a directory.
pub fn node_name(converted: String) -> (String, bool) {
    match converted.strip_suffix('/') {
        Some(name) => (name.to_owned(), true),
        None => (converted, false),
    }
}

/// Whether a quoted name (as [`node_name`] stored it) is a markdown string: wholly in
/// backticks, with no backtick inside, as core's handler reads `"`…`"`.
pub fn markdown_name(name: &str) -> bool {
    name.len() >= 2
        && name.starts_with('`')
        && name.ends_with('`')
        && !name[1..name.len() - 1].contains('`')
}

/// A node's name as written bare: a directory's with its trailing `/`.
pub fn written_name(name: &str, directory: bool) -> String {
    if directory {
        format!("{name}/")
    } else {
        name.to_owned()
    }
}

/// `populate`'s icon: `''` (from `icon()`) is `'none'`.
pub fn node_icon(converted: &str) -> String {
    if converted.is_empty() {
        "none".into()
    } else {
        converted.to_owned()
    }
}

/// The keywords of the text statements.
pub const TITLE: &str = "title";
/// `accTitle`.
pub const ACC_TITLE: &str = "accTitle";
/// `accDescr`.
pub const ACC_DESCR: &str = "accDescr";

/// `/[\t ]{2,}/g` replaced by one space.
fn squeeze_blanks(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut run = String::new();
    for c in t.chars() {
        if is_blank(c) {
            run.push(c);
            continue;
        }
        flush(&mut out, &mut run);
        out.push(c);
    }
    flush(&mut out, &mut run);
    out
}

fn flush(out: &mut String, run: &mut String) {
    if run.chars().count() >= 2 {
        out.push(' ');
    } else {
        out.push_str(run);
    }
    run.clear();
}

/// `match[1].trim().replace(/[\t ]{2,}/gm, ' ')`: the one-line value.
fn one_line(text: &str) -> String {
    squeeze_blanks(js_trim(text))
}

/// `title …`: the text after the keyword, trimmed, blank runs as one space.
pub fn title_value(image: &str) -> String {
    let at = image.find(TITLE).map_or(0, |k| k + TITLE.len());
    one_line(&image[at..])
}

/// `accTitle: …`: the text after the colon, as [`title_value`].
pub fn acc_title_value(image: &str) -> String {
    let from = image.find(ACC_TITLE).unwrap_or(0);
    let at = image[from..].find(':').map_or(0, |k| from + k + 1);
    one_line(&image[at..])
}

/// `accDescr: …` as [`title_value`], or `accDescr { … }`: each line trimmed, blank lines
/// dropped, blank runs as one space.
pub fn acc_descr_value(image: &str) -> String {
    let mut j = image.find(ACC_DESCR).map_or(0, |k| k + ACC_DESCR.len());
    while image[j..].starts_with(is_blank) {
        j += 1;
    }
    if image[j..].starts_with(':') {
        return one_line(&image[j + 1..]);
    }
    let open = image[j..].find('{').map_or(j, |k| j + k + 1);
    let close = image.rfind('}').unwrap_or(image.len()).max(open);
    let body = &image[open..close];
    squeeze_line_breaks(&squeeze_blanks(&drop_line_ends(&drop_line_starts(body))))
}

/// `/[\n\r]{2,}/g` replaced by one `\n`.
fn squeeze_line_breaks(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut run = String::new();
    for c in t.chars() {
        if c == '\n' || c == '\r' {
            run.push(c);
            continue;
        }
        push_breaks(&mut out, &mut run);
        out.push(c);
    }
    push_breaks(&mut out, &mut run);
    out
}

fn push_breaks(out: &mut String, run: &mut String) {
    if run.len() >= 2 {
        out.push('\n');
    } else {
        out.push_str(run);
    }
    run.clear();
}

/// `.replace(/^\s*/gm, '')`: the whitespace at each line start goes, and a run of it takes the
/// empty lines after it along.
fn drop_line_starts(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut out = String::new();
    let mut i = 0;
    loop {
        while i < n && space(chars[i]) {
            i += 1;
        }
        let from = i;
        while i < n && !is_line_end(chars[i] as u32) {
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

/// `.replace(/\s+$/gm, '')`: in each whitespace run, the part before its last line end goes
/// (all of it at the end of the text).
fn drop_line_ends(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut out = String::new();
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
            if i > a && is_line_end(chars[i] as u32) {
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
