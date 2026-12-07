// Ported from @mermaid-js/diagram-packet 13.0.0-beta.5, `src/ascii.ts`, `src/ascii/draw.ts`
// and `src/ascii/warnings.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws a packet diagram on the text grid: each row a run of boxes sharing borders, two
//! columns a bit (32 bits give 65 columns), the rows one table when there are no bit numbers
//! and apart when a line of them sits above each row; the title centred below. Junctions come
//! from the canvas merging what is drawn.

use naiad_core::ascii::{
    AsciiOptions, BoxOptions, Canvas, CellMeasurer, CellRect, Charset, MAX_CELLS, cell_width,
    draw_box, draw_text, graphemes,
};
use naiad_core::preprocess::js_trim;
use naiad_core::text::{Font, LabelBox, LabelOptions, LabelSource, Style, layout_label_with};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use crate::config::PacketOptions;
use crate::label_source::{field_source, title_source};
use crate::model::{PacketModel, Piece};

/// Columns a bit takes; a piece of `n` bits is `COLUMNS * n + 1` wide, borders included.
const COLUMNS: f64 = 2.0;

/// The drawing would have more cells than naiad draws (a naiad-only limit).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooLarge;

/// A label's lines as plain text (core label layout: entities decoded, `<br>` broken).
fn plain_lines(label: &LabelBox) -> Vec<String> {
    label
        .lines
        .iter()
        .map(|line| line.iter().map(|r| r.text.as_str()).collect())
        .collect()
}

fn emphasised(label: &LabelBox) -> bool {
    label.lines.iter().any(|line| {
        line.iter()
            .any(|r| r.style.has(Style::BOLD) || r.style.has(Style::ITALIC))
    })
}

/// `text` cut to `width` cells, ending in `mark` when it was cut.
fn cut(text: &str, width: f64, mark: &str) -> String {
    if cell_width(text) as f64 <= width {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for g in graphemes(text) {
        if (used + g.width) as f64 > width - 1.0 {
            break;
        }
        out.push_str(g.text);
        used += g.width;
    }
    out + mark
}

/// A bit number to draw: its first column and digits.
struct Number {
    x: f64,
    text: String,
}

/// The bit numbers of one piece, where the SVG puts them: a one-bit piece's number centred
/// over its cell, a wider piece's leading bit from its first cell and trailing bit up to its
/// last.
fn bit_numbers(p: &Piece, x: f64, descending: bool) -> Vec<Number> {
    let bits = p.end - p.start + 1.0;
    let (leading, trailing) = if descending {
        (p.end, p.start)
    } else {
        (p.start, p.end)
    };
    let first = x + 1.0;
    let last = x + COLUMNS * bits - 1.0;
    let n = naiad_core::jsnum::to_string;
    if bits == 1.0 {
        let t = n(leading);
        let len = t.encode_utf16().count() as f64;
        return vec![Number {
            x: naiad_core::jsnum::max(0.0, first - ((len - 1.0) / 2.0).floor()),
            text: t,
        }];
    }
    let t = n(trailing);
    let len = t.encode_utf16().count() as f64;
    vec![
        Number {
            x: first,
            text: n(leading),
        },
        Number {
            x: last - len + 1.0,
            text: t,
        },
    ]
}

/// Draws `model` as text and returns it with the warnings for what text output drops.
///
/// # Errors
///
/// [`TooLarge`] when the drawing would have more than [`MAX_CELLS`] cells (a naiad-only
/// limit, as for flowcharts).
pub fn ascii(
    model: &PacketModel,
    options: &PacketOptions,
    ascii: &AsciiOptions,
    theme: &Theme,
) -> Result<(String, Vec<Diagnostic>), TooLarge> {
    let glyphs = ascii.glyphs();
    let show_bits = options.show_bits;
    let descending = options.descending;
    let bits_per_row = model.bits_per_row;
    // Core's glyph sets have no ellipsis; `~` keeps the `ascii` charset pure ASCII.
    let mark = if glyphs.name == Charset::Unicode {
        "…"
    } else {
        "~"
    };
    let font = Font {
        family: String::new(),
        size: 1.0,
        weight: 400,
    };
    let measure = |source: LabelSource| {
        layout_label_with(
            &source.text,
            &font,
            f64::INFINITY,
            &CellMeasurer,
            LabelOptions {
                inline: Some(theme.inline()),
                markup: source.markup,
                ..LabelOptions::default()
            },
        )
    };
    let labels: Vec<LabelBox> = model
        .fields
        .iter()
        .map(|f| measure(field_source(f, theme)))
        .collect();
    let title = model
        .title
        .as_deref()
        .map(|t| measure(title_source(t, theme)));
    let emphasis = labels.iter().any(emphasised) || title.as_ref().is_some_and(emphasised);
    // A label is one line in text: its lines join with a space.
    let label_text: Vec<String> = labels
        .iter()
        .map(|l| js_trim(&plain_lines(l).join(" ")).to_owned())
        .collect();
    let label_pad = if ascii.roomy { 1.0 } else { 0.0 };
    let box_height = 3.0 + 2.0 * label_pad;
    // Without bit numbers the rows share their borders (one table); with them, a number line
    // sits above each row's boxes.
    let row_stride = if show_bits {
        box_height + 1.0
    } else {
        box_height - 1.0
    };
    let first_box_line = if show_bits { 1.0 } else { 0.0 };
    // Where each piece goes, checked against the cell limit before anything is drawn.
    let mut right = 0f64;
    let placed: Vec<Vec<(&Piece, f64, f64)>> = model
        .rows
        .iter()
        .map(|pieces| {
            pieces
                .iter()
                .map(|p| {
                    let bits = p.end - p.start + 1.0;
                    let first = p.start % bits_per_row;
                    let column = if descending {
                        bits_per_row - first - bits
                    } else {
                        first
                    };
                    let x = column * COLUMNS;
                    let width = COLUMNS * bits + 1.0;
                    // A label is cut to the box, or is one mark when the box is narrower.
                    right = right.max(x + width.max(2.0) + 1.0);
                    (p, x, width)
                })
                .collect()
        })
        .collect();
    let bottom = model.rows.len() as f64 * row_stride + first_box_line + box_height;
    let cells = (right + 64.0) * bottom;
    if cells.is_nan() || cells > MAX_CELLS {
        return Err(TooLarge);
    }
    let mut canvas = Canvas::new();
    for (r, pieces) in placed.iter().enumerate() {
        let y = r as f64 * row_stride + first_box_line;
        let mut numbers = Vec::new();
        for &(p, x, width) in pieces {
            draw_box(
                &mut canvas,
                glyphs,
                CellRect {
                    x: x as i64,
                    y: y as i64,
                    width: width as i64,
                    height: box_height as i64,
                },
                &BoxOptions::default(),
            );
            let inner = width - 2.0;
            let label = cut(&label_text[p.field], inner, mark);
            if !label.is_empty() {
                let left = x + 1.0 + ((inner - cell_width(&label) as f64) / 2.0).floor();
                draw_text(
                    &mut canvas,
                    left as i64,
                    (y + 1.0 + label_pad) as i64,
                    &label,
                );
            }
            if show_bits {
                numbers.extend(bit_numbers(p, x, descending));
            }
        }
        // Left to right, a number that would touch or overlap the one drawn before it is left
        // out, so two never read as one: the next may start only after a blank column.
        numbers.sort_by(|a, b| naiad_core::jsnum::cmp(a.x - b.x));
        let mut next_free = 0.0;
        for n in &numbers {
            if n.x < next_free {
                continue;
            }
            draw_text(&mut canvas, n.x as i64, (y - 1.0) as i64, &n.text);
            next_free = n.x + n.text.encode_utf16().count() as f64 + 1.0;
        }
    }
    let text = finish(&canvas, title.as_ref(), ascii.max_width);
    let mut warnings = Vec::new();
    let accessibility = model.has_acc
        || !js_trim(&model.acc_title).is_empty()
        || !js_trim(&model.acc_descr).is_empty();
    for (found, what) in [
        (emphasis, "bold and italic text"),
        (accessibility, "accTitle and accDescr"),
    ] {
        if found {
            warnings.push(Diagnostic::warning(
                "ASCII_DROPPED",
                format!("Text output has no {what}; dropped."),
                Range::default(),
            ));
        }
    }
    Ok((text, warnings))
}

/// Greedy word wrap to `width` cells; a word longer than that keeps a line of its own.
fn wrap(text: &str, width: f64) -> Vec<String> {
    if cell_width(text) as f64 <= width {
        return vec![text.to_owned()];
    }
    let mut out = Vec::new();
    let mut line = String::new();
    for word in text.split(naiad_core::preprocess::is_space) {
        // `split(/\s+/)`: a run of blanks is one separator.
        if word.is_empty() {
            continue;
        }
        let next = if line.is_empty() {
            word.to_owned()
        } else {
            format!("{line} {word}")
        };
        if !line.is_empty() && cell_width(&next) as f64 > width {
            out.push(std::mem::replace(&mut line, word.to_owned()));
        } else {
            line = next;
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

/// The rows' text with the title's lines centred under them.
fn finish(canvas: &Canvas, title: Option<&LabelBox>, max_width: Option<u32>) -> String {
    let body = canvas.to_string();
    let lines: Vec<&str> = if body.is_empty() {
        Vec::new()
    } else {
        body.split('\n').collect()
    };
    let Some(title) = title else {
        return lines.join("\n");
    };
    let width = lines.iter().map(|l| cell_width(l)).max().unwrap_or(0) as f64;
    let wrapped: Vec<String> = plain_lines(title)
        .iter()
        .flat_map(|line| {
            let t = js_trim(line);
            match max_width {
                None => vec![t.to_owned()],
                Some(m) => wrap(t, width.max(f64::from(m))),
            }
        })
        .collect();
    let mut out = Canvas::new();
    for (i, line) in wrapped.iter().enumerate() {
        let x = ((width - cell_width(line) as f64) / 2.0).floor().max(0.0);
        draw_text(&mut out, x as i64, i as i64, line);
    }
    let tail = out.to_string();
    let mut all: Vec<&str> = lines;
    all.extend(tail.split('\n'));
    all.join("\n")
}
