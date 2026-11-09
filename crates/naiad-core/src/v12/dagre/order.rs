// Ported from dagre-d3-es 7.0.14 (as Mermaid 12.3.0 bundles it), `src/dagre/order/index.js`,
// `init-order.js`, `build-layer-graph.js`, `sort-subgraph.js`, `barycenter.js`,
// `resolve-conflicts.js`, `sort.js` and `cross-count.js`.
// dagre and graphlib: Copyright (c) 2012-2014 Chris Pettitt; dagre-d3-es: Copyright (c)
// 2022-2024 Thibaut Lassalle, David Newell, Alois Klink, Sidharth Vinod and dagre-es
// contributors. MIT License (see THIRD_PARTY_NOTICES).

//! Ordering the nodes of each rank to reduce crossings, for graphs without clusters (so the
//! constraint graph stays empty and no entries merge).

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use super::graph::Id;
use super::{Error, Layout, Work};

/// A layer graph: the nodes of one rank and, for each, its neighbours in the next rank
/// swept from with the summed weights of the edges to them, in graphlib's order.
struct LayerGraph {
    movable: Vec<(Id, Vec<(Id, f64)>)>,
}

/// `buildLayerGraph(g, rank, inEdges | outEdges)` for the nodes of one rank, in graphlib's
/// order.
fn layer_graph(l: &Layout, nodes: &[Id], down: bool) -> LayerGraph {
    let mut movable = Vec::with_capacity(nodes.len());
    for &v in nodes {
        let edges = if down {
            l.g.in_edges(v)
        } else {
            l.g.out_edges(v)
        };
        let mut ins: Vec<(Id, f64)> = Vec::new();
        for e in edges {
            let u = if e.v == v { e.w } else { e.v };
            let w = l.edge(e).weight;
            match ins.iter_mut().find(|(x, _)| *x == u) {
                Some((_, sum)) => *sum += w,
                None => ins.push((u, w)),
            }
        }
        movable.push((v, ins));
    }
    LayerGraph { movable }
}

/// `order(g)`.
pub(crate) fn order(l: &mut Layout) -> Result<(), Error> {
    let nodes = l.g.nodes();
    let Some(max_rank) = nodes.iter().filter_map(|&v| l.node(v).rank).max() else {
        return Ok(());
    };
    let step = nodes.len() + l.g.edge_count();
    let mut work = Work::new(super::ORDER_WORK_LIMIT);
    // Each rank's nodes, in graphlib's order (dagre filters every node for each rank).
    let mut by_rank: Vec<Vec<Id>> = vec![Vec::new(); usize::try_from(max_rank + 1).unwrap_or(0)];
    for &v in &nodes {
        if let Some(r) = l.node(v).rank.and_then(|r| usize::try_from(r).ok())
            && let Some(layer) = by_rank.get_mut(r)
        {
            layer.push(v);
        }
    }
    let down: Vec<LayerGraph> = by_rank
        .iter()
        .skip(1)
        .map(|vs| layer_graph(l, vs, true))
        .collect();
    let up: Vec<LayerGraph> = by_rank
        .iter()
        .take(by_rank.len().saturating_sub(1))
        .rev()
        .map(|vs| layer_graph(l, vs, false))
        .collect();

    let layering = init_order(l, max_rank);
    assign_order(l, &layering);

    let mut best_cc = f64::INFINITY;
    let mut best = None;
    let mut i = 0;
    let mut last_best = 0;
    while last_best < 4 {
        work.spend(step)?;
        sweep(l, if i % 2 == 1 { &down } else { &up }, i % 4 >= 2);
        let layering = l.layer_matrix();
        let cc = cross_count(l, &layering);
        if cc < best_cc {
            last_best = 0;
            best = Some(layering);
            best_cc = cc;
        }
        i += 1;
        last_best += 1;
    }
    if let Some(best) = best {
        assign_order(l, &best);
    }
    Ok(())
}

fn assign_order(l: &mut Layout, layering: &[Vec<Id>]) {
    for layer in layering {
        for (i, &v) in layer.iter().enumerate() {
            l.node_mut(v).order = i;
        }
    }
}

/// `initOrder`: nodes in the order a DFS from the lowest ranks first meets them.
fn init_order(l: &Layout, max_rank: i64) -> Vec<Vec<Id>> {
    let mut layers: Vec<Vec<Id>> = vec![Vec::new(); usize::try_from(max_rank + 1).unwrap_or(0)];
    let mut ordered = l.g.nodes();
    ordered.sort_by_key(|&v| l.node(v).rank);
    let mut visited = HashSet::new();
    for start in ordered {
        if !visited.insert(start.number()) {
            continue;
        }
        push_layer(&mut layers, l, start);
        let mut frames: Vec<(Vec<Id>, usize)> = vec![(l.g.successors(start), 0)];
        while let Some(top) = frames.last_mut() {
            if top.1 >= top.0.len() {
                frames.pop();
                continue;
            }
            let w = top.0[top.1];
            top.1 += 1;
            if visited.insert(w.number()) {
                push_layer(&mut layers, l, w);
                frames.push((l.g.successors(w), 0));
            }
        }
    }
    layers
}

fn push_layer(layers: &mut [Vec<Id>], l: &Layout, v: Id) {
    if let Some(layer) = l
        .node(v)
        .rank
        .and_then(|r| usize::try_from(r).ok())
        .and_then(|r| layers.get_mut(r))
    {
        layer.push(v);
    }
}

/// `sweepLayerGraphs`.
fn sweep(l: &mut Layout, graphs: &[LayerGraph], bias_right: bool) {
    for lg in graphs {
        let vs = sort_subgraph(l, lg, bias_right);
        for (i, v) in vs.into_iter().enumerate() {
            l.node_mut(v).order = i;
        }
    }
}

/// An entry of `sort`: its nodes, its lowest index, its barycenter and weight.
struct Entry {
    vs: Vec<Id>,
    i: usize,
    barycenter: Option<(f64, f64)>,
}

/// `sortSubgraph` of the layer graph's root.
fn sort_subgraph(l: &Layout, lg: &LayerGraph, bias_right: bool) -> Vec<Id> {
    // `barycenter`.
    let mut entries: Vec<Entry> = lg
        .movable
        .iter()
        .enumerate()
        .map(|(i, (v, ins))| {
            let barycenter = (!ins.is_empty()).then(|| {
                let (sum, weight) = ins.iter().fold((0.0, 0.0), |(s, w), &(u, weight)| {
                    (s + weight * l.node(u).order as f64, w + weight)
                });
                (sum / weight, weight)
            });
            Entry {
                vs: vec![*v],
                i,
                barycenter,
            }
        })
        .collect();
    // `resolveConflicts` with no constraints: the entries come out in reverse.
    entries.reverse();
    sort(entries, bias_right)
}

/// `sort`.
fn sort(entries: Vec<Entry>, bias_right: bool) -> Vec<Id> {
    let (mut sortable, mut unsortable): (Vec<Entry>, Vec<Entry>) =
        entries.into_iter().partition(|e| e.barycenter.is_some());
    unsortable.sort_by_key(|e| std::cmp::Reverse(e.i));
    stable_sort(&mut sortable, |a, b| {
        let (x, y) = (
            a.barycenter.map_or(f64::NAN, |b| b.0),
            b.barycenter.map_or(f64::NAN, |b| b.0),
        );
        if x < y {
            Ordering::Less
        } else if x > y {
            Ordering::Greater
        } else if bias_right {
            b.i.cmp(&a.i)
        } else {
            a.i.cmp(&b.i)
        }
    });
    let mut vs = Vec::new();
    let mut index = consume_unsortable(&mut vs, &mut unsortable, 0);
    for entry in sortable {
        index += entry.vs.len();
        vs.extend(entry.vs);
        index = consume_unsortable(&mut vs, &mut unsortable, index);
    }
    vs
}

fn consume_unsortable(vs: &mut Vec<Id>, unsortable: &mut Vec<Entry>, mut index: usize) -> usize {
    while unsortable.last().is_some_and(|e| e.i <= index) {
        let last = unsortable.pop().expect("not empty");
        vs.extend(last.vs);
        index += 1;
    }
    index
}

/// A stable merge sort that never panics, whatever the comparator answers.
pub(crate) fn stable_sort<T>(items: &mut Vec<T>, mut cmp: impl FnMut(&T, &T) -> Ordering) {
    fn merge_sort<T>(items: Vec<T>, cmp: &mut impl FnMut(&T, &T) -> Ordering) -> Vec<T> {
        if items.len() <= 1 {
            return items;
        }
        let mut left = items;
        let right = left.split_off(left.len() / 2);
        let left = merge_sort(left, cmp);
        let right = merge_sort(right, cmp);
        let mut out = Vec::with_capacity(left.len() + right.len());
        let mut l = left.into_iter().peekable();
        let mut r = right.into_iter().peekable();
        loop {
            match (l.peek(), r.peek()) {
                (Some(a), Some(b)) => {
                    if cmp(b, a) == Ordering::Less {
                        out.push(r.next().expect("peeked"));
                    } else {
                        out.push(l.next().expect("peeked"));
                    }
                }
                (Some(_), None) => out.extend(l.by_ref()),
                (None, Some(_)) => out.extend(r.by_ref()),
                (None, None) => break,
            }
        }
        out
    }
    let taken = std::mem::take(items);
    *items = merge_sort(taken, &mut cmp);
}

/// `crossCount`: the weighted number of crossings between adjacent layers.
pub(crate) fn cross_count(l: &Layout, layering: &[Vec<Id>]) -> f64 {
    let mut cc = 0.0;
    for pair in layering.windows(2) {
        cc += two_layer_cross_count(l, &pair[0], &pair[1]);
    }
    cc
}

fn two_layer_cross_count(l: &Layout, north: &[Id], south: &[Id]) -> f64 {
    let south_pos: HashMap<Id, usize> = south.iter().enumerate().map(|(i, &v)| (v, i)).collect();
    let mut entries: Vec<(usize, f64)> = Vec::new();
    for &v in north {
        let mut list: Vec<(usize, f64)> =
            l.g.out_edges(v)
                .into_iter()
                .filter_map(|e| south_pos.get(&e.w).map(|&p| (p, l.edge(e).weight)))
                .collect();
        list.sort_by_key(|&(p, _)| p);
        entries.extend(list);
    }
    let mut first = 1;
    while first < south.len() {
        first <<= 1;
    }
    let size = 2 * first - 1;
    first -= 1;
    let mut tree = vec![0.0; size];
    let mut cc = 0.0;
    for (pos, weight) in entries {
        let mut index = pos + first;
        if index >= tree.len() {
            continue;
        }
        tree[index] += weight;
        let mut sum = 0.0;
        while index > 0 {
            if index % 2 == 1 {
                sum += tree.get(index + 1).copied().unwrap_or(0.0);
            }
            index = (index - 1) >> 1;
            tree[index] += weight;
        }
        cc += weight * sum;
    }
    cc
}
