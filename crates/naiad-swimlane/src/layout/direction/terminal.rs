// Ported from mermaid 12.3.0,
// `src/rendering-util/layout-algorithms/swimlanes/direction/terminalStub.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `collapseShortTerminalStub`: retargets a route whose last stretch is shorter than an
//! arrowhead onto the face it approaches.

use std::collections::HashSet;

use naiad_core::jsnum;

use super::super::{LEdge, LNode, P};
use super::geometry::{
    collect_node_rect_entries, dedupe, is_horizontal, is_vertical, point_inside_rect, rect_of_node,
    same_x, same_y, segment_hits_any_rect, segments_strictly_cross,
};
use super::{NodeMap, to_fixed};

const MIN_STUB: f64 = 10.0;
const EPS: f64 = 1e-3;
const BUFFER: f64 = 2.0;

fn seg_key(a: P, b: P) -> String {
    format!(
        "{},{}|{},{}",
        to_fixed(a.x, 3),
        to_fixed(a.y, 3),
        to_fixed(b.x, 3),
        to_fixed(b.y, 3)
    )
}

/// `collapseShortTerminalStub`.
pub fn collapse_short_terminal_stub(edges: &mut [LEdge], nodes: &mut [LNode], map: &NodeMap) {
    let (real, labels) = collect_node_rect_entries(map.values().map(|i| &nodes[i]));
    for k in 0..edges.len() {
        if edges[k].is_layout_only {
            continue;
        }
        let Some(raw) = edges[k].points.as_deref() else {
            continue;
        };
        if raw.len() < 4 {
            continue;
        }
        let pts = dedupe(raw, EPS);
        if pts.len() < 4 {
            continue;
        }
        let n_last = pts.len() - 1;
        let (end, penult, prev) = (pts[n_last], pts[n_last - 1], pts[n_last - 2]);
        let last_len = jsnum::hypot(end.x - penult.x, end.y - penult.y);
        // Not `!(EPS..MIN_STUB).contains(..)`: a NaN length goes on, as upstream's does.
        #[allow(clippy::manual_range_contains)]
        if last_len >= MIN_STUB || last_len < EPS {
            continue;
        }
        let (pdx, pdy) = (penult.x - prev.x, penult.y - prev.y);
        if jsnum::hypot(pdx, pdy) < EPS {
            continue;
        }
        let last_h = is_horizontal(penult, end, EPS);
        let last_v = is_vertical(penult, end, EPS);
        let pen_h = is_horizontal(prev, penult, EPS);
        let pen_v = is_vertical(prev, penult, EPS);
        if !((last_h && pen_v) || (last_v && pen_h)) {
            continue;
        }
        let (src_id, dst_id) = (edges[k].start.clone(), edges[k].end.clone());
        let Some(di) = (!dst_id.is_empty()).then(|| map.get(&dst_id)).flatten() else {
            continue;
        };
        let dst = &nodes[di];
        let (dcx, dcy) = (dst.x.unwrap_or(0.0), dst.y.unwrap_or(0.0));
        let Some(dr) = rect_of_node(dst) else {
            continue;
        };
        let (new_prev, new_end) = if pen_v {
            (
                P::new(dcx, prev.y),
                P::new(dcx, if pdy < 0.0 { dr.bottom } else { dr.top }),
            )
        } else {
            (
                P::new(prev.x, dcy),
                P::new(if pdx > 0.0 { dr.right } else { dr.left }, dcy),
            )
        };
        let dst_ex: Vec<&str> = if dst_id.is_empty() {
            vec![]
        } else {
            vec![&dst_id]
        };
        if segment_hits_any_rect(new_prev, new_end, &real, &dst_ex, -BUFFER) {
            continue;
        }
        if segment_hits_any_rect(new_prev, new_end, &labels, &[], -BUFFER) {
            continue;
        }
        if !src_id.is_empty()
            && let Some(si) = map.get(&src_id)
            && let Some(sr) = rect_of_node(&nodes[si])
            && point_inside_rect(new_prev, &sr, BUFFER)
        {
            continue;
        }
        let own: HashSet<String> = pts.windows(2).map(|w| seg_key(w[0], w[1])).collect();
        let crosses_other = |from: P, to: P| {
            edges.iter().enumerate().any(|(i, o)| {
                if i == k || o.is_layout_only {
                    return false;
                }
                let Some(op) = o.points.as_deref() else {
                    return false;
                };
                op.windows(2).any(|w| {
                    !own.contains(&seg_key(w[0], w[1]))
                        && segments_strictly_cross(from, to, w[0], w[1], EPS)
                })
            })
        };
        if crosses_other(new_prev, new_end) {
            continue;
        }
        if n_last >= 3 {
            let before = pts[n_last - 3];
            let ids: Vec<&str> = [src_id.as_str(), dst_id.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect();
            if segment_hits_any_rect(before, new_prev, &real, &ids, -BUFFER) {
                continue;
            }
            if crosses_other(before, new_prev) {
                continue;
            }
        }
        let mut new_pts = pts[..n_last - 2].to_vec();
        new_pts.push(new_prev);
        new_pts.push(new_end);
        let label = edges[k].label_node_id.clone();
        edges[k].points = Some(new_pts.clone());
        if let Some(li) = label.and_then(|l| map.get(&l)) {
            let (lw, lh) = (
                nodes[li].width.unwrap_or(0.0),
                nodes[li].height.unwrap_or(0.0),
            );
            if lw > 0.0 && lh > 0.0 {
                let mut best: Option<P> = None;
                let mut best_len = -1.0;
                for w in new_pts.windows(2) {
                    let (a, b) = (w[0], w[1]);
                    let len = jsnum::hypot(b.x - a.x, b.y - a.y);
                    let fits = (same_y(a, b, EPS) && len >= lw + 2.0)
                        || (same_x(a, b, EPS) && len >= lh + 2.0);
                    if fits && len > best_len {
                        best_len = len;
                        best = Some(P::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
                    }
                }
                if let Some(b) = best {
                    nodes[li].x = Some(b.x);
                    nodes[li].y = Some(b.y);
                }
            }
        }
    }
}
