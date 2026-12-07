// Ported from @mermaid-js/shared 13.0.0-beta.5, `src/svg/document.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The front-matter title over a drawing, and the animation of an edge.

use crate::svg::{Attrs, SvgWriter, Value};
use crate::text::{Font, LabelBox, LabelOptions, Measurer, layout_label_with};
use crate::theme::Theme;

/// v12's `.edge-animation-*` dash pattern: it replaces the edge's own (`!important`).
pub const ANIMATED_DASH: &str = "9,5";

/// Animates the open edge group as v12's `.edge-animation-fast|slow` did, and says whether it
/// did: the dash pattern runs from offset 900 to 0, linearly and forever, in 20 s (`fast`, and a
/// bare `animate`) or 50 s (`slow`). An `<animate>` and no keyframes, which would need a
/// `<style>` (R-SEC-2, D606). The caller gives its line [`ANIMATED_DASH`] and round caps.
pub fn animate_edge(w: &mut SvgWriter, animate: bool, animation: Option<&str>) -> bool {
    if !animate && animation.is_none() {
        return false;
    }
    w.leaf(
        "animate",
        &Attrs::new()
            .with("attributeName", Value::from("stroke-dashoffset"))
            .with("from", Value::Num(900.0))
            .with("to", Value::Num(0.0))
            .with(
                "dur",
                Value::Num(if animation == Some("slow") {
                    50.0
                } else {
                    20.0
                }),
            )
            .with("repeatCount", Value::from("indefinite")),
    );
    true
}

/// A title laid out and placed: its label's middle at (`x`, `y`).
#[derive(Debug, Clone)]
pub struct PlacedTitle {
    /// The laid-out text.
    pub label: LabelBox,
    /// The middle across.
    pub x: f64,
    /// The middle down.
    pub y: f64,
}

/// `text` read by the label rule and laid out in the theme's font family at `size` px, centred
/// over a drawing `width` wide whose top is at 0, its baseline `top_margin` above it. None for a
/// missing or blank title. Markdown outside a markdown string warns through the theme's inline
/// spans, which the caller takes.
pub fn place_title(
    text: Option<&str>,
    width: f64,
    top_margin: f64,
    theme: &Theme,
    size: f64,
    measurer: &dyn Measurer,
) -> Option<PlacedTitle> {
    let t = crate::preprocess::js_trim(text?);
    if t.is_empty() {
        return None;
    }
    let font = Font {
        family: theme.value("fontFamily"),
        size,
        weight: 400,
    };
    let source = theme.read_label(t, false);
    let label = layout_label_with(
        &source.text,
        &font,
        f64::INFINITY,
        measurer,
        LabelOptions {
            markup: source.markup,
            inline: Some(theme.inline()),
            tags_only: true,
            ..LabelOptions::default()
        },
    );
    Some(title_at(label, width, top_margin))
}

/// A title laid out already, centred over a drawing `width` wide, its baseline `top_margin`
/// above.
pub fn title_at(label: LabelBox, width: f64, top_margin: f64) -> PlacedTitle {
    PlacedTitle {
        x: width / 2.0,
        y: label.height / 2.0 - top_margin - label.baseline,
        label,
    }
}

/// The viewBox of a drawing `width` × `height` from the origin, grown to hold `title` with `pad`
/// around it, in whole pixels: the box itself (at least 1 × 1) without a title.
pub fn titled_view_box(width: f64, height: f64, title: Option<&PlacedTitle>, pad: f64) -> [f64; 4] {
    let w = width.ceil().max(1.0);
    let h = height.ceil().max(1.0);
    let Some(title) = title else {
        return [0.0, 0.0, w, h];
    };
    let half = title.label.width / 2.0;
    let x0 = 0f64.min(title.x - half - pad).floor();
    let y0 = 0f64.min(title.y - title.label.height / 2.0 - pad).floor();
    let x1 = w.max(title.x + half + pad).ceil();
    [x0, y0, x1 - x0, h - y0]
}

/// A palette slot: its class id and colours.
#[derive(Debug, Clone, PartialEq)]
pub struct PaletteSlot {
    /// `color-<slot>`.
    pub id: String,
    /// The slot's entry of `borderColorArray`.
    pub stroke: String,
    /// The fill: the order's entry of `bkgColorArray` (the slot's with `by_slot`).
    pub fill: Option<String>,
}

/// The theme's palette, from which [`Palette::slot`] hands out slots.
#[derive(Debug, Clone)]
pub struct Palette {
    border: Vec<String>,
    bkg: Vec<String>,
    by_slot: bool,
}

/// The palette slots of a theme: none when it has no palette. The fill is the order's entry of
/// `bkgColorArray`, or the slot's with `by_slot` (v12 `genColor`); the two differ only when the
/// arrays' lengths do.
pub fn palette_slots(theme: &crate::theme::Theme, by_slot: bool) -> Palette {
    Palette {
        border: theme.palette("borderColorArray"),
        bkg: theme.palette("bkgColorArray"),
        by_slot,
    }
}

impl Palette {
    /// The slot of the `order`-th thing, or None when the theme has no palette.
    pub fn slot(&self, order: usize) -> Option<PaletteSlot> {
        if self.border.is_empty() {
            return None;
        }
        let slot = order % self.border.len();
        Some(PaletteSlot {
            id: format!("color-{slot}"),
            stroke: self.border[slot].clone(),
            fill: (!self.bkg.is_empty()).then(|| {
                self.bkg[(if self.by_slot { slot } else { order }) % self.bkg.len()].clone()
            }),
        })
    }
}
