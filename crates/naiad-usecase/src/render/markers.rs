// Ported from @mermaid-js/diagram-usecase 13.0.0-alpha.1, `src/render/markers.ts` and the
// marker sizes of `src/render/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! v12's classic markers, drawn as paths at the line's ends.

use naiad_core::svg::{Attrs, PathBuilder, SvgWriter, Value};

use crate::layout::Marker;

const POINT_LENGTH: f64 = 8.0;
const POINT_WIDTH: f64 = 8.0;
const CIRCLE_SIZE: f64 = 11.0;
const CIRCLE_GAP: f64 = 1.1;
const CROSS_SIZE: f64 = 9.0;
const CROSS_GAP: f64 = 2.0;
const CROSS_STROKE: f64 = 2.0;
const EXTENSION_LENGTH: f64 = 17.0;
const EXTENSION_WIDTH: f64 = 12.0;
const EXTENSION_STROKE: f64 = 1.0;

/// How far the line stops short of the node outline.
pub fn marker_trim(m: Marker) -> f64 {
    match m {
        Marker::Point => POINT_LENGTH - 1.0,
        Marker::Circle => CIRCLE_GAP + CIRCLE_SIZE / 2.0,
        Marker::Cross => CROSS_GAP + CROSS_SIZE / 2.0,
        Marker::Extension => EXTENSION_LENGTH,
        Marker::None => 0.0,
    }
}

fn name(m: Marker) -> &'static str {
    match m {
        Marker::Point => "point",
        Marker::Circle => "circle",
        Marker::Cross => "cross",
        Marker::Extension => "extension",
        Marker::None => "none",
    }
}

/// Where a line meets the outline, and the way it travels there.
pub struct End {
    /// The point.
    pub x: f64,
    /// The point.
    pub y: f64,
    /// The direction.
    pub dx: f64,
    /// The direction.
    pub dy: f64,
}

/// What a marker is painted with.
pub struct HeadPaint {
    /// The line's colour.
    pub line: Option<Value>,
    /// A generalization's fill.
    pub hollow: Option<String>,
    /// The line's opacity.
    pub opacity: Option<Value>,
}

/// Draws the marker for a line that meets the outline at `end`.
pub fn marker(w: &mut SvgWriter, m: Marker, end: &End, paint: &HeadPaint) {
    if m == Marker::None {
        return;
    }
    let End { x, y, dx, dy } = *end;
    let ax = -dy;
    let ay = dx;
    let at = |back: f64, across: f64| (x - dx * back + ax * across, y - dy * back + ay * across);
    let base = Attrs::new()
        .with("class", Value::Str(format!("marker {}", name(m))))
        .with("opacity", paint.opacity.clone());
    match m {
        Marker::Point | Marker::Extension => {
            let point = m == Marker::Point;
            let len = if point {
                POINT_LENGTH
            } else {
                EXTENSION_LENGTH
            };
            let half = if point { POINT_WIDTH } else { EXTENSION_WIDTH } / 2.0;
            let (x0, y0) = at(0.0, 0.0);
            let (x1, y1) = at(len, half);
            let (x2, y2) = at(len, -half);
            let d = PathBuilder::new()
                .move_to(x0, y0)
                .line_to(x1, y1)
                .line_to(x2, y2)
                .close()
                .done();
            let attrs = if point {
                base.with("d", Value::Str(d))
                    .with("fill", paint.line.clone())
                    .with("stroke", Value::from("none"))
            } else {
                base.with("d", Value::Str(d))
                    .with(
                        "fill",
                        paint.hollow.clone().map(Value::Str).or(paint.line.clone()),
                    )
                    .with("stroke", paint.line.clone())
                    .with("stroke-width", Value::Num(EXTENSION_STROKE))
                    .with("stroke-linejoin", Value::from("miter"))
            };
            w.leaf("path", &attrs);
        }
        Marker::Circle => {
            let r = CIRCLE_SIZE / 2.0;
            let (cx, cy) = at(CIRCLE_GAP + r, 0.0);
            let d = PathBuilder::new()
                .move_to(cx - r, cy)
                .arc_to(r, r, 0.0, false, true, cx + r, cy)
                .arc_to(r, r, 0.0, false, true, cx - r, cy)
                .close()
                .done();
            let attrs = base
                .with("d", Value::Str(d))
                .with("fill", paint.line.clone())
                .with("stroke", Value::from("none"));
            w.leaf("path", &attrs);
        }
        Marker::Cross => {
            let half = CROSS_SIZE / 2.0;
            let back = CROSS_GAP + half;
            let (a, b) = at(back - half, half);
            let (c, d0) = at(back + half, -half);
            let (e, f) = at(back - half, -half);
            let (g, h) = at(back + half, half);
            let d = PathBuilder::new()
                .move_to(a, b)
                .line_to(c, d0)
                .move_to(e, f)
                .line_to(g, h)
                .done();
            let attrs = base
                .with("d", Value::Str(d))
                .with("fill", Value::from("none"))
                .with("stroke", paint.line.clone())
                .with("stroke-width", Value::Num(CROSS_STROKE));
            w.leaf("path", &attrs);
        }
        Marker::None => {}
    }
}
