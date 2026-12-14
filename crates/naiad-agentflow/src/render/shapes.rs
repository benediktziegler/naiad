// Ported from @mermaid-js/diagram-agentflow 13.0.0-beta.4, `src/render/shapes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws each shape centred on the origin, from the layout's outlines, and a collapsed flow's
//! card trimmings.

use naiad_core::shared::shapes::kit::draw_poly;
use naiad_core::svg::{Attrs, PathBuilder, SvgWriter, Value};

use crate::layout::shapes::{Pads, corner_radius, metrics as m, shape_outline};

fn n(v: f64) -> Value {
    Value::Num(v)
}

fn polygon(w: &mut SvgWriter, shape: &str, ww: f64, hh: f64, outline: &Attrs, g: &Pads) {
    let points = shape_outline(shape, ww, hh, g)
        .iter()
        .flat_map(|p| [p.x, p.y])
        .collect();
    let attrs = Attrs::new()
        .with("points", Value::Points(points))
        .spread(outline);
    w.outline("node", "polygon", &attrs);
}

/// Line segments [x0, y0, x1, y1, …] as one path, each pair of points a separate stroke.
fn lines(w: &mut SvgWriter, coords: &[f64], a: &Attrs) {
    let mut b = PathBuilder::new();
    let mut i = 0;
    while i + 3 < coords.len() {
        b = b
            .move_to(coords[i], coords[i + 1])
            .line_to(coords[i + 2], coords[i + 3]);
        i += 4;
    }
    let attrs = Attrs::new()
        .with("d", Value::Str(b.done()))
        .spread(a)
        .with("fill", Value::from("none"));
    w.outline("divider", "path", &attrs);
}

fn rect_box(w: &mut SvgWriter, ww: f64, hh: f64, a: &Attrs, rx: f64) {
    let attrs = Attrs::new()
        .with("x", n(-ww / 2.0))
        .with("y", n(-hh / 2.0))
        .with("width", n(ww))
        .with("height", n(hh))
        .with("rx", (rx > 0.0).then_some(n(rx)))
        .spread(a);
    w.outline("node", "rect", &attrs);
}

/// Draws `shape` `ww` × `hh`, centred on the origin: `outline` paints the outline, `line` the
/// inner lines.
pub fn draw_shape(
    w: &mut SvgWriter,
    shape: &str,
    ww: f64,
    hh: f64,
    outline: &Attrs,
    line: &Attrs,
    g: &Pads,
) {
    match shape {
        "fr-rect" => {
            rect_box(w, ww, hh, outline, 0.0);
            let x = ww / 2.0 - m::FRAME;
            lines(
                w,
                &[-x, -hh / 2.0, -x, hh / 2.0, x, -hh / 2.0, x, hh / 2.0],
                line,
            );
        }
        "lean-r" | "hex" => polygon(w, shape, ww, hh, outline, g),
        // v12 question: a square rhombus, its tips rounded by `diamondRadius` (D909).
        "diam" => {
            let points = vec![0.0, -hh / 2.0, ww / 2.0, 0.0, 0.0, hh / 2.0, -ww / 2.0, 0.0];
            draw_poly(w, "node", points, g.diamond_r, outline);
        }
        // The wave is the outline's two quadratic halves: control points `control` off the base.
        "lin-doc" => {
            let x = ww / 2.0;
            let base = hh / 2.0 - m::WAVE_DEPTH;
            let k = m::WAVE_CONTROL;
            let d = PathBuilder::new()
                .move_to(-x, -hh / 2.0)
                .line_to(x, -hh / 2.0)
                .line_to(x, base)
                .quad_to(x / 2.0, base - k, 0.0, base)
                .quad_to(-x / 2.0, base + k, -x, base)
                .close()
                .done();
            let attrs = Attrs::new().with("d", Value::Str(d)).spread(outline);
            w.outline("node", "path", &attrs);
            // The rule runs down to the wave: on the left half it is at `t` = (x − rule) / x.
            let rx = -x + m::DOC_RULE;
            let t = if x > 0.0 {
                naiad_core::jsnum::max(0.0, x - m::DOC_RULE) / x
            } else {
                0.0
            };
            lines(
                w,
                &[rx, -hh / 2.0, rx, base + 2.0 * k * t * (1.0 - t)],
                line,
            );
        }
        // v12 collapsedGroup's `flow` style: a rounded card.
        "collapsedGroup" => {
            let attrs = Attrs::new()
                .with("class", Value::from("flow-collapsed"))
                .with("x", n(-ww / 2.0))
                .with("y", n(-hh / 2.0))
                .with("width", n(ww))
                .with("height", n(hh))
                .with("rx", n(corner_radius(shape, ww, hh, g)))
                .spread(outline);
            w.outline("node", "rect", &attrs);
        }
        _ => rect_box(w, ww, hh, outline, corner_radius("rounded", ww, hh, g)),
    }
}

/// A `ww` × `hh` card's trimmings: the dashed separator under the label, painted
/// `separator`, and three dots in the indicator row, painted `dots`.
pub fn draw_card_trim(w: &mut SvgWriter, ww: f64, hh: f64, separator: &Attrs, dots: &Attrs) {
    let sy = hh / 2.0 - m::CARD_PAD - m::CARD_ROW;
    let sep = Attrs::new()
        .with("class", Value::from("collapsed-separator"))
        .with("x1", n(-ww / 2.0 + m::CARD_INSET))
        .with("y1", n(sy))
        .with("x2", n(ww / 2.0 - m::CARD_INSET))
        .with("y2", n(sy))
        .with("stroke-width", n(0.75))
        .with("stroke-dasharray", Value::from("3, 3"))
        .spread(separator);
    w.outline("divider", "line", &sep);
    for i in -1..=1 {
        let dot = Attrs::new()
            .with("class", Value::from("collapsed-indicator"))
            .with("cx", n(f64::from(i) * m::CARD_DOT_GAP))
            .with("cy", n(sy + m::CARD_ROW / 2.0))
            .with("r", n(m::CARD_DOT))
            .with("opacity", n(0.5))
            .spread(dots);
        w.outline("mark", "circle", &dot);
    }
}

/// Whether the shape's inner line is one segment, whose zero-width box a bounding-box gradient
/// can't paint: it is drawn in `nodeBorder` as a colour when the outline is the gradient.
pub fn uses_plain(shape: &str) -> bool {
    shape == "lin-doc"
}
