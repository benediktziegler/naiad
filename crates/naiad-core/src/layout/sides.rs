// Ported from @mermaid-js/core 13.0.0-beta.5, `src/layout/layered/sides.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `layered` reads no side an edge names. A diagram that names sides passes `layered`'s model to
//! [`honour_sides`], which keeps ranks, node order and boxes and draws each such route again from
//! its sides, at right angles (D503, D718).

use std::collections::HashMap;

use super::ports::{grow, outward};
use crate::layout::units::PX_ENGINE;
use crate::layout::{
    Axis, LayoutGraph, LayoutModel, LayoutModelEdge, Point, RoutePoint, Side, Size,
};

#[derive(Debug, Clone, Copy)]
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

/// A wall: a box, and for a route's run the axis it runs along (`a`).
#[derive(Debug, Clone, Copy)]
struct Wall {
    r: Bounds,
    a: Option<Axis>,
}

fn wall(r: Bounds) -> Wall {
    Wall { r, a: None }
}

/// A box: its centre and size.
#[derive(Debug, Clone, Copy)]
struct Boxed {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

fn rect_of(c: Point, width: f64, height: f64) -> Bounds {
    Bounds {
        x0: c.x - width / 2.0,
        y0: c.y - height / 2.0,
        x1: c.x + width / 2.0,
        y1: c.y + height / 2.0,
    }
}

fn box_rect(b: Boxed) -> Bounds {
    rect_of(Point { x: b.x, y: b.y }, b.width, b.height)
}

// Overlap by more than float noise; boxes that share an edge are clear.
fn hits(a: &Bounds, b: &Bounds) -> bool {
    let e = 1e-6;
    a.x0 < b.x1 - e && b.x0 < a.x1 - e && a.y0 < b.y1 - e && b.y0 < a.y1 - e
}

fn min(a: f64, b: f64) -> f64 {
    crate::jsnum::min(a, b)
}

fn max(a: f64, b: f64) -> f64 {
    crate::jsnum::max(a, b)
}

fn segment(p: Point, q: Point) -> Bounds {
    Bounds {
        x0: min(p.x, q.x),
        y0: min(p.y, q.y),
        x1: max(p.x, q.x),
        y1: max(p.y, q.y),
    }
}

// `r` grown by `d` all round.
fn grown(r: Bounds, d: f64) -> Bounds {
    Bounds {
        x0: r.x0 - d,
        y0: r.y0 - d,
        x1: r.x1 + d,
        y1: r.y1 + d,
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

fn size_on(b: Boxed, x: bool) -> f64 {
    if x { b.width } else { b.height }
}

fn centre_on(b: Boxed, x: bool) -> f64 {
    if x { b.x } else { b.y }
}

// How bad a path is: a wall it runs through or a leg straight back over the one before costs 9,
// a turn 1, a leg within `pad` of a node a half (D718), and length a little.
fn cost(path: &[Point], walls: &[Wall], pad: f64) -> f64 {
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
        let a = if zero(e.0) { Axis::V } else { Axis::H };
        let r = segment(p, q);
        for w in walls {
            if w.a.unwrap_or(a) == a && hits(&r, &w.r) {
                n += 9.0;
            } else if w.a.is_none() && hits(&r, &grown(w.r, pad)) {
                n += 0.5;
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
    walls: &[Wall],
    boxes: &[Bounds],
    gap: f64,
) -> Vec<Point> {
    let a = seq[seq.len() - 1];
    let mut best: Vec<Point> = Vec::new();
    let mut low = f64::INFINITY;
    let mut lanes: Vec<Bounds> = boxes.to_vec();
    let tail = &seq[seq.len().saturating_sub(2)..];
    let mut ends: Vec<Point> = tail.to_vec();
    ends.push(to);
    ends.extend_from_slice(after);
    let mut pass = 0;
    while pass < 2 && low >= 9.0 {
        // Every path tried lies within `gap` of the box round the ends and lanes, so only the
        // walls that reach near that box can cost it anything: the rest are not looked at again.
        let fence = ends
            .iter()
            .map(|&p| segment(p, p))
            .chain(lanes.iter().copied())
            .reduce(|u, r| Bounds {
                x0: min(u.x0, r.x0),
                y0: min(u.y0, r.y0),
                x1: max(u.x1, r.x1),
                y1: max(u.y1, r.y1),
            })
            .expect("ends");
        let fence = grown(fence, 2.0 * gap);
        let near: Vec<Wall> = walls
            .iter()
            .filter(|w| hits(&fence, &w.r))
            .copied()
            .collect();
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
                let n = cost(&path, &near, gap / 2.0);
                if n < low {
                    low = n;
                    best = c.to_vec();
                }
            }
        }
        let mut path = vec![a];
        path.extend_from_slice(&best);
        path.push(to);
        lanes = near
            .iter()
            .filter(|w| (1..path.len()).any(|i| hits(&segment(path[i - 1], path[i]), &w.r)))
            .map(|w| w.r)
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

/// An end as placed: the point, its side, its box, and how much longer its stub is (`spread`).
#[derive(Debug, Clone, Copy)]
struct End {
    p: Point,
    side: Side,
    b: Boxed,
    extra: f64,
}

// Where an end of `e` goes, on which side of which box.
fn place(
    placed: &LayoutModelEdge,
    source: bool,
    named: Option<Side>,
    b: Boxed,
    anchor: Option<f64>,
) -> End {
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
    if named.is_some() {
        p.x = b.x;
        p.y = b.y;
        if x_axis {
            p.x += (sign * b.width) / 2.0;
        } else {
            p.y += (sign * b.height) / 2.0;
        }
        if x_axis && let Some(anchor) = anchor {
            p.y = b.y - b.height / 2.0 + anchor;
        }
    }
    End {
        p,
        side,
        b,
        extra: 0.0,
    }
}

// Where the label of size `size`, which layered put at `w`, goes beside the route `seq` (D718):
// the route no longer runs through `w`, which turned it back on itself. Against a leg between the
// stubs, `gap` off either side of it, at the leg's point nearest `w` or its middle: the place
// nearest `w` where the label covers the fewest walls (nodes, groups' titles, routes and labels
// placed before), so where none is clear it still sits by its route.
fn label_on(seq: &[Point], w: Point, size: Size, walls: &[Wall], gap: f64) -> Point {
    let mut label = w;
    let mut near = f64::INFINITY;
    let mut i = 2;
    while i + 1 < seq.len() {
        let (p, q) = (seq[i - 1], seq[i]);
        i += 1;
        let r = segment(p, q);
        let k_x = p.y != q.y;
        if p.x == q.x && !k_x {
            continue;
        }
        let candidates = [
            Point {
                x: min(max(w.x, r.x0), r.x1),
                y: min(max(w.y, r.y0), r.y1),
            },
            Point {
                x: (p.x + q.x) / 2.0,
                y: (p.y + q.y) / 2.0,
            },
        ];
        for c in candidates {
            for s in [-0.5, 0.5] {
                let extent = if k_x { size.width } else { size.height };
                let at = with(c, k_x, get(c, k_x) + s * (extent + 2.0 * gap));
                let covered = walls
                    .iter()
                    .filter(|n| hits(&rect_of(at, size.width, size.height), &n.r))
                    .count();
                let d = (at.x - w.x).hypot(at.y - w.y) + 1e6 * covered as f64;
                if d < near {
                    near = d;
                    label = at;
                }
            }
        }
    }
    label
}

// The edge drawn again between its ends `s` and `t`, clear of the `walls` (the nodes and earlier
// runs); and the points it was drawn through, stubs and all.
fn reroute(
    placed: &LayoutModelEdge,
    s: End,
    t: End,
    (start_marker, end_marker): (f64, f64),
    walls: &[Wall],
    corner: f64,
    head: f64,
) -> (LayoutModelEdge, Vec<Point>) {
    let stub = |p: Point, side: Side, length: f64| {
        let (x_axis, sign) = outward(side);
        with(p, x_axis, get(p, x_axis) + sign * (corner + length))
    };
    let qs = stub(s.p, s.side, s.extra + start_marker);
    let qt = stub(t.p, t.side, t.extra + head + end_marker);
    let mut seq = vec![s.p, qs];
    let ends = [box_rect(s.b), box_rect(t.b)];
    let mut all: Vec<Wall> = walls.to_vec();
    all.extend(ends.iter().map(|&r| wall(r)));
    let corners = link(&seq, qt, &[t.p], &all, &ends, corner);
    seq.extend(corners);
    seq.push(qt);
    seq.push(t.p);
    // Repeats go, and so does a point the route runs straight on through.
    let mut points: Vec<RoutePoint> = Vec::new();
    for &p in &seq {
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
            None => outward(s.side).0,
        };
        points.push(RoutePoint {
            x: p.x,
            y: p.y,
            axis: if flat { Axis::H } else { Axis::V },
        });
    }
    (
        LayoutModelEdge {
            points,
            ports: (s.side, t.side),
            ..placed.clone()
        },
        seq,
    )
}

// Spreads the named ends on one side of a node along it (D718), as layered spreads its own:
// `port_pitch` apart, less on a short side, `corner` clear of each end of it, round where one
// alone would go, ordered by the way each edge's far end lies so that they do not cross. Of two
// that turn the same way, the one further from where they turn gets the longer stub, so that
// their runs out are a pitch apart. The ways are read before any side is spread, so that the
// order of the sides does not matter. `sides` lists (end, far end) indices into `ends`.
fn spread(ends: &mut [End], sides: &mut [(String, Vec<(usize, usize)>)], corner: f64, pitch_: f64) {
    let mut way: HashMap<(usize, usize), f64> = HashMap::new();
    for (_, list) in sides.iter() {
        for &(u, f) in list {
            let (end, o) = (ends[u], ends[f].p);
            let (x_axis, sign) = outward(end.side);
            let k = !x_axis;
            let along = get(o, k) - centre_on(end.b, k);
            let out = sign * (get(o, x_axis) - centre_on(end.b, x_axis));
            way.insert((u, f), along.atan2(out));
        }
    }
    for (_, list) in sides.iter_mut() {
        let first = ends[list[0].0];
        let (p, b) = (first.p, first.b);
        let k = !outward(first.side).0;
        let n = list.len() - 1;
        if n == 0 {
            continue;
        }
        let nf = n as f64;
        // On a side too short for its corners, the ends move into their room, evenly spaced along
        // it: as far from each other as from either end of the side.
        let len = size_on(b, k);
        let room = max(len - 2.0 * corner, (len * nf) / (nf + 2.0));
        let pitch = min(pitch_, room / nf);
        let lo = centre_on(b, k) - room / 2.0 + (nf * pitch) / 2.0;
        let mid = min(max(get(p, k), lo), lo + room - nf * pitch);
        list.sort_by(|u, v| {
            (way[u] - way[v])
                .partial_cmp(&0.0)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for (i, &(u, f)) in list.iter().enumerate() {
            let fi = i as f64;
            ends[u].p = with(ends[u].p, k, mid + (fi - nf / 2.0) * pitch);
            ends[u].extra = pitch * (if way[&(u, f)] > 0.0 { nf - fi } else { fi });
        }
    }
}

// Whether the route `pts` runs through the box `n`.
fn through(pts: &[RoutePoint], n: &Bounds) -> bool {
    (1..pts.len()).any(|i| {
        let at = |p: &RoutePoint| Point { x: p.x, y: p.y };
        hits(&segment(at(&pts[i - 1]), at(&pts[i])), n)
    })
}

// The groups' titles and borders, as walls to the labels: one may cover neither.
fn group_walls(graph: &LayoutGraph, model: &LayoutModel) -> Vec<Wall> {
    let mut out = Vec::new();
    for g in &graph.groups {
        let Some(b) = model.group(&g.id) else {
            continue;
        };
        let Bounds { x0, y0, x1, y1 } = rect_of(Point { x: b.x, y: b.y }, b.width, b.height);
        if let Some(t) = g.title {
            out.push(wall(rect_of(b.title, t.width, t.height)));
        }
        out.push(wall(Bounds { x0, y0, x1, y1: y0 }));
        out.push(wall(Bounds { x0, y0: y1, x1, y1 }));
        out.push(wall(Bounds { x0, y0, x1: x0, y1 }));
        out.push(wall(Bounds { x0: x1, y0, x1, y1 }));
    }
    out
}

/// Draws the edges of `model`, `layered`'s layout of `graph`, that name a side (D503, D718)
/// again, in place, and returns it: a stub out of each side (`corner`, plus the start marker at
/// the source and the arrowhead's room and end marker at the target), then right angles from stub
/// to stub, each route a wall to the ones after it. Grows the drawing where they reach into its
/// margin (`diagram_padding`). On the grid it changes nothing.
pub fn honour_sides(graph: &LayoutGraph, mut model: LayoutModel) -> LayoutModel {
    let mm = graph.metrics.unwrap_or(PX_ENGINE);
    // Ids to node indices, then group indices after them, as layered numbers them.
    let n_nodes = graph.nodes.len();
    let mut index: HashMap<&str, usize> = HashMap::new();
    for (i, id) in graph
        .nodes
        .iter()
        .map(|n| n.id.as_str())
        .chain(graph.groups.iter().map(|g| g.id.as_str()))
        .enumerate()
    {
        index.insert(id, i);
    }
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
    let anchor = |id: &str| {
        index
            .get(id)
            .and_then(|&i| graph.nodes.get(i))
            .and_then(|n| n.anchor_y)
    };
    // The edges to draw again (edge, model edge, source end, target end), the ends, and the named
    // ends on each side of a node.
    let mut todo: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut ends: Vec<End> = Vec::new();
    let mut sides: Vec<(String, Vec<(usize, usize)>)> = Vec::new();
    let add = |sides: &mut Vec<(String, Vec<(usize, usize)>)>, key: String, u: (usize, usize)| {
        match sides.iter_mut().find(|(k, _)| *k == key) {
            Some((_, list)) => list.push(u),
            None => sides.push((key, vec![u])),
        }
    };
    for (k, e) in graph.edges.iter().enumerate() {
        // An end with a port (D794) keeps it: `ports` wins over `sides`.
        let named_source = if e.ports.source.is_some() {
            None
        } else {
            e.sides.source
        };
        let named_target = if e.ports.target.is_some() {
            None
        } else {
            e.sides.target
        };
        if named_source.or(named_target).is_none()
            || within(&e.source, &e.target)
            || within(&e.target, &e.source)
        {
            continue;
        }
        let Some(mk) = model
            .edges
            .get(k)
            .filter(|p| p.id == e.id)
            .map(|_| k)
            .or_else(|| model.edges.iter().position(|p| p.id == e.id))
        else {
            continue;
        };
        let placed = &model.edges[mk];
        let (Some(sb), Some(tb)) = (box_of(&model, &e.source), box_of(&model, &e.target)) else {
            continue;
        };
        if placed.points.is_empty() {
            continue;
        }
        let s = place(placed, true, named_source, sb, anchor(&e.source));
        let t = place(placed, false, named_target, tb, anchor(&e.target));
        // A loop with both ends on one side, or on the sides layered's loop took, keeps that loop.
        if e.source == e.target
            && (s.side == t.side || (s.side == placed.ports.0 && t.side == placed.ports.1))
        {
            continue;
        }
        let (si, ti) = (ends.len(), ends.len() + 1);
        ends.push(s);
        ends.push(t);
        todo.push((k, mk, si, ti));
        if named_source.is_some() {
            add(
                &mut sides,
                format!("{}{}", e.source, s.side.as_str()),
                (si, ti),
            );
        }
        if named_target.is_some() {
            add(
                &mut sides,
                format!("{}{}", e.target, t.side.as_str()),
                (ti, si),
            );
        }
    }
    let on_grid = graph.grid.is_some_and(|g| g != 0.0 && !g.is_nan());
    if on_grid || todo.is_empty() {
        return model;
    }
    spread(&mut ends, &mut sides, mm.corner, mm.port_pitch);
    // Every node is a wall to a route, and so is every route drawn before it (D718).
    let nodes: Vec<Bounds> = model
        .nodes
        .iter()
        .map(|b| rect_of(Point { x: b.x, y: b.y }, b.width, b.height))
        .collect();
    let mut walls: Vec<Wall> = nodes.iter().map(|&r| wall(r)).collect();
    let mut drawn: Vec<Point> = Vec::new();
    let mut labels: Vec<(Size, usize, Option<Vec<Point>>)> = Vec::new();
    for &(k, mk, si, ti) in &todo {
        let e = &graph.edges[k];
        let was = &model.edges[mk];
        let (s, t) = (ends[si], ends[ti]);
        let redrawn = reroute(
            was,
            s,
            t,
            (
                e.start_marker.map_or(0.0, |m| m.length),
                e.end_marker.map_or(0.0, |m| m.length),
            ),
            &walls,
            mm.corner,
            graph.head_room.unwrap_or(0.0),
        );
        // Where the sides are the ones layered took, and its route went round a node that this
        // one, with two corners at most (#525 GAPS), would run through, layered's route stays,
        // label and all.
        let kept = s.side == was.ports.0
            && t.side == was.ports.1
            && nodes
                .iter()
                .any(|n| through(&redrawn.0.points, n) && !through(&was.points, n));
        let seq = if kept {
            None
        } else {
            model.edges[mk] = redrawn.0;
            Some(redrawn.1)
        };
        let pts = &model.edges[mk].points;
        drawn.extend(pts.iter().map(|p| Point { x: p.x, y: p.y }));
        if let Some(label) = e.label {
            labels.push((label, mk, seq));
        }
        // Each run, half a pitch wider all round, is a wall to the runs alongside it.
        for i in 1..pts.len() {
            let at = |p: &RoutePoint| Point { x: p.x, y: p.y };
            walls.push(Wall {
                r: grown(segment(at(&pts[i - 1]), at(&pts[i])), mm.port_pitch / 2.0),
                a: Some(pts[i].axis),
            });
        }
    }
    // Then the labels, half a pitch off their routes, clear of every route and label before them,
    // of the groups' titles and across none of their borders; the drawing grows to hold them too.
    walls.extend(group_walls(graph, &model));
    for (size, mk, seq) in labels {
        let Some(at) = model.edges[mk].label else {
            continue;
        };
        let at = match &seq {
            Some(seq) => label_on(seq, at, size, &walls, mm.port_pitch / 2.0),
            None => at,
        };
        model.edges[mk].label = Some(at);
        let b = rect_of(at, size.width, size.height);
        walls.push(wall(b));
        drawn.push(Point { x: b.x0, y: b.y0 });
        drawn.push(Point { x: b.x1, y: b.y1 });
    }
    // The end labels go again beside the routes as drawn (D102).
    grow(&mut model, &drawn, graph.diagram_padding.unwrap_or(0.0));
    super::graph::end_labels(graph, model, 0.0)
}
