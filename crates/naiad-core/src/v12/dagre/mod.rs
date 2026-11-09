// Ported from dagre-d3-es 7.0.14 (as Mermaid 12.3.0 bundles it), `src/dagre/layout.js`,
// `util.js`, `acyclic.js`, `nesting-graph.js`, `normalize.js` and `coordinate-system.js`.
// dagre and graphlib: Copyright (c) 2012-2014 Chris Pettitt; dagre-d3-es: Copyright (c)
// 2022-2024 Thibaut Lassalle, David Newell, Alois Klink, Sidharth Vinod and dagre-es
// contributors. MIT License (see THIRD_PARTY_NOTICES).

//! dagre, the layered layout Mermaid 12 draws its graph diagrams with (`layout: dagre`), for
//! graphs without clusters: Mermaid 13 replaced it with its own layered layout
//! (`crate::layout`), but the experimental diagrams ported from Mermaid 12 keep its geometry.
//!
//! Self edges are not laid out (Mermaid 12 replaces them with two helper nodes before it calls
//! dagre); they come back without points.

pub mod graph;
mod order;
mod position;
mod rank;

use graph::{Edge, Graph, Id, Ids};

pub use crate::layout::types::Point;

/// The direction ranks run in (`rankdir`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RankDir {
    /// Top to bottom.
    #[default]
    TB,
    /// Bottom to top.
    BT,
    /// Left to right.
    LR,
    /// Right to left.
    RL,
}

/// Where an edge's label sits along the edge (`labelpos`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LabelPos {
    /// Left of the edge.
    L,
    /// On the edge.
    C,
    /// Right of the edge (dagre's default).
    #[default]
    R,
}

/// The graph's settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Config {
    /// `rankdir`.
    pub rankdir: RankDir,
    /// `nodesep`: space between nodes in a rank.
    pub nodesep: f64,
    /// `edgesep`: space between edge dummies in a rank.
    pub edgesep: f64,
    /// `ranksep`: space between ranks.
    pub ranksep: f64,
    /// `marginx`.
    pub marginx: f64,
    /// `marginy`.
    pub marginy: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            rankdir: RankDir::TB,
            nodesep: 50.0,
            edgesep: 20.0,
            ranksep: 50.0,
            marginx: 0.0,
            marginy: 0.0,
        }
    }
}

/// A node to lay out.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeInput {
    /// Its id (graphlib orders ids that are array indices first).
    pub id: String,
    /// Its width.
    pub width: f64,
    /// Its height.
    pub height: f64,
}

/// An edge to lay out.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeInput {
    /// The tail's id.
    pub v: String,
    /// The head's id.
    pub w: String,
    /// Its name (graphlib's multigraph edge name).
    pub name: Option<String>,
    /// Its label's width.
    pub width: f64,
    /// Its label's height.
    pub height: f64,
    /// `minlen`: the fewest ranks it spans.
    pub minlen: u32,
    /// `weight`.
    pub weight: f64,
    /// `labelpos`.
    pub labelpos: LabelPos,
    /// `labeloffset`.
    pub labeloffset: f64,
}

impl EdgeInput {
    /// An edge with dagre's defaults: no label, `minlen` 1, `weight` 1, `labelpos` `r`,
    /// `labeloffset` 10.
    pub fn new(v: impl Into<String>, w: impl Into<String>, name: Option<String>) -> Self {
        Self {
            v: v.into(),
            w: w.into(),
            name,
            width: 0.0,
            height: 0.0,
            minlen: 1,
            weight: 1.0,
            labelpos: LabelPos::R,
            labeloffset: 10.0,
        }
    }
}

/// Where dagre put an edge.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EdgeOutput {
    /// Its points, from the tail's border to the head's.
    pub points: Vec<Point>,
    /// Its label's centre, when the edge has a label (or spans ranks with a label rank).
    pub label: Option<Point>,
}

/// dagre's result.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Output {
    /// Each input node's centre, in input order (edge ends that are not input nodes are left
    /// out).
    pub nodes: Vec<Point>,
    /// Each input edge, in input order.
    pub edges: Vec<EdgeOutput>,
    /// The graph's width (`graph().width`).
    pub width: f64,
    /// The graph's height.
    pub height: f64,
}

/// Why dagre failed (where it throws).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// `intersectRect` with a point at the rectangle's centre.
    Intersection,
    /// The graph was not connected where dagre needs it (dagre reads `undefined`).
    Disconnected,
    /// The edges span so many ranks that the graph would have more than [`MAX_NODES`] nodes
    /// with their dummies, or ranking or ordering would take more than [`RANK_WORK_LIMIT`] or
    /// [`ORDER_WORK_LIMIT`] (naiad's limits; dagre has none).
    TooLarge,
}

/// The most nodes, dummies of long edges included, naiad lays out.
pub const MAX_NODES: usize = 50_000;

/// The most work naiad does ranking a graph, in nodes and edges visited by network simplex
/// rounds (each round visits every node and edge several times; dagre has no limit).
pub const RANK_WORK_LIMIT: usize = 1_000_000;

/// The most work naiad does ordering a graph, in nodes and edges visited by sweeps.
pub const ORDER_WORK_LIMIT: usize = 5_000_000;

/// Work done so far, against a limit.
#[derive(Debug)]
pub(crate) struct Work {
    done: usize,
    limit: usize,
}

impl Work {
    pub(crate) fn new(limit: usize) -> Self {
        Self { done: 0, limit }
    }

    /// Counts `n` visits; [`Error::TooLarge`] once over the limit.
    pub(crate) fn spend(&mut self, n: usize) -> Result<(), Error> {
        self.done = self.done.saturating_add(n);
        if self.done > self.limit {
            return Err(Error::TooLarge);
        }
        Ok(())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Intersection => "Not possible to find intersection inside of the rectangle",
            Self::Disconnected => "Cannot read properties of undefined",
            Self::TooLarge => "the graph is too large to lay out",
        })
    }
}

impl std::error::Error for Error {}

/// What a dummy node stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Dummy {
    /// A real node.
    #[default]
    None,
    /// The nesting graph's root.
    Root,
    /// A point of a long edge.
    Edge,
    /// A long edge's label.
    EdgeLabel,
    /// The rank an edge's label goes to.
    EdgeProxy,
}

/// A node of the layout graph.
#[derive(Debug, Clone, Default)]
pub(crate) struct Node {
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) rank: Option<i64>,
    pub(crate) order: usize,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) dummy: Dummy,
    /// Edge dummies: the edge's label (an index into the edge arena).
    pub(crate) edge_label: usize,
    /// Edge dummies: the edge; edge proxies: the edge whose label it places.
    pub(crate) edge_obj: Option<Edge>,
    /// Edge label dummies: the label's position.
    pub(crate) labelpos: Option<LabelPos>,
}

impl Node {
    pub(crate) fn is_dummy(&self) -> bool {
        self.dummy != Dummy::None
    }

    fn rank(&self) -> i64 {
        self.rank.unwrap_or(0)
    }
}

/// An edge label of the layout graph.
#[derive(Debug, Clone, Default)]
pub(crate) struct EdgeLabel {
    pub(crate) minlen: i64,
    pub(crate) weight: f64,
    width: f64,
    height: f64,
    labelpos: LabelPos,
    labeloffset: f64,
    label_rank: Option<i64>,
    points: Option<Vec<Point>>,
    x: Option<f64>,
    y: Option<f64>,
    reversed: bool,
    forward_name: Option<Id>,
}

/// The layout graph: its ids, its graph (edge labels are indices into `edges`) and settings.
pub(crate) struct Layout {
    pub(crate) ids: Ids,
    pub(crate) g: Graph<Node, usize>,
    pub(crate) edges: Vec<EdgeLabel>,
    pub(crate) config: Config,
    dummy_chains: Vec<Id>,
    size: (f64, f64),
}

impl Layout {
    pub(crate) fn node(&self, v: Id) -> &Node {
        self.g.node(v).expect("a node of the graph")
    }

    pub(crate) fn node_mut(&mut self, v: Id) -> &mut Node {
        self.g.node_mut(v).expect("a node of the graph")
    }

    pub(crate) fn edge(&self, e: Edge) -> &EdgeLabel {
        &self.edges[*self.g.label(&self.ids, e).expect("an edge of the graph")]
    }

    fn edge_mut(&mut self, e: Edge) -> &mut EdgeLabel {
        let i = *self.g.label(&self.ids, e).expect("an edge of the graph");
        &mut self.edges[i]
    }

    fn new_edge(&mut self, label: EdgeLabel) -> usize {
        self.edges.push(label);
        self.edges.len() - 1
    }

    /// `util.addDummyNode`.
    fn add_dummy(&mut self, mut node: Node, kind: Dummy, prefix: &str) -> Id {
        let g = &self.g;
        let v = self.ids.unique(prefix, |id| g.has_node(id));
        node.dummy = kind;
        self.g.set_node(v, node);
        v
    }

    /// The layers: node ids by rank, then by order (`util.buildLayerMatrix`).
    pub(crate) fn layer_matrix(&self) -> Vec<Vec<Id>> {
        let nodes = self.g.nodes();
        let max = nodes.iter().filter_map(|&v| self.node(v).rank).max();
        let Some(max) = max else {
            return Vec::new();
        };
        let mut layers: Vec<Vec<Option<Id>>> =
            vec![Vec::new(); usize::try_from(max + 1).unwrap_or(0)];
        for v in nodes {
            let n = self.node(v);
            if let Some(r) = n.rank
                && let Ok(r) = usize::try_from(r)
            {
                let layer = &mut layers[r];
                if layer.len() <= n.order {
                    layer.resize(n.order + 1, None);
                }
                layer[n.order] = Some(v);
            }
        }
        layers
            .into_iter()
            .map(|l| l.into_iter().flatten().collect())
            .collect()
    }
}

/// `dagre.layout(g)` on a graph without clusters: `nodes` in insertion order, `edges` in
/// insertion order (a later edge with the same ends and name replaces an earlier one).
///
/// Self edges (`v == w`) are not supported: they are left out of the layout and come back
/// without points, where dagre adds a dummy beside the node for each (`insertSelfEdges`)
/// and routes it. Mermaid 12 never passes one (it splits self loops into helper nodes).
///
/// # Errors
///
/// [`Error::Intersection`] and [`Error::Disconnected`] where dagre fails, and
/// [`Error::TooLarge`] past naiad's limits.
pub fn layout(config: &Config, nodes: &[NodeInput], edges: &[EdgeInput]) -> Result<Output, Error> {
    let mut l = Layout {
        ids: Ids::default(),
        g: Graph::new(true, true, true),
        edges: Vec::new(),
        config: *config,
        dummy_chains: Vec::new(),
        size: (0.0, 0.0),
    };
    // buildLayoutGraph.
    let node_ids: Vec<Id> = nodes.iter().map(|n| l.ids.intern(&n.id)).collect();
    for (n, &v) in nodes.iter().zip(&node_ids) {
        l.g.set_node(
            v,
            Node {
                width: n.width,
                height: n.height,
                ..Node::default()
            },
        );
    }
    let mut keys = Vec::with_capacity(edges.len());
    for e in edges {
        let v = l.ids.intern(&e.v);
        let w = l.ids.intern(&e.w);
        let name = e.name.as_deref().map(|n| l.ids.intern(n));
        keys.push(Edge { v, w, name });
        let label = l.new_edge(EdgeLabel {
            minlen: i64::from(e.minlen),
            weight: e.weight,
            width: e.width,
            height: e.height,
            labelpos: e.labelpos,
            labeloffset: e.labeloffset,
            ..EdgeLabel::default()
        });
        l.g.set_edge(&l.ids, v, w, name, label);
    }
    run(&mut l)?;
    // updateInputGraph.
    let out_nodes = node_ids
        .iter()
        .map(|&v| {
            let n = l.node(v);
            Point { x: n.x, y: n.y }
        })
        .collect();
    let out_edges = keys
        .iter()
        .map(|&e| {
            let Some(&i) = l.g.label(&l.ids, e) else {
                return EdgeOutput::default();
            };
            let label = &l.edges[i];
            EdgeOutput {
                points: label.points.clone().unwrap_or_default(),
                label: label.x.zip(label.y).map(|(x, y)| Point { x, y }),
            }
        })
        .collect();
    let (width, height) = l.size;
    Ok(Output {
        nodes: out_nodes,
        edges: out_edges,
        width,
        height,
    })
}

fn run(l: &mut Layout) -> Result<(), Error> {
    make_space_for_edge_labels(l);
    let self_edges = remove_self_edges(l);
    acyclic(l);
    let root = nesting_graph(l);
    rank::rank(l)?;
    inject_edge_label_proxies(l);
    // removeEmptyRanks does nothing without clusters (`nodeRankFactor` is 1).
    l.g.remove_node(root);
    normalize_ranks(l);
    remove_edge_label_proxies(l);
    if too_large(l) {
        return Err(Error::TooLarge);
    }
    normalize(l);
    order::order(l)?;
    // insertSelfEdges only numbers each layer's nodes again.
    if matches!(l.config.rankdir, RankDir::LR | RankDir::RL) {
        swap_width_height(l);
    }
    position::position(l);
    undo_normalize(l);
    fixup_edge_label_coords(l);
    undo_coordinate_system(l);
    translate_graph(l);
    assign_node_intersects(l)?;
    reverse_points(l);
    undo_acyclic(l);
    for e in self_edges {
        let label = l.new_edge(EdgeLabel::default());
        l.g.set_edge(&l.ids, e.v, e.w, e.name, label);
    }
    Ok(())
}

/// `makeSpaceForEdgeLabels`.
fn make_space_for_edge_labels(l: &mut Layout) {
    l.config.ranksep /= 2.0;
    let vertical = matches!(l.config.rankdir, RankDir::TB | RankDir::BT);
    for e in l.g.edges() {
        let edge = l.edge_mut(e);
        edge.minlen *= 2;
        if edge.labelpos != LabelPos::C {
            if vertical {
                edge.width += edge.labeloffset;
            } else {
                edge.height += edge.labeloffset;
            }
        }
    }
}

/// `removeSelfEdges` (they are not put back).
fn remove_self_edges(l: &mut Layout) -> Vec<Edge> {
    let mut out = Vec::new();
    for e in l.g.edges() {
        if e.v == e.w {
            l.g.remove_edge(e);
            out.push(e);
        }
    }
    out
}

/// `acyclic.run` with `dfsFAS`.
fn acyclic(l: &mut Layout) {
    let mut fas = Vec::new();
    let mut visited = std::collections::HashSet::new();
    let mut stack = std::collections::HashSet::new();
    for root in l.g.nodes() {
        if !visited.insert(root.number()) {
            continue;
        }
        stack.insert(root.number());
        let mut frames: Vec<(Id, Vec<Edge>, usize)> = vec![(root, l.g.out_edges(root), 0)];
        while let Some(top) = frames.last_mut() {
            if top.2 < top.1.len() {
                let e = top.1[top.2];
                top.2 += 1;
                if stack.contains(&e.w.number()) {
                    fas.push(e);
                } else if visited.insert(e.w.number()) {
                    stack.insert(e.w.number());
                    let outs = l.g.out_edges(e.w);
                    frames.push((e.w, outs, 0));
                }
            } else {
                let (v, _, _) = frames.pop().expect("not empty");
                stack.remove(&v.number());
            }
        }
    }
    for e in fas {
        let label = *l.g.label(&l.ids, e).expect("an edge of the graph");
        l.g.remove_edge(e);
        let edge = &mut l.edges[label];
        edge.forward_name = e.name;
        edge.reversed = true;
        let name = l.ids.unique("rev", |_| false);
        l.g.set_edge(&l.ids, e.w, e.v, Some(name), label);
    }
}

/// `acyclic.undo`.
fn undo_acyclic(l: &mut Layout) {
    for e in l.g.edges() {
        let label = *l.g.label(&l.ids, e).expect("an edge of the graph");
        if l.edges[label].reversed {
            l.g.remove_edge(e);
            let edge = &mut l.edges[label];
            edge.reversed = false;
            let name = edge.forward_name.take();
            l.g.set_edge(&l.ids, e.w, e.v, name, label);
        }
    }
}

/// `nestingGraph.run` without clusters: a root above every node.
fn nesting_graph(l: &mut Layout) -> Id {
    let root = l.add_dummy(Node::default(), Dummy::Root, "_root");
    // Every node is at depth 1, so the separation is 1 and minlens stay.
    for v in l.g.children(None) {
        if v != root {
            let label = l.new_edge(EdgeLabel {
                weight: 0.0,
                minlen: 1,
                ..EdgeLabel::default()
            });
            l.g.set_edge(&l.ids, root, v, None, label);
        }
    }
    root
}

/// `injectEdgeLabelProxies`.
fn inject_edge_label_proxies(l: &mut Layout) {
    for e in l.g.edges() {
        let edge = l.edge(e);
        if edge.width != 0.0 && edge.height != 0.0 && !edge.width.is_nan() && !edge.height.is_nan()
        {
            let v = l.node(e.v).rank();
            let w = l.node(e.w).rank();
            // A label between ranks of different parity gets a rank that is not a whole
            // number, which no dummy has.
            if (w - v) % 2 != 0 {
                continue;
            }
            l.add_dummy(
                Node {
                    rank: Some((w - v) / 2 + v),
                    edge_obj: Some(e),
                    ..Node::default()
                },
                Dummy::EdgeProxy,
                "_ep",
            );
        }
    }
}

/// `util.normalizeRanks`.
fn normalize_ranks(l: &mut Layout) {
    let nodes = l.g.nodes();
    let Some(min) = nodes.iter().filter_map(|&v| l.node(v).rank).min() else {
        return;
    };
    for v in nodes {
        if let Some(r) = &mut l.node_mut(v).rank {
            *r -= min;
        }
    }
}

/// `removeEdgeLabelProxies`.
fn remove_edge_label_proxies(l: &mut Layout) {
    for v in l.g.nodes() {
        let n = l.node(v);
        if n.dummy == Dummy::EdgeProxy {
            let (rank, e) = (n.rank, n.edge_obj.expect("a proxy has an edge"));
            l.edge_mut(e).label_rank = rank;
            l.g.remove_node(v);
        }
    }
}

/// `normalize.run`: long edges become chains of dummies.
/// Whether `normalize` would make more than [`MAX_NODES`] nodes.
fn too_large(l: &Layout) -> bool {
    let mut n = l.g.node_count();
    for e in l.g.edges() {
        let span = l.node(e.w).rank() - l.node(e.v).rank();
        n = n.saturating_add(usize::try_from(span.saturating_sub(1)).unwrap_or(0));
        if n > MAX_NODES {
            return true;
        }
    }
    false
}

fn normalize(l: &mut Layout) {
    for e in l.g.edges() {
        let mut v = e.v;
        let mut v_rank = l.node(v).rank();
        let w = e.w;
        let w_rank = l.node(w).rank();
        let label = *l.g.label(&l.ids, e).expect("an edge of the graph");
        if w_rank == v_rank + 1 {
            continue;
        }
        l.g.remove_edge(e);
        let (label_rank, weight) = (l.edges[label].label_rank, l.edges[label].weight);
        let mut i = 0;
        v_rank += 1;
        while v_rank < w_rank {
            l.edges[label].points = Some(Vec::new());
            let mut node = Node {
                edge_label: label,
                edge_obj: Some(e),
                rank: Some(v_rank),
                ..Node::default()
            };
            let mut kind = Dummy::Edge;
            if Some(v_rank) == label_rank {
                let edge = &l.edges[label];
                node.width = edge.width;
                node.height = edge.height;
                node.labelpos = Some(edge.labelpos);
                kind = Dummy::EdgeLabel;
            }
            let dummy = l.add_dummy(node, kind, "_d");
            let seg = l.new_edge(EdgeLabel {
                weight,
                ..EdgeLabel::default()
            });
            l.g.set_edge(&l.ids, v, dummy, e.name, seg);
            if i == 0 {
                l.dummy_chains.push(dummy);
            }
            v = dummy;
            i += 1;
            v_rank += 1;
        }
        let seg = l.new_edge(EdgeLabel {
            weight,
            ..EdgeLabel::default()
        });
        l.g.set_edge(&l.ids, v, w, e.name, seg);
    }
}

/// `normalize.undo`: dummies become the edges' points.
fn undo_normalize(l: &mut Layout) {
    for &start in &std::mem::take(&mut l.dummy_chains) {
        let mut v = start;
        let node = l.node(v);
        let label = node.edge_label;
        let edge = node.edge_obj.expect("a dummy has an edge");
        l.g.set_edge(&l.ids, edge.v, edge.w, edge.name, label);
        while let Some(node) = l.g.node(v) {
            if !node.is_dummy() {
                break;
            }
            let node = node.clone();
            let next = l.g.successors(v).first().copied();
            l.g.remove_node(v);
            let orig = &mut l.edges[label];
            orig.points.get_or_insert_with(Vec::new).push(Point {
                x: node.x,
                y: node.y,
            });
            if node.dummy == Dummy::EdgeLabel {
                orig.x = Some(node.x);
                orig.y = Some(node.y);
                orig.width = node.width;
                orig.height = node.height;
            }
            let Some(next) = next else { break };
            v = next;
        }
    }
}

/// `fixupEdgeLabelCoords`.
fn fixup_edge_label_coords(l: &mut Layout) {
    for e in l.g.edges() {
        let edge = l.edge_mut(e);
        if let Some(x) = &mut edge.x {
            if edge.labelpos != LabelPos::C {
                edge.width -= edge.labeloffset;
            }
            match edge.labelpos {
                LabelPos::L => *x -= edge.width / 2.0 + edge.labeloffset,
                LabelPos::R => *x += edge.width / 2.0 + edge.labeloffset,
                LabelPos::C => {}
            }
        }
    }
}

fn swap_width_height(l: &mut Layout) {
    for v in l.g.nodes() {
        let n = l.node_mut(v);
        std::mem::swap(&mut n.width, &mut n.height);
    }
    for e in l.g.edges() {
        let edge = l.edge_mut(e);
        std::mem::swap(&mut edge.width, &mut edge.height);
    }
}

/// `coordinateSystem.undo`.
fn undo_coordinate_system(l: &mut Layout) {
    let dir = l.config.rankdir;
    if matches!(dir, RankDir::BT | RankDir::RL) {
        for v in l.g.nodes() {
            let n = l.node_mut(v);
            n.y = -n.y;
        }
        for e in l.g.edges() {
            let edge = l.edge_mut(e);
            for p in edge.points.iter_mut().flatten() {
                p.y = -p.y;
            }
            if let Some(y) = &mut edge.y {
                *y = -*y;
            }
        }
    }
    if matches!(dir, RankDir::LR | RankDir::RL) {
        for v in l.g.nodes() {
            let n = l.node_mut(v);
            std::mem::swap(&mut n.x, &mut n.y);
        }
        for e in l.g.edges() {
            let edge = l.edge_mut(e);
            for p in edge.points.iter_mut().flatten() {
                std::mem::swap(&mut p.x, &mut p.y);
            }
            if edge.x.is_some() {
                std::mem::swap(&mut edge.x, &mut edge.y);
            }
        }
        swap_width_height(l);
    }
}

/// `translateGraph`: everything moves so the top left corner is at the margins.
fn translate_graph(l: &mut Layout) {
    let (mut min_x, mut max_x) = (f64::INFINITY, 0.0_f64);
    let (mut min_y, mut max_y) = (f64::INFINITY, 0.0_f64);
    let mut extremes = |x: f64, y: f64, w: f64, h: f64| {
        // `Math.min` and `Math.max`: a NaN makes every coordinate NaN, as in dagre.
        min_x = position::js_min(min_x, x - w / 2.0);
        max_x = position::js_max(max_x, x + w / 2.0);
        min_y = position::js_min(min_y, y - h / 2.0);
        max_y = position::js_max(max_y, y + h / 2.0);
    };
    let nodes = l.g.nodes();
    let edges = l.g.edges();
    for &v in &nodes {
        let n = l.node(v);
        extremes(n.x, n.y, n.width, n.height);
    }
    for &e in &edges {
        let edge = l.edge(e);
        if let Some(x) = edge.x {
            extremes(x, edge.y.unwrap_or(f64::NAN), edge.width, edge.height);
        }
    }
    min_x -= l.config.marginx;
    min_y -= l.config.marginy;
    for &v in &nodes {
        let n = l.node_mut(v);
        n.x -= min_x;
        n.y -= min_y;
    }
    for &e in &edges {
        let edge = l.edge_mut(e);
        for p in edge.points.iter_mut().flatten() {
            p.x -= min_x;
            p.y -= min_y;
        }
        if let Some(x) = &mut edge.x {
            *x -= min_x;
        }
        if let Some(y) = &mut edge.y {
            *y -= min_y;
        }
    }
    l.size = (
        max_x - min_x + l.config.marginx,
        max_y - min_y + l.config.marginy,
    );
}

/// `util.intersectRect`.
fn intersect_rect(rect: &Node, point: Point) -> Result<Point, Error> {
    let (x, y) = (rect.x, rect.y);
    let dx = point.x - x;
    let dy = point.y - y;
    let mut w = rect.width / 2.0;
    let mut h = rect.height / 2.0;
    // `!dx && !dy`: NaN counts as zero.
    let zero = |d: f64| d == 0.0 || d.is_nan();
    if zero(dx) && zero(dy) {
        return Err(Error::Intersection);
    }
    let (sx, sy);
    if dy.abs() * w > dx.abs() * h {
        if dy < 0.0 {
            h = -h;
        }
        sx = h * dx / dy;
        sy = h;
    } else {
        if dx < 0.0 {
            w = -w;
        }
        sx = w;
        sy = w * dy / dx;
    }
    Ok(Point {
        x: x + sx,
        y: y + sy,
    })
}

/// `assignNodeIntersects`.
fn assign_node_intersects(l: &mut Layout) -> Result<(), Error> {
    for e in l.g.edges() {
        let node_v = l.node(e.v).clone();
        let node_w = l.node(e.w).clone();
        let edge = l.edge_mut(e);
        let (p1, p2) = match &edge.points {
            None => (
                Point {
                    x: node_w.x,
                    y: node_w.y,
                },
                Point {
                    x: node_v.x,
                    y: node_v.y,
                },
            ),
            Some(points) => (
                *points.first().ok_or(Error::Intersection)?,
                *points.last().ok_or(Error::Intersection)?,
            ),
        };
        let first = intersect_rect(&node_v, p1)?;
        let last = intersect_rect(&node_w, p2)?;
        let points = edge.points.get_or_insert_with(Vec::new);
        points.insert(0, first);
        points.push(last);
    }
    Ok(())
}

/// `reversePointsForReversedEdges`.
fn reverse_points(l: &mut Layout) {
    for e in l.g.edges() {
        let edge = l.edge_mut(e);
        if edge.reversed
            && let Some(p) = &mut edge.points
        {
            p.reverse();
        }
    }
}
