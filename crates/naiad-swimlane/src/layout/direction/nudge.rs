// Ported from mermaid 12.3.0,
// `src/rendering-util/layout-algorithms/swimlanes/direction/sharedTrackNudging.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `nudgeSharedInteriorSubpaths`: moves an interior segment off a rail another edge runs on.

use super::super::{LEdge, LNode, P, Rect};
use super::NodeMap;
use super::geometry::{
    Segment, collect_node_rect_entries, dedupe, overlap_length, rect_of_node,
    segment_hits_any_rect, segments, segments_strictly_cross,
};

const EPS: f64 = 1e-3;
const MIN_SHARED: f64 = 8.0;
const TRACK_SHIFT: f64 = 7.0;
const MIN_TRACK_GAP: f64 = TRACK_SHIFT;
const SOURCE_DETOUR_STUB: f64 = 20.0;
const BUFFER: f64 = 2.0;
const MAX_ITERATIONS: usize = 12;
const SHIFTS: [f64; 6] = [
    -TRACK_SHIFT,
    TRACK_SHIFT,
    -2.0 * TRACK_SHIFT,
    2.0 * TRACK_SHIFT,
    -3.0 * TRACK_SHIFT,
    3.0 * TRACK_SHIFT,
];

#[derive(Debug, Clone, Copy)]
struct Seg {
    s: Segment,
    edge: usize,
    interior: bool,
}

fn segments_for(edge: usize, points: &[P]) -> Vec<Seg> {
    segments(points, EPS)
        .into_iter()
        .map(|s| Seg {
            s,
            edge,
            interior: s.index >= 1 && s.index + 3 <= points.len(),
        })
        .collect()
}

/// `hasCrowdedParallelTrack`.
fn crowded(a: &Segment, b: &Segment) -> bool {
    if a.horizontal && b.horizontal {
        return overlap_length(a.a.x, a.b.x, b.a.x, b.b.x) >= MIN_SHARED
            && (a.a.y - b.a.y).abs() < MIN_TRACK_GAP;
    }
    if a.vertical && b.vertical {
        return overlap_length(a.a.y, a.b.y, b.a.y, b.b.y) >= MIN_SHARED
            && (a.a.x - b.a.x).abs() < MIN_TRACK_GAP;
    }
    false
}

/// `nudgeSharedInteriorSubpaths`.
pub fn nudge_shared_interior_subpaths(edges: &mut [LEdge], nodes: &[LNode], map: &NodeMap) {
    let (real, labels) = collect_node_rect_entries(map.values().map(|i| &nodes[i]));
    let all_segments = |edges: &[LEdge]| -> Vec<Seg> {
        let mut out = Vec::new();
        for (i, e) in edges.iter().enumerate() {
            if e.is_layout_only {
                continue;
            }
            let Some(p) = e.points.as_deref().filter(|p| p.len() >= 2) else {
                continue;
            };
            out.extend(segments_for(i, &dedupe(p, EPS)));
        }
        out
    };
    let is_safe = |edges: &[LEdge], k: usize, cand: &[P]| -> bool {
        let e = &edges[k];
        let cs = segments_for(k, cand);
        if cs.len() + 1 != cand.len() {
            return false;
        }
        let ids: Vec<&str> = [e.start.as_str(), e.end.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();
        let own: Vec<&str> = e.label_node_id.iter().map(String::as_str).collect();
        for s in &cs {
            if segment_hits_any_rect(s.s.a, s.s.b, &real, &ids, -BUFFER)
                || segment_hits_any_rect(s.s.a, s.s.b, &labels, &own, -BUFFER)
            {
                return false;
            }
        }
        for (i, o) in edges.iter().enumerate() {
            if i == k || o.is_layout_only {
                continue;
            }
            let Some(op) = o.points.as_deref().filter(|p| p.len() >= 2) else {
                continue;
            };
            let os = segments_for(i, &dedupe(op, EPS));
            for c in &cs {
                for s in &os {
                    if crowded(&c.s, &s.s)
                        || segments_strictly_cross(c.s.a, c.s.b, s.s.a, s.s.b, EPS)
                    {
                        return false;
                    }
                }
            }
        }
        true
    };
    let shifted = |edges: &[LEdge], seg: &Seg, shift: f64| -> Option<Vec<P>> {
        let pts = dedupe(edges[seg.edge].points.as_deref().unwrap_or(&[]), EPS);
        if pts.len() < 4 || seg.s.index + 1 >= pts.len() {
            return None;
        }
        let mut c = pts;
        let i = seg.s.index;
        if seg.s.horizontal {
            c[i].y += shift;
            c[i + 1].y += shift;
        } else if seg.s.vertical {
            c[i].x += shift;
            c[i + 1].x += shift;
        } else {
            return None;
        }
        (segments_for(seg.edge, &c).len() + 1 == c.len()).then_some(c)
    };
    let center = |n: &LNode, r: &Rect| {
        P::new(
            n.x.unwrap_or((r.left + r.right) / 2.0),
            n.y.unwrap_or((r.top + r.bottom) / 2.0),
        )
    };
    let source_detour = |edges: &[LEdge], seg: &Seg, shift: f64| -> Option<Vec<P>> {
        let e = &edges[seg.edge];
        let pts = dedupe(e.points.as_deref().unwrap_or(&[]), EPS);
        if pts.len() != 4 || seg.s.index != 1 {
            return None;
        }
        let sn = (!e.start.is_empty())
            .then(|| map.get(&e.start))
            .flatten()
            .map(|i| &nodes[i])?;
        let tn = (!e.end.is_empty())
            .then(|| map.get(&e.end))
            .flatten()
            .map(|i| &nodes[i])?;
        let sr = rect_of_node(sn)?;
        let tr = rect_of_node(tn)?;
        let tail = &pts[seg.s.index + 2..];
        if tail.is_empty() {
            return None;
        }
        let sc = center(sn, &sr);
        let tc = center(tn, &tr);
        if seg.s.vertical {
            let below = tc.y >= sc.y;
            let port = if below { sr.bottom } else { sr.top };
            let stub = port
                + if below {
                    SOURCE_DETOUR_STUB
                } else {
                    -SOURCE_DETOUR_STUB
                };
            if (below && seg.s.b.y <= stub + EPS) || (!below && seg.s.b.y >= stub - EPS) {
                return None;
            }
            let rail = seg.s.a.x + shift;
            let mut v = vec![
                P::new(sc.x, port),
                P::new(sc.x, stub),
                P::new(rail, stub),
                P::new(rail, seg.s.b.y),
            ];
            v.extend_from_slice(tail);
            return Some(dedupe(&v, EPS));
        }
        if seg.s.horizontal {
            let right = tc.x >= sc.x;
            let port = if right { sr.right } else { sr.left };
            let stub = port
                + if right {
                    SOURCE_DETOUR_STUB
                } else {
                    -SOURCE_DETOUR_STUB
                };
            if (right && seg.s.b.x <= stub + EPS) || (!right && seg.s.b.x >= stub - EPS) {
                return None;
            }
            let rail = seg.s.a.y + shift;
            let mut v = vec![
                P::new(port, sc.y),
                P::new(stub, sc.y),
                P::new(stub, rail),
                P::new(seg.s.b.x, rail),
            ];
            v.extend_from_slice(tail);
            return Some(dedupe(&v, EPS));
        }
        None
    };

    for _ in 0..MAX_ITERATIONS {
        let segs = all_segments(edges);
        let mut fixed = false;
        'outer: for i in 0..segs.len() {
            for j in i + 1..segs.len() {
                let (first, second) = (segs[i], segs[j]);
                if first.edge == second.edge || !crowded(&first.s, &second.s) {
                    continue;
                }
                for seg in [first, second].into_iter().filter(|s| s.interior) {
                    for shift in SHIFTS {
                        if let Some(d) = shifted(edges, &seg, shift)
                            && is_safe(edges, seg.edge, &d)
                        {
                            edges[seg.edge].points = Some(d);
                            fixed = true;
                            break 'outer;
                        }
                        if let Some(d) = source_detour(edges, &seg, shift)
                            && is_safe(edges, seg.edge, &d)
                        {
                            edges[seg.edge].points = Some(d);
                            fixed = true;
                            break 'outer;
                        }
                    }
                }
            }
        }
        if !fixed {
            return;
        }
    }
}
