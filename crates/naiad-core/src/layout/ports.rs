// Ported from @mermaid-js/core 13.0.0-beta.5, `src/layout/layered/ports.ts`, and 13.0.0,
// `src/layout/layered/titles.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Edge ports (D794): where an end meets its node at a point on a side. `layered` holds each end
//! with a port where its plan puts it across the flow; an end beside or behind its node runs out
//! of its port and round to where it was held. Also `clear_titles`, which moves a group's title
//! off the routes that cross it.

use crate::jsnum;
use crate::layout::units::EngineMetrics;
use crate::layout::{Dir, LayoutGraph, LayoutModel, LayoutModelEdge, Point, RoutePoint, Side};

/// The plan of one end with a port.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Plan {
    pub side: Side,
    /// Where `layered` holds the end, across the flow from the node's middle.
    pub dx: f64,
    /// 0: the end faces the flow; 1: it is beside its node; 2: behind it.
    pub way: u8,
    pub offset: f64,
}

/// The plans of an edge's ends: source, target.
pub(crate) type Plans = Vec<[Option<Plan>; 2]>;

/// Ends beside or behind their node, by node, end and way out.
type Beside = Vec<((usize, usize, i32), Vec<U>)>;

/// The side the flow leaves a node by.
fn flow_out(dir: Dir) -> Side {
    match dir {
        Dir::TB => Side::Bottom,
        Dir::BT => Side::Top,
        Dir::LR => Side::Right,
        Dir::RL => Side::Left,
    }
}

fn vertical(dir: Dir) -> bool {
    matches!(dir, Dir::TB | Dir::BT)
}

/// The axis a side faces along (true: x), and which way is out of the box (`OUTWARD`).
pub(crate) fn outward(side: Side) -> (bool, f64) {
    match side {
        Side::Top => (false, -1.0),
        Side::Bottom => (false, 1.0),
        Side::Left => (true, -1.0),
        Side::Right => (true, 1.0),
    }
}

/// An end in a list: its plan (edge, end), its node, the node at its other end, and how far its
/// row is from the other rank.
#[derive(Debug, Clone, Copy)]
struct U {
    k: usize,
    end: usize,
    i: usize,
    o: usize,
    far: f64,
}

// Adds `u` to the list under `key`, keeping the keys in the order they came.
fn add<K: PartialEq>(lists: &mut Vec<(K, Vec<U>)>, key: K, u: U) {
    match lists.iter_mut().find(|(k, _)| *k == key) {
        Some((_, list)) => list.push(u),
        None => lists.push((key, vec![u])),
    }
}

// The distinct rows of `list`, furthest from the other rank first.
fn rows(list: &[U]) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for u in list {
        if !out.contains(&u.far) {
            out.push(u.far);
        }
    }
    out.sort_by(|a, b| {
        (a - b)
            .partial_cmp(&0.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

fn index_of(order: &[f64], far: f64) -> usize {
    order.iter().position(|&v| v == far).unwrap_or(usize::MAX)
}

// Whether every end of `list` reaches one node.
fn one(list: &[U]) -> bool {
    list.iter().all(|u| u.o == list[0].o)
}

/// The plan of every end of `graph`'s edges with a port, or `None` where none has one. `ends`
/// gives each edge's source and target index (groups after the nodes, which ignore ports), `dirs`
/// each node's flow direction, `sides` the sides of the facing ends where a layout is done again.
/// `widen` gets, for each node that ends are held past, how far past either side of it the room
/// laid out for it reaches: past its furthest end by `corner`, so that no other box comes nearer.
pub(crate) fn plan_ports(
    graph: &LayoutGraph,
    ends: &[(usize, usize)],
    dirs: &[Dir],
    mm: &EngineMetrics,
    widen: &mut dyn FnMut(usize, f64),
    sides: Option<&[(usize, Side)]>,
) -> Option<Plans> {
    if !graph
        .edges
        .iter()
        .any(|e| e.ports.source.is_some() || e.ports.target.is_some())
    {
        return None;
    }
    let mut plans: Plans = vec![[None, None]; graph.edges.len()];
    // Half a node's size across the flow.
    let half = |i: usize| {
        let b = &graph.nodes[i];
        (if vertical(dirs[i]) { b.width } else { b.height }) / 2.0
    };
    // The ends beside or behind their node, by node, end and way out; and the facing ends in TB
    // and BT, by node and end.
    let mut beside: Beside = Vec::new();
    let mut facing: Vec<(usize, Vec<U>)> = Vec::new();
    let file = |plans: &mut Plans, beside: &mut Beside, u: U| {
        let plan = plans[u.k][u.end].as_mut().expect("plan");
        let out = flow_out(dirs[u.i]);
        let flow = if u.end == 1 { out.opposite() } else { out };
        if plan.side == flow {
            return;
        }
        let back = plan.side == flow.opposite();
        plan.way = if back { 2 } else { 1 };
        let sign = if back { 1 } else { outward(plan.side).1 as i32 };
        let u = if back {
            U {
                far: f64::NEG_INFINITY,
                ..u
            }
        } else {
            u
        };
        add(beside, (u.i, u.end, sign), u);
    };
    let n = graph.nodes.len();
    for (k, e) in graph.edges.iter().enumerate() {
        let (s, t) = ends[k];
        if s == t || s >= n || t >= n {
            continue;
        }
        for (end, port) in [e.ports.source, e.ports.target].into_iter().enumerate() {
            let Some(port) = port else { continue };
            let (i, o) = if end == 1 { (t, s) } else { (s, t) };
            let dir = dirs[i];
            // Rows further from the other rank first: the top rows of a TB source, and so on.
            let far = if (end == 1) == matches!(dir, Dir::BT | Dir::RL) {
                port.offset
            } else {
                -port.offset
            };
            plans[k][end] = Some(Plan {
                side: Side::Top,
                dx: 0.0,
                way: 0,
                offset: port.offset,
            });
            let u = U { k, end, i, o, far };
            let side = sides
                .and_then(|sides| sides.iter().find(|(key, _)| *key == 2 * k + end))
                .map(|&(_, side)| side)
                .or(port.side);
            let Some(side) = side.or_else(|| {
                (!vertical(dir)).then(|| {
                    if end == 1 {
                        flow_out(dir).opposite()
                    } else {
                        flow_out(dir)
                    }
                })
            }) else {
                add(&mut facing, 2 * i + end, u);
                continue;
            };
            plans[k][end].as_mut().expect("plan").side = side;
            file(&mut plans, &mut beside, u);
        }
    }
    for (_, list) in &facing {
        let order = rows(list);
        let left = if one(list) { 0 } else { order.len() >> 1 };
        for &u in list {
            plans[u.k][u.end].as_mut().expect("plan").side = if index_of(&order, u.far) < left {
                Side::Left
            } else {
                Side::Right
            };
            file(&mut plans, &mut beside, u);
        }
    }
    for ((_, _, sign), list) in &beside {
        let order = rows(list);
        for u in list {
            let step = (order.len() - 1 - index_of(&order, u.far)) as f64;
            plans[u.k][u.end].as_mut().expect("plan").dx =
                *sign as f64 * (half(u.i) + mm.corner + step * mm.port_pitch);
        }
        widen(
            list[0].i,
            2.0 * mm.corner + (order.len() - 1) as f64 * mm.port_pitch,
        );
    }
    for (k, pair) in plans.iter_mut().enumerate() {
        for (end, plan) in pair.iter_mut().enumerate() {
            if let Some(plan) = plan
                && plan.way == 0
            {
                let i = if end == 1 { ends[k].1 } else { ends[k].0 };
                plan.dx = plan.offset - half(i);
            }
        }
    }
    Some(plans)
}

/// A box: its middle and size.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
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

// The point on `side` of box `b`, `offset` from its top or left.
fn on(b: Rect, side: Side, offset: f64) -> Point {
    let (x_axis, sign) = outward(side);
    let p = Point {
        x: b.x - b.width / 2.0 + offset,
        y: b.y - b.height / 2.0 + offset,
    };
    if x_axis {
        with(p, true, b.x + (sign * b.width) / 2.0)
    } else {
        with(p, false, b.y + (sign * b.height) / 2.0)
    }
}

// The points from the port of `plan` on box `b` to `q`, where `layered` held the end, first to last.
fn lead(plan: &Plan, b: Rect, q: Point, mm: &EngineMetrics) -> Vec<Point> {
    let p = on(b, plan.side, plan.offset);
    let (x_axis, sign) = outward(plan.side);
    if plan.way == 1 {
        return vec![p, with(p, x_axis, get(q, x_axis)), q];
    }
    let stub = with(p, x_axis, get(p, x_axis) + sign * mm.corner);
    vec![p, stub, with(stub, !x_axis, get(q, !x_axis)), q]
}

/// Puts the ends of `edge` with a plan on their ports: a route held beside or behind its node
/// runs from the port to where it was held. Sets the sides it reports.
pub(crate) fn port_ends(
    edge: &mut LayoutModelEdge,
    [s, t]: &[Option<Plan>; 2],
    boxes: [Rect; 2],
    mm: &EngineMetrics,
) {
    let at = |p: &RoutePoint| Point { x: p.x, y: p.y };
    let mut pts: Vec<Point> = edge.points.iter().map(at).collect();
    let mut changed = false;
    if let Some(s) = s.filter(|s| s.way != 0) {
        let mut lead = lead(&s, boxes[0], pts[0], mm);
        lead.pop();
        lead.extend(pts);
        pts = lead;
        changed = true;
    }
    if let Some(t) = t.filter(|t| t.way != 0) {
        let last = pts[pts.len() - 1];
        let lead = lead(&t, boxes[1], last, mm);
        pts.extend(lead.into_iter().rev().skip(1));
        changed = true;
    }
    if changed {
        edge.points = (0..pts.len())
            .map(|i| {
                let p = pts[i];
                let q = pts[if i == 0 { 1 } else { i - 1 }];
                RoutePoint {
                    x: p.x,
                    y: p.y,
                    axis: if (q.y - p.y).abs() < 1e-9 {
                        crate::layout::Axis::H
                    } else {
                        crate::layout::Axis::V
                    },
                }
            })
            .collect();
    }
    if let Some(s) = s {
        edge.ports.0 = s.side;
    }
    if let Some(t) = t {
        edge.ports.1 = t.side;
    }
}

/// The sides of every facing end of `graph`'s edges, from where `boxes` placed the nodes (D794),
/// when one of them is not the side its plan took; else `None`. Keys are `2 * edge + end`.
pub(crate) fn misfits(
    graph: &LayoutGraph,
    plans: &Plans,
    ends: &[(usize, usize)],
    dirs: &[Dir],
    boxes: &dyn Fn(usize) -> Rect,
) -> Option<Vec<(usize, Side)>> {
    let mut facing: Vec<(usize, Vec<U>)> = Vec::new();
    let mut keyed: Vec<(usize, U)> = Vec::new();
    for (k, pair) in plans.iter().enumerate() {
        for (end, plan) in pair.iter().enumerate() {
            let (s, t) = ends[k];
            let i = if end == 1 { t } else { s };
            let port = if end == 1 {
                graph.edges[k].ports.target
            } else {
                graph.edges[k].ports.source
            };
            if plan.is_none() || !port.is_some_and(|p| p.side.is_none()) {
                continue;
            }
            let u = U {
                k,
                end,
                i,
                o: if end == 1 { s } else { t },
                far: 0.0,
            };
            add(&mut facing, 2 * i + end, u);
            keyed.push((2 * k + end, u));
        }
    }
    let mut want = Vec::new();
    let mut wrong = 0;
    for (key, u) in keyed {
        let list = &facing
            .iter()
            .find(|(f, _)| *f == 2 * u.i + (key & 1))
            .expect("facing")
            .1;
        let plan = plans[u.k][u.end].expect("plan");
        // The ends that share this one's port take one side, from the middle of their other ends
        // (D828).
        let row: Vec<&U> = list
            .iter()
            .filter(|v| plans[v.k][v.end].expect("plan").offset == plan.offset)
            .collect();
        let mid = row.iter().fold(0.0, |x, v| x + boxes(v.o).x) / row.len() as f64;
        let side = if (vertical(dirs[u.i]) && one(list)) || mid >= boxes(u.i).x {
            Side::Right
        } else {
            Side::Left
        };
        want.push((key, side));
        if side != plan.side {
            wrong += 1;
        }
    }
    (wrong > 0).then_some(want)
}

/// Every point of every route of `model`.
pub(crate) fn route_points(model: &LayoutModel) -> Vec<Point> {
    model
        .edges
        .iter()
        .flat_map(|r| r.points.iter().map(|p| Point { x: p.x, y: p.y }))
        .collect()
}

/// Grows the drawing where the `drawn` points reach into its `margin`, moving everything over.
pub(crate) fn grow(model: &mut LayoutModel, drawn: &[Point], margin: f64) {
    // `Math.min(...)`/`Math.max(...)` of the points: ±Infinity for none.
    let fold = |init: f64, f: fn(f64, f64) -> f64, x: bool| {
        drawn
            .iter()
            .map(|p| if x { p.x } else { p.y })
            .fold(init, f)
    };
    let dx = jsnum::max(0.0, margin - fold(f64::INFINITY, jsnum::min, true));
    let dy = jsnum::max(0.0, margin - fold(f64::INFINITY, jsnum::min, false));
    model.width = jsnum::max(
        model.width,
        fold(f64::NEG_INFINITY, jsnum::max, true) + margin,
    ) + dx;
    model.height = jsnum::max(
        model.height,
        fold(f64::NEG_INFINITY, jsnum::max, false) + margin,
    ) + dy;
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

/// Moves each group's title that a route crosses along its band, to the nearest place no route
/// crosses within the group's padding (`clearTitles`).
/// The slack `titleCrossings` allows: a centre this close past a route counts as uncrossed.
const SLACK: f64 = 0.5;

pub(crate) fn clear_titles(graph: &LayoutGraph, mut model: LayoutModel) -> LayoutModel {
    let gap = graph
        .metrics
        .unwrap_or(super::units::PX_ENGINE)
        .end_label_across;
    let mut cut: Option<Vec<(Vec<Point>, f64, f64)>> = None;
    for (j, g) in graph.groups.iter().enumerate() {
        let Some(size) = g.title else { continue };
        if size.width <= 2.0 * SLACK || size.height <= 2.0 * SLACK {
            continue;
        }
        let gi = model
            .groups
            .get(j)
            .filter(|b| b.id == g.id)
            .map(|_| j)
            .or_else(|| model.groups.iter().position(|b| b.id == g.id));
        let Some(gi) = gi else { continue };
        let b = &model.groups[gi];
        let (x, y) = (b.title.x, b.title.y);
        let half = size.width / 2.0;
        let cut = cut.get_or_insert_with(|| pieces(&model));
        let mut taken = spans(cut, y, size.height / 2.0, gap + half);
        // Covered, `d` inside a span's ends: d = gap + SLACK matches `titleCrossings` slack.
        let hit = |c: f64, d: f64| taken.iter().any(|&(lo, hi)| c > lo + d && c < hi - d);
        if !hit(x, gap + SLACK) {
            continue;
        }
        let room = b.width / 2.0 - jsnum::max(g.padding.left, g.padding.right) - half;
        if room < 0.0 {
            continue;
        }
        // The nearest end of a span that no span covers, left side on a tie.
        let mut fits: Vec<f64> = taken
            .iter()
            .flat_map(|&(lo, hi)| [lo, hi])
            .filter(|&c| (c - b.x).abs() <= room && !hit(c, 0.0))
            .collect();
        fits.sort_by(|a, c| {
            let d = (a - x).abs() - (c - x).abs();
            let d = if d == 0.0 || d.is_nan() { a - c } else { d };
            d.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
        });
        let nx = match fits.first() {
            Some(&f) => f,
            None => {
                let bx = b.x;
                best_clearance_x(&mut taken, gap, bx - room, bx + room, x)
            }
        };
        model.groups[gi].title.x = nx;
    }
    model
}

// D917: fall back to the uncrossed centre with the most clearance inside padding bounds.
// Shrinking each span by `gap` gives the obstacle stretch `[a + gap, b - gap]`; sweeping in
// start order puts a candidate at the midpoint of every gap (or touching point) between merged
// obstacles, plus the padding bounds `lo` and `hi`.
fn best_clearance_x(taken: &mut [(f64, f64)], gap: f64, lo: f64, hi: f64, x: f64) -> f64 {
    taken.sort_by(|a, b| {
        (a.0 - b.0)
            .partial_cmp(&0.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut best_x = x;
    let mut best_clr = f64::NEG_INFINITY;
    let mut pick = |c: f64, clr: f64| {
        if clr >= -SLACK {
            let mut d = best_clr - clr;
            if d == 0.0 || d.is_nan() {
                d = (c - x).abs() - (best_x - x).abs();
            }
            if d == 0.0 || d.is_nan() {
                d = c - best_x;
            }
            if d < 0.0 {
                best_clr = clr;
                best_x = c;
            }
        }
    };
    let bound_clr = |c: f64| {
        let mut min = f64::INFINITY;
        for &(a, b) in taken.iter() {
            min = jsnum::min(min, jsnum::max(a + gap - c, c - b + gap));
        }
        min
    };
    pick(lo, bound_clr(lo));
    pick(hi, bound_clr(hi));
    let mut reach = taken[0].1 - gap;
    for &(a, b) in taken.iter().skip(1) {
        let start = a + gap;
        let mid = (reach + start) / 2.0;
        if mid > lo && mid < hi {
            pick(mid, (start - reach) / 2.0);
        }
        reach = jsnum::max(reach, b - gap);
    }
    best_x
}

// The routes cut into pieces of up to 32 segments, each with the top and bottom it reaches.
fn pieces(model: &LayoutModel) -> Vec<(Vec<Point>, f64, f64)> {
    let mut cut = Vec::new();
    for e in &model.edges {
        let points: Vec<Point> = e.points.iter().map(|p| Point { x: p.x, y: p.y }).collect();
        let mut s = 1;
        while s < points.len() {
            let p = points[s - 1..(s + 32).min(points.len())].to_vec();
            let mut t = f64::INFINITY;
            let mut b = -t;
            for q in &p {
                t = jsnum::min(t, q.y);
                b = jsnum::max(b, q.y);
            }
            cut.push((p, t, b));
            s += 32;
        }
    }
    cut
}

// The open spans of title centres that would put a title, `reach` wide either side of its
// centre, over a route segment that runs in the band `half` above and below `y`, in route order.
// A piece that misses the band has no segment in it. The band shrinks by SLACK at each side,
// as the title box `titleCrossings` tests does, so a route in that outer sliver is no obstacle.
fn spans(cut: &[(Vec<Point>, f64, f64)], y: f64, half: f64, reach: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let band = |lo: f64, hi: f64| lo < y + half - SLACK && hi > y - half + SLACK;
    for (p, top, bottom) in cut {
        if !band(*top, *bottom) {
            continue;
        }
        for i in 1..p.len() {
            let (a, b) = (p[i - 1], p[i]);
            if band(jsnum::min(a.y, b.y), jsnum::max(a.y, b.y)) {
                out.push((jsnum::min(a.x, b.x) - reach, jsnum::max(a.x, b.x) + reach));
            }
        }
    }
    out
}
