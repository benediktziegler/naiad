// Ported from @mermaid-js/core 13.0.0-alpha.1, `src/ascii/draw.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Upstream bases its cell-text drawing on mermaid-ascii (https://github.com/AlexanderGrooff/mermaid-ascii,
// commit 5a9df15), Copyright (c) 2023 Alexander Grooff, MIT License (see THIRD_PARTY_NOTICES).

//! Text and box frames on the [`Canvas`].

use super::canvas::Canvas;
use super::glyphs::{Glyphs, Stroke, glyph_for};
use super::measurer::graphemes;

/// Writes `text` from (x, y), one row per line. Wide graphemes take two cells; a zero-width
/// cluster joins the cell before it. Returns the column after the longest line.
pub fn draw_text(canvas: &mut Canvas, x: i64, y: i64, text: &str) -> i64 {
    let mut end = x;
    for (row, line) in split_lines(text).enumerate() {
        let y = y + row as i64;
        let mut col = x;
        let mut last: Option<(i64, String, usize)> = None;
        for g in graphemes(line) {
            if g.width == 0 {
                if let Some((lc, text, width)) = &mut last {
                    text.push_str(g.text);
                    canvas.set(*lc, y, text, *width);
                }
                continue;
            }
            canvas.set(col, y, g.text, g.width);
            last = Some((col, g.text.to_owned(), g.width));
            col += g.width as i64;
        }
        end = end.max(col);
    }
    end
}

/// `text.split(/\r?\n/)`.
pub fn split_lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l))
}

/// A rectangle of cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct CellRect {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

/// How a box frame is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BoxForm {
    /// Square corners.
    #[default]
    Square,
    /// Rounded corners.
    Rounded,
    /// Double vertical sides.
    DoubleSide,
    /// Heavy top and bottom.
    Caps,
}

/// Marks on the middle of each side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(missing_docs)]
pub struct Marks {
    pub top: Option<&'static str>,
    pub right: Option<&'static str>,
    pub bottom: Option<&'static str>,
    pub left: Option<&'static str>,
}

/// Box options: the form, side marks and a marker after the top left corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(missing_docs)]
pub struct BoxOptions {
    pub form: BoxForm,
    pub marks: Marks,
    pub marker: Option<&'static str>,
}

/// Draws a box frame. The border merges with glyphs already on the canvas, so a line drawn up
/// to it becomes a tee. Boxes smaller than 2 × 2 are not drawn.
pub fn draw_box(canvas: &mut Canvas, glyphs: &Glyphs, rect: CellRect, options: &BoxOptions) {
    let CellRect {
        x,
        y,
        width,
        height,
    } = rect;
    if width < 2 || height < 2 {
        return;
    }
    let right = x + width - 1;
    let bottom = y + height - 1;
    // Arm weights: 1 light, 3 double.
    let h: u8 = if options.form == BoxForm::Caps { 3 } else { 1 };
    let v: u8 = if options.form == BoxForm::DoubleSide {
        3
    } else {
        1
    };
    let h_glyph = glyph_for(h * 0x11, glyphs).unwrap_or(" ");
    let v_glyph = glyph_for(v * 0x44, glyphs).unwrap_or(" ");
    for i in x + 1..right {
        canvas.draw(i, y, h_glyph);
        canvas.draw(i, bottom, h_glyph);
    }
    for j in y + 1..bottom {
        canvas.draw(x, j, v_glyph);
        canvas.draw(right, j, v_glyph);
    }
    let round: Option<&Stroke> = (options.form == BoxForm::Rounded).then_some(&glyphs.rounded);
    let corner = |arms: u8, rounded: Option<&'static str>| {
        rounded.or_else(|| glyph_for(arms, glyphs)).unwrap_or(" ")
    };
    // Each corner has the side's arm vertically and the top or bottom's arm horizontally.
    canvas.draw(x, y, corner(h * 0x10 + v * 0x04, round.map(|r| r.tl)));
    canvas.draw(right, y, corner(h + v * 0x04, round.map(|r| r.tr)));
    canvas.draw(x, bottom, corner(v * 0x40 + h * 0x10, round.map(|r| r.bl)));
    canvas.draw(right, bottom, corner(v * 0x40 + h, round.map(|r| r.br)));
    let mid_x = x + (width - 1).div_euclid(2);
    let mid_y = y + (height - 1).div_euclid(2);
    let m = options.marks;
    if let Some(g) = m.top {
        canvas.set(mid_x, y, g, 1);
    }
    if let Some(g) = m.bottom {
        canvas.set(mid_x, bottom, g, 1);
    }
    if let Some(g) = m.left {
        canvas.set(x, mid_y, g, 1);
    }
    if let Some(g) = m.right {
        canvas.set(right, mid_y, g, 1);
    }
    if let Some(g) = options.marker
        && width > 2
    {
        canvas.set(x + 1, y, g, 1);
    }
}

/// The cells of a box from its centre and size: columns `x − w/2 + ½ … x + w/2 − ½`, the grid
/// layout's convention, which the repair router shares.
pub fn cell_rect(x: f64, y: f64, width: f64, height: f64) -> CellRect {
    let r = |v: f64| crate::jsnum::round(v) as i64;
    let left = r(x - width / 2.0 + 0.5);
    let top = r(y - height / 2.0 + 0.5);
    CellRect {
        x: left,
        y: top,
        width: r(x + width / 2.0 - 0.5) - left + 1,
        height: r(y + height / 2.0 - 0.5) - top + 1,
    }
}
