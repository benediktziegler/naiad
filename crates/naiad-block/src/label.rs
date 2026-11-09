// Ported from mermaid 12.3.0, the HTML label path block diagrams take:
// `src/rendering-util/rendering-elements/shapes/util.ts` (`labelHelper`),
// `src/rendering-util/createText.ts` (`createText`, `addHtmlSpan`, `replaceIconSubstring`) and
// `src/rendering-util/handle-markdown-text.ts` (`nonMarkdownToHTML`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Labels: the HTML v12 puts in a label's `<div>`, and the box the fixture generator's measurer
//! gives that `<div>` (`tools/geometry/block.mjs`): lines 1.5 × 16px high, a `max-width` that
//! caps the width, and a fixed `width` (v12's `break-spaces` mode, set when the text reaches
//! the `max-width`) that wraps greedily at spaces.

use naiad_core::text::Run;
use naiad_core::text::{Font, Measurer, Style};
use naiad_core::v12::decode_entities;

use naiad_core::v12::html::{self, purify};

pub use naiad_core::text::LabelBox;

/// The labels' font size (v12's `fontSize`).
pub const FONT_SIZE: f64 = 16.0;
/// The height of a line (`line-height: 1.5`).
pub const LINE_HEIGHT: f64 = 1.5 * FONT_SIZE;

/// `nonMarkdownToHTML`.
fn non_markdown(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    format!(
        "<p>{}</p>",
        text.replace("\\n", "<br />").replace('\n', "<br />")
    )
}

/// `replaceIconSubstring` without registered icons: `fa:fa-x` becomes an empty `<i>`.
fn icons(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut copied = 0;
    while i < b.len() {
        if b[i] == b'f' && b.get(i + 1) == Some(&b'a') {
            let mut j = i + 2;
            if matches!(b.get(j), Some(b'b' | b'k' | b'l' | b'r' | b's'))
                && b.get(j + 1) == Some(&b':')
            {
                j += 1;
            }
            if b.get(j) == Some(&b':') && text[j + 1..].starts_with("fa-") {
                let start = j + 4;
                let mut k = start;
                while k < b.len() && (b[k].is_ascii_alphanumeric() || b[k] == b'_' || b[k] == b'-')
                {
                    k += 1;
                }
                if k > start {
                    out.push_str(&text[copied..i]);
                    // `sanitizeText(fullMatch)` leaves `fa:fa-x` as it is.
                    out.push_str(&format!(
                        "<i class='{}'></i>",
                        text[i..k].replacen(':', " ", 1)
                    ));
                    i = k;
                    copied = k;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.push_str(&text[copied..]);
    out
}

/// `createText`'s HTML for `text`: what the label's `<span>` holds.
fn create_text(text: &str) -> String {
    purify(&icons(&decode_entities(&non_markdown(text))))
}

/// A node label's HTML (`labelHelper` sanitizes and decodes it before `createText`).
pub fn node_html(label: &str) -> String {
    create_text(&purify(&decode_entities(label)))
}

/// An edge label's HTML.
pub fn edge_html(label: &str) -> String {
    create_text(label)
}

/// Whether jsdom takes `<n>px` as a `width`: a finite length, at least 0, written without an
/// exponent (`1e+21px` does not read).
fn valid_width(n: f64) -> bool {
    (0.0..1e21).contains(&n)
}

/// The label of `html` in a `<div>` of `createText` width `width`, measured as the generator
/// does.
pub fn layout(html: &str, width: f64, family: &str, measurer: &dyn Measurer) -> LabelBox {
    let font = Font {
        family: family.to_owned(),
        size: FONT_SIZE,
        weight: 400,
    };
    let measure = |t: &str, s: Style| measurer.width(t, &font, s);
    let lines: Vec<Vec<Run>> = html::lines(html)
        .into_iter()
        .map(|l| {
            l.into_iter()
                .map(|r| Run {
                    width: measure(&r.text, r.style),
                    text: r.text,
                    style: r.style,
                })
                .collect()
        })
        .collect();
    let line_width = |l: &[Run]| l.iter().map(|r| r.width).sum::<f64>();
    let natural = lines
        .iter()
        .map(|l| line_width(l))
        .fold(0.0, naiad_core::jsnum::max);
    // `max-width` (unset for an infinite width): `Math.min(natural, max)`.
    let capped = if width.is_finite() {
        naiad_core::jsnum::min(natural, width)
    } else {
        natural
    };
    let m = measurer.metrics(&font);
    let baseline = (LINE_HEIGHT - m.ascent - m.descent) / 2.0 + m.ascent;
    let boxed = |lines: Vec<Vec<Run>>, width: f64| {
        let widths: Vec<f64> = lines.iter().map(|l| line_width(l)).collect();
        LabelBox {
            height: lines.len() as f64 * LINE_HEIGHT,
            indents: vec![0.0; lines.len()],
            widths,
            lines,
            width,
            line_height: LINE_HEIGHT,
            baseline,
            left: false,
        }
    };
    if capped == width && valid_width(width) {
        return boxed(wrap(lines, width, &measure), width);
    }
    boxed(lines, capped)
}

/// Greedy wrapping at spaces: words that do not fit alone overflow.
fn wrap(lines: Vec<Vec<Run>>, width: f64, measure: &dyn Fn(&str, Style) -> f64) -> Vec<Vec<Run>> {
    let space = measure(" ", Style::NONE);
    let mut out = Vec::new();
    for runs in lines {
        // Words with their runs (a word can span runs of different styles).
        let mut words: Vec<Vec<Run>> = vec![Vec::new()];
        for r in runs {
            for (i, p) in r.text.split(' ').enumerate() {
                if i > 0 {
                    words.push(Vec::new());
                }
                if !p.is_empty() {
                    words.last_mut().expect("one word").push(Run {
                        text: p.to_owned(),
                        style: r.style,
                        width: measure(p, r.style),
                    });
                }
            }
        }
        let mut line: Vec<Run> = Vec::new();
        let mut w = 0.0;
        for word in words {
            let ww: f64 = word.iter().map(|r| r.width).sum();
            if !line.is_empty() && w + space + ww > width {
                out.push(std::mem::take(&mut line));
                w = 0.0;
            }
            if !line.is_empty() {
                w += space;
                line.push(Run {
                    text: " ".to_owned(),
                    style: Style::NONE,
                    width: space,
                });
            }
            w += ww;
            line.extend(word);
        }
        out.push(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_label_html() {
        assert_eq!(node_html("a"), "<p>a</p>");
        assert_eq!(node_html(""), "");
        assert_eq!(node_html("a\\nb"), "<p>a<br>b</p>");
        assert_eq!(
            edge_html("x fa:fa-car y"),
            "<p>x <i class=\"fa fa-car\"></i> y</p>"
        );
        assert_eq!(node_html("a & b"), "<p>a &amp; b</p>");
    }

    #[test]
    fn caps_and_wraps() {
        let m = naiad_core::text::TableMeasurer;
        let fam = "\"Recursive Variable\", arial, sans-serif";
        let l = layout("<p>hello world</p>", f64::INFINITY, fam, &m);
        assert_eq!(l.lines.len(), 1);
        assert_eq!(l.height, 24.0);
        let wide = l.width;
        let l = layout("<p>hello world</p>", wide / 2.0, fam, &m);
        assert_eq!(l.width, wide / 2.0);
        assert_eq!(l.lines.len(), 2);
        let l = layout("<p>hello world</p>", -1.0, fam, &m);
        assert_eq!(l.width, -1.0);
        assert_eq!(l.lines.len(), 1);
    }
}
