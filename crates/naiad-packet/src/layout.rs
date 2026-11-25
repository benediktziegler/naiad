// Ported from @mermaid-js/diagram-packet 13.0.0-alpha.1, `src/layout/layout.ts` and
// `src/layout/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Lays out a packet diagram in px, on v12's canvas.

use naiad_core::jsnum;
use naiad_core::text::{Font, LabelBox, LabelOptions, Measurer, Style, layout_label_with};
use naiad_core::theme::Theme;

use crate::config::PacketOptions;
use crate::model::{PacketModel, Piece};

/// The gap left of the first bit and right of the last.
pub const MARGIN: f64 = 1.0;
/// The extra gap between rows when bit numbers are drawn.
pub const BITS_PADDING: f64 = 10.0;
/// The gap between a bit number's baseline and its row.
pub const BIT_NUMBER_GAP: f64 = 2.0;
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
    let options = LabelOptions {
        inline: Some(theme.inline()),
        ..LabelOptions::default()
    };
    let measure =
        |text: &str, f: &Font| layout_label_with(text, f, f64::INFINITY, measurer, options);
    let m = measurer.metrics(&fonts.byte);
    let (ascent, descent) = (m.ascent, m.descent);
    let floor = jsnum::min(fonts.label.size, fonts.byte.size);
    // A label in a piece `width` wide, shrunk to fit down to the bit-number size.
    let fitted = |text: &str, width: f64| -> (LabelBox, Font) {
        let mut f = fonts.label.clone();
        let mut t = measure(text, &f);
        let mut i = 1;
        while t.width > width && f.size > floor {
            let scaled = (f.size * jsnum::max(width, 0.0)) / t.width;
            f = font(if i < FIT_STEPS {
                jsnum::max(floor, scaled)
            } else {
                floor
            });
            t = measure(text, &f);
            i += 1;
        }
        (t, f)
    };
    // Each field's fitted labels by piece width: a field split over rows has at most three.
    let mut fits: Vec<Vec<(f64, LabelBox, Font)>> = vec![Vec::new(); model.fields.len()];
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
    let mut piece = |p: &Piece, row_y: f64| -> PieceLayout {
        let f = &model.fields[p.field];
        let bits = p.end - p.start + 1.0;
        let first = p.start % bits_per_row;
        let column = if descending {
            bits_per_row - first - bits
        } else {
            first
        };
        let x = column * bit_width + MARGIN;
        let width = jsnum::max(0.0, bits * bit_width - padding_x);
        let rect = Rect {
            x,
            y: row_y,
            width,
            height: row_height,
        };
        let cache = &mut fits[p.field];
        let (text, lf) = match cache.iter().find(|(w, ..)| w.to_bits() == width.to_bits()) {
            Some((_, t, f)) => (t.clone(), f.clone()),
            None => {
                let (t, f) = fitted(&f.label, width);
                cache.push((width, t.clone(), f.clone()));
                (t, f)
            }
        };
        let (cx, cy) = rect.centre();
        let label = Placed {
            rect: Rect {
                x: cx - text.width / 2.0,
                y: cy - text.height / 2.0,
                width: text.width,
                height: text.height,
            },
            text,
            font: lf,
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
    let rows: Vec<RowLayout> = model
        .rows
        .iter()
        .enumerate()
        .map(|(r, pieces)| {
            let y = r as f64 * pitch + p_y;
            RowLayout {
                y,
                pieces: pieces.iter().map(|p| piece(p, y)).collect(),
            }
        })
        .collect();
    let width = bit_width * bits_per_row + 2.0 * MARGIN;
    let height = pitch * (rows.len() as f64 + 1.0)
        - if model.title.is_some() {
            0.0
        } else {
            row_height
        };
    // The title's first line is centred where v12 centred its one line; more lines grow down.
    // A title taller than the row pitch moves down to sit on the last row instead of over it.
    let title = model.title.as_deref().map(|t| {
        let text = measure(t, &fonts.title);
        let bottom = rows.last().map_or(f64::NEG_INFINITY, |r| r.y + row_height);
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
