// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/layout/tree/tree.ts` and
// `src/layout/tree/index.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `tree` layout engine: a two-sided tidy tree, the root in the middle, its first branches
//! to the right and the rest to the left, each side a tidy tree whose levels run outwards.
//! `spacing.rank` is the gap from a parent to its children, `spacing.node` the gap between
//! siblings. Input that is not one tree is laid out as a spanning forest: each node's parent is
//! the source of its first incoming edge; where those parents make a cycle, the cycle's first
//! node in source order becomes a root. `direction`, `available_width` and `routing` are not
//! used.

use std::collections::{HashMap, HashSet};

use super::graph::{LayoutError, finite};
use super::types::{
    Axis, LayoutEdge, LayoutGraph, LayoutGroup, LayoutModel, LayoutModelEdge, LayoutModelGroup,
    LayoutModelNode, Point, RoutePoint, Side, title_align, title_low, title_point,
};
use crate::jsnum::{max, min};

/// A box: its corners.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Rect {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

fn check(graph: &LayoutGraph) -> Result<HashMap<&str, usize>, LayoutError> {
    let mut index = HashMap::new();
    let mut ids: HashSet<&str> = HashSet::new();
    for (i, n) in graph.nodes.iter().enumerate() {
        if !ids.insert(&n.id) {
            return Err(LayoutError::new(format!("duplicate node id '{}'", n.id)));
        }
        index.insert(n.id.as_str(), i);
        finite(n.width, format_args!("width of node '{}'", n.id))?;
        finite(n.height, format_args!("height of node '{}'", n.id))?;
    }
    for g in &graph.groups {
        if !ids.insert(&g.id) {
            return Err(LayoutError::new(format!("duplicate group id '{}'", g.id)));
        }
        let p = g.padding;
        for v in [p.top, p.right, p.bottom, p.left] {
            finite(v, format_args!("padding of group '{}'", g.id))?;
        }
    }
    let mut edges = HashSet::new();
    for e in &graph.edges {
        if !edges.insert(e.id.as_str()) {
            return Err(LayoutError::new(format!("duplicate edge id '{}'", e.id)));
        }
        if !ids.contains(e.source.as_str()) {
            return Err(LayoutError::new(format!(
                "edge '{}' has unknown source '{}'",
                e.id, e.source
            )));
        }
        if !ids.contains(e.target.as_str()) {
            return Err(LayoutError::new(format!(
                "edge '{}' has unknown target '{}'",
                e.id, e.target
            )));
        }
        for s in [e.label, e.start_label, e.end_label].into_iter().flatten() {
            finite(s.width, format_args!("label width of edge '{}'", e.id))?;
            finite(s.height, format_args!("label height of edge '{}'", e.id))?;
        }
    }
    finite(graph.spacing.node, format_args!("spacing.node"))?;
    finite(graph.spacing.rank, format_args!("spacing.rank"))?;
    finite(
        graph.diagram_padding.unwrap_or(0.0),
        format_args!("diagramPadding"),
    )?;
    Ok(index)
}

const NONE: usize = usize::MAX;

/// The spanning forest: for each node, the edge that makes it a child, or `NONE` for a root.
fn tree_edges(graph: &LayoutGraph, index: &HashMap<&str, usize>) -> Vec<usize> {
    let n = graph.nodes.len();
    let mut parent = vec![NONE; n];
    let mut via = vec![NONE; n];
    for (k, e) in graph.edges.iter().enumerate() {
        let (Some(&s), Some(&t)) = (index.get(e.source.as_str()), index.get(e.target.as_str()))
        else {
            continue;
        };
        if s == t || via[t] != NONE {
            continue;
        }
        parent[t] = s;
        via[t] = k;
    }
    // 0 unseen, 1 on the current walk up, 2 settled.
    let mut state = vec![0u8; n];
    let mut walk: Vec<usize> = Vec::new();
    for i in 0..n {
        walk.clear();
        let mut v = i;
        while v != NONE && state[v] == 0 {
            state[v] = 1;
            walk.push(v);
            v = parent[v];
        }
        if v != NONE && state[v] == 1 {
            // The walk ran into itself: the cycle is the part of the walk from `v` on.
            let from = walk.iter().position(|&u| u == v).unwrap_or(0);
            let root = walk[from..].iter().copied().fold(v, usize::min);
            via[root] = NONE;
        }
        for &u in &walk {
            state[u] = 2;
        }
    }
    via
}

struct Forest<'g> {
    graph: &'g LayoutGraph,
    index: HashMap<&'g str, usize>,
    via: Vec<usize>,
    first: Vec<usize>,
    next: Vec<usize>,
    gap: Vec<f64>,
    label: Vec<f64>,
    w: Vec<f64>,
    h: Vec<f64>,
    order: Vec<usize>,
}

fn forest_of(graph: &LayoutGraph) -> Result<Forest<'_>, LayoutError> {
    let index = check(graph)?;
    let n = graph.nodes.len();
    let via = tree_edges(graph, &index);
    let w: Vec<f64> = graph.nodes.iter().map(|d| d.width).collect();
    let h: Vec<f64> = graph.nodes.iter().map(|d| d.height).collect();
    let mut first = vec![NONE; n];
    let mut last = vec![NONE; n];
    let mut next = vec![NONE; n];
    let mut gap = vec![graph.spacing.rank; n];
    let mut label = vec![0.0; n];
    for (k, e) in graph.edges.iter().enumerate() {
        let Some(&t) = index.get(e.target.as_str()) else {
            continue;
        };
        if via[t] != k {
            continue;
        }
        let s = index[e.source.as_str()];
        if first[s] == NONE {
            first[s] = t;
        } else {
            next[last[s]] = t;
        }
        last[s] = t;
        if let Some(l) = e.label {
            gap[s] = max(gap[s], l.width);
            label[t] = l.height;
        }
    }
    let mut order = Vec::with_capacity(n);
    let mut stack = Vec::new();
    let mut kids = Vec::new();
    for r in 0..n {
        if via[r] != NONE {
            continue;
        }
        stack.push(r);
        while let Some(v) = stack.pop() {
            order.push(v);
            kids.clear();
            let mut c = first[v];
            while c != NONE {
                kids.push(c);
                c = next[c];
            }
            stack.extend(kids.iter().rev());
        }
    }
    Ok(Forest {
        graph,
        index,
        via,
        first,
        next,
        gap,
        label,
        w,
        h,
        order,
    })
}

/// Each subtree's band across the flow: `extent` its height, `rel` its offset among its
/// siblings, `own` the node's top inside it, and `kids` where its children's bands start.
struct Bands {
    extent: Vec<f64>,
    rel: Vec<f64>,
    own: Vec<f64>,
    kids: Vec<f64>,
    /// Height of the run of siblings `stack` stacked last.
    stacked: f64,
}

impl Bands {
    fn new(f: &Forest<'_>) -> Self {
        let n = f.w.len();
        let mut b = Self {
            extent: vec![0.0; n],
            rel: vec![0.0; n],
            own: vec![0.0; n],
            kids: vec![0.0; n],
            stacked: 0.0,
        };
        for &v in f.order.iter().rev() {
            if f.via[v] == NONE {
                continue;
            }
            if f.first[v] == NONE {
                b.extent[v] = f.h[v];
                continue;
            }
            let middle = b.stack(f, f.first[v], NONE);
            let top = middle - f.h[v] / 2.0;
            let mut low = min(0.0, top);
            let mut high = max(b.stacked, top + f.h[v]);
            let mut c = f.first[v];
            while c != NONE {
                if f.label[c] != 0.0 {
                    let mid = (middle + b.rel[c] + b.own[c] + f.h[c] / 2.0) / 2.0;
                    low = min(low, mid - f.label[c] / 2.0);
                    high = max(high, mid + f.label[c] / 2.0);
                }
                c = f.next[c];
            }
            b.extent[v] = high - low;
            b.own[v] = top - low;
            b.kids[v] = -low;
        }
        b
    }

    /// Stacks the siblings from `from` up to (not including) `to`, a node gap apart, and
    /// returns where their parent's middle belongs: halfway between the first's and the last's.
    fn stack(&mut self, f: &Forest<'_>, from: usize, to: usize) -> f64 {
        let across = f.graph.spacing.node;
        let mut y = 0.0;
        let mut end = from;
        let mut c = from;
        while c != to {
            self.rel[c] = y;
            y += self.extent[c] + across;
            end = c;
            c = f.next[c];
        }
        self.stacked = y - across;
        let mid = |b: &Self, c: usize| b.rel[c] + b.own[c] + f.h[c] / 2.0;
        (mid(self, from) + mid(self, end)) / 2.0
    }
}

/// The first branches go right and the rest left, cut where the sides' heights are closest
/// (the earlier cut on a tie). Returns the first left branch, or `NONE`.
fn split(f: &Forest<'_>, b: &Bands, root: usize) -> usize {
    let across = f.graph.spacing.node;
    let mut count = 0.0;
    let mut total = 0.0;
    let mut c = f.first[root];
    while c != NONE {
        count += 1.0;
        total += b.extent[c];
        c = f.next[c];
    }
    let mut cut = NONE;
    let mut best = f64::INFINITY;
    let mut right = 0.0;
    let mut k = 0.0;
    let mut c = f.first[root];
    while c != NONE && f.next[c] != NONE {
        right += b.extent[c];
        k += 1.0;
        let diff = (2.0 * right - total + (2.0 * k - count) * across).abs();
        if diff < best {
            best = diff;
            cut = f.next[c];
        }
        c = f.next[c];
    }
    cut
}

/// Node centres and sides (1 right, -1 left); returns the bottom of the last tree.
fn place(f: &Forest<'_>, b: &mut Bands, x: &mut [f64], y: &mut [f64], side: &mut [f64]) -> f64 {
    let mut band = vec![0.0; f.w.len()];
    let mut cursor = 0.0;
    let mut start = 0;
    while start < f.order.len() {
        let mut end = start + 1;
        while end < f.order.len() && f.via[f.order[end]] != NONE {
            end += 1;
        }
        let root = f.order[start];
        let cut = split(f, b, root);
        for (from, to, dir) in [(f.first[root], cut, 1.0), (cut, NONE, -1.0)] {
            if from == NONE || from == to {
                continue;
            }
            let middle = b.stack(f, from, to);
            let mut c = from;
            while c != to {
                band[c] = b.rel[c] - middle;
                side[c] = dir;
                c = f.next[c];
            }
        }
        let mut top = -f.h[root] / 2.0;
        let mut bottom = f.h[root] / 2.0;
        for &v in &f.order[start..end] {
            if v != root {
                y[v] = band[v] + b.own[v] + f.h[v] / 2.0;
                top = min(top, band[v] + b.own[v]);
                bottom = max(bottom, y[v] + f.h[v] / 2.0);
            }
            let mut c = f.first[v];
            while c != NONE {
                if v != root {
                    side[c] = side[v];
                    band[c] = band[v] + b.kids[v] + b.rel[c];
                }
                x[c] = x[v] + side[c] * (f.w[v] / 2.0 + f.gap[v] + f.w[c] / 2.0);
                c = f.next[c];
            }
        }
        // The root's edge labels sit outside every band, halfway out to its branches.
        let mut c = f.first[root];
        while c != NONE {
            top = min(top, y[c] / 2.0 - f.label[c] / 2.0);
            bottom = max(bottom, y[c] / 2.0 + f.label[c] / 2.0);
            c = f.next[c];
        }
        let shift = if start == 0 { 0.0 } else { cursor - top };
        for &v in &f.order[start..end] {
            y[v] += shift;
        }
        cursor = bottom + shift + f.graph.spacing.node;
        start = end;
    }
    cursor
}

fn grow(into: &mut HashMap<String, Rect>, id: &str, r: Rect) {
    match into.get_mut(id) {
        None => {
            into.insert(id.to_owned(), r);
        }
        Some(c) => {
            c.x0 = min(c.x0, r.x0);
            c.y0 = min(c.y0, r.y0);
            c.x1 = max(c.x1, r.x1);
            c.y1 = max(c.y1, r.y1);
        }
    }
}

/// Each group's nesting depth (1 at the top), memoised; a cycle of parents counts from where
/// the walk met itself.
fn group_depths(groups: &[LayoutGroup]) -> HashMap<&str, usize> {
    let by_id: HashMap<&str, &LayoutGroup> = groups.iter().map(|g| (g.id.as_str(), g)).collect();
    let mut depth: HashMap<&str, usize> = HashMap::new();
    let mut chain: Vec<&str> = Vec::new();
    let mut on_chain: HashSet<&str> = HashSet::new();
    for g in groups {
        chain.clear();
        on_chain.clear();
        let mut at = Some(g.id.as_str());
        while let Some(id) = at {
            if !by_id.contains_key(id) || depth.contains_key(id) || on_chain.contains(id) {
                break;
            }
            chain.push(id);
            on_chain.insert(id);
            at = by_id[id].parent.as_deref();
        }
        let mut d = at.and_then(|id| depth.get(id).copied()).unwrap_or(0);
        for &id in chain.iter().rev() {
            d += 1;
            depth.insert(id, d);
        }
    }
    depth
}

/// Group boxes: their content's bounds plus padding, inner groups first, at least as wide as
/// the title. A group with no nodes in it is stacked below everything else.
fn group_boxes(graph: &LayoutGraph, boxes: &mut HashMap<String, Rect>, below: f64) {
    let by_id: HashMap<&str, &LayoutGroup> =
        graph.groups.iter().map(|g| (g.id.as_str(), g)).collect();
    let mut content: HashMap<String, Rect> = HashMap::new();
    for n in &graph.nodes {
        if let Some(p) = &n.parent
            && by_id.contains_key(p.as_str())
        {
            grow(&mut content, p, boxes[&n.id]);
        }
    }
    let depth = group_depths(&graph.groups);
    let mut inner: Vec<(usize, usize)> = graph
        .groups
        .iter()
        .enumerate()
        .map(|(k, g)| (k, depth.get(g.id.as_str()).copied().unwrap_or(0)))
        .collect();
    inner.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let inner: Vec<&LayoutGroup> = inner.into_iter().map(|(k, _)| &graph.groups[k]).collect();
    let close = |g: &LayoutGroup,
                 c: Rect,
                 boxes: &mut HashMap<String, Rect>,
                 content: &mut HashMap<String, Rect>| {
        let pad = g.padding;
        let mut r = Rect {
            x0: c.x0 - pad.left,
            y0: c.y0 - pad.top,
            x1: c.x1 + pad.right,
            y1: c.y1 + pad.bottom,
        };
        let short = g.title.map_or(0.0, |t| t.width) + pad.left + pad.right - (r.x1 - r.x0);
        if short > 0.0 {
            r.x0 -= short / 2.0;
            r.x1 += short / 2.0;
        }
        boxes.insert(g.id.clone(), r);
        if let Some(p) = &g.parent
            && *p != g.id
            && by_id.contains_key(p.as_str())
        {
            grow(content, p, r);
        }
    };
    let mut empty: Vec<&LayoutGroup> = Vec::new();
    let mut is_empty: HashSet<&str> = HashSet::new();
    for &g in &inner {
        match content.get(&g.id).copied() {
            Some(c) => close(g, c, boxes, &mut content),
            None => {
                empty.push(g);
                is_empty.insert(&g.id);
            }
        }
    }
    if empty.is_empty() {
        return;
    }
    let mut cursor = below;
    for g in &graph.groups {
        if let Some(r) = boxes.get(&g.id) {
            cursor = max(cursor, r.y1 + graph.spacing.node);
        }
    }
    for &g in &empty {
        let c = match content.get(&g.id).copied() {
            Some(c) => c,
            None => {
                let pad = g.padding;
                let c = Rect {
                    x0: 0.0,
                    y0: cursor + pad.top,
                    x1: 0.0,
                    y1: cursor + pad.top,
                };
                cursor += pad.top + pad.bottom + graph.spacing.node;
                c
            }
        };
        close(g, c, boxes, &mut content);
    }
    // The groups closed first, again, now that their content may hold an empty group.
    for &g in &inner {
        if !is_empty.contains(g.id.as_str()) {
            let c = content[&g.id];
            close(g, c, boxes, &mut content);
        }
    }
}

/// Where the line from a box's centre towards (dx, dy), not both 0, leaves it, and through
/// which side.
fn exit(r: Rect, dx: f64, dy: f64) -> (RoutePoint, Side) {
    let hw = (r.x1 - r.x0) / 2.0;
    let hh = (r.y1 - r.y0) / 2.0;
    let tx = if dx == 0.0 {
        f64::INFINITY
    } else {
        hw / dx.abs()
    };
    let ty = if dy == 0.0 {
        f64::INFINITY
    } else {
        hh / dy.abs()
    };
    let flat = tx <= ty;
    let t = min(tx, ty);
    let side = if flat {
        if dx > 0.0 { Side::Right } else { Side::Left }
    } else if dy > 0.0 {
        Side::Bottom
    } else {
        Side::Top
    };
    (
        RoutePoint {
            x: r.x0 + hw + t * dx,
            y: r.y0 + hh + t * dy,
            axis: if flat { Axis::H } else { Axis::V },
        },
        side,
    )
}

struct Route {
    points: Vec<RoutePoint>,
    ports: (Side, Side),
    label: Option<Point>,
    start_label: Option<Point>,
    end_label: Option<Point>,
}

/// A straight route between two boxes' borders; a loop off the right side for one box.
fn straight(from: Rect, to: Rect, same: bool, lp: f64) -> (Vec<RoutePoint>, (Side, Side)) {
    if same {
        let q = (from.y1 - from.y0) / 4.0;
        let cy = (from.y0 + from.y1) / 2.0;
        let p = |x: f64, y: f64, axis: Axis| RoutePoint { x, y, axis };
        return (
            vec![
                p(from.x1, cy - q, Axis::H),
                p(from.x1 + lp, cy - q, Axis::H),
                p(from.x1 + lp, cy + q, Axis::V),
                p(from.x1, cy + q, Axis::H),
            ],
            (Side::Right, Side::Right),
        );
    }
    let mut dx = (to.x0 + to.x1 - from.x0 - from.x1) / 2.0;
    let dy = (to.y0 + to.y1 - from.y0 - from.y1) / 2.0;
    if dx == 0.0 && dy == 0.0 {
        dx = 1.0;
    }
    let (a, sa) = exit(from, dx, dy);
    let (mut b, sb) = exit(to, -dx, -dy);
    b.axis = a.axis;
    (vec![a, b], (sa, sb))
}

/// A tree edge leaves its parent on the side facing the child and enters the child's near
/// side; any other edge runs straight between the two boxes' borders.
fn route(
    f: &Forest<'_>,
    e: &LayoutEdge,
    k: usize,
    x: &[f64],
    y: &[f64],
    side: &[f64],
    boxes: &HashMap<String, Rect>,
) -> Route {
    let t = f.index.get(e.target.as_str()).copied();
    let (points, ports) = match t {
        Some(t) if f.via[t] == k => {
            let s = f.index[e.source.as_str()];
            let dir = side[t];
            (
                vec![
                    RoutePoint {
                        x: x[s] + (dir * f.w[s]) / 2.0,
                        y: y[s],
                        axis: Axis::H,
                    },
                    RoutePoint {
                        x: x[t] - (dir * f.w[t]) / 2.0,
                        y: y[t],
                        axis: Axis::H,
                    },
                ],
                if dir > 0.0 {
                    (Side::Right, Side::Left)
                } else {
                    (Side::Left, Side::Right)
                },
            )
        }
        _ => {
            // The source and target ids are the same box when one id names both ends.
            let same = e.source == e.target;
            straight(
                boxes[&e.source],
                boxes[&e.target],
                same,
                f.graph.spacing.rank / 2.0,
            )
        }
    };
    let a = points[0];
    let b = points[points.len() - 1];
    let along = |u: f64| Point {
        x: a.x + (b.x - a.x) * u,
        y: a.y + (b.y - a.y) * u,
    };
    Route {
        label: e.label.map(|_| along(0.5)),
        start_label: e.start_label.map(|_| along(0.25)),
        end_label: e.end_label.map(|_| along(0.75)),
        points,
        ports,
    }
}

/// Everything's bounds: boxes, route points and labels.
fn bounds(graph: &LayoutGraph, boxes: &[Rect], routes: &[Route]) -> Rect {
    let mut all = Rect {
        x0: f64::INFINITY,
        y0: f64::INFINITY,
        x1: f64::NEG_INFINITY,
        y1: f64::NEG_INFINITY,
    };
    let mut take = |x: f64, y: f64, hw: f64, hh: f64| {
        all.x0 = min(all.x0, x - hw);
        all.y0 = min(all.y0, y - hh);
        all.x1 = max(all.x1, x + hw);
        all.y1 = max(all.y1, y + hh);
    };
    for r in boxes {
        take(
            (r.x0 + r.x1) / 2.0,
            (r.y0 + r.y1) / 2.0,
            (r.x1 - r.x0) / 2.0,
            (r.y1 - r.y0) / 2.0,
        );
    }
    for (e, r) in graph.edges.iter().zip(routes) {
        for p in &r.points {
            take(p.x, p.y, 0.0, 0.0);
        }
        for (size, p) in [
            (e.label, r.label),
            (e.start_label, r.start_label),
            (e.end_label, r.end_label),
        ] {
            if let (Some(s), Some(p)) = (size, p) {
                take(p.x, p.y, s.width / 2.0, s.height / 2.0);
            }
        }
    }
    if all.x0 > all.x1 {
        Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 0.0,
            y1: 0.0,
        }
    } else {
        all
    }
}

/// Lays out a graph as a two-sided tidy tree (upstream's `tree` engine).
///
/// # Errors
///
/// A [`LayoutError`] for a graph upstream rejects: duplicate ids, unknown edge ends, and sizes
/// that are negative or not finite.
pub fn layout_tree(graph: &LayoutGraph) -> Result<LayoutModel, LayoutError> {
    let f = forest_of(graph)?;
    let n = graph.nodes.len();
    let mut x = vec![0.0; n];
    let mut y = vec![0.0; n];
    let mut side = vec![0.0; n];
    let mut bands = Bands::new(&f);
    let cursor = place(&f, &mut bands, &mut x, &mut y, &mut side);
    let mut boxes: HashMap<String, Rect> = HashMap::new();
    for (i, d) in graph.nodes.iter().enumerate() {
        boxes.insert(
            d.id.clone(),
            Rect {
                x0: x[i] - f.w[i] / 2.0,
                y0: y[i] - f.h[i] / 2.0,
                x1: x[i] + f.w[i] / 2.0,
                y1: y[i] + f.h[i] / 2.0,
            },
        );
    }
    group_boxes(graph, &mut boxes, cursor);
    let routes: Vec<Route> = graph
        .edges
        .iter()
        .enumerate()
        .map(|(k, e)| route(&f, e, k, &x, &y, &side, &boxes))
        .collect();
    // Upstream walks its box map in insertion order: the nodes, then the groups.
    let ordered: Vec<Rect> = graph
        .nodes
        .iter()
        .map(|d| d.id.as_str())
        .chain(graph.groups.iter().map(|g| g.id.as_str()))
        .filter_map(|id| boxes.get(id).copied())
        .collect();
    let pad = graph.diagram_padding.unwrap_or(0.0);
    let all = bounds(graph, &ordered, &routes);
    let dx = pad - all.x0;
    let dy = pad - all.y0;
    let mv = |p: Point| Point {
        x: p.x + dx,
        y: p.y + dy,
    };
    let nodes = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, d)| LayoutModelNode {
            id: d.id.clone(),
            x: x[i] + dx,
            y: y[i] + dy,
            width: f.w[i],
            height: f.h[i],
        })
        .collect();
    let groups = graph
        .groups
        .iter()
        .map(|g| {
            let r = boxes[&g.id];
            let frame = [r.x0 + dx, r.y0 + dy, r.x1 + dx, r.y1 + dy];
            let p = &g.padding;
            let (tx, ty) = title_point(
                g,
                frame,
                (if title_low(g) { p.bottom } else { p.top }) / 2.0,
                if title_align(g) < 0.0 {
                    p.left
                } else {
                    p.right
                },
            );
            LayoutModelGroup {
                id: g.id.clone(),
                x: (r.x0 + r.x1) / 2.0 + dx,
                y: (r.y0 + r.y1) / 2.0 + dy,
                width: r.x1 - r.x0,
                height: r.y1 - r.y0,
                title: Point { x: tx, y: ty },
            }
        })
        .collect();
    let edges = graph
        .edges
        .iter()
        .zip(routes)
        .map(|(e, r)| LayoutModelEdge {
            curve: None,
            radius: None,
            id: e.id.clone(),
            points: r
                .points
                .iter()
                .map(|p| RoutePoint {
                    x: p.x + dx,
                    y: p.y + dy,
                    axis: p.axis,
                })
                .collect(),
            label: r.label.map(mv),
            start_label: r.start_label.map(mv),
            end_label: r.end_label.map(mv),
            ports: r.ports,
        })
        .collect();
    Ok(LayoutModel {
        warnings: Vec::new(),
        width: all.x1 - all.x0 + 2.0 * pad,
        height: all.y1 - all.y0 + 2.0 * pad,
        nodes,
        edges,
        groups,
        direction: graph.direction,
    })
}
