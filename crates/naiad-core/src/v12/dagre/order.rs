// Ported from dagre-d3-es 7.0.14 (as Mermaid 12.3.0 bundles it), `src/dagre/order/index.js`,
// `init-order.js`, `build-layer-graph.js`, `sort-subgraph.js`, `barycenter.js`,
// `resolve-conflicts.js`, `sort.js` and `cross-count.js`.
// dagre and graphlib: Copyright (c) 2012-2014 Chris Pettitt; dagre-d3-es: Copyright (c)
// 2022-2024 Thibaut Lassalle, David Newell, Alois Klink, Sidharth Vinod and dagre-es
// contributors. MIT License (see THIRD_PARTY_NOTICES).

//! Ordering the nodes of each rank to reduce crossings, clusters kept together.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use super::graph::{Graph, Id, Ids, Keys};
use super::{Error, Layout, Work};

/// A node of a layer graph: a cluster's border nodes on the layer's rank.
#[derive(Debug, Clone, Copy, Default)]
struct LayerNode {
    border_left: Option<Id>,
    border_right: Option<Id>,
}

/// `buildLayerGraph`: the nodes of one rank under their clusters (top-level ones under
/// `root`), and edges from their neighbours in the rank swept from, weights summed. The
/// nodes' orders stay in the layout graph, which graphlib shares the labels with.
struct LayerGraph {
    g: Graph<LayerNode, f64>,
    root: Id,
}

/// `buildLayerGraph(g, rank, inEdges | outEdges)`, given the nodes of the rank (and the
/// clusters that span it) in graphlib's order.
fn layer_graph(l: &mut Layout, nodes: &[Id], rank: i64, down: bool) -> LayerGraph {
    let root = {
        let g = &l.g;
        l.ids.unique("_root", |id| g.has_node(id))
    };
    let mut lg: Graph<LayerNode, f64> = Graph::new(true, false, true);
    for &v in nodes {
        let node = l.node(v);
        lg.ensure_node(v);
        // `parent || root`: an empty id is falsy too.
        let parent = l.g.parent(v).filter(|p| !l.ids.name(*p).is_empty());
        lg.set_parent(v, Some(parent.unwrap_or(root)));
        let edges = if down {
            l.g.in_edges(v)
        } else {
            l.g.out_edges(v)
        };
        for e in edges {
            let u = if e.v == v { e.w } else { e.v };
            let prev = lg.edge(&l.ids, u, v, None).copied().unwrap_or(0.0);
            lg.set_edge(&l.ids, u, v, None, l.edge(e).weight + prev);
        }
        if let Some(min) = node.min_rank {
            let at = usize::try_from(rank - min).unwrap_or(usize::MAX);
            lg.set_node(
                v,
                LayerNode {
                    border_left: node.border_left.get(at).copied(),
                    border_right: node.border_right.get(at).copied(),
                },
            );
        }
    }
    LayerGraph { g: lg, root }
}

/// `order(g)`.
pub(crate) fn order(l: &mut Layout) -> Result<(), Error> {
    let nodes = l.g.nodes();
    let Some(max_rank) = nodes.iter().filter_map(|&v| l.node(v).rank).max() else {
        return Ok(());
    };
    let step = nodes.len() + l.g.edge_count();
    let mut work = Work::new(super::ORDER_WORK_LIMIT);
    // Each rank's nodes and the clusters that span it, in graphlib's order (dagre filters
    // every node for each rank).
    let mut by_rank: Vec<Vec<Id>> = vec![Vec::new(); usize::try_from(max_rank + 1).unwrap_or(0)];
    for &v in &nodes {
        let n = l.node(v);
        let (from, to) = match (n.rank, n.min_rank, n.max_rank) {
            (Some(r), _, _) => (r, r),
            (None, Some(min), Some(max)) => (min, max),
            _ => continue,
        };
        work.spend(usize::try_from(to - from + 1).unwrap_or(0))?;
        for r in from..=to {
            if let Some(layer) = usize::try_from(r).ok().and_then(|r| by_rank.get_mut(r)) {
                layer.push(v);
            }
        }
    }
    let down: Vec<LayerGraph> = (1..=max_rank)
        .map(|r| layer_graph(l, &by_rank[usize::try_from(r).unwrap_or(0)], r, true))
        .collect();
    let up: Vec<LayerGraph> = (0..max_rank)
        .rev()
        .map(|r| layer_graph(l, &by_rank[usize::try_from(r).unwrap_or(0)], r, false))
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

/// `initOrder`: nodes (not clusters) in the order a DFS from the lowest ranks first meets
/// them.
fn init_order(l: &Layout, max_rank: i64) -> Vec<Vec<Id>> {
    let mut layers: Vec<Vec<Id>> = vec![Vec::new(); usize::try_from(max_rank + 1).unwrap_or(0)];
    let mut ordered: Vec<Id> =
        l.g.nodes()
            .into_iter()
            .filter(|&v| l.g.children(Some(v)).is_empty())
            .collect();
    // `_.sortBy` puts an undefined rank last.
    ordered.sort_by_key(|&v| (l.node(v).rank.is_none(), l.node(v).rank));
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

/// `sweepLayerGraphs`: one constraint graph for the sweep.
fn sweep(l: &mut Layout, graphs: &[LayerGraph], bias_right: bool) {
    let mut cg: Graph<(), ()> = Graph::new(true, false, false);
    for lg in graphs {
        let sorted = sort_subgraph(l, lg, lg.root, &cg, bias_right, 0);
        for (i, &v) in sorted.vs.iter().enumerate() {
            l.node_mut(v).order = i;
        }
        add_subgraph_constraints(&l.ids, &lg.g, &mut cg, &sorted.vs);
    }
}

/// What `sortSubgraph` and `sort` return.
struct Sorted {
    vs: Vec<Id>,
    barycenter: Option<f64>,
    weight: f64,
}

/// A `barycenter` entry.
struct Bary {
    v: Id,
    barycenter: Option<f64>,
    weight: Option<f64>,
}

/// An entry of `resolveConflicts` and `sort`: its nodes, its lowest index, its barycenter
/// and weight.
struct Entry {
    vs: Vec<Id>,
    i: usize,
    barycenter: Option<f64>,
    weight: Option<f64>,
}

/// JavaScript's truthiness of an optional number.
fn truthy(x: Option<f64>) -> bool {
    x.is_some_and(|x| x != 0.0 && !x.is_nan())
}

/// `sortSubgraph(g, v, cg, biasRight)`.
fn sort_subgraph(
    l: &Layout,
    lg: &LayerGraph,
    v: Id,
    cg: &Graph<(), ()>,
    bias_right: bool,
    depth: usize,
) -> Sorted {
    let mut movable = lg.g.children(Some(v));
    let node = lg.g.node(v).copied().unwrap_or_default();
    let (bl, br) = (node.border_left, node.border_right);
    if bl.is_some() {
        movable.retain(|&w| Some(w) != bl && Some(w) != br);
    }
    // `barycenter`.
    let mut barycenters: Vec<Bary> = movable
        .iter()
        .map(|&w| {
            let ins = lg.g.in_edges(w);
            if ins.is_empty() {
                return Bary {
                    v: w,
                    barycenter: None,
                    weight: None,
                };
            }
            let (sum, weight) = ins.iter().fold((0.0, 0.0), |(s, wt), &e| {
                let weight = lg.g.label(&l.ids, e).copied().unwrap_or(0.0);
                (s + weight * l.node(e.v).order as f64, wt + weight)
            });
            Bary {
                v: w,
                barycenter: Some(sum / weight),
                weight: Some(weight),
            }
        })
        .collect();
    let mut subgraphs: HashMap<Id, Vec<Id>> = HashMap::new();
    for entry in &mut barycenters {
        if !lg.g.children(Some(entry.v)).is_empty() && depth < super::MAX_DEPTH {
            let sub = sort_subgraph(l, lg, entry.v, cg, bias_right, depth + 1);
            if let Some(b) = sub.barycenter {
                // mergeBarycenters.
                match entry.barycenter {
                    Some(t) => {
                        let tw = entry.weight.unwrap_or(f64::NAN);
                        entry.barycenter = Some((t * tw + b * sub.weight) / (tw + sub.weight));
                        entry.weight = Some(tw + sub.weight);
                    }
                    None => {
                        entry.barycenter = Some(b);
                        entry.weight = Some(sub.weight);
                    }
                }
            }
            subgraphs.insert(entry.v, sub.vs);
        }
    }
    let mut entries = resolve_conflicts(&l.ids, &barycenters, cg);
    // expandSubgraphs.
    for entry in &mut entries {
        entry.vs = entry
            .vs
            .iter()
            .flat_map(|v| subgraphs.get(v).cloned().unwrap_or_else(|| vec![*v]))
            .collect();
    }
    let mut result = sort(entries, bias_right);
    if let (Some(bl), Some(br)) = (bl, br) {
        let mut vs = Vec::with_capacity(result.vs.len() + 2);
        vs.push(bl);
        vs.append(&mut result.vs);
        vs.push(br);
        result.vs = vs;
        let bl_pred = lg.g.predecessors(bl).first().copied();
        if let Some(bl_pred) = bl_pred {
            let br_pred =
                lg.g.predecessors(br)
                    .first()
                    .map_or(f64::NAN, |&p| l.node(p).order as f64);
            let (b, w) = match result.barycenter {
                Some(b) => (b, result.weight),
                None => (0.0, 0.0),
            };
            result.barycenter = Some((b * w + l.node(bl_pred).order as f64 + br_pred) / (w + 2.0));
            result.weight = w + 2.0;
        }
    }
    result
}

/// A node of `resolveConflicts`.
struct Mapped {
    entry: Entry,
    indegree: usize,
    ins: Vec<usize>,
    out: Vec<usize>,
    merged: bool,
}

/// `resolveConflicts`: entries the constraint graph orders the other way round from their
/// barycenters merge.
fn resolve_conflicts(ids: &Ids, entries: &[Bary], cg: &Graph<(), ()>) -> Vec<Entry> {
    let mut mapped: Vec<Mapped> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| Mapped {
            entry: Entry {
                vs: vec![e.v],
                i,
                barycenter: e.barycenter,
                weight: e.weight,
            },
            indegree: 0,
            ins: Vec::new(),
            out: Vec::new(),
            merged: false,
        })
        .collect();
    let at: HashMap<Id, usize> = entries.iter().enumerate().map(|(i, e)| (e.v, i)).collect();
    let _ = ids;
    for e in cg.edges() {
        if let (Some(&v), Some(&w)) = (at.get(&e.v), at.get(&e.w)) {
            mapped[w].indegree += 1;
            mapped[v].out.push(w);
        }
    }
    // The object of mapped entries iterates its keys in JavaScript's order.
    let mut keys = Keys::default();
    for e in entries {
        keys.insert(e.v);
    }
    let mut source: Vec<usize> = keys
        .iter()
        .map(|v| at[&v])
        .filter(|&i| mapped[i].indegree == 0)
        .collect();
    let mut order = Vec::new();
    while let Some(v) = source.pop() {
        order.push(v);
        let ins: Vec<usize> = mapped[v].ins.iter().rev().copied().collect();
        mapped[v].ins.reverse();
        for u in ins {
            if mapped[u].merged {
                continue;
            }
            let (ub, vb) = (mapped[u].entry.barycenter, mapped[v].entry.barycenter);
            let merge = match (ub, vb) {
                (Some(ub), Some(vb)) => ub >= vb,
                _ => true,
            };
            if merge {
                // mergeEntries(v, u).
                let (mut sum, mut weight) = (0.0, 0.0);
                for x in [v, u] {
                    let e = &mapped[x].entry;
                    if truthy(e.weight) {
                        let w = e.weight.unwrap_or(0.0);
                        sum += e.barycenter.unwrap_or(f64::NAN) * w;
                        weight += w;
                    }
                }
                let mut vs = mapped[u].entry.vs.clone();
                vs.extend(mapped[v].entry.vs.iter().copied());
                let i = mapped[u].entry.i.min(mapped[v].entry.i);
                let t = &mut mapped[v].entry;
                t.vs = vs;
                t.barycenter = Some(sum / weight);
                t.weight = Some(weight);
                t.i = i;
                mapped[u].merged = true;
            }
        }
        for w in mapped[v].out.clone() {
            mapped[w].ins.push(v);
            mapped[w].indegree -= 1;
            if mapped[w].indegree == 0 {
                source.push(w);
            }
        }
    }
    let mut out = Vec::new();
    let mut slots: Vec<Option<Mapped>> = mapped.into_iter().map(Some).collect();
    for i in order {
        if let Some(m) = slots[i].take()
            && !m.merged
        {
            out.push(m.entry);
        }
    }
    out
}

/// `addSubgraphConstraints`: the order of sibling clusters in this layer constrains the next.
fn add_subgraph_constraints(
    ids: &Ids,
    lg: &Graph<LayerNode, f64>,
    cg: &mut Graph<(), ()>,
    vs: &[Id],
) {
    let mut prev: HashMap<Id, Id> = HashMap::new();
    let mut root_prev: Option<Id> = None;
    'nodes: for &v in vs {
        let mut child = lg.parent(v);
        let mut steps = 0;
        while let Some(c) = child {
            steps += 1;
            if steps > super::MAX_DEPTH + 2 {
                break;
            }
            let parent = lg.parent(c);
            let prev_child = match parent {
                Some(p) => prev.insert(p, c),
                None => root_prev.replace(c),
            };
            if let Some(pc) = prev_child
                && pc != c
            {
                cg.ensure_edge(ids, pc, c, None, ());
                continue 'nodes;
            }
            child = parent;
        }
    }
}

/// `sort`.
fn sort(entries: Vec<Entry>, bias_right: bool) -> Sorted {
    let (mut sortable, mut unsortable): (Vec<Entry>, Vec<Entry>) =
        entries.into_iter().partition(|e| e.barycenter.is_some());
    unsortable.sort_by_key(|e| std::cmp::Reverse(e.i));
    v8_sort(&mut sortable, |a, b| {
        let (x, y) = (
            a.barycenter.unwrap_or(f64::NAN),
            b.barycenter.unwrap_or(f64::NAN),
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
    let (mut sum, mut weight) = (0.0, 0.0);
    let mut index = consume_unsortable(&mut vs, &mut unsortable, 0);
    for entry in sortable {
        index += entry.vs.len();
        vs.extend(entry.vs);
        let w = entry.weight.unwrap_or(f64::NAN);
        sum += entry.barycenter.unwrap_or(f64::NAN) * w;
        weight += w;
        index = consume_unsortable(&mut vs, &mut unsortable, index);
    }
    let has = weight != 0.0 && !weight.is_nan();
    Sorted {
        vs,
        barycenter: has.then_some(sum / weight),
        weight: if has { weight } else { 0.0 },
    }
}

fn consume_unsortable(vs: &mut Vec<Id>, unsortable: &mut Vec<Entry>, mut index: usize) -> usize {
    while unsortable.last().is_some_and(|e| e.i <= index) {
        let last = unsortable.pop().expect("not empty");
        vs.extend(last.vs);
        index += 1;
    }
    index
}

/// `Array.prototype.sort` as V8 runs it on short arrays (a run, then binary insertion), so
/// that a comparator that is not a total order (NaN barycenters) sorts as in dagre; longer
/// arrays fall back to a stable merge sort.
pub(crate) fn v8_sort<T>(items: &mut Vec<T>, mut cmp: impl FnMut(&T, &T) -> Ordering) {
    let n = items.len();
    if n < 2 {
        return;
    }
    if n >= 64 {
        stable_sort(items, cmp);
        return;
    }
    // CountAndMakeRun.
    let mut run = 2;
    let descending = cmp(&items[1], &items[0]) == Ordering::Less;
    while run < n {
        let order = cmp(&items[run], &items[run - 1]);
        if (descending && order != Ordering::Less) || (!descending && order == Ordering::Less) {
            break;
        }
        run += 1;
    }
    if descending {
        items[..run].reverse();
    }
    // BinaryInsertionSort.
    for start in run..n {
        let (mut left, mut right) = (0, start);
        while left < right {
            let mid = left + ((right - left) >> 1);
            if cmp(&items[start], &items[mid]) == Ordering::Less {
                right = mid;
            } else {
                left = mid + 1;
            }
        }
        items[left..=start].rotate_right(1);
    }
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
