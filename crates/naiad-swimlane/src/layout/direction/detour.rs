// Ported from mermaid 12.3.0,
// `src/rendering-util/layout-algorithms/swimlanes/direction/detourSimplification.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `simplifyDetouredEdges`: replaces routes of four or more bends with a port pair's
//! shorter path when that adds no conflicts.

use std::collections::HashMap;

use naiad_core::jsnum;

use super::super::{LEdge, LNode, P, Side};
use super::geometry::{
    NodeInfo, build_port_path, build_same_side_track_path, collect_real_node_bounds, count_bends,
    port_for_rect_side, same_axis_overlap_length, segment_hits_any_rect, segments, segments_cross,
};

const EPS: f64 = 1e-3;
const MIN_SHARED: f64 = 8.0;
const ANCHOR: f64 = 20.0;
const BEND_THRESHOLD: usize = 4;
const SIDES: [Side; 4] = [Side::Top, Side::Bottom, Side::Left, Side::Right];

/// `nearestSideOfRect`.
pub fn nearest_side(pt: P, info: &NodeInfo) -> Side {
    let d_top = (pt.y - info.rect.top).abs();
    let d_bottom = (pt.y - info.rect.bottom).abs();
    let d_left = (pt.x - info.rect.left).abs();
    let d_right = (pt.x - info.rect.right).abs();
    let (mut best, mut dist) = (Side::Top, d_top);
    if d_bottom < dist {
        best = Side::Bottom;
        dist = d_bottom;
    }
    if d_left < dist {
        best = Side::Left;
        dist = d_left;
    }
    if d_right < dist {
        best = Side::Right;
    }
    best
}

/// Counts the crossings and long shared runs of a path with the other edges' routes.
fn conflict_count(path: &[P], edges: &[LEdge], current: usize, include_incident: bool) -> usize {
    let mut conflicts = 0;
    let segs = segments(path, EPS);
    let cur = &edges[current];
    for (i, other) in edges.iter().enumerate() {
        if i == current || other.is_layout_only {
            continue;
        }
        if !include_incident
            && !cur.start.is_empty()
            && !cur.end.is_empty()
            && (other.start == cur.start
                || other.start == cur.end
                || other.end == cur.start
                || other.end == cur.end)
        {
            continue;
        }
        let Some(op) = other.points.as_deref() else {
            continue;
        };
        if op.len() < 2 {
            continue;
        }
        let other_segs = segments(op, EPS);
        for s in &segs {
            for o in &other_segs {
                if segments_cross(s.a, s.b, o.a, o.b, EPS, EPS) {
                    conflicts += 1;
                    continue;
                }
                if same_axis_overlap_length(s, o, EPS) >= MIN_SHARED {
                    conflicts += 1;
                }
            }
        }
    }
    conflicts
}

/// `simplifyDetouredEdges`.
pub fn simplify_detoured_edges(edges: &mut [LEdge], nodes: &[LNode]) {
    let (info_by_id, rects) = collect_real_node_bounds(nodes);
    let outside = |side: Side| match side {
        Side::Top => {
            rects
                .iter()
                .fold(f64::INFINITY, |m, r| jsnum::min(m, r.rect.top))
                - ANCHOR
        }
        Side::Bottom => {
            rects
                .iter()
                .fold(f64::NEG_INFINITY, |m, r| jsnum::max(m, r.rect.bottom))
                + ANCHOR
        }
        Side::Left => {
            rects
                .iter()
                .fold(f64::INFINITY, |m, r| jsnum::min(m, r.rect.left))
                - ANCHOR
        }
        Side::Right => {
            rects
                .iter()
                .fold(f64::NEG_INFINITY, |m, r| jsnum::max(m, r.rect.right))
                + ANCHOR
        }
    };
    let candidates = |src: P, ss: Side, dst: P, ds: Side| -> Vec<Vec<P>> {
        let mut paths = Vec::new();
        if let Some(base) = build_port_path(src, ss, dst, ds, ANCHOR, EPS) {
            paths.push(base);
        }
        if ss == ds {
            paths.push(build_same_side_track_path(src, ss, dst, outside(ss)));
        }
        paths
    };
    let hits_node = |pts: &[P], exclude: &[&str]| {
        pts.windows(2)
            .any(|w| segment_hits_any_rect(w[0], w[1], &rects, exclude, 1.0))
    };

    // Face claims: (side, edge id) per node, in claim order.
    let mut claims: HashMap<String, Vec<(Side, String)>> = HashMap::new();
    for e in edges.iter() {
        if e.is_layout_only {
            continue;
        }
        let Some(pts) = e.points.as_deref().filter(|p| !p.is_empty()) else {
            continue;
        };
        if !e.start.is_empty()
            && let Some(info) = info_by_id.get(&e.start)
        {
            claims
                .entry(e.start.clone())
                .or_default()
                .push((nearest_side(pts[0], info), e.id.clone()));
        }
        if !e.end.is_empty()
            && let Some(info) = info_by_id.get(&e.end)
        {
            claims
                .entry(e.end.clone())
                .or_default()
                .push((nearest_side(pts[pts.len() - 1], info), e.id.clone()));
        }
    }
    let claimed =
        |claims: &HashMap<String, Vec<(Side, String)>>, node: &str, side: Side, ignore: &str| {
            claims
                .get(node)
                .is_some_and(|c| c.iter().any(|(s, id)| id != ignore && *s == side))
        };

    for k in 0..edges.len() {
        if edges[k].is_layout_only {
            continue;
        }
        let Some(pts) = edges[k].points.clone() else {
            continue;
        };
        if pts.len() < 2 {
            continue;
        }
        let current_bends = count_bends(&pts, EPS);
        if current_bends < BEND_THRESHOLD {
            continue;
        }
        let (src_id, dst_id) = (edges[k].start.clone(), edges[k].end.clone());
        if src_id.is_empty() || dst_id.is_empty() {
            continue;
        }
        let (Some(si), Some(di)) = (info_by_id.get(&src_id), info_by_id.get(&dst_id)) else {
            continue;
        };
        let edge_id = edges[k].id.clone();
        let current_crossing = conflict_count(&pts, edges, k, true);
        let current_non_incident = conflict_count(&pts, edges, k, false);
        let mut best: Option<Vec<P>> = None;
        let mut best_crossing = current_crossing;
        let mut best_bends = current_bends;
        for ss in SIDES {
            if claimed(&claims, &src_id, ss, &edge_id) {
                continue;
            }
            let sp = port_for_rect_side(si.cx, si.cy, &si.rect, ss);
            for ds in SIDES {
                if claimed(&claims, &dst_id, ds, &edge_id) {
                    continue;
                }
                let dp = port_for_rect_side(di.cx, di.cy, &di.rect, ds);
                for path in candidates(sp, ss, dp, ds) {
                    if hits_node(&path, &[&src_id, &dst_id]) {
                        continue;
                    }
                    let bends = count_bends(&path, EPS);
                    if current_crossing > 0 {
                        let c = conflict_count(&path, edges, k, true);
                        if c > best_crossing || (c == best_crossing && bends >= best_bends) {
                            continue;
                        }
                        best_crossing = c;
                        best_bends = bends;
                        best = Some(path);
                        continue;
                    }
                    if conflict_count(&path, edges, k, false) > current_non_incident {
                        continue;
                    }
                    if bends < best_bends {
                        best_bends = bends;
                        best = Some(path);
                    }
                }
            }
        }
        if let Some(path) = best {
            let first = path[0];
            let last = path[path.len() - 1];
            edges[k].points = Some(path);
            for id in [&src_id, &dst_id] {
                if let Some(c) = claims.get_mut(id) {
                    c.retain(|(_, e)| *e != edge_id);
                }
            }
            claims
                .entry(src_id.clone())
                .or_default()
                .push((nearest_side(first, si), edge_id.clone()));
            claims
                .entry(dst_id.clone())
                .or_default()
                .push((nearest_side(last, di), edge_id));
        }
    }
}
