// Ported from @mermaid-js/core 13.0.0-alpha.1, `src/text/label.ts` and `src/text/entities.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License.
// `label.ts` is based on Pele (https://github.com/obsidianmd/pele), Copyright (c) 2026 kepano.
// MIT License. See THIRD_PARTY_NOTICES.

//! Label layout: explicit line breaks, the HTML subset and character references.
//!
//! Not ported yet: greedy wrapping at a finite `max_width`, markdown strings (emphasis,
//! inline code, bullets) and inline boxes (icons, KaTeX). Labels are laid out as if
//! `max_width` were infinite and markdown were off.

use super::measurer::{Font, Measurer, Style};

/// One run of text in one style, measured.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// The text as drawn.
    pub text: String,
    /// Its style flags.
    pub style: Style,
    /// Its advance width in px.
    pub width: f64,
}

/// A laid-out label: lines of runs and the box they fill.
#[derive(Debug, Clone, PartialEq)]
pub struct LabelBox {
    /// Lines, each a list of runs (an empty line has none).
    pub lines: Vec<Vec<Run>>,
    /// Each line's indent in px.
    pub indents: Vec<f64>,
    /// Each line's width in px, indent included.
    pub widths: Vec<f64>,
    /// The widest line.
    pub width: f64,
    /// All lines.
    pub height: f64,
    /// Distance between baselines.
    pub line_height: f64,
    /// The first baseline below the top.
    pub baseline: f64,
    /// Lines start at the left edge rather than centred.
    pub left: bool,
}

/// Lays out `raw` in `font`: splits it at explicit breaks (`<br>`, newlines, a literal `\n`),
/// applies the HTML subset (`<b>`, `<i>`, …) and character references, and collapses white
/// space. `max_width` is accepted for API parity; wrapping is not ported yet.
pub fn layout_label(raw: &str, font: &Font, max_width: f64, measurer: &dyn Measurer) -> LabelBox {
    let _ = max_width;
    let m = measurer.metrics(font);
    let boxed = |lines: Vec<Vec<Run>>, indents: Vec<f64>, widths: Vec<f64>| {
        let width = widths.iter().copied().fold(0.0, f64::max);
        LabelBox {
            height: lines.len() as f64 * m.line_height,
            lines,
            indents,
            widths,
            width,
            line_height: m.line_height,
            baseline: m.ascent,
            left: false,
        }
    };
    let text = js_trim(raw);
    if text.is_empty() {
        return boxed(vec![], vec![], vec![]);
    }
    if !is_slow(text) {
        let width = measurer.width(text, font, Style::NONE);
        let run = Run {
            text: text.to_owned(),
            style: Style::NONE,
            width,
        };
        return boxed(vec![vec![run]], vec![0.0], vec![width]);
    }
    let mut lines = Vec::new();
    let mut indents = Vec::new();
    let mut widths = Vec::new();
    let mut tags = Tags::default();
    for source in plain_lines(text) {
        let pieces = tidy(inline(source, Style::NONE, &mut tags));
        let runs = finish(pieces, font, measurer);
        widths.push(runs.iter().map(|r| r.width).sum());
        indents.push(0.0);
        lines.push(runs);
    }
    boxed(lines, indents, widths)
}

/// JavaScript's `String.prototype.trim`: Unicode white space and U+FEFF.
fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

/// Anything that needs more than measuring once (upstream `RE_SLOW`).
fn is_slow(text: &str) -> bool {
    text.contains("  ")
        || text.contains([
            '<', '&', '*', '_', '`', '\\', '\n', '\r', '\t', '\u{ad}', '\u{200b}',
        ])
}

/// Splits at `\n` (two characters), CRLF, CR, LF and `<br>`, `<br/>`, `<br />` (any case).
fn plain_lines(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    let mut i = 0;
    while i < b.len() {
        let len = if b[i] == b'\\' && b.get(i + 1) == Some(&b'n') {
            2
        } else if b[i] == b'\r' {
            if b.get(i + 1) == Some(&b'\n') { 2 } else { 1 }
        } else if b[i] == b'\n' {
            1
        } else if b[i] == b'<' {
            br_at(b, i)
        } else {
            0
        };
        if len > 0 {
            out.push(&text[from..i]);
            i += len;
            from = i;
        } else {
            i += 1;
        }
    }
    out.push(&text[from..]);
    out
}

/// The length of `<br\s*/?>` at `i`, or 0.
fn br_at(b: &[u8], i: usize) -> usize {
    if b.len() < i + 3 || !b[i + 1..i + 3].eq_ignore_ascii_case(b"br") {
        return 0;
    }
    let mut j = i + 3;
    while j < b.len() && b[j].is_ascii_whitespace() {
        j += 1;
    }
    if b.get(j) == Some(&b'/') {
        j += 1;
    }
    if b.get(j) == Some(&b'>') {
        j + 1 - i
    } else {
        0
    }
}

#[derive(Default)]
struct Tags {
    bold: u32,
    italic: u32,
}

struct Piece {
    text: String,
    style: Style,
}

const BOLD_TAGS: &[&str] = &["b", "strong"];
const ITALIC_TAGS: &[&str] = &["i", "em"];
/// HTML elements whose tags are dropped, text kept. Anything else shaped like a tag, such as
/// the type in `List<T>`, is text.
const HTML_TAGS: &str = "a abbr address article aside audio b bdi bdo big blockquote body br button caption center cite code col colgroup data dd del details dfn dialog div dl dt em embed fieldset figcaption figure font footer form h1 h2 h3 h4 h5 h6 head header hr html i iframe img input ins kbd label legend li link main map mark meta meter nav noscript object ol optgroup option output p picture pre progress q rp rt ruby s samp script section select small source span strike strong style sub summary sup table tbody td template textarea tfoot th thead time title tr track tt u ul var video wbr";

/// `<(/?)([a-zA-Z][\w-]*)(?:\s[^<>]*)?/?>` at `i`: (closing, lower-case name, length).
fn tag_at(s: &str, i: usize) -> Option<(bool, String, usize)> {
    let b = s.as_bytes();
    let mut j = i + 1;
    let closing = b.get(j) == Some(&b'/');
    if closing {
        j += 1;
    }
    if !b.get(j)?.is_ascii_alphabetic() {
        return None;
    }
    let name_start = j;
    while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || b[j] == b'-') {
        j += 1;
    }
    let name = s[name_start..j].to_ascii_lowercase();
    // Optional attributes: white space, then anything but `<` and `>`. The regex backtracks
    // to let `/?>` match, which the `>` search below covers.
    if b.get(j).is_some_and(|c| c.is_ascii_whitespace()) {
        let rest = &s[j..];
        let end = rest.find(['<', '>'])?;
        if rest.as_bytes()[end] != b'>' {
            return None;
        }
        return Some((closing, name, j + end + 1 - i));
    }
    if b.get(j) == Some(&b'/') {
        j += 1;
    }
    (b.get(j) == Some(&b'>')).then(|| (closing, name, j + 1 - i))
}

const NAMED_ENTITIES: &[(&str, &str)] = &[
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("apos", "'"),
    ("nbsp", "\u{a0}"),
    ("shy", "\u{ad}"),
    ("copy", "©"),
    ("reg", "®"),
    ("trade", "™"),
    ("deg", "°"),
    ("plusmn", "±"),
    ("times", "×"),
    ("divide", "÷"),
    ("middot", "·"),
    ("bull", "•"),
    ("hellip", "…"),
    ("ndash", "–"),
    ("mdash", "—"),
    ("lsquo", "‘"),
    ("rsquo", "’"),
    ("ldquo", "“"),
    ("rdquo", "”"),
    ("laquo", "«"),
    ("raquo", "»"),
    ("sect", "§"),
    ("para", "¶"),
    ("euro", "€"),
    ("pound", "£"),
    ("yen", "¥"),
    ("cent", "¢"),
    ("larr", "←"),
    ("rarr", "→"),
    ("uarr", "↑"),
    ("darr", "↓"),
    ("harr", "↔"),
    ("rArr", "⇒"),
    ("lArr", "⇐"),
    ("hArr", "⇔"),
    ("ne", "≠"),
    ("le", "≤"),
    ("ge", "≥"),
    ("infin", "∞"),
    ("check", "✓"),
    ("hearts", "♥"),
];

/// Decodes the character reference at `at`: (text, length replaced).
fn entity_at(s: &str, at: usize) -> Option<(String, usize)> {
    let rest = &s[at + 1..];
    let semi = rest.find(';')?;
    let body = &rest[..semi];
    let len = semi + 2;
    let code = if let Some(hex) = body
        .strip_prefix(['#'])
        .and_then(|h| h.strip_prefix(['x', 'X']))
    {
        if hex.is_empty() || hex.len() > 6 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(hex, 16).ok()?
    } else if let Some(dec) = body.strip_prefix('#') {
        if dec.is_empty() || dec.len() > 7 || !dec.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        dec.parse().ok()?
    } else {
        let b = body.as_bytes();
        let ok = (2..=32).contains(&b.len())
            && b[0].is_ascii_alphabetic()
            && b.iter().all(u8::is_ascii_alphanumeric);
        if !ok {
            return None;
        }
        let (_, text) = NAMED_ENTITIES.iter().find(|(n, _)| *n == body)?;
        return Some(((*text).to_owned(), len));
    };
    // NUL, surrogates and out-of-range code points become U+FFFD, as in HTML.
    let ch = char::from_u32(code)
        .filter(|_| code > 0)
        .unwrap_or('\u{fffd}');
    Some((ch.to_string(), len))
}

/// Splits one line into styled pieces: HTML subset tags and character references.
fn inline(source: &str, base: Style, tags: &mut Tags) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut text = String::new();
    let current = |tags: &Tags| {
        let mut s = base;
        if tags.bold > 0 {
            s = s | Style::BOLD;
        }
        if tags.italic > 0 {
            s = s | Style::ITALIC;
        }
        s
    };
    let mut style = current(tags);
    let mut i = 0;
    while i < source.len() {
        let ch = source[i..].chars().next().expect("in bounds");
        if ch == '<' {
            if let Some((closing, name, len)) = tag_at(source, i) {
                if HTML_TAGS.split(' ').any(|t| t == name) {
                    let step = |n: u32| if closing { n.saturating_sub(1) } else { n + 1 };
                    if BOLD_TAGS.contains(&name.as_str()) {
                        tags.bold = step(tags.bold);
                    } else if ITALIC_TAGS.contains(&name.as_str()) {
                        tags.italic = step(tags.italic);
                    }
                    let next = current(tags);
                    if next != style {
                        if !text.is_empty() {
                            out.push(Piece {
                                text: std::mem::take(&mut text),
                                style,
                            });
                        }
                        style = next;
                    }
                    i += len;
                    continue;
                }
            }
        } else if ch == '&' {
            if let Some((decoded, len)) = entity_at(source, i) {
                text.push_str(&decoded);
                i += len;
                continue;
            }
        }
        text.push(ch);
        i += ch.len_utf8();
    }
    if !text.is_empty() {
        out.push(Piece { text, style });
    }
    out
}

/// Collapses runs of spaces and tabs within and across pieces and trims the line.
fn tidy(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut space = true;
    for piece in pieces {
        let mut text = String::with_capacity(piece.text.len());
        let mut in_blank = false;
        for c in piece.text.chars() {
            if c == ' ' || c == '\t' {
                if !in_blank {
                    text.push(' ');
                }
                in_blank = true;
            } else {
                text.push(c);
                in_blank = false;
            }
        }
        if space && text.starts_with(' ') {
            text.remove(0);
        }
        if text.is_empty() {
            continue;
        }
        space = text.ends_with(' ');
        out.push(Piece {
            text,
            style: piece.style,
        });
    }
    if let Some(last) = out.last_mut() {
        if last.text.ends_with(' ') {
            last.text.pop();
        }
    }
    out.retain(|p| !p.text.is_empty());
    out
}

/// Merges same-style pieces, trims the line ends, drops break hints and measures the runs.
fn finish(pieces: Vec<Piece>, font: &Font, measurer: &dyn Measurer) -> Vec<Run> {
    let mut merged: Vec<Piece> = Vec::new();
    for piece in pieces {
        match merged.last_mut() {
            Some(last) if last.style == piece.style => last.text.push_str(&piece.text),
            _ => merged.push(piece),
        }
    }
    if let Some(first) = merged.first_mut() {
        first.text = js_trim_start(&first.text).to_owned();
    }
    if let Some(last) = merged.last_mut() {
        last.text = js_trim_end(&last.text).to_owned();
    }
    merged
        .into_iter()
        .filter_map(|p| {
            let text: String = p
                .text
                .chars()
                .filter(|c| !matches!(c, '\u{ad}' | '\u{200b}'))
                .collect();
            (!text.is_empty()).then(|| Run {
                width: measurer.width(&text, font, p.style),
                text,
                style: p.style,
            })
        })
        .collect()
}

fn js_trim_start(s: &str) -> &str {
    s.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

fn js_trim_end(s: &str) -> &str {
    s.trim_end_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::TableMeasurer;

    fn font() -> Font {
        Font {
            family: "arial".into(),
            size: 17.0,
            weight: 400,
        }
    }

    #[test]
    fn plain_label_is_one_run() {
        let b = layout_label("  Dogs ", &font(), f64::INFINITY, &TableMeasurer);
        assert_eq!(b.lines.len(), 1);
        assert_eq!(b.lines[0][0].text, "Dogs");
    }

    #[test]
    fn breaks_tags_and_entities() {
        let b = layout_label(
            "a<br>b  &amp; <b>c</b>\\nd",
            &font(),
            f64::INFINITY,
            &TableMeasurer,
        );
        let texts: Vec<Vec<&str>> = b
            .lines
            .iter()
            .map(|l| l.iter().map(|r| r.text.as_str()).collect())
            .collect();
        assert_eq!(texts, vec![vec!["a"], vec!["b & ", "c"], vec!["d"]]);
        assert_eq!(b.lines[1][1].style, Style::BOLD);
        assert!((b.height - 3.0 * b.line_height).abs() < 1e-9);
    }

    #[test]
    fn non_html_tags_are_text() {
        let b = layout_label("List<T>", &font(), f64::INFINITY, &TableMeasurer);
        assert_eq!(b.lines[0][0].text, "List<T>");
    }
}
