// Ported from mermaid 12.3.0, `src/rendering-util/rendering-elements/lineJump.ts` and the
// `applySwimlaneLineJumps` step of `src/rendering-util/layout-algorithms/swimlanes/
// adjustLayout.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Line hops: where two edges cross, one of them (the horizontal one of an orthogonal pair,
//! else the later one) jumps over the other with a small arc, or leaves a gap.

use crate::edges::marker_offset;
use crate::layout::P;

const ROUNDED_CORNER_RADIUS: f64 = 5.0;
const CORNER_EPSILON: f64 = 1e-5;
const CORNER_JUMP_CLEARANCE: f64 = 2.0;
const MIN_USEFUL_RADIUS_RATIO: f64 = 0.6;
const ENDPOINT_EPSILON: f64 = 1e-6;

/// The radius of a hop.
pub const JUMP_RADIUS: f64 = 6.0;

/// How a hop is drawn (`swimlane.lineHops`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// A half circle over the other edge.
    Arc,
    /// A gap in the line.
    Gap,
}

/// An edge as the hops read it.
#[derive(Debug, Clone)]
pub struct EdgeGeom<'a> {
    /// Its points (`data-points`).
    pub points: &'a [P],
    /// Its curve.
    pub curve: &'a str,
    /// The marker at the start.
    pub arrow_start: &'a str,
    /// The marker at the end.
    pub arrow_end: &'a str,
}

struct Crossing {
    jump: usize,
    seg: usize,
    t: f64,
    point: P,
}

fn segment_intersection(a1: P, a2: P, b1: P, b2: P) -> Option<(P, f64, f64)> {
    let (dxa, dya) = (a2.x - a1.x, a2.y - a1.y);
    let (dxb, dyb) = (b2.x - b1.x, b2.y - b1.y);
    let denom = dxa * dyb - dya * dxb;
    if denom == 0.0 {
        return None;
    }
    let (dx, dy) = (b1.x - a1.x, b1.y - a1.y);
    let ta = (dx * dyb - dy * dxb) / denom;
    let tb = (dx * dya - dy * dxa) / denom;
    // NaN fails every comparison and reaches the point, as in JavaScript.
    if ta <= ENDPOINT_EPSILON
        || ta >= 1.0 - ENDPOINT_EPSILON
        || tb <= ENDPOINT_EPSILON
        || tb >= 1.0 - ENDPOINT_EPSILON
    {
        return None;
    }
    Some((P::new(a1.x + ta * dxa, a1.y + ta * dya), ta, tb))
}

fn is_horizontal(a: P, b: P) -> bool {
    (b.x - a.x).abs() >= (b.y - a.y).abs()
}

struct Corner {
    start: P,
    end: P,
    ctrl: P,
    cut: f64,
}

fn rounded_corner(prev: P, curr: P, next: P, radius: f64) -> Option<Corner> {
    let (dx1, dy1, dx2, dy2) = (
        curr.x - prev.x,
        curr.y - prev.y,
        next.x - curr.x,
        next.y - curr.y,
    );
    let len1 = dx1.hypot(dy1);
    let len2 = dx2.hypot(dy2);
    if len1 < CORNER_EPSILON || len2 < CORNER_EPSILON {
        return None;
    }
    let (nx1, ny1, nx2, ny2) = (dx1 / len1, dy1 / len1, dx2 / len2, dy2 / len2);
    let angle = (nx1 * nx2 + ny1 * ny2).clamp(-1.0, 1.0).acos();
    if angle < CORNER_EPSILON || (std::f64::consts::PI - angle).abs() < CORNER_EPSILON {
        return None;
    }
    let cut = (radius / (angle / 2.0).sin())
        .min(len1 / 2.0)
        .min(len2 / 2.0);
    Some(Corner {
        start: P::new(curr.x - nx1 * cut, curr.y - ny1 * cut),
        end: P::new(curr.x + nx2 * cut, curr.y + ny2 * cut),
        ctrl: curr,
        cut,
    })
}

fn in_rounded_corner(e: &EdgeGeom<'_>, seg: usize, t: f64) -> bool {
    if e.curve != "rounded" {
        return false;
    }
    let pts = e.points;
    let (Some(&a), Some(&b)) = (pts.get(seg), pts.get(seg + 1)) else {
        return false;
    };
    let len = (b.x - a.x).hypot(b.y - a.y);
    let d = t * len;
    let entering = (seg > 0)
        .then(|| rounded_corner(pts[seg - 1], a, b, ROUNDED_CORNER_RADIUS))
        .flatten();
    if entering.is_some_and(|c| d < c.cut) {
        return true;
    }
    let leaving = (seg + 2 < pts.len())
        .then(|| rounded_corner(a, b, pts[seg + 2], ROUNDED_CORNER_RADIUS))
        .flatten();
    leaving.is_some_and(|c| len - d < c.cut)
}

/// `findEdgeIntersections`, with a budget of segment pairs.
fn crossings(edges: &[EdgeGeom<'_>], budget: &mut usize) -> Vec<Crossing> {
    let mut out = Vec::new();
    for (i, a) in edges.iter().enumerate() {
        for (j, b) in edges.iter().enumerate().skip(i + 1) {
            for si in 0..a.points.len().saturating_sub(1) {
                let (a1, a2) = (a.points[si], a.points[si + 1]);
                for sj in 0..b.points.len().saturating_sub(1) {
                    if *budget == 0 {
                        return out;
                    }
                    *budget -= 1;
                    let (b1, b2) = (b.points[sj], b.points[sj + 1]);
                    let Some((point, ta, tb)) = segment_intersection(a1, a2, b1, b2) else {
                        continue;
                    };
                    if in_rounded_corner(a, si, ta) || in_rounded_corner(b, sj, tb) {
                        continue;
                    }
                    let ah = is_horizontal(a1, a2);
                    let bh = is_horizontal(b1, b2);
                    if ah != bh && ah {
                        out.push(Crossing {
                            jump: i,
                            seg: si,
                            t: ta,
                            point,
                        });
                    } else {
                        out.push(Crossing {
                            jump: j,
                            seg: sj,
                            t: tb,
                            point,
                        });
                    }
                }
            }
        }
    }
    out
}

/// `fmt`: rounded to three decimals.
fn fmt(n: f64) -> String {
    naiad_core::jsnum::to_string((n * 1e3).round_ties_even_js() / 1e3)
}

/// `Math.round`.
trait JsRound {
    fn round_ties_even_js(self) -> f64;
}

impl JsRound for f64 {
    fn round_ties_even_js(self) -> f64 {
        // `Math.round` rounds halves up (towards +∞).
        (self + 0.5).floor()
    }
}

fn pt(p: P) -> String {
    format!("{},{}", fmt(p.x), fmt(p.y))
}

fn sweep(a: P, b: P) -> u8 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    if dx.abs() >= dy.abs() {
        u8::from(dx >= 0.0)
    } else {
        u8::from(dy >= 0.0)
    }
}

/// `applyMarkerOffsets` (truthy offsets only).
fn marker_offsets(points: &[P], e: &EdgeGeom<'_>) -> Vec<P> {
    let mut out = points.to_vec();
    if points.len() < 2 {
        return out;
    }
    if let Some(o) = marker_offset(e.arrow_start).filter(|o| *o != 0.0) {
        let (a, b) = (points[0], points[1]);
        let ang = (b.y - a.y).atan2(b.x - a.x);
        out[0] = P::new(a.x + o * ang.cos(), a.y + o * ang.sin());
    }
    if let Some(o) = marker_offset(e.arrow_end).filter(|o| *o != 0.0) {
        let n = points.len();
        let (a, b) = (points[n - 2], points[n - 1]);
        let ang = (b.y - a.y).atan2(b.x - a.x);
        out[n - 1] = P::new(b.x - o * ang.cos(), b.y - o * ang.sin());
    }
    out
}

struct Jump {
    t: f64,
    point: P,
    d: f64,
    r: f64,
}

/// `rewriteEdgePath`.
fn rewrite(e: &EdgeGeom<'_>, jumps: &[&Crossing], style: Style) -> String {
    if e.points.len() < 2 {
        return String::new();
    }
    let points = marker_offsets(e.points, e);
    let rounded = e.curve == "rounded";
    let n = points.len();
    let seg_len = |i: usize| {
        let (a, b) = (points[i], points[i + 1]);
        (b.x - a.x).hypot(b.y - a.y)
    };
    let mut parts = vec![format!("M{}", pt(points[0]))];
    for i in 0..n - 1 {
        let (a, b) = (points[i], points[i + 1]);
        let len = seg_len(i);
        let (ux, uy) = if len == 0.0 {
            (0.0, 0.0)
        } else {
            ((b.x - a.x) / len, (b.y - a.y) / len)
        };
        let flag = sweep(a, b);
        let mut consumed = 0.0;
        if rounded
            && i > 0
            && let Some(c) = rounded_corner(
                points[i - 1],
                points[i],
                *points.get(i + 1).unwrap_or(&points[i]),
                ROUNDED_CORNER_RADIUS,
            )
        {
            consumed = c.cut;
        }
        let mut stop = len;
        let mut upcoming = None;
        if rounded && i < n - 2 {
            upcoming = rounded_corner(
                points[i],
                points[i + 1],
                *points.get(i + 2).unwrap_or(&points[i + 1]),
                ROUNDED_CORNER_RADIUS,
            );
            if let Some(c) = &upcoming {
                stop = len - c.cut;
            }
        }
        let min_useful = JUMP_RADIUS * MIN_USEFUL_RADIUS_RATIO;
        let mut seg: Vec<Jump> = jumps
            .iter()
            .filter(|j| j.seg == i)
            .map(|j| Jump {
                t: j.t,
                point: j.point,
                d: j.t * len,
                r: JUMP_RADIUS,
            })
            .collect();
        // A stable sort, as `Array.prototype.sort`.
        seg.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
        let mut seg: Vec<Jump> = seg
            .into_iter()
            .filter_map(|mut j| {
                let room = (j.d - consumed).min(stop - j.d) - CORNER_JUMP_CLEARANCE;
                j.r = j.r.min(room);
                (j.r >= min_useful).then_some(j)
            })
            .collect();
        for k in 0..seg.len().saturating_sub(1) {
            let gap = seg[k + 1].d - seg[k].d;
            if seg[k].r + seg[k + 1].r > gap {
                let half = gap / 2.0;
                seg[k].r = seg[k].r.min(half);
                seg[k + 1].r = seg[k + 1].r.min(half);
            }
        }
        for j in &seg {
            if j.r < min_useful {
                continue;
            }
            let pre = P::new(j.point.x - ux * j.r, j.point.y - uy * j.r);
            let post = P::new(j.point.x + ux * j.r, j.point.y + uy * j.r);
            parts.push(format!("L{}", pt(pre)));
            match style {
                Style::Arc => parts.push(format!(
                    "A{},{} 0 0 {flag} {}",
                    fmt(j.r),
                    fmt(j.r),
                    pt(post)
                )),
                Style::Gap => parts.push(format!("M{}", pt(post))),
            }
        }
        match upcoming {
            Some(c) if rounded => {
                parts.push(format!("L{},{}", fmt(c.start.x), fmt(c.start.y)));
                parts.push(format!(
                    "Q{},{} {},{}",
                    fmt(c.ctrl.x),
                    fmt(c.ctrl.y),
                    fmt(c.end.x),
                    fmt(c.end.y)
                ));
            }
            _ => parts.push(format!("L{}", pt(b))),
        }
    }
    parts.join(" ")
}

/// `curveSupportsLineHops`.
fn supports_hops(curve: &str) -> bool {
    matches!(
        curve,
        "linear" | "rounded" | "step" | "stepBefore" | "stepAfter"
    )
}

/// The most segment pairs the hops compare (each edge's segments with every later edge's).
pub const PAIR_BUDGET: usize = 4_000_000;

/// `applyLineJumpsToSvg`: the new path of each edge that hops (by index into `edges`).
pub fn apply(edges: &[EdgeGeom<'_>], style: Style) -> Vec<(usize, String)> {
    let mut budget = PAIR_BUDGET;
    let found = crossings(edges, &mut budget);
    let mut out = Vec::new();
    for (i, e) in edges.iter().enumerate() {
        let jumps: Vec<&Crossing> = found.iter().filter(|c| c.jump == i).collect();
        if jumps.is_empty() || !supports_hops(e.curve) {
            continue;
        }
        out.push((i, rewrite(e, &jumps, style)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hops_the_horizontal_edge_of_a_crossing() {
        let a = [P::new(0.0, 50.0), P::new(100.0, 50.0)];
        let b = [P::new(50.0, 0.0), P::new(50.0, 100.0)];
        let geom = |p: &'static [P]| EdgeGeom {
            points: p,
            curve: "rounded",
            arrow_start: "none",
            arrow_end: "none",
        };
        let a: &'static [P] = Box::leak(Box::new(a));
        let b: &'static [P] = Box::leak(Box::new(b));
        let out = apply(&[geom(b), geom(a)], Style::Arc);
        assert_eq!(
            out,
            vec![(1, "M0,50 L44,50 A6,6 0 0 1 56,50 L100,50".to_owned())]
        );
        let out = apply(&[geom(b), geom(a)], Style::Gap);
        assert_eq!(out[0].1, "M0,50 L44,50 M56,50 L100,50");
    }

    #[test]
    fn rounds_as_math_round() {
        assert_eq!(fmt(1.0005), "1.001");
        assert_eq!(fmt(-1.0005), "-1");
        assert_eq!(fmt(2.5), "2.5");
    }
}
