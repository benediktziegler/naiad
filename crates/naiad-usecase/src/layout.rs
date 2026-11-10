// Ported from mermaid 12.3.0: `src/diagrams/usecase/usecaseRenderer.ts`
// (`prepareUsecaseLayoutData`, `annotateUsecaseElements`, `draw`), the dagre layout wrapper
// `src/rendering-util/layout-algorithms/dagre/index.js` (`prepareLayoutForDagre`,
// `measureDagreGraph`, `paintDagreLayoutCore`), its cluster handling in
// `src/rendering-util/layout-algorithms/dagre/mermaid-graphlib.js`
// (`adjustClustersAndEdges`, `extractor`, `copy`, `sortNodesByHierarchy`), the common layout
// renderer `src/rendering-util/layout-algorithms/common/index.ts`, and the edges of
// `src/rendering-util/rendering-elements/edges.js` (`insertEdge`, `insertEdgeLabel`,
// `positionEdgeLabel`, `fixCorners`), `src/utils/lineWithOffset.ts`, `src/utils.ts`
// (`calcLabelPosition`, `isLabelCoordinateInPath`) and `intersect/` (`intersectRect`,
// `intersectEllipse`); `setupViewPortForSVG`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Lays a use case diagram out as v12 does: every node drawn and measured, system boundaries
//! without edges to the outside laid out as graphs of their own, dagre on the rest, then the
//! boundaries, nodes and edges placed.

use std::collections::HashMap;

use naiad_core::text::Measurer;
use naiad_core::v12::dagre::{self, Config, EdgeInput, LabelPos, NodeInput, Point, RankDir};
use naiad_core::{Diagnostic, Range};
use naiad_marked::Marked;

use crate::label;
use crate::model::{LabelType, UsecaseData};
use crate::scene::{El, Kind, Text};
use crate::shapes::{self, Fonts, Isect};

/// A laid-out diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct UsecaseLayout {
    /// The drawing's root group (`g.root`).
    pub root: El,
    /// The `viewBox`: x, y, width and height.
    pub view_box: (f64, f64, f64, f64),
    /// The data the drawing was made from (as `prepareUsecaseLayoutData` leaves it).
    pub data: UsecaseData,
}

impl UsecaseLayout {
    /// The `viewBox` as v12 writes it.
    pub fn view_box_text(&self) -> String {
        let n = naiad_core::jsnum::to_string;
        let (x, y, w, h) = self.view_box;
        format!("{} {} {} {}", n(x), n(y), n(w), n(h))
    }

    /// The geometry the fixture generator reads from v12's SVG.
    pub fn geometry(&self) -> serde_json::Value {
        let w = naiad_core::jsnum::to_string(self.view_box.2);
        crate::scene::geometry(
            &self.root,
            &self.view_box_text(),
            self.data.use_max_width.then_some(w.as_str()),
        )
    }
}

fn error(code: &'static str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error(code, message, Range::default())
}

/// `escapePlainLabel`.
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `escapeMarkdownMarkers`.
fn escape_markdown(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '*' | '[' | '\\' | ']' | '_' | '`') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `prepareUsecaseLayoutData`: labels escaped, and use cases' stereotypes folded into their
/// labels (the flags say which).
fn prepare(data: &mut UsecaseData) -> Vec<bool> {
    let mut folded = Vec::with_capacity(data.nodes.len());
    for n in &mut data.nodes {
        if n.label_type == LabelType::Text {
            n.label = escape(&n.label);
        }
        if let Some(s) = &mut n.stereotype
            && !s.is_empty()
        {
            *s = escape(s);
        }
        if !n.is_group
            && n.shape == "usecaseJsonTable"
            && let Some(rows) = &mut n.json_rows
        {
            for r in rows {
                r.key = escape(&r.key);
                r.value = escape(&r.value);
            }
        }
        let fold = !n.is_group
            && matches!(n.shape, "usecaseEllipse" | "rect")
            && n.stereotype.as_deref().is_some_and(|s| !s.is_empty());
        if fold {
            let st = n.stereotype.take().unwrap_or_default();
            let label = if n.label_type == LabelType::Text {
                escape_markdown(&n.label)
            } else {
                n.label.clone()
            };
            n.label = format!("«{}»<br/>{label}", escape_markdown(&st));
            n.label_type = LabelType::Markdown;
        }
        folded.push(fold);
    }
    for e in &mut data.edges {
        if let Some(l) = &mut e.label
            && e.label_type == Some(LabelType::Text)
        {
            *l = escape(l);
        }
    }
    folded
}

/// `usecaseNodeDomId` without its prefix: the id with runs of other characters than word
/// characters and `-` replaced by `_`, and `_` trimmed.
pub fn dom_id(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    let mut run = false;
    for c in id.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            out.push(c);
            run = false;
        } else if !run {
            out.push('_');
            run = true;
        }
    }
    let t = out.trim_matches('_');
    if t.is_empty() {
        "element".to_owned()
    } else {
        t.to_owned()
    }
}

/// Whether `s` is an array index, which JavaScript objects order first.
fn is_index(s: &str) -> bool {
    !s.is_empty()
        && s.bytes().all(|b| b.is_ascii_digit())
        && (s == "0" || !s.starts_with('0'))
        && s.parse::<u64>().is_ok_and(|n| n < u64::from(u32::MAX))
}

/// What a graph node is.
#[derive(Debug, Clone)]
enum What {
    /// A node of the data.
    Data(usize),
    /// A system boundary (a node of the data).
    Boundary(usize),
    /// A helper node of a self-loop.
    Helper,
    /// A boundary laid out as a graph of its own.
    Cluster(usize, Box<Graph>),
}

#[derive(Debug, Clone)]
struct GNode {
    id: String,
    what: What,
    parent: Option<String>,
}

/// An edge of a graph, with what v12 keeps on it.
#[derive(Debug, Clone)]
struct GEdge {
    v: String,
    w: String,
    name: String,
    /// The data edge.
    data: usize,
    /// Its id.
    id: String,
    /// Its label is the data edge's.
    labeled: bool,
    start_marker: &'static str,
    end_marker: &'static str,
    /// The ends v12 paints it between at the top level (`edge.start`, `edge.end`).
    start: String,
    end: String,
}

/// A graphlib compound multigraph, as far as v12's wrapper uses it.
#[derive(Debug, Clone, Default)]
struct Graph {
    /// Nodes in insertion order.
    nodes: Vec<GNode>,
    at: HashMap<String, usize>,
    edges: Vec<GEdge>,
    /// `rankdir`.
    rankdir: RankDir,
    nodesep: f64,
    ranksep: f64,
}

impl Graph {
    /// Adds a node, or replaces what it is.
    fn set_node(&mut self, id: &str, what: What) {
        if let Some(&i) = self.at.get(id) {
            self.nodes[i].what = what;
        } else {
            self.at.insert(id.to_owned(), self.nodes.len());
            self.nodes.push(GNode {
                id: id.to_owned(),
                what,
                parent: None,
            });
        }
    }

    fn node(&self, id: &str) -> Option<&GNode> {
        self.at.get(id).map(|&i| &self.nodes[i])
    }

    fn node_mut(&mut self, id: &str) -> Option<&mut GNode> {
        self.at.get(id).map(|&i| &mut self.nodes[i])
    }

    /// `nodes()`: array indices first, in ascending order, then the rest in insertion order.
    fn ids(&self) -> Vec<String> {
        let mut idx: Vec<&GNode> = self.nodes.iter().filter(|n| is_index(&n.id)).collect();
        idx.sort_by_key(|n| n.id.parse::<u64>().unwrap_or(0));
        idx.into_iter()
            .chain(self.nodes.iter().filter(|n| !is_index(&n.id)))
            .map(|n| n.id.clone())
            .collect()
    }

    fn children(&self, parent: Option<&str>) -> Vec<String> {
        self.ids()
            .into_iter()
            .filter(|id| self.node(id).and_then(|n| n.parent.as_deref()) == parent)
            .collect()
    }

    fn remove_node(&mut self, id: &str) {
        self.edges.retain(|e| e.v != id && e.w != id);
        if let Some(i) = self.at.remove(id) {
            self.nodes.remove(i);
            for (k, n) in self.nodes.iter().enumerate() {
                self.at.insert(n.id.clone(), k);
            }
        }
    }

    /// `setEdge`: replaces an edge with the same ends and name in place.
    fn set_edge(&mut self, e: GEdge) {
        if let Some(old) = self
            .edges
            .iter_mut()
            .find(|o| o.v == e.v && o.w == e.w && o.name == e.name)
        {
            *old = e;
        } else {
            self.edges.push(e);
        }
    }

    /// `sortNodesByHierarchy`.
    fn by_hierarchy(&self) -> Vec<String> {
        fn sorter(g: &Graph, nodes: Vec<String>, depth: usize) -> Vec<String> {
            let mut out = nodes.clone();
            if depth > 2 {
                return out;
            }
            for n in nodes {
                out.extend(sorter(g, g.children(Some(&n)), depth + 1));
            }
            out
        }
        sorter(self, self.children(None), 0)
    }
}

/// `prepareLayoutForDagre` and `adjustClustersAndEdges`: the top graph, with the boundaries
/// that have no edges to the outside turned into graphs of their own.
fn build(data: &UsecaseData) -> Graph {
    let mut g = Graph {
        rankdir: rankdir(&data.direction),
        nodesep: shapes::or(data.node_spacing, 50.0),
        ranksep: shapes::or(data.rank_spacing, 50.0),
        ..Graph::default()
    };
    let index: HashMap<&str, usize> = data
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let what = |i: usize| {
        if data.nodes[i].is_group {
            What::Boundary(i)
        } else {
            What::Data(i)
        }
    };
    let set_parent = |g: &mut Graph, id: &str, parent: Option<&str>| {
        if let Some(p) = parent {
            if g.node(p).is_none() {
                let w = index.get(p).map_or(What::Helper, |&i| what(i));
                g.set_node(p, w);
            }
            if p != id
                && let Some(n) = g.node_mut(id)
            {
                n.parent = Some(p.to_owned());
            }
        }
    };
    for (i, n) in data.nodes.iter().enumerate() {
        g.set_node(&n.id, what(i));
        set_parent(&mut g, &n.id, n.parent_id.as_deref());
    }
    for (j, e) in data.edges.iter().enumerate() {
        let edge = |v: &str, w: &str, name: String, id: String, labeled, start, end| GEdge {
            v: v.to_owned(),
            w: w.to_owned(),
            name,
            data: j,
            id,
            labeled,
            start_marker: start,
            end_marker: end,
            start: e.start.clone(),
            end: e.end.clone(),
        };
        for end in [&e.start, &e.end] {
            if g.node(end).is_none() {
                let w = index.get(end.as_str()).map_or(What::Helper, |&i| what(i));
                g.set_node(end, w);
            }
        }
        if e.start == e.end {
            let x = &e.start;
            let parent = index
                .get(x.as_str())
                .and_then(|&i| data.nodes[i].parent_id.clone());
            let h1 = format!("{x}---{x}---1");
            let h2 = format!("{x}---{x}---2");
            for h in [&h1, &h2] {
                g.set_node(h, What::Helper);
                if let Some(n) = g.node_mut(h) {
                    n.parent = None;
                }
                set_parent(&mut g, h, parent.as_deref());
            }
            g.set_edge(edge(
                x,
                &h1,
                format!("{x}-cyclic-special-0"),
                format!("{x}-cyclic-special-1"),
                false,
                e.arrow_type_start,
                "none",
            ));
            g.set_edge(edge(
                &h1,
                &h2,
                format!("{x}-cyclic-special-1"),
                format!("{x}-cyclic-special-mid"),
                true,
                "none",
                "none",
            ));
            g.set_edge(edge(
                &h2,
                x,
                format!("{x}-cyclic-special-2"),
                format!("{x}-cyclic-special-2"),
                false,
                "none",
                e.arrow_type_end,
            ));
        } else {
            g.set_edge(edge(
                &e.start,
                &e.end,
                e.id.clone(),
                e.id.clone(),
                true,
                e.arrow_type_start,
                e.arrow_type_end,
            ));
        }
    }
    extract(&mut g);
    g
}

fn rankdir(d: &str) -> RankDir {
    match d {
        "BT" => RankDir::BT,
        "LR" => RankDir::LR,
        "RL" => RankDir::RL,
        _ => RankDir::TB,
    }
}

/// `extractor`: each boundary with children and no edge leaving it becomes a node holding a
/// graph of its own (`copy`).
fn extract(g: &mut Graph) {
    for b in g.ids() {
        let Some(GNode {
            what: What::Boundary(bi),
            ..
        }) = g.node(&b).cloned()
        else {
            continue;
        };
        let children = g.children(Some(&b));
        if children.is_empty() {
            continue;
        }
        let inside = |id: &str| children.iter().any(|c| c == id);
        if g.edges.iter().any(|e| inside(&e.v) != inside(&e.w)) {
            continue;
        }
        let mut sub = Graph {
            rankdir: if g.rankdir == RankDir::TB {
                RankDir::LR
            } else {
                RankDir::TB
            },
            nodesep: 50.0,
            ranksep: 50.0,
            ..Graph::default()
        };
        // `copy`: each child, then every edge of the graph (`graph.edges()`) with an end in the
        // boundary, whose `setEdge` adds the ends the new graph does not have yet.
        let what_of = |g: &Graph, id: &str| g.node(id).map_or(What::Helper, |n| n.what.clone());
        for c in &children {
            let what = what_of(g, c);
            sub.set_node(c, what);
            let edges: Vec<GEdge> = g
                .edges
                .iter()
                .filter(|e| inside(&e.v) || inside(&e.w))
                .cloned()
                .collect();
            for e in edges {
                for end in [&e.v, &e.w] {
                    if sub.node(end).is_none() {
                        let what = what_of(g, end);
                        sub.set_node(end, what);
                    }
                }
                sub.set_edge(e);
            }
            g.remove_node(c);
        }
        g.set_node(&b, What::Cluster(bi, Box::new(sub)));
    }
}

/// A node laid out: what dagre needs and what painting needs.
struct Placed {
    el: Option<El>,
    isect: Isect,
    w: f64,
    h: f64,
    diff: f64,
    cluster_node: bool,
}

/// The intersection of the line from a rectangle's centre `(x, y)` to `point` with its border
/// (`intersectRect`).
fn intersect_rect(x: f64, y: f64, w: f64, h: f64, point: Point) -> Point {
    let dx = point.x - x;
    let dy = point.y - y;
    let mut w = w / 2.0;
    let mut h = h / 2.0;
    let (sx, sy);
    if dy.abs() * w > dx.abs() * h {
        if dy < 0.0 {
            h = -h;
        }
        sx = if dy == 0.0 { 0.0 } else { h * dx / dy };
        sy = h;
    } else {
        if dx < 0.0 {
            w = -w;
        }
        sx = w;
        sy = if dx == 0.0 { 0.0 } else { w * dy / dx };
    }
    Point {
        x: x + sx,
        y: y + sy,
    }
}

/// `intersectEllipse`.
fn intersect_ellipse(cx: f64, cy: f64, rx: f64, ry: f64, point: Point) -> Point {
    let px = cx - point.x;
    let py = cy - point.y;
    let det = (rx * rx * py * py + ry * ry * px * px).sqrt();
    let mut dx = (rx * ry * px / det).abs();
    if point.x < cx {
        dx = -dx;
    }
    let mut dy = (rx * ry * py / det).abs();
    if point.y < cy {
        dy = -dy;
    }
    Point {
        x: cx + dx,
        y: cy + dy,
    }
}

/// `fixCorners`: right-angle corners get cut.
fn fix_corners(points: &[Point]) -> Vec<Point> {
    let mut corners = Vec::new();
    for i in 1..points.len().saturating_sub(1) {
        let (prev, curr, next) = (points[i - 1], points[i], points[i + 1]);
        if (prev.x == curr.x
            && curr.y == next.y
            && (curr.x - next.x).abs() > 5.0
            && (curr.y - prev.y).abs() > 5.0)
            || (prev.y == curr.y
                && curr.x == next.x
                && (curr.x - prev.x).abs() > 5.0
                && (curr.y - next.y).abs() > 5.0)
        {
            corners.push(i);
        }
    }
    let adjacent = |a: Point, b: Point, d: f64| {
        let (xd, yd) = (b.x - a.x, b.y - a.y);
        let len = (xd * xd + yd * yd).sqrt();
        let ratio = d / len;
        Point {
            x: b.x - ratio * xd,
            y: b.y - ratio * yd,
        }
    };
    let mut out = Vec::with_capacity(points.len() + corners.len() * 2);
    for i in 0..points.len() {
        if !corners.contains(&i) {
            out.push(points[i]);
            continue;
        }
        let (prev, next, corner) = (points[i - 1], points[i + 1], points[i]);
        let new_prev = adjacent(prev, corner, 5.0);
        let new_next = adjacent(next, corner, 5.0);
        let x_diff = new_next.x - new_prev.x;
        let y_diff = new_next.y - new_prev.y;
        out.push(new_prev);
        let a = 2.0_f64.sqrt() * 2.0;
        let mut new_corner = corner;
        if (next.x - prev.x).abs() > 10.0 && (next.y - prev.y).abs() >= 10.0 {
            let r = 5.0;
            new_corner = if corner.x == new_prev.x {
                Point {
                    x: if x_diff < 0.0 {
                        new_prev.x - r + a
                    } else {
                        new_prev.x + r - a
                    },
                    y: if y_diff < 0.0 {
                        new_prev.y - a
                    } else {
                        new_prev.y + a
                    },
                }
            } else {
                Point {
                    x: if x_diff < 0.0 {
                        new_prev.x - a
                    } else {
                        new_prev.x + a
                    },
                    y: if y_diff < 0.0 {
                        new_prev.y - r + a
                    } else {
                        new_prev.y + r - a
                    },
                }
            };
        }
        out.push(new_corner);
        out.push(new_next);
    }
    out
}

/// `markerOffsets` (`lineWithOffset.ts`).
fn marker_offset(kind: &str) -> Option<f64> {
    match kind {
        "aggregation" | "extension" | "composition" => Some(17.25),
        "dependency" => Some(6.0),
        "lollipop" => Some(13.5),
        "arrow_point" => Some(4.0),
        "arrow_barb" => Some(0.0),
        "arrow_barb_neo" => Some(5.5),
        _ => None,
    }
}

/// `getLineFunctionsWithOffset`: the coordinates d3's line reads from each point.
fn offset_points(data: &[Point], start: &str, end: &str) -> Vec<(f64, f64)> {
    let n = data.len();
    if n == 0 {
        return Vec::new();
    }
    let start_h = marker_offset(start);
    let end_h = marker_offset(end);
    let delta = |a: Option<&Point>, b: Option<&Point>| match (a, b) {
        (Some(a), Some(b)) => {
            let dx = b.x - a.x;
            let dy = b.y - a.y;
            ((dy / dx).atan(), dx, dy)
        }
        _ => (0.0, 0.0, 0.0),
    };
    let lt = |a: f64, b: Option<f64>| b.is_some_and(|b| a < b);
    let first = data[0];
    let last = data[n - 1];
    let right = first.x.partial_cmp(&last.x) != Some(std::cmp::Ordering::Less);
    let up = first.y.partial_cmp(&last.y) != Some(std::cmp::Ordering::Less);
    data.iter()
        .enumerate()
        .map(|(i, d)| {
            let (mut ox, mut oy) = (0.0, 0.0);
            if i == 0 && start_h.is_some() {
                let (angle, dx, dy) = delta(data.first(), data.get(1));
                let h = start_h.unwrap_or(0.0);
                ox = h * angle.cos() * if dx >= 0.0 { 1.0 } else { -1.0 };
                oy = h * angle.sin().abs() * if dy >= 0.0 { 1.0 } else { -1.0 };
            } else if i == n - 1 && end_h.is_some() {
                let (angle, dx, dy) =
                    delta(data.get(n - 1), n.checked_sub(2).and_then(|j| data.get(j)));
                let h = end_h.unwrap_or(0.0);
                ox = h * angle.cos() * if dx >= 0.0 { 1.0 } else { -1.0 };
                oy = h * angle.sin().abs() * if dy >= 0.0 { 1.0 } else { -1.0 };
            }
            let to_end = (d.x - last.x).abs();
            let y_end = (d.y - last.y).abs();
            let to_start = (d.x - first.x).abs();
            let y_start = (d.y - first.y).abs();
            if lt(to_end, end_h) && to_end > 0.0 && lt(y_end, end_h) {
                let adj = end_h.unwrap_or(0.0) + 1.0 - to_end;
                ox -= if right { -adj } else { adj };
            }
            if lt(to_start, start_h) && to_start > 0.0 && lt(y_start, start_h) {
                let adj = start_h.unwrap_or(0.0) + 1.0 - to_start;
                ox += if right { -adj } else { adj };
            }
            let to_end = (d.y - last.y).abs();
            let x_end = (d.x - last.x).abs();
            let to_start = (d.y - first.y).abs();
            let x_start = (d.x - first.x).abs();
            if lt(to_end, end_h) && to_end > 0.0 && lt(x_end, end_h) {
                let adj = end_h.unwrap_or(0.0) + 1.0 - to_end;
                oy -= if up { -adj } else { adj };
            }
            if lt(to_start, start_h) && to_start > 0.0 && lt(x_start, start_h) {
                let adj = start_h.unwrap_or(0.0) + 1.0 - to_start;
                oy += if up { -adj } else { adj };
            }
            (d.x + ox, d.y + oy)
        })
        .collect()
}

/// `calcLabelPosition`: the point halfway along `points`.
fn calc_label_position(points: &[Point]) -> Option<Point> {
    if points.len() == 1 {
        return Some(points[0]);
    }
    let dist = |a: Point, b: Point| ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
    let total: f64 = points.windows(2).map(|w| dist(w[1], w[0])).sum();
    let mut remaining = total / 2.0;
    let mut prev: Option<Point> = None;
    for &p in points {
        if let Some(q) = prev {
            let d = dist(p, q);
            if d == 0.0 {
                return Some(q);
            }
            if d < remaining {
                remaining -= d;
            } else {
                let ratio = remaining / d;
                if ratio <= 0.0 {
                    return Some(q);
                }
                if ratio >= 1.0 {
                    return Some(p);
                }
                if ratio > 0.0 && ratio < 1.0 {
                    let r = |v: f64| naiad_core::jsnum::round(v * 1e5) / 1e5;
                    return Some(Point {
                        x: r((1.0 - ratio) * q.x + ratio * p.x),
                        y: r((1.0 - ratio) * q.y + ratio * p.y),
                    });
                }
            }
        }
        prev = Some(p);
    }
    None
}

/// `isLabelCoordinateInPath`: whether the path's text, numbers rounded, contains the point's
/// rounded x or y.
fn label_coordinate_in_path(point: Point, d: &str) -> bool {
    use naiad_core::jsnum;
    let rounded_x = jsnum::to_string(jsnum::round(point.x));
    let rounded_y = jsnum::to_string(jsnum::round(point.y));
    let b = d.as_bytes();
    let mut s = String::with_capacity(d.len());
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let mut j = i;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j + 1 < b.len() && b[j] == b'.' && b[j + 1].is_ascii_digit() {
                let mut k = j + 1;
                while k < b.len() && b[k].is_ascii_digit() {
                    k += 1;
                }
                let v = jsnum::parse_float(&d[i..k]);
                s.push_str(&jsnum::to_string(jsnum::round(v)));
                i = k;
            } else {
                s.push_str(&d[i..j]);
                i = j;
            }
            continue;
        }
        s.push(b[i] as char);
        i += 1;
    }
    s.contains(&rounded_x) || s.contains(&rounded_y)
}

/// `arrowTypesMap` for the markers use case diagrams define: the marker's type.
fn marker_type(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "arrow_cross" => "cross",
        "arrow_point" => "point",
        "arrow_barb" | "arrow_barb_neo" => "barb",
        "arrow_circle" => "circle",
        "arrow_open_head" => "openArrow",
        "arrow_hollow_circle" => "hollowCircle",
        "arrow_hierarchy" => "hierarchy",
        "aggregation" => "aggregation",
        "extension" => "extension",
        "composition" => "composition",
        "dependency" => "dependency",
        "lollipop" => "lollipop",
        _ => return None,
    })
}

/// What lays a graph out.
struct Ctx<'a, 'm> {
    data: &'a UsecaseData,
    folded: &'a [bool],
    fonts: Fonts<'m>,
    id: &'a str,
    /// Work left: nodes and edges drawn.
    budget: usize,
}

fn points_json(points: &[Point]) -> String {
    let n = |v: f64| {
        if v.is_finite() {
            naiad_core::jsnum::to_string(v)
        } else {
            "null".to_owned()
        }
    };
    let items: Vec<String> = points
        .iter()
        .map(|p| format!("{{\"x\":{},\"y\":{}}}", n(p.x), n(p.y)))
        .collect();
    format!("[{}]", items.join(","))
}

impl Ctx<'_, '_> {
    /// Stamps the node attributes v12 and `annotateUsecaseElements` write.
    fn annotate(&self, el: &mut El, i: usize) {
        let n = &self.data.nodes[i];
        el.set("id", dom_id(&n.id));
        let kind = if n.is_group {
            "boundary"
        } else if shapes::is_actor(n.shape) {
            "actor"
        } else if n.shape == "note" {
            "note"
        } else if n.shape == "usecaseJsonTable" {
            "json"
        } else {
            "usecase"
        };
        el.set("data-usecase-id", n.id.clone());
        el.set("data-usecase-kind", kind);
        el.set("data-look", "neo");
        let stamped = n.is_group || !matches!(n.shape, "note" | "usecaseJsonTable");
        if stamped && let Some(c) = n.color_index {
            el.set("data-color-id", format!("color-{}", c % 12));
        }
    }

    /// Wraps the text before a folded stereotype's line break in a `span.usecase-stereotype`.
    fn fold_stereotype(el: &mut El) {
        fn first_text(el: &mut El) -> Option<&mut Text> {
            if let Kind::Text(t) = &mut el.kind {
                return Some(t);
            }
            el.children.iter_mut().find_map(first_text)
        }
        let Some(t) = first_text(el) else { return };
        let (head, body) = match t.html.strip_prefix("<p>") {
            Some(rest) => ("<p>", rest),
            None => ("", t.html.as_str()),
        };
        let end = body.find('<').unwrap_or(body.len());
        if end == 0 {
            return;
        }
        t.html = format!(
            "{head}<span class=\"usecase-stereotype\">{}</span>{}",
            &body[..end],
            &body[end..]
        );
    }

    /// An edge's label (`insertEdgeLabel`): the `g.edgeLabel` and its size.
    fn edge_label(&mut self, e: &GEdge) -> (El, f64, f64) {
        let d = &self.data.edges[e.data];
        let text = if e.labeled {
            d.label.clone().unwrap_or_default()
        } else {
            String::new()
        };
        let markdown = d.label_type == Some(LabelType::Markdown);
        let html = label::create_text(&text, markdown, self.fonts.marked);
        let l = label::layout(
            &html,
            10.0,
            200.0,
            0.0,
            self.fonts.family,
            self.fonts.measurer,
        );
        let (w, h) = (l.width, l.height);
        let mut inner = El::g("label").attr("data-id", e.id.clone());
        inner.at = Some((-w / 2.0, -h / 2.0));
        inner
            .children
            .push(El::new(Kind::Text(Box::new(Text { html, label: l })), ""));
        let mut g = El::g("edgeLabel");
        g.children.push(inner);
        (g, w, h)
    }

    /// `renderDagreSubgraph` (and the top level's measure, layout and paint): the graph's
    /// `g.root` and its boundary's `diff`.
    fn run(
        &mut self,
        g: &mut Graph,
        cluster: Option<usize>,
        top: bool,
    ) -> Result<(El, f64), Diagnostic> {
        let ids = g.ids();
        if let Some(b) = cluster {
            let bid = self.data.nodes[b].id.clone();
            g.set_node(&bid, What::Boundary(b));
            for id in &ids {
                if let Some(n) = g.node_mut(id)
                    && n.parent.is_none()
                    && *id != bid
                {
                    n.parent = Some(bid.clone());
                }
            }
        }
        // Measure.
        let mut placed: HashMap<String, Placed> = HashMap::new();
        let mut node_order: Vec<String> = Vec::new();
        for v in &ids {
            if self.budget == 0 {
                return Err(error("NODE_LIMIT", "the diagram is too large to draw"));
            }
            self.budget -= 1;
            let Some(n) = g.node(v).cloned() else {
                continue;
            };
            match n.what {
                What::Cluster(b, mut sub) => {
                    sub.nodesep = g.nodesep;
                    sub.ranksep = g.ranksep + 25.0;
                    let (el, diff) = self.run(&mut sub, Some(b), false)?;
                    let (_, _, w, h) = el.bbox_size();
                    placed.insert(
                        v.clone(),
                        Placed {
                            el: Some(el),
                            isect: Isect::Rect,
                            w,
                            h,
                            diff,
                            cluster_node: true,
                        },
                    );
                    node_order.push(v.clone());
                }
                What::Boundary(i) => {
                    if g.children(Some(v)).is_empty() {
                        return Err(error(
                            "USECASE_LAYOUT",
                            format!(
                                "system boundary '{}' is empty (Mermaid 12: No such shape: usecaseSystemBoundary)",
                                self.data.nodes[i].id
                            ),
                        ));
                    }
                }
                What::Helper => {
                    let d = shapes::label_rect();
                    let (_, _, w, h) = d.el.bbox_size();
                    let mut el = d.el;
                    el.set("id", v.clone());
                    placed.insert(
                        v.clone(),
                        Placed {
                            el: Some(el),
                            isect: d.isect,
                            w,
                            h,
                            diff: 0.0,
                            cluster_node: false,
                        },
                    );
                    node_order.push(v.clone());
                }
                What::Data(i) => {
                    let node = &self.data.nodes[i];
                    let Some(d) = shapes::draw(node, &mut self.fonts) else {
                        return Err(error(
                            "USECASE_LAYOUT",
                            format!("no shape for '{}'", node.id),
                        ));
                    };
                    let mut el = d.el;
                    self.annotate(&mut el, i);
                    if self.folded.get(i) == Some(&true) {
                        Self::fold_stereotype(&mut el);
                    }
                    let (_, _, w, h) = el.bbox_size();
                    placed.insert(
                        v.clone(),
                        Placed {
                            el: Some(el),
                            isect: d.isect,
                            w,
                            h,
                            diff: 0.0,
                            cluster_node: false,
                        },
                    );
                    node_order.push(v.clone());
                }
            }
        }
        let mut labels: Vec<(El, f64, f64)> = Vec::with_capacity(g.edges.len());
        for e in g.edges.clone() {
            if self.budget == 0 {
                return Err(error("EDGE_LIMIT", "the diagram is too large to draw"));
            }
            self.budget -= 1;
            labels.push(self.edge_label(&e));
        }
        // Layout.
        let inputs: Vec<NodeInput> = g
            .nodes
            .iter()
            .map(|n| {
                let (w, h) = placed.get(&n.id).map_or((0.0, 0.0), |p| (p.w, p.h));
                NodeInput {
                    id: n.id.clone(),
                    width: w,
                    height: h,
                    parent: n.parent.clone(),
                }
            })
            .collect();
        let edge_inputs: Vec<EdgeInput> = g
            .edges
            .iter()
            .zip(&labels)
            .map(|(e, l)| {
                let mut input = EdgeInput::new(e.v.clone(), e.w.clone(), Some(e.name.clone()));
                input.width = l.1;
                input.height = l.2;
                input.minlen = u32::try_from(self.data.edges[e.data].minlen).unwrap_or(u32::MAX);
                input.labelpos = LabelPos::C;
                input
            })
            .collect();
        let config = Config {
            rankdir: g.rankdir,
            nodesep: g.nodesep,
            ranksep: g.ranksep,
            edgesep: 20.0,
            marginx: 8.0,
            marginy: 8.0,
        };
        let out = dagre::layout(&config, &inputs, &edge_inputs).map_err(|e| {
            error(
                "USECASE_LAYOUT",
                format!("dagre cannot lay the diagram out ({e:?})"),
            )
        })?;
        let mut pos: HashMap<&str, (f64, f64, f64, f64)> = HashMap::new();
        for (i, n) in g.nodes.iter().enumerate() {
            let p = out.nodes.get(i).copied().unwrap_or(Point {
                x: f64::NAN,
                y: f64::NAN,
            });
            let (w, h) = out.sizes.get(i).copied().unwrap_or((0.0, 0.0));
            pos.insert(n.id.as_str(), (p.x, p.y, w, h));
        }
        // Paint.
        let mut clusters = El::g("clusters");
        let mut diff = 0.0;
        for v in g.by_hierarchy() {
            let Some(n) = g.node(&v) else { continue };
            if let What::Boundary(i) = n.what
                && !g.children(Some(&v)).is_empty()
            {
                let node = &self.data.nodes[i];
                let at = pos.get(v.as_str()).copied().unwrap_or_default();
                let (mut el, d) = shapes::boundary(node, at, &mut self.fonts);
                el.set("id", dom_id(&node.id));
                el.set("data-usecase-id", node.id.clone());
                el.set("data-usecase-kind", "boundary");
                if let Some(c) = node.color_index {
                    el.set("data-color-id", format!("color-{}", c % 12));
                }
                clusters.children.push(el);
                if let Some(p) = placed.get_mut(&v) {
                    p.diff = d;
                }
                diff = d;
            }
        }
        let mut nodes = El::g("nodes");
        for v in &node_order {
            let Some(p) = placed.get_mut(v) else { continue };
            let (x, y, _, _) = pos.get(v.as_str()).copied().unwrap_or_default();
            let Some(mut el) = p.el.take() else { continue };
            el.at = Some(if p.cluster_node {
                (x + p.diff - p.w / 2.0, y - p.h / 2.0 - 8.0)
            } else {
                (x, y)
            });
            nodes.children.push(el);
        }
        let mut edge_paths = El::g("edgePaths");
        let mut edge_labels = El::g("edgeLabels");
        for (k, (e, (mut lab, _, _))) in g.edges.iter().zip(labels).enumerate() {
            let d = &self.data.edges[e.data];
            let original: Vec<Point> = out
                .edges
                .get(k)
                .map(|o| o.points.clone())
                .unwrap_or_default();
            let (sid, eid) = if top {
                (e.start.as_str(), e.end.as_str())
            } else {
                (e.v.as_str(), e.w.as_str())
            };
            let ends = |id: &str| -> Option<(f64, f64, f64, f64, Isect)> {
                let (x, y, _, _) = *pos.get(id)?;
                let p = placed.get(id)?;
                Some((x, y, p.w, p.h, p.isect))
            };
            let meet = |end: Option<(f64, f64, f64, f64, Isect)>, point: Point| match end {
                Some((x, y, w, h, Isect::Rect)) => intersect_rect(x, y, w, h, point),
                Some((x, y, _, _, Isect::Ellipse(rx, ry))) => {
                    intersect_ellipse(x, y, rx, ry, point)
                }
                None => point,
            };
            if original.len() < 3 {
                return Err(error(
                    "USECASE_LAYOUT",
                    format!("edge '{}' has no route (Mermaid 12 fails on it)", e.id),
                ));
            }
            let inner = &original[1..original.len() - 1];
            let mut points = Vec::with_capacity(inner.len() + 2);
            points.push(meet(ends(sid), inner[0]));
            points.extend_from_slice(inner);
            points.push(meet(ends(eid), inner[inner.len() - 1]));
            let line: Vec<Point> = points.iter().copied().filter(|p| !p.y.is_nan()).collect();
            let line = fix_corners(&line);
            let offset = offset_points(&line, e.start_marker, e.end_marker);
            let path = naiad_core::v12::d3::line_basis(&offset).unwrap_or_default();
            // Classes, styles and markers.
            let thickness = "edge-thickness-normal";
            let pattern = match d.pattern {
                "dotted" => "edge-pattern-dotted",
                "dashed" => "edge-pattern-dashed",
                _ => "edge-pattern-solid",
            };
            let mut animation = String::new();
            if d.animate {
                animation = "edge-animation-fast".into();
            }
            if let Some(a) = &d.animation {
                animation = format!("edge-animation-{a}");
            }
            let class = format!(
                " {thickness} {pattern}{}{}",
                if d.classes.is_empty() {
                    String::new()
                } else {
                    format!(" {}", d.classes)
                },
                if animation.is_empty() {
                    String::new()
                } else {
                    format!(" {animation}")
                }
            );
            let from_classes = d.css_compiled_styles.join(";");
            let styles: String = d.style.iter().map(|s| format!("{s};")).collect();
            let tail: String = d.style.iter().map(|s| format!(";{s}")).collect();
            let path_style = if from_classes.is_empty() {
                format!("{styles};{tail}")
            } else {
                format!("{from_classes};{styles};;{tail}")
            };
            let stroke = path_style.find("stroke:").map(|i| {
                let rest = &path_style[i + 7..];
                rest[..rest.find(';').unwrap_or(rest.len())].to_owned()
            });
            let stroke = stroke.filter(|s| !s.is_empty());
            let animated = d.animate || d.animation.is_some() || from_classes.contains("animation");
            let mut el = El::new(Kind::Path(path.clone()), class)
                .attr("id", format!("{}-{}", self.id, e.id))
                .attr("style", path_style)
                .attr("data-edge", "true")
                .attr("data-et", "edge")
                .attr("data-id", e.id.clone())
                .attr("data-points", points_json(&points))
                .attr("data-look", "neo");
            for (position, kind) in [("start", e.start_marker), ("end", e.end_marker)] {
                if kind.is_empty() || kind == "none" {
                    continue;
                }
                let Some(ty) = marker_type(kind) else {
                    continue;
                };
                let margin = !animated
                    && matches!(
                        ty,
                        "cross"
                            | "point"
                            | "circle"
                            | "lollipop"
                            | "aggregation"
                            | "extension"
                            | "composition"
                            | "dependency"
                            | "barb"
                    );
                let suffix = if position == "start" { "Start" } else { "End" };
                let mut marker = format!(
                    "{}_usecase-{ty}{suffix}{}",
                    self.id,
                    if margin { "-margin" } else { "" }
                );
                if let Some(s) = stroke.as_deref()
                    && !s.trim().is_empty()
                {
                    let color: String = s
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                        .collect();
                    marker = format!("{marker}_{color}");
                }
                el.set(
                    if position == "start" {
                        "marker-start"
                    } else {
                        "marker-end"
                    },
                    format!("url(#{marker})"),
                );
            }
            edge_paths.children.push(el);
            // The label.
            let label_text = if e.labeled {
                d.label.clone().unwrap_or_default()
            } else {
                String::new()
            };
            if !label_text.is_empty() {
                let lp = out.edges.get(k).and_then(|o| o.label).unwrap_or(Point {
                    x: f64::NAN,
                    y: f64::NAN,
                });
                let mid = points[points.len() / 2];
                let (mut x, mut y) = (lp.x, lp.y);
                if !label_coordinate_in_path(mid, &path) {
                    let nan = Point {
                        x: f64::NAN,
                        y: f64::NAN,
                    };
                    let updated = calc_label_position(&points).unwrap_or(nan);
                    let orig = calc_label_position(&original).unwrap_or(nan);
                    x = lp.x + (updated.x - orig.x);
                    y = lp.y + (updated.y - orig.y);
                }
                lab.at = Some((x, y));
            }
            edge_labels.children.push(lab);
        }
        let mut root = El::g("root");
        root.children = vec![clusters, edge_paths, edge_labels, nodes];
        Ok((root, diff))
    }
}

/// The most nodes and edges (helpers included) naiad draws.
pub const DRAW_LIMIT: usize = 20_000;

/// Lays out a diagram's data (`getData`).
///
/// # Errors
///
/// A diagnostic where Mermaid 12 fails to draw the diagram (an empty system boundary, a
/// layout dagre cannot finish) or naiad's limits stop it.
pub fn layout_usecase(
    mut data: UsecaseData,
    measurer: &dyn Measurer,
    family: &str,
    id: &str,
) -> Result<UsecaseLayout, Diagnostic> {
    if data.nodes.iter().any(|n| n.id.is_empty()) {
        // graphlib and dagre cannot take a node named "" (v12 throws).
        return Err(error(
            "USECASE_LAYOUT",
            "an element with an empty name cannot be drawn (Mermaid 12 fails on it)",
        ));
    }
    let folded = prepare(&mut data);
    let mut g = build(&data);
    let mut marked = Marked::default();
    let (root, _) = {
        let mut ctx = Ctx {
            data: &data,
            folded: &folded,
            fonts: Fonts {
                family,
                measurer,
                actor: data.actor_font_size,
                usecase: data.usecase_font_size,
                marked: &mut marked,
            },
            id,
            budget: DRAW_LIMIT,
        };
        ctx.run(&mut g, None, true)?
    };
    let pad = data.diagram_padding;
    let (x, y, w, h) = root.bbox_size();
    let view_box = (x - pad, y - pad, w + pad * 2.0, h + pad * 2.0);
    Ok(UsecaseLayout {
        root,
        view_box,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_dom_ids() {
        assert_eq!(dom_id("`**Bold** actor`"), "Bold_actor");
        assert_eq!(dom_id("é"), "element");
        assert_eq!(dom_id("a-b_c"), "a-b_c");
    }

    #[test]
    fn orders_indices_first() {
        assert!(is_index("0") && is_index("12") && !is_index("01") && !is_index("4294967295"));
    }
}
