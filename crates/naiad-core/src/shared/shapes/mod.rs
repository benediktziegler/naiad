// Ported from @mermaid-js/shared 13.0.0-beta.5, `src/shapes/`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The node shapes flowchart, block, agentflow and C4 share: each one's size from its label,
//! its drawer, how far along the flow its straight middle runs, and how far its outline sits
//! inside the layout box (so edges meet the outline, not the box).

pub mod basic;
pub mod extended;
pub mod kit;
pub mod outline;

use crate::svg::{Attrs, SvgWriter};
pub use kit::{Frame, Pads, Size, Xy};

/// A shape's size from the label's width and height.
pub type SizeFn = fn(f64, f64, &Pads) -> Size;
/// A shape's span for a box `w` × `h`, along a sideways (`true`) or downward flow.
pub type SpanFn = fn(f64, f64, bool) -> f64;
/// How far the outline of a `w` × `h` box is inside it on `side` (0 top, 1 right, 2 bottom,
/// 3 left) at `t` along that side from its middle.
pub type InsetFn = fn(f64, f64, u8, f64, &Pads) -> f64;
/// A polygon's points for a `w` × `h` box, as flat coordinates.
pub type PointsFn = fn(f64, f64, &Pads) -> Vec<f64>;
/// The drawn outline of a `w` × `h` box as closed polygons of flat coordinates.
pub type OutlineFn = fn(f64, f64, &Pads) -> Vec<Vec<f64>>;
/// Draws the shape centred on the origin in a `w` × `h` box: `a` paints the outline, `line`
/// the inner lines.
pub type DrawFn = fn(&mut SvgWriter, f64, f64, &Attrs, &Attrs, &Pads);

/// One shape.
#[derive(Debug, Clone, Copy)]
pub struct Shape {
    /// Its size from the label.
    pub size: SizeFn,
    /// How far along the flow its straight middle runs.
    pub span: Option<SpanFn>,
    /// How far its outline is inside its box.
    pub inset: Option<InsetFn>,
    /// A polygon's points.
    pub points: Option<PointsFn>,
    /// Its drawn outline, where it is no polygon of `points`: how far an end anywhere along a
    /// side stops short of the box (D785).
    pub outline: Option<OutlineFn>,
    /// A symbol of a fixed size, never drawn larger than measured (D785).
    pub symbol: bool,
    /// Its drawer.
    pub draw: DrawFn,
    /// Drawn without a label.
    pub no_label: bool,
    /// Drawn without a fill.
    pub bare: bool,
    /// Its `line` paint is a colour, not the gradient.
    pub plain: bool,
}

fn no_draw(_: &mut SvgWriter, _: f64, _: f64, _: &Attrs, _: &Attrs, _: &Pads) {}

impl Shape {
    /// A shape sized by `size` and drawn by `draw`, with no span, inset or points.
    pub const fn new(size: SizeFn, draw: DrawFn) -> Shape {
        Shape {
            size,
            span: None,
            inset: None,
            points: None,
            outline: None,
            symbol: false,
            draw,
            no_label: false,
            bare: false,
            plain: false,
        }
    }

    /// A shape that draws nothing.
    pub const fn blank(size: SizeFn) -> Shape {
        Shape::new(size, no_draw)
    }

    /// Its inset, 0 without one.
    pub fn inset_at(&self, w: f64, h: f64, side: u8, t: f64, p: &Pads) -> f64 {
        self.inset.map_or(0.0, |f| f(w, h, side, t, p))
    }

    /// Its span, at least 0.
    pub fn span_of(&self, w: f64, h: f64, sideways: bool) -> f64 {
        crate::jsnum::max(0.0, self.span.map_or(0.0, |f| f(w, h, sideways)))
    }
}
