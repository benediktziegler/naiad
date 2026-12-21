// Ported from @mermaid-js/diagram-pie 13.0.0, `src/layout/arc.ts`, a re-implementation
// of d3-shape 3's `pie()`, `arc()` and `centroid()`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! d3's pie angles, arc paths and centroids: no padding, no corner radius, angles in radians
//! clockwise from 12 o'clock.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use naiad_core::svg::PathBuilder;

/// d3-shape's `epsilon`.
const EPSILON: f64 = 1e-12;

/// A slice's angles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Angles {
    /// Start, from 12 o'clock.
    pub start: f64,
    /// End.
    pub end: f64,
}

/// d3 `pie().sort(null)`: input order, from 0 to 2π, each angle in proportion to its value.
pub fn pie_angles(values: &[f64]) -> Vec<Angles> {
    let sum: f64 = values.iter().filter(|v| **v > 0.0).sum();
    let k = if sum != 0.0 { TAU / sum } else { 0.0 };
    // A tiny positive sum can overflow the scale. Keep d3's rounding when it fits.
    let finite_scale = k.is_finite();
    let mut a0 = 0.0;
    values
        .iter()
        .map(|v| {
            let angle = if finite_scale { v * k } else { (v / sum) * TAU };
            let a1 = a0 + if *v > 0.0 { angle } else { 0.0 };
            let a = Angles { start: a0, end: a1 };
            a0 = a1;
            a
        })
        .collect()
}

/// d3 `arc().centroid()`: the middle of the arc between `inner` and `outer`, about (0, 0).
pub fn centroid(a: Angles, inner: f64, outer: f64) -> (f64, f64) {
    let r = (inner + outer) / 2.0;
    let t = (a.start + a.end) / 2.0 - FRAC_PI_2;
    (t.cos() * r, t.sin() * r)
}

/// d3 `arc()`'s path for a slice about (0, 0).
pub fn slice_path(a: Angles, inner: f64, outer: f64) -> String {
    let (r0, r1) = if outer < inner {
        (outer, inner)
    } else {
        (inner, outer)
    };
    let p = PathBuilder::new();
    let a0 = a.start - FRAC_PI_2;
    let a1 = a.end - FRAC_PI_2;
    let da = (a1 - a0).abs();
    let cw = a1 > a0;
    let at = |r: f64, t: f64| (r * t.cos(), r * t.sin());
    if r1 <= EPSILON {
        return p.move_to(0.0, 0.0).done();
    }
    if da > TAU - EPSILON {
        let mut p = circle(p, r1, a0, cw);
        if r0 > EPSILON {
            p = circle(p, r0, a1, !cw);
        }
        return p.close().done();
    }
    let (x01, y01) = at(r1, a0);
    let (x11, y11) = at(r1, a1);
    let mut p = p
        .move_to(x01, y01)
        .arc_to(r1, r1, 0.0, da >= PI, cw, x11, y11);
    if r0 > EPSILON {
        let (x10, y10) = at(r0, a1);
        let (x00, y00) = at(r0, a0);
        p = p
            .line_to(x10, y10)
            .arc_to(r0, r0, 0.0, da >= PI, !cw, x00, y00);
    } else {
        p = p.line_to(0.0, 0.0);
    }
    p.close().done()
}

/// A whole circle of radius `r` from angle `t`, as d3-path's two half arcs.
fn circle(p: PathBuilder, r: f64, t: f64, sweep: bool) -> PathBuilder {
    let (x, y) = (r * t.cos(), r * t.sin());
    p.move_to(x, y)
        .arc_to(r, r, 0.0, true, sweep, -x, -y)
        .arc_to(r, r, 0.0, true, sweep, x, y)
}
