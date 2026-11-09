// Ported from cytoscape 3.34.4, `src/collection/dimensions/bounds.mjs`,
// `src/collection/dimensions/width-height.mjs`,
// `src/extensions/renderer/base/coord-ele-math/{edge-control-points,edge-endpoints,labels}.mjs`
// and `src/math.mjs`.
// cytoscape: Copyright (c) 2016-2025, The Cytoscape Consortium. MIT License (see
// THIRD_PARTY_NOTICES).

//! The part of cytoscape that Mermaid 12's architecture layout reads: node, compound and edge
//! bounds, label sizes and the points of the edges, for the styles Mermaid gives them.

use crate::model::Dir;

/// A bounding box (`makeBoundingBox`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// Left.
    pub x1: f64,
    /// Top.
    pub y1: f64,
    /// Right.
    pub x2: f64,
    /// Bottom.
    pub y2: f64,
}

impl Bounds {
    pub(crate) const EMPTY: Bounds = Bounds {
        x1: f64::INFINITY,
        y1: f64::INFINITY,
        x2: f64::NEG_INFINITY,
        y2: f64::NEG_INFINITY,
    };

    /// Its width.
    pub fn w(&self) -> f64 {
        self.x2 - self.x1
    }

    /// Its height.
    pub fn h(&self) -> f64 {
        self.y2 - self.y1
    }

    /// `updateBounds`: grows to take in a box, skipping zero-area boxes and (by the way
    /// JavaScript compares) `NaN` coordinates.
    pub(crate) fn add(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) {
        if x2 - x1 == 0.0 || y2 - y1 == 0.0 {
            return;
        }
        if x1 < self.x1 {
            self.x1 = x1;
        }
        if x2 > self.x2 {
            self.x2 = x2;
        }
        if y1 < self.y1 {
            self.y1 = y1;
        }
        if y2 > self.y2 {
            self.y2 = y2;
        }
    }

    /// `updateBoundsFromBox`.
    pub(crate) fn add_box(&mut self, b: &Bounds) {
        self.add(b.x1, b.y1, b.x2, b.y2);
    }

    /// `expandBoundingBox`.
    fn expand(&mut self, by: f64) {
        self.x1 -= by;
        self.y1 -= by;
        self.x2 += by;
        self.y2 += by;
    }

    /// The `noninf` step that ends `boundingBox`.
    fn noninf(mut self) -> Bounds {
        let f = |v: f64| if v.is_infinite() { 0.0 } else { v };
        self.x1 = f(self.x1);
        self.y1 = f(self.y1);
        self.x2 = f(self.x2);
        self.y2 = f(self.y2);
        self
    }
}

/// What a node is, for its style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Group,
    Service,
    Junction,
}

/// A node: `.node-group`, `.node-service` or `.node-junction`.
#[derive(Debug, Clone)]
pub(crate) struct Node {
    pub id: String,
    pub parent: Option<usize>,
    /// The `parent` data field (a group id), which the layout compares.
    pub parent_id: Option<String>,
    pub pos: (f64, f64),
    /// The `width` and `height` style.
    pub width: f64,
    pub height: f64,
    /// The `padding` style.
    pub padding: f64,
    /// The label's lines (services with a title).
    pub label: Option<String>,
    /// `autoWidth` and `autoHeight` of a compound node.
    pub auto: (f64, f64),
}

/// How an edge is drawn after the first layout: its segment weight and distance.
#[derive(Debug, Clone)]
pub(crate) struct Edge {
    pub source: usize,
    pub target: usize,
    pub source_dir: Dir,
    pub target_dir: Dir,
    /// `curve-style: segments` (the `.segments` class).
    pub segments: bool,
    pub segment_weight: f64,
    pub segment_distance: f64,
    pub label: Option<String>,
}

/// The points of an edge (its `rscratch`).
#[derive(Debug, Clone, Copy, Default)]
pub struct EdgePoints {
    /// `sourceEndpoint()`.
    pub start: (f64, f64),
    /// `targetEndpoint()`.
    pub end: (f64, f64),
    /// `midpoint()`.
    pub mid: (f64, f64),
    /// The segment's corner (`segments` edges only).
    segment: Option<(f64, f64)>,
    /// A self loop's control points.
    loop_controls: Option<[(f64, f64); 2]>,
}

/// A label's width and height (`calculateLabelDimensions`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct LabelSize {
    pub width: f64,
    pub height: f64,
}

/// The graph, in the order Mermaid adds it: groups, services, junctions, then edges.
pub(crate) struct Cy<'a> {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    children: Vec<Vec<usize>>,
    /// Compounds, children before parents.
    post_order: Vec<usize>,
    /// Measures a label line at a font size.
    measure: &'a dyn Fn(&str, f64) -> f64,
    font_size: f64,
}

/// The `width` of every edge (cytoscape's default stylesheet), halved.
const EDGE_HALF_WIDTH: f64 = 1.5;
/// The default `width` and `height` of a node.
const DEFAULT_SIZE: f64 = 30.0;
/// The default `font-size`.
const DEFAULT_FONT_SIZE: f64 = 16.0;
/// Where cytoscape samples a bezier for its bounds (`bezierProjPcts`).
const BEZIER_PROJ_PCTS: [f64; 7] = [0.05, 0.225, 0.4, 0.5, 0.6, 0.775, 0.95];
/// `marginOfError` around labels.
const LABEL_MARGIN: f64 = 2.0;

/// A manual endpoint (`source-endpoint` / `target-endpoint`) as Mermaid writes it for a side:
/// each coordinate, and whether it is a percentage of the node's outer size.
fn endpoint(dir: Dir) -> [(f64, bool); 2] {
    match dir {
        Dir::L => [(0.0, false), (0.5, true)],
        Dir::R => [(1.0, true), (0.5, true)],
        Dir::T => [(0.5, true), (0.0, false)],
        Dir::B => [(0.5, true), (1.0, true)],
    }
}

/// `math.shortenIntersection` by zero.
fn shorten(intersection: (f64, f64), offset: (f64, f64)) -> (f64, f64) {
    let disp = (intersection.0 - offset.0, intersection.1 - offset.1);
    let length = (disp.0 * disp.0 + disp.1 * disp.1).sqrt();
    let mut ratio = (length - 0.0) / length;
    if ratio < 0.0 {
        ratio = 0.00001;
    }
    (offset.0 + ratio * disp.0, offset.1 + ratio * disp.1)
}

/// `math.qbezierAt`.
fn qbezier_at(p0: f64, p1: f64, p2: f64, t: f64) -> f64 {
    (1.0 - t) * (1.0 - t) * p0 + 2.0 * (1.0 - t) * t * p1 + t * t * p2
}

impl<'a> Cy<'a> {
    pub fn new(
        nodes: Vec<Node>,
        edges: Vec<Edge>,
        measure: &'a dyn Fn(&str, f64) -> f64,
        font_size: f64,
    ) -> Self {
        let mut children = vec![Vec::new(); nodes.len()];
        let mut roots = Vec::new();
        for (i, n) in nodes.iter().enumerate() {
            match n.parent {
                Some(p) => children[p].push(i),
                None => roots.push(i),
            }
        }
        let mut post_order = Vec::new();
        let mut stack: Vec<(usize, bool)> = roots.iter().rev().map(|&r| (r, false)).collect();
        while let Some((i, done)) = stack.pop() {
            if children[i].is_empty() {
                continue;
            }
            if done {
                post_order.push(i);
            } else {
                stack.push((i, true));
                stack.extend(children[i].iter().rev().map(|&c| (c, false)));
            }
        }
        let mut cy = Cy {
            nodes,
            edges,
            children,
            post_order,
            measure,
            font_size,
        };
        cy.update_compounds();
        cy
    }

    /// `isParent`.
    pub fn is_parent(&self, i: usize) -> bool {
        !self.children[i].is_empty()
    }

    /// `node.label` dimensions: the widest line (rounded up) by the lines' heights.
    fn label_size(&self, text: &str, size: f64) -> LabelSize {
        let mut width = 0.0f64;
        let mut height = 0.0;
        for line in text.split('\n') {
            let w = (self.measure)(line, size).ceil();
            width = width.max(w);
            height += size;
        }
        LabelSize { width, height }
    }

    /// `outerWidth()` and `outerHeight()`.
    pub fn outer(&self, i: usize) -> (f64, f64) {
        let n = &self.nodes[i];
        if self.is_parent(i) {
            // `_p.autoWidth || 0`, plus the default `:parent` border of 1.
            let z = |v: f64| if v.is_nan() { 0.0 } else { v };
            let border = 1.0;
            (
                z(n.auto.0) + border + 2.0 * n.padding,
                z(n.auto.1) + border + 2.0 * n.padding,
            )
        } else {
            (n.width + 2.0 * n.padding, n.height + 2.0 * n.padding)
        }
    }

    /// The body, `bodyBounds` (body expanded by 1) and `labelBounds.all` of a node.
    fn node_parts(&self, i: usize) -> (Bounds, Bounds, Bounds) {
        let n = &self.nodes[i];
        let (w, h) = self.outer(i);
        let (x, y) = n.pos;
        let mut bounds = Bounds::EMPTY;
        bounds.add(x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0);
        let mut body = bounds;
        body.expand(1.0);
        let mut labels = Bounds::EMPTY;
        if let Some(text) = n.label.as_deref().filter(|t| !t.is_empty()) {
            // `text-halign: center`, `text-valign: bottom`, below the node's height.
            let size = self.label_size(text, self.font_size);
            let lx = x;
            let ly = y + self.node_height(i) / 2.0 + self.node_padding(i);
            let (lx1, lx2) = (
                lx - size.width / 2.0 - LABEL_MARGIN,
                lx + size.width / 2.0 + LABEL_MARGIN,
            );
            let (ly1, ly2) = (ly - LABEL_MARGIN, ly + size.height + LABEL_MARGIN);
            bounds.add(lx1, ly1, lx2, ly2);
            labels.add(lx1, ly1, lx2, ly2);
        }
        (bounds, body, labels)
    }

    /// `height()`.
    fn node_height(&self, i: usize) -> f64 {
        if self.is_parent(i) {
            let h = self.nodes[i].auto.1;
            if h.is_nan() { 0.0 } else { h }
        } else {
            self.nodes[i].height
        }
    }

    /// `padding()`.
    fn node_padding(&self, i: usize) -> f64 {
        self.nodes[i].padding
    }

    /// `node.boundingBox()` with the default options.
    pub fn node_bounds(&self, i: usize) -> Bounds {
        let (bounds, _, _) = self.node_parts(i);
        finish(bounds)
    }

    /// `updateCompoundBounds` for every compound, innermost first.
    pub fn update_compounds(&mut self) {
        for k in 0..self.post_order.len() {
            let p = self.post_order[k];
            // children.boundingBox({ includeLabels: true, includeOverlays: false }).
            let mut bb = Bounds::EMPTY;
            for &c in &self.children[p] {
                let (_, body, labels) = self.node_parts(c);
                let mut b = Bounds::EMPTY;
                b.add_box(&body);
                b.add_box(&labels);
                bb.add_box(&b);
            }
            let mut bb = bb.noninf();
            let pos = self.nodes[p].pos;
            if bb.w() == 0.0 || bb.h() == 0.0 {
                // Children of zero area: keep the position, take the style's size.
                let (w, h) = (DEFAULT_SIZE, DEFAULT_SIZE);
                bb = Bounds {
                    x1: pos.0 - w / 2.0,
                    x2: pos.0 + w / 2.0,
                    y1: pos.1 - h / 2.0,
                    y2: pos.1 + h / 2.0,
                };
            }
            let n = &mut self.nodes[p];
            n.auto = (js_max0(bb.w()), js_max0(bb.h()));
            n.pos = ((bb.x1 + bb.x2) / 2.0, (bb.y1 + bb.y2) / 2.0);
        }
    }

    /// The points of every edge (`findEdgeControlPoints`, `findEndpoints`, `storeAllpts`).
    pub fn edge_points(&self) -> Vec<EdgePoints> {
        // Self loops count per node, in order (`dirCounts`).
        let mut loops = std::collections::HashMap::<usize, f64>::new();
        self.edges
            .iter()
            .map(|e| {
                if e.source == e.target {
                    let j = loops.entry(e.source).or_insert(-1.0);
                    *j += 1.0;
                    self.loop_points(e, *j)
                } else if e.segments {
                    self.segment_points(e)
                } else {
                    self.straight_points(e)
                }
            })
            .collect()
    }

    /// `manualEndptToPx`.
    fn manual(&self, node: usize, dir: Dir) -> (f64, f64) {
        let (w, h) = self.outer(node);
        let [(px, xp), (py, yp)] = endpoint(dir);
        let pos = self.nodes[node].pos;
        let x = if xp { px * w } else { px };
        let y = if yp { py * h } else { py };
        (x + pos.0, y + pos.1)
    }

    fn straight_points(&self, e: &Edge) -> EdgePoints {
        let (src, tgt) = (self.nodes[e.source].pos, self.nodes[e.target].pos);
        let [(sx, _), (sy, _)] = endpoint(e.source_dir);
        let [(tx, _), (ty, _)] = endpoint(e.target_dir);
        // The raw values of the endpoints, not in px (as cytoscape does).
        let p1 = (src.0 + sx, src.1 + sy);
        let p2 = (tgt.0 + tx, tgt.1 + ty);
        let end = shorten(self.manual(e.target, e.target_dir), p1);
        let start = shorten(self.manual(e.source, e.source_dir), p2);
        EdgePoints {
            start,
            end,
            mid: (
                (start.0 + end.0 + start.0 + end.0) / 4.0,
                (start.1 + end.1 + start.1 + end.1) / 4.0,
            ),
            segment: None,
            loop_controls: None,
        }
    }

    fn segment_points(&self, e: &Edge) -> EdgePoints {
        let (x1, y1) = self.manual(e.source, e.source_dir);
        let (x2, y2) = self.manual(e.target, e.target_dir);
        let (dx, dy) = (x2 - x1, y2 - y1);
        let l = (dx * dx + dy * dy).sqrt();
        let vni = (-dy / l, dx / l);
        let (w, d) = (e.segment_weight, e.segment_distance);
        let mid = (x1 * (1.0 - w) + x2 * w, y1 * (1.0 - w) + y2 * w);
        let seg = (mid.0 + vni.0 * d, mid.1 + vni.1 * d);
        let end = shorten(self.manual(e.target, e.target_dir), seg);
        let start = shorten(self.manual(e.source, e.source_dir), seg);
        EdgePoints {
            start,
            end,
            mid: seg,
            segment: Some(seg),
            loop_controls: None,
        }
    }

    /// A self loop (`findLoopPoints`): a bezier between the node's manual endpoints (the
    /// default stylesheet's `:loop` rule makes every loop a bezier).
    fn loop_points(&self, e: &Edge, j: f64) -> EdgePoints {
        let pos = self.nodes[e.source].pos;
        let loop_dir = std::f64::consts::PI * -45.0 / 180.0;
        let loop_sweep = std::f64::consts::PI * -90.0 / 180.0;
        // `control-point-step-size`.
        let dist = 40.0;
        let loop_angle = loop_dir - std::f64::consts::PI / 2.0;
        let out_angle = loop_angle - loop_sweep / 2.0;
        let in_angle = loop_angle + loop_sweep / 2.0;
        let k = 1.4 * dist * (j / 3.0 + 1.0);
        let c0 = (pos.0 + out_angle.cos() * k, pos.1 + out_angle.sin() * k);
        let c1 = (pos.0 + in_angle.cos() * k, pos.1 + in_angle.sin() * k);
        let end = shorten(self.manual(e.target, e.target_dir), c1);
        let start = shorten(self.manual(e.source, e.source_dir), c0);
        EdgePoints {
            start,
            end,
            mid: ((c0.0 + c1.0) / 2.0, (c0.1 + c1.1) / 2.0),
            segment: None,
            loop_controls: Some([c0, c1]),
        }
    }

    /// `edge.boundingBox()` with the default options.
    fn edge_bounds(&self, e: &Edge, p: &EdgePoints) -> Bounds {
        let mut bounds = Bounds::EMPTY;
        let min3 = |a: f64, b: f64, c: f64| js_min(js_min(a, b), c);
        let max3 = |a: f64, b: f64, c: f64| js_max(js_max(a, b), c);
        let w = EDGE_HALF_WIDTH;
        bounds.add(
            min3(p.start.0, p.mid.0, p.end.0) - w,
            min3(p.start.1, p.mid.1, p.end.1) - w,
            max3(p.start.0, p.mid.0, p.end.0) + w,
            max3(p.start.1, p.mid.1, p.end.1) + w,
        );
        if let Some(seg) = p.segment {
            for pt in [p.start, seg, p.end] {
                bounds.add(pt.0 - w, pt.1 - w, pt.0 + w, pt.1 + w);
            }
        }
        if let Some([c0, c1]) = p.loop_controls {
            // `bezierPts`: two quadratic curves, through the middle of the control points.
            for (a, b, c) in [(p.start, c0, p.mid), (p.mid, c1, p.end)] {
                for t in BEZIER_PROJ_PCTS {
                    let x = qbezier_at(a.0, b.0, c.0, t);
                    let y = qbezier_at(a.1, b.1, c.1, t);
                    bounds.add(x - w, y - w, x + w, y + w);
                }
            }
        }
        if let Some(text) = e.label.as_deref().filter(|t| !t.is_empty()) {
            let size = self.label_size(text, DEFAULT_FONT_SIZE);
            let (lx, ly) = p.mid;
            bounds.add(
                lx - size.width / 2.0 - LABEL_MARGIN,
                ly - size.height / 2.0 - LABEL_MARGIN,
                lx + size.width / 2.0 + LABEL_MARGIN,
                ly + size.height / 2.0 + LABEL_MARGIN,
            );
        }
        finish(bounds)
    }

    /// `cy.elements().boundingBox()`.
    pub fn bounds(&self, points: &[EdgePoints]) -> Bounds {
        let mut bb = Bounds::EMPTY;
        for i in 0..self.nodes.len() {
            bb.add_box(&self.node_bounds(i));
        }
        for (e, p) in self.edges.iter().zip(points) {
            bb.add_box(&self.edge_bounds(e, p));
        }
        bb.noninf()
    }
}

/// The end of `boundingBoxImpl`: `noninf`, then the expansion by 1 of a box with an area.
fn finish(bounds: Bounds) -> Bounds {
    let mut b = bounds.noninf();
    if b.w() > 0.0 && b.h() > 0.0 {
        b.expand(1.0);
    }
    b
}

/// `Math.max(v, 0)`.
fn js_max0(v: f64) -> f64 {
    js_max(v, 0.0)
}

/// `Math.min`, which propagates `NaN`.
pub(crate) fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// `Math.max`, which propagates `NaN`.
pub(crate) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}
