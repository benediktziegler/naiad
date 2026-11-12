// Ported from @mermaid-js/diagram-requirement 13.0.0-alpha.1, `src/render/markers.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The relation markers: the `contains` circle with its plus at the source, the open chevron
//! at the target.

use naiad_core::svg::{Attrs, PathBuilder, SvgWriter, Value};

use crate::layout::{MarkerGeometry, metrics as m};

/// Where a marker sits: the line's end and the unit vector out from the box.
pub struct End {
    pub x: f64,
    pub y: f64,
    pub ux: f64,
    pub uy: f64,
}

fn s(v: impl Into<String>) -> Value {
    Value::Str(v.into())
}

/// Draws a relation's marker at `end` in `stroke`, as `g` sizes it.
pub fn draw_marker(
    w: &mut SvgWriter,
    contains: bool,
    end: &End,
    stroke: &str,
    g: MarkerGeometry,
    data_id: &str,
) {
    let End { x, y, ux, uy } = *end;
    // Across the line.
    let nx = -uy;
    let ny = ux;
    if contains {
        let (cx, r) = m::CIRCLE;
        let ox = x + ux * cx;
        let oy = y + uy * cx;
        let plus = PathBuilder::new()
            .move_to(ox - ux * r, oy - uy * r)
            .line_to(ox + ux * r, oy + uy * r)
            .move_to(ox - nx * r, oy - ny * r)
            .line_to(ox + nx * r, oy + ny * r)
            .done();
        w.open(
            "g",
            &Attrs::new()
                .with("class", s("marker requirement_contains"))
                .with("data-id", s(data_id)),
        );
        w.leaf(
            "circle",
            &Attrs::new()
                .with("cx", Value::Num(ox))
                .with("cy", Value::Num(oy))
                .with("r", Value::Num(r))
                .with("fill", s("none"))
                .with("stroke", s(stroke))
                .with("stroke-width", Value::Num(g.stroke)),
        );
        w.leaf(
            "path",
            &Attrs::new()
                .with("d", s(plus))
                .with("fill", s("none"))
                .with("stroke", s(stroke))
                .with("stroke-width", Value::Num(g.stroke)),
        );
        w.close();
        return;
    }
    // Two strokes from the back to the tip, each its own subpath, so the tip has butt caps.
    let k = g.arrow_scale;
    let bx = x + ux * m::CHEVRON.0 * k;
    let by = y + uy * m::CHEVRON.0 * k;
    let hx = nx * m::CHEVRON.1 * k / 2.0;
    let hy = ny * m::CHEVRON.1 * k / 2.0;
    let d = PathBuilder::new()
        .move_to(bx + hx, by + hy)
        .line_to(x, y)
        .move_to(x, y)
        .line_to(bx - hx, by - hy)
        .done();
    w.leaf(
        "path",
        &Attrs::new()
            .with("class", s("marker requirement_arrow"))
            .with("data-id", s(data_id))
            .with("d", s(d))
            .with("fill", s("none"))
            .with("stroke", s(stroke))
            .with("stroke-width", Value::Num(g.stroke * k)),
    );
}
