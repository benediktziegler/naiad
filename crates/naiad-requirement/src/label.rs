// Ported from mermaid 12.3.0, the parts of `src/rendering-util/createText.ts`,
// `src/rendering-util/handle-markdown-text.ts` (`markdownToHTML`) and
// `src/rendering-util/rendering-elements/shapes/requirementBox.ts` (`addText`) that decide what
// a requirement diagram's HTML labels show, and the effect (not the code) of DOMPurify and
// marked on that text.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! What a label shows and how big it is.
//!
//! Mermaid 12 turns each label into HTML: the text with its entity placeholders decoded is
//! sanitized, read as markdown by marked and put in a `<span>` that the browser lays out on
//! one line per paragraph or `<br>` (`white-space: nowrap`), 24px a line (16px text,
//! `line-height: 1.5`). naiad reads the same subset of that: `**strong**` and `__strong__`
//! (bold), `*em*` and `_em_`, backslash escapes, newlines, the HTML tags `<b>`, `<strong>`,
//! `<br>` and block elements (a new line), other tags dropped (their text kept, but not that
//! of `<script>` and `<style>`), and character references. Other markdown (code spans, links,
//! headings, lists) shows as written, as marked's unsupported tokens do.

use naiad_core::text::{Font, Measurer, Style, entity_at};
use naiad_core::v12::decode_entities;

/// A line of a label: runs of text, each bold or not.
pub(crate) type Line = Vec<(String, bool)>;

/// The size of a laid-out label.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    /// Its lines.
    pub lines: Vec<Line>,
    /// The widest line in px.
    pub width: f64,
    /// 24px a line.
    pub height: f64,
}

/// The height of a line: 16px at `line-height: 1.5`.
pub const LINE_HEIGHT: f64 = 24.0;

/// The size labels are measured at.
pub const FONT_SIZE: f64 = 16.0;

/// Block elements, which start and end a line.
const BLOCKS: [&str; 16] = [
    "p",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "li",
    "ul",
    "ol",
    "pre",
    "blockquote",
    "table",
    "tr",
    "hr",
];

/// A piece of a label before white space is collapsed.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Text(String, bool),
    /// `<br>` or a newline: always a new line.
    Break,
    /// A block boundary: a new line unless the current one is empty.
    Block,
}

/// A markdown delimiter run found in the text: its byte range and what it does.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Mark {
    /// An escaped character: drop the backslash.
    Escape,
    /// Opens or closes bold.
    Strong,
    /// Opens or closes emphasis (no change in width).
    Em,
}

fn is_punct(c: char) -> bool {
    c.is_ascii_punctuation()
}

/// Whether the delimiter run `s[at..at + len]` can open / close emphasis (CommonMark's
/// flanking rules, `_` not inside words).
fn flanking(s: &str, at: usize, len: usize) -> (bool, bool) {
    let before = s[..at].chars().next_back();
    let after = s[at + len..].chars().next();
    let ws = |c: Option<char>| c.is_none_or(char::is_whitespace);
    let punct = |c: Option<char>| c.is_some_and(is_punct);
    let left = !ws(after) && (!punct(after) || ws(before) || punct(before));
    let right = !ws(before) && (!punct(before) || ws(after) || punct(after));
    if s.as_bytes()[at] == b'_' {
        (
            left && (!right || punct(before)),
            right && (!left || punct(after)),
        )
    } else {
        (left, right)
    }
}

/// The markdown marks of `s`, by byte offset: escapes, then `**`/`__` pairs, then `*`/`_`
/// pairs (outside HTML tags).
fn marks(s: &str) -> Vec<(usize, usize, Mark)> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    // Delimiter runs: (start, len, char, can open, can close).
    let mut runs: Vec<(usize, usize, u8, bool, bool)> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' if b.get(i + 1).is_some_and(|c| c.is_ascii_punctuation()) => {
                out.push((i, 1, Mark::Escape));
                i += 2;
            }
            b'<' if tag_at(s, i).is_some() => {
                i += tag_at(s, i).map_or(1, |t| t.len);
            }
            c @ (b'*' | b'_') => {
                let mut j = i;
                while j < b.len() && b[j] == c {
                    j += 1;
                }
                let (open, close) = flanking(s, i, j - i);
                runs.push((i, j - i, c, open, close));
                i = j;
            }
            _ => i += 1,
        }
    }
    // Pair each closer with the nearest opener of the same character (strong when both have
    // two left), as a stack per character.
    let mut left: Vec<(usize, usize)> = runs.iter().map(|r| (0, r.1)).collect();
    let mut stars: Vec<usize> = Vec::new();
    let mut lines: Vec<usize> = Vec::new();
    for k in 0..runs.len() {
        let stack = if runs[k].2 == b'*' {
            &mut stars
        } else {
            &mut lines
        };
        if runs[k].4 {
            while left[k].1 > left[k].0 {
                let Some(&o) = stack.last() else { break };
                let n = if left[o].1 - left[o].0 >= 2 && left[k].1 - left[k].0 >= 2 {
                    2
                } else {
                    1
                };
                let mark = if n == 2 { Mark::Strong } else { Mark::Em };
                // The opener's delimiters nearest the text, the closer's first.
                out.push((runs[o].0 + left[o].1 - n, n, mark));
                out.push((runs[k].0 + left[k].0, n, mark));
                left[o].1 -= n;
                left[k].0 += n;
                if left[o].1 == left[o].0 {
                    stack.pop();
                }
            }
        }
        if runs[k].3 && left[k].1 > left[k].0 {
            stack.push(k);
        }
    }
    out.sort_by_key(|m| m.0);
    out
}

/// An HTML tag at `at`: its lowercase name, whether it closes, its length.
struct Tag {
    name: String,
    closing: bool,
    len: usize,
}

fn tag_at(s: &str, at: usize) -> Option<Tag> {
    let rest = &s[at..];
    let mut chars = rest.char_indices().skip(1);
    let (mut i, mut c) = chars.next()?;
    let closing = c == '/';
    if closing {
        (i, c) = chars.next()?;
    }
    if !c.is_ascii_alphabetic() {
        return None;
    }
    let name_start = i;
    let mut name_end = rest.len();
    for (j, d) in rest[i..].char_indices() {
        if !(d.is_ascii_alphanumeric() || d == '-') {
            name_end = i + j;
            break;
        }
    }
    let end = rest[name_end..].find('>')? + name_end + 1;
    // A tag cannot contain another `<`.
    if rest[name_start..end - 1].contains('<') {
        return None;
    }
    Some(Tag {
        name: rest[name_start..name_end].to_ascii_lowercase(),
        closing,
        len: end,
    })
}

/// The pieces of the label text `s` (with Mermaid 12's entity placeholders), every run bold
/// when `bold`.
fn pieces(s: &str, bold: bool) -> Vec<Piece> {
    let s = decode_entities(s);
    let marks = marks(&s);
    let mut out = Vec::new();
    let mut text = String::new();
    let mut strong = 0usize;
    let mut tags_bold = 0usize;
    let mut skip_until: Option<String> = None;
    let flush = |text: &mut String, out: &mut Vec<Piece>, b: bool| {
        if !text.is_empty() {
            out.push(Piece::Text(std::mem::take(text), b));
        }
    };
    let mut next_mark = 0;
    let mut i = 0;
    let bytes = s.as_bytes();
    while i < s.len() {
        let is_bold = bold || strong % 2 == 1 || tags_bold > 0;
        if let Some(&(at, len, mark)) = marks.get(next_mark)
            && at == i
        {
            next_mark += 1;
            match mark {
                Mark::Escape => {
                    let c = s[i + 1..].chars().next().expect("escaped character");
                    text.push(c);
                    i += 1 + c.len_utf8();
                }
                Mark::Strong => {
                    flush(&mut text, &mut out, is_bold);
                    strong += 1;
                    i += len;
                }
                Mark::Em => {
                    flush(&mut text, &mut out, is_bold);
                    i += len;
                }
            }
            continue;
        }
        if bytes[i] == b'<'
            && let Some(tag) = tag_at(&s, i)
        {
            i += tag.len;
            if let Some(until) = &skip_until {
                if tag.closing && &tag.name == until {
                    skip_until = None;
                }
                continue;
            }
            flush(&mut text, &mut out, is_bold);
            match tag.name.as_str() {
                "br" => out.push(Piece::Break),
                "b" | "strong" => {
                    if tag.closing {
                        tags_bold = tags_bold.saturating_sub(1);
                    } else {
                        tags_bold += 1;
                    }
                }
                "script" | "style" if !tag.closing => skip_until = Some(tag.name),
                name if BLOCKS.contains(&name) => out.push(Piece::Block),
                _ => {}
            }
            continue;
        }
        if skip_until.is_some() {
            i += s[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        if bytes[i] == b'&' {
            // References are short: look for the `;` close by only.
            let mut end = s.len().min(i + 40);
            while !s.is_char_boundary(end) {
                end -= 1;
            }
            if s[i..end].contains(';')
                && let Some((t, n)) = entity_at(&s, i)
            {
                text.push_str(&t);
                i += n;
                continue;
            }
        }
        let c = s[i..].chars().next().expect("in range");
        if c == '\n' {
            flush(&mut text, &mut out, is_bold);
            // marked reads a run of line breaks as one break (or a new paragraph).
            if !matches!(out.last(), Some(Piece::Break)) {
                out.push(Piece::Break);
            }
        } else {
            text.push(c);
        }
        i += c.len_utf8();
    }
    let is_bold = bold || strong % 2 == 1 || tags_bold > 0;
    flush(&mut text, &mut out, is_bold);
    out
}

/// The lines a browser lays out from `pieces`: white space collapsed, lines trimmed, empty
/// lines at the end dropped.
fn lines(pieces: Vec<Piece>) -> Vec<Line> {
    let mut raw: Vec<Vec<(String, bool)>> = vec![Vec::new()];
    for p in pieces {
        match p {
            Piece::Text(t, b) => raw.last_mut().expect("a line").push((t, b)),
            Piece::Break => raw.push(Vec::new()),
            Piece::Block => {
                if !raw.last().expect("a line").is_empty() {
                    raw.push(Vec::new());
                }
            }
        }
    }
    let mut out: Vec<Line> = Vec::new();
    for line in raw {
        let mut runs: Line = Vec::new();
        let mut prev_space = true;
        for (text, bold) in line {
            let mut t = String::new();
            for c in text.chars() {
                if matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c') {
                    if !prev_space {
                        t.push(' ');
                    }
                    prev_space = true;
                } else {
                    t.push(c);
                    prev_space = false;
                }
            }
            if !t.is_empty() {
                runs.push((t, bold));
            }
        }
        while let Some(last) = runs.last_mut() {
            if last.0.ends_with(' ') {
                last.0.pop();
                if last.0.is_empty() {
                    runs.pop();
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        out.push(runs);
    }
    while out.last().is_some_and(Vec::is_empty) {
        out.pop();
    }
    out
}

/// Lays out the label text `s`: its lines and size, measured in `family` at 16px.
pub fn layout(s: &str, bold: bool, measurer: &dyn Measurer, family: &str) -> Label {
    let lines = lines(pieces(s, bold));
    let font = Font {
        family: family.to_owned(),
        size: FONT_SIZE,
        weight: 400,
    };
    let mut width: f64 = 0.0;
    for line in &lines {
        let w: f64 = line
            .iter()
            .map(|(t, b)| measurer.width(t, &font, if *b { Style::BOLD } else { Style::NONE }))
            .sum();
        width = width.max(w);
    }
    Label {
        height: lines.len() as f64 * LINE_HEIGHT,
        lines,
        width,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(s: &str) -> Vec<Vec<(String, bool)>> {
        lines(pieces(s, false))
    }

    fn runs(v: &[(&str, bool)]) -> Vec<(String, bool)> {
        v.iter().map(|(t, b)| ((*t).to_owned(), *b)).collect()
    }

    #[test]
    fn ampersands_before_multibyte_text() {
        // Found by fuzzing: the window searched for `;` ended inside a character.
        let s = format!("&{}é;", "x".repeat(38));
        assert_eq!(show(&s), [runs(&[(s.as_str(), false)])]);
    }

    #[test]
    fn reads_markdown_and_html() {
        assert_eq!(
            show("&lt;&lt;Requirement&gt;&gt;"),
            [runs(&[("<<Requirement>>", false)])]
        );
        assert_eq!(
            show("**bold** name"),
            [runs(&[("bold", true), (" name", false)])]
        );
        assert_eq!(
            show("ID: *em* id"),
            [runs(&[("ID: ", false), ("em", false), (" id", false)])]
        );
        assert_eq!(show("a\\*b\\*c"), [runs(&[("a*b*c", false)])]);
        assert_eq!(
            show("snake_case_name"),
            [runs(&[("snake_case_name", false)])]
        );
        assert_eq!(
            show("<b>html</b> name"),
            [runs(&[("html", true), (" name", false)])]
        );
        assert_eq!(show("x \u{fb02}°amp¶ß y"), [runs(&[("x & y", false)])]);
        assert_eq!(
            show("a<br>b"),
            [runs(&[("a", false)]), runs(&[("b", false)])]
        );
        assert_eq!(
            show("a\n\n  b"),
            [runs(&[("a", false)]), runs(&[("b", false)])]
        );
        assert_eq!(
            show("a <x>y</x> <script>z</script>"),
            [runs(&[("a ", false), ("y", false)])]
        );
        assert_eq!(show("2 * 3 = 6"), [runs(&[("2 * 3 = 6", false)])]);
        assert!(show("").is_empty());
    }

    #[test]
    fn many_ampersands_stay_linear() {
        let s = "&".repeat(100_000);
        assert_eq!(show(&s)[0][0].0.len(), 100_000);
    }
}
