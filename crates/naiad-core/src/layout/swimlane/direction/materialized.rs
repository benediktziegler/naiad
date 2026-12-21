// Ported from mermaid 12.3.0,
// `src/rendering-util/layout-algorithms/swimlanes/direction/materializedGeometry.ts`, with
// @mermaid-js/core 13.0.0's changes (routes kept out of their own boxes, spikes and the reroute
// bend rule, D919).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The clean-up passes that work on the geometry the renderer will draw: terminal lanes,
//! doglegs, rails that hug a node, crossings, outer channels, and lane title bands.

use std::collections::HashSet as StdHashSet;
use std::hash::{BuildHasherDefault, Hasher};

use crate::jsnum;

use super::super::edge_routing;
use super::super::lanes::LaneModel;
use super::super::phases::js_sort;
use super::super::{LEdge, LNode, P, Rect, Side};
use super::geometry::{
    RectEntry, RouteShape, Segment, build_port_path, build_same_side_track_path,
    collect_node_rect_entries, count_bends, dedupe, is_horizontal, is_vertical, overlap_length,
    port_for_rect_side, rect_of_node, same_axis_overlap_length, same_point, same_x, same_y,
    segment_hits_any_rect, segment_overlaps_rect, segments, segments_strictly_cross, simplify,
};
use super::lane_containment::{
    crossing_points_between, hops_stay_inside_band, shared_lane_band, stays_inside_band,
};
use super::{FixedKey, NodeMap, to_fixed_key};

const EPS: f64 = 1e-3;
const MIN_SHARED: f64 = 8.0;

fn segs(points: &[P]) -> Vec<Segment> {
    segments(points, EPS)
}

fn aligned(a: P, b: P) -> bool {
    same_x(a, b, EPS) || same_y(a, b, EPS)
}

fn pts_of(e: &LEdge) -> &[P] {
    e.points.as_deref().unwrap_or(&[])
}

fn node_of<'a>(nodes: &'a [LNode], map: &NodeMap, id: &str) -> Option<&'a LNode> {
    if id.is_empty() {
        None
    } else {
        map.get(id).map(|i| &nodes[i])
    }
}

/// The intersection of a node's box with the line from its centre to a point (dagre's
/// `intersectRect`).
fn rect_intersect(n: &LNode, p: P) -> P {
    let (x, y) = (n.x.unwrap_or(0.0), n.y.unwrap_or(0.0));
    let (dx, dy) = (p.x - x, p.y - y);
    let mut w = n.width.unwrap_or(0.0) / 2.0;
    let mut h = n.height.unwrap_or(0.0) / 2.0;
    if dy.abs() * w > dx.abs() * h {
        if dy < 0.0 {
            h = -h;
        }
        return P::new(x + if dy == 0.0 { 0.0 } else { h * dx / dy }, y + h);
    }
    if dx < 0.0 {
        w = -w;
    }
    P::new(x + w, y + if dx == 0.0 { 0.0 } else { w * dy / dx })
}

#[derive(Debug, Clone, Copy)]
struct TerminalLane {
    edge: usize,
    node: usize,
    at_start: bool,
    vertical: bool,
    coord: f64,
    min: f64,
    max: f64,
    boundary: P,
    rail_end: P,
    rect: Rect,
}

fn terminal_lane(
    e: &LEdge,
    points: &[P],
    edge: usize,
    at_start: bool,
    nodes: &[LNode],
    map: &NodeMap,
) -> Option<TerminalLane> {
    let points = dedupe(points, EPS);
    if points.len() < 2 {
        return None;
    }
    let id = if at_start { &e.start } else { &e.end };
    let ni = if id.is_empty() { None } else { map.get(id) }?;
    let node = &nodes[ni];
    let rect = rect_of_node(node)?;
    let n = points.len();
    let (endpoint, adjacent) = if at_start {
        (points[0], points[1])
    } else {
        (points[n - 1], points[n - 2])
    };
    let boundary = rect_intersect(node, endpoint);
    let rail_end = if aligned(adjacent, boundary) {
        adjacent
    } else {
        endpoint
    };
    if same_x(boundary, rail_end, EPS) {
        return Some(TerminalLane {
            edge,
            node: ni,
            at_start,
            vertical: true,
            coord: boundary.x,
            min: jsnum::min(boundary.y, rail_end.y),
            max: jsnum::max(boundary.y, rail_end.y),
            boundary,
            rail_end,
            rect,
        });
    }
    if same_y(boundary, rail_end, EPS) {
        return Some(TerminalLane {
            edge,
            node: ni,
            at_start,
            vertical: false,
            coord: boundary.y,
            min: jsnum::min(boundary.x, rail_end.x),
            max: jsnum::max(boundary.x, rail_end.x),
            boundary,
            rail_end,
            rect,
        });
    }
    None
}

/// `separateSharedRenderedTerminalLanes`.
pub fn separate_shared_rendered_terminal_lanes(
    edges: &mut [LEdge],
    nodes: &[LNode],
    map: &NodeMap,
) {
    const MIN_FACE_CLEARANCE: f64 = 16.0;
    const TRACK_SHIFT: f64 = 7.0;
    let same_node = |a: &TerminalLane, b: &TerminalLane| nodes[a.node].id == nodes[b.node].id;
    let overlap = |a: &TerminalLane, b: &TerminalLane| {
        jsnum::max(0.0, jsnum::min(a.max, b.max) - jsnum::max(a.min, b.min))
    };
    let same_face = |a: &TerminalLane, b: &TerminalLane| {
        if !same_node(a, b) || a.vertical != b.vertical {
            return false;
        }
        if !a.vertical {
            let on = (a.boundary.x - a.rect.left).abs() < 1.0
                || (a.boundary.x - a.rect.right).abs() < 1.0;
            return on && same_x(a.boundary, b.boundary, 1.0);
        }
        let on =
            (a.boundary.y - a.rect.top).abs() < 1.0 || (a.boundary.y - a.rect.bottom).abs() < 1.0;
        on && same_y(a.boundary, b.boundary, 1.0)
    };
    let exact = |a: &TerminalLane, b: &TerminalLane| {
        same_node(a, b)
            && a.vertical == b.vertical
            && overlap(a, b) >= MIN_SHARED
            && (a.coord - b.coord).abs() < 0.5
    };
    let near = |a: &TerminalLane, b: &TerminalLane| {
        if !same_node(a, b) || a.vertical != b.vertical || a.vertical || a.at_start == b.at_start {
            return false;
        }
        let shared = overlap(a, b);
        if shared < MIN_SHARED {
            return false;
        }
        let span = a.rect.bottom - a.rect.top;
        if shared < span || shared > 2.0 * span {
            return false;
        }
        same_face(a, b) && (a.coord - b.coord).abs() < MIN_FACE_CLEARANCE
    };
    let shifted = |edges: &[LEdge], lane: &TerminalLane, shift: f64| -> Option<Vec<P>> {
        let points = dedupe(pts_of(&edges[lane.edge]), EPS);
        if points.len() < 2 {
            return None;
        }
        let sb = if lane.vertical {
            P::new(lane.boundary.x + shift, lane.boundary.y)
        } else {
            P::new(lane.boundary.x, lane.boundary.y + shift)
        };
        let sr = if lane.vertical {
            P::new(lane.rail_end.x + shift, lane.rail_end.y)
        } else {
            P::new(lane.rail_end.x, lane.rail_end.y + shift)
        };
        let stays = if (lane.boundary.y - lane.rect.top).abs() < 1.0
            || (lane.boundary.y - lane.rect.bottom).abs() < 1.0
        {
            same_y(sb, lane.boundary, EPS)
                && sb.x >= lane.rect.left + 1.0
                && sb.x <= lane.rect.right - 1.0
        } else if (lane.boundary.x - lane.rect.left).abs() < 1.0
            || (lane.boundary.x - lane.rect.right).abs() < 1.0
        {
            same_x(sb, lane.boundary, EPS)
                && sb.y >= lane.rect.top + 1.0
                && sb.y <= lane.rect.bottom - 1.0
        } else {
            false
        };
        if !stays {
            return None;
        }
        let n = points.len();
        if lane.at_start {
            let adj = n > 1 && same_point(points[1], lane.rail_end, EPS);
            let rest = &points[if adj { 2 } else { 1 }..];
            if let Some(&next) = rest.first()
                && !aligned(next, sr)
            {
                return None;
            }
            let mut v = vec![sb, sr];
            v.extend_from_slice(rest);
            return Some(v);
        }
        let adj = n > 1 && same_point(points[n - 2], lane.rail_end, EPS);
        let before = &points[..n - if adj { 2 } else { 1 }];
        if let Some(&prev) = before.last()
            && !aligned(prev, sr)
        {
            return None;
        }
        let mut v = before.to_vec();
        v.push(sr);
        v.push(sb);
        Some(v)
    };
    let straight_collinear = |edges: &[LEdge], lane: &TerminalLane| {
        let e = &edges[lane.edge];
        let points = dedupe(pts_of(e), EPS);
        if points.len() != 2 {
            return false;
        }
        let (Some(s), Some(t)) = (node_of(nodes, map, &e.start), node_of(nodes, map, &e.end))
        else {
            return false;
        };
        let (sx, sy) = (s.x.unwrap_or(0.0), s.y.unwrap_or(0.0));
        let (ex, ey) = (t.x.unwrap_or(0.0), t.y.unwrap_or(0.0));
        let (a, b) = (points[0], points[1]);
        (same_y(a, b, EPS) && (sy - ey).abs() < 1.0 && (sx - ex).abs() > 1.0)
            || (same_x(a, b, EPS) && (sx - ex).abs() < 1.0 && (sy - ey).abs() > 1.0)
    };
    let shifts = [
        -TRACK_SHIFT,
        TRACK_SHIFT,
        -2.0 * TRACK_SHIFT,
        2.0 * TRACK_SHIFT,
        -3.0 * TRACK_SHIFT,
        3.0 * TRACK_SHIFT,
    ];

    for _ in 0..8 {
        let mut lanes: Vec<TerminalLane> = Vec::new();
        for (i, e) in edges.iter().enumerate() {
            if e.is_layout_only {
                continue;
            }
            for at_start in [true, false] {
                if let Some(l) = terminal_lane(e, pts_of(e), i, at_start, nodes, map) {
                    lanes.push(l);
                }
            }
        }
        let mut fixed = false;
        'outer: for i in 0..lanes.len() {
            for j in i + 1..lanes.len() {
                let (first, second) = (lanes[i], lanes[j]);
                if first.edge == second.edge || !(exact(&first, &second) || near(&first, &second)) {
                    continue;
                }
                let fixing_near = !exact(&first, &second);
                let mut cands = vec![first, second];
                js_sort(&mut cands, |a, b| {
                    let (ap, bp) = (straight_collinear(edges, a), straight_collinear(edges, b));
                    if ap != bp {
                        return (ap as i32).cmp(&(bp as i32));
                    }
                    ((!b.at_start) as i32).cmp(&((!a.at_start) as i32))
                });
                for lane in cands {
                    for shift in shifts {
                        let Some(c) = shifted(edges, &lane, shift) else {
                            continue;
                        };
                        let Some(next) = terminal_lane(
                            &edges[lane.edge],
                            &c,
                            lane.edge,
                            lane.at_start,
                            nodes,
                            map,
                        ) else {
                            continue;
                        };
                        if lanes.iter().any(|o| {
                            o.edge != lane.edge
                                && (exact(&next, o) || (fixing_near && near(&next, o)))
                        }) {
                            continue;
                        }
                        edges[lane.edge].points = Some(c);
                        fixed = true;
                        break 'outer;
                    }
                }
            }
        }
        if !fixed {
            return;
        }
    }
}

/// Checks a candidate route against nodes, labels and the other routes, as the dogleg and
/// rail passes do: no node or label within the buffer, no shared run, no strict crossing.
fn candidate_is_safe(
    edges: &[LEdge],
    k: usize,
    cand: &[P],
    real: &[RectEntry],
    labels: &[RectEntry],
    buffer: f64,
    own_label: bool,
) -> bool {
    let e = &edges[k];
    let cs = segs(cand);
    if cs.len() + 1 != cand.len() {
        return false;
    }
    let ids: Vec<&str> = [e.start.as_str(), e.end.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    let own: Vec<&str> = if own_label {
        e.label_node_id.iter().map(String::as_str).collect()
    } else {
        Vec::new()
    };
    for s in &cs {
        if segment_hits_any_rect(s.a, s.b, real, &ids, -buffer)
            || segment_hits_any_rect(s.a, s.b, labels, &own, -buffer)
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
        let os = segs(&dedupe(op, EPS));
        for c in &cs {
            for s in &os {
                if same_axis_overlap_length(c, s, 0.5) >= MIN_SHARED
                    || segments_strictly_cross(c.a, c.b, s.a, s.b, EPS)
                {
                    return false;
                }
            }
        }
    }
    true
}

/// `EdgeReplacementMap`: routes some edges would take instead of their own.
type Replacements = Vec<(usize, Vec<P>)>;

fn points_with(edges: &[LEdge], k: usize, repl: &[(usize, Vec<P>)]) -> Vec<P> {
    match repl.iter().find(|(i, _)| *i == k) {
        Some((_, p)) => dedupe(p, EPS),
        None => dedupe(pts_of(&edges[k]), EPS),
    }
}

fn visible(edges: &[LEdge]) -> Vec<usize> {
    (0..edges.len())
        .filter(|&i| !edges[i].is_layout_only)
        .collect()
}

/// The visible routes' segments and bends, and the strict crossings between them, so the
/// crossings and bends with a few routes replaced are counted from the pairs those routes
/// take part in: the same counts as recounting every pair, in time linear in the routes.
struct Crossings {
    vis: Vec<usize>,
    segments: Vec<Vec<Segment>>,
    bends: Vec<usize>,
    total: usize,
    total_bends: usize,
}

impl Crossings {
    fn new(edges: &[LEdge], vis: &[usize]) -> Self {
        let points: Vec<Vec<P>> = vis.iter().map(|&k| points_with(edges, k, &[])).collect();
        let segments: Vec<Vec<Segment>> = points.iter().map(|p| segs(p)).collect();
        let bends: Vec<usize> = points.iter().map(|p| count_bends(p, EPS)).collect();
        let mut total = 0;
        for i in 0..segments.len() {
            for j in i + 1..segments.len() {
                total += crossings_between(&segments[i], &segments[j]);
            }
        }
        let total_bends = bends.iter().sum();
        Crossings {
            vis: vis.to_vec(),
            segments,
            bends,
            total,
            total_bends,
        }
    }

    /// The replaced routes, by their place in `vis`, with their segments and points.
    fn replaced(&self, repl: &[(usize, Vec<P>)]) -> Vec<(usize, Vec<P>)> {
        let mut out: Vec<(usize, Vec<P>)> = Vec::new();
        for (i, &k) in self.vis.iter().enumerate() {
            // The first replacement of an edge is the one `points_with` reads.
            if let Some((_, p)) = repl.iter().find(|(e, _)| *e == k) {
                out.push((i, dedupe(p, EPS)));
            }
        }
        out
    }

    /// `strictCrossingCount` with `repl`.
    fn count(&self, repl: &[(usize, Vec<P>)]) -> usize {
        let changed = self.replaced(repl);
        if changed.is_empty() {
            return self.total;
        }
        let new: Vec<Vec<Segment>> = changed.iter().map(|(_, p)| segs(p)).collect();
        let slot = |i: usize| changed.iter().position(|(c, _)| *c == i);
        let mut total = self.total;
        for (n, &(i, _)) in changed.iter().enumerate() {
            for j in 0..self.segments.len() {
                if j == i {
                    continue;
                }
                let other = slot(j);
                // A pair of two replaced routes is counted once, from its first route.
                if other.is_some_and(|m| m < n) {
                    continue;
                }
                total -= crossings_between(&self.segments[i], &self.segments[j]);
                let theirs = other.map_or(&self.segments[j], |m| &new[m]);
                total += crossings_between(&new[n], theirs);
            }
        }
        total
    }

    /// `totalBends` with `repl`.
    fn bends(&self, repl: &[(usize, Vec<P>)]) -> usize {
        let mut total = self.total_bends;
        for (i, p) in self.replaced(repl) {
            total = total - self.bends[i] + count_bends(&p, EPS);
        }
        total
    }
}

fn endpoint_ids(e: &LEdge) -> Vec<&str> {
    [e.start.as_str(), e.end.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect()
}

/// `collapseRedundantRectangularDoglegs`.
pub fn collapse_redundant_rectangular_doglegs(edges: &mut [LEdge], nodes: &[LNode], map: &NodeMap) {
    let (real, labels) = collect_node_rect_entries(map.values().map(|i| &nodes[i]));
    let without = |p: &[P], i: usize| -> Option<Vec<P>> {
        if i + 4 >= p.len() {
            return None;
        }
        let (p0, p1, p2, p3, p4) = (p[i], p[i + 1], p[i + 2], p[i + 3], p[i + 4]);
        let tv = is_horizontal(p0, p1, EPS)
            && is_vertical(p1, p2, EPS)
            && is_horizontal(p2, p3, EPS)
            && is_vertical(p3, p4, EPS)
            && same_x(p0, p3, EPS)
            && same_x(p0, p4, EPS)
            && same_x(p1, p2, EPS)
            && (p1.x - p0.x) * (p3.x - p2.x) < 0.0;
        let th = is_vertical(p0, p1, EPS)
            && is_horizontal(p1, p2, EPS)
            && is_vertical(p2, p3, EPS)
            && is_horizontal(p3, p4, EPS)
            && same_y(p0, p3, EPS)
            && same_y(p0, p4, EPS)
            && same_y(p1, p2, EPS)
            && (p1.y - p0.y) * (p3.y - p2.y) < 0.0;
        if tv || th {
            let mut v = p[..=i].to_vec();
            v.push(p4);
            v.extend_from_slice(&p[i + 5..]);
            return Some(dedupe(&v, EPS));
        }
        if i + 5 >= p.len() {
            return None;
        }
        let p5 = p[i + 5];
        let vd = is_vertical(p0, p1, EPS)
            && is_horizontal(p1, p2, EPS)
            && is_vertical(p2, p3, EPS)
            && is_horizontal(p3, p4, EPS)
            && is_vertical(p4, p5, EPS)
            && same_x(p0, p4, EPS)
            && same_x(p0, p5, EPS)
            && same_x(p2, p3, EPS)
            && (p2.x - p1.x) * (p4.x - p3.x) < 0.0;
        let hd = is_horizontal(p0, p1, EPS)
            && is_vertical(p1, p2, EPS)
            && is_horizontal(p2, p3, EPS)
            && is_vertical(p3, p4, EPS)
            && is_horizontal(p4, p5, EPS)
            && same_y(p0, p4, EPS)
            && same_y(p0, p5, EPS)
            && same_y(p2, p3, EPS)
            && (p2.y - p1.y) * (p4.y - p3.y) < 0.0;
        if !vd && !hd {
            return None;
        }
        let mut v = p[..=i].to_vec();
        v.push(p5);
        v.extend_from_slice(&p[i + 6..]);
        Some(dedupe(&v, EPS))
    };
    for _ in 0..8 {
        let mut fixed = false;
        'edges: for k in 0..edges.len() {
            if edges[k].is_layout_only {
                continue;
            }
            let p = dedupe(pts_of(&edges[k]), EPS);
            if p.len() < 5 {
                continue;
            }
            for i in 0..=p.len() - 5 {
                let Some(c) = without(&p, i) else { continue };
                if !candidate_is_safe(edges, k, &c, &real, &labels, 2.0, false) {
                    continue;
                }
                edges[k].points = Some(c);
                fixed = true;
                break 'edges;
            }
        }
        if !fixed {
            return;
        }
    }
}

/// `liftObstacleHuggingSameSideRails`.
pub fn lift_obstacle_hugging_same_side_rails(edges: &mut [LEdge], nodes: &[LNode], map: &NodeMap) {
    const BUFFER: f64 = 2.0;
    const CLEARANCE: f64 = 20.0;
    let (real, labels) = collect_node_rect_entries(map.values().map(|i| &nodes[i]));
    let vis = visible(edges);
    let middle_rail = |p: &[P]| -> Option<Segment> {
        let s = segs(p);
        if s.len() != 3 {
            return None;
        }
        let m = s[1];
        if s[0].horizontal == m.horizontal || s[2].horizontal == m.horizontal {
            return None;
        }
        Some(m)
    };
    let blockers = |e: &LEdge, rail: &Segment| -> Vec<Rect> {
        let ids = endpoint_ids(e);
        real.iter()
            .filter(|r| {
                if ids.contains(&r.id.as_str()) {
                    return false;
                }
                let rc = &r.rect;
                if rail.horizontal {
                    overlap_length(rail.a.x, rail.b.x, rc.left, rc.right) >= MIN_SHARED
                        && rail.a.y >= rc.top - BUFFER
                        && rail.a.y <= rc.bottom + BUFFER
                } else {
                    overlap_length(rail.a.y, rail.b.y, rc.top, rc.bottom) >= MIN_SHARED
                        && rail.a.x >= rc.left - BUFFER
                        && rail.a.x <= rc.right + BUFFER
                }
            })
            .map(|r| r.rect)
            .collect()
    };
    let moved = |p: &[P], rail: &Segment, coord: f64| -> Option<Vec<P>> {
        let mut c = p.to_vec();
        if rail.horizontal {
            c[rail.index].y = coord;
            c[rail.index + 1].y = coord;
        } else if rail.vertical {
            c[rail.index].x = coord;
            c[rail.index + 1].x = coord;
        } else {
            return None;
        }
        let s = simplify(dedupe(&c, EPS));
        (segs(&s).len() + 1 == s.len()).then_some(s)
    };
    let is_safe = |edges: &[LEdge], k: usize, cand: &[P], base: &Crossings| -> bool {
        let ids = endpoint_ids(&edges[k]);
        let cs = segs(cand);
        if cs.len() + 1 != cand.len() {
            return false;
        }
        for s in &cs {
            if segment_hits_any_rect(s.a, s.b, &real, &ids, -BUFFER)
                || segment_hits_any_rect(s.a, s.b, &labels, &[], -BUFFER)
            {
                return false;
            }
        }
        for &o in &vis {
            if o == k {
                continue;
            }
            let os = segs(&dedupe(pts_of(&edges[o]), EPS));
            for c in &cs {
                for s in &os {
                    if same_axis_overlap_length(c, s, 0.5) >= MIN_SHARED {
                        return false;
                    }
                }
            }
        }
        base.count(&[(k, cand.to_vec())]) <= base.total
    };
    for _ in 0..8 {
        let base = Crossings::new(edges, &vis);
        let mut fixed = false;
        'edges: for &k in &vis {
            let p = dedupe(pts_of(&edges[k]), EPS);
            let Some(rail) = middle_rail(&p) else {
                continue;
            };
            let b = blockers(&edges[k], &rail);
            if b.is_empty() {
                continue;
            }
            let coords = if rail.horizontal {
                [
                    b.iter().fold(f64::INFINITY, |m, r| jsnum::min(m, r.top)) - CLEARANCE,
                    b.iter()
                        .fold(f64::NEG_INFINITY, |m, r| jsnum::max(m, r.bottom))
                        + CLEARANCE,
                ]
            } else {
                [
                    b.iter().fold(f64::INFINITY, |m, r| jsnum::min(m, r.left)) - CLEARANCE,
                    b.iter()
                        .fold(f64::NEG_INFINITY, |m, r| jsnum::max(m, r.right))
                        + CLEARANCE,
                ]
            };
            for coord in coords {
                let Some(c) = moved(&p, &rail, coord) else {
                    continue;
                };
                if !is_safe(edges, k, &c, &base) {
                    continue;
                }
                edges[k].points = Some(c);
                fixed = true;
                break 'edges;
            }
        }
        if !fixed {
            return;
        }
    }
}

/// `liftRailsOffForeignEdgeLabels` (v13): a middle leg of a route that runs along another
/// edge's label moves just past the label, when that keeps the route's end legs, keeps it off
/// nodes and labels and other routes' tracks, and adds no crossings.
pub fn lift_rails_off_foreign_edge_labels(edges: &mut [LEdge], nodes: &[LNode], map: &NodeMap) {
    const BUFFER: f64 = 2.0;
    const CLEARANCE: f64 = edge_routing::ROUTE_TOUCH_TOLERANCE;
    let (real, labels) = collect_node_rect_entries(map.values().map(|i| &nodes[i]));
    if labels.is_empty() {
        return;
    }
    let vis = visible(edges);
    let mut segments_by: Vec<Vec<Segment>> = vis
        .iter()
        .map(|&k| segs(&dedupe(pts_of(&edges[k]), EPS)))
        .collect();
    let crossings_of = |own: &[Segment], others: &[&Vec<Segment>]| -> usize {
        let mut count = 0;
        for segments in others {
            for a in own {
                for b in segments.iter() {
                    if segments_strictly_cross(a.a, a.b, b.a, b.b, EPS) {
                        count += 1;
                    }
                }
            }
        }
        count
    };
    let rail_hugs = |rail: &Segment, r: &Rect| -> bool {
        if rail.horizontal {
            overlap_length(rail.a.x, rail.b.x, r.left, r.right) >= MIN_SHARED
                && rail.a.y >= r.top - BUFFER
                && rail.a.y <= r.bottom + BUFFER
        } else {
            overlap_length(rail.a.y, rail.b.y, r.top, r.bottom) >= MIN_SHARED
                && rail.a.x >= r.left - BUFFER
                && rail.a.x <= r.right + BUFFER
        }
    };
    let step = |from: P, to: P| -> (i8, i8) {
        let sign = |d: f64| -> i8 {
            if d.abs() < EPS {
                0
            } else if d > 0.0 {
                1
            } else if d < 0.0 {
                -1
            } else {
                2
            }
        };
        (sign(to.x - from.x), sign(to.y - from.y))
    };
    let keeps_terminal_legs = |points: &[P], c: &[P]| -> bool {
        if points.len() < 2 || c.len() < 2 {
            return false;
        }
        step(points[0], points[1]) == step(c[0], c[1])
            && step(points[points.len() - 2], points[points.len() - 1])
                == step(c[c.len() - 2], c[c.len() - 1])
    };
    let mut rails = 1;
    for s in &segments_by {
        rails += s.len().saturating_sub(2);
    }
    for _ in 0..rails {
        let mut fixed = false;
        'edges: for (vi, &k) in vis.iter().enumerate() {
            let points = dedupe(pts_of(&edges[k]), EPS);
            let segments = segments_by[vi].clone();
            if segments.len() + 1 != points.len() || segments.len() < 3 {
                continue;
            }
            let own_label = edges[k].label_node_id.clone();
            for rail in &segments[1..segments.len() - 1] {
                let Some(label) = labels
                    .iter()
                    .find(|e| Some(&e.id) != own_label.as_ref() && rail_hugs(rail, &e.rect))
                else {
                    continue;
                };
                let coord = if rail.horizontal { rail.a.y } else { rail.a.x };
                let (low, high) = if rail.horizontal {
                    (label.rect.top, label.rect.bottom)
                } else {
                    (label.rect.left, label.rect.right)
                };
                let mut coords = vec![low - CLEARANCE, high + CLEARANCE];
                js_sort(&mut coords, |a, b| {
                    jsnum::cmp((a - coord).abs() - (b - coord).abs())
                });
                let others: Vec<&Vec<Segment>> = segments_by
                    .iter()
                    .enumerate()
                    .filter(|(o, _)| *o != vi)
                    .map(|(_, s)| s)
                    .collect();
                let crossings = crossings_of(&segments, &others);
                for next in coords {
                    let mut moved = points.clone();
                    for i in [rail.index, rail.index + 1] {
                        if rail.horizontal {
                            moved[i].y = next;
                        } else {
                            moved[i].x = next;
                        }
                    }
                    let candidate = simplify(dedupe(&moved, EPS));
                    let cs = segs(&candidate);
                    if cs.len() + 1 != candidate.len() || !keeps_terminal_legs(&points, &candidate)
                    {
                        continue;
                    }
                    // `candidateIsSafe`.
                    let e = &edges[k];
                    let last = cs.len() - 1;
                    let own: Vec<&str> = own_label.iter().map(String::as_str).collect();
                    let hits = cs.iter().enumerate().any(|(i, s)| {
                        let ends: Vec<&str> = [
                            (i == 0).then_some(e.start.as_str()),
                            (i == last).then_some(e.end.as_str()),
                        ]
                        .into_iter()
                        .flatten()
                        .filter(|id| !id.is_empty())
                        .collect();
                        segment_hits_any_rect(s.a, s.b, &real, &ends, -BUFFER)
                            || segment_hits_any_rect(s.a, s.b, &labels, &own, -BUFFER)
                    });
                    if hits {
                        continue;
                    }
                    let shared = others.iter().any(|o| {
                        cs.iter().any(|a| {
                            o.iter()
                                .any(|b| same_axis_overlap_length(a, b, 0.5) >= MIN_SHARED)
                        })
                    });
                    if shared || crossings_of(&cs, &others) > crossings {
                        continue;
                    }
                    edges[k].points = Some(candidate);
                    segments_by[vi] = cs;
                    fixed = true;
                    break 'edges;
                }
            }
        }
        if !fixed {
            return;
        }
    }
}

fn valid_title_rect(n: &LNode) -> Option<Rect> {
    let r = n.group_title_rect?;
    let finite =
        r.left.is_finite() && r.right.is_finite() && r.top.is_finite() && r.bottom.is_finite();
    (finite && r.right > r.left && r.bottom > r.top).then_some(r)
}

fn finite_positive(v: Option<f64>, size: Option<f64>) -> Option<(f64, f64)> {
    let (v, s) = (v?, size?);
    (v.is_finite() && s.is_finite() && s > 0.0).then_some((v, s))
}

fn lane_titles(nodes: &[LNode], map: &NodeMap, direction: &str, left: bool) -> Vec<(usize, Rect)> {
    let values: Vec<LNode> = map.values().map(|i| nodes[i].clone()).collect();
    let model = LaneModel::build(&values);
    let dir = direction.to_uppercase();
    map.values()
        .filter_map(|i| {
            let n = &nodes[i];
            if !model.is_lane(&n.id) {
                return None;
            }
            if left {
                if dir != "LR" && dir != "RL" {
                    return None;
                }
            } else if dir == "LR" || dir == "RL" {
                return None;
            }
            let rect = valid_title_rect(n)?;
            if left {
                finite_positive(n.x, n.width)?;
            } else {
                finite_positive(n.y, n.height)?;
            }
            let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
            if left {
                if w <= 0.0 || h < w {
                    return None;
                }
            } else if h <= 0.0 || w < h {
                return None;
            }
            Some((i, rect))
        })
        .collect()
}

fn h_hits_title(s: &Segment, r: &Rect) -> bool {
    s.horizontal
        && s.a.y >= r.top - EPS
        && s.a.y <= r.bottom + EPS
        && overlap_length(s.a.x, s.b.x, r.left, r.right) >= MIN_SHARED
}

fn v_hits_title(s: &Segment, r: &Rect) -> bool {
    s.vertical
        && s.a.x >= r.left - EPS
        && s.a.x <= r.right + EPS
        && overlap_length(s.a.y, s.b.y, r.top, r.bottom) >= MIN_SHARED
}

/// `liftTopLaneTitleBandsAboveRails`.
pub fn lift_top_lane_title_bands_above_rails(
    edges: &[LEdge],
    nodes: &mut [LNode],
    map: &NodeMap,
    direction: &str,
) {
    const CLEARANCE: f64 = 4.0;
    let lanes = lane_titles(nodes, map, direction, false);
    if lanes.is_empty() {
        return;
    }
    let mut delta: f64 = 0.0;
    for e in edges.iter().filter(|e| !e.is_layout_only) {
        for s in segs(&dedupe(pts_of(e), EPS)) {
            for (_, r) in &lanes {
                if h_hits_title(&s, r) {
                    delta = jsnum::max(delta, r.bottom - s.a.y + CLEARANCE);
                }
            }
        }
    }
    if delta <= EPS {
        return;
    }
    for (i, r) in lanes {
        let n = &mut nodes[i];
        let Some((y, h)) = finite_positive(n.y, n.height) else {
            continue;
        };
        n.y = Some(y - delta / 2.0);
        n.height = Some(h + delta);
        n.group_title_rect = Some(Rect {
            top: r.top - delta,
            bottom: r.bottom - delta,
            ..r
        });
    }
}

/// `shiftLeftLaneTitleBandsLeftOfRails`.
pub fn shift_left_lane_title_bands_left_of_rails(
    edges: &[LEdge],
    nodes: &mut [LNode],
    map: &NodeMap,
    direction: &str,
) {
    const CLEARANCE: f64 = 4.0;
    let lanes = lane_titles(nodes, map, direction, true);
    if lanes.is_empty() {
        return;
    }
    let mut delta: f64 = 0.0;
    for e in edges.iter().filter(|e| !e.is_layout_only) {
        for s in segs(&dedupe(pts_of(e), EPS)) {
            for (_, r) in &lanes {
                if v_hits_title(&s, r) {
                    delta = jsnum::max(delta, r.right - s.a.x + CLEARANCE);
                } else if h_hits_title(&s, r) {
                    delta = jsnum::max(delta, r.right - jsnum::min(s.a.x, s.b.x) + CLEARANCE);
                }
            }
        }
    }
    if delta <= EPS {
        return;
    }
    for (i, r) in lanes {
        let n = &mut nodes[i];
        let Some((x, w)) = finite_positive(n.x, n.width) else {
            continue;
        };
        n.x = Some(x - delta / 2.0);
        n.width = Some(w + delta);
        n.group_title_rect = Some(Rect {
            left: r.left - delta,
            right: r.right - delta,
            ..r
        });
    }
}

/// `swapDestinationTerminalTailsToReduceCrossings`.
pub fn swap_destination_terminal_tails(edges: &mut [LEdge], nodes: &[LNode], map: &NodeMap) {
    const BUFFER: f64 = 2.0;
    let (real, _) = collect_node_rect_entries(map.values().map(|i| &nodes[i]));
    let vis = visible(edges);
    let tail_of = |edges: &[LEdge], k: usize| -> Option<(P, P)> {
        let p = points_with(edges, k, &[]);
        if p.len() < 4 {
            return None;
        }
        let (ts, t) = (p[p.len() - 2], p[p.len() - 1]);
        (is_horizontal(ts, t, EPS) || is_vertical(ts, t, EPS)).then_some((ts, t))
    };
    let with_tail = |edges: &[LEdge], k: usize, tail: (P, P)| -> Option<Vec<P>> {
        let p = points_with(edges, k, &[]);
        if p.len() < 3 {
            return None;
        }
        let (start, turn) = (p[0], p[1]);
        let connector = if is_horizontal(start, turn, EPS) {
            P::new(turn.x, tail.0.y)
        } else if is_vertical(start, turn, EPS) {
            P::new(tail.0.x, turn.y)
        } else {
            return None;
        };
        let c = simplify(dedupe(&[start, turn, connector, tail.0, tail.1], EPS));
        (segs(&c).len() + 1 == c.len()).then_some(c)
    };
    let is_safe = |edges: &[LEdge], k: usize, path: &[P], repl: &[(usize, Vec<P>)]| -> bool {
        let ids = endpoint_ids(&edges[k]);
        let ps = segs(path);
        // v13 (#636): the destination is exempt only on the swapped-in last leg.
        let destination: Vec<RectEntry> = real
            .iter()
            .filter(|r| r.id == edges[k].end)
            .cloned()
            .collect();
        let last = ps.len().saturating_sub(1);
        if ps.iter().enumerate().any(|(i, s)| {
            segment_hits_any_rect(s.a, s.b, &real, &ids, -BUFFER)
                || (i < last && segment_hits_any_rect(s.a, s.b, &destination, &[], -BUFFER))
        }) {
            return false;
        }
        for &o in &vis {
            if o == k {
                continue;
            }
            let os = segs(&points_with(edges, o, repl));
            for c in &ps {
                for s in &os {
                    if same_axis_overlap_length(c, s, 0.5) >= MIN_SHARED {
                        return false;
                    }
                }
            }
        }
        true
    };
    for _ in 0..4 {
        let base = Crossings::new(edges, &vis);
        let current = base.total;
        if current == 0 {
            return;
        }
        let mut best_bends = base.total_bends;
        let mut best: Option<Replacements> = None;
        let mut best_crossings = current;
        // Edges by destination, in first-seen order.
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        for &k in &vis {
            let dst = &edges[k].end;
            if dst.is_empty() || map.get(dst).is_none() || points_with(edges, k, &[]).len() < 4 {
                continue;
            }
            match groups.iter_mut().find(|(d, _)| d == dst) {
                Some((_, g)) => g.push(k),
                None => groups.push((dst.clone(), vec![k])),
            }
        }
        for (_, g) in &groups {
            for i in 0..g.len() {
                for j in i + 1..g.len() {
                    let (a, b) = (g[i], g[j]);
                    let (Some(ta), Some(tb)) = (tail_of(edges, a), tail_of(edges, b)) else {
                        continue;
                    };
                    let (Some(ca), Some(cb)) = (with_tail(edges, a, tb), with_tail(edges, b, ta))
                    else {
                        continue;
                    };
                    let repl = vec![(a, ca.clone()), (b, cb.clone())];
                    if !is_safe(edges, a, &ca, &repl) || !is_safe(edges, b, &cb, &repl) {
                        continue;
                    }
                    let c = base.count(&repl);
                    let bends = base.bends(&repl);
                    if c >= current
                        || c > best_crossings
                        || (c == best_crossings && bends >= best_bends)
                    {
                        continue;
                    }
                    best = Some(repl);
                    best_crossings = c;
                    best_bends = bends;
                }
            }
        }
        let Some(best) = best else { return };
        for (k, p) in best {
            edges[k].points = Some(p);
        }
    }
}

#[derive(Debug, Clone)]
struct ExternalRail {
    edge: usize,
    points: Vec<P>,
    segment: usize,
    vertical: bool,
    side: Side,
    coord: f64,
    min: f64,
    max: f64,
}

/// `reassignCrossingExternalRailChannels`.
pub fn reassign_crossing_external_rail_channels(
    edges: &mut [LEdge],
    nodes: &[LNode],
    map: &NodeMap,
) {
    const BUFFER: f64 = 2.0;
    const RAIL_CHANNEL_GAP: f64 = 12.0;
    const MAX_EXHAUSTIVE_COMPONENT: usize = 6;
    let (real, labels) = collect_node_rect_entries(map.values().map(|i| &nodes[i]));
    let vis = visible(edges);
    let end_rects = |e: &LEdge| -> Option<(Rect, Rect)> {
        let s = node_of(nodes, map, &e.start).and_then(rect_of_node)?;
        let d = node_of(nodes, map, &e.end).and_then(rect_of_node)?;
        Some((s, d))
    };
    let rail_for = |e: &LEdge, k: usize, points: &[P], s: &Segment| -> Option<ExternalRail> {
        if s.index == 0 || s.index + 2 >= points.len() {
            return None;
        }
        let (sr, dr) = end_rects(e)?;
        if s.vertical {
            let coord = s.a.x;
            let side = if coord < jsnum::min(sr.left, dr.left) - EPS {
                Side::Left
            } else if coord > jsnum::max(sr.right, dr.right) + EPS {
                Side::Right
            } else {
                return None;
            };
            return Some(ExternalRail {
                edge: k,
                points: points.to_vec(),
                segment: s.index,
                vertical: true,
                side,
                coord,
                min: jsnum::min(s.a.y, s.b.y),
                max: jsnum::max(s.a.y, s.b.y),
            });
        }
        if s.horizontal {
            let coord = s.a.y;
            let side = if coord < jsnum::min(sr.top, dr.top) - EPS {
                Side::Top
            } else if coord > jsnum::max(sr.bottom, dr.bottom) + EPS {
                Side::Bottom
            } else {
                return None;
            };
            return Some(ExternalRail {
                edge: k,
                points: points.to_vec(),
                segment: s.index,
                vertical: false,
                side,
                coord,
                min: jsnum::min(s.a.x, s.b.x),
                max: jsnum::max(s.a.x, s.b.x),
            });
        }
        None
    };
    let interact = |a: &ExternalRail, b: &ExternalRail| {
        a.edge != b.edge
            && a.vertical == b.vertical
            && a.side == b.side
            && overlap_length(a.min, a.max, b.min, b.max) >= MIN_SHARED
    };
    let assignments_for = |comp: &[&ExternalRail]| -> Vec<Vec<f64>> {
        let current: Vec<f64> = comp.iter().map(|r| r.coord).collect();
        let mut coords: Vec<f64> = Vec::new();
        for r in comp {
            if !coords.iter().any(|c| (c - r.coord).abs() < EPS) {
                coords.push(r.coord);
            }
        }
        while coords.len() < comp.len() {
            let min = coords.iter().fold(f64::INFINITY, |m, &c| jsnum::min(m, c));
            let max = coords
                .iter()
                .fold(f64::NEG_INFINITY, |m, &c| jsnum::max(m, c));
            let gap = RAIL_CHANNEL_GAP * (comp.len() - coords.len()) as f64;
            coords.push(if matches!(comp[0].side, Side::Left | Side::Top) {
                min - gap
            } else {
                max + gap
            });
        }
        let mut out = Vec::new();
        if comp.len() <= MAX_EXHAUSTIVE_COMPONENT {
            fn visit(
                coords: &[f64],
                current: &[f64],
                used: &mut Vec<bool>,
                next: &mut Vec<f64>,
                out: &mut Vec<Vec<f64>>,
            ) {
                if next.len() == current.len() {
                    if next.iter().zip(current).any(|(c, k)| (c - k).abs() >= EPS) {
                        out.push(next.clone());
                    }
                    return;
                }
                for i in 0..coords.len() {
                    if used[i] {
                        continue;
                    }
                    used[i] = true;
                    next.push(coords[i]);
                    visit(coords, current, used, next, out);
                    next.pop();
                    used[i] = false;
                }
            }
            let mut used = vec![false; coords.len()];
            visit(&coords, &current, &mut used, &mut Vec::new(), &mut out);
            return out;
        }
        for i in 0..current.len() {
            for j in i + 1..current.len() {
                let mut a = current.clone();
                a.swap(i, j);
                out.push(a);
            }
        }
        out
    };
    let replacements_for = |comp: &[&ExternalRail], assignment: &[f64]| -> Option<Replacements> {
        let mut drafts: Vec<(usize, Vec<P>)> = Vec::new();
        for (i, r) in comp.iter().enumerate() {
            let pos = match drafts.iter().position(|(k, _)| *k == r.edge) {
                Some(p) => p,
                None => {
                    drafts.push((r.edge, r.points.clone()));
                    drafts.len() - 1
                }
            };
            let p = &mut drafts[pos].1;
            if r.segment + 1 >= p.len() {
                return None;
            }
            if r.vertical {
                p[r.segment].x = assignment[i];
                p[r.segment + 1].x = assignment[i];
            } else {
                p[r.segment].y = assignment[i];
                p[r.segment + 1].y = assignment[i];
            }
        }
        let mut out = Vec::new();
        for (k, p) in drafts {
            let s = simplify(dedupe(&p, EPS));
            if segs(&s).len() + 1 != s.len() {
                return None;
            }
            out.push((k, s));
        }
        Some(out)
    };
    let hits_rect = |e: &LEdge, segments: &[Segment]| -> bool {
        let ids = endpoint_ids(e);
        segments.iter().any(|s| {
            segment_hits_any_rect(s.a, s.b, &real, &ids, -BUFFER)
                || segment_hits_any_rect(s.a, s.b, &labels, &[], -BUFFER)
        })
    };
    let overlaps = |a: &[Segment], b: &[Segment]| -> bool {
        a.iter().any(|s| {
            b.iter()
                .any(|t| same_axis_overlap_length(s, t, 0.5) >= MIN_SHARED)
        })
    };
    // The place of each edge in `vis`.
    let mut place: Vec<Option<usize>> = vec![None; edges.len()];
    for (i, &k) in vis.iter().enumerate() {
        place[k] = Some(i);
    }
    // Whether the routes with `repl` keep off the nodes and labels and run along no other
    // route, as upstream checks every replaced route against every visible one. A replaced
    // route whose points are its current ones (most of a component's) is checked from
    // `fixed`, worked out once per round: `fixed.0[i]` whether route `i` runs through a node
    // or label, `fixed.1[i]` the routes it runs along. The routes that really move are
    // returned, which count the same crossings and bends as `repl`.
    let is_safe = |edges: &[LEdge],
                   repl: &[(usize, Vec<P>)],
                   current: &[Vec<P>],
                   fixed: &(Vec<bool>, Vec<Vec<usize>>)|
     -> Option<Replacements> {
        let mut moved: Replacements = Vec::new();
        let mut kept: Vec<usize> = Vec::new();
        for (k, p) in repl {
            match place[*k] {
                Some(i) if *p == current[i] => kept.push(i),
                _ => moved.push((*k, p.clone())),
            }
        }
        if kept.iter().any(|&i| fixed.0[i]) {
            return None;
        }
        for (k, p) in &moved {
            if hits_rect(&edges[*k], &segs(p)) {
                return None;
            }
        }
        let is_moved = |i: usize| moved.iter().any(|(k, _)| place[*k] == Some(i));
        if kept
            .iter()
            .any(|&i| fixed.1[i].iter().any(|&j| !is_moved(j)))
        {
            return None;
        }
        for (k, _) in &moved {
            let Some(i) = place[*k] else { continue };
            let mine = segs(&points_with(edges, *k, &moved));
            for (j, &o) in vis.iter().enumerate() {
                if j != i && overlaps(&mine, &segs(&points_with(edges, o, &moved))) {
                    return None;
                }
            }
        }
        Some(moved)
    };

    for _ in 0..4 {
        let base = Crossings::new(edges, &vis);
        let current = base.total;
        if current == 0 {
            return;
        }
        let now: Vec<Vec<P>> = vis.iter().map(|&k| points_with(edges, k, &[])).collect();
        let fixed = {
            let segments: Vec<Vec<Segment>> = now.iter().map(|p| segs(p)).collect();
            let through: Vec<bool> = vis
                .iter()
                .zip(&segments)
                .map(|(&k, s)| hits_rect(&edges[k], s))
                .collect();
            let mut along: Vec<Vec<usize>> = vec![Vec::new(); vis.len()];
            for i in 0..vis.len() {
                for j in i + 1..vis.len() {
                    if overlaps(&segments[i], &segments[j]) {
                        along[i].push(j);
                        along[j].push(i);
                    }
                }
            }
            (through, along)
        };
        let mut best: Option<Replacements> = None;
        let mut best_crossings = current;
        let mut best_bends = base.total_bends;
        let mut best_displacement = f64::INFINITY;
        let mut rails: Vec<ExternalRail> = Vec::new();
        for &k in &vis {
            let p = points_with(edges, k, &[]);
            for s in segs(&p) {
                if let Some(r) = rail_for(&edges[k], k, &p, &s) {
                    rails.push(r);
                }
            }
        }
        let mut seen = vec![false; rails.len()];
        let mut components: Vec<Vec<usize>> = Vec::new();
        for start in 0..rails.len() {
            if seen[start] {
                continue;
            }
            let mut queue = vec![start];
            let mut comp = Vec::new();
            seen[start] = true;
            while let Some(c) = queue.pop() {
                comp.push(c);
                for n in 0..rails.len() {
                    if !seen[n] && interact(&rails[c], &rails[n]) {
                        seen[n] = true;
                        queue.push(n);
                    }
                }
            }
            if comp.len() > 1 {
                components.push(comp);
            }
        }
        for comp in &components {
            let comp: Vec<&ExternalRail> = comp.iter().map(|&i| &rails[i]).collect();
            for a in assignments_for(&comp) {
                let Some(repl) = replacements_for(&comp, &a) else {
                    continue;
                };
                let Some(moved) = is_safe(edges, &repl, &now, &fixed) else {
                    continue;
                };
                let c = base.count(&moved);
                if c >= current {
                    continue;
                }
                let bends = base.bends(&moved);
                let disp: f64 = comp.iter().zip(&a).map(|(r, x)| (x - r.coord).abs()).sum();
                if c > best_crossings
                    || (c == best_crossings
                        && (bends > best_bends
                            || (bends == best_bends && disp >= best_displacement)))
                {
                    continue;
                }
                best = Some(repl);
                best_crossings = c;
                best_bends = bends;
                best_displacement = disp;
            }
        }
        let Some(best) = best else { return };
        for (k, p) in best {
            edges[k].points = Some(p);
        }
    }
}

fn path_length(p: &[P]) -> f64 {
    segs(p)
        .iter()
        .fold(0.0, |s, g| s + jsnum::hypot(g.a.x - g.b.x, g.a.y - g.b.y))
}

/// FNV-1a: a fixed, fast hash for the candidate keys (sets only test membership, so the
/// hash decides nothing about the output).
#[derive(Default)]
struct Fnv(u64);

impl Hasher for Fnv {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut h = if self.0 == 0 {
            0xcbf2_9ce4_8422_2325
        } else {
            self.0
        };
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        self.0 = h;
    }
}

type HashSet<T> = StdHashSet<T, BuildHasherDefault<Fnv>>;

/// The points as `toFixed(3)` writes them, which upstream joins into a key.
fn points_key(p: &[P]) -> Vec<FixedKey> {
    p.iter()
        .flat_map(|q| [to_fixed_key(q.x, 3), to_fixed_key(q.y, 3)])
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

/// `Math.sign(a) !== Math.sign(b)`, NaN included.
fn signs_differ(a: f64, b: f64) -> bool {
    let (x, y) = (sign(a), sign(b));
    !(x == y)
}

fn end_rects_of(e: &LEdge, nodes: &[LNode], map: &NodeMap) -> Vec<Rect> {
    endpoint_ids(e)
        .into_iter()
        .filter_map(|id| map.get(id).and_then(|i| rect_of_node(&nodes[i])))
        .collect()
}

/// Whether `inner` runs on the same line as `outer` and between its ends, in either direction.
fn segment_lies_within(inner: &Segment, outer: &Segment) -> bool {
    let within = |v: f64, a: f64, b: f64| v >= a.min(b) - EPS && v <= a.max(b) + EPS;
    if inner.horizontal && outer.horizontal && (inner.a.y - outer.a.y).abs() < EPS {
        return within(inner.a.x, outer.a.x, outer.b.x) && within(inner.b.x, outer.a.x, outer.b.x);
    }
    if inner.vertical && outer.vertical && (inner.a.x - outer.a.x).abs() < EPS {
        return within(inner.a.y, outer.a.y, outer.b.y) && within(inner.b.y, outer.a.y, outer.b.y);
    }
    false
}

/// `shortcutRedundantOrthogonalJogs`.
pub fn shortcut_redundant_orthogonal_jogs(edges: &mut [LEdge], nodes: &[LNode], map: &NodeMap) {
    const BUFFER: f64 = 2.0;
    let (real, labels) = collect_node_rect_entries(map.values().map(|i| &nodes[i]));
    let vis = visible(edges);
    let along_border = |s: &Segment, r: &Rect| {
        if s.horizontal {
            let on = (s.a.y - r.top).abs() < 1.0 || (s.a.y - r.bottom).abs() < 1.0;
            return on && overlap_length(s.a.x, s.b.x, r.left, r.right) >= MIN_SHARED;
        }
        if s.vertical {
            let on = (s.a.x - r.left).abs() < 1.0 || (s.a.x - r.right).abs() < 1.0;
            return on && overlap_length(s.a.y, s.b.y, r.top, r.bottom) >= MIN_SHARED;
        }
        false
    };
    let candidates_at = |p: &[P], i: usize| -> Vec<Vec<P>> {
        if i + 3 >= p.len() {
            return Vec::new();
        }
        let (p0, p1, p2, p3) = (p[i], p[i + 1], p[i + 2], p[i + 3]);
        let hvh =
            is_horizontal(p0, p1, EPS) && is_vertical(p1, p2, EPS) && is_horizontal(p2, p3, EPS);
        let vhv =
            is_vertical(p0, p1, EPS) && is_horizontal(p1, p2, EPS) && is_vertical(p2, p3, EPS);
        if !hvh && !vhv {
            return Vec::new();
        }
        let oppose = if hvh {
            signs_differ(p1.x - p0.x, p3.x - p2.x)
        } else {
            signs_differ(p1.y - p0.y, p3.y - p2.y)
        };
        if !oppose {
            return Vec::new();
        }
        let raw: Vec<Vec<P>> = if same_x(p0, p3, EPS) || same_y(p0, p3, EPS) {
            let mut v = p[..=i].to_vec();
            v.extend_from_slice(&p[i + 3..]);
            vec![v]
        } else {
            [P::new(p0.x, p3.y), P::new(p3.x, p0.y)]
                .into_iter()
                .map(|c| {
                    let mut v = p[..=i].to_vec();
                    v.push(c);
                    v.extend_from_slice(&p[i + 3..]);
                    v
                })
                .collect()
        };
        let mut seen: HashSet<Vec<FixedKey>> = HashSet::default();
        raw.into_iter()
            .map(|c| simplify(dedupe(&c, EPS)))
            .filter(|c| {
                if segs(c).len() + 1 != c.len() || !c.iter().any(|&q| same_point(q, p3, EPS)) {
                    return false;
                }
                let key = points_key(c);
                if seen.contains(&key) {
                    return false;
                }
                seen.insert(key);
                true
            })
            .collect()
    };
    let is_safe = |edges: &[LEdge], k: usize, cand: &[P], base: &Crossings| -> bool {
        let ids = endpoint_ids(&edges[k]);
        let ends = end_rects_of(&edges[k], nodes, map);
        let cs = segs(cand);
        // v13: a run along a box border that lies within a run the route already has is not the
        // shortcut's doing, whichever way it points.
        let mut current: Option<Vec<Segment>> = None;
        for s in &cs {
            if segment_hits_any_rect(s.a, s.b, &real, &ids, -BUFFER)
                || segment_hits_any_rect(s.a, s.b, &labels, &[], -BUFFER)
            {
                return false;
            }
            if ends.iter().any(|r| along_border(s, r)) {
                let now = current.get_or_insert_with(|| segs(&points_with(edges, k, &[])));
                if !now.iter().any(|c| segment_lies_within(s, c)) {
                    return false;
                }
            }
        }
        for &o in &vis {
            if o == k {
                continue;
            }
            let os = segs(&points_with(edges, o, &[]));
            for c in &cs {
                for s in &os {
                    if same_axis_overlap_length(c, s, 0.5) >= MIN_SHARED {
                        return false;
                    }
                }
            }
        }
        base.count(&[(k, cand.to_vec())]) <= base.total
    };
    // v13 (#683): whether a route runs through `rect`, the box of its own start or end, not
    // only touching it. A shortcut must not make a route run through either box it did not
    // already run through (mermaid-js/mermaid#8698).
    let enters_rect = |points: &[P], r: &Rect| {
        segs(points)
            .iter()
            .any(|s| segment_overlaps_rect(s.a, s.b, r, -BUFFER))
    };
    let enters_another_end_box = |e: &LEdge, cur: &[P], cand: &[P]| {
        end_rects_of(e, nodes, map)
            .iter()
            .any(|r| !enters_rect(cur, r) && enters_rect(cand, r))
    };
    for _ in 0..8 {
        let base = Crossings::new(edges, &vis);
        let current = base.total;
        let mut best: Option<(usize, Vec<P>)> = None;
        let mut best_crossings = current;
        let mut best_bends = usize::MAX;
        let mut best_length = f64::INFINITY;
        for &k in &vis {
            let cur = points_with(edges, k, &[]);
            let cur_bends = count_bends(&cur, EPS);
            let cur_len = path_length(&cur);
            if cur.len() < 4 {
                continue;
            }
            for i in 0..=cur.len() - 4 {
                for c in candidates_at(&cur, i) {
                    let bends = count_bends(&c, EPS);
                    let len = path_length(&c);
                    let improves = bends < cur_bends || (bends == cur_bends && len < cur_len - EPS);
                    if !improves
                        || enters_another_end_box(&edges[k], &cur, &c)
                        || !is_safe(edges, k, &c, &base)
                    {
                        continue;
                    }
                    let crossings = base.count(&[(k, c.clone())]);
                    if crossings > best_crossings
                        || (crossings == best_crossings
                            && (bends > best_bends || (bends == best_bends && len >= best_length)))
                    {
                        continue;
                    }
                    best = Some((k, c));
                    best_crossings = crossings;
                    best_bends = bends;
                    best_length = len;
                }
            }
        }
        let Some((k, p)) = best else { return };
        edges[k].points = Some(p);
    }
}

fn manhattan_length(p: &[P]) -> f64 {
    let mut s = 0.0;
    for w in p.windows(2) {
        s = s + (w[1].x - w[0].x).abs() + (w[1].y - w[0].y).abs();
    }
    s
}

/// The box of segments' endpoints, NaN left out: a segment with a NaN coordinate never
/// crosses, so the box still holds every crossing the others make.
fn segments_box(s: &[Segment]) -> (f64, f64, f64, f64) {
    s.iter().fold(
        (
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ),
        |b, s| {
            (
                b.0.min(s.a.x).min(s.b.x),
                b.1.min(s.a.y).min(s.b.y),
                b.2.max(s.a.x).max(s.b.x),
                b.3.max(s.a.y).max(s.b.y),
            )
        },
    )
}

fn crossings_between(a: &[Segment], b: &[Segment]) -> usize {
    // A strict crossing lies within `EPS` of both routes' boxes.
    let (p, q) = (segments_box(a), segments_box(b));
    if p.2 + EPS < q.0 || q.2 + EPS < p.0 || p.3 + EPS < q.1 || q.3 + EPS < p.1 {
        return 0;
    }
    let mut c = 0;
    for x in a {
        for y in b {
            if segments_strictly_cross(x.a, x.b, y.a, y.b, EPS) {
                c += 1;
            }
        }
    }
    c
}

/// A crossing snapshot: the count, the crossing pairs (as positions in the visible edges),
/// and the crossing edges in order.
struct Snapshot {
    count: usize,
    pairs: Vec<(usize, usize, usize)>,
    edges: Vec<usize>,
}

/// A candidate route with its segments, crossings, bends and length.
type Scored = (Vec<P>, Vec<Segment>, usize, usize, f64);

#[derive(Debug, Clone)]
struct PairCandidate {
    path: Vec<P>,
    shape: RouteShape,
    segments: Vec<Segment>,
    conflicts: Vec<usize>,
    total_bends: usize,
    length: f64,
}

/// The outer tracks candidates are built on: the diagram's, or while an edge is brought back
/// into its lane, that lane's own.
#[derive(Debug, Clone, Copy)]
struct Tracks {
    top: f64,
    bottom: f64,
    left: f64,
    right: f64,
}

impl Tracks {
    fn side(&self, s: Side) -> f64 {
        match s {
            Side::Top => self.top,
            Side::Bottom => self.bottom,
            Side::Left => self.left,
            Side::Right => self.right,
        }
    }
}

/// `resolveRenderedOrthogonalCrossings`.
pub fn resolve_rendered_orthogonal_crossings(edges: &mut [LEdge], nodes: &[LNode], map: &NodeMap) {
    const ANCHOR: f64 = 20.0;
    const EXTRA_CHANNEL_COUNT: usize = 2;
    const MAX_PAIR_CANDIDATES_PER_EDGE: usize = 48;
    const SIDES: [Side; 4] = [Side::Top, Side::Bottom, Side::Left, Side::Right];

    // (id, cx, cy, rect)
    let mut real_nodes: Vec<(String, f64, f64, Rect)> = Vec::new();
    for i in map.values() {
        let n = &nodes[i];
        if n.is_group || n.is_edge_label {
            continue;
        }
        let Some(r) = rect_of_node(n) else { continue };
        real_nodes.push((n.id.clone(), n.x.unwrap_or(0.0), n.y.unwrap_or(0.0), r));
    }
    if real_nodes.is_empty() {
        return;
    }
    let info = |id: &str| real_nodes.iter().rev().find(|n| n.0 == id);
    let real: Vec<RectEntry> = real_nodes
        .iter()
        .map(|n| RectEntry {
            id: n.0.clone(),
            rect: n.3,
        })
        .collect();
    let fold = |f: fn(&Rect) -> f64, init: f64, pick: fn(f64, f64) -> f64| {
        real_nodes.iter().fold(init, |m, n| pick(m, f(&n.3)))
    };
    let outside_tracks = Tracks {
        top: fold(|r| r.top, f64::INFINITY, jsnum::min) - ANCHOR,
        bottom: fold(|r| r.bottom, f64::NEG_INFINITY, jsnum::max) + ANCHOR,
        left: fold(|r| r.left, f64::INFINITY, jsnum::min) - ANCHOR,
        right: fold(|r| r.right, f64::NEG_INFINITY, jsnum::max) + ANCHOR,
    };
    let outward_tracks = |t: &Tracks, s: Side| -> Vec<f64> {
        let o = if matches!(s, Side::Left | Side::Top) {
            -1.0
        } else {
            1.0
        };
        (0..=EXTRA_CHANNEL_COUNT)
            .map(|c| t.side(s) + o * ANCHOR * c as f64)
            .collect()
    };
    let vis = visible(edges);
    // v13 (#683): the routes as they came in, for keeping same-lane edges inside their lane.
    let routed_before: Vec<Vec<P>> = vis.iter().map(|&k| points_with(edges, k, &[])).collect();

    let snapshot = |edges: &[LEdge]| -> Snapshot {
        let all: Vec<Vec<Segment>> = vis
            .iter()
            .map(|&k| segs(&points_with(edges, k, &[])))
            .collect();
        let mut count = 0;
        let mut pairs = Vec::new();
        let mut order: Vec<usize> = Vec::new();
        for i in 0..vis.len() {
            for j in i + 1..vis.len() {
                let c = crossings_between(&all[i], &all[j]);
                if c > 0 {
                    count += c;
                    pairs.push((i, j, c));
                    for x in [i, j] {
                        if !order.contains(&x) {
                            order.push(x);
                        }
                    }
                }
            }
        }
        order.sort_unstable();
        Snapshot {
            count,
            pairs,
            edges: order,
        }
    };
    // A candidate meets a node: another node's box with its buffer, or the inside of one of its
    // own two (#1426). A route may end on its boxes' borders but not run through them.
    let hits_node = |e: &LEdge, path: &[P]| {
        let ids = endpoint_ids(e);
        let own: Vec<Rect> = ids.iter().filter_map(|id| info(id).map(|n| n.3)).collect();
        segs(path).iter().any(|s| {
            segment_hits_any_rect(s.a, s.b, &real, &ids, -2.0)
                || own.iter().any(|r| segment_overlaps_rect(s.a, s.b, r, -1.0))
        })
    };
    let push = |c: &mut Vec<Vec<P>>, p: Vec<P>| {
        let s = simplify(dedupe(&p, EPS));
        if segs(&s).len() + 1 == s.len() {
            c.push(s);
        }
    };
    let candidates_for_sides = |t: &Tracks, src: P, ss: Side, dst: P, ds: Side| -> Vec<Vec<P>> {
        let mut c: Vec<Vec<P>> = Vec::new();
        if let Some(base) = build_port_path(src, ss, dst, ds, ANCHOR, EPS) {
            push(&mut c, base);
        }
        if ss == ds {
            let o = if matches!(ss, Side::Left | Side::Top) {
                -1.0
            } else {
                1.0
            };
            let local = match ss {
                Side::Left => jsnum::min(src.x, dst.x) - ANCHOR,
                Side::Right => jsnum::max(src.x, dst.x) + ANCHOR,
                Side::Top => jsnum::min(src.y, dst.y) - ANCHOR,
                Side::Bottom => jsnum::max(src.y, dst.y) + ANCHOR,
            };
            for seed in [local, t.side(ss)] {
                for ch in 0..=EXTRA_CHANNEL_COUNT {
                    push(
                        &mut c,
                        build_same_side_track_path(src, ss, dst, seed + o * ANCHOR * ch as f64),
                    );
                }
            }
        }
        let sh = !ss.is_horizontal();
        let dh = !ds.is_horizontal();
        if sh && !dh {
            for x in outward_tracks(t, ss) {
                for y in outward_tracks(t, ds) {
                    push(
                        &mut c,
                        vec![src, P::new(x, src.y), P::new(x, y), P::new(dst.x, y), dst],
                    );
                }
            }
        } else if !sh && dh {
            for y in outward_tracks(t, ss) {
                for x in outward_tracks(t, ds) {
                    push(
                        &mut c,
                        vec![src, P::new(src.x, y), P::new(x, y), P::new(x, dst.y), dst],
                    );
                }
            }
        } else if sh {
            let mut ys = outward_tracks(t, Side::Top);
            ys.extend(outward_tracks(t, Side::Bottom));
            for st in outward_tracks(t, ss) {
                for dt in outward_tracks(t, ds) {
                    for &y in &ys {
                        push(
                            &mut c,
                            vec![
                                src,
                                P::new(st, src.y),
                                P::new(st, y),
                                P::new(dt, y),
                                P::new(dt, dst.y),
                                dst,
                            ],
                        );
                    }
                }
            }
        } else {
            let mut xs = outward_tracks(t, Side::Left);
            xs.extend(outward_tracks(t, Side::Right));
            for st in outward_tracks(t, ss) {
                for dt in outward_tracks(t, ds) {
                    for &x in &xs {
                        push(
                            &mut c,
                            vec![
                                src,
                                P::new(src.x, st),
                                P::new(x, st),
                                P::new(x, dt),
                                P::new(dst.x, dt),
                                dst,
                            ],
                        );
                    }
                }
            }
        }
        let mut seen: HashSet<Vec<FixedKey>> = HashSet::default();
        c.into_iter()
            .map(|p| dedupe(&p, EPS))
            .filter(|p| {
                let key = points_key(p);
                if seen.contains(&key) || p.len() < 2 {
                    return false;
                }
                seen.insert(key);
                true
            })
            .collect()
    };
    let terminal_preserving = |t: &Tracks, e: &LEdge| -> Vec<Vec<P>> {
        let Some(dn) = info(&e.end).filter(|_| !e.end.is_empty()) else {
            return Vec::new();
        };
        if e.start.is_empty() {
            return Vec::new();
        }
        let p = dedupe(pts_of(e), EPS);
        if p.len() < 4 {
            return Vec::new();
        }
        let (first, dep) = (p[0], p[1]);
        let mut xs = outward_tracks(t, Side::Left);
        xs.extend(outward_tracks(t, Side::Right));
        let mut ys = outward_tracks(t, Side::Top);
        ys.extend(outward_tracks(t, Side::Bottom));
        let mut c = Vec::new();
        if is_vertical(first, dep, EPS) {
            for side in SIDES {
                let dst = port_for_rect_side(dn.1, dn.2, &dn.3, side);
                let targets = if side.is_horizontal() {
                    outward_tracks(t, side)
                } else {
                    ys.clone()
                };
                for &t in &xs {
                    if !side.is_horizontal() {
                        push(
                            &mut c,
                            vec![first, dep, P::new(t, dep.y), P::new(t, dst.y), dst],
                        );
                    }
                    for &tt in &targets {
                        push(
                            &mut c,
                            vec![
                                first,
                                dep,
                                P::new(t, dep.y),
                                P::new(t, tt),
                                P::new(dst.x, tt),
                                dst,
                            ],
                        );
                    }
                }
            }
        } else if is_horizontal(first, dep, EPS) {
            for side in SIDES {
                let dst = port_for_rect_side(dn.1, dn.2, &dn.3, side);
                let targets = if !side.is_horizontal() {
                    outward_tracks(t, side)
                } else {
                    xs.clone()
                };
                for &t in &ys {
                    if side.is_horizontal() {
                        push(
                            &mut c,
                            vec![first, dep, P::new(dep.x, t), P::new(dst.x, t), dst],
                        );
                    }
                    for &tt in &targets {
                        push(
                            &mut c,
                            vec![
                                first,
                                dep,
                                P::new(dep.x, t),
                                P::new(tt, t),
                                P::new(tt, dst.y),
                                dst,
                            ],
                        );
                    }
                }
            }
        }
        c
    };
    let candidate_paths = |t: &Tracks, e: &LEdge| -> Vec<Vec<P>> {
        let (Some(sn), Some(dn)) = (
            info(&e.start).filter(|_| !e.start.is_empty()),
            info(&e.end).filter(|_| !e.end.is_empty()),
        ) else {
            return Vec::new();
        };
        let mut c = Vec::new();
        for ss in SIDES {
            let sp = port_for_rect_side(sn.1, sn.2, &sn.3, ss);
            for ds in SIDES {
                c.extend(candidates_for_sides(
                    t,
                    sp,
                    ss,
                    port_for_rect_side(dn.1, dn.2, &dn.3, ds),
                    ds,
                ));
            }
        }
        c.extend(terminal_preserving(t, e));
        c
    };

    let best_paired = |edges: &[LEdge], cur: &Snapshot| -> Option<Replacements> {
        let base: Vec<Vec<Segment>> = vis
            .iter()
            .map(|&k| segs(&points_with(edges, k, &[])))
            .collect();
        let base_pts: Vec<Vec<P>> = vis.iter().map(|&k| points_with(edges, k, &[])).collect();
        let base_shapes: Vec<RouteShape> = base_pts.iter().map(|p| RouteShape::new(p)).collect();
        let current_bends: usize = base_pts.iter().map(|p| count_bends(p, EPS)).sum();
        let current_length = base_pts.iter().fold(0.0, |s, p| s + manhattan_length(p));
        let mut by_edge = vec![0usize; vis.len()];
        for &(a, b, c) in &cur.pairs {
            by_edge[a] += c;
            by_edge[b] += c;
        }
        // Groups: each crossing component plus the edges that share an endpoint with it.
        let mut neighbors: Vec<Vec<usize>> = vec![Vec::new(); vis.len()];
        for &(a, b, _) in &cur.pairs {
            if !neighbors[a].contains(&b) {
                neighbors[a].push(b);
            }
            if !neighbors[b].contains(&a) {
                neighbors[b].push(a);
            }
        }
        let mut seen = vec![false; vis.len()];
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for &e in &cur.edges {
            if seen[e] {
                continue;
            }
            let mut queue = vec![e];
            let mut comp = Vec::new();
            seen[e] = true;
            while let Some(c) = queue.pop() {
                comp.push(c);
                for &n in &neighbors[c] {
                    if !seen[n] {
                        seen[n] = true;
                        queue.push(n);
                    }
                }
            }
            comp.sort_unstable();
            if comp.len() < 2 {
                continue;
            }
            let ids: Vec<&str> = comp
                .iter()
                .flat_map(|&p| endpoint_ids(&edges[vis[p]]))
                .collect();
            let mut group = comp.clone();
            for p in 0..vis.len() {
                if comp.contains(&p) {
                    continue;
                }
                if endpoint_ids(&edges[vis[p]])
                    .iter()
                    .any(|id| ids.contains(id))
                {
                    group.push(p);
                }
            }
            group.sort_unstable();
            groups.push(group);
        }
        let mut options: Vec<Option<Vec<PairCandidate>>> = vec![None; vis.len()];
        let mut computed = vec![false; vis.len()];
        for g in &groups {
            for &p in g {
                if computed[p] {
                    continue;
                }
                computed[p] = true;
                let e = &edges[vis[p]];
                let mut seen_keys: HashSet<Vec<FixedKey>> = HashSet::default();
                // (path, segments, crossings, bends, length)
                let mut cands: Vec<Scored> = Vec::new();
                for c in candidate_paths(&outside_tracks, e) {
                    let c = simplify(dedupe(&c, EPS));
                    if hits_node(e, &c) {
                        continue;
                    }
                    let key = points_key(&c);
                    if seen_keys.contains(&key) || c.len() < 2 {
                        continue;
                    }
                    seen_keys.insert(key);
                    let cs = segs(&c);
                    let rep: usize = base
                        .iter()
                        .enumerate()
                        .filter(|&(o, _)| o != p)
                        .map(|(_, b)| crossings_between(&cs, b))
                        .sum();
                    let crossings = cur.count - by_edge[p] + rep;
                    let bends = count_bends(&c, EPS);
                    let len = manhattan_length(&c);
                    cands.push((c, cs, crossings, bends, len));
                }
                cands.retain(|c| c.2 <= cur.count);
                js_sort(&mut cands, |a, b| {
                    a.2.cmp(&b.2)
                        .then(a.3.cmp(&b.3))
                        .then_with(|| jsnum::cmp(a.4 - b.4))
                });
                cands.truncate(MAX_PAIR_CANDIDATES_PER_EDGE);
                let list: Vec<PairCandidate> = cands
                    .into_iter()
                    .map(|(path, segments, _, bends, length)| {
                        let shape = RouteShape::new(&path);
                        let conflicts = (0..vis.len())
                            .filter(|&o| {
                                o != p
                                    && (segments.iter().any(|a| {
                                        base[o].iter().any(|b| {
                                            same_axis_overlap_length(a, b, 0.5) >= MIN_SHARED
                                        })
                                    }) || shape.touches(
                                        &base_shapes[o],
                                        edge_routing::ROUTE_TOUCH_TOLERANCE,
                                    ))
                            })
                            .collect();
                        PairCandidate {
                            path,
                            shape,
                            segments,
                            conflicts,
                            total_bends: bends,
                            length,
                        }
                    })
                    .collect();
                if !list.is_empty() {
                    options[p] = Some(list);
                }
            }
        }
        // (replacements, crossings, bends, length)
        let mut best: (Replacements, usize, usize, f64) =
            (Vec::new(), cur.count, current_bends, current_length);
        let crossing_edges: Vec<bool> = {
            let mut v = vec![false; vis.len()];
            for &e in &cur.edges {
                v[e] = true;
            }
            v
        };
        for g in &groups {
            let opts: Vec<usize> = g
                .iter()
                .copied()
                .filter(|&p| options[p].is_some())
                .collect();
            for i in 0..opts.len() {
                let fp = opts[i];
                for &sp in &opts[i + 1..] {
                    if !crossing_edges[fp] && !crossing_edges[sp] {
                        continue;
                    }
                    let (Some(fo), Some(so)) = (&options[fp], &options[sp]) else {
                        continue;
                    };
                    for fc in fo {
                        for sc in so {
                            let compatible = fc.conflicts.iter().all(|&c| c == sp)
                                && sc.conflicts.iter().all(|&c| c == fp)
                                && !(fc.segments.iter().any(|a| {
                                    sc.segments
                                        .iter()
                                        .any(|b| same_axis_overlap_length(a, b, 0.5) >= MIN_SHARED)
                                }) || fc
                                    .shape
                                    .touches(&sc.shape, edge_routing::ROUTE_TOUCH_TOLERANCE));
                            if !compatible {
                                continue;
                            }
                            let mut affected = 0;
                            for &(a, b, c) in &cur.pairs {
                                if a == fp || b == fp || a == sp || b == sp {
                                    affected += c;
                                }
                            }
                            let mut rep = crossings_between(&fc.segments, &sc.segments);
                            for (o, b) in base.iter().enumerate() {
                                if o == fp || o == sp {
                                    continue;
                                }
                                rep += crossings_between(&fc.segments, b)
                                    + crossings_between(&sc.segments, b);
                            }
                            let crossings = cur.count - affected + rep;
                            if crossings >= cur.count {
                                continue;
                            }
                            let bends = current_bends
                                - count_bends(&base_pts[fp], EPS)
                                - count_bends(&base_pts[sp], EPS)
                                + fc.total_bends
                                + sc.total_bends;
                            let length = current_length
                                - manhattan_length(&base_pts[fp])
                                - manhattan_length(&base_pts[sp])
                                + fc.length
                                + sc.length;
                            let better = crossings < best.1
                                || (crossings == best.1
                                    && (bends < best.2 || (bends == best.2 && length < best.3)));
                            if better {
                                best = (
                                    vec![(vis[fp], fc.path.clone()), (vis[sp], sc.path.clone())],
                                    crossings,
                                    bends,
                                    length,
                                );
                            }
                        }
                    }
                }
            }
        }
        (!best.0.is_empty()).then_some(best.0)
    };

    for _ in 0..4 {
        let cur = snapshot(edges);
        if cur.count == 0 {
            break;
        }
        let mut best: Option<(usize, Vec<P>)> = None;
        let mut best_crossings = cur.count;
        let mut best_bends = usize::MAX;
        // The routes do not change while one is searched for: `segmentConflict` and
        // `countWith` of upstream, over the routes read once.
        let base_pts: Vec<Vec<P>> = vis.iter().map(|&k| points_with(edges, k, &[])).collect();
        let base: Vec<Vec<Segment>> = base_pts.iter().map(|p| segs(p)).collect();
        let base_shapes: Vec<RouteShape> = base_pts.iter().map(|p| RouteShape::new(p)).collect();
        let mut by_edge = vec![0usize; vis.len()];
        for &(a, b, c) in &cur.pairs {
            by_edge[a] += c;
            by_edge[b] += c;
        }
        for &p in &cur.edges {
            let k = vis[p];
            let cur_bends = count_bends(&base_pts[p], EPS);
            for c in candidate_paths(&outside_tracks, &edges[k]) {
                if hits_node(&edges[k], &c) {
                    continue;
                }
                let cs = segs(&c);
                let shape = RouteShape::new(&c);
                let conflict = (0..vis.len()).any(|o| {
                    o != p
                        && (cs.iter().any(|a| {
                            base[o]
                                .iter()
                                .any(|b| same_axis_overlap_length(a, b, 0.5) >= MIN_SHARED)
                        }) || shape
                            .touches(&base_shapes[o], edge_routing::ROUTE_TOUCH_TOLERANCE))
                });
                if conflict {
                    continue;
                }
                let rep: usize = (0..vis.len())
                    .filter(|&o| o != p)
                    .map(|o| crossings_between(&cs, &base[o]))
                    .sum();
                let crossings = cur.count - by_edge[p] + rep;
                let bends = count_bends(&c, EPS);
                // v13 (D919): a reroute that only takes bends off must not lengthen the route.
                let improves = crossings < cur.count
                    || (crossings == cur.count
                        && bends < cur_bends
                        && manhattan_length(&c) <= manhattan_length(&base_pts[p]) + EPS);
                if !improves
                    || crossings > best_crossings
                    || (crossings == best_crossings && bends >= best_bends)
                {
                    continue;
                }
                best = Some((k, c));
                best_crossings = crossings;
                best_bends = bends;
            }
        }
        if let Some((k, p)) = best {
            edges[k].points = Some(p);
            continue;
        }
        let Some(repl) = best_paired(edges, &cur) else {
            break;
        };
        for (k, p) in repl {
            edges[k].points = Some(p);
        }
    }

    // v13 (#683): the reroutes above save crossings without asking whether a route leaves its
    // lane. An edge whose ends share a lane, and whose route then leaves it, is put back on its
    // best route inside the lane (mermaid-js/mermaid#8698); one with none keeps its route.
    let lanes = LaneModel::build(nodes);
    // The routes as they stand, built once and kept current as edges are put back.
    type Routes = (Vec<Vec<P>>, Vec<Vec<Segment>>, Vec<RouteShape>);
    let mut snapshot: Option<Routes> = None;
    for p in 0..vis.len() {
        let k = vis[p];
        let Some(band) = shared_lane_band(&edges[k], &lanes, nodes, map) else {
            continue;
        };
        if stays_inside_band(pts_of(&edges[k]), &band) {
            continue;
        }
        let (base_pts, base, base_shapes) = &*snapshot.get_or_insert_with(|| {
            let pts: Vec<Vec<P>> = vis.iter().map(|&k| points_with(edges, k, &[])).collect();
            let sg = pts.iter().map(|p| segs(p)).collect();
            let shapes = pts.iter().map(|p| RouteShape::new(p)).collect();
            (pts, sg, shapes)
        });
        // A lane's own outer tracks run just outside the nodes it holds, inside its box.
        let inside: Vec<&Rect> = real_nodes
            .iter()
            .filter(|n| stays_inside_band(&[P::new(n.1, n.2)], &band))
            .map(|n| &n.3)
            .collect();
        let lane_tracks = (!inside.is_empty()).then(|| Tracks {
            top: inside
                .iter()
                .fold(f64::INFINITY, |m, r| jsnum::min(m, r.top))
                - ANCHOR,
            bottom: inside
                .iter()
                .fold(f64::NEG_INFINITY, |m, r| jsnum::max(m, r.bottom))
                + ANCHOR,
            left: inside
                .iter()
                .fold(f64::INFINITY, |m, r| jsnum::min(m, r.left))
                - ANCHOR,
            right: inside
                .iter()
                .fold(f64::NEG_INFINITY, |m, r| jsnum::max(m, r.right))
                + ANCHOR,
        });
        let edge = &edges[k];
        let mut paths = candidate_paths(&outside_tracks, edge);
        if let Some(t) = &lane_tracks {
            paths.extend(candidate_paths(t, edge));
        }
        paths.push(routed_before[p].clone());
        let others: Vec<Vec<P>> = (0..vis.len())
            .filter(|&o| o != p)
            .map(|o| base_pts[o].clone())
            .collect();
        let ends: Vec<RectEntry> = {
            let ids = endpoint_ids(edge);
            real.iter()
                .filter(|r| ids.contains(&r.id.as_str()))
                .cloned()
                .collect()
        };
        let mut best: Option<(Vec<P>, (usize, usize, f64))> = None;
        for path in paths {
            let path = simplify(dedupe(&path, EPS));
            if path.len() < 2
                || !stays_inside_band(&path, &band)
                || !hops_stay_inside_band(&path, &others, &band, edge_routing::LINE_HOP_RADIUS)
            {
                continue;
            }
            let cs = segs(&path);
            if hits_node(edge, &path)
                || cs
                    .iter()
                    .any(|sg| segment_hits_any_rect(sg.a, sg.b, &ends, &[], 2.0))
            {
                continue;
            }
            let shape = RouteShape::new(&path);
            let conflict = (0..vis.len()).any(|o| {
                o != p
                    && (cs.iter().any(|a| {
                        base[o]
                            .iter()
                            .any(|b| same_axis_overlap_length(a, b, 0.5) >= MIN_SHARED)
                    }) || shape.touches(&base_shapes[o], edge_routing::ROUTE_TOUCH_TOLERANCE))
            });
            if conflict {
                continue;
            }
            // No hop under an arrowhead: no crossing that close to an end of either route.
            let near_tips = (0..vis.len()).filter(|&o| o != p).any(|o| {
                let other = &base_pts[o];
                let tips = [path.first(), path.last(), other.first(), other.last()];
                crossing_points_between(&path, other).iter().any(|c| {
                    tips.iter().flatten().any(|t| {
                        (t.x - c.x).hypot(t.y - c.y) < edge_routing::TERMINAL_HOP_CLEARANCE
                    })
                })
            });
            if near_tips {
                continue;
            }
            let score = (
                (0..vis.len())
                    .filter(|&o| o != p)
                    .map(|o| crossings_between(&cs, &base[o]))
                    .sum::<usize>(),
                count_bends(&path, EPS),
                manhattan_length(&path),
            );
            let better = match &best {
                None => true,
                Some((_, b)) => {
                    score.0 < b.0
                        || (score.0 == b.0 && (score.1 < b.1 || (score.1 == b.1 && score.2 < b.2)))
                }
            };
            if better {
                best = Some((path, score));
            }
        }
        if let Some((path, _)) = best {
            edges[k].points = Some(path);
            if let Some((pts, sg, shapes)) = &mut snapshot {
                pts[p] = points_with(edges, k, &[]);
                sg[p] = segs(&pts[p]);
                shapes[p] = RouteShape::new(&pts[p]);
            }
        }
    }
}
