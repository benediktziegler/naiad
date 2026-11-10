// Ported from mermaid 12.3.0,
// `src/rendering-util/layout-algorithms/swimlanes/direction/labelAnchoring.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `anchorLabelsToPolyline`: puts each edge's label node on a segment of its route.

use std::cmp::Ordering;

use naiad_core::jsnum;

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
        let Some(pts) = edge.points.as_deref() else {
            continue;
        };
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
            segs.iter()
                .copied()
                .filter(|s| s.idx > 0 && s.idx < segs.len() - 1)
                .collect()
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
        let clears_endpoints = |s: &Cand, anchor: P| {
            let half = if s.horizontal { lw / 2.0 } else { lh / 2.0 };
            let required = half + LABEL_ENDPOINT_CLEARANCE;
            let dist = |e: P| {
                if s.horizontal {
                    (anchor.x - e.x).abs()
                } else {
                    (anchor.y - e.y).abs()
                }
            };
            if s.pos == first_pos && dist(pts[s.idx]) + EPS < required {
                return false;
            }
            if s.pos == last_pos && dist(pts[s.idx + 1]) + EPS < required {
                return false;
            }
            true
        };
        let overlaps_placed = |placed: &[(String, Rect)], rect: &Rect| {
            placed
                .iter()
                .any(|(id, r)| id != label_id && rects_overlap(rect, r))
        };
        let try_pool = |placed: &[(String, Rect)], pool: &[Cand]| -> Option<(String, P)> {
            for s in rank(pool) {
                for t in ALONG_SEGMENT_TS {
                    let anchor = at_t(&s, t);
                    if !clears_endpoints(&s, anchor) {
                        continue;
                    }
                    let Some((lane, a, rect)) = placement(anchor) else {
                        continue;
                    };
                    if overlaps_own_marker(&rect, pts) || overlaps_placed(placed, &rect) {
                        continue;
                    }
                    if !(overlaps_foreign_node(label_id, &rect)
                        || overlaps_foreign_edge(&edge.id, &rect))
                    {
                        return Some((lane, a));
                    }
                }
            }
            None
        };
        let fallback = |placed: &[(String, Rect)],
                        pool: &[Cand],
                        require: bool,
                        allow_edge: bool|
         -> Option<(String, P)> {
            for s in rank(pool) {
                let anchor = s.mid;
                if require && !clears_endpoints(&s, anchor) {
                    continue;
                }
                if let Some((lane, a, rect)) = placement(anchor)
                    && !overlaps_own_marker(&rect, pts)
                    && !overlaps_placed(placed, &rect)
                    && !overlaps_foreign_node(label_id, &rect)
                    && (allow_edge || !overlaps_foreign_edge(&edge.id, &rect))
                {
                    return Some((lane, a));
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
            .or_else(|| fallback(&placed, &segs, true, false))
            .or_else(|| fallback(&placed, &segs, false, false))
            .or_else(|| fallback(&placed, &segs, false, true));
        if let Some((lane, a)) = chosen {
            let n = &mut nodes[li];
            n.x = Some(a.x);
            n.y = Some(a.y);
            n.parent_id = Some(lane);
            let rect = rect_from_center_size(a.x, a.y, lw, lh);
            if let Some(p) = placed.iter_mut().find(|(id, _)| id == label_id) {
                p.1 = rect;
            } else {
                placed.push((label_id.to_owned(), rect));
            }
        }
    }
}
