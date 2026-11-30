// Ported from @mermaid-js/shared 13.0.0-alpha.4, `src/shapes/outline.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The outlines of v12's cloud and bang shapes as absolute elliptical arcs, and the box an
//! outline covers. v12 drew each path from the top-left corner of its frame and sized the node
//! from the drawn path's box, so the arcs bulge out of the frame and the node is that box.

use std::f64::consts::PI;

use crate::jsmath;
use crate::jsnum::{max as js_max, min as js_min};
use crate::layout::Point;

/// One elliptical arc to `(x, y)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arc {
    /// The x radius.
    pub rx: f64,
    /// The y radius.
    pub ry: f64,
    /// The x-axis rotation in degrees.
    pub rotation: f64,
    /// The large-arc flag.
    pub large: bool,
    /// The sweep flag.
    pub sweep: bool,
    /// The end point's x.
    pub x: f64,
    /// The end point's y.
    pub y: f64,
}

/// A closed outline: a start point and arcs, in a frame centred at 0.
#[derive(Debug, Clone, PartialEq)]
pub struct Outline {
    /// Where the path starts.
    pub start: Point,
    /// The arcs, in order.
    pub arcs: Vec<Arc>,
}

/// A box: its least and largest corners.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// The least x.
    pub x0: f64,
    /// The least y.
    pub y0: f64,
    /// The largest x.
    pub x1: f64,
    /// The largest y.
    pub y1: f64,
}

/// v12's relative arcs from the frame's top-left corner, made absolute in a frame centred at 0.
pub fn from_corner(w: f64, h: f64, sweep: bool, steps: &[[f64; 5]]) -> Outline {
    let start = Point {
        x: -w / 2.0,
        y: -h / 2.0,
    };
    let (mut x, mut y) = (start.x, start.y);
    let arcs = steps
        .iter()
        .map(|&[rx, ry, rotation, dx, dy]| {
            x += dx;
            y += dy;
            Arc {
                rx,
                ry,
                rotation,
                large: false,
                sweep,
                x,
                y,
            }
        })
        .collect();
    Outline { start, arcs }
}

/// `cloud.ts`: ten arcs round a `w` × `h` frame, radii in proportion to `w`.
pub fn cloud_outline(w: f64, h: f64) -> Outline {
    let r1 = 0.15 * w;
    let r2 = 0.25 * w;
    let r3 = 0.35 * w;
    let r4 = 0.2 * w;
    from_corner(
        w,
        h,
        true,
        &[
            [r1, r1, 0.0, w * 0.25, -w * 0.1],
            [r3, r3, 1.0, w * 0.4, -w * 0.1],
            [r2, r2, 1.0, w * 0.35, w * 0.2],
            [r1, r1, 1.0, w * 0.15, h * 0.35],
            [r4, r4, 1.0, -w * 0.15, h * 0.65],
            [r2, r1, 1.0, -w * 0.25, w * 0.15],
            [r3, r3, 1.0, -w * 0.5, 0.0],
            [r1, r1, 1.0, -w * 0.25, -w * 0.15],
            [r1, r1, 1.0, -w * 0.1, -h * 0.35],
            [r4, r4, 1.0, w * 0.1, -h * 0.65],
        ],
    )
}

const TAU: f64 = 2.0 * PI;

/// The signed angle from `(ux, uy)` to `(vx, vy)`.
fn angle(ux: f64, uy: f64, vx: f64, vy: f64) -> f64 {
    jsmath::atan2(ux * vy - uy * vx, ux * vx + uy * vy)
}

/// JavaScript `Math.sign`.
fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// The ellipse an arc runs on, as SVG 1.1 appendix F.6 parametrises it.
#[derive(Debug, Clone, Copy)]
struct Ellipse {
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
    cos: f64,
    sin: f64,
    t1: f64,
    dt: f64,
}

/// The ellipse an arc from `from` runs on, with radii too small for the chord scaled up
/// (F.6.6); None where the arc is a line (a zero radius, or no chord).
fn ellipse_of(from: Point, a: &Arc) -> Option<Ellipse> {
    let mut rx = a.rx.abs();
    let mut ry = a.ry.abs();
    if rx == 0.0 || ry == 0.0 || (from.x == a.x && from.y == a.y) {
        return None;
    }
    let phi = a.rotation * PI / 180.0;
    let cos = jsmath::cos(phi);
    let sin = jsmath::sin(phi);
    let hx = (from.x - a.x) / 2.0;
    let hy = (from.y - a.y) / 2.0;
    let x1 = cos * hx + sin * hy;
    let y1 = -sin * hx + cos * hy;
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let q = js_max(0.0, num / den);
    let k = (if a.large == a.sweep { -1.0 } else { 1.0 }) * q.sqrt();
    let cx1 = (k * rx * y1) / ry;
    let cy1 = (-k * ry * x1) / rx;
    let cx = cos * cx1 - sin * cy1 + (from.x + a.x) / 2.0;
    let cy = sin * cx1 + cos * cy1 + (from.y + a.y) / 2.0;
    let t1 = angle(1.0, 0.0, (x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut dt = angle(
        (x1 - cx1) / rx,
        (y1 - cy1) / ry,
        (-x1 - cx1) / rx,
        (-y1 - cy1) / ry,
    );
    if !a.sweep && dt > 0.0 {
        dt -= TAU;
    }
    if a.sweep && dt < 0.0 {
        dt += TAU;
    }
    Some(Ellipse {
        cx,
        cy,
        rx,
        ry,
        cos,
        sin,
        t1,
        dt,
    })
}

/// The point of the ellipse at angle `t`.
fn point_at(e: &Ellipse, t: f64) -> Point {
    let (ct, st) = (jsmath::cos(t), jsmath::sin(t));
    Point {
        x: e.cx + e.rx * e.cos * ct - e.ry * e.sin * st,
        y: e.cy + e.rx * e.sin * ct + e.ry * e.cos * st,
    }
}

/// The box an arc from `from` covers: its end points and the extremes of its ellipse that lie
/// on it, with radii too small for the chord scaled up and a zero radius drawn as a line.
pub fn arc_box(from: Point, a: &Arc) -> Bounds {
    let mut out = Bounds {
        x0: js_min(from.x, a.x),
        y0: js_min(from.y, a.y),
        x1: js_max(from.x, a.x),
        y1: js_max(from.y, a.y),
    };
    let Some(e) = ellipse_of(from, a) else {
        return out;
    };
    let Ellipse {
        rx,
        ry,
        cos,
        sin,
        t1,
        dt,
        ..
    } = e;
    let on = |t: f64| {
        let along = ((((t - t1) * sign(dt)) % TAU) + TAU) % TAU;
        along <= dt.abs()
    };
    let tx = jsmath::atan2(-ry * sin, rx * cos);
    let ty = jsmath::atan2(ry * cos, rx * sin);
    for t in [tx, tx + PI, ty, ty + PI] {
        if !on(t) {
            continue;
        }
        let p = point_at(&e, t);
        out.x0 = js_min(out.x0, p.x);
        out.x1 = js_max(out.x1, p.x);
        out.y0 = js_min(out.y0, p.y);
        out.y1 = js_max(out.y1, p.y);
    }
    out
}

/// A closed outline as flat polygon coordinates `[x0, y0, x1, y1, …]`, shifted by `(dx, dy)`:
/// each arc in `steps` straight pieces, ending on its end point, so the last point is the start.
pub fn outline_points(o: &Outline, steps: u32, dx: f64, dy: f64) -> Vec<f64> {
    let mut out = Vec::new();
    let mut at = o.start;
    for a in &o.arcs {
        if let Some(e) = ellipse_of(at, a) {
            for k in 1..steps {
                let p = point_at(&e, e.t1 + (e.dt * f64::from(k)) / f64::from(steps));
                out.push(p.x + dx);
                out.push(p.y + dy);
            }
        }
        out.push(a.x + dx);
        out.push(a.y + dy);
        at = Point { x: a.x, y: a.y };
    }
    out
}

/// The box a closed outline covers.
pub fn outline_box(o: &Outline) -> Bounds {
    let mut b = Bounds {
        x0: o.start.x,
        y0: o.start.y,
        x1: o.start.x,
        y1: o.start.y,
    };
    let mut at = o.start;
    for a in &o.arcs {
        let c = arc_box(at, a);
        b = Bounds {
            x0: js_min(b.x0, c.x0),
            y0: js_min(b.y0, c.y0),
            x1: js_max(b.x1, c.x1),
            y1: js_max(b.y1, c.y1),
        };
        at = Point { x: a.x, y: a.y };
    }
    b
}
