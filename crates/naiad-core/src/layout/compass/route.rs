// Ported from @mermaid-js/core 13.0.0-alpha.3, `src/layout/compass/route.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `compass`'s orthogonal routes between two ports, the bucketed rect index labels are placed
//! with, and the search for a spot a label is clear of every node.

use std::collections::HashMap;

use super::metrics::METRICS as M;
use crate::jsnum;
use crate::layout::{Axis, RoutePoint};

/// An axis-aligned rect, by its corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    /// Left.
    pub x0: f64,
    /// Top.
    pub y0: f64,
    /// Right.
    pub x1: f64,
    /// Bottom.
    pub y1: f64,
}

/// Whether two rects overlap (touching is not overlapping).
pub fn hits(a: &Rect, b: &Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

const OFFSET: i64 = 1 << 25;
const SPAN: i64 = 1 << 26;
/// Rects spanning more buckets than this are kept in a list and compared one by one (upstream
/// buckets every rect; the answers are the same).
const MAX_BUCKETS: f64 = 4096.0;

/// Rects bucketed by a uniform grid of `cell`-sized squares; each rect has an owner (an edge
/// index, or -1) that a query may skip.
pub struct Space {
    cell: f64,
    rects: Vec<Rect>,
    owners: Vec<i64>,
    buckets: HashMap<i64, Vec<usize>>,
    large: Vec<usize>,
}

impl Space {
    /// An empty index with buckets `cell` across (1 when `cell` is no positive finite number).
    pub fn new(cell: f64) -> Space {
        Space {
            cell: if cell > 0.0 && cell.is_finite() {
                cell
            } else {
                1.0
            },
            rects: Vec::new(),
            owners: Vec::new(),
            buckets: HashMap::new(),
            large: Vec::new(),
        }
    }

    /// The buckets `r` spans, or `None` when they are too many to visit.
    fn span(&self, r: &Rect) -> Option<(i64, i64, i64, i64)> {
        let c = self.cell;
        let s = [
            (r.x0 / c).floor(),
            (r.y0 / c).floor(),
            (r.x1 / c).floor(),
            (r.y1 / c).floor(),
        ];
        if s.iter().any(|v| !v.is_finite() || v.abs() >= OFFSET as f64)
            || (s[2] - s[0] + 1.0).max(0.0) * (s[3] - s[1] + 1.0).max(0.0) > MAX_BUCKETS
        {
            return None;
        }
        Some((s[0] as i64, s[1] as i64, s[2] as i64, s[3] as i64))
    }

    /// Adds `r`, owned by `owner`.
    pub fn add(&mut self, r: Rect, owner: i64) {
        let k = self.rects.len();
        self.rects.push(r);
        self.owners.push(owner);
        let Some((cx0, cy0, cx1, cy1)) = self.span(&r) else {
            self.large.push(k);
            return;
        };
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                self.buckets
                    .entry((cx + OFFSET) * SPAN + cy + OFFSET)
                    .or_default()
                    .push(k);
            }
        }
    }

    /// The first-added rect `r` overlaps, other than those owned by `skip`.
    pub fn hit(&self, r: &Rect, skip: i64) -> Option<Rect> {
        self.hit_by(r, |o| o == skip)
    }

    /// The first-added rect `r` overlaps, other than those whose owner `skips` says to skip.
    pub fn hit_by(&self, r: &Rect, skips: impl Fn(i64) -> bool) -> Option<Rect> {
        let ok = |k: usize| !skips(self.owners[k]) && hits(&self.rects[k], r);
        let mut best: Option<usize> = None;
        let mut consider = |k: usize| {
            if best.is_none_or(|b| k < b) && ok(k) {
                best = Some(k);
            }
        };
        match self.span(r) {
            Some((cx0, cy0, cx1, cy1)) => {
                for cx in cx0..=cx1 {
                    for cy in cy0..=cy1 {
                        if let Some(list) = self.buckets.get(&((cx + OFFSET) * SPAN + cy + OFFSET))
                        {
                            for &k in list {
                                consider(k);
                            }
                        }
                    }
                }
                for &k in &self.large {
                    consider(k);
                }
            }
            None => {
                for k in 0..self.rects.len() {
                    consider(k);
                }
            }
        }
        best.map(|k| self.rects[k])
    }
}

/// An edge end: where it meets its side, the side's outward normal, and the box it is on.
#[derive(Clone, Copy, Debug)]
pub struct Port {
    /// The end's x.
    pub x: f64,
    /// The end's y.
    pub y: f64,
    /// The side's normal across.
    pub dx: f64,
    /// The side's normal down.
    pub dy: f64,
    /// The box's left.
    pub x0: f64,
    /// The box's top.
    pub y0: f64,
    /// The box's right.
    pub x1: f64,
    /// The box's bottom.
    pub y1: f64,
}

impl Port {
    /// The box the end is on.
    pub fn rect(&self) -> Rect {
        Rect {
            x0: self.x0,
            y0: self.y0,
            x1: self.x1,
            y1: self.y1,
        }
    }
}

/// Perpendicular sides: one bend when the corner is ahead of both ends, else out and back.
fn turn(s: &Port, e: &Port) -> Vec<f64> {
    let stub = M.stub;
    let cx = if s.dx != 0.0 { e.x } else { s.x };
    let cy = if s.dx != 0.0 { s.y } else { e.y };
    if (cx - s.x) * s.dx + (cy - s.y) * s.dy > 0.0 && (cx - e.x) * e.dx + (cy - e.y) * e.dy > 0.0 {
        return vec![s.x, s.y, cx, cy, e.x, e.y];
    }
    let s1x = s.x + s.dx * stub;
    let s1y = s.y + s.dy * stub;
    let e1x = e.x + e.dx * stub;
    let e1y = e.y + e.dy * stub;
    if s.dx != 0.0 {
        vec![s.x, s.y, s1x, s1y, s1x, e1y, e1x, e1y, e.x, e.y]
    } else {
        vec![s.x, s.y, s1x, s1y, e1x, s1y, e1x, e1y, e.x, e.y]
    }
}

/// Facing sides with the target ahead: straight, or a turn midway between the two boxes.
fn facing(s: &Port, e: &Port, offset: f64) -> Vec<f64> {
    if offset.abs() < 0.5 {
        return vec![s.x, s.y, e.x, e.y];
    }
    if s.dx != 0.0 {
        let lo = if s.dx > 0.0 { s.x1 } else { e.x1 };
        let hi = if s.dx > 0.0 { e.x0 } else { s.x0 };
        let mx = if lo < hi {
            (lo + hi) / 2.0
        } else {
            (s.x + e.x) / 2.0
        };
        return vec![s.x, s.y, mx, s.y, mx, e.y, e.x, e.y];
    }
    let lo = if s.dy > 0.0 { s.y1 } else { e.y1 };
    let hi = if s.dy > 0.0 { e.y0 } else { s.y0 };
    let my = if lo < hi {
        (lo + hi) / 2.0
    } else {
        (s.y + e.y) / 2.0
    };
    vec![s.x, s.y, s.x, my, e.x, my, e.x, e.y]
}

/// Like sides, offset: out past the further end and back.
fn alike(s: &Port, e: &Port) -> Vec<f64> {
    let stub = M.stub;
    if s.dx != 0.0 {
        let x = if s.dx > 0.0 {
            jsnum::max(s.x, e.x) + stub
        } else {
            jsnum::min(s.x, e.x) - stub
        };
        return vec![s.x, s.y, x, s.y, x, e.y, e.x, e.y];
    }
    let y = if s.dy > 0.0 {
        s.y.max(e.y) + stub
    } else {
        s.y.min(e.y) - stub
    };
    vec![s.x, s.y, s.x, y, e.x, y, e.x, e.y]
}

/// A lane between two boxes along one axis, or past both when they overlap on it.
fn lane(a0: f64, a1: f64, b0: f64, b1: f64) -> f64 {
    let stub = M.stub;
    if a1 + stub <= b0 {
        return (a1 + b0) / 2.0;
    }
    if b1 + stub <= a0 {
        return (b1 + a0) / 2.0;
    }
    jsnum::max(a1, b1) + stub
}

/// The straight way is blocked by one of the two nodes: go between them, or around both.
fn around(s: &Port, e: &Port) -> Vec<f64> {
    let stub = M.stub;
    let s1x = s.x + s.dx * stub;
    let s1y = s.y + s.dy * stub;
    let e1x = e.x + e.dx * stub;
    let e1y = e.y + e.dy * stub;
    if s.dx != 0.0 {
        let y = lane(s.y0, s.y1, e.y0, e.y1);
        return vec![s.x, s.y, s1x, s.y, s1x, y, e1x, y, e1x, e.y, e.x, e.y];
    }
    let x = lane(s.x0, s.x1, e.x0, e.x1);
    vec![s.x, s.y, s.x, s1y, x, s1y, x, e1y, e.x, e1y, e.x, e.y]
}

/// An orthogonal route from one port to another, each left along its side's normal, as a flat
/// `[x, y, …]` list.
pub fn route(s: &Port, e: &Port) -> Vec<f64> {
    if s.dx * e.dx + s.dy * e.dy == 0.0 {
        return turn(s, e);
    }
    let offset = if s.dx != 0.0 { e.y - s.y } else { e.x - s.x };
    if s.dx == -e.dx && s.dy == -e.dy {
        if (e.x - s.x) * s.dx + (e.y - s.y) * s.dy > 0.0 {
            return facing(s, e, offset);
        }
    } else if offset.abs() >= 1.0 {
        return alike(s, e);
    }
    around(s, e)
}

/// Drops repeated points and joins runs that continue in a straight line.
pub fn simplify(p: &[f64]) -> Vec<f64> {
    let mut out = vec![p[0], p[1]];
    let mut i = 2;
    while i < p.len() {
        let x = p[i];
        let y = p[i + 1];
        i += 2;
        let n = out.len();
        let same_x = (x - out[n - 2]).abs() < 0.01;
        let same_y = (y - out[n - 1]).abs() < 0.01;
        if same_x && same_y {
            continue;
        }
        if n >= 4
            && ((same_x && (out[n - 4] - out[n - 2]).abs() < 0.01)
                || (same_y && (out[n - 3] - out[n - 1]).abs() < 0.01))
        {
            out[n - 2] = x;
            out[n - 1] = y;
        } else {
            out.push(x);
            out.push(y);
        }
    }
    out
}

/// Flat `[x, y, …]` to route points, each with the axis the route runs into it along.
pub fn to_route(p: &[f64]) -> Vec<RoutePoint> {
    let mut out = Vec::with_capacity(p.len() / 2);
    let mut i = 0;
    while i < p.len() {
        let j = if i == 0 { 2 } else { i };
        let flat = (p[j - 1] - p[j + 1]).abs() < 0.01 && (p[j - 2] - p[j]).abs() >= 0.01;
        out.push(RoutePoint {
            x: p[i],
            y: p[i + 1],
            axis: if flat { Axis::H } else { Axis::V },
        });
        i += 2;
    }
    out
}

/// Which way, -1 or 1, `v` lies from the middle of `lo`..`hi`.
fn away(v: f64, lo: f64, hi: f64) -> f64 {
    if v >= (lo + hi) / 2.0 { 1.0 } else { -1.0 }
}

fn label_box(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect {
        x0: x - w / 2.0,
        y0: y - h / 2.0,
        x1: x + w / 2.0,
        y1: y + h / 2.0,
    }
}

/// Where a `w` × `h` label centred at `at` sits clear of every node: `at` itself when it is
/// clear, else the first clear spot at the middle, quarters or eighths of a run (longest run
/// first), on the line or beside it, else `at` pushed across its run past each node it lands on.
pub fn clear_spot(
    points: &[f64],
    at: (f64, f64),
    (w, h): (f64, f64),
    upright: bool,
    nodes: &Space,
) -> (f64, f64) {
    let hit = |p: (f64, f64)| nodes.hit(&label_box(p.0, p.1, w, h), -2);
    if hit(at).is_none() {
        return at;
    }
    let mut runs = Vec::new();
    let mut i = 0;
    while i + 3 < points.len() {
        runs.push(i);
        i += 2;
    }
    let length =
        |i: usize| (points[i] - points[i + 2]).abs() + (points[i + 1] - points[i + 3]).abs();
    // Longest first, then in order (`length(b) - length(a) || a - b`).
    jsnum::sort_by(&mut runs, |&a, &b| {
        jsnum::cmp(length(b) - length(a)).then(a.cmp(&b))
    });
    for &i in &runs {
        if let Some(spot) = run_spot(points, i, (w, h), &hit) {
            return spot;
        }
    }
    let mut p = at;
    let Some(first) = hit(p) else {
        return p;
    };
    let dir = if upright {
        away(p.0, first.x0, first.x1)
    } else {
        away(p.1, first.y0, first.y1)
    };
    let clear = M.label_clear;
    // Each step moves past a node further along; a bound keeps a NaN from looping.
    let mut steps = 0;
    while let Some(n) = hit(p) {
        if upright {
            p.0 = if dir > 0.0 {
                n.x1 + w / 2.0 + clear
            } else {
                n.x0 - w / 2.0 - clear
            };
        } else {
            p.1 = if dir > 0.0 {
                n.y1 + h / 2.0 + clear
            } else {
                n.y0 - h / 2.0 - clear
            };
        }
        steps += 1;
        if steps > nodes.rects.len() + 1 {
            break;
        }
    }
    p
}

/// The first clear spot on run `i` or beside it, at its middle, quarters or eighths.
fn run_spot(
    points: &[f64],
    i: usize,
    (w, h): (f64, f64),
    hit: &dyn Fn((f64, f64)) -> Option<Rect>,
) -> Option<(f64, f64)> {
    let vertical = (points[i] - points[i + 2]).abs() < 0.01;
    let off = (if vertical { w } else { h }) / 2.0 + M.label_clear;
    for t in [0.5, 0.25, 0.75, 0.125, 0.875] {
        let px = points[i] + (points[i + 2] - points[i]) * t;
        let py = points[i + 1] + (points[i + 3] - points[i + 1]) * t;
        for side in [0.0, 1.0, -1.0] {
            let p = if vertical {
                (px + side * off, py)
            } else {
                (px, py + side * off)
            };
            if hit(p).is_none() {
                return Some(p);
            }
        }
    }
    None
}

/// The box a run from point `k` to point `k + 1` of `p` covers (flat: no height or no width).
fn run_box(p: &[f64], k: usize) -> Rect {
    let (x0, x1) = if p[2 * k] < p[2 * k + 2] {
        (p[2 * k], p[2 * k + 2])
    } else {
        (p[2 * k + 2], p[2 * k])
    };
    let (y0, y1) = if p[2 * k + 1] < p[2 * k + 3] {
        (p[2 * k + 1], p[2 * k + 3])
    } else {
        (p[2 * k + 3], p[2 * k + 1])
    };
    Rect { x0, y0, x1, y1 }
}

/// Which way run `k` of `p` goes along its axis: 1, -1, or 0 when it has no length.
fn run_way(p: &[f64], k: usize) -> f64 {
    let v = p[2 * k + 2] - p[2 * k] + p[2 * k + 3] - p[2 * k + 1];
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// `p` (simplified route points) with each inner run that `blocked` says crosses a node slid
/// across its direction until it is clear: half a cell gap past the node, or a stub past it, on
/// the nearer side first (#767). The runs on either side stretch with it; a slide is kept only
/// when they stay clear and keep their direction. A route with fewer than two bends is returned
/// as it is (D507 keeps v12's look for those), and so is a run no slide clears. `None` when
/// nothing moved.
pub fn detour(p: &[f64], blocked: impl Fn(&Rect) -> Option<Rect>) -> Option<Vec<f64>> {
    let n = p.len() / 2;
    if n < 4 {
        return None;
    }
    let mut out: Option<Vec<f64>> = None;
    for k in 1..=n - 3 {
        let cur = out.as_deref().unwrap_or(p);
        if let Some(b) = blocked(&run_box(cur, k))
            && let Some(q) = slid(cur, k, &b, &blocked)
        {
            out = Some(q);
        }
    }
    out
}

/// `p` with run `k` slid off the node box `b`, or `None` when no slide keeps it clear.
fn slid(
    p: &[f64],
    k: usize,
    b: &Rect,
    blocked: &impl Fn(&Rect) -> Option<Rect>,
) -> Option<Vec<f64>> {
    let flat = (p[2 * k + 1] - p[2 * k + 3]).abs() < 0.01;
    // The coordinate that slides: y for a flat run, x for an upright one.
    let c = usize::from(flat);
    let at = p[2 * k + c];
    let (lo, hi) = if flat { (b.y0, b.y1) } else { (b.x0, b.x1) };
    let mut tries = [hi + M.gap / 2.0, lo - M.gap / 2.0, hi + M.stub, lo - M.stub];
    // Stable, as JavaScript's sort.
    tries.sort_by(|u, v| {
        ((u - at).abs() - (v - at).abs())
            .partial_cmp(&0.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for v in tries {
        let mut q = p.to_vec();
        q[2 * k + c] = v;
        q[2 * k + 2 + c] = v;
        let clear = [k - 1, k, k + 1]
            .iter()
            .all(|&j| blocked(&run_box(&q, j)).is_none());
        let kept = [k - 1, k + 1]
            .iter()
            .all(|&j| run_way(&q, j) == run_way(p, j));
        if clear && kept {
            return Some(q);
        }
    }
    None
}
