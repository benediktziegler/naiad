// Ported from @mermaid-js/core 13.0.0-alpha.3, `src/layout/layered/sides.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `layered` treats the sides an edge names as hints: ranks and node order stay, and only the
//! ends' routes move onto the named sides, drawn again at right angles through the label.

use std::collections::HashMap;

use crate::jsnum;
use crate::layout::units::EngineMetrics;
use crate::layout::{Axis, LayoutGraph, LayoutModel, LayoutModelEdge, Point, RoutePoint, Side};

#[derive(Debug, Clone, Copy)]
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

/// A box: its centre and size.
#[derive(Debug, Clone, Copy)]
struct Boxed {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

fn rect_of(b: Boxed) -> Bounds {
    Bounds {
        x0: b.x - b.width / 2.0,
        y0: b.y - b.height / 2.0,
        x1: b.x + b.width / 2.0,
        y1: b.y + b.height / 2.0,
    }
}

// Overlap by more than float noise; boxes that share an edge are clear.
fn hits(a: &Bounds, b: &Bounds) -> bool {
    let e = 1e-6;
    a.x0 < b.x1 - e && b.x0 < a.x1 - e && a.y0 < b.y1 - e && b.y0 < a.y1 - e
}

/// The axis a side faces along (true: x), and which way is out of the box.
fn outward(side: Side) -> (bool, f64) {
    match side {
        Side::Top => (false, -1.0),
        Side::Bottom => (false, 1.0),
        Side::Left => (true, -1.0),
        Side::Right => (true, 1.0),
    }
}

fn segment(p: Point, q: Point) -> Bounds {
    Bounds {
        x0: jsnum::min(p.x, q.x),
        y0: jsnum::min(p.y, q.y),
        x1: jsnum::max(p.x, q.x),
        y1: jsnum::max(p.y, q.y),
    }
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

fn get(p: Point, x: bool) -> f64 {
    if x { p.x } else { p.y }
}

fn with(p: Point, x: bool, v: f64) -> Point {
    if x {
        Point { x: v, ..p }
    } else {
        Point { y: v, ..p }
    }
}

// How bad a path is: a node it runs through or a leg straight back over the one before costs 9,
// a turn 1, and length a little.
fn cost(path: &[Point], walls: &[Bounds]) -> f64 {
    let mut n = 0.0;
    let mut d: Option<(f64, f64)> = None;
    for i in 1..path.len() {
        let (p, q) = (path[i - 1], path[i]);
        let e = (sign(q.x - p.x), sign(q.y - p.y));
        // `!e[0] && !e[1]`: both 0 (or NaN).
        let zero = |v: f64| v == 0.0 || v.is_nan();
        if zero(e.0) && zero(e.1) {
            continue;
        }
        if let Some(d) = d {
            n += if e.0 == -d.0 && e.1 == -d.1 {
                9.0
            } else if e.0 != d.0 || e.1 != d.1 {
                1.0
            } else {
                0.0
            };
        }
        d = Some(e);
        n += (q.x - p.x + q.y - p.y).abs() * 1e-6;
        for w in walls {
            if hits(&segment(p, q), w) {
                n += 9.0;
            }
        }
    }
    n
}

// The corners from the last point of `seq` to `to` (then on to `after`): two, on a line through
// either point, midway, or `gap` past a box, whichever path costs least. The boxes are the
// ends', then, if the best path still runs through a wall, those walls' too.
fn link(
    seq: &[Point],
    to: Point,
    after: &[Point],
    walls: &[Bounds],
    boxes: &[Bounds],
    gap: f64,
) -> Vec<Point> {
    let a = seq[seq.len() - 1];
    let mut best: Vec<Point> = Vec::new();
    let mut low = f64::INFINITY;
    let mut lanes: Vec<Bounds> = boxes.to_vec();
    let tail = &seq[seq.len().saturating_sub(2)..];
    let mut pass = 0;
    while pass < 2 && low >= 9.0 {
        for k in [true, false] {
            let mut lines = vec![get(to, k), get(a, k), (get(a, k) + get(to, k)) / 2.0];
            for b in &lanes {
                let (lo, hi) = if k { (b.x0, b.x1) } else { (b.y0, b.y1) };
                lines.push(lo - gap);
                lines.push(hi + gap);
            }
            for v in lines {
                let c = [with(a, k, v), with(to, k, v)];
                let mut path: Vec<Point> = tail.to_vec();
                path.extend_from_slice(&c);
                path.push(to);
                path.extend_from_slice(after);
                let n = cost(&path, walls);
                if n < low {
                    low = n;
                    best = c.to_vec();
                }
            }
        }
        let mut path = vec![a];
        path.extend_from_slice(&best);
        path.push(to);
        lanes = walls
            .iter()
            .filter(|w| (1..path.len()).any(|i| hits(&segment(path[i - 1], path[i]), w)))
            .copied()
            .collect();
        pass += 1;
    }
    // A corner on `to` itself would hide the way the route reaches it from the next link.
    best.into_iter()
        .filter(|c| c.x != to.x || c.y != to.y)
        .collect()
}

fn box_of(model: &LayoutModel, id: &str) -> Option<Boxed> {
    if let Some(n) = model.node(id) {
        return Some(Boxed {
            x: n.x,
            y: n.y,
            width: n.width,
            height: n.height,
        });
    }
    model.group(id).map(|g| Boxed {
        x: g.x,
        y: g.y,
        width: g.width,
        height: g.height,
    })
}

/// An end as placed: the point, its side and its box.
type End = (Point, Side, Boxed);

// Where an end of `e` goes, and whether that moves it.
fn place(
    placed: &LayoutModelEdge,
    source: bool,
    named: Option<Side>,
    b: Boxed,
    anchor: Option<f64>,
) -> (End, bool) {
    let r = if source {
        placed.points[0]
    } else {
        placed.points[placed.points.len() - 1]
    };
    let port = if source {
        placed.ports.0
    } else {
        placed.ports.1
    };
    let side = named.unwrap_or(port);
    let (x_axis, sign) = outward(side);
    let mut p = Point { x: r.x, y: r.y };
    if side != port {
        p.x = b.x;
        p.y = b.y;
        if x_axis {
            p.x += (sign * b.width) / 2.0;
        } else {
            p.y += (sign * b.height) / 2.0;
        }
    }
    if named.is_some()
        && x_axis
        && let Some(anchor) = anchor
    {
        p.y = b.y - b.height / 2.0 + anchor;
    }
    let moved = p.x != r.x || p.y != r.y;
    ((p, side, b), moved)
}

// The edge drawn again between its ends `s` and `t`, clear of the `nodes`.
#[allow(clippy::too_many_arguments)]
fn reroute(
    placed: &LayoutModelEdge,
    (ps, s_side, sb): End,
    (pt, t_side, tb): End,
    start_marker: f64,
    end_marker: f64,
    nodes: &[Bounds],
    corner: f64,
    head: f64,
) -> LayoutModelEdge {
    let stub = |p: Point, side: Side, length: f64| {
        let (x_axis, sign) = outward(side);
        with(p, x_axis, get(p, x_axis) + sign * (corner + length))
    };
    let qs = stub(ps, s_side, start_marker);
    let qt = stub(pt, t_side, head + end_marker);
    let mut seq = vec![ps, qs];
    let ends = [rect_of(sb), rect_of(tb)];
    let mut walls = nodes.to_vec();
    walls.extend_from_slice(&ends);
    if let Some(label) = placed.label {
        let corners = link(&seq, label, &[], &walls, &ends, corner);
        seq.extend(corners);
        seq.push(label);
    }
    let corners = link(&seq, qt, &[pt], &walls, &ends, corner);
    seq.extend(corners);
    seq.push(qt);
    seq.push(pt);
    // Repeats go, and so does a point the route runs straight on through.
    let mut points: Vec<RoutePoint> = Vec::new();
    for p in seq {
        let n = points.len();
        if n >= 1 && points[n - 1].x == p.x && points[n - 1].y == p.y {
            continue;
        }
        if n >= 2 {
            let (r, q) = (points[n - 2], points[n - 1]);
            if (r.x == q.x && q.x == p.x) || (r.y == q.y && q.y == p.y) {
                points.pop();
            }
        }
        let flat = match points.last() {
            Some(last) => last.y == p.y,
            None => outward(s_side).0,
        };
        points.push(RoutePoint {
            x: p.x,
            y: p.y,
            axis: if flat { Axis::H } else { Axis::V },
        });
    }
    LayoutModelEdge {
        points,
        ports: (s_side, t_side),
        ..placed.clone()
    }
}

// Grows the drawing where the `drawn` points reach into its `margin`, moving everything over.
fn grow(model: &mut LayoutModel, drawn: &[RoutePoint], margin: f64) {
    let fold = |f: fn(f64, f64) -> f64, x: bool| {
        drawn
            .iter()
            .map(|p| if x { p.x } else { p.y })
            .reduce(f)
            .unwrap_or(0.0)
    };
    let dx = jsnum::max(0.0, margin - fold(jsnum::min, true));
    let dy = jsnum::max(0.0, margin - fold(jsnum::min, false));
    model.width = jsnum::max(model.width, fold(jsnum::max, true) + margin) + dx;
    model.height = jsnum::max(model.height, fold(jsnum::max, false) + margin) + dy;
    // `!dx && !dy`: both 0 (or NaN).
    let zero = |v: f64| v == 0.0 || v.is_nan();
    if zero(dx) && zero(dy) {
        return;
    }
    for n in &mut model.nodes {
        n.x += dx;
        n.y += dy;
    }
    for g in &mut model.groups {
        g.x += dx;
        g.y += dy;
        g.title.x += dx;
        g.title.y += dy;
    }
    for e in &mut model.edges {
        for p in &mut e.points {
            p.x += dx;
            p.y += dy;
        }
        if let Some(l) = &mut e.label {
            l.x += dx;
            l.y += dy;
        }
    }
}

/// Draws the edges of `model` whose named sides move an end again, in place: a stub out of each
/// side (`corner`, plus the start marker at the source and the arrowhead's room and end marker
/// at the target), then right angles from stub to stub through the label. Grows the drawing
/// where they reach into its margin. `index` maps ids to node and group indices.
pub(super) fn honour_sides(
    graph: &LayoutGraph,
    mut model: LayoutModel,
    mm: &EngineMetrics,
    index: &HashMap<&str, usize>,
    margin: f64,
) -> LayoutModel {
    let n_nodes = graph.nodes.len();
    let parent = |id: &str| -> Option<&str> {
        let i = *index.get(id)?;
        if i < n_nodes {
            graph.nodes[i].parent.as_deref()
        } else {
            graph.groups.get(i - n_nodes)?.parent.as_deref()
        }
    };
    let within = |inner: &str, outer: &str| {
        let mut p = parent(inner);
        let mut n = 0;
        while let Some(q) = p {
            if q == outer || n >= graph.groups.len() {
                break;
            }
            p = parent(q);
            n += 1;
        }
        p == Some(outer)
    };
    let nodes: Vec<Bounds> = model
        .nodes
        .iter()
        .map(|b| {
            rect_of(Boxed {
                x: b.x,
                y: b.y,
                width: b.width,
                height: b.height,
            })
        })
        .collect();
    let mut drawn: Vec<RoutePoint> = Vec::new();
    for (k, e) in graph.edges.iter().enumerate() {
        let k: usize = k;
        if (e.sides.source.is_none() && e.sides.target.is_none())
            || within(&e.source, &e.target)
            || within(&e.target, &e.source)
        {
            continue;
        }
        let Some(k) = model
            .edges
            .get(k)
            .filter(|p| p.id == e.id)
            .map(|_| k)
            .or_else(|| model.edges.iter().position(|p| p.id == e.id))
        else {
            continue;
        };
        let placed = &model.edges[k];
        let (Some(sb), Some(tb)) = (box_of(&model, &e.source), box_of(&model, &e.target)) else {
            continue;
        };
        if placed.points.is_empty() {
            continue;
        }
        let anchor = |id: &str| {
            index
                .get(id)
                .and_then(|&i| graph.nodes.get(i))
                .and_then(|n| n.anchor_y)
        };
        let (s, s_moved) = place(placed, true, e.sides.source, sb, anchor(&e.source));
        let (t, t_moved) = place(placed, false, e.sides.target, tb, anchor(&e.target));
        // A loop with both ends on one side keeps layered's loop.
        if (!s_moved && !t_moved) || (e.source == e.target && s.1 == t.1) {
            continue;
        }
        let redrawn = reroute(
            placed,
            s,
            t,
            e.start_marker.map_or(0.0, |m| m.length),
            e.end_marker.map_or(0.0, |m| m.length),
            &nodes,
            mm.corner,
            graph.head_room.unwrap_or(0.0),
        );
        drawn.extend_from_slice(&redrawn.points);
        model.edges[k] = redrawn;
    }
    if !drawn.is_empty() {
        grow(&mut model, &drawn, margin);
    }
    model
}
