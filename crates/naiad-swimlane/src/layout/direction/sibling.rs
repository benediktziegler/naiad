// Ported from mermaid 12.3.0, `src/rendering-util/layout-algorithms/swimlanes/direction/`
// `siblingSharedFaceRouting.ts` and `portSwap.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `straightenCollinearSiblingDetours` and `portSwapToLShape`: two local rewrites of
//! four-point routes.

use std::collections::HashMap;

use super::super::edge_routing::MIN_ARROWHEAD_SPACING;
use super::super::{LEdge, LNode, P};
use super::geometry::{
    NodeInfo, classify_three_segment, collect_real_node_bounds, dedupe, node_pair, same_point,
    segment_conflicts_with_any_edge, segment_hits_any_rect,
};

const EPS: f64 = 1e-6;
const LABEL_CLEARANCE_BUFFER: f64 = 3.0;

fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

fn along(p: P, x_axis: bool) -> f64 {
    if x_axis { p.x } else { p.y }
}

/// `crowdsFaceNeighbour`.
fn crowds_face_neighbour(
    edges: &[LEdge],
    edge: usize,
    node_id: &str,
    info: &NodeInfo,
    end: P,
    x_axis: bool,
) -> bool {
    let centre = P::new(info.cx, info.cy);
    let face_side = sign(along(end, !x_axis) - along(centre, !x_axis));
    for (i, other) in edges.iter().enumerate() {
        if i == edge || other.is_layout_only {
            continue;
        }
        let Some(pts) = other.points.as_deref().filter(|p| !p.is_empty()) else {
            continue;
        };
        let mut attached = Vec::new();
        if other.end == node_id {
            attached.push(pts[pts.len() - 1]);
        }
        if other.start == node_id {
            attached.push(pts[0]);
        }
        if attached.iter().any(|&p| {
            sign(along(p, !x_axis) - along(centre, !x_axis)) == face_side
                && (along(p, x_axis) - along(end, x_axis)).abs() < MIN_ARROWHEAD_SPACING
        }) {
            return true;
        }
    }
    false
}

fn pair_key(a: &str, b: &str) -> (String, String) {
    if super::super::phases::utf16_cmp(a, b).is_lt() {
        (a.to_owned(), b.to_owned())
    } else {
        (b.to_owned(), a.to_owned())
    }
}

/// `straightenCollinearSiblingDetours`.
pub fn straighten_collinear_sibling_detours(edges: &mut [LEdge], nodes: &[LNode]) {
    let (info_by_id, rects) = collect_real_node_bounds(nodes);
    let mut label_dims: HashMap<&str, (f64, f64)> = HashMap::new();
    for n in nodes {
        if n.is_group {
            continue;
        }
        if n.is_edge_label {
            label_dims.insert(&n.id, (n.width.unwrap_or(0.0), n.height.unwrap_or(0.0)));
        }
    }
    let clearance = |edges: &[LEdge], k: usize, src: &str, dst: &str, x_axis: bool| -> f64 {
        let target = pair_key(src, dst);
        let mut max_half: f64 = 0.0;
        let mut consider = |id: Option<&String>| {
            let Some(d) = id.and_then(|id| label_dims.get(id.as_str())) else {
                return;
            };
            let half = if x_axis { d.0 / 2.0 } else { d.1 / 2.0 };
            if half > max_half {
                max_half = half;
            }
        };
        consider(edges[k].label_node_id.as_ref());
        for (i, o) in edges.iter().enumerate() {
            if i == k || o.is_layout_only || o.start.is_empty() || o.end.is_empty() {
                continue;
            }
            if pair_key(&o.start, &o.end) != target {
                continue;
            }
            consider(o.label_node_id.as_ref());
        }
        if max_half > 0.0 {
            max_half + LABEL_CLEARANCE_BUFFER
        } else {
            0.0
        }
    };

    for k in 0..edges.len() {
        if edges[k].is_layout_only {
            continue;
        }
        if classify_three_segment(edges[k].points.as_deref(), EPS).is_none() {
            continue;
        }
        let Some(pair) = node_pair(&edges[k], &info_by_id, EPS) else {
            continue;
        };
        let (si, di) = (pair.src, pair.dst);
        if pair.collinear_x == pair.collinear_y {
            continue;
        }
        let (src_id, dst_id) = (edges[k].start.clone(), edges[k].end.clone());
        let (ts, td) = if pair.collinear_x {
            let below = di.cy > si.cy;
            (
                P::new(si.cx, if below { si.rect.bottom } else { si.rect.top }),
                P::new(di.cx, if below { di.rect.top } else { di.rect.bottom }),
            )
        } else {
            let east = di.cx > si.cx;
            (
                P::new(if east { si.rect.right } else { si.rect.left }, si.cy),
                P::new(if east { di.rect.left } else { di.rect.right }, di.cy),
            )
        };
        let exclude = [src_id.as_str(), dst_id.as_str()];
        if segment_hits_any_rect(ts, td, &rects, &exclude, 1.0) {
            continue;
        }
        let x_axis = pair.collinear_x;
        let label_shift = clearance(edges, k, &src_id, &dst_id, x_axis);
        let shift = if label_shift > 4.0 { label_shift } else { 4.0 };
        let mut crowded: Option<Vec<P>> = None;
        let mut done = false;
        for delta in [0.0, shift, -shift] {
            let (mut s, mut d) = (ts, td);
            if x_axis {
                s.x += delta;
                d.x += delta;
                if s.x <= si.rect.left
                    || s.x >= si.rect.right
                    || d.x <= di.rect.left
                    || d.x >= di.rect.right
                {
                    continue;
                }
            } else {
                s.y += delta;
                d.y += delta;
                if s.y <= si.rect.top
                    || s.y >= si.rect.bottom
                    || d.y <= di.rect.top
                    || d.y >= di.rect.bottom
                {
                    continue;
                }
            }
            if segment_hits_any_rect(s, d, &rects, &exclude, 1.0) {
                continue;
            }
            if segment_conflicts_with_any_edge(s, d, edges, Some(k), EPS, false) {
                continue;
            }
            if crowds_face_neighbour(edges, k, &src_id, si, s, x_axis)
                || crowds_face_neighbour(edges, k, &dst_id, di, d, x_axis)
            {
                crowded.get_or_insert(vec![s, d]);
                continue;
            }
            edges[k].points = Some(vec![s, d]);
            done = true;
            break;
        }
        if !done && let Some(c) = crowded {
            edges[k].points = Some(c);
        }
    }
}

const PORT_SHIFT: f64 = 8.0;
const TRY_DELTAS: [f64; 5] = [
    0.0,
    PORT_SHIFT,
    -PORT_SHIFT,
    2.0 * PORT_SHIFT,
    -2.0 * PORT_SHIFT,
];

/// `portSwapToLShape`.
pub fn port_swap_to_l_shape(edges: &mut [LEdge], nodes: &[LNode]) {
    let (info_by_id, rects) = collect_real_node_bounds(nodes);
    for k in 0..edges.len() {
        if edges[k].is_layout_only {
            continue;
        }
        let Some(pts) = edges[k].points.as_deref() else {
            continue;
        };
        if pts.len() < 4 {
            continue;
        }
        let deduped = dedupe(pts, EPS);
        let Some(route) = classify_three_segment(Some(&deduped), EPS) else {
            continue;
        };
        let p3 = route.p[3];
        let Some(pair) = node_pair(&edges[k], &info_by_id, EPS) else {
            continue;
        };
        if pair.collinear_x || pair.collinear_y {
            continue;
        }
        let (si, di) = (pair.src, pair.dst);
        let (src_id, dst_id) = (edges[k].start.clone(), edges[k].end.clone());
        let r = si.rect;
        let mut new_pts: Option<Vec<P>> = None;
        for delta in TRY_DELTAS {
            let (np0, np1, np2);
            if route.hvh {
                let y = if di.cy > si.cy { r.bottom } else { r.top };
                let x = si.cx + delta;
                if x <= r.left + EPS || x >= r.right - EPS {
                    continue;
                }
                np0 = P::new(x, y);
                np1 = P::new(x, p3.y);
                np2 = p3;
            } else {
                let x = if di.cx > si.cx { r.right } else { r.left };
                let y = si.cy + delta;
                if y <= r.top + EPS || y >= r.bottom - EPS {
                    continue;
                }
                np0 = P::new(x, y);
                np1 = P::new(p3.x, y);
                np2 = p3;
            }
            let first_degenerate = same_point(np0, np1, EPS);
            let second_degenerate = same_point(np1, np2, EPS);
            if first_degenerate && second_degenerate {
                continue;
            }
            if !first_degenerate && segment_hits_any_rect(np0, np1, &rects, &[&src_id], 1.0) {
                continue;
            }
            if !second_degenerate && segment_hits_any_rect(np1, np2, &rects, &[&dst_id], 1.0) {
                continue;
            }
            let c1 = !first_degenerate
                && segment_conflicts_with_any_edge(np0, np1, edges, Some(k), EPS, true);
            let c2 = !second_degenerate
                && segment_conflicts_with_any_edge(np1, np2, edges, Some(k), EPS, true);
            if c1 || c2 {
                continue;
            }
            new_pts = Some(if first_degenerate {
                vec![np1, np2]
            } else if second_degenerate {
                vec![np0, np1]
            } else {
                vec![np0, np1, np2]
            });
            break;
        }
        if let Some(p) = new_pts {
            edges[k].points = Some(p);
        }
    }
}
