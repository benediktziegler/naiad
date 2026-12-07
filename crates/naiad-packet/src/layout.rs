// Ported from @mermaid-js/diagram-packet 13.0.0-beta.5, `src/layout/layout.ts` and
// `src/layout/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Lays out a packet diagram in px, on v12's canvas.

use naiad_core::jsnum;
use naiad_core::text::{
    Font, LabelBox, LabelOptions, LabelSource, Measurer, Style, layout_label_with,
    truncate_line_with_ellipsis,
};
use naiad_core::theme::Theme;

use crate::config::PacketOptions;
use crate::label_source::{field_source, title_source};
use crate::model::{PacketModel, Piece};

/// The gap left of the first bit and right of the last.
pub const MARGIN: f64 = 1.0;
/// The extra gap between rows when bit numbers are drawn.
pub const BITS_PADDING: f64 = 10.0;
/// The gap between a bit number's baseline and its row.
pub const BIT_NUMBER_GAP: f64 = 2.0;
/// The least room between two bit numbers drawn in a row; one closer is left out (D747).
pub const BIT_NUMBER_SPACE: f64 = 2.0;
/// The CSS weight packet text is measured and drawn at: v12 sets none, so normal.
pub const NORMAL_WEIGHT: u16 = 400;
/// A label wider than its piece shrinks, its size scaled by the overflow, at most this many
/// measurements after the first; the last one is at the floor (the bit-number size).
pub const FIT_STEPS: usize = 4;

/// A box in px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

impl Rect {
    fn centre(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
}

/// A laid-out label and where it sits.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// Its box.
    pub rect: Rect,
    /// Its lines.
    pub text: LabelBox,
    /// The font it is drawn in (a shrunk label's is smaller).
    pub font: Font,
    /// A truncated label's text before truncation, for its block's `<title>` (D810).
    pub full_text: Option<String>,
}

impl Placed {
    /// The centre of its box.
    pub fn centre(&self) -> (f64, f64) {
        self.rect.centre()
    }
}

/// How a bit number is anchored at its x.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// Its start.
    Start,
    /// Its middle.
    Middle,
    /// Its end.
    End,
}

impl Anchor {
    /// The SVG `text-anchor` value.
    pub fn name(self) -> &'static str {
        match self {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
            Anchor::End => "end",
        }
    }

    /// How much of a text's width lies left of its anchor.
    fn share(self) -> f64 {
        match self {
            Anchor::Start => 0.0,
            Anchor::Middle => 0.5,
            Anchor::End => 1.0,
        }
    }
}

/// A bit number over a piece.
#[derive(Debug, Clone, PartialEq)]
pub struct BitNumber {
    /// Its digits.
    pub text: String,
    /// Whether it is the piece's leading (`start`) or trailing (`end`) bit.
    pub start: bool,
    /// Its anchor point.
    pub x: f64,
    /// Its baseline.
    pub y: f64,
    /// How it is anchored.
    pub anchor: Anchor,
    /// The box it fills.
    pub rect: Rect,
}

/// One piece, laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct PieceLayout {
    /// The field's index.
    pub field: usize,
    /// Whether it is the field's first piece.
    pub first: bool,
    /// Its block.
    pub rect: Rect,
    /// Its label.
    pub label: Placed,
    /// Its bit numbers.
    pub bit_numbers: Vec<BitNumber>,
}

/// One row, laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct RowLayout {
    /// Its top.
    pub y: f64,
    /// Its height: the row height, or its tallest label's (D740).
    pub height: f64,
    /// Its pieces.
    pub pieces: Vec<PieceLayout>,
}

/// The fonts packet text is drawn in.
#[derive(Debug, Clone, PartialEq)]
pub struct Fonts {
    /// Field labels before any shrinking.
    pub label: Font,
    /// Bit numbers.
    pub byte: Font,
    /// The title.
    pub title: Font,
}

/// A laid-out packet diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct PacketLayout {
    /// v12's canvas width.
    pub width: f64,
    /// v12's canvas height.
    pub height: f64,
    /// The rows.
    pub rows: Vec<RowLayout>,
    /// The title, under the rows.
    pub title: Option<Placed>,
    /// The blocks' stroke width.
    pub stroke_width: f64,
    /// The fonts.
    pub fonts: Fonts,
    /// The union of everything drawn.
    pub bounds: Rect,
}

impl PacketLayout {
    /// The first number the SVG would write that is a NaN or an infinity (huge sizes in the
    /// config overflow), on which upstream throws.
    pub fn first_non_finite(&self) -> Option<f64> {
        let rect = |r: &Rect| [r.x, r.y, r.width, r.height];
        let placed = |p: &Placed| {
            let (x, y) = p.centre();
            [x, y, p.font.size]
        };
        let b = &self.bounds;
        rect(b)
            .into_iter()
            .chain([self.fonts.byte.size, self.stroke_width])
            .chain(self.rows.iter().flat_map(|row| {
                row.pieces.iter().flat_map(move |p| {
                    rect(&p.rect)
                        .into_iter()
                        .chain(placed(&p.label))
                        .chain(p.bit_numbers.iter().flat_map(|n| [n.x, n.y]))
                })
            }))
            .chain(self.title.iter().flat_map(placed))
            .find(|v| !v.is_finite())
    }
}

/// The union of what is drawn.
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Bounds {
    fn add(&mut self, r: &Rect) {
        self.x0 = jsnum::min(self.x0, r.x);
        self.y0 = jsnum::min(self.y0, r.y);
        self.x1 = jsnum::max(self.x1, r.x + r.width);
        self.y1 = jsnum::max(self.y1, r.y + r.height);
    }

    fn rect(&self) -> Rect {
        Rect {
            x: self.x0,
            y: self.y0,
            width: self.x1 - self.x0,
            height: self.y1 - self.y0,
        }
    }
}

/// Lays out `model` with `options` (its `bitsPerRow` is the model's).
pub fn layout_packet(
    model: &PacketModel,
    options: &PacketOptions,
    theme: &Theme,
    measurer: &dyn Measurer,
) -> PacketLayout {
    let row_height = options.row_height;
    let bit_width = options.bit_width;
    let bits_per_row = model.bits_per_row;
    let padding_x = options.padding_x;
    let show_bits = options.show_bits;
    let descending = options.descending;
    let p_y = options.padding_y + if show_bits { BITS_PADDING } else { 0.0 };
    let pitch = row_height + p_y;
    let family = theme.value("fontFamily");
    let font = |size: f64| Font {
        family: family.clone(),
        size,
        weight: NORMAL_WEIGHT,
    };
    let fonts = Fonts {
        label: font(theme.number("packetLabelFontSize")),
        byte: font(theme.number("packetByteFontSize")),
        title: font(theme.number("packetTitleFontSize")),
    };
    let stroke_width = theme.number("packetBlockStrokeWidth");
    let measure = |source: &LabelSource, f: &Font| {
        layout_label_with(
            &source.text,
            f,
            f64::INFINITY,
            measurer,
            LabelOptions {
                inline: Some(theme.inline()),
                markup: source.markup,
                ..LabelOptions::default()
            },
        )
    };
    // Each label is read once: a field split over rows is measured once per piece.
    let sources: Vec<LabelSource> = model
        .fields
        .iter()
        .map(|f| field_source(f, theme))
        .collect();
    let m = measurer.metrics(&fonts.byte);
    let (ascent, descent) = (m.ascent, m.descent);
    let floor = jsnum::min(fonts.label.size, fonts.byte.size);
    // A label in a piece `width` wide, shrunk to fit it down to the bit-number size (D343), then
    // truncated with an ellipsis if it still exceeds `width` (D810). The height never shrinks
    // it: a taller label grows its row instead (D740, #1267).
    let fitted = |source: &LabelSource, width: f64| -> Fit {
        let mut f = fonts.label.clone();
        let mut t = measure(source, &f);
        let mut i = 1;
        // A measurer need not scale with the size, so the last step is the floor itself; any
        // line that still exceeds `width` is truncated with an ellipsis.
        while t.width > width && f.size > floor {
            let scaled = f.size * (jsnum::max(width, 0.0) / t.width);
            f = font(if i < FIT_STEPS {
                jsnum::max(floor, scaled)
            } else {
                floor
            });
            t = measure(source, &f);
            i += 1;
        }
        if t.width <= width {
            return Fit {
                text: t,
                font: f,
                full_text: None,
            };
        }
        let full = plain_text(&t);
        Fit {
            text: truncate_label(t, width, &f, measurer),
            font: f,
            full_text: Some(full),
        }
    };
    // Each field's fitted labels by piece width: a field split over rows has at most three.
    let mut fits: Vec<Vec<(f64, Fit)>> = vec![Vec::new(); model.fields.len()];
    let mut fit_of = |field: usize, width: f64| -> Fit {
        let cache = &mut fits[field];
        if let Some((_, fit)) = cache.iter().find(|(w, _)| w.to_bits() == width.to_bits()) {
            return fit.clone();
        }
        let fit = fitted(&sources[field], width);
        cache.push((width, fit.clone()));
        fit
    };
    let mut first_piece = vec![false; model.fields.len()];
    let bit_number = |bit: f64, start: bool, x: f64, y: f64, anchor: Anchor| {
        let text = jsnum::to_string(bit);
        let w = measurer.width(&text, &fonts.byte, Style::NONE);
        let left = x - w * anchor.share();
        BitNumber {
            text,
            start,
            x,
            y,
            anchor,
            rect: Rect {
                x: left,
                y: y - ascent,
                width: w,
                height: ascent + descent,
            },
        }
    };
    let width_of = |p: &Piece| jsnum::max(0.0, (p.end - p.start + 1.0) * bit_width - padding_x);
    let mut piece = |p: &Piece, row_y: f64, h: f64, fit: Fit| -> PieceLayout {
        let bits = p.end - p.start + 1.0;
        let first = p.start % bits_per_row;
        let column = if descending {
            bits_per_row - first - bits
        } else {
            first
        };
        let x = column * bit_width + MARGIN;
        let width = width_of(p);
        let rect = Rect {
            x,
            y: row_y,
            width,
            height: h,
        };
        let (cx, cy) = rect.centre();
        let label = Placed {
            rect: Rect {
                x: cx - fit.text.width / 2.0,
                y: cy - fit.text.height / 2.0,
                width: fit.text.width,
                height: fit.text.height,
            },
            text: fit.text,
            font: fit.font,
            full_text: fit.full_text,
        };
        let mut bit_numbers = Vec::new();
        if show_bits {
            let y = row_y - BIT_NUMBER_GAP;
            let (leading, trailing) = if descending {
                (p.end, p.start)
            } else {
                (p.start, p.end)
            };
            if bits == 1.0 {
                bit_numbers.push(bit_number(leading, true, cx, y, Anchor::Middle));
            } else {
                bit_numbers.push(bit_number(leading, true, x, y, Anchor::Start));
                bit_numbers.push(bit_number(trailing, false, x + width, y, Anchor::End));
            }
        }
        let is_first = !first_piece[p.field];
        first_piece[p.field] = true;
        PieceLayout {
            field: p.field,
            first: is_first,
            rect,
            label,
            bit_numbers,
        }
    };
    // v12's fixed pitch, plus what the rows above grew by: a row is as tall as its tallest
    // label (D740), so with one-line labels every position is v12's.
    let mut grown = 0.0;
    let rows: Vec<RowLayout> = model
        .rows
        .iter()
        .enumerate()
        .map(|(r, pieces)| {
            let y = r as f64 * pitch + p_y + grown;
            let labels: Vec<Fit> = pieces
                .iter()
                .map(|p| fit_of(p.field, width_of(p)))
                .collect();
            let height = labels
                .iter()
                .fold(row_height, |h, l| jsnum::max(h, l.text.height));
            grown += height - row_height;
            let mut placed: Vec<PieceLayout> = pieces
                .iter()
                .zip(labels)
                .map(|(p, l)| piece(p, y, height, l))
                .collect();
            drop_crowded_numbers(&mut placed);
            RowLayout {
                y,
                height,
                pieces: placed,
            }
        })
        .collect();
    let width = bit_width * bits_per_row + 2.0 * MARGIN;
    let height = pitch * (rows.len() as f64 + 1.0)
        - if model.title.is_some() {
            0.0
        } else {
            row_height
        }
        + grown;
    // The title's first line is centred where v12 centred its one line; more lines grow down.
    // A title taller than the row pitch moves down to sit on the last row instead of over it.
    let title = model.title.as_deref().map(|t| {
        let text = measure(&title_source(t, theme), &fonts.title);
        let bottom = rows.last().map_or(f64::NEG_INFINITY, |r| r.y + r.height);
        let y = jsnum::max(height - pitch / 2.0 - text.line_height / 2.0, bottom);
        Placed {
            rect: Rect {
                x: width / 2.0 - text.width / 2.0,
                y,
                width: text.width,
                height: text.height,
            },
            text,
            font: fonts.title.clone(),
            full_text: None,
        }
    });
    let mut b = Bounds {
        x0: f64::INFINITY,
        y0: f64::INFINITY,
        x1: f64::NEG_INFINITY,
        y1: f64::NEG_INFINITY,
    };
    b.add(&Rect {
        x: 0.0,
        y: 0.0,
        width,
        height,
    });
    let half = stroke_width / 2.0;
    for row in &rows {
        for p in &row.pieces {
            let r = p.rect;
            b.add(&Rect {
                x: r.x - half,
                y: r.y - half,
                width: r.width + stroke_width,
                height: r.height + stroke_width,
            });
            b.add(&p.label.rect);
            for n in &p.bit_numbers {
                b.add(&n.rect);
            }
        }
    }
    if let Some(t) = &title {
        b.add(&t.rect);
    }
    PacketLayout {
        width,
        height,
        rows,
        title,
        stroke_width,
        fonts,
        bounds: b.rect(),
    }
}

/// A label fitted into its piece.
#[derive(Debug, Clone)]
struct Fit {
    text: LabelBox,
    font: Font,
    full_text: Option<String>,
}

/// Of two bit numbers that meet, `left` before `right` on screen, whether `left` is the one
/// not drawn. D747 (#1268): an end number, the left one of two. D861 (#1422), for two start
/// numbers: a one-bit field's centred number before a wider field's start number, else the
/// right one.
fn left_loses(left: &BitNumber, right: &BitNumber) -> bool {
    if !left.start {
        return true;
    }
    if !right.start {
        return false;
    }
    let one_bit = |n: &BitNumber| n.anchor == Anchor::Middle;
    one_bit(left) && !one_bit(right)
}

/// The bit numbers of a row, swept left to right, with every one that comes within
/// [`BIT_NUMBER_SPACE`] of another drawn number left out by [`left_loses`] (D747, D861). No
/// two numbers drawn meet; a run of one-bit fields keeps every other number.
fn drop_crowded_numbers(pieces: &mut [PieceLayout]) {
    let mut all: Vec<(usize, usize)> = pieces
        .iter()
        .enumerate()
        .flat_map(|(i, p)| (0..p.bit_numbers.len()).map(move |k| (i, k)))
        .collect();
    let at = |&(i, k): &(usize, usize)| &pieces[i].bit_numbers[k];
    jsnum::sort_by(&mut all, |a, b| jsnum::cmp(at(a).rect.x - at(b).rect.x));
    let mut dropped = vec![false; all.len()];
    for i in 0..all.len() {
        let a = at(&all[i]);
        let reach = a.rect.x + a.rect.width + BIT_NUMBER_SPACE;
        let mut j = i + 1;
        while j < all.len() && at(&all[j]).rect.x < reach {
            if dropped[i] {
                break;
            }
            if !dropped[j] {
                if left_loses(a, at(&all[j])) {
                    dropped[i] = true;
                } else {
                    dropped[j] = true;
                }
            }
            j += 1;
        }
    }
    if !dropped.contains(&true) {
        return;
    }
    let mut gone: Vec<Vec<bool>> = pieces
        .iter()
        .map(|p| vec![false; p.bit_numbers.len()])
        .collect();
    for (n, &(i, k)) in all.iter().enumerate() {
        gone[i][k] = dropped[n];
    }
    for (p, gone) in pieces.iter_mut().zip(gone) {
        let mut g = gone.into_iter();
        p.bit_numbers.retain(|_| !g.next().unwrap_or(false));
    }
}

/// The plain text of a laid-out label before truncation, for the block's `<title>` (D810).
fn plain_text(label: &LabelBox) -> String {
    label
        .lines
        .iter()
        .map(|line| line.iter().map(|r| r.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Truncates each line of `label` that exceeds `max_width` with a trailing ellipsis (D810,
/// matching D506). When not even an ellipsis fits, the line is dropped; if every line is
/// dropped, the label is empty and of zero size, so nothing overflows an ultra-narrow piece.
fn truncate_label(
    label: LabelBox,
    max_width: f64,
    font: &Font,
    measurer: &dyn Measurer,
) -> LabelBox {
    let mut lines = Vec::with_capacity(label.lines.len());
    let mut widths = Vec::with_capacity(label.lines.len());
    let mut indents = Vec::with_capacity(label.lines.len());
    for (i, line) in label.lines.iter().enumerate() {
        let indent = label.indents.get(i).copied().unwrap_or(0.0);
        let width = label.widths.get(i).copied().unwrap_or(f64::NAN);
        if width <= max_width {
            lines.push(line.clone());
            widths.push(width);
            indents.push(indent);
            continue;
        }
        let (runs, cut_width) =
            truncate_line_with_ellipsis(line, max_width - indent, font, measurer, true);
        if runs.is_empty() {
            widths.push(0.0);
            indents.push(0.0);
        } else {
            widths.push(indent + cut_width);
            indents.push(indent);
        }
        lines.push(runs);
    }
    if lines.iter().all(Vec::is_empty) {
        return LabelBox {
            lines: Vec::new(),
            indents: Vec::new(),
            widths: Vec::new(),
            width: 0.0,
            height: 0.0,
            left: false,
            baselines: None,
            ..label
        };
    }
    let width = widths.iter().fold(0.0, |m, &w| jsnum::max(m, w));
    LabelBox {
        lines,
        indents,
        widths,
        width,
        ..label
    }
}
