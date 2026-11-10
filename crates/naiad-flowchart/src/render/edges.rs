// Ported from @mermaid-js/diagram-flowchart 13.0.0-alpha.2, `src/render/edges.ts`, which upstream bases on
// Pele (https://github.com/obsidianmd/pele) @ 3a2f075.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).

//! Edge paths through a route (S-curves, steps and rounded corners) and the v12 end markers.

use naiad_core::layout::{Axis, RoutePoint};
use naiad_core::svg::{Attrs, PathBuilder, SvgWriter, Value};
use naiad_core::theme::Theme;

/// The arrowhead variables, as numbers.
#[derive(Debug, Clone, Copy)]
pub struct Heads {
    pub gap: f64,
    pub length: f64,
    pub width: f64,
    pub circle_size: f64,
    pub circle_gap: f64,
    pub cross_size: f64,
    pub cross_gap: f64,
    pub cross_stroke_width: f64,
}

pub fn arrowheads(theme: &Theme) -> Heads {
    Heads {
        gap: theme.number("arrowheadGap"),
        length: theme.number("arrowheadLength"),
        width: theme.number("arrowheadWidth"),
        circle_size: theme.number("circleArrowheadSize"),
        circle_gap: theme.number("circleArrowheadGap"),
        cross_size: theme.number("crossArrowheadSize"),
        cross_gap: theme.number("crossArrowheadGap"),
        cross_stroke_width: theme.number("crossArrowheadStrokeWidth"),
    }
}

const LEAD: f64 = 6.0;
const STEP_CORNER: f64 = 12.0;
const RADIUS: f64 = 5.0;
const HANDLE: f64 = 0.62;

/// The curve kinds edges are drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Curve {
    Linear,
    Step,
    StepBefore,
    StepAfter,
    Rounded,
    Curved,
}

pub fn curve_kind(curve: Option<&str>) -> Curve {
    match curve {
        Some("linear") => Curve::Linear,
        Some("step") => Curve::Step,
        Some("stepBefore") => Curve::StepBefore,
        Some("stepAfter") => Curve::StepAfter,
        Some("rounded") => Curve::Rounded,
        _ => Curve::Curved,
    }
}

fn ease(across: f64, along: f64) -> f64 {
    let a = if across.abs() == 0.0 {
        1.0
    } else {
        across.abs()
    };
    0.25f64.max(0.5f64.min(4.0 * along.abs() / a))
}

fn step_corner(kind: Curve, from: f64, to: f64) -> f64 {
    match kind {
        Curve::StepBefore => from,
        Curve::StepAfter => to,
        _ => (from + to) / 2.0,
    }
}

fn near(ax: f64, ay: f64, bx: f64, by: f64) -> bool {
    (ax - bx).abs() < 0.01 && (ay - by).abs() < 0.01
}

fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// `Math.sign(v) || 1`.
fn sign_or_one(v: f64) -> f64 {
    let s = sign(v);
    if s == 0.0 { 1.0 } else { s }
}

struct Legs {
    kind: Curve,
    xs: Vec<f64>,
    ys: Vec<f64>,
    axes: Vec<u8>,
    last: usize,
    ux: f64,
    uy: f64,
    linear: bool,
}

impl Legs {
    fn new(kind: Curve, route: &[RoutePoint]) -> Self {
        let mut r = Legs {
            kind,
            xs: Vec::new(),
            ys: Vec::new(),
            axes: Vec::new(),
            last: 0,
            ux: 0.0,
            uy: 0.0,
            linear: kind == Curve::Linear,
        };
        let stepped = matches!(kind, Curve::Step | Curve::StepBefore | Curve::StepAfter);
        for p in route {
            let axis = u8::from(p.axis == Axis::H);
            if stepped
                && let (Some(&px), Some(&py)) = (r.xs.last(), r.ys.last())
                && (p.x - px).abs() >= 0.01
                && (p.y - py).abs() >= 0.01
            {
                let tx = if axis == 0 {
                    px
                } else {
                    step_corner(kind, px, p.x)
                };
                let ty = if axis == 0 {
                    step_corner(kind, py, p.y)
                } else {
                    py
                };
                let ux = if axis == 0 { p.x } else { tx };
                let uy = if axis == 0 { ty } else { p.y };
                r.turn(tx, ty, px, py, p, axis);
                r.turn(ux, uy, px, py, p, axis);
            }
            r.xs.push(p.x);
            r.ys.push(p.y);
            r.axes.push(axis);
        }
        r.last = r.xs.len().saturating_sub(1);
        r
    }

    fn turn(&mut self, x: f64, y: f64, px: f64, py: f64, p: &RoutePoint, axis: u8) {
        if near(x, y, px, py) || near(x, y, p.x, p.y) {
            return;
        }
        self.xs.push(x);
        self.ys.push(y);
        self.axes.push(axis);
    }

    fn x(&self, i: usize) -> f64 {
        self.xs.get(i).copied().unwrap_or(f64::NAN)
    }

    fn y(&self, i: usize) -> f64 {
        self.ys.get(i).copied().unwrap_or(f64::NAN)
    }

    /// `x(i)` for a possibly negative index (undefined in JavaScript: NaN).
    fn xi(&self, i: isize) -> f64 {
        if i < 0 { f64::NAN } else { self.x(i as usize) }
    }

    fn yi(&self, i: isize) -> f64 {
        if i < 0 { f64::NAN } else { self.y(i as usize) }
    }

    fn aligned(&self, i: isize) -> bool {
        (self.xi(i) - self.xi(i - 1)).abs() < 0.01 || (self.yi(i) - self.yi(i - 1)).abs() < 0.01
    }

    fn straight(&self, i: isize) -> bool {
        self.linear || self.kind == Curve::Rounded || self.aligned(i)
    }

    fn unit(&mut self, i: usize, j: usize, axis: u8) {
        if !self.straight(i.max(j) as isize) {
            self.ux = if axis == 0 {
                0.0
            } else {
                sign_or_one(self.x(j) - self.x(i))
            };
            self.uy = if axis == 0 {
                sign_or_one(self.y(j) - self.y(i))
            } else {
                0.0
            };
            return;
        }
        let dx = self.x(j) - self.x(i);
        let dy = self.y(j) - self.y(i);
        let h = naiad_core::jsnum::hypot(dx, dy);
        let len = if h == 0.0 || h.is_nan() { 1.0 } else { h };
        self.ux = dx / len;
        self.uy = dy / len;
    }

    fn length(&self, i: isize) -> f64 {
        (self.xi(i) - self.xi(i - 1)).abs() + (self.yi(i) - self.yi(i - 1)).abs()
    }

    fn turns(&self, i: isize) -> bool {
        !self.linear
            && i > 0
            && i < self.last as isize
            && self.aligned(i)
            && self.aligned(i + 1)
            && self.length(i) >= 0.01
            && self.length(i + 1) >= 0.01
            && ((self.xi(i) - self.xi(i - 1)).abs() < 0.01)
                != ((self.xi(i + 1) - self.xi(i)).abs() < 0.01)
    }

    fn along(&self, i: usize, ux: f64, uy: f64) -> f64 {
        let i = i as isize;
        (self.xi(i) - self.xi(i - 1)).abs() * ux.abs()
            + (self.yi(i) - self.yi(i - 1)).abs() * uy.abs()
    }

    fn insert(&mut self, at: usize, x: f64, y: f64, axis: u8) {
        self.xs.insert(at, x);
        self.ys.insert(at, y);
        self.axes.insert(at, axis);
        self.last += 1;
    }
}

fn lead(run: f64) -> f64 {
    LEAD.min(run / 4.0)
}

/// A route's path data, trimmed at both ends for markers, with the ends and directions the
/// markers need.
pub struct RoutePath {
    pub d: String,
    pub sx: f64,
    pub sy: f64,
    pub sdx: f64,
    pub sdy: f64,
    pub ex: f64,
    pub ey: f64,
    pub edx: f64,
    pub edy: f64,
}

pub fn route_path(route: &[RoutePoint], kind: Curve, start_trim: f64, end_trim: f64) -> RoutePath {
    let mut r = Legs::new(kind, route);
    let mut last = r.last;
    let a1 = r.axes.get(1).copied().unwrap_or(0);
    r.unit(0, 1, a1);
    let (sdx, sdy) = (r.ux, r.uy);
    let al = r.axes.get(last).copied().unwrap_or(0);
    r.unit(last - 1, last, al);
    let (edx, edy) = (r.ux, r.uy);
    let (sx, sy) = (r.x(0), r.y(0));
    let (ex, ey) = (r.x(last), r.y(last));
    r.xs[0] = sx + sdx * start_trim;
    r.ys[0] = sy + sdy * start_trim;
    r.xs[last] = ex - edx * end_trim;
    r.ys[last] = ey - edy * end_trim;
    let arrives = if end_trim > 0.0 && (!r.straight(last as isize) || r.turns(last as isize - 1)) {
        lead(r.along(last, edx, edy))
    } else {
        0.0
    };
    let leaves = if start_trim > 0.0 && (!r.straight(1) || r.turns(1)) {
        lead(r.along(1, sdx, sdy))
    } else {
        0.0
    };
    if arrives >= 1.0 {
        let (x, y, axis) = (
            r.x(last) - edx * arrives,
            r.y(last) - edy * arrives,
            r.axes[last],
        );
        r.insert(last, x, y, axis);
        last += 1;
    }
    if leaves >= 1.0 {
        let (x, y) = (r.x(0) + sdx * leaves, r.y(0) + sdy * leaves);
        let axis = r.axes.get(1).copied().unwrap_or(0);
        r.insert(1, x, y, axis);
        last += 1;
    }
    let _ = last;
    RoutePath {
        d: draw(&mut r, kind),
        sx,
        sy,
        sdx: -sdx,
        sdy: -sdy,
        ex,
        ey,
        edx,
        edy,
    }
}

fn draw(r: &mut Legs, kind: Curve) -> String {
    let cornered = matches!(
        kind,
        Curve::Step | Curve::StepBefore | Curve::StepAfter | Curve::Rounded
    );
    let last = r.last;
    let mut b = PathBuilder::new().move_to(r.x(0), r.y(0));
    let mut at_x = r.x(0);
    let mut at_y = r.y(0);
    let line_to = |b: PathBuilder, x: f64, y: f64, at_x: &mut f64, at_y: &mut f64| -> PathBuilder {
        if near(x, y, *at_x, *at_y) {
            return b;
        }
        *at_x = x;
        *at_y = y;
        b.line_to(x, y)
    };
    for i in 1..=last {
        let x = r.x(i);
        let y = r.y(i);
        let ii = i as isize;
        if !r.straight(ii) {
            let down = r.axes[i] == 0;
            let run = if down { y - at_y } else { x - at_x };
            let k = run.abs() * ease(if down { x - at_x } else { y - at_y }, run);
            let ux = if down { 0.0 } else { sign(run) * k };
            let uy = if down { sign(run) * k } else { 0.0 };
            b = b.curve_to(at_x + ux, at_y + uy, x - ux, y - uy, x, y);
            at_x = x;
            at_y = y;
            continue;
        }
        if !r.turns(ii) {
            if i < last
                && r.aligned(ii)
                && r.aligned(ii + 1)
                && (x - r.x(i - 1)) * (r.x(i + 1) - x) + (y - r.y(i - 1)) * (r.y(i + 1) - y) > 0.0
            {
                continue;
            }
            b = line_to(b, x, y, &mut at_x, &mut at_y);
            continue;
        }
        let mut before = if r.turns(ii - 1) {
            r.length(ii) / 2.0
        } else {
            r.length(ii)
        };
        let mut after = if r.turns(ii + 1) {
            r.length(ii + 1) / 2.0
        } else {
            r.length(ii + 1)
        };
        if cornered {
            let cap = if kind == Curve::Rounded {
                RADIUS
            } else {
                STEP_CORNER
            };
            before = cap.min(before).min(after);
            after = before;
        }
        let ai = r.axes[i];
        r.unit(i - 1, i, ai);
        let (ux, uy) = (r.ux, r.uy);
        let an = r.axes[i + 1];
        r.unit(i, i + 1, an);
        let (vx, vy) = (r.ux, r.uy);
        b = line_to(b, x - ux * before, y - uy * before, &mut at_x, &mut at_y);
        at_x = x + vx * after;
        at_y = y + vy * after;
        if kind == Curve::Rounded {
            b = b.arc_to(
                before,
                before,
                0.0,
                false,
                ux * vy - uy * vx > 0.0,
                at_x,
                at_y,
            );
        } else if cornered {
            b = b.quad_to(x, y, at_x, at_y);
        } else {
            b = b.curve_to(
                x - ux * before * (1.0 - HANDLE),
                y - uy * before * (1.0 - HANDLE),
                x + vx * after * (1.0 - HANDLE),
                y + vy * after * (1.0 - HANDLE),
                at_x,
                at_y,
            );
        }
    }
    b.done()
}

/// How far an end marker of this v12 type shortens the line from the node outline.
pub fn marker_trim(kind: &str, g: &Heads) -> f64 {
    match kind {
        "arrow_point" => g.gap + (g.length - 1.0).max(0.0),
        "arrow_circle" => g.circle_gap + g.circle_size / 2.0,
        "arrow_cross" => g.cross_gap + g.cross_size / 2.0,
        _ => 0.0,
    }
}

/// Where a marker goes: the line meets the outline at (`x`, `y`) heading along (`dx`, `dy`).
pub struct End {
    pub x: f64,
    pub y: f64,
    pub dx: f64,
    pub dy: f64,
}

/// Draws a v12 end marker; `paint` gives its colour as `fill`.
pub fn marker(w: &mut SvgWriter, kind: &str, end: &End, paint: &Attrs, g: &Heads) {
    let End { x, y, dx, dy } = *end;
    match kind {
        "arrow_point" => {
            let tip_x = x - dx * g.gap;
            let tip_y = y - dy * g.gap;
            let base_x = tip_x - dx * g.length;
            let base_y = tip_y - dy * g.length;
            let across_x = -dy * (g.width / 2.0);
            let across_y = dx * (g.width / 2.0);
            let d = PathBuilder::new()
                .move_to(tip_x, tip_y)
                .line_to(base_x + across_x, base_y + across_y)
                .line_to(base_x - across_x, base_y - across_y)
                .close()
                .done();
            let attrs = Attrs::new()
                .with("class", Value::from("marker"))
                .with("d", Value::Str(d))
                .spread(paint)
                .with("stroke", Value::from("none"));
            w.leaf("path", &attrs);
        }
        "arrow_circle" => {
            let r = g.circle_size / 2.0;
            let back = g.circle_gap + r;
            let attrs = Attrs::new()
                .with("class", Value::from("marker"))
                .with("cx", Value::Num(x - dx * back))
                .with("cy", Value::Num(y - dy * back))
                .with("r", Value::Num(r))
                .spread(paint)
                .with("stroke", Value::from("none"));
            w.leaf("circle", &attrs);
        }
        "arrow_cross" => {
            let half = g.cross_size / 2.0;
            let cx = x - dx * (g.cross_gap + half);
            let cy = y - dy * (g.cross_gap + half);
            let ux = (dx - dy) * half;
            let uy = (dy + dx) * half;
            let vx = (dx + dy) * half;
            let vy = (dy - dx) * half;
            let d = PathBuilder::new()
                .move_to(cx - ux, cy - uy)
                .line_to(cx + ux, cy + uy)
                .move_to(cx - vx, cy - vy)
                .line_to(cx + vx, cy + vy)
                .done();
            let attrs = Attrs::new()
                .with("class", Value::from("marker"))
                .with("d", Value::Str(d))
                .with("stroke", paint.get("fill").cloned())
                .with("stroke-width", Value::Num(g.cross_stroke_width));
            w.leaf("path", &attrs);
        }
        _ => {}
    }
}
