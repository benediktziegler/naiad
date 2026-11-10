// Ported from @mermaid-js/diagram-flowchart 13.0.0-alpha.2, `src/ascii/draw.ts` and
// `src/ascii.ts`, which the ER plugin's `src/ascii/draw.ts` and `src/ascii.ts` repeat, and from
// mermaid 13.0.0-alpha.2, `src/api.ts` (the text output's layout warning).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! What the graph diagrams' text drawings share: walking a route cell by cell, the tee where a
//! line leaves a box, and the warnings for routes without a free lane and for a layout the
//! text output does not use.

use super::canvas::Canvas;
use super::glyphs::{
    Charset, DOWN, DX, DY, Dir, Glyphs, LEFT, RIGHT, UNICODE, UP, arm_of, glyph_for, junction,
    side_of,
};
use super::repair::Collision;
use super::snap::Cell;
use crate::{Diagnostic, Range};

/// The direction from `a` to the next cell `b` along a route.
pub fn cell_dir(a: Cell, b: Cell) -> Dir {
    if b.x != a.x {
        if b.x > a.x { RIGHT } else { LEFT }
    } else if b.y > a.y {
        DOWN
    } else {
        UP
    }
}

/// The cells a corner polyline passes, in order.
pub fn route_cells(points: &[Cell]) -> Vec<Cell> {
    let mut out = Vec::new();
    for (i, &p) in points.iter().enumerate() {
        if i == 0 {
            out.push(p);
            continue;
        }
        let prev = points[i - 1];
        let d = cell_dir(prev, p);
        let n = (p.x - prev.x).abs() + (p.y - prev.y).abs();
        for k in 1..=n {
            out.push(Cell {
                x: prev.x + DX[d] * k,
                y: prev.y + DY[d] * k,
            });
        }
    }
    out
}

/// The border glyph where a line leaves a box at (x, y): a tee with its stem towards `out`. In
/// Unicode a one-armed stub of `weight` is merged into the border drawn there.
pub fn draw_tee(canvas: &mut Canvas, glyphs: &Glyphs, x: i64, y: i64, out: Dir, weight: u8) {
    let fallback = side_of(&glyphs.tee, out);
    if glyphs.name != Charset::Unicode {
        canvas.set(x, y, fallback, 1);
        return;
    }
    let stub = glyph_for(arm_of(out, weight), &UNICODE).unwrap_or(" ");
    let merged = junction(canvas.get(x, y), stub);
    let glyph = if merged == stub {
        fallback.to_owned()
    } else {
        merged
    };
    canvas.set(x, y, &glyph, 1);
}

/// `ASCII_ROUTE` for the stretches no free lane was found for, naming each edge once (`what`
/// is the diagram's word for its edges); `None` when every route was placed.
pub fn route_warning(unresolved: &[Collision], what: &str) -> Option<Diagnostic> {
    let mut edges: Vec<&str> = Vec::new();
    for c in unresolved {
        if !edges.contains(&c.edge.as_str()) {
            edges.push(&c.edge);
        }
    }
    (!edges.is_empty()).then(|| {
        Diagnostic::warning(
            "ASCII_ROUTE",
            format!(
                "No free lane for {what} {}; their lines touch other lines or text.",
                edges.join(", ")
            ),
            Range::default(),
        )
    })
}

/// `ASCII_DROPPED` when a graph diagram's `layout` is not a built-in one: text output always
/// lays out with the layered engine.
pub fn layout_warning(layout: &str) -> Option<Diagnostic> {
    (layout != "layered" && layout != "dagre").then(|| {
        Diagnostic::warning(
            "ASCII_DROPPED",
            format!(
                "Text output lays out with the built-in layered engine; layout \"{layout}\" is not used."
            ),
            Range::default(),
        )
    })
}
