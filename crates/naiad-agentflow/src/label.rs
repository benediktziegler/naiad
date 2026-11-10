// Ported from mermaid 12.3.0, the HTML label path flowchart nodes take (as in `naiad-usecase`):
// `src/rendering-util/rendering-elements/shapes/util.ts` (`labelHelper`, `insertLabel`,
// `withMinWidth`), `src/rendering-util/createText.ts` (`createText`, `addHtmlSpan`) and
// `src/rendering-util/handle-markdown-text.ts` (`markdownToHTML`, `nonMarkdownToHTML`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Labels: the HTML v12 puts in a label's `<span>`, and the box the fixture generator's measurer
//! gives its `<div>` (`tools/geometry/agentflow.mjs`): lines 1.5 times the font size high, a
//! `max-width` that caps the width, a fixed `width` (v12's `break-spaces` mode, set when the
//! text reaches the `max-width`) that wraps greedily at spaces, and a fixed `width` for text
//! narrower than the label's smallest width.

use naiad_core::text::{Font, LabelBox, Measurer, Run, Style};
use naiad_core::v12::{decode_entities, html as v12html};
use naiad_marked::{Marked, html};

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

/// A paragraph of `text` with its line breaks, as `markdownToHTML` writes plain text (for
/// labels marked cannot read within naiad's limits).
fn plain_paragraph(text: &str) -> String {
    let mut out = String::from("<p>");
    let mut rest = text.trim_matches('\n');
    while let Some(i) = rest.find('\n') {
        out.push_str(&rest[..i]);
        out.push_str("<br/>");
        rest = rest[i + 1..].trim_start_matches(' ');
    }
    out.push_str(rest);
    out.push_str("</p>");
    out
}

/// `createText`'s HTML for `text` (with HTML labels): what the label's `<span>` holds.
pub fn create_text(text: &str, markdown: bool, marked: &mut Marked) -> String {
    let markup = if markdown {
        marked
            .to_html(text, true)
            .unwrap_or_else(|| plain_paragraph(text))
    } else {
        non_markdown(text)
    };
    html::purify(&html::replace_icons(&decode_entities(&markup)))
}

/// `labelHelper`'s and `insertLabel`'s HTML: `createText(sanitizeText(decodeEntities(label)))`.
pub fn helper_text(label: &str, markdown: bool, marked: &mut Marked) -> String {
    create_text(&html::purify(&decode_entities(label)), markdown, marked)
}

/// Whether jsdom takes `<n>px` as a `width`: a finite length, at least 0, written without an
/// exponent (`1e+21px` does not read).
fn valid_width(n: f64) -> bool {
    (0.0..1e21).contains(&n)
}

/// The label of `html` at `size` in a `<div>` of `createText` width `width` and smallest width
/// `min_width` (0 for none), measured as the generator does; `withMinWidth` widens the box to
/// `min_width`.
pub fn layout(
    html: &str,
    size: f64,
    width: f64,
    min_width: f64,
    family: &str,
    measurer: &dyn Measurer,
) -> LabelBox {
    let font = Font {
        family: family.to_owned(),
        size,
        weight: 400,
    };
    let line_height = 1.5 * size;
    let measure = |t: &str, s: Style| measurer.width(t, &font, s);
    let lines: Vec<Vec<Run>> = v12html::lines(html)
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
    let capped = if width.is_finite() {
        naiad_core::jsnum::min(natural, width)
    } else {
        natural
    };
    let m = measurer.metrics(&font);
    let baseline = (line_height - m.ascent - m.descent) / 2.0 + m.ascent;
    let boxed = |lines: Vec<Vec<Run>>, width: f64| {
        let widths: Vec<f64> = lines.iter().map(|l| line_width(l)).collect();
        LabelBox {
            height: lines.len() as f64 * line_height,
            indents: vec![0.0; lines.len()],
            widths,
            lines,
            width,
            line_height,
            baseline,
            left: false,
        }
    };
    let mut label = if capped == width && valid_width(width) {
        boxed(wrap(lines, width, &measure), width)
    } else if capped < min_width && valid_width(min_width) {
        boxed(wrap(lines, min_width, &measure), min_width)
    } else {
        boxed(lines, capped)
    };
    // `withMinWidth`.
    if label.width < min_width {
        label.width = min_width;
    }
    label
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
                if !p.is_empty()
                    && let Some(word) = words.last_mut()
                {
                    word.push(Run {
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
        let mut m = Marked::default();
        assert_eq!(helper_text("a", false, &mut m), "<p>a</p>");
        assert_eq!(helper_text("", false, &mut m), "");
        assert_eq!(helper_text("a\\nb", false, &mut m), "<p>a<br>b</p>");
        assert_eq!(
            helper_text("**a** b", true, &mut m),
            "<p><strong>a</strong> b</p>"
        );
    }

    #[test]
    fn widens_to_the_smallest_width() {
        let m = naiad_core::text::TableMeasurer;
        let fam = "\"Recursive Variable\", arial, sans-serif";
        let l = layout("<p>Pay</p>", 12.0, 120.0, 120.0, fam, &m);
        assert_eq!((l.width, l.height), (120.0, 18.0));
        let l = layout("<p>Pay</p>", 12.0, 120.0, 0.0, fam, &m);
        assert!(l.width < 120.0);
    }
}
