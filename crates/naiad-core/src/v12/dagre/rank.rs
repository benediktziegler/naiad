// Ported from dagre-d3-es 7.0.14 (as Mermaid 12.3.0 bundles it), `src/dagre/rank/index.js`,
// `rank/util.js`, `rank/feasible-tree.js`, `rank/network-simplex.js` and `util.js`
// (`simplify`).
// dagre and graphlib: Copyright (c) 2012-2014 Chris Pettitt; dagre-d3-es: Copyright (c)
// 2022-2024 Thibaut Lassalle, David Newell, Alois Klink, Sidharth Vinod and dagre-es
// contributors. MIT License (see THIRD_PARTY_NOTICES).

//! Ranking with the network simplex algorithm (dagre's default ranker).

use std::collections::HashSet;

use super::graph::{Edge, Graph, Id, Ids};
use super::{Error, Layout, Work};

/// An edge of the simplified graph.
#[derive(Debug, Clone, Copy)]
struct Simple {
    weight: f64,
    minlen: i64,
}

/// A node of the tight tree.
#[derive(Debug, Clone, Copy, Default)]
struct TreeNode {
    low: i64,
    lim: i64,
    parent: Option<Id>,
}

type G = Graph<i64, Simple>;
type T = Graph<TreeNode, f64>;

/// `rank(asNonCompoundGraph(g))` with the network simplex ranker.
pub(crate) fn rank(l: &mut Layout) -> Result<(), Error> {
    let ids = &l.ids;
    // `simplify`: one edge per pair of nodes, weights summed, the largest minlen.
    let mut g: G = Graph::new(true, false, false);
    // asNonCompoundGraph: clusters are left out.
    for v in l.g.nodes() {
        if l.g.children(Some(v)).is_empty() {
            g.set_node(v, 0);
        }
    }
    for e in l.g.edges() {
        let label = l.edge(e);
        let prev = g.edge(ids, e.v, e.w, None).copied().unwrap_or(Simple {
            weight: 0.0,
            minlen: 1,
        });
        g.set_edge(
            ids,
            e.v,
            e.w,
            None,
            Simple {
                weight: prev.weight + label.weight,
                minlen: prev.minlen.max(label.minlen),
            },
        );
    }
    network_simplex(&mut g, ids, &mut Work::new(super::RANK_WORK_LIMIT))?;
    for v in g.nodes() {
        let r = rank_of(&g, v);
        l.node_mut(v).rank = Some(r);
    }
    Ok(())
}

fn rank_of(g: &G, v: Id) -> i64 {
    g.node(v).copied().unwrap_or(0)
}

fn set_rank(g: &mut G, v: Id, r: i64) {
    if let Some(n) = g.node_mut(v) {
        *n = r;
    }
}

fn simple(g: &G, ids: &Ids, e: Edge) -> Simple {
    *g.label(ids, e).expect("an edge of the graph")
}

/// `slack(g, e)`.
fn slack(g: &G, ids: &Ids, e: Edge) -> i64 {
    rank_of(g, e.w) - rank_of(g, e.v) - simple(g, ids, e).minlen
}

fn network_simplex(g: &mut G, ids: &Ids, work: &mut Work) -> Result<(), Error> {
    longest_path(g, ids);
    let mut t = feasible_tree(g, ids, work)?;
    init_low_lim(&mut t, ids);
    init_cut_values(&mut t, g, ids)?;
    let step = g.node_count() + g.edge_count();
    while let Some(e) = leave_edge(&t, ids) {
        work.spend(step)?;
        let f = enter_edge(&t, g, ids, e)?;
        exchange_edges(&mut t, g, ids, e, f)?;
    }
    Ok(())
}

/// `longestPath`: each node as low as its successors allow.
fn longest_path(g: &mut G, ids: &Ids) {
    let mut visited = HashSet::new();
    for source in g.sources() {
        if !visited.insert(source.number()) {
            continue;
        }
        // (node, its out-edges, next edge, the smallest rank so far)
        let mut frames: Vec<(Id, Vec<Edge>, usize, Option<i64>)> =
            vec![(source, g.out_edges(source), 0, None)];
        while let Some(top) = frames.last_mut() {
            if top.2 < top.1.len() {
                let e = top.1[top.2];
                if visited.insert(e.w.number()) {
                    let outs = g.out_edges(e.w);
                    frames.push((e.w, outs, 0, None));
                } else {
                    let r = rank_of(g, e.w) - simple(g, ids, e).minlen;
                    top.3 = Some(top.3.map_or(r, |m| m.min(r)));
                    top.2 += 1;
                }
                continue;
            }
            let (v, _, _, min) = frames.pop().expect("not empty");
            let r = min.unwrap_or(0);
            set_rank(g, v, r);
            if let Some(parent) = frames.last_mut() {
                let e = parent.1[parent.2];
                let r = r - simple(g, ids, e).minlen;
                parent.3 = Some(parent.3.map_or(r, |m| m.min(r)));
                parent.2 += 1;
            }
        }
    }
}

/// `feasibleTree`: a spanning tree of tight edges, shifting ranks to make more edges tight.
fn feasible_tree(g: &mut G, ids: &Ids, work: &mut Work) -> Result<T, Error> {
    let mut t: T = Graph::new(false, false, false);
    let Some(&start) = g.nodes().first() else {
        return Ok(t);
    };
    let size = g.node_count();
    let step = g.node_count() + g.edge_count();
    t.ensure_node(start);
    while tight_tree(&mut t, g, ids) < size {
        work.spend(step)?;
        let mut best: Option<(Edge, i64)> = None;
        for e in g.edges() {
            if t.has_node(e.v) != t.has_node(e.w) {
                let s = slack(g, ids, e);
                if best.is_none_or(|(_, b)| s < b) {
                    best = Some((e, s));
                }
            }
        }
        let (edge, s) = best.ok_or(Error::Disconnected)?;
        let delta = if t.has_node(edge.v) { s } else { -s };
        for v in t.nodes() {
            let r = rank_of(g, v) + delta;
            set_rank(g, v, r);
        }
    }
    Ok(t)
}

/// `tightTree`: grows `t` along tight edges; the number of its nodes.
fn tight_tree(t: &mut T, g: &G, ids: &Ids) -> usize {
    for root in t.nodes() {
        let mut frames: Vec<(Id, Vec<Edge>, usize)> = vec![(root, g.node_edges(root), 0)];
        while let Some(top) = frames.last_mut() {
            if top.2 >= top.1.len() {
                frames.pop();
                continue;
            }
            let v = top.0;
            let e = top.1[top.2];
            top.2 += 1;
            let w = if v == e.v { e.w } else { e.v };
            if !t.has_node(w) && slack(g, ids, e) == 0 {
                t.ensure_node(w);
                t.set_edge(ids, v, w, None, f64::NAN);
                frames.push((w, g.node_edges(w), 0));
            }
        }
    }
    t.node_count()
}

/// `initLowLimValues` from the tree's first node.
fn init_low_lim(t: &mut T, ids: &Ids) {
    let Some(&root) = t.nodes().first() else {
        return;
    };
    let mut visited = HashSet::new();
    let mut next_lim = 1;
    visited.insert(root.number());
    // (node, parent, neighbours, next neighbour, low)
    type Frame = (Id, Option<Id>, Vec<Id>, usize, i64);
    let mut frames: Vec<Frame> = vec![(root, None, t.neighbors(root), 0, next_lim)];
    while let Some(top) = frames.last_mut() {
        if top.3 < top.2.len() {
            let w = top.2[top.3];
            top.3 += 1;
            if visited.insert(w.number()) {
                let v = top.0;
                let ns = t.neighbors(w);
                frames.push((w, Some(v), ns, 0, next_lim));
            }
            continue;
        }
        let (v, parent, _, _, low) = frames.pop().expect("not empty");
        // `if (parent)`: an empty id reads as no parent.
        let parent = parent.filter(|&p| !ids.name(p).is_empty());
        if let Some(label) = t.node_mut(v) {
            label.low = low;
            label.lim = next_lim;
            label.parent = parent;
        }
        next_lim += 1;
    }
}

/// `initCutValues`.
fn init_cut_values(t: &mut T, g: &G, ids: &Ids) -> Result<(), Error> {
    let mut vs = t.dfs(&t.nodes(), true);
    vs.pop();
    for child in vs {
        let parent = tree_node(t, child).parent.ok_or(Error::Disconnected)?;
        let cut = calc_cut_value(t, g, ids, child, parent)?;
        let label = t
            .edge_mut(ids, child, parent, None)
            .ok_or(Error::Disconnected)?;
        *label = cut;
    }
    Ok(())
}

fn tree_node(t: &T, v: Id) -> TreeNode {
    t.node(v).copied().unwrap_or_default()
}

/// `calcCutValue`: the cut value of the tree edge from `child` to its parent.
fn calc_cut_value(t: &T, g: &G, ids: &Ids, child: Id, parent: Id) -> Result<f64, Error> {
    let mut child_is_tail = true;
    let graph_edge = match g.edge(ids, child, parent, None) {
        Some(e) => e,
        None => {
            child_is_tail = false;
            g.edge(ids, parent, child, None)
                .ok_or(Error::Disconnected)?
        }
    };
    let mut cut = graph_edge.weight;
    for e in g.node_edges(child) {
        let is_out = e.v == child;
        let other = if is_out { e.w } else { e.v };
        if other != parent {
            let points_to_head = is_out == child_is_tail;
            let w = simple(g, ids, e).weight;
            cut += if points_to_head { w } else { -w };
            if let Some(&other_cut) = t.edge(ids, child, other, None) {
                cut += if points_to_head {
                    -other_cut
                } else {
                    other_cut
                };
            }
        }
    }
    Ok(cut)
}

/// `leaveEdge`: the first tree edge with a negative cut value.
fn leave_edge(t: &T, ids: &Ids) -> Option<Edge> {
    t.edges()
        .into_iter()
        .find(|&e| t.label(ids, e).is_some_and(|&c| c < 0.0))
}

fn is_descendant(v: TreeNode, root: TreeNode) -> bool {
    root.low <= v.lim && v.lim <= root.lim
}

/// `enterEdge`: the edge with the least slack that reconnects the tree.
fn enter_edge(t: &T, g: &G, ids: &Ids, edge: Edge) -> Result<Edge, Error> {
    let (mut v, mut w) = (edge.v, edge.w);
    if !g.has_edge(ids, v, w, None) {
        std::mem::swap(&mut v, &mut w);
    }
    let v_label = tree_node(t, v);
    let w_label = tree_node(t, w);
    let mut tail = v_label;
    let mut flip = false;
    if v_label.lim > w_label.lim {
        tail = w_label;
        flip = true;
    }
    let mut best: Option<(Edge, i64)> = None;
    for e in g.edges() {
        if flip == is_descendant(tree_node(t, e.v), tail)
            && flip != is_descendant(tree_node(t, e.w), tail)
        {
            let s = slack(g, ids, e);
            if best.is_none_or(|(_, b)| s < b) {
                best = Some((e, s));
            }
        }
    }
    best.map(|(e, _)| e).ok_or(Error::Disconnected)
}

/// `exchangeEdges`.
fn exchange_edges(t: &mut T, g: &mut G, ids: &Ids, e: Edge, f: Edge) -> Result<(), Error> {
    t.remove_edge(Edge {
        v: e.v,
        w: e.w,
        name: None,
    });
    t.set_edge(ids, f.v, f.w, None, f64::NAN);
    init_low_lim(t, ids);
    init_cut_values(t, g, ids)?;
    update_ranks(t, g, ids)
}

/// `updateRanks`: ranks from the tree's first node along tree edges.
fn update_ranks(t: &T, g: &mut G, ids: &Ids) -> Result<(), Error> {
    let Some(&root) = t.nodes().first() else {
        return Ok(());
    };
    let vs = t.dfs(&[root], false);
    for &v in vs.iter().skip(1) {
        let parent = tree_node(t, v).parent.ok_or(Error::Disconnected)?;
        let r = match g.edge(ids, v, parent, None) {
            Some(edge) => rank_of(g, parent) - edge.minlen,
            None => {
                let edge = g.edge(ids, parent, v, None).ok_or(Error::Disconnected)?;
                rank_of(g, parent) + edge.minlen
            }
        };
        set_rank(g, v, r);
    }
    Ok(())
}
