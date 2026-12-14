// Ported from @mermaid-js/core 13.0.0-beta.5, `src/text/label-source.ts` and
// `src/text/markdown-warning.ts`, and 13.0.0-beta.6 (Markdown links count as markdown, and the
// `HTML_NOT_RENDERED` warning). Image labels (`imageLabels`, off by default) are not read.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! How a label is read as written: a markdown string or plain text, with its written `\n`
//! breaks, and the warning for markdown in a plain label.

use super::label::{Markup, br_at};
use super::link_label::{Marks, is_escapable, md_link_at};
use crate::preprocess::{is_space, js_trim};

/// A label as written, read: the text to lay out and how to read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelSource {
    /// The text, with written `\n` breaks as `<br>`, blank lines dropped and its end breaks
    /// trimmed.
    pub text: String,
    /// `Markdown` for a markdown string, else `Plain`.
    pub markup: Markup,
}

/// The `MARKDOWN_NOT_READ` warning's code.
pub const MARKDOWN_NOT_READ: &str = "MARKDOWN_NOT_READ";
/// The `MARKDOWN_NOT_READ` warning's message.
pub const MARKDOWN_NOT_READ_MESSAGE: &str =
    "Markdown is read only in \"`…`\" or with markdownAlwaysOn: true.";

/// `/^<br\s*\/?>$/i`.
fn is_br(s: &str) -> bool {
    let Some(rest) = s
        .get(..3)
        .filter(|h| h.eq_ignore_ascii_case("<br"))
        .map(|_| &s[3..])
    else {
        return false;
    };
    let rest = rest.trim_start_matches(is_space);
    rest == ">" || rest == "/>"
}

/// `text` without the blanks and `<br>`s at its end (`withoutEndBreaks`).
pub fn without_end_breaks(text: &str) -> &str {
    let mut end = text.len();
    loop {
        // Each pass steps back over blanks (any character up to U+0020) and one `<br>`.
        while let Some(c) = text[..end].chars().next_back() {
            if c > ' ' {
                break;
            }
            end -= c.len_utf8();
        }
        let Some(open) = text[..end].rfind('<') else {
            return &text[..end];
        };
        if !is_br(&text[open..end]) {
            return &text[..end];
        }
        end = open;
    }
}

/// `/^"`([^`]*)`"$/` on `s`: the text between the quoted backticks.
fn quoted_markdown(s: &str) -> Option<&str> {
    let inner = s.strip_prefix("\"`")?.strip_suffix("`\"")?;
    (!inner.contains('`')).then_some(inner)
}

/// `/\$\$[\s\S]*?\$\$|\\n/gi` replaced: a written `\n` (either case) becomes `<br>`, math
/// stays as written.
fn written_breaks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut from = 0;
    let b = s.as_bytes();
    while i < b.len() {
        if b[i..].starts_with(b"$$")
            && let Some(k) = s[i + 2..].find("$$")
        {
            i += 2 + k + 2;
            continue;
        }
        if b[i] == b'\\' && matches!(b.get(i + 1), Some(b'n' | b'N')) {
            out.push_str(&s[from..i]);
            out.push_str("<br>");
            i += 2;
            from = i;
            continue;
        }
        i += 1;
    }
    out.push_str(&s[from..]);
    out
}

/// `/\n\s*\n/g` replaced with `\n`: blank lines between written lines go.
fn blank_lines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut from = 0;
    let mut i = 0;
    while let Some(k) = s[i..].find('\n') {
        let at = i + k;
        // The white space run after the `\n`, and the last `\n` in it.
        let run_end = s[at + 1..]
            .char_indices()
            .find(|(_, c)| !is_space(*c))
            .map_or(s.len(), |(j, _)| at + 1 + j);
        match s[at + 1..run_end].rfind('\n') {
            Some(j) => {
                let last = at + 1 + j;
                out.push_str(&s[from..at]);
                out.push('\n');
                from = last + 1;
                i = last + 1;
            }
            None => i = at + 1,
        }
    }
    out.push_str(&s[from..]);
    out
}

/// Reads a label as written (`labelSource`). A quoted markdown string (`"`…`"`, with no
/// backtick inside the outer pair), or a label a parser marked as one (`markdown`), is
/// markdown, without its wrapper. Any other label is plain: tags draw and entities decode, and
/// markdown is text. With `markdown_always_on` every label is markdown; a quoted one is still
/// unwrapped.
///
/// In every label a written `\n` breaks the line as `<br>` does, except inside `$$…$$` math.
/// Blank lines between written lines, and the breaks at the end, are dropped.
pub fn label_source(label: &str, markdown: bool, markdown_always_on: bool) -> LabelSource {
    let read =
        label.contains(['`', '\\', '\n']) || label.chars().next_back().is_some_and(|c| c <= '>');
    // A markdown string has backticks, so a label with nothing to read is none.
    let quoted = if markdown || !read {
        None
    } else {
        quoted_markdown(js_trim(label))
    };
    let text = if read {
        without_end_breaks(&blank_lines(&written_breaks(quoted.unwrap_or(label)))).to_owned()
    } else {
        label.to_owned()
    };
    LabelSource {
        text,
        markup: if markdown || quoted.is_some() || markdown_always_on {
            Markup::Markdown
        } else {
            Markup::Plain
        },
    }
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The end of a pair of emphasis marks around text in one line at `i` (the `RE_PAIR`
/// alternative): the opening mark not after a word character, the closing one not before one
/// or a file extension, and neither next to a blank or another mark.
fn pair_at(s: &str, i: usize) -> Option<usize> {
    let ch = s[i..].chars().next()?;
    if ch != '*' && ch != '_' {
        return None;
    }
    if s[..i].chars().next_back().is_some_and(is_word) {
        return None;
    }
    let lens: &[usize] = if s[i + 1..].starts_with(ch) {
        &[2, 1]
    } else {
        &[1]
    };
    for &len in lens {
        let mark = &s[i..i + len];
        let c = i + len;
        let Some(first) = s[c..].chars().next() else {
            continue;
        };
        if is_space(first) || first == '*' || first == '_' {
            continue;
        }
        let mut e = c + first.len_utf8();
        loop {
            if s[e..].starts_with(mark) {
                let before = s[..e]
                    .chars()
                    .next_back()
                    .expect("after the first character");
                let after = &s[e + len..];
                let mut rest = after.chars();
                let next = rest.next();
                let word_after = next.is_some_and(is_word)
                    || (next == Some('.') && rest.next().is_some_and(is_word));
                if !(is_space(before) || before == '*' || before == '_') && !word_after {
                    return Some(e + len);
                }
            }
            match s[e..].chars().next() {
                Some('\n') | None => break,
                Some(c) => e += c.len_utf8(),
            }
        }
    }
    None
}

/// Whether `text` holds a pair of emphasis marks around text outside math and code spans
/// (`hasPair`).
fn has_pair(text: &str) -> bool {
    let mut i = 0;
    while i < text.len() {
        if text[i..].starts_with("$$")
            && let Some(k) = text[i + 2..].find("$$")
        {
            i += 2 + k + 2;
            continue;
        }
        if text[i..].starts_with('`')
            && let Some(k) = text[i + 1..].find('`')
        {
            i += 1 + k + 1;
            continue;
        }
        if pair_at(text, i).is_some() {
            return true;
        }
        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// Whether `source` is plain and holds emphasis marks around text or a Markdown link: markdown
/// the render draws as written, which gets the `MARKDOWN_NOT_READ` warning (`markdownOutside`).
/// Images are off (`imageLabels`).
pub fn markdown_outside(source: &LabelSource) -> bool {
    source.markup == Markup::Plain && has_markdown(&source.text, false)
}

/// Upstream's `readLabel` (`text/markdown-warning.ts`): [`label_source`] of `label`, giving the
/// render one `MARKDOWN_NOT_READ` through `inline` when it is plain and holds emphasis marks or a
/// Markdown link, and one `HTML_NOT_RENDERED` when it holds an HTML tag core does not draw (SVG
/// output without icon boxes). Call it for every label, in place of [`label_source`].
pub fn read_label(
    label: &str,
    markdown: bool,
    markdown_always_on: bool,
    inline: &super::Inline,
) -> LabelSource {
    let source = label_source(label, markdown, markdown_always_on);
    if markdown_outside(&source) {
        inline.warn(crate::Diagnostic::warning(
            MARKDOWN_NOT_READ,
            MARKDOWN_NOT_READ_MESSAGE,
            crate::Range::default(),
        ));
    }
    // The boxer is the icons extension, which draws the HTML it knows; text output shows tags.
    if inline.icons().is_none()
        && !inline.is_ascii()
        && has_html_only_tag(&source.text, source.markup == Markup::Markdown, false)
    {
        inline.warn(crate::Diagnostic::warning(
            HTML_NOT_RENDERED,
            HTML_NOT_RENDERED_MESSAGE,
            crate::Range::default(),
        ));
    }
    source
}

/// The `HTML_NOT_RENDERED` warning's code.
const HTML_NOT_RENDERED: &str = "HTML_NOT_RENDERED";
/// The `HTML_NOT_RENDERED` warning's message.
const HTML_NOT_RENDERED_MESSAGE: &str = "HTML in labels is not rendered without an HTML labels extension (for <img>, set imageLabels: true): tags are shown as written.";

/// HTML elements outside core's SVG subset (`br`, `b`/`strong`, `i`/`em`, `u`/`ins`,
/// `s`/`strike`/`del`, `sub`, `sup`, `a`); `img` is checked against `imageLabels` separately.
// cspell:disable-next-line
const HTML_ONLY_TAGS: &[&str] = &[
    "blockquote",
    "button",
    "code",
    "dd",
    "div",
    "dl",
    "dt",
    "font",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "iframe",
    "input",
    "kbd",
    "label",
    "li",
    "main",
    "mark",
    "nav",
    "ol",
    "p",
    "pre",
    "script",
    "section",
    "small",
    "span",
    "style",
    "svg",
    "table",
    "tbody",
    "td",
    "th",
    "thead",
    "tr",
    "ul",
];

/// `$$…$$` from `i`: the index after its closing `$$`, or `None`.
fn math_end(text: &str, i: usize) -> Option<usize> {
    if !text[i..].starts_with("$$") {
        return None;
    }
    text[i + 2..].find("$$").map(|e| i + 2 + e + 2)
}

/// The inline code span from `i`: the index after its closing backtick, when it has text on one
/// line and no `<br>` in it.
fn code_end(text: &str, i: usize) -> Option<usize> {
    if !text[i..].starts_with('`') {
        return None;
    }
    let end = text[i + 1..].find('`').map(|e| e + i + 1)?;
    let inner = &text[i + 1..end];
    (end > i + 1 && !inner.contains(['\r', '\n']) && !has_br(inner)).then_some(end + 1)
}

/// Whether `text` holds a `<br>` tag (any case, `/` and blanks allowed).
fn has_br(text: &str) -> bool {
    text.match_indices('<').any(|(i, _)| br_at(text, i) > 0)
}

/// The index after the line break at `i` (a CR, or a `<br>`), or `None`.
fn break_end(text: &str, i: usize) -> Option<usize> {
    match text.as_bytes()[i] {
        b'\r' => Some(
            i + if text.as_bytes().get(i + 1) == Some(&b'\n') {
                2
            } else {
                1
            },
        ),
        b'<' => Some(i + br_at(text, i)).filter(|&e| e > i),
        _ => None,
    }
}

/// `text` with math spans replaced by a dot (or a line break across lines), line breaks as `\n`,
/// and escapes and code spans kept, so that a link inside math is not one and `<br>` breaks.
fn prepare_for_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let c = text[i..].chars().next().unwrap_or(' ');
        if c == '\\' && text[i + 1..].chars().next().is_some_and(is_escapable) {
            out.push_str(&text[i..i + 2]);
            i += 2;
            continue;
        }
        if let Some(end) = code_end(text, i) {
            out.push_str(&text[i..end]);
            i = end;
            continue;
        }
        if let Some(end) = math_end(text, i) {
            out.push(if text[i..end].contains(['\r', '\n']) {
                '\n'
            } else {
                '.'
            });
            i = end;
            continue;
        }
        if let Some(end) = break_end(text, i) {
            out.push('\n');
            i = end;
            continue;
        }
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// The end of the code span from `i` on a line (its closing backtick), or `i` without one.
fn skip_code_span(line: &str, i: usize) -> usize {
    match line[i + 1..].find('`').map(|e| e + i + 1) {
        Some(end) if end > i + 1 => end,
        _ => i,
    }
}

/// Whether a Markdown link's destination looks like a URL, path, file name or anchor (upstream's
/// `RE_LINK_DEST`): `mailto:` with a target, `scheme://`, or a `.`, `/` or `#` anywhere. Prose
/// such as `see [1](2)` stays quiet.
fn link_dest(dest: &str) -> bool {
    if dest.contains(['.', '/', '#']) {
        return true;
    }
    if dest
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("mailto:"))
        && dest[7..].chars().next().is_some_and(|c| !is_space(c))
    {
        return true;
    }
    let n = dest
        .find(|c: char| matches!(c, ':' | '/' | '?' | '#') || is_space(c))
        .unwrap_or(dest.len());
    n > 0 && dest[n..].starts_with("://")
}

/// The link at `i` (a `[`) on a line, checked for the warning: `None` when it is a link that
/// draws, else the index after it. An image (`![`) counts only with `images`.
fn link_check_at(
    line: &str,
    i: usize,
    marks: &mut Marks,
    escaped_bang: bool,
    images: bool,
) -> Option<usize> {
    let Some(found) = md_link_at(line, i, marks) else {
        return Some(i);
    };
    let is_img = line[..i].ends_with('!') && !escaped_bang;
    let prev = if is_img {
        line[..i - 1].chars().next_back()
    } else {
        line[..i].chars().next_back()
    };
    let word_prefix = prev.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
    let active = if is_img {
        images
    } else {
        !js_trim(&found.label).is_empty()
    };
    if !word_prefix && active && link_dest(&found.dest) {
        None
    } else {
        Some(found.end - 1)
    }
}

/// Whether a line holds a Markdown link (or, with `images`, an image) that draws: see
/// [`link_check_at`].
fn has_link_in_line(line: &str, images: bool) -> bool {
    if !line.contains("](") {
        return false;
    }
    let mut marks = Marks::default();
    let mut escaped: Option<usize> = None;
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let ch = b[i];
        if ch == b'\\' && b.get(i + 1).is_some_and(u8::is_ascii_punctuation) {
            escaped = Some(i + 1);
            i += 2;
            continue;
        }
        if ch == b'`' {
            i = skip_code_span(line, i);
        } else if ch == b'['
            && let Some(next) = link_check_at(
                line,
                i,
                &mut marks,
                escaped.is_some_and(|e| i > 0 && e == i - 1),
                images,
            )
        {
            i = next;
        } else if ch == b'[' {
            return true;
        }
        i += 1;
    }
    false
}

/// Whether `text` holds a Markdown link that draws (a URL, path or anchor destination), with
/// `images` also a Markdown image.
fn has_link(text: &str, images: bool) -> bool {
    text.contains("](")
        && prepare_for_links(text)
            .split('\n')
            .any(|line| has_link_in_line(line, images))
}

/// Whether `text` holds emphasis marks around text or a link: what the render draws as written
/// in a plain label (`hasMarkdown`).
fn has_markdown(text: &str, images: bool) -> bool {
    has_pair(text) || has_link(text, images)
}

/// The token at `i` of a line when it is Markdown syntax that keeps its text (an escape, a code
/// span, math or a link, with the link's text as written), and the index after it.
fn link_meta_token(line: &str, i: usize, marks: &mut Marks) -> Option<(String, usize)> {
    let b = line.as_bytes();
    match b[i] {
        b'\\' if b.get(i + 1).is_some_and(u8::is_ascii_punctuation) => {
            Some((line[i..i + 2].to_owned(), i + 2))
        }
        b'`' => {
            let end = skip_code_span(line, i);
            Some((line[i..end + 1].to_owned(), end + 1))
        }
        b'$' => math_end(line, i).map(|end| (line[i..end].to_owned(), end)),
        b'[' => md_link_at(line, i, marks).map(|f| (f.label, f.end)),
        _ => None,
    }
}

/// `line` with each Markdown link's destination and title dropped, keeping its text.
fn strip_md_link_meta_line(line: &str) -> String {
    if !line.contains("](") {
        return line.to_owned();
    }
    let mut marks = Marks::default();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < line.len() {
        if let Some((token, next)) = link_meta_token(line, i, &mut marks) {
            out.push_str(&token);
            i = next;
        } else {
            let c = line[i..].chars().next().unwrap_or(' ');
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

/// An HTML tag's closing `/` (true), name and attributes.
type HtmlTag<'a> = (bool, &'a str, &'a str);

/// The HTML tag or other span that starts at `i` in `s` (`RE_HTML`, and `RE_HTML_MD` with escapes
/// in markdown): the index after it, and for a tag its closing `/`, name and attributes.
fn html_match_at(s: &str, i: usize, markdown: bool) -> Option<(usize, Option<HtmlTag<'_>>)> {
    let b = s.as_bytes();
    match b[i] {
        b'\\' if markdown && b.get(i + 1).is_some_and(u8::is_ascii_punctuation) => {
            Some((i + 2, None))
        }
        b'$' => math_end(s, i).map(|end| (end, None)),
        b'`' => {
            let k = s[i + 1..].find(['`', '\r', '\n'])? + i + 1;
            (b[k] == b'`').then_some((k + 1, None))
        }
        b'<' if i == 0 || b[i - 1] != b'<' => {
            let closing = b.get(i + 1) == Some(&b'/');
            let start = i + 1 + usize::from(closing);
            if !b.get(start).is_some_and(u8::is_ascii_alphabetic) {
                return None;
            }
            let name_end = start
                + s[start..]
                    .bytes()
                    .take_while(u8::is_ascii_alphanumeric)
                    .count();
            if !s[name_end..]
                .chars()
                .next()
                .is_some_and(|c| is_space(c) || c == '/' || c == '>')
            {
                return None;
            }
            let attrs_end = s[name_end..].find(['<', '>']).map(|e| e + name_end)?;
            (b[attrs_end] == b'>').then(|| {
                (
                    attrs_end + 1,
                    Some((closing, &s[start..name_end], &s[name_end..attrs_end])),
                )
            })
        }
        _ => None,
    }
}

/// Whether `text` holds an HTML tag that the render does not draw: one outside core's SVG
/// subset, or `<img>` while `images` is off (`hasHtmlOnlyTag`). A bare mixed-case name such as
/// `<Style>` is a generic type, not HTML.
fn has_html_only_tag(text: &str, markdown: bool, images: bool) -> bool {
    if !text.contains('<') || !text.contains('>') {
        return false;
    }
    let scan = if markdown && text.contains("](") {
        text.split('\n')
            .map(strip_md_link_meta_line)
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        text.to_owned()
    };
    let s = scan.as_str();
    let mut i = 0;
    while i < s.len() {
        let Some((end, tag)) = html_match_at(s, i, markdown) else {
            i += s[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        i = end;
        let Some((closing, name, attrs)) = tag else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        let skipped = if lower == "img" {
            images
        } else {
            !HTML_ONLY_TAGS.contains(&lower.as_str())
        };
        if skipped
            || (!closing && attrs.is_empty() && name != lower && name != name.to_ascii_uppercase())
        {
            continue;
        }
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_labels() {
        let s = label_source("a\\nb", false, false);
        assert_eq!(s.text, "a<br>b");
        assert_eq!(s.markup, Markup::Plain);
        let s = label_source("\"`**x**`\"", false, false);
        assert_eq!((s.text.as_str(), s.markup), ("**x**", Markup::Markdown));
        assert_eq!(label_source("a\n \n b<br/> ", false, false).text, "a\n b");
        assert_eq!(label_source("$$\\neq$$", false, false).text, "$$\\neq$$");
        assert!(markdown_outside(&label_source("a **b** c", false, false)));
        assert!(!markdown_outside(&label_source(
            "snake_case_word",
            false,
            false
        )));
        assert!(!markdown_outside(&label_source("`**b**`", false, false)));
    }
}
