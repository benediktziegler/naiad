// Ported from @mermaid-js/diagram-sankey 13.0.0-alpha.1, `src/layout/d3-sankey.ts`, which
// re-implements d3-sankey 0.12.3's `sankey` layout and its aligns step for step.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// d3-sankey: Copyright 2015 Mike Bostock. BSD 3-Clause License (see THIRD_PARTY_NOTICES).

//! d3-sankey's layout over nodes by index. As upstream: the flows are scaled by a power of two
//! that brings the largest into [1, 2) (so huge or tiny values lay out alike), the longest
//! paths are found in one pass in topological order, and a graph without layers puts every
//! node at `x0`. Sorts are stable and never panic on NaN positions.

use std::cmp::Ordering;

use naiad_core::jsnum;

use crate::config::Alignment;

/// d3-sankey's options for one layout.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// A node's width.
    pub node_width: f64,
    /// The gap between nodes in a column.
    pub node_padding: f64,
    /// How nodes are placed in columns.
    pub align: Alignment,
    /// The extent: left.
    pub x0: f64,
    /// Top.
    pub y0: f64,
    /// Right.
    pub x1: f64,
    /// Bottom.
    pub y1: f64,
}

/// Relaxation passes (`iterations`).
const ITERATIONS: usize = 6;
/// Each pass moves a node `alpha = decay^i` of the way to its ideal place.
const DECAY: f64 = 0.99;
/// A collision pushes a node only when it overlaps by more than this, in px.
const COLLISION: f64 = 1e-6;

/// A laid-out node.
#[derive(Debug, Clone, Default)]
pub struct SNode {
    /// Its out-links (link indexes), in d3's order.
    pub source_links: Vec<usize>,
    /// Its in-links.
    pub target_links: Vec<usize>,
    /// The larger of its in- and out-flow (scaled).
    pub value: f64,
    /// Its longest path from a source.
    pub depth: usize,
    /// Its longest path to a sink.
    pub height: usize,
    /// Its column.
    pub layer: usize,
    /// Left.
    pub x0: f64,
    /// Right.
    pub x1: f64,
    /// Top.
    pub y0: f64,
    /// Bottom.
    pub y1: f64,
}

/// A laid-out link.
#[derive(Debug, Clone)]
pub struct SLink {
    /// Its index.
    pub index: usize,
    /// The source node.
    pub source: usize,
    /// The target node.
    pub target: usize,
    /// The flow (scaled).
    pub value: f64,
    /// Its breadth.
    pub width: f64,
    /// Its centre at the source.
    pub y0: f64,
    /// Its centre at the target.
    pub y1: f64,
}

/// The layout.
#[derive(Debug, Clone)]
pub struct Graph {
    /// The nodes by index.
    pub nodes: Vec<SNode>,
    /// The links by index.
    pub links: Vec<SLink>,
    /// The factor the flows were scaled by.
    pub scale: f64,
}

/// d3-array's `sum`: skips 0 and NaN.
fn sum(values: impl Iterator<Item = f64>) -> f64 {
    let mut s = 0.0;
    for v in values {
        if v != 0.0 && !v.is_nan() {
            s += v;
        }
    }
    s
}

/// d3-array's `min` over numbers: skips NaN; `None` when nothing is left.
fn min(values: impl Iterator<Item = f64>) -> Option<f64> {
    let mut m: Option<f64> = None;
    for v in values {
        if !v.is_nan() && m.is_none_or(|m| m > v) {
            m = Some(v);
        }
    }
    m
}

/// The power of two that brings the largest flow into [1, 2) (1 when every flow is 0).
fn flow_scale(flows: impl Iterator<Item = f64>) -> f64 {
    let mut top = 0.0;
    for f in flows {
        if f > top {
            top = f;
        }
    }
    // Also catches NaN, which no comparison passes.
    if top.partial_cmp(&0.0) != Some(Ordering::Greater) || !top.is_finite() {
        return 1.0;
    }
    let e = jsnum::min(1023.0, jsnum::max(-1022.0, top.log2().floor()));
    2f64.powi(-(e as i32))
}

/// Sorts `v` stably, cheaply when it is nearly sorted (one node moved): an insertion sort
/// with a budget of moves, else a merge sort. Both give the same order for a total order.
fn sort_links(v: &mut [usize], mut compare: impl FnMut(usize, usize) -> Ordering) {
    let n = v.len();
    if n < 2 {
        return;
    }
    // The order before the first move, taken only when something moves.
    let mut original: Option<Vec<usize>> = None;
    let mut budget = 8 * n + 64;
    for i in 1..n {
        let item = v[i];
        let mut j = i;
        while j > 0 && compare(item, v[j - 1]) == Ordering::Less {
            let original = original.get_or_insert_with(|| v.to_vec());
            v[j] = v[j - 1];
            j -= 1;
            if budget == 0 {
                v.copy_from_slice(original);
                jsnum::sort_by(v, |&a, &b| compare(a, b));
                return;
            }
            budget -= 1;
        }
        v[j] = item;
    }
}

struct Layout<'a> {
    nodes: Vec<SNode>,
    links: Vec<SLink>,
    o: &'a Options,
    py: f64,
}

impl Layout<'_> {
    /// `ascendingTargetBreadth`: by the target's top, then by index.
    fn sort_by_target(&self, list: &mut [usize]) {
        let (nodes, links) = (&self.nodes, &self.links);
        sort_links(list, |a, b| {
            let (la, lb) = (&links[a], &links[b]);
            jsnum::cmp(nodes[la.target].y0 - nodes[lb.target].y0)
                .then_with(|| jsnum::cmp(la.index as f64 - lb.index as f64))
        });
    }

    /// `ascendingSourceBreadth`: by the source's top, then by index.
    fn sort_by_source(&self, list: &mut [usize]) {
        let (nodes, links) = (&self.nodes, &self.links);
        sort_links(list, |a, b| {
            let (la, lb) = (&links[a], &links[b]);
            jsnum::cmp(nodes[la.source].y0 - nodes[lb.source].y0)
                .then_with(|| jsnum::cmp(la.index as f64 - lb.index as f64))
        });
    }

    fn sort_source_links(&mut self, n: usize) {
        let mut list = std::mem::take(&mut self.nodes[n].source_links);
        self.sort_by_target(&mut list);
        self.nodes[n].source_links = list;
    }

    fn sort_target_links(&mut self, n: usize) {
        let mut list = std::mem::take(&mut self.nodes[n].target_links);
        self.sort_by_source(&mut list);
        self.nodes[n].target_links = list;
    }

    /// computeNodeDepths and computeNodeHeights: each node's longest path along `next`, in one
    /// pass in topological order. A cycle (a parse error before any layout) leaves 0s.
    fn longest_paths(&self, forward: bool) -> Vec<usize> {
        let n = self.nodes.len();
        let after: Vec<Vec<usize>> = self
            .nodes
            .iter()
            .map(|node| {
                if forward {
                    node.source_links
                        .iter()
                        .map(|&l| self.links[l].target)
                        .collect()
                } else {
                    node.target_links
                        .iter()
                        .map(|&l| self.links[l].source)
                        .collect()
                }
            })
            .collect();
        let mut waiting = vec![0usize; n];
        for targets in &after {
            for &t in targets {
                waiting[t] += 1;
            }
        }
        let mut x = vec![0usize; n];
        let mut queue: Vec<usize> = (0..n).filter(|&i| waiting[i] == 0).collect();
        let mut k = 0;
        while k < queue.len() {
            let node = queue[k];
            k += 1;
            for &t in &after[node] {
                x[t] = x[t].max(x[node] + 1);
                waiting[t] -= 1;
                if waiting[t] == 0 {
                    queue.push(t);
                }
            }
        }
        x
    }

    /// `align.js`.
    fn align(&self, node: &SNode, n: usize) -> f64 {
        match self.o.align {
            Alignment::Left => node.depth as f64,
            Alignment::Right => n as f64 - 1.0 - node.height as f64,
            Alignment::Justify => {
                if node.source_links.is_empty() {
                    n as f64 - 1.0
                } else {
                    node.depth as f64
                }
            }
            Alignment::Center => {
                if !node.target_links.is_empty() {
                    node.depth as f64
                } else if !node.source_links.is_empty() {
                    min(node
                        .source_links
                        .iter()
                        .map(|&l| self.nodes[self.links[l].target].depth as f64))
                    .unwrap_or(f64::NAN)
                        - 1.0
                } else {
                    0.0
                }
            }
        }
    }

    /// computeNodeLayers.
    fn layers(&mut self) -> Vec<Vec<usize>> {
        let layers = self.nodes.iter().map(|n| n.depth).max().unwrap_or(0) + 1;
        // d3 divides by 0 for a single layer; every node is then in layer 0, at x0.
        let kx = if layers > 1 {
            (self.o.x1 - self.o.x0 - self.o.node_width) / (layers - 1) as f64
        } else {
            0.0
        };
        let mut columns: Vec<Vec<usize>> = vec![Vec::new(); layers];
        for i in 0..self.nodes.len() {
            let a = self.align(&self.nodes[i], layers).floor();
            // `Math.max(0, Math.min(layers - 1, a))`; the aligns give whole numbers.
            let layer = if a.is_nan() || a < 0.0 {
                0
            } else {
                (a as usize).min(layers - 1)
            };
            let node = &mut self.nodes[i];
            node.layer = layer;
            node.x0 = self.o.x0 + layer as f64 * kx;
            node.x1 = node.x0 + self.o.node_width;
            columns[layer].push(i);
        }
        columns
    }

    /// reorderLinks.
    fn reorder_links(&mut self, column: &[usize]) {
        for &n in column {
            self.sort_source_links(n);
            self.sort_target_links(n);
        }
    }

    /// reorderNodeLinks.
    fn reorder_node_links(&mut self, n: usize) {
        // Sorting another node's lists never changes this node's (there are no self links).
        for k in 0..self.nodes[n].target_links.len() {
            let s = self.links[self.nodes[n].target_links[k]].source;
            self.sort_source_links(s);
        }
        for k in 0..self.nodes[n].source_links.len() {
            let t = self.links[self.nodes[n].source_links[k]].target;
            self.sort_target_links(t);
        }
    }

    /// initializeNodeBreadths.
    fn initialize_breadths(&mut self, columns: &[Vec<usize>]) {
        let (py, y0, y1) = (self.py, self.o.y0, self.o.y1);
        let least = min(columns.iter().map(|c| {
            (y1 - y0 - (c.len() as f64 - 1.0) * py) / sum(c.iter().map(|&n| self.nodes[n].value))
        }));
        let ky = match least {
            Some(l) if l < f64::INFINITY => l,
            _ => 0.0,
        };
        for column in columns {
            let mut y = y0;
            for &n in column {
                let node = &mut self.nodes[n];
                node.y0 = y;
                node.y1 = y + node.value * ky;
                y = node.y1 + py;
                let out = node.source_links.clone();
                for l in out {
                    self.links[l].width = self.links[l].value * ky;
                }
            }
            let y = (y1 - y + py) / (column.len() as f64 + 1.0);
            for (i, &n) in column.iter().enumerate() {
                let node = &mut self.nodes[n];
                node.y0 += y * (i as f64 + 1.0);
                node.y1 += y * (i as f64 + 1.0);
            }
            self.reorder_links(column);
        }
    }

    /// targetTop: the `target.y0` that makes the link from `source` ideal.
    fn target_top(&self, source: usize, target: usize) -> f64 {
        let s = &self.nodes[source];
        let mut y = s.y0 - (s.source_links.len() as f64 - 1.0) * self.py / 2.0;
        for &l in &s.source_links {
            let link = &self.links[l];
            if link.target == target {
                break;
            }
            y += link.width + self.py;
        }
        for &l in &self.nodes[target].target_links {
            let link = &self.links[l];
            if link.source == source {
                break;
            }
            y -= link.width;
        }
        y
    }

    /// sourceTop: the `source.y0` that makes the link to `target` ideal.
    fn source_top(&self, source: usize, target: usize) -> f64 {
        let t = &self.nodes[target];
        let mut y = t.y0 - (t.target_links.len() as f64 - 1.0) * self.py / 2.0;
        for &l in &t.target_links {
            let link = &self.links[l];
            if link.source == source {
                break;
            }
            y += link.width + self.py;
        }
        for &l in &self.nodes[source].source_links {
            let link = &self.links[l];
            if link.target == target {
                break;
            }
            y -= link.width;
        }
        y
    }

    /// resolveCollisionsTopToBottom: pushes overlapping nodes down.
    fn top_to_bottom(&mut self, column: &[usize], top: f64, from: usize, alpha: f64) {
        let mut y = top;
        for &n in &column[from.min(column.len())..] {
            let node = &mut self.nodes[n];
            let d = (y - node.y0) * alpha;
            if d > COLLISION {
                node.y0 += d;
                node.y1 += d;
            }
            y = node.y1 + self.py;
        }
    }

    /// resolveCollisionsBottomToTop: pushes overlapping nodes up, from `column[..=from]` down.
    fn bottom_to_top(&mut self, column: &[usize], bottom: f64, from: Option<usize>, alpha: f64) {
        let Some(from) = from else { return };
        let mut y = bottom;
        for &n in column[..=from.min(column.len().saturating_sub(1))]
            .iter()
            .rev()
        {
            let node = &mut self.nodes[n];
            let d = (node.y1 - y) * alpha;
            if d > COLLISION {
                node.y0 -= d;
                node.y1 -= d;
            }
            y = node.y0 - self.py;
        }
    }

    /// resolveCollisions, after the column is sorted by `y0`.
    fn resolve_collisions(&mut self, column: &mut [usize], alpha: f64) {
        if column.is_empty() {
            return;
        }
        let nodes = &self.nodes;
        jsnum::sort_by(column, |&a, &b| jsnum::cmp(nodes[a].y0 - nodes[b].y0));
        let i = column.len() >> 1;
        let subject = (self.nodes[column[i]].y0, self.nodes[column[i]].y1);
        self.bottom_to_top(column, subject.0 - self.py, i.checked_sub(1), alpha);
        self.top_to_bottom(column, subject.1 + self.py, i + 1, alpha);
        self.bottom_to_top(column, self.o.y1, column.len().checked_sub(1), alpha);
        self.top_to_bottom(column, self.o.y0, 0, alpha);
    }

    /// Moves `node` `alpha` of the way to the weighted ideal `y / w`, if it has a weight.
    fn relax(&mut self, n: usize, y: f64, w: f64, alpha: f64) {
        if w.partial_cmp(&0.0) != Some(Ordering::Greater) {
            return;
        }
        let node = &mut self.nodes[n];
        let d = (y / w - node.y0) * alpha;
        node.y0 += d;
        node.y1 += d;
        self.reorder_node_links(n);
    }

    /// relaxLeftToRight: each node toward its incoming links.
    fn relax_left_to_right(&mut self, columns: &mut [Vec<usize>], alpha: f64, beta: f64) {
        for column in columns.iter_mut().skip(1) {
            for &target in column.iter() {
                let (mut y, mut w) = (0.0, 0.0);
                let ins = self.nodes[target].target_links.clone();
                for l in ins {
                    let (source, flow) = (self.links[l].source, self.links[l].value);
                    let v =
                        flow * (self.nodes[target].layer as f64 - self.nodes[source].layer as f64);
                    y += self.target_top(source, target) * v;
                    w += v;
                }
                self.relax(target, y, w, alpha);
            }
            self.resolve_collisions(column, beta);
        }
    }

    /// relaxRightToLeft: each node toward its outgoing links.
    fn relax_right_to_left(&mut self, columns: &mut [Vec<usize>], alpha: f64, beta: f64) {
        for i in (0..columns.len().saturating_sub(1)).rev() {
            let column = columns[i].clone();
            for &source in &column {
                let (mut y, mut w) = (0.0, 0.0);
                let outs = self.nodes[source].source_links.clone();
                for l in outs {
                    let (target, flow) = (self.links[l].target, self.links[l].value);
                    let v =
                        flow * (self.nodes[target].layer as f64 - self.nodes[source].layer as f64);
                    y += self.source_top(source, target) * v;
                    w += v;
                }
                self.relax(source, y, w, alpha);
            }
            self.resolve_collisions(&mut columns[i], beta);
        }
    }

    /// computeLinkBreadths.
    fn link_breadths(&mut self) {
        for n in 0..self.nodes.len() {
            let mut ys = self.nodes[n].y0;
            let mut yt = ys;
            for &l in &self.nodes[n].source_links {
                let link = &mut self.links[l];
                link.y0 = ys + link.width / 2.0;
                ys += link.width;
            }
            for &l in &self.nodes[n].target_links {
                let link = &mut self.links[l];
                link.y1 = yt + link.width / 2.0;
                yt += link.width;
            }
        }
    }
}

/// Lays out `node_count` nodes and `links` between them (source, target, flow), as
/// d3-sankey 0.12.3's `sankey()` does.
pub fn d3_sankey(node_count: usize, links: &[(usize, usize, f64)], o: &Options) -> Graph {
    let scale = flow_scale(links.iter().map(|l| l.2));
    let mut nodes = vec![SNode::default(); node_count];
    let links: Vec<SLink> = links
        .iter()
        .enumerate()
        .map(|(index, &(source, target, flow))| {
            nodes[source].source_links.push(index);
            nodes[target].target_links.push(index);
            SLink {
                index,
                source,
                target,
                value: flow * scale,
                width: 0.0,
                y0: 0.0,
                y1: 0.0,
            }
        })
        .collect();
    if nodes.is_empty() {
        return Graph {
            nodes,
            links,
            scale,
        };
    }
    // computeNodeValues.
    for node in &mut nodes {
        node.value = jsnum::max(
            sum(node.source_links.iter().map(|&l| links[l].value)),
            sum(node.target_links.iter().map(|&l| links[l].value)),
        );
    }
    let mut g = Layout {
        nodes,
        links,
        o,
        py: 0.0,
    };
    let depth = g.longest_paths(true);
    let height = g.longest_paths(false);
    for (i, node) in g.nodes.iter_mut().enumerate() {
        node.depth = depth[i];
        node.height = height[i];
    }
    // computeNodeBreadths.
    let mut columns = g.layers();
    let widest = columns.iter().map(Vec::len).max().unwrap_or(0) as f64;
    let py = jsnum::min(o.node_padding, (o.y1 - o.y0) / (widest - 1.0));
    g.py = if py.is_nan() { o.node_padding } else { py };
    g.initialize_breadths(&columns);
    for i in 0..ITERATIONS {
        let alpha = DECAY.powf(i as f64);
        let beta = jsnum::max(1.0 - alpha, (i as f64 + 1.0) / ITERATIONS as f64);
        g.relax_right_to_left(&mut columns, alpha, beta);
        g.relax_left_to_right(&mut columns, alpha, beta);
    }
    g.link_breadths();
    Graph {
        nodes: g.nodes,
        links: g.links,
        scale,
    }
}
