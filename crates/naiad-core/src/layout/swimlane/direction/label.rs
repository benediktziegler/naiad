// Ported from mermaid 12.3.0,
// `src/rendering-util/layout-algorithms/swimlanes/direction/labelAnchoring.ts`, with
// @mermaid-js/core 13.0.0's changes (bend clearance, straight joins, sampled label positions).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `anchorLabelsToPolyline`: puts each edge's label node on a segment of its route.

use std::cmp::Ordering;

use crate::jsnum;

use super::super::edge_routing;
use super::super::lanes::LaneModel;
use super::super::phases::js_sort;
use super::super::{LEdge, LNode, P, Rect};
use super::NodeMap;
use super::geometry::{
    dedupe, inflate, rect_contains_rect, rect_from_center_size, rect_of_node, rects_overlap,
    segment_overlaps_rect,
};

const EPS: f64 = 1e-3;
const MARKER_CLEARANCE_LENGTH: f64 = 10.0;
const MARKER_CLEARANCE_HALF_WIDTH: f64 = 7.0;
const LABEL_PLACEMENT_BUFFER: f64 = 3.0;
const LABEL_LANE_MARGIN: f64 = 1.0;
const LABEL_ENDPOINT_CLEARANCE: f64 = 12.0;
const ALONG_SEGMENT_TS: [f64; 9] = [0.5, 0.25, 0.75, 0.05, 0.95, 0.15, 0.85, 0.1, 0.9];
/// The fractions of a leg a label is sampled at once the fixed positions miss: middle first.
const RANGE_TS: [f64; 5] = [0.5, 0.25, 0.75, 0.1, 0.9];
/// The fractions a label is tried at when the middle of a leg is taken: its middle, then ends.
const OFF_MIDDLE: [f64; 3] = [0.5, 0.0, 1.0];
/// Bend clearance around a rounded corner: `drawRoute` uses a circular arc of tangent length
/// `CORNER_RADIUS` (5 px), and `CORNER_RADIUS * sqrt(2)` (~7.07 px) is v12's bend-clearance
/// margin kept for parity.
const LABEL_BEND_CLEARANCE: f64 = edge_routing::CORNER_RADIUS * std::f64::consts::SQRT_2;

/// Whether `b` lies on a straight run from `a` to `c`: the line neither turns there nor doubles
/// back.
fn is_straight_join(a: P, b: P, c: P) -> bool {
    let first = (b.x - a.x, b.y - a.y);
    let second = (c.x - b.x, c.y - b.y);
    // The cross product over the chord is how far `b` lies off the line from `a` to `c`.
    let chord = jsnum::hypot(c.x - a.x, c.y - a.y);
    first.0 * second.0 + first.1 * second.1 > 0.0
        && (first.0 * second.1 - first.1 * second.0).abs() < EPS * chord
}

/// The route without consecutive duplicates or straight-through joins, so each segment ends at
/// a bend.
fn without_straight_joins(route: &[P]) -> Vec<P> {
    let points = dedupe(route, EPS);
    (0..points.len())
        .filter(|&i| {
            i == 0
                || i + 1 == points.len()
                || !is_straight_join(points[i - 1], points[i], points[i + 1])
        })
        .map(|i| points[i])
        .collect()
}

fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

fn marker_clearance_rect(pts: &[P], at_start: bool) -> Option<Rect> {
    if pts.len() < 2 {
        return None;
    }
    let (tip, inner) = if at_start {
        (pts[0], pts[1])
    } else {
        (pts[pts.len() - 1], pts[pts.len() - 2])
    };
    let (dx, dy) = (inner.x - tip.x, inner.y - tip.y);
    if dx.abs() + dy.abs() < EPS {
        return None;
    }
    if dy.abs() <= EPS {
        let x2 = tip.x + sign(dx) * MARKER_CLEARANCE_LENGTH;
        return Some(Rect {
            left: jsnum::min(tip.x, x2),
            right: jsnum::max(tip.x, x2),
            top: tip.y - MARKER_CLEARANCE_HALF_WIDTH,
            bottom: tip.y + MARKER_CLEARANCE_HALF_WIDTH,
        });
    }
    if dx.abs() <= EPS {
        let y2 = tip.y + sign(dy) * MARKER_CLEARANCE_LENGTH;
        return Some(Rect {
            left: tip.x - MARKER_CLEARANCE_HALF_WIDTH,
            right: tip.x + MARKER_CLEARANCE_HALF_WIDTH,
            top: jsnum::min(tip.y, y2),
            bottom: jsnum::max(tip.y, y2),
        });
    }
    Some(Rect {
        left: jsnum::min(tip.x, inner.x),
        right: jsnum::max(tip.x, inner.x),
        top: jsnum::min(tip.y, inner.y),
        bottom: jsnum::max(tip.y, inner.y),
    })
}

fn normalize(r: Rect) -> Rect {
    Rect {
        left: jsnum::min(r.left, r.right),
        right: jsnum::max(r.left, r.right),
        top: jsnum::min(r.top, r.bottom),
        bottom: jsnum::max(r.top, r.bottom),
    }
}

fn overlaps_own_marker(rect: &Rect, pts: &[P]) -> bool {
    let visible = dedupe(pts, EPS);
    [
        marker_clearance_rect(&visible, true),
        marker_clearance_rect(&visible, false),
    ]
    .into_iter()
    .flatten()
    .any(|m| rects_overlap(rect, &normalize(m)))
}

#[derive(Debug, Clone, Copy)]
struct Cand {
    pos: usize,
    idx: usize,
    length: f64,
    horizontal: bool,
    mid: P,
}

/// `anchorLabelsToPolyline`.
pub fn anchor_labels_to_polyline(edges: &[LEdge], nodes: &mut [LNode], map: &NodeMap) {
    let mut all_segments: Vec<(&str, P, P)> = Vec::new();
    for other in edges {
        if other.is_layout_only {
            continue;
        }
        let Some(pts) = other.points.as_deref() else {
            continue;
        };
        for w in pts.windows(2) {
            all_segments.push((&other.id, w[0], w[1]));
        }
    }
    let values: Vec<LNode> = map.values().map(|i| nodes[i].clone()).collect();
    let lane_model = LaneModel::build(&values);
    let mut foreign: Vec<(String, Rect)> = Vec::new();
    let mut lanes: Vec<(String, Rect)> = Vec::new();
    for n in &values {
        if lane_model.is_lane(&n.id) {
            if let Some(r) = rect_of_node(n) {
                lanes.push((n.id.clone(), r));
            }
            continue;
        }
        if n.is_group || n.is_edge_label {
            continue;
        }
        if let Some(r) = rect_of_node(n) {
            foreign.push((n.id.clone(), r));
        }
    }
    let overlaps_foreign_node = |label_id: &str, rect: &Rect| {
        let b = inflate(rect, LABEL_PLACEMENT_BUFFER);
        foreign
            .iter()
            .any(|(id, r)| id != label_id && rects_overlap(&b, r))
    };
    let overlaps_foreign_edge = |edge_id: &str, rect: &Rect| {
        let b = inflate(rect, LABEL_PLACEMENT_BUFFER);
        all_segments
            .iter()
            .any(|(id, p1, p2)| *id != edge_id && segment_overlaps_rect(*p1, *p2, &b, 0.0))
    };
    let containing_lane = |rect: &Rect| {
        lanes
            .iter()
            .find(|(_, lr)| rect_contains_rect(lr, rect))
            .map(|(id, _)| id.clone())
    };
    let mut placed: Vec<(String, Rect)> = Vec::new();

    for edge in edges {
        if edge.is_layout_only {
            continue;
        }
        let Some(label_id) = edge.label_node_id.as_deref() else {
            continue;
        };
        let Some(li) = map.get(label_id) else {
            continue;
        };
        let Some(route) = edge.points.as_deref() else {
            continue;
        };
        let pts_owned = without_straight_joins(route);
        let pts = pts_owned.as_slice();
        if pts.len() < 2 {
            continue;
        }
        let lw = nodes[li].width.unwrap_or(0.0);
        let lh = nodes[li].height.unwrap_or(0.0);
        if lw <= 0.0 || lh <= 0.0 {
            continue;
        }
        let mut segs: Vec<Cand> = Vec::new();
        for i in 0..pts.len() - 1 {
            let (a, b) = (pts[i], pts[i + 1]);
            let (dx, dy) = ((a.x - b.x).abs(), (a.y - b.y).abs());
            if dx < EPS && dy < EPS {
                continue;
            }
            if dx >= EPS && dy >= EPS {
                continue;
            }
            segs.push(Cand {
                pos: segs.len(),
                idx: i,
                length: dx + dy,
                horizontal: dx >= EPS,
                mid: P::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0),
            });
        }
        if segs.is_empty() {
            continue;
        }
        let middle: Vec<Cand> = if segs.len() >= 3 {
            segs[1..segs.len() - 1].to_vec()
        } else {
            segs.clone()
        };
        let pool_base = if middle.is_empty() {
            segs.clone()
        } else {
            middle
        };
        let long_horizontal = lw >= lh;
        let rank = |pool: &[Cand]| -> Vec<Cand> {
            let mut v = pool.to_vec();
            js_sort(&mut v, |a, b| {
                let (al, bl) = (
                    a.horizontal == long_horizontal,
                    b.horizontal == long_horizontal,
                );
                if al != bl {
                    return if al {
                        Ordering::Less
                    } else {
                        Ordering::Greater
                    };
                }
                let af = a.length >= (if a.horizontal { lw } else { lh }) + 2.0;
                let bf = b.length >= (if b.horizontal { lw } else { lh }) + 2.0;
                if af != bf {
                    return if af {
                        Ordering::Less
                    } else {
                        Ordering::Greater
                    };
                }
                jsnum::cmp(b.length - a.length)
            });
            v
        };
        let first_pos = 0;
        let last_pos = segs.len() - 1;
        let at_t = |s: &Cand, t: f64| {
            let (a, b) = (pts[s.idx], pts[s.idx + 1]);
            P::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
        };
        let inside_inclusive = |p: P, r: &Rect| {
            p.x >= r.left - EPS
                && p.x <= r.right + EPS
                && p.y >= r.top - EPS
                && p.y <= r.bottom + EPS
        };
        let placement = |anchor: P| -> Option<(String, P, Rect)> {
            let centered = rect_from_center_size(anchor.x, anchor.y, lw, lh);
            if let Some(l) = containing_lane(&centered) {
                return Some((l, anchor, centered));
            }
            let (lane_id, lr) = lanes.iter().find(|(_, r)| inside_inclusive(anchor, r))?;
            let min_x = lr.left + lw / 2.0 + LABEL_LANE_MARGIN;
            let max_x = lr.right - lw / 2.0 - LABEL_LANE_MARGIN;
            let min_y = lr.top + lh / 2.0 + LABEL_LANE_MARGIN;
            let max_y = lr.bottom - lh / 2.0 - LABEL_LANE_MARGIN;
            if min_x > max_x || min_y > max_y {
                return None;
            }
            let clamped = P::new(
                jsnum::min(max_x, jsnum::max(min_x, anchor.x)),
                jsnum::min(max_y, jsnum::max(min_y, anchor.y)),
            );
            let cr = rect_from_center_size(clamped.x, clamped.y, lw, lh);
            inside_inclusive(anchor, &cr).then(|| (lane_id.clone(), clamped, cr))
        };
        let label_half = |s: &Cand| if s.horizontal { lw / 2.0 } else { lh / 2.0 };
        let distance = |s: &Cand, anchor: P, e: P| {
            if s.horizontal {
                (anchor.x - e.x).abs()
            } else {
                (anchor.y - e.y).abs()
            }
        };
        // A label keeps its box off the bends at either end of its segment, where the line turns.
        let clears_bends = |s: &Cand, anchor: P| {
            let bends = [
                (s.pos != first_pos).then(|| pts[s.idx]),
                (s.pos != last_pos).then(|| pts[s.idx + 1]),
            ];
            bends
                .into_iter()
                .flatten()
                .all(|bend| distance(s, anchor, bend) + EPS >= label_half(s) + LABEL_BEND_CLEARANCE)
        };
        let clears_endpoints = |s: &Cand, anchor: P| {
            let required = label_half(s) + LABEL_ENDPOINT_CLEARANCE;
            if s.pos == first_pos && distance(s, anchor, pts[s.idx]) + EPS < required {
                return false;
            }
            if s.pos == last_pos && distance(s, anchor, pts[s.idx + 1]) + EPS < required {
                return false;
            }
            clears_bends(s, anchor)
        };
        // Where along a leg the label clears both ends: the fixed positions can all miss a narrow
        // range, so the range itself is sampled. `end_clearance` is what the box keeps from a
        // route end; a bend always gets its own.
        let clear_range_ts = |s: &Cand, end_clearance: f64, fractions: &[f64]| -> Vec<f64> {
            if fractions.is_empty() {
                return Vec::new();
            }
            let bend_clearance = label_half(s) + LABEL_BEND_CLEARANCE;
            let low = (if s.pos == first_pos {
                end_clearance
            } else {
                bend_clearance
            }) / s.length;
            let high = 1.0
                - (if s.pos == last_pos {
                    end_clearance
                } else {
                    bend_clearance
                }) / s.length;
            if low > high + EPS {
                return Vec::new();
            }
            if high - low <= EPS {
                return vec![(low + high) / 2.0];
            }
            fractions.iter().map(|f| low + (high - low) * f).collect()
        };
        let overlaps_placed = |placed: &[(String, Rect)], rect: &Rect| {
            placed
                .iter()
                .any(|(id, r)| id != label_id && rects_overlap(rect, r))
        };
        // The first place along `s` at one of `ts` that the label clears.
        let try_segment =
            |placed: &[(String, Rect)], s: &Cand, ts: &[f64]| -> Option<(String, P)> {
                for &t in ts {
                    let Some((lane, a, rect)) = placement(at_t(s, t)) else {
                        continue;
                    };
                    if !clears_endpoints(s, a)
                        || overlaps_own_marker(&rect, pts)
                        || overlaps_placed(placed, &rect)
                    {
                        continue;
                    }
                    if !(overlaps_foreign_node(label_id, &rect)
                        || overlaps_foreign_edge(&edge.id, &rect))
                    {
                        return Some((lane, a));
                    }
                }
                None
            };
        let try_pool = |placed: &[(String, Rect)], pool: &[Cand]| -> Option<(String, P)> {
            for s in rank(pool) {
                let sampled =
                    clear_range_ts(&s, label_half(&s) + LABEL_ENDPOINT_CLEARANCE, &RANGE_TS);
                if let Some(found) = try_segment(placed, &s, &ALONG_SEGMENT_TS)
                    .or_else(|| try_segment(placed, &s, &sampled))
                {
                    return Some(found);
                }
            }
            None
        };
        let fallback = |placed: &[(String, Rect)],
                        pool: &[Cand],
                        require: bool,
                        allow_edge: bool,
                        off_middle: &[f64]|
         -> Option<(String, P)> {
            for s in rank(pool) {
                let offs = if off_middle.is_empty() {
                    Vec::new()
                } else {
                    clear_range_ts(&s, 0.0, off_middle)
                };
                for anchor in std::iter::once(s.mid).chain(offs.iter().map(|&t| at_t(&s, t))) {
                    let Some((lane, a, rect)) = placement(anchor) else {
                        continue;
                    };
                    let clears = if require {
                        clears_endpoints(&s, a)
                    } else {
                        clears_bends(&s, a)
                    };
                    if clears
                        && !overlaps_own_marker(&rect, pts)
                        && !overlaps_placed(placed, &rect)
                        && !overlaps_foreign_node(label_id, &rect)
                        && (allow_edge || !overlaps_foreign_edge(&edge.id, &rect))
                    {
                        return Some((lane, a));
                    }
                }
            }
            None
        };
        let chosen = try_pool(&placed, &pool_base)
            .or_else(|| {
                if pool_base.len() < segs.len() {
                    try_pool(&placed, &segs)
                } else {
                    None
                }
            })
            .or_else(|| fallback(&placed, &segs, true, false, &[]))
            .or_else(|| fallback(&placed, &segs, false, false, &[]))
            .or_else(|| fallback(&placed, &segs, false, true, &[]))
            // Last, so a label placed by the stages above stays there: the ends of what the bends leave.
            .or_else(|| fallback(&placed, &segs, false, false, &OFF_MIDDLE));
        if let Some((lane, a)) = chosen {
            let n = &mut nodes[li];
            n.x = Some(a.x);
            n.y = Some(a.y);
            n.parent_id = Some(lane);
        }
        // A label with no place keeps its box where it was, and later labels keep off it.
        if let (Some(x), Some(y)) = (nodes[li].x, nodes[li].y) {
            let rect = rect_from_center_size(x, y, lw, lh);
            if let Some(p) = placed.iter_mut().find(|(id, _)| id == label_id) {
                p.1 = rect;
            } else {
                placed.push((label_id.to_owned(), rect));
            }
        }
    }
}
