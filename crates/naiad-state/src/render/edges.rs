// Ported from @mermaid-js/diagram-state 13.0.0-alpha.2, `src/render/edges.ts`, whose routes
// upstream bases on Pele (https://github.com/obsidianmd/pele) @ 3a2f075.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).

//! Transition paths through a route (S-curves, rounded corners) and the point arrowhead.

use naiad_core::layout::layered::ease;
use naiad_core::layout::{Axis, RoutePoint};
use naiad_core::svg::{Attrs, PathBuilder, SvgWriter, Value};
use naiad_core::theme::Theme;

/// The arrowhead's lengths.
#[derive(Debug, Clone, Copy)]
pub struct Head {
    /// Between the tip and the outline.
    pub gap: f64,
    /// Tip to base.
    pub length: f64,
    /// Across the base.
    pub width: f64,
}

/// Reads the arrowhead variables as numbers.
pub fn arrowhead(theme: &Theme) -> Head {
    Head {
        gap: theme.number("arrowheadGap"),
        length: theme.number("arrowheadLength"),
        width: theme.number("arrowheadWidth"),
    }
}

/// How far the line stops short of the outline: past the gap and under the arrowhead.
pub fn arrow_trim(g: &Head) -> f64 {
    g.gap + (g.length - 1.0).max(0.0)
}

const LEAD: f64 = 6.0;
const RADIUS: f64 = 5.0;
const HANDLE: f64 = 0.62;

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

fn sign_or_one(v: f64) -> f64 {
    let s = sign(v);
    if s == 0.0 { 1.0 } else { s }
}

struct Legs {
    rounded: bool,
    xs: Vec<f64>,
    ys: Vec<f64>,
    axes: Vec<u8>,
    last: usize,
    ux: f64,
    uy: f64,
}

impl Legs {
    fn xi(&self, i: isize) -> f64 {
        if i < 0 {
            f64::NAN
        } else {
            self.xs.get(i as usize).copied().unwrap_or(f64::NAN)
        }
    }

    fn yi(&self, i: isize) -> f64 {
        if i < 0 {
            f64::NAN
        } else {
            self.ys.get(i as usize).copied().unwrap_or(f64::NAN)
        }
    }

    fn x(&self, i: usize) -> f64 {
        self.xi(i as isize)
    }

    fn y(&self, i: usize) -> f64 {
        self.yi(i as isize)
    }

    fn aligned(&self, i: isize) -> bool {
        (self.xi(i) - self.xi(i - 1)).abs() < 0.01 || (self.yi(i) - self.yi(i - 1)).abs() < 0.01
    }

    fn straight(&self, i: isize) -> bool {
        self.rounded || self.aligned(i)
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
        i > 0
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

/// A route's path data, with where and how the line meets the outline.
pub struct RoutePath {
    /// The path data.
    pub d: String,
    /// The end, before the trim.
    pub ex: f64,
    /// The end, before the trim.
    pub ey: f64,
    /// The direction at the end.
    pub edx: f64,
    /// The direction at the end.
    pub edy: f64,
}

/// The path for a route of at least two points, trimmed at its end for an arrowhead.
pub fn route_path(route: &[RoutePoint], rounded: bool, end_trim: f64) -> RoutePath {
    let mut r = Legs {
        rounded,
        xs: route.iter().map(|p| p.x).collect(),
        ys: route.iter().map(|p| p.y).collect(),
        axes: route.iter().map(|p| u8::from(p.axis == Axis::H)).collect(),
        last: route.len().saturating_sub(1),
        ux: 0.0,
        uy: 0.0,
    };
    let last = r.last;
    let al = r.axes[last];
    r.unit(last - 1, last, al);
    let (edx, edy) = (r.ux, r.uy);
    let (ex, ey) = (r.x(last), r.y(last));
    r.xs[last] = ex - edx * end_trim;
    r.ys[last] = ey - edy * end_trim;
    let arrives = if end_trim > 0.0 && (!r.straight(last as isize) || r.turns(last as isize - 1)) {
        LEAD.min(r.along(last, edx, edy) / 4.0)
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
    }
    RoutePath {
        d: draw(&mut r),
        ex,
        ey,
        edx,
        edy,
    }
}

fn draw(r: &mut Legs) -> String {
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
            // A point part of the way along one straight run adds nothing.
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
        if r.rounded {
            before = RADIUS.min(before).min(after);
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
        // A right-angle turn, so the arc's radius is its leg; the sweep follows the turn.
        if r.rounded {
            b = b.arc_to(
                before,
                before,
                0.0,
                false,
                ux * vy - uy * vx > 0.0,
                at_x,
                at_y,
            );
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

/// The point arrowhead for a line meeting the outline at the path's end; `paint` gives its
/// colour as `fill`.
pub fn draw_arrowhead(w: &mut SvgWriter, p: &RoutePath, paint: &Attrs, g: &Head) {
    let tip_x = p.ex - p.edx * g.gap;
    let tip_y = p.ey - p.edy * g.gap;
    let base_x = tip_x - p.edx * g.length;
    let base_y = tip_y - p.edy * g.length;
    let across_x = -p.edy * (g.width / 2.0);
    let across_y = p.edx * (g.width / 2.0);
    let d = PathBuilder::new()
        .move_to(tip_x, tip_y)
        .line_to(base_x + across_x, base_y + across_y)
        .line_to(base_x - across_x, base_y - across_y)
        .close()
        .done();
    let attrs = Attrs::new()
        .with("class", Value::Str("marker".into()))
        .with("d", Value::Str(d))
        .spread(paint)
        .with("stroke", Value::Str("none".into()));
    w.leaf("path", &attrs);
}
