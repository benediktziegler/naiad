// Ported from mermaid 12.3.0: `src/diagrams/agentflow/renderer.ts` (`draw`), the unified
// renderer `src/rendering-util/render.ts` (`render`'s DOM ids), the dagre layout wrapper
// `src/rendering-util/layout-algorithms/dagre/index.js` (`prepareLayoutForDagre`,
// `measureDagreGraph`, `paintDagreLayoutCore`, `applyDagreLayoutResult`), its cluster handling
// in `src/rendering-util/layout-algorithms/dagre/mermaid-graphlib.js` (`adjustClustersAndEdges`,
// `extractor`, `copy`, `findNonClusterChild`, `findCommonEdges`, `getAnchorId`,
// `isNodeInExtractableCluster`, `findSafeAnchorNode`, `sortNodesByHierarchy`), the common
// layout renderer `src/rendering-util/layout-algorithms/common/index.ts` (`paintLayoutData`,
// `createLayoutElementGroups`, `insertMeasuredNode`), `src/rendering-util/rendering-elements/`
// `nodes.ts` (`insertNode`, `positionNode`), `clusters.js` (`flowGroup`,
// `createContainerGroup`, `insertCluster`) and `edges.js` (`insertEdgeLabel`,
// `positionEdgeLabel`), `src/utils.ts` (`insertTitle`) and `setupViewPortForSVG.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Lays an agentflow diagram out as v12 does: every vertex drawn and measured, flows without
//! edges to the outside laid out as graphs of their own (recursively), dagre on the rest, then
//! the flows framed and the nodes and edges placed.

use std::collections::HashMap;

use naiad_core::text::Measurer;
use naiad_core::v12::dagre::graph::{Edge, Graph, Id, Ids};
use naiad_core::v12::dagre::{self, Config, EdgeInput, LabelPos, NodeInput, Point, RankDir};
use naiad_core::{Diagnostic, Range};
use naiad_marked::Marked;
use serde_json::{Value, json};

use crate::config::AgentflowConfig;
use crate::edges::{self, EdgeIn, End, MarkerRef};
use crate::label;
use crate::model::{AgentflowModel, EdgeData, LabelType, NodeData};
use crate::scene::{self, El, Kind, Text};
use crate::shapes::intersect::Bounds;
use crate::shapes::{self, Intersect, N};

/// The most nodes and edges (helpers included) naiad draws.
pub const DRAW_LIMIT: usize = 20_000;

/// A laid-out diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentflowLayout {
    /// The drawing's root group (`g.root`).
    pub root: El,
    /// The `viewBox`: x, y, width and height.
    pub view_box: (f64, f64, f64, f64),
    /// The title (`insertTitle`): where it is and its text.
    pub title: Option<(f64, f64, String)>,
    /// The markers the edges refer to, in order of first use.
    pub markers: Vec<MarkerRef>,
    /// Whether the SVG scales to its container (`useMaxWidth`).
    pub use_max_width: bool,
}

impl AgentflowLayout {
    /// The `viewBox` as v12 writes it.
    pub fn view_box_text(&self) -> String {
        let n = naiad_core::jsnum::to_string;
        let (x, y, w, h) = self.view_box;
        format!("{} {} {} {}", n(x), n(y), n(w), n(h))
    }

    /// The geometry the fixture generator reads from v12's SVG (`geometry` in
    /// `tools/geometry/agentflow.mjs`).
    pub fn geometry(&self) -> Value {
        let w = naiad_core::jsnum::to_string(self.view_box.2);
        let mut g = scene::geometry(
            &self.root,
            &self.view_box_text(),
            self.use_max_width.then_some(w.as_str()),
        );
        if let (Some((x, y, text)), Value::Object(m)) = (&self.title, &mut g) {
            m.insert("title".into(), json!({ "x": x, "y": y, "text": text }));
        }
        g
    }
}

fn error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("AGENTFLOW_LAYOUT", message, Range::default())
}

/// What a graph node is (its label in v12's graphlib graph).
#[derive(Debug, Clone, Default)]
enum Label {
    /// A node an edge or a parent named without data (graphlib's default label).
    #[default]
    Undefined,
    /// A node of the data (a vertex, a flow, or a self loop's helper), by index.
    Data(usize),
    /// A flow laid out as a graph of its own (`clusterNode`), with its data.
    Cluster(Option<usize>, Box<Sub>),
}

/// An edge of a graph, with what v12 keeps on it.
#[derive(Debug, Clone)]
struct ELabel {
    /// The data edge.
    data: usize,
    /// Its id (`edge.id`).
    id: String,
    /// Its label (`edge.label`).
    label: String,
    arrow_start: String,
    arrow_end: String,
    /// `edge.fromCluster` and `edge.toCluster`.
    from_cluster: Option<Id>,
    to_cluster: Option<Id>,
}

type G = Graph<Label, ELabel>;

/// A graph and its settings (`graph.graph()`).
#[derive(Debug, Clone)]
struct Sub {
    g: G,
    rankdir: RankDir,
    nodesep: f64,
    ranksep: f64,
}

impl Sub {
    fn new(rankdir: RankDir, nodesep: f64, ranksep: f64) -> Self {
        Self {
            g: Graph::new(true, true, true),
            rankdir,
            nodesep,
            ranksep,
        }
    }
}

/// An entry of v12's `clusterDb`.
#[derive(Debug, Clone, Default)]
struct Entry {
    /// The node edges to the cluster go to instead (`id`).
    anchor: Option<Id>,
    /// `clusterData`: the cluster's data node.
    data: Option<usize>,
    externals: bool,
    /// The painted cluster's box (`node`).
    node: Option<Bounds>,
}

/// `clusterDb`, in insertion order.
#[derive(Debug, Default)]
struct Db {
    order: Vec<Id>,
    map: HashMap<Id, Entry>,
}

impl Db {
    fn set(&mut self, id: Id, e: Entry) {
        if self.map.insert(id, e).is_none() {
            self.order.push(id);
        }
    }

    fn get(&self, id: Id) -> Option<&Entry> {
        self.map.get(&id)
    }

    fn get_mut(&mut self, id: Id) -> Option<&mut Entry> {
        self.map.get_mut(&id)
    }
}

fn rankdir(d: &str) -> RankDir {
    match d {
        "BT" => RankDir::BT,
        "LR" => RankDir::LR,
        "RL" => RankDir::RL,
        _ => RankDir::TB,
    }
}

fn rankdir_name(d: RankDir) -> &'static str {
    match d {
        RankDir::TB => "TB",
        RankDir::BT => "BT",
        RankDir::LR => "LR",
        RankDir::RL => "RL",
    }
}

/// A node laid out: its drawing and what dagre and painting need.
struct Placed {
    el: Option<El>,
    intersect: Option<Intersect>,
    w: f64,
    h: f64,
    diff: f64,
    cluster_node: bool,
}

/// What lays the graphs out.
struct Ctx<'a> {
    /// The data's nodes (DOM ids prefixed as `render` does), then the self loops' helpers.
    nodes: Vec<NodeData>,
    /// Where the helpers start in `nodes`.
    helpers: usize,
    edges: &'a [EdgeData],
    ids: Ids,
    db: Db,
    descendants: HashMap<Id, Vec<Id>>,
    family: &'a str,
    measurer: &'a dyn Measurer,
    marked: Marked,
    config: &'a AgentflowConfig,
    look: &'a str,
    id: &'a str,
    /// Work left: nodes and edges drawn.
    budget: usize,
    markers: Vec<MarkerRef>,
}

impl Ctx<'_> {
    fn name(&self, v: Id) -> &str {
        self.ids.name(v)
    }

    fn is_descendant(&self, id: Id, ancestor: Option<Id>) -> bool {
        ancestor
            .and_then(|a| self.descendants.get(&a))
            .is_some_and(|d| d.contains(&id))
    }

    /// `edgeInCluster`.
    fn edge_in_cluster(&self, e: Edge, cluster: Id) -> bool {
        if e.v == cluster || e.w == cluster {
            return false;
        }
        self.is_descendant(e.v, Some(cluster)) || self.is_descendant(e.w, Some(cluster))
    }

    /// `extractDescendants`.
    fn extract_descendants(g: &G, id: Id, depth: usize) -> Vec<Id> {
        let children = g.children(Some(id));
        let mut out = children.clone();
        if depth > 64 {
            return out;
        }
        for c in children {
            out.extend(Self::extract_descendants(g, c, depth + 1));
        }
        out
    }

    /// `findCommonEdges(graph, id1, id2)`: how many there are.
    fn common_edges(g: &G, id1: Option<Id>, id2: Option<Id>) -> usize {
        let edges = g.edges();
        let touches = |e: &Edge, id: Option<Id>| Some(e.v) == id || Some(e.w) == id;
        let second: Vec<(Option<Id>, Option<Id>)> = edges
            .iter()
            .filter(|e| touches(e, id2))
            .map(|e| (Some(e.v), Some(e.w)))
            .collect();
        edges
            .iter()
            .filter(|e| touches(e, id1))
            .map(|e| {
                // As v12 maps them: the tail renamed, the head kept.
                let v = if Some(e.v) == id1 { id2 } else { Some(e.v) };
                let w = if Some(e.w) == id1 { id1 } else { Some(e.w) };
                (v, w)
            })
            .filter(|p| second.contains(p))
            .count()
    }

    /// `findNonClusterChild`.
    fn non_cluster_child(g: &G, id: Id, cluster: Option<Id>, depth: usize) -> Option<Id> {
        let children = g.children(Some(id));
        if children.is_empty() || depth > 64 {
            return Some(id);
        }
        let mut reserve = None;
        for c in children {
            let found = Self::non_cluster_child(g, c, cluster, depth + 1);
            if found.is_some() {
                if Self::common_edges(g, cluster, found) > 0 {
                    reserve = found;
                } else {
                    return found;
                }
            }
        }
        reserve
    }

    /// `isNodeInExtractableCluster`.
    fn in_extractable_cluster(&self, g: &G, node: Id, root: Id) -> bool {
        let mut parent = g.parent(node);
        while let Some(p) = parent
            && p != root
        {
            if self.db.get(p).is_some_and(|c| !c.externals) {
                return true;
            }
            parent = g.parent(p);
        }
        false
    }

    /// `findSafeAnchorNode`.
    fn safe_anchor(&self, g: &G, cluster: Id, excluded: Option<Id>) -> Option<Id> {
        for c in g.children(Some(cluster)) {
            if Some(c) == excluded || self.is_descendant(c, excluded) {
                continue;
            }
            let Some(candidate) = Self::non_cluster_child(g, c, Some(cluster), 0) else {
                continue;
            };
            if !self.in_extractable_cluster(g, candidate, cluster) {
                return Some(candidate);
            }
        }
        None
    }

    /// `getAnchorId`.
    fn anchor(&self, id: Id) -> Result<Id, Diagnostic> {
        match self.db.get(id) {
            Some(c) if c.externals => c.anchor.ok_or_else(|| {
                error("a flow has no node to connect its edges to (Mermaid 12 fails on it)")
            }),
            _ => Ok(id),
        }
    }

    /// `adjustClustersAndEdges`: the clusters recorded, edges to them moved to nodes inside
    /// them, and the clusters without edges to the outside extracted.
    fn adjust(&mut self, sub: &mut Sub) -> Result<(), Diagnostic> {
        let g = &mut sub.g;
        for id in g.nodes() {
            if !g.children(Some(id)).is_empty() {
                let d = Self::extract_descendants(g, id, 0);
                self.descendants.insert(id, d);
                let anchor = Self::non_cluster_child(g, id, Some(id), 0);
                let data = match g.node(id) {
                    Some(Label::Data(i)) => Some(*i),
                    _ => None,
                };
                self.db.set(
                    id,
                    Entry {
                        anchor,
                        data,
                        ..Entry::default()
                    },
                );
            }
        }
        let edges = g.edges();
        for id in g.nodes() {
            if g.children(Some(id)).is_empty() {
                continue;
            }
            let ext = edges
                .iter()
                .any(|e| self.is_descendant(e.v, Some(id)) != self.is_descendant(e.w, Some(id)));
            if ext && let Some(c) = self.db.get_mut(id) {
                c.externals = true;
            }
        }
        for id in self.db.order.clone() {
            let Some(child) = self.db.get(id).and_then(|c| c.anchor) else {
                continue;
            };
            let parent = g.parent(child);
            if parent != Some(id)
                && let Some(p) = parent
                && self.db.get(p).is_some_and(|c| !c.externals)
                && let Some(c) = self.db.get_mut(id)
            {
                c.anchor = Some(p);
            }
            let outgoing = g.edges().iter().any(|e| e.v == id);
            if self.db.get(id).is_some_and(|c| c.externals)
                && outgoing
                && self.in_extractable_cluster(g, child, id)
                && let Some(safe) = self.safe_anchor(g, id, g.parent(child))
                && let Some(c) = self.db.get_mut(id)
            {
                c.anchor = Some(safe);
            }
        }
        for e in g.edges() {
            if self.db.get(e.v).is_none() && self.db.get(e.w).is_none() {
                continue;
            }
            let Some(mut label) = g.edge(&self.ids, e.v, e.w, e.name).cloned() else {
                continue;
            };
            let v = self.anchor(e.v)?;
            let w = self.anchor(e.w)?;
            g.remove_edge(e);
            let external = |db: &mut Db, of: Id| match g.parent(of).and_then(|p| db.get_mut(p)) {
                Some(c) => {
                    c.externals = true;
                    Ok(())
                }
                None => Err(error(
                    "an edge's flow has no parent flow (Mermaid 12: Cannot set properties of undefined)",
                )),
            };
            if v != e.v {
                external(&mut self.db, v)?;
                label.from_cluster = Some(e.v);
            }
            if w != e.w {
                external(&mut self.db, w)?;
                label.to_cluster = Some(e.w);
            }
            g.set_edge(&self.ids, v, w, e.name, label);
        }
        self.extract(sub, 0);
        Ok(())
    }

    /// `extractor`: each cluster with children and no edge to the outside becomes a node
    /// holding a graph of its own (`copy`).
    fn extract(&mut self, sub: &mut Sub, depth: usize) {
        if depth > 10 {
            return;
        }
        let nodes = sub.g.nodes();
        if nodes.iter().all(|&v| sub.g.children(Some(v)).is_empty()) {
            return;
        }
        for &node in &nodes {
            let Some(c) = self.db.get(node) else { continue };
            if c.externals || sub.g.children(Some(node)).is_empty() {
                continue;
            }
            let data = c.data;
            let mut dir = if sub.rankdir == RankDir::TB {
                RankDir::LR
            } else {
                RankDir::TB
            };
            if let Some(d) = data
                .and_then(|i| self.nodes[i].dir.as_deref())
                .filter(|d| !d.is_empty())
            {
                dir = rankdir(d);
            }
            let mut graph = Sub::new(dir, 50.0, 50.0);
            self.copy(node, &mut sub.g, &mut graph.g, node, 0);
            sub.g.set_node(node, Label::Cluster(data, Box::new(graph)));
        }
        for v in sub.g.nodes() {
            if let Some(Label::Cluster(_, inner)) = sub.g.node_mut(v) {
                self.extract(inner, depth + 1);
            }
        }
    }

    /// `copy`: moves `cluster`'s children (and, below the root, `cluster` itself) from `g` to
    /// `to`, with the edges inside `root`.
    fn copy(&self, cluster: Id, g: &mut G, to: &mut G, root: Id, depth: usize) {
        let mut nodes = g.children(Some(cluster));
        if cluster != root {
            nodes.push(cluster);
        }
        for node in nodes {
            if !g.children(Some(node)).is_empty() && depth < 64 {
                self.copy(node, g, to, root, depth + 1);
            } else {
                let data = g.node_mut(node).map(std::mem::take).unwrap_or_default();
                to.set_node(node, data);
                let parent = g.parent(node);
                if parent != Some(root) {
                    to.set_parent(node, parent);
                }
                if cluster != root && node != cluster {
                    to.set_parent(node, Some(cluster));
                }
                // `graph.edges(node)` is every edge of the graph.
                for e in g.edges() {
                    if self.edge_in_cluster(e, root)
                        && let Some(l) = g.edge(&self.ids, e.v, e.w, e.name)
                    {
                        to.ensure_node(e.v);
                        to.ensure_node(e.w);
                        to.set_edge(&self.ids, e.v, e.w, e.name, l.clone());
                    }
                }
            }
            g.remove_node(node);
        }
    }

    /// `sortNodesByHierarchy`.
    fn by_hierarchy(g: &G) -> Vec<Id> {
        // `sorter`: the nodes, then each one's sorted children.
        fn sorter(g: &G, nodes: Vec<Id>, depth: usize) -> Vec<Id> {
            if nodes.is_empty() || depth > 64 {
                return Vec::new();
            }
            let mut out = nodes.clone();
            for n in nodes {
                out.extend(sorter(g, g.children(Some(n)), depth + 1));
            }
            out
        }
        sorter(g, g.children(None), 0)
    }

    /// `insertNode`: the shape of data node `i`, in an `<a>` when it links somewhere, and
    /// its outline.
    fn draw_node(&mut self, i: usize, dir: RankDir) -> Result<(El, Option<Intersect>), Diagnostic> {
        let d = &self.nodes[i];
        let mut n = N::of(d);
        if i >= self.helpers {
            n.width = Some(10.0);
            n.height = Some(10.0);
            n.padding = Some(0.0);
        }
        n.dir = Some(rankdir_name(dir).to_owned());
        let mut ctx = shapes::Ctx {
            family: self.family,
            measurer: self.measurer,
            marked: &mut self.marked,
            look: self.look,
            wrapping_width: self.config.wrapping_width,
        };
        let mut el = shapes::draw(&mut ctx, &mut n).map_err(|s| {
            error(format!(
                "No such shape: {s}. Please check your syntax. (Mermaid 12 fails on it)"
            ))
        })?;
        let intersect = n.intersect;
        if let Some(t) = &d.tooltip {
            el.set("title", t.clone());
        }
        if let Some(link) = &d.link {
            let mut a = El::g("").attr("href", link.clone());
            if let Some(t) = d.link_target.as_ref().filter(|t| !t.is_empty()) {
                a.set("target", t.clone());
            }
            a.set("data-look", self.look);
            a.children.push(el);
            return Ok((a, intersect));
        }
        el.set("data-look", self.look);
        Ok((el, intersect))
    }

    /// `insertEdgeLabel`: an edge's `g.edgeLabel` and its size.
    fn edge_label(&mut self, e: &ELabel) -> (El, f64, f64) {
        let d = &self.edges[e.data];
        let markdown = d.label_type == LabelType::Markdown;
        let html = label::create_text(&e.label, markdown, &mut self.marked);
        let l = label::layout(&html, 16.0, 200.0, 0.0, self.family, self.measurer);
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

    /// `flowGroup` (`createContainerGroup`): a flow's frame and title at `b`, its painted box
    /// and its `diff`.
    fn flow_group(&mut self, i: usize, b: Bounds) -> (El, Bounds, f64) {
        let d = &self.nodes[i];
        let node = N::of(d);
        let (label_styles, _) = shapes::styles(&node);
        let own = d.dom_id.clone().unwrap_or_else(|| d.id.clone());
        let mut el = El::g(format!("cluster flow-cluster {}", d.css_classes))
            .attr("id", own)
            .attr("data-look", self.look);
        if let Some(c) = d.color_index {
            el.set("data-color-id", format!("color-{}", c % 12));
        }
        let mut label_el = El::g("cluster-label");
        let (mut bw, mut bh) = (0.0, 0.0);
        let has_label = !d.label.trim().is_empty();
        if has_label {
            let markdown = d.label_type == LabelType::Markdown;
            let wrap = if markdown { b.width } else { f64::INFINITY };
            let html = label::create_text(&d.label, markdown, &mut self.marked);
            let l = label::layout(&html, 16.0, wrap, 0.0, self.family, self.measurer);
            (bw, bh) = (l.width, l.height);
            label_el
                .children
                .push(El::new(Kind::Text(Box::new(Text { html, label: l })), ""));
        }
        let _ = bh;
        let padding = d.padding;
        let width = if b.width <= bw + padding {
            bw + padding
        } else {
            b.width
        };
        let diff = if b.width <= bw + padding {
            (width - b.width) / 2.0 - padding
        } else {
            -padding
        };
        let height = b.height;
        let (x, y) = (b.x - width / 2.0, b.y - height / 2.0);
        let rect = El::new(
            Kind::Rect {
                x,
                y,
                w: width,
                h: height,
            },
            "",
        )
        .attr("rx", "10")
        .attr("ry", "10")
        .attr("fill", "none")
        .attr("stroke-width", "0.75px");
        let (_, _, rw, rh) = rect.bbox_size();
        el.children.push(rect);
        if has_label {
            label_el.at = Some((b.x - bw / 2.0, b.y - b.height / 2.0));
            if !label_styles.is_empty() {
                label_el.set("span-style", label_styles);
            }
        }
        el.children.push(label_el);
        (
            el,
            Bounds {
                x: b.x,
                y: b.y,
                width: rw,
                height: rh,
            },
            diff,
        )
    }

    /// `renderDagreSubgraph` (and the top level's measure, layout and paint): the graph's
    /// `g.root` and its cluster's `diff`.
    fn run(
        &mut self,
        sub: &mut Sub,
        cluster: Option<(Id, Option<usize>)>,
    ) -> Result<(El, f64), Diagnostic> {
        let top = cluster.is_none();
        let ids = sub.g.nodes();
        if let Some((c, data)) = cluster
            && !ids.is_empty()
        {
            // `JSON.parse(JSON.stringify(parentCluster.clusterData))`.
            let Some(data) = data else {
                return Err(error(
                    "a flow without data cannot be drawn (Mermaid 12: JSON.parse fails)",
                ));
            };
            sub.g.set_node(c, Label::Data(data));
            for &v in &ids {
                if sub.g.parent(v).is_none() {
                    sub.g.set_parent(v, Some(c));
                }
            }
        }
        // Measure.
        let mut placed: HashMap<Id, Placed> = HashMap::new();
        let mut order: Vec<Id> = Vec::new();
        for &v in &ids {
            if self.budget == 0 {
                return Err(Diagnostic::error(
                    "NODE_LIMIT",
                    "the diagram is too large to draw",
                    Range::default(),
                ));
            }
            self.budget -= 1;
            let label = sub.g.node_mut(v).map(std::mem::take).unwrap_or_default();
            match label {
                Label::Cluster(data, mut inner) => {
                    inner.nodesep = sub.nodesep;
                    inner.ranksep = sub.ranksep + 25.0;
                    let (el, diff) = self.run(&mut inner, Some((v, data)))?;
                    let (_, _, w, h) = el.bbox_size();
                    if let Some(n) = sub.g.node_mut(v) {
                        *n = Label::Cluster(data, inner);
                    }
                    placed.insert(
                        v,
                        Placed {
                            el: Some(el),
                            intersect: None,
                            w,
                            h,
                            diff,
                            cluster_node: true,
                        },
                    );
                    order.push(v);
                }
                other => {
                    let leaf = sub.g.children(Some(v)).is_empty();
                    let data = match other {
                        Label::Data(i) => Some(i),
                        _ => None,
                    };
                    if let Some(n) = sub.g.node_mut(v) {
                        *n = other;
                    }
                    if !leaf {
                        // A cluster: painted after the layout.
                        continue;
                    }
                    let Some(i) = data else {
                        return Err(error(format!(
                            "'{}' has no data (Mermaid 12: Cannot read properties of undefined (reading 'shape'))",
                            self.name(v)
                        )));
                    };
                    let (el, intersect) = self.draw_node(i, sub.rankdir)?;
                    let (_, _, w, h) = el.bbox_size();
                    placed.insert(
                        v,
                        Placed {
                            el: Some(el),
                            intersect,
                            w,
                            h,
                            diff: 0.0,
                            cluster_node: false,
                        },
                    );
                    order.push(v);
                }
            }
        }
        let edges = sub.g.edges();
        let mut labels: Vec<(El, f64, f64)> = Vec::with_capacity(edges.len());
        let mut elabels: Vec<ELabel> = Vec::with_capacity(edges.len());
        for &e in &edges {
            if self.budget == 0 {
                return Err(Diagnostic::error(
                    "EDGE_LIMIT",
                    "the diagram is too large to draw",
                    Range::default(),
                ));
            }
            self.budget -= 1;
            let Some(l) = sub.g.edge(&self.ids, e.v, e.w, e.name).cloned() else {
                return Err(error("an edge vanished from the graph"));
            };
            labels.push(self.edge_label(&l));
            elabels.push(l);
        }
        // Layout.
        let nodes = sub.g.nodes();
        let inputs: Vec<NodeInput> = nodes
            .iter()
            .map(|&v| {
                let (w, h) = placed.get(&v).map_or((0.0, 0.0), |p| (p.w, p.h));
                NodeInput {
                    id: self.name(v).to_owned(),
                    width: w,
                    height: h,
                    parent: sub.g.parent(v).map(|p| self.name(p).to_owned()),
                }
            })
            .collect();
        let edge_inputs: Vec<EdgeInput> = edges
            .iter()
            .zip(&labels)
            .zip(&elabels)
            .map(|((e, l), el)| {
                let mut input = EdgeInput::new(
                    self.name(e.v),
                    self.name(e.w),
                    e.name.map(|n| self.name(n).to_owned()),
                );
                input.width = l.1;
                input.height = l.2;
                let minlen = self.edges[el.data].minlen.unwrap_or(1.0);
                input.minlen = if minlen.is_finite() && minlen >= 0.0 {
                    minlen.min(f64::from(u32::MAX)) as u32
                } else {
                    1
                };
                input.labelpos = LabelPos::C;
                input
            })
            .collect();
        let config = Config {
            rankdir: sub.rankdir,
            nodesep: sub.nodesep,
            ranksep: sub.ranksep,
            edgesep: 20.0,
            marginx: 8.0,
            marginy: 8.0,
        };
        let out = dagre::layout(&config, &inputs, &edge_inputs).map_err(|e| {
            error(format!(
                "dagre cannot lay the diagram out ({e}; Mermaid 12 fails on it)"
            ))
        })?;
        let nan = Point {
            x: f64::NAN,
            y: f64::NAN,
        };
        let mut boxes: HashMap<Id, Bounds> = HashMap::new();
        for (k, &v) in nodes.iter().enumerate() {
            let p = out.nodes.get(k).copied().unwrap_or(nan);
            let (w, h) = out.sizes.get(k).copied().unwrap_or((0.0, 0.0));
            boxes.insert(
                v,
                Bounds {
                    x: p.x,
                    y: p.y,
                    width: w,
                    height: h,
                },
            );
        }
        // Paint the nodes.
        let mut clusters = El::g("clusters");
        let mut intersects: HashMap<Id, Intersect> = HashMap::new();
        for v in Self::by_hierarchy(&sub.g) {
            let label = sub.g.node(v).cloned().unwrap_or_default();
            let b = boxes.get(&v).copied().unwrap_or(Bounds {
                x: f64::NAN,
                y: f64::NAN,
                width: 0.0,
                height: 0.0,
            });
            match label {
                Label::Undefined => {
                    if !top {
                        return Err(error(format!(
                            "'{}' has no data (Mermaid 12: Cannot read properties of undefined)",
                            self.name(v)
                        )));
                    }
                }
                Label::Cluster(..) => {
                    if !top && let Some(c) = self.db.get_mut(v) {
                        c.node = Some(b);
                    }
                    if let Some(p) = placed.get_mut(&v)
                        && let Some(el) = &mut p.el
                    {
                        el.at = Some((b.x + p.diff - p.w / 2.0, b.y - p.h / 2.0 - 8.0));
                    }
                }
                Label::Data(i) => {
                    let has_children = !sub.g.children(Some(v)).is_empty();
                    if has_children && (!top || self.nodes[i].is_group) {
                        if self.nodes[i].shape != "flowGroup" {
                            return Err(error(format!(
                                "No such cluster shape: {} (Mermaid 12 fails on it)",
                                self.nodes[i].shape
                            )));
                        }
                        let (el, painted, diff) = self.flow_group(i, b);
                        clusters.children.push(el);
                        boxes.insert(v, painted);
                        intersects.insert(v, Intersect::Rect);
                        match self.db.get_mut(v) {
                            Some(c) => c.node = Some(painted),
                            None => {
                                return Err(error(format!(
                                    "flow '{}' is not a cluster (Mermaid 12 fails on it)",
                                    self.name(v)
                                )));
                            }
                        }
                        if let Some(p) = placed.get_mut(&v) {
                            p.diff = diff;
                        } else {
                            placed.insert(
                                v,
                                Placed {
                                    el: None,
                                    intersect: Some(Intersect::Rect),
                                    w: painted.width,
                                    h: painted.height,
                                    diff,
                                    cluster_node: false,
                                },
                            );
                        }
                    } else if let Some(p) = placed.get_mut(&v)
                        && let Some(el) = &mut p.el
                    {
                        el.at = Some((b.x, b.y));
                    } else {
                        return Err(error(format!(
                            "'{}' was not drawn (Mermaid 12: Cannot read properties of undefined)",
                            self.name(v)
                        )));
                    }
                }
            }
        }
        // Paint the edges.
        let mut edge_paths = El::g("edgePaths");
        let mut edge_labels = El::g("edgeLabels");
        for (k, (e, ((mut lab, _, _), el))) in edges
            .iter()
            .zip(labels.into_iter().zip(elabels))
            .enumerate()
        {
            let d = &self.edges[el.data];
            let routed = out.edges.get(k).cloned().unwrap_or_default();
            if routed.points.is_empty() {
                return Err(error(format!(
                    "edge '{}' has no route (Mermaid 12 fails on it)",
                    el.id
                )));
            }
            let (start, end) = if top {
                (self.ids.get(&d.start), self.ids.get(&d.end))
            } else {
                (Some(e.v), Some(e.w))
            };
            let end_of = |id: Option<Id>| -> Result<Option<(Bounds, Intersect)>, Diagnostic> {
                let Some(id) = id.filter(|&id| sub.g.has_node(id)) else {
                    // The data node, which the layout did not place.
                    return Ok(None);
                };
                match sub.g.node(id) {
                    Some(Label::Undefined) | None if !top => Err(error(
                        "an edge ends at a node without data (Mermaid 12: Cannot read properties of undefined (reading 'intersect'))",
                    )),
                    Some(Label::Cluster(..)) | Some(Label::Undefined) | None => Ok(None),
                    Some(Label::Data(_)) => {
                        let Some(b) = boxes.get(&id).copied() else {
                            return Ok(None);
                        };
                        let isect = intersects
                            .get(&id)
                            .cloned()
                            .or_else(|| placed.get(&id).and_then(|p| p.intersect.clone()));
                        let b = match placed.get(&id) {
                            Some(p) if !p.cluster_node && p.el.is_some() => Bounds {
                                width: p.w,
                                height: p.h,
                                ..b
                            },
                            _ => b,
                        };
                        Ok(isect.map(|i| (b, i)))
                    }
                }
            };
            let tail = end_of(start)?;
            let head = end_of(end)?;
            let cluster_box = |c: Option<Id>| -> Result<Option<Bounds>, Diagnostic> {
                match c {
                    None => Ok(None),
                    Some(c) => self.db.get(c).and_then(|c| c.node).map(Some).ok_or_else(|| {
                        error(
                            "an edge's flow was not drawn (Mermaid 12: Cannot read properties of undefined)",
                        )
                    }),
                }
            };
            let from_cluster = cluster_box(el.from_cluster)?;
            let to_cluster = cluster_box(el.to_cluster)?;
            let input = EdgeIn {
                points: &routed.points,
                label: routed.label.unwrap_or(nan),
                arrow_start: &el.arrow_start,
                arrow_end: &el.arrow_end,
                from_cluster,
                to_cluster,
                default_curve: &self.config.curve,
                data: d,
                look: self.look,
            };
            let (t, h) = (end_ref(tail.as_ref()), end_ref(head.as_ref()));
            let drawn = if let (Some(t), Some(h)) = (t, h) {
                edges::draw(&input, Some(t), Some(h), self.id, &scene::path_length)
            } else {
                edges::draw(&input, None, None, self.id, &scene::path_length)
            };
            let mut path = El::new(Kind::Path(drawn.d.clone()), drawn.class.clone())
                .attr("id", format!("{}-{}", self.id, el.id))
                .attr("style", drawn.style.clone())
                .attr("data-edge", "true")
                .attr("data-et", "edge")
                .attr("data-id", el.id.clone())
                .attr("data-points", points_json(&drawn.points))
                .attr("data-look", self.look);
            for (attr, m) in [
                ("marker-start", &drawn.markers[0]),
                ("marker-end", &drawn.markers[1]),
            ] {
                if let Some(m) = m {
                    path.set(attr, format!("url(#{})", m.id));
                    if !self.markers.contains(m) {
                        self.markers.push(m.clone());
                    }
                }
            }
            edge_paths.children.push(path);
            if !el.label.is_empty() {
                lab.at = Some((drawn.label_at.x, drawn.label_at.y));
            }
            edge_labels.children.push(lab);
        }
        let mut nodes_el = El::g("nodes");
        for v in &order {
            if let Some(p) = placed.get_mut(v)
                && let Some(el) = p.el.take()
            {
                nodes_el.children.push(el);
            }
        }
        // `diff`: the last flow's.
        let mut diff = 0.0;
        for v in sub.g.nodes() {
            if let Some(Label::Data(i)) = sub.g.node(v)
                && self.nodes[*i].is_group
            {
                diff = placed.get(&v).map_or(f64::NAN, |p| p.diff);
            }
        }
        if diff.is_nan() {
            diff = 0.0;
        }
        let mut root = El::g("root");
        root.children = vec![clusters, edge_paths, edge_labels, nodes_el];
        Ok((root, diff))
    }
}

fn end_ref(x: Option<&(Bounds, Intersect)>) -> Option<End<'_>> {
    x.map(|(b, i)| End {
        bounds: *b,
        intersect: i,
    })
}

/// `data-points` as v12 writes it before encoding: the points as JSON.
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

/// `setParent`, which throws on a cycle.
fn set_parent(ctx: &mut Ctx<'_>, g: &mut G, v: Id, parent: Option<&str>) -> Result<(), Diagnostic> {
    let parent = parent.map(|p| ctx.ids.intern(p));
    let mut a = parent;
    let mut depth = 0;
    while let Some(p) = a {
        if p == v || depth > 10_000 {
            return Err(error(format!(
                "setting '{}' as a parent would create a cycle (Mermaid 12 fails on it)",
                ctx.ids.name(p)
            )));
        }
        a = g.parent(p);
        depth += 1;
    }
    g.set_parent(v, parent);
    Ok(())
}

/// `prepareLayoutForDagre`: the top graph, self loops split into two helper nodes and three
/// edges.
fn prepare(ctx: &mut Ctx<'_>, direction: &str) -> Result<Sub, Diagnostic> {
    let c = ctx.config;
    let mut top = Sub::new(
        rankdir(direction),
        shapes::or(c.node_spacing, 50.0),
        shapes::or(c.rank_spacing, 50.0),
    );
    for i in 0..ctx.helpers {
        let v = ctx.ids.intern(&ctx.nodes[i].id);
        top.g.set_node(v, Label::Data(i));
        if let Some(p) = ctx.nodes[i].parent_id.clone().filter(|p| !p.is_empty()) {
            set_parent(ctx, &mut top.g, v, Some(&p))?;
        }
    }
    let edges = ctx.edges;
    for (j, e) in edges.iter().enumerate() {
        let label = |id: String, label: String, start: &str, end: &str| ELabel {
            data: j,
            id,
            label,
            arrow_start: start.to_owned(),
            arrow_end: end.to_owned(),
            from_cluster: None,
            to_cluster: None,
        };
        let v = ctx.ids.intern(&e.start);
        if e.start == e.end {
            let x = &e.start;
            let Some(Label::Data(i)) = top.g.node(v).cloned() else {
                return Err(error(format!(
                    "'{x}' has no data (Mermaid 12: Cannot read properties of undefined (reading 'parentId'))"
                )));
            };
            let parent = ctx.nodes[i].parent_id.clone();
            let group = ctx.nodes[i].is_group;
            let mut hs = Vec::new();
            for k in 1..=2 {
                let h = format!("{x}---{x}---{k}");
                let hv = ctx.ids.intern(&h);
                ctx.nodes.push(NodeData {
                    id: h.clone(),
                    dom_id: Some(h),
                    parent_id: parent.clone(),
                    padding: 0.0,
                    shape: "labelRect".into(),
                    ..NodeData::default()
                });
                top.g.set_node(hv, Label::Data(ctx.nodes.len() - 1));
                set_parent(
                    ctx,
                    &mut top.g,
                    hv,
                    parent.as_deref().filter(|p| !p.is_empty()),
                )?;
                hs.push(hv);
            }
            let mut e1 = label(
                format!("{x}-cyclic-special-1"),
                String::new(),
                &e.arrow_type_start,
                "none",
            );
            let mid = label(
                format!("{x}-cyclic-special-mid"),
                e.label.clone(),
                "none",
                "none",
            );
            let mut e2 = label(
                format!("{x}-cyclic-special-2"),
                String::new(),
                "none",
                &e.arrow_type_end,
            );
            if group {
                e1.from_cluster = Some(v);
                e2.to_cluster = Some(v);
            }
            let names: Vec<Id> = (0..3)
                .map(|k| ctx.ids.intern(&format!("{x}-cyclic-special-{k}")))
                .collect();
            for (a, b, n, l) in [
                (v, hs[0], names[0], e1),
                (hs[0], hs[1], names[1], mid),
                (hs[1], v, names[2], e2),
            ] {
                top.g.ensure_node(a);
                top.g.ensure_node(b);
                top.g.set_edge(&ctx.ids, a, b, Some(n), l);
            }
        } else {
            let w = ctx.ids.intern(&e.end);
            let name = ctx.ids.intern(&e.id);
            top.g.ensure_node(v);
            top.g.ensure_node(w);
            top.g.set_edge(
                &ctx.ids,
                v,
                w,
                Some(name),
                label(
                    e.id.clone(),
                    e.label.clone(),
                    &e.arrow_type_start,
                    &e.arrow_type_end,
                ),
            );
        }
    }
    Ok(top)
}

/// Lays out a parsed diagram (`draw`) with diagram id `id`, its labels measured with
/// `measurer` in font `family`, in look `look`.
///
/// # Errors
///
/// A diagnostic where Mermaid 12 fails to draw the diagram (an empty flow, a node without
/// data, a layout dagre cannot finish) or naiad's limits stop it.
pub fn layout(
    model: &AgentflowModel,
    config: &AgentflowConfig,
    measurer: &dyn Measurer,
    family: &str,
    look: &str,
    id: &str,
) -> Result<AgentflowLayout, Diagnostic> {
    let data = &model.data;
    if data.nodes.iter().any(|n| n.id.is_empty()) {
        return Err(error(
            "a node with an empty name cannot be drawn (Mermaid 12 fails on it)",
        ));
    }
    // `render`: every node's DOM id gets the diagram id.
    let nodes: Vec<NodeData> = data
        .nodes
        .iter()
        .map(|n| {
            let own = n
                .dom_id
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(&n.id);
            NodeData {
                dom_id: Some(format!("{id}-{own}")),
                ..n.clone()
            }
        })
        .collect();
    let mut ctx = Ctx {
        helpers: nodes.len(),
        nodes,
        edges: &data.edges,
        ids: Ids::default(),
        db: Db::default(),
        descendants: HashMap::new(),
        family,
        measurer,
        marked: Marked::default(),
        config,
        look,
        id,
        budget: DRAW_LIMIT,
        markers: Vec::new(),
    };
    let mut top = prepare(&mut ctx, &model.direction)?;
    ctx.adjust(&mut top)?;
    let (root, _) = ctx.run(&mut top, None)?;
    let (x, y, w, h) = root.bbox_size();
    let title = (!model.title.is_empty())
        .then(|| (x + w / 2.0, -config.title_top_margin, model.title.clone()));
    let pad = config.diagram_padding;
    let view_box = (x - pad, y - pad, w + pad * 2.0, h + pad * 2.0);
    Ok(AgentflowLayout {
        root,
        view_box,
        title,
        markers: ctx.markers,
        use_max_width: config.use_max_width,
    })
}
