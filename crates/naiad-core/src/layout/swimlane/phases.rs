// Ported from mermaid 12.3.0, `src/rendering-util/layout-algorithms/swimlanes/`:
// `pipeline.ts`, `phase0.helpers.ts`, `phase1.cycles.ts`, `phase2.options.ts`,
// `phase2.laneAwareCompact.ts`, `phase2.longestPath.ts`, `phase2.gravity.ts`,
// `phase2.crossOptimization.ts`, `phase2.crossLaneAdjust.ts`, `phase2.multitree.order.ts`,
// `phase2.multitree.core.ts`, `phase2.crossCounts.ts`, `driving-tree.ts`, `phase2.dummies.ts`,
// `phase3.ordering.ts` and `laneOrdering.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The Sugiyama phases: cycle removal, layering, placeholders for long edges, and ordering.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use crate::jsnum;

use super::coords;
use super::helpers::{Coordinates, EdgeRef, GNode, Graph};
use super::lanes::LaneModel;
use super::{GRAVITY_ITERATIONS, Layout, MAX_CROSSING_OPTIMIZATION_PASSES};

/// A frame of the post-order walk: (node, next child, accumulated counts).
type Frame = (String, usize, Vec<(i64, i64)>);

/// JavaScript's `a < b` on strings: by UTF-16 code units.
pub fn utf16_cmp(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// A stable sort, as `Array.prototype.sort` is, that never panics on a comparator that is not
/// a total order.
pub fn js_sort<T: Clone>(v: &mut Vec<T>, mut cmp: impl FnMut(&T, &T) -> Ordering) {
    let mut idx: Vec<usize> = (0..v.len()).collect();
    jsnum::sort_by(&mut idx, |&a, &b| cmp(&v[a], &v[b]));
    *v = idx.into_iter().map(|i| v[i].clone()).collect();
}

/// Ranks by node id.
pub type Ranks = HashMap<String, i64>;

fn rank(r: &Ranks, id: &str) -> i64 {
    r.get(id).copied().unwrap_or(0)
}

/// `LayoutOptions`.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutOptions {
    /// `nodeGap`.
    pub node_gap: f64,
    /// `laneGap`: TB and BT only.
    pub lane_gap: Option<f64>,
    /// `layerGap`.
    pub layer_gap: f64,
    /// `ignoreCrossLaneEdges`.
    pub ignore_cross_lane_edges: bool,
    /// `optimizeRanksByCrossings`.
    pub optimize_ranks_by_crossings: bool,
    /// `automaticLaneOrdering`.
    pub automatic_lane_ordering: bool,
    /// The direction.
    pub direction: String,
}

/// `normalizeGraph`.
pub fn normalize(g: &Graph) -> Graph {
    let mut seen = HashSet::new();
    let edges = g
        .edges
        .iter()
        .filter(|e| g.by_id.contains_key(&e.src) && g.by_id.contains_key(&e.dst))
        .filter(|e| seen.insert((e.id.clone(), e.src.clone(), e.dst.clone())))
        .cloned()
        .collect();
    // `[...nodeById.keys()]`: the ids in the order the map was filled.
    Graph {
        nodes: g.nodes.clone(),
        edges,
        by_id: g.by_id.clone(),
    }
}

fn in_degrees(g: &Graph) -> Vec<(String, usize)> {
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut out: Vec<(String, usize)> = Vec::new();
    for v in &g.nodes {
        if let Some(&i) = index.get(v.as_str()) {
            out[i].1 = 0;
        } else {
            index.insert(v, out.len());
            out.push((v.clone(), 0));
        }
    }
    for e in &g.edges {
        match index.get(e.dst.as_str()) {
            Some(&i) => out[i].1 += 1,
            None => {
                index.insert(&e.dst, out.len());
                out.push((e.dst.clone(), 1));
            }
        }
    }
    out
}

fn sorted_successors(g: &Graph) -> HashMap<String, Vec<String>> {
    let mut succs: HashMap<String, Vec<String>> =
        g.nodes.iter().map(|v| (v.clone(), Vec::new())).collect();
    for e in &g.edges {
        succs.entry(e.src.clone()).or_default().push(e.dst.clone());
    }
    for s in succs.values_mut() {
        s.sort_by(|a, b| utf16_cmp(a, b));
    }
    succs
}

/// `sortedZeroInDegreeNodes`.
fn sorted_zero_in_degree(g: &Graph, indeg: &[(String, usize)]) -> Vec<String> {
    let mut sorted: Vec<String> = indeg
        .iter()
        .filter(|(_, d)| *d == 0)
        .map(|(id, _)| id.clone())
        .collect();
    sorted.sort_by(|a, b| utf16_cmp(a, b));
    let linked: HashSet<&str> = g
        .edges
        .iter()
        .flat_map(|e| [e.src.as_str(), e.dst.as_str()])
        .collect();
    let unconnected =
        |id: &str| !linked.contains(id) && !g.by_id.get(id).is_some_and(|n| n.is_group);
    let mut rest = indeg
        .iter()
        .filter(|(id, d)| *d == 0 && unconnected(id))
        .map(|(id, _)| id.clone());
    sorted
        .into_iter()
        .map(|id| {
            if unconnected(&id) {
                rest.next().unwrap_or(id)
            } else {
                id
            }
        })
        .collect()
}

/// `topoSortIfAcyclic`.
pub fn topo_sort(g: &Graph) -> Option<Vec<String>> {
    let indeg_list = in_degrees(g);
    let mut queue = sorted_zero_in_degree(g, &indeg_list);
    let mut indeg: HashMap<String, i64> =
        indeg_list.into_iter().map(|(k, v)| (k, v as i64)).collect();
    let adj = sorted_successors(g);
    let mut order = Vec::new();
    let mut head = 0;
    while head < queue.len() {
        let u = queue[head].clone();
        head += 1;
        order.push(u.clone());
        for v in adj.get(&u).into_iter().flatten() {
            let d = indeg.entry(v.clone()).or_insert(0);
            *d -= 1;
            if *d == 0 {
                let mut i = head;
                while i < queue.len() && utf16_cmp(&queue[i], v) == Ordering::Less {
                    i += 1;
                }
                queue.insert(i, v.clone());
            }
        }
    }
    (order.len() == g.nodes.len()).then_some(order)
}

fn default_sorted(nodes: &[String]) -> Vec<String> {
    let mut v = nodes.to_vec();
    v.sort_by(|a, b| utf16_cmp(a, b));
    v
}

fn incoming<'a>(g: &'a Graph, v: &str) -> impl Iterator<Item = &'a EdgeRef> {
    let v = v.to_owned();
    g.edges.iter().filter(move |e| e.dst == v)
}

/// Predecessors and successors by node, of the edges `include` keeps.
fn pred_succ(
    g: &Graph,
    include: impl Fn(&EdgeRef) -> bool,
) -> (HashMap<String, Vec<String>>, HashMap<String, Vec<String>>) {
    let mut preds: HashMap<String, Vec<String>> =
        g.nodes.iter().map(|v| (v.clone(), Vec::new())).collect();
    let mut succs = preds.clone();
    for e in &g.edges {
        if !include(e) {
            continue;
        }
        succs.entry(e.src.clone()).or_default().push(e.dst.clone());
        preds.entry(e.dst.clone()).or_default().push(e.src.clone());
    }
    (preds, succs)
}

fn layers_from_ranks(
    g: &Graph,
    order: &[String],
    ranks: &Ranks,
    skip_groups: bool,
) -> Vec<Vec<String>> {
    let is_group = |v: &str| g.by_id.get(v).is_some_and(|n| n.is_group);
    let mut max_rank = 0;
    for v in &g.nodes {
        if skip_groups && is_group(v) {
            continue;
        }
        max_rank = max_rank.max(rank(ranks, v));
    }
    let mut layers: Vec<Vec<String>> = vec![Vec::new(); (max_rank + 1) as usize];
    for v in order {
        if skip_groups && is_group(v) {
            continue;
        }
        let r = rank(ranks, v).max(0) as usize;
        if r < layers.len() {
            layers[r].push(v.clone());
        }
    }
    layers
}

/// `countInversions`.
pub fn count_inversions(values: &mut [usize]) -> usize {
    let n = values.len();
    let mut tmp = vec![0; n];
    let mut width = 1;
    let mut inversions = 0;
    // Bottom-up merge sort counting inversions (the same count as upstream's top-down one).
    while width < n {
        let mut left = 0;
        while left < n {
            let mid = (left + width).min(n);
            let right = (left + 2 * width).min(n);
            let (mut i, mut j, mut k) = (left, mid, left);
            while i < mid || j < right {
                if j >= right || (i < mid && values[i] <= values[j]) {
                    tmp[k] = values[i];
                    i += 1;
                } else {
                    tmp[k] = values[j];
                    j += 1;
                    inversions += mid - i;
                }
                k += 1;
            }
            values[left..right].copy_from_slice(&tmp[left..right]);
            left += 2 * width;
        }
        width *= 2;
    }
    inversions
}

/// `removeCycles_DFS`: the acyclic graph.
pub fn remove_cycles(g: &Graph) -> Graph {
    let gn = normalize(g);
    let mut adj: HashMap<String, Vec<usize>> =
        gn.nodes.iter().map(|v| (v.clone(), Vec::new())).collect();
    for (i, e) in gn.edges.iter().enumerate() {
        adj.entry(e.src.clone()).or_default().push(i);
    }
    for a in adj.values_mut() {
        js_sort(a, |&x, &y| {
            let (ex, ey) = (&gn.edges[x], &gn.edges[y]);
            if ex.dst == ey.dst {
                utf16_cmp(&ex.id, &ey.id)
            } else {
                utf16_cmp(&ex.dst, &ey.dst)
            }
        });
    }
    let mut color: HashMap<String, u8> = gn.nodes.iter().map(|v| (v.clone(), 0)).collect();
    let mut reversed: HashSet<usize> = HashSet::new();
    let indeg: HashMap<String, usize> = in_degrees(&gn).into_iter().collect();
    let seeds: Vec<String> = gn
        .nodes
        .iter()
        .filter(|v| indeg.get(*v).copied().unwrap_or(0) == 0)
        .chain(
            gn.nodes
                .iter()
                .filter(|v| indeg.get(*v).copied().unwrap_or(0) != 0),
        )
        .cloned()
        .collect();
    for s in seeds {
        if color.get(&s).copied().unwrap_or(0) != 0 {
            continue;
        }
        // Iterative DFS: (node, next edge to look at).
        let mut stack: Vec<(String, usize)> = vec![(s.clone(), 0)];
        color.insert(s, 1);
        while let Some((u, k)) = stack.last().cloned() {
            let list = adj.get(&u).cloned().unwrap_or_default();
            if k >= list.len() {
                color.insert(u, 2);
                stack.pop();
                continue;
            }
            if let Some(top) = stack.last_mut() {
                top.1 += 1;
            }
            let ei = list[k];
            let v = gn.edges[ei].dst.clone();
            match color.get(&v).copied().unwrap_or(0) {
                0 => {
                    color.insert(v.clone(), 1);
                    stack.push((v, 0));
                }
                1 => {
                    reversed.insert(ei);
                }
                _ => {}
            }
        }
    }
    let rev_keys: HashSet<(String, String, String)> = reversed
        .iter()
        .map(|&i| {
            let e = &gn.edges[i];
            (e.id.clone(), e.src.clone(), e.dst.clone())
        })
        .collect();
    let edges = gn
        .edges
        .iter()
        .map(|e| {
            if rev_keys.contains(&(e.id.clone(), e.src.clone(), e.dst.clone())) {
                EdgeRef {
                    id: e.id.clone(),
                    src: e.dst.clone(),
                    dst: e.src.clone(),
                    r: e.r,
                }
            } else {
                e.clone()
            }
        })
        .collect();
    Graph {
        nodes: gn.nodes.clone(),
        edges,
        by_id: gn.by_id.clone(),
    }
}

/// `createTopLaneResolver`: the lane of each node of a graph (`None` for the ids it does not
/// have, such as placeholders and label nodes).
pub struct TopLanes {
    model: LaneModel,
    members: HashSet<String>,
}

impl TopLanes {
    /// The resolver for the graph's nodes.
    pub fn new(layout: &Layout, g: &Graph) -> Self {
        Self {
            model: LaneModel::build(&layout.nodes),
            members: g.nodes.iter().cloned().collect(),
        }
    }

    /// The lane of a node of the graph.
    pub fn of(&self, id: &str) -> Option<&str> {
        if self.members.contains(id) {
            self.model.lane_id_of(id)
        } else {
            None
        }
    }
}

/// `buildTopLaneOrder` (lanes without `laneIndex` or pools: the lanes in reverse).
pub fn top_lane_order(layout: &Layout) -> Vec<String> {
    let model = LaneModel::build(&layout.nodes);
    let mut seen = HashSet::new();
    let lanes: Vec<String> = layout
        .nodes
        .iter()
        .filter(|n| model.is_lane(&n.id))
        .filter(|n| seen.insert(n.id.clone()))
        .map(|n| n.id.clone())
        .collect();
    lanes.into_iter().rev().collect()
}

/// Where the empty lane `declared[index]` goes in `order`, which holds the lanes declared
/// before it: right after the lane declared just before it, or, for the first lane, right
/// before the first lane declared after it that `order` holds.
fn empty_lane_slot(order: &[String], declared: &[String], index: usize) -> usize {
    let at = |id: &String| order.iter().position(|o| o == id);
    if index > 0 {
        return at(&declared[index - 1]).map_or(0, |i| i + 1);
    }
    declared.iter().find_map(at).unwrap_or(0)
}

/// `withEmptyLanesBesideDeclaredNeighbours`: the lanes across the flow, with each lane in
/// `empty` beside the lanes declared next to it (mermaid-js/mermaid#8754, #8772): right after
/// the lane declared before it, or the first lane right before the next lane with nodes. The
/// other lanes keep their order in `drawn`.
pub fn with_empty_lanes_beside_declared_neighbours(
    drawn: Vec<String>,
    declared: &[String],
    empty: &HashSet<String>,
) -> Vec<String> {
    let mut order: Vec<String> = drawn.into_iter().filter(|id| !empty.contains(id)).collect();
    for (index, id) in declared.iter().enumerate() {
        if empty.contains(id) {
            let slot = empty_lane_slot(&order, declared, index);
            order.insert(slot, id.clone());
        }
    }
    order
}

/// `resolveTopLaneOrder`.
pub fn resolve_top_lane_order(layout: &Layout, preferred: Option<&[String]>) -> Vec<String> {
    let source = top_lane_order(layout);
    let Some(preferred) = preferred.filter(|p| !p.is_empty()) else {
        return source;
    };
    let ids: HashSet<&String> = source.iter().collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for l in preferred {
        if ids.contains(l) && seen.insert(l.clone()) {
            out.push(l.clone());
        }
    }
    for l in &source {
        if !seen.contains(l) {
            out.push(l.clone());
        }
    }
    out
}

/// `topoSortByGenerationIfAcyclic`.
fn topo_sort_by_generation(g: &Graph) -> Option<Vec<String>> {
    let indeg_list = in_degrees(g);
    let mut frontier = sorted_zero_in_degree(g, &indeg_list);
    let mut indeg: HashMap<String, i64> =
        indeg_list.into_iter().map(|(k, v)| (k, v as i64)).collect();
    let adj = sorted_successors(g);
    let mut order = Vec::new();
    while !frontier.is_empty() {
        let mut next = Vec::new();
        for u in &frontier {
            order.push(u.clone());
            for v in adj.get(u).into_iter().flatten() {
                let d = indeg.entry(v.clone()).or_insert(0);
                *d -= 1;
                if *d == 0 {
                    next.push(v.clone());
                }
            }
        }
        next.sort_by(|a, b| utf16_cmp(a, b));
        frontier = next;
    }
    (order.len() == g.nodes.len()).then_some(order)
}

/// `assignLayers_LaneAwareCompact`.
fn layers_lane_aware_compact(
    g0: &Graph,
    lanes: &TopLanes,
    direction: &str,
) -> (Vec<Vec<String>>, Ranks) {
    let g = normalize(g0);
    let order = if direction == "LR" {
        topo_sort_by_generation(&g)
    } else {
        topo_sort(&g)
    }
    .unwrap_or_else(|| default_sorted(&g.nodes));
    let lane_of = |id: &str| lanes.of(id).unwrap_or(id).to_owned();
    let mut ranks: Ranks = HashMap::new();
    let mut next_free: HashMap<String, i64> = HashMap::new();
    for v in &order {
        if g.by_id.get(v).is_some_and(|n| n.is_group) {
            continue;
        }
        let mut base = 0;
        for e in incoming(&g, v) {
            let w = i64::from(lane_of(&e.src) == lane_of(v));
            base = base.max(rank(&ranks, &e.src) + w);
        }
        let lane = lane_of(v);
        let nf = next_free.get(&lane).copied().unwrap_or(0);
        let l = base.max(nf);
        ranks.insert(v.clone(), l);
        next_free.insert(lane, l + 1);
    }
    let layers = layers_from_ranks(&g, &order, &ranks, true);
    (layers, ranks)
}

/// `assignLayers_LongestPath`.
fn layers_longest_path(
    g0: &Graph,
    lanes: &TopLanes,
    compact: bool,
    ignore: bool,
    optimize: bool,
) -> (Vec<Vec<String>>, Ranks) {
    let g = normalize(g0);
    let order = topo_sort(&g).unwrap_or_else(|| default_sorted(&g.nodes));
    let mut ranks: Ranks = HashMap::new();
    for v in &order {
        let inc: Vec<&EdgeRef> = incoming(&g, v)
            .filter(|e| {
                if !ignore {
                    return true;
                }
                match (lanes.of(&e.src), lanes.of(v)) {
                    (Some(a), Some(b)) => a == b,
                    _ => true,
                }
            })
            .collect();
        let r = if inc.is_empty() {
            0
        } else if compact && inc.len() == 1 {
            let u = &inc[0].src;
            if lanes.of(u) != lanes.of(v) {
                rank(&ranks, u)
            } else {
                rank(&ranks, u) + 1
            }
        } else {
            inc.iter()
                .map(|e| rank(&ranks, &e.src) + 1)
                .max()
                .unwrap_or(0)
        };
        ranks.insert(v.clone(), r);
    }
    if optimize {
        ranks = optimize_ranks_by_crossings(&g, ranks, lanes);
    }
    if ignore {
        adjust_cross_lane_sources(&g, &mut ranks, lanes);
    }
    let layers = multitree_layer_order(&g, &ranks, lanes);
    (layers, ranks)
}

/// `assignLayers_Gravity`.
fn layers_gravity(
    g0: &Graph,
    lanes: &TopLanes,
    compact: bool,
    ignore: bool,
    optimize: bool,
) -> (Vec<Vec<String>>, Ranks) {
    let g = normalize(g0);
    let (_, base) = layers_longest_path(&g, lanes, compact, ignore, optimize);
    let mut ranks = base;
    let (preds, succs) = pred_succ(&g, |e| {
        if ignore
            && let (Some(a), Some(b)) = (lanes.of(&e.src), lanes.of(&e.dst))
            && a != b
        {
            return false;
        }
        true
    });
    let order = topo_sort(&g).unwrap_or_else(|| g.nodes.clone());
    let rev: Vec<String> = order.iter().rev().cloned().collect();
    let lower_bound = |ranks: &Ranks, v: &str| {
        preds
            .get(v)
            .into_iter()
            .flatten()
            .fold(0, |lb, u| lb.max(rank(ranks, u) + 1))
    };
    let relax = |ranks: &mut Ranks, nodes: &[String]| -> bool {
        let mut changed = false;
        for v in nodes {
            let ps = preds.get(v).map(Vec::as_slice).unwrap_or(&[]);
            let ss = succs.get(v).map(Vec::as_slice).unwrap_or(&[]);
            if ps.is_empty() && ss.is_empty() {
                continue;
            }
            let own = rank(ranks, v) as f64;
            let pred_avg = if ps.is_empty() {
                own
            } else {
                ps.iter().map(|u| (rank(ranks, u) + 1) as f64).sum::<f64>() / ps.len() as f64
            };
            let succ_avg = if ss.is_empty() {
                own
            } else {
                ss.iter().map(|w| (rank(ranks, w) - 1) as f64).sum::<f64>() / ss.len() as f64
            };
            let desired = jsnum::round((pred_avg + succ_avg) / 2.0) as i64;
            let lb = lower_bound(ranks, v);
            let ub = if ss.is_empty() {
                lb.max(desired)
            } else {
                ss.iter()
                    .map(|w| rank(ranks, w) - 1)
                    .min()
                    .unwrap_or(i64::MAX)
            };
            let clamped = desired.max(lb).min(ub);
            if Some(&clamped) != ranks.get(v) {
                ranks.insert(v.clone(), clamped);
                changed = true;
            }
        }
        changed
    };
    for _ in 0..GRAVITY_ITERATIONS {
        let f = relax(&mut ranks, &order);
        let b = relax(&mut ranks, &rev);
        if !f && !b {
            break;
        }
    }
    for v in &order {
        let lb = lower_bound(&ranks, v);
        if rank(&ranks, v) < lb {
            ranks.insert(v.clone(), lb);
        }
    }
    for v in &rev {
        if let Some(ss) = succs.get(v).filter(|s| !s.is_empty()) {
            let ub = ss
                .iter()
                .map(|w| rank(&ranks, w) - 1)
                .min()
                .unwrap_or(i64::MAX);
            if rank(&ranks, v) > ub {
                ranks.insert(v.clone(), ub);
            }
        }
    }
    let layers = layers_from_ranks(&g, &order, &ranks, false);
    (layers, ranks)
}

fn crossings_between(upper: &[String], lower: &[String], pairs: &[(String, String)]) -> usize {
    let us: HashSet<&String> = upper.iter().collect();
    let li: HashMap<&String, usize> = lower.iter().enumerate().map(|(i, v)| (v, i)).collect();
    let mut vs: Vec<usize> = pairs
        .iter()
        .filter(|(s, d)| us.contains(s) && li.contains_key(d))
        .map(|(_, d)| li[d])
        .collect();
    count_inversions(&mut vs)
}

/// `totalCrossings` of `phase2.crossOptimization.ts`.
fn total_crossings_ranked(layers: &[Vec<String>], edges: &[EdgeRef], ranks: &Ranks) -> usize {
    let mut expanded: Vec<(String, String)> = Vec::new();
    for e in edges {
        let (Some(&ru), Some(&rv)) = (ranks.get(&e.src), ranks.get(&e.dst)) else {
            continue;
        };
        if ru == rv {
            continue;
        }
        let (upper, lower, a, b) = if ru > rv {
            (&e.dst, &e.src, rv, ru)
        } else {
            (&e.src, &e.dst, ru, rv)
        };
        for _ in a..b {
            expanded.push((upper.clone(), lower.clone()));
        }
    }
    (0..layers.len().saturating_sub(1))
        .map(|i| crossings_between(&layers[i], &layers[i + 1], &expanded))
        .sum()
}

/// `optimizeRanksByCrossings`.
fn optimize_ranks_by_crossings(g: &Graph, initial: Ranks, lanes: &TopLanes) -> Ranks {
    let mut ranks = initial;
    let (preds, _) = pred_succ(g, |_| true);
    let layers = multitree_layer_order(g, &ranks, lanes);
    let mut best = total_crossings_ranked(&layers, &g.edges, &ranks);
    for _ in 0..MAX_CROSSING_OPTIMIZATION_PASSES {
        let mut changed = false;
        let mut by_rank: Vec<usize> = (0..g.nodes.len()).collect();
        jsnum::sort_by(&mut by_rank, |&a, &b| {
            rank(&ranks, &g.nodes[b]).cmp(&rank(&ranks, &g.nodes[a]))
        });
        for i in by_rank {
            let v = &g.nodes[i];
            let r = rank(&ranks, v);
            if r == 0 {
                continue;
            }
            let lb = preds
                .get(v)
                .into_iter()
                .flatten()
                .fold(0, |lb, u| lb.max(rank(&ranks, u) + 1));
            if lb >= r {
                continue;
            }
            ranks.insert(v.clone(), lb);
            let trial = multitree_layer_order(g, &ranks, lanes);
            let score = total_crossings_ranked(&trial, &g.edges, &ranks);
            if score < best {
                best = score;
                changed = true;
            } else {
                ranks.insert(v.clone(), r);
            }
        }
        if !changed {
            break;
        }
    }
    ranks
}

/// `adjustCrossLaneSources`.
fn adjust_cross_lane_sources(g: &Graph, ranks: &mut Ranks, lanes: &TopLanes) {
    let mut by_rank: Vec<String> = g.nodes.clone();
    js_sort(&mut by_rank, |a, b| {
        rank(ranks, a)
            .cmp(&rank(ranks, b))
            .then_with(|| utf16_cmp(a, b))
    });
    for v in &by_rank {
        let Some(lane_v) = lanes.of(v) else {
            continue;
        };
        let outs: Vec<&EdgeRef> = g.edges.iter().filter(|e| &e.src == v).collect();
        if outs.is_empty() {
            continue;
        }
        let mut same_succ = false;
        let mut cross = 0;
        for e in &outs {
            match lanes.of(&e.dst) {
                None => same_succ = true,
                Some(l) if l == lane_v => same_succ = true,
                Some(_) => cross += 1,
            }
        }
        if cross == 0 || same_succ {
            continue;
        }
        let mut cross_in = 0;
        let mut same_pred = false;
        for e in g.edges.iter().filter(|e| &e.dst == v) {
            let Some(l) = lanes.of(&e.src) else {
                continue;
            };
            if l == lane_v {
                same_pred = true;
            } else {
                cross_in += 1;
            }
        }
        if cross_in > 0 || !same_pred {
            continue;
        }
        let current = rank(ranks, v);
        let target = current + cross;
        let lb = g
            .edges
            .iter()
            .filter(|e| &e.dst == v)
            .fold(0, |lb, e| lb.max(rank(ranks, &e.src) + 1));
        let new_rank = current.max(lb).max(target);
        if new_rank != current {
            ranks.insert(v.clone(), new_rank);
        }
    }
}

/// `buildDrivingTree`: parents, children and roots.
struct DrivingTree {
    parent: HashMap<String, Option<String>>,
    children: HashMap<String, Vec<String>>,
    roots: Vec<String>,
}

fn driving_tree(graph: &Graph, ranks: &Ranks, lanes: &TopLanes) -> DrivingTree {
    let g = normalize(graph);
    let (mut preds, _) = pred_succ(&g, |_| true);
    for p in preds.values_mut() {
        p.sort_by(|a, b| utf16_cmp(a, b));
    }
    let topo = topo_sort(&g).unwrap_or_else(|| {
        let mut v = g.nodes.clone();
        v.sort_by(|a, b| utf16_cmp(a, b));
        v
    });
    let topo_index: HashMap<String, usize> = topo
        .iter()
        .enumerate()
        .map(|(i, v)| (v.clone(), i))
        .collect();
    let mut parent: HashMap<String, Option<String>> = HashMap::new();
    let mut children: HashMap<String, Vec<String>> =
        g.nodes.iter().map(|v| (v.clone(), Vec::new())).collect();
    for node in &topo {
        let candidates: Vec<&String> = preds
            .get(node)
            .into_iter()
            .flatten()
            .filter(|p| parent.contains_key(*p))
            .collect();
        if !candidates.is_empty() {
            let lane_node = lanes.of(node);
            let mut sorted = candidates.clone();
            js_sort(&mut sorted, |a, b| {
                let sa = lanes.of(a).is_some_and(|l| Some(l) == lane_node);
                let sb = lanes.of(b).is_some_and(|l| Some(l) == lane_node);
                if sa != sb {
                    return if sa {
                        Ordering::Less
                    } else {
                        Ordering::Greater
                    };
                }
                if let (Some(ra), Some(rb)) = (ranks.get(*a), ranks.get(*b))
                    && ra != rb
                {
                    return rb.cmp(ra);
                }
                let ia = topo_index.get(*a).copied().unwrap_or(0);
                let ib = topo_index.get(*b).copied().unwrap_or(0);
                if ia != ib {
                    return ia.cmp(&ib);
                }
                utf16_cmp(a, b)
            });
            let chosen = sorted[0].clone();
            parent.insert(node.clone(), Some(chosen.clone()));
            children.entry(chosen).or_default().push(node.clone());
        } else if !parent.contains_key(node) {
            parent.insert(node.clone(), None);
        }
    }
    for v in &g.nodes {
        parent.entry(v.clone()).or_insert(None);
    }
    let mut seen = HashSet::new();
    let mut roots: Vec<String> = g
        .nodes
        .iter()
        .filter(|v| parent.get(*v).is_none_or(Option::is_none))
        .filter(|v| seen.insert((*v).clone()))
        .cloned()
        .collect();
    js_sort(&mut roots, |a, b| {
        let ta = topo_index.get(a).copied().unwrap_or(0);
        let tb = topo_index.get(b).copied().unwrap_or(0);
        ta.cmp(&tb).then_with(|| utf16_cmp(a, b))
    });
    DrivingTree {
        parent,
        children,
        roots,
    }
}

/// `computeSubtreeCrossCounts`.
fn subtree_cross_counts(
    g: &Graph,
    ranks: &Ranks,
    tree: &DrivingTree,
) -> HashMap<String, HashMap<String, i64>> {
    let nodes = &g.nodes;
    let mut index_of: HashMap<&str, usize> = HashMap::new();
    for (i, v) in nodes.iter().enumerate() {
        index_of.insert(v, i);
    }
    let n = nodes.len();
    let mut parent_idx: Vec<isize> = vec![-1; n];
    let mut depth = vec![0usize; n];
    let mut queue: std::collections::VecDeque<&str> = std::collections::VecDeque::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for v in nodes {
        let p = tree.parent.get(v).cloned().flatten();
        let Some(&idx) = index_of.get(v.as_str()) else {
            continue;
        };
        if p.is_none() {
            parent_idx[idx] = -1;
            depth[idx] = 0;
            if seen.insert(v) {
                queue.push_back(v);
            }
        }
    }
    while let Some(cur) = queue.pop_front() {
        let Some(&ci) = index_of.get(cur) else {
            continue;
        };
        for child in tree.children.get(cur).into_iter().flatten() {
            if seen.contains(child.as_str()) {
                continue;
            }
            let Some(&ch) = index_of.get(child.as_str()) else {
                continue;
            };
            parent_idx[ch] = ci as isize;
            depth[ch] = depth[ci] + 1;
            seen.insert(child);
            queue.push_back(child);
        }
    }
    let max_log = 1.max((n.max(1) as f64).log2().ceil() as usize + 1);
    let mut up: Vec<Vec<isize>> = vec![parent_idx.clone()];
    for k in 1..max_log {
        let prev = &up[k - 1];
        let next: Vec<isize> = (0..n)
            .map(|i| {
                if prev[i] == -1 {
                    -1
                } else {
                    prev[prev[i] as usize]
                }
            })
            .collect();
        up.push(next);
    }
    let lca = |mut a: isize, mut b: isize| -> isize {
        if a == -1 || b == -1 {
            return -1;
        }
        if depth[a as usize] < depth[b as usize] {
            std::mem::swap(&mut a, &mut b);
        }
        let diff = depth[a as usize] - depth[b as usize];
        for (k, row) in up.iter().enumerate() {
            if k < usize::BITS as usize && (diff >> k) & 1 == 1 {
                a = row[a as usize];
                if a == -1 {
                    return -1;
                }
            }
        }
        if a == b {
            return a;
        }
        for row in up.iter().rev() {
            let (ua, ub) = (row[a as usize], row[b as usize]);
            if ua == -1 || ub == -1 {
                continue;
            }
            if ua != ub {
                a = ua;
                b = ub;
            }
        }
        up[0][a as usize]
    };
    let mut own: Vec<Vec<(i64, i64)>> = vec![Vec::new(); n];
    let add = |m: &mut Vec<(i64, i64)>, layer: i64, v: i64| {
        if let Some(e) = m.iter_mut().find(|e| e.0 == layer) {
            e.1 += v;
        } else {
            m.push((layer, v));
        }
    };
    for e in &g.edges {
        let (Some(&ru0), Some(&rv0)) = (ranks.get(&e.src), ranks.get(&e.dst)) else {
            continue;
        };
        let (src, dst, ru, rv) = if ru0 > rv0 {
            (&e.dst, &e.src, rv0, ru0)
        } else {
            (&e.src, &e.dst, ru0, rv0)
        };
        if ru == rv {
            continue;
        }
        let (Some(&ui), Some(&li)) = (index_of.get(src.as_str()), index_of.get(dst.as_str()))
        else {
            continue;
        };
        let l = lca(ui as isize, li as isize);
        if l == -1 {
            continue;
        }
        for layer in ru..rv {
            add(&mut own[l as usize], layer, 1);
        }
    }
    let mut cross: HashMap<String, HashMap<String, i64>> = HashMap::new();
    let mut visited: HashSet<String> = HashSet::new();
    // Post-order over the tree, iteratively: (node, next child).
    let run = |root: &str,
               cross: &mut HashMap<String, HashMap<String, i64>>,
               visited: &mut HashSet<String>| {
        let start_acc = |v: &str| index_of.get(v).map(|&i| own[i].clone()).unwrap_or_default();
        let mut stack: Vec<Frame> = vec![(root.to_owned(), 0, start_acc(root))];
        visited.insert(root.to_owned());
        let mut result: Option<(String, Vec<(i64, i64)>)> = None;
        loop {
            if let Some((child, child_map)) = result.take() {
                let Some(top) = stack.last_mut() else {
                    break;
                };
                let node = top.0.clone();
                if let Some(&pl) = ranks.get(&node) {
                    let mut value = child_map.iter().find(|e| e.0 == pl).map_or(0, |e| e.1);
                    if ranks.get(&child).is_some_and(|&cl| cl > pl) {
                        value += 1;
                    }
                    cross.entry(node).or_default().insert(child, value);
                }
                for (layer, v) in child_map {
                    add(&mut top.2, layer, v);
                }
            }
            let Some(top) = stack.last_mut() else {
                break;
            };
            let kids = tree.children.get(&top.0).map(Vec::as_slice).unwrap_or(&[]);
            if top.1 < kids.len() {
                let child = kids[top.1].clone();
                top.1 += 1;
                visited.insert(child.clone());
                let acc = start_acc(&child);
                stack.push((child, 0, acc));
            } else {
                let Some((node, _, acc)) = stack.pop() else {
                    break;
                };
                if stack.is_empty() {
                    break;
                }
                result = Some((node, acc));
            }
        }
    };
    for r in &tree.roots {
        if !visited.contains(r) {
            run(r, &mut cross, &mut visited);
        }
    }
    for v in nodes {
        if !visited.contains(v) {
            run(v, &mut cross, &mut visited);
        }
    }
    cross
}

/// `buildMultitreeLayerOrder`.
fn multitree_layer_order(g: &Graph, ranks: &Ranks, lanes: &TopLanes) -> Vec<Vec<String>> {
    let mut tree = driving_tree(g, ranks, lanes);
    for v in &g.nodes {
        tree.children.entry(v.clone()).or_default();
    }
    let cross = subtree_cross_counts(g, ranks, &tree);
    let by_rank_then_id = |a: &String, b: &String| {
        let (ra, rb) = (rank(ranks, a), rank(ranks, b));
        if ra == rb {
            utf16_cmp(a, b)
        } else {
            ra.cmp(&rb)
        }
    };
    let mut roots = tree.roots.clone();
    js_sort(&mut roots, by_rank_then_id);
    // `annotateMinimumLayers`, iteratively (post-order with children sorted by rank and id).
    let mut min_layer: HashMap<String, i64> = HashMap::new();
    for root in &roots {
        let mut stack: Vec<(String, Vec<String>, usize, i64)> = Vec::new();
        let kids = |v: &String| {
            let mut c = tree.children.get(v).cloned().unwrap_or_default();
            js_sort(&mut c, by_rank_then_id);
            c
        };
        stack.push((root.clone(), kids(root), 0, rank(ranks, root)));
        while let Some(top) = stack.last_mut() {
            if top.2 < top.1.len() {
                let c = top.1[top.2].clone();
                top.2 += 1;
                let k = kids(&c);
                let r = rank(ranks, &c);
                stack.push((c, k, 0, r));
            } else {
                let Some((v, _, _, m)) = stack.pop() else {
                    break;
                };
                min_layer.insert(v, m);
                if let Some(parent) = stack.last_mut() {
                    parent.3 = parent.3.min(m);
                }
            }
        }
    }
    let order_children = |node: &String| -> Vec<String> {
        let raw = tree.children.get(node).cloned().unwrap_or_default();
        if raw.is_empty() {
            return raw;
        }
        let layer = rank(ranks, node);
        let cm = cross.get(node);
        let mut future: Vec<(String, i64)> = Vec::new();
        let mut present: Vec<String> = Vec::new();
        for c in raw {
            let m = min_layer.get(&c).copied().unwrap_or(layer);
            if m > layer {
                future.push((c, m));
            } else {
                present.push(c);
            }
        }
        js_sort(&mut future, |a, b| {
            if a.1 == b.1 {
                utf16_cmp(&a.0, &b.0)
            } else {
                a.1.cmp(&b.1)
            }
        });
        js_sort(&mut present, |a, b| {
            let ca = cm.and_then(|m| m.get(a)).copied().unwrap_or(0);
            let cb = cm.and_then(|m| m.get(b)).copied().unwrap_or(0);
            if ca != cb {
                return ca.cmp(&cb);
            }
            let ma = min_layer.get(a).copied().unwrap_or(layer);
            let mb = min_layer.get(b).copied().unwrap_or(layer);
            if ma != mb {
                return ma.cmp(&mb);
            }
            utf16_cmp(a, b)
        });
        future.into_iter().map(|f| f.0).chain(present).collect()
    };
    // `emitNodesInTreeOrder`.
    let max_rank = g.nodes.iter().map(|v| rank(ranks, v)).fold(0, i64::max);
    let mut layers: Vec<Vec<String>> = vec![Vec::new(); (max_rank + 1).max(0) as usize];
    let put = |layers: &mut Vec<Vec<String>>, v: &String| {
        let l = rank(ranks, v).max(0) as usize;
        if layers.len() <= l {
            layers.resize(l + 1, Vec::new());
        }
        layers[l].push(v.clone());
    };
    let mut emitted: HashSet<String> = HashSet::new();
    for root in &roots {
        let mut stack: Vec<String> = vec![root.clone()];
        while let Some(v) = stack.pop() {
            if !emitted.insert(v.clone()) {
                continue;
            }
            put(&mut layers, &v);
            for c in order_children(&v).into_iter().rev() {
                stack.push(c);
            }
        }
    }
    for v in &g.nodes {
        if emitted.insert(v.clone()) {
            put(&mut layers, v);
        }
    }
    layers
        .into_iter()
        .map(|l| {
            let mut seen = HashSet::new();
            l.into_iter().filter(|v| seen.insert(v.clone())).collect()
        })
        .collect()
}

/// `makeProperLayering`: the layering with placeholders and the graph with them.
fn make_proper(layers0: &[Vec<String>], ranks0: &Ranks, g0: &Graph) -> (Vec<Vec<String>>, Graph) {
    let g = normalize(g0);
    let mut ranks = ranks0.clone();
    let mut layers: Vec<Vec<String>> = layers0.to_vec();
    let mut by_id = g.by_id.clone();
    let mut dummies: Vec<String> = Vec::new();
    let mut seq = 0;
    let mut sorted = g.edges.clone();
    js_sort(&mut sorted, |a, b| {
        if a.id == b.id {
            if a.src == b.src {
                utf16_cmp(&a.dst, &b.dst)
            } else {
                utf16_cmp(&a.src, &b.src)
            }
        } else {
            utf16_cmp(&a.id, &b.id)
        }
    });
    let mut edges = Vec::new();
    for e in sorted {
        let ru = rank(&ranks, &e.src);
        let rv = rank(&ranks, &e.dst);
        if rv - ru <= 1 {
            edges.push(e);
            continue;
        }
        let mut prev = e.src.clone();
        for (k, l) in (ru + 1..rv).enumerate() {
            let id = format!("\0placeholder\0{seq}");
            seq += 1;
            by_id.insert(
                id.clone(),
                GNode {
                    node: None,
                    is_group: false,
                    is_dummy: true,
                    width: 0.0,
                    height: 0.0,
                },
            );
            dummies.push(id.clone());
            let l = l.max(0) as usize;
            while layers.len() <= l {
                layers.push(Vec::new());
            }
            layers[l].push(id.clone());
            ranks.insert(id.clone(), l as i64);
            edges.push(EdgeRef {
                id: format!("{}#{k}", e.id),
                src: prev,
                dst: id.clone(),
                r: e.r,
            });
            prev = id;
        }
        edges.push(EdgeRef {
            id: format!("{}#{}", e.id, (rv - ru - 1).max(0)),
            src: prev,
            dst: e.dst.clone(),
            r: e.r,
        });
    }
    let existing: HashSet<&String> = g.nodes.iter().collect();
    let mut nodes = g.nodes.clone();
    nodes.extend(dummies.into_iter().filter(|d| !existing.contains(d)));
    (
        layers,
        Graph {
            nodes,
            edges,
            by_id,
        },
    )
}

fn median(values: &[usize]) -> f64 {
    let n = values.len();
    if n == 0 {
        return f64::INFINITY;
    }
    let mut a = values.to_vec();
    a.sort_unstable();
    if n % 2 == 1 {
        a[(n - 1) / 2] as f64
    } else {
        0.5 * (a[n / 2 - 1] + a[n / 2]) as f64
    }
}

fn barycenter(values: &[usize]) -> f64 {
    if values.is_empty() {
        f64::INFINITY
    } else {
        values.iter().sum::<usize>() as f64 / values.len() as f64
    }
}

fn index_of(layer: &[String]) -> HashMap<&str, usize> {
    let mut m = HashMap::new();
    for (i, v) in layer.iter().enumerate() {
        m.insert(v.as_str(), i);
    }
    m
}

fn crossings_adjacent(upper: &[String], lower: &[String], edges: &[&EdgeRef]) -> usize {
    let us: HashSet<&str> = upper.iter().map(String::as_str).collect();
    let ui = index_of(upper);
    let li = index_of(lower);
    let mut pairs: Vec<(usize, usize)> = edges
        .iter()
        .filter(|e| us.contains(e.src.as_str()) && li.contains_key(e.dst.as_str()))
        .map(|e| (ui[e.src.as_str()], li[e.dst.as_str()]))
        .collect();
    pairs.sort_unstable();
    let mut vs: Vec<usize> = pairs.into_iter().map(|p| p.1).collect();
    count_inversions(&mut vs)
}

fn sort_by_heuristic(
    nodes: &[String],
    neighbours: &HashMap<String, Vec<usize>>,
    current: &HashMap<&str, usize>,
) -> Vec<String> {
    let mut v = nodes.to_vec();
    let empty = Vec::new();
    js_sort(&mut v, |a, b| {
        let sa = median(neighbours.get(a).unwrap_or(&empty));
        let sb = median(neighbours.get(b).unwrap_or(&empty));
        if sa == sb {
            let ia = current.get(a.as_str()).copied().unwrap_or(0);
            let ib = current.get(b.as_str()).copied().unwrap_or(0);
            return if ia != ib {
                ia.cmp(&ib)
            } else {
                utf16_cmp(a, b)
            };
        }
        if !sa.is_finite() {
            return Ordering::Greater;
        }
        if !sb.is_finite() {
            return Ordering::Less;
        }
        jsnum::cmp(sa - sb)
    });
    v
}

fn reorder_layer(
    fixed: &[String],
    target: &[String],
    edges: &[EdgeRef],
    down: bool,
    lanes: &TopLanes,
    lane_order: &[String],
) -> Vec<String> {
    let fi = index_of(fixed);
    let ci = index_of(target);
    let mut neighbours: HashMap<String, Vec<usize>> =
        target.iter().map(|v| (v.clone(), Vec::new())).collect();
    for e in edges {
        if down {
            if let (Some(&p), Some(list)) = (fi.get(e.src.as_str()), neighbours.get_mut(&e.dst)) {
                list.push(p);
            }
        } else if let (Some(&p), Some(list)) = (fi.get(e.dst.as_str()), neighbours.get_mut(&e.src))
        {
            list.push(p);
        }
    }
    if lane_order.is_empty() {
        return sort_by_heuristic(target, &neighbours, &ci);
    }
    let mut by_lane: Vec<(Option<String>, Vec<String>)> = Vec::new();
    for id in target {
        let lane = lanes.of(id).map(str::to_owned);
        match by_lane.iter_mut().find(|(l, _)| *l == lane) {
            Some((_, v)) => v.push(id.clone()),
            None => by_lane.push((lane, vec![id.clone()])),
        }
    }
    let mut result: Vec<String> = Vec::new();
    for lane in lane_order {
        if let Some((_, nodes)) = by_lane.iter().find(|(l, _)| l.as_deref() == Some(lane))
            && !nodes.is_empty()
        {
            result.extend(sort_by_heuristic(nodes, &neighbours, &ci));
        }
    }
    if let Some((_, nulls)) = by_lane.iter().find(|(l, _)| l.is_none())
        && !nulls.is_empty()
    {
        let empty = Vec::new();
        for nid in sort_by_heuristic(nulls, &neighbours, &ci) {
            let bc = barycenter(neighbours.get(&nid).unwrap_or(&empty));
            let mut best = result.len();
            if bc.is_finite() {
                for (i, rid) in result.iter().enumerate() {
                    if bc < barycenter(neighbours.get(rid).unwrap_or(&empty)) {
                        best = i;
                        break;
                    }
                }
            }
            result.insert(best, nid);
        }
    }
    result
}

fn transpose_improve(
    upper: &[String],
    current: &[String],
    edges: &[EdgeRef],
    next: Option<&[String]>,
    lanes: &TopLanes,
) -> Vec<String> {
    let mut best = current.to_vec();
    let us: HashSet<&str> = upper.iter().map(String::as_str).collect();
    let ls: HashSet<&str> = current.iter().map(String::as_str).collect();
    let edges_in: Vec<&EdgeRef> = edges
        .iter()
        .filter(|e| us.contains(e.src.as_str()) && ls.contains(e.dst.as_str()))
        .collect();
    let edges_out: Option<Vec<&EdgeRef>> = next.map(|n| {
        let ns: HashSet<&str> = n.iter().map(String::as_str).collect();
        edges
            .iter()
            .filter(|e| ls.contains(e.src.as_str()) && ns.contains(e.dst.as_str()))
            .collect()
    });
    let score = |order: &[String]| {
        let mut s = crossings_adjacent(upper, order, &edges_in);
        if let (Some(out), Some(n)) = (&edges_out, next) {
            s += crossings_adjacent(order, n, out);
        }
        s
    };
    let lane_of: HashMap<&str, Option<&str>> = current
        .iter()
        .map(|id| (id.as_str(), lanes.of(id)))
        .collect();
    let mut improved = true;
    let mut best_score = score(&best);
    while improved {
        improved = false;
        for i in 0..best.len().saturating_sub(1) {
            if lane_of.get(best[i].as_str()) != lane_of.get(best[i + 1].as_str()) {
                continue;
            }
            best.swap(i, i + 1);
            let s = score(&best);
            if s < best_score {
                best_score = s;
                improved = true;
            } else {
                best.swap(i, i + 1);
            }
        }
    }
    best
}

/// `orderLayers`.
fn order_layers(
    layers0: &[Vec<String>],
    g: &Graph,
    lanes: &TopLanes,
    lane_order: &[String],
) -> Vec<Vec<String>> {
    let mut layers = layers0.to_vec();
    let edges = &g.edges;
    for _ in 0..3 {
        for i in 1..layers.len() {
            layers[i] = reorder_layer(&layers[i - 1], &layers[i], edges, true, lanes, lane_order);
            let next = layers.get(i + 1).cloned();
            layers[i] =
                transpose_improve(&layers[i - 1], &layers[i], edges, next.as_deref(), lanes);
        }
        for i in (0..layers.len().saturating_sub(1)).rev() {
            layers[i] = reorder_layer(&layers[i + 1], &layers[i], edges, false, lanes, lane_order);
            let prev = if i > 0 {
                Some(layers[i - 1].clone())
            } else {
                None
            };
            layers[i] =
                transpose_improve(&layers[i + 1], &layers[i], edges, prev.as_deref(), lanes);
        }
    }
    layers
}

/// `laneOrdering.ts`: `optimizeTopLaneOrder`.
fn optimize_top_lane_order(layout: &Layout, g: &Graph, lanes: &TopLanes) -> Vec<String> {
    const RESTARTS: usize = 8;
    let source = top_lane_order(layout);
    if source.len() < 2 {
        return source;
    }
    let source_index: HashMap<&str, usize> = source
        .iter()
        .enumerate()
        .map(|(i, l)| (l.as_str(), i))
        .collect();
    let mut weights: Vec<(String, String, usize)> = Vec::new();
    for e in &layout.edges {
        if e.is_layout_only || e.start.is_empty() || e.end.is_empty() {
            continue;
        }
        if !g.by_id.contains_key(&e.start) || !g.by_id.contains_key(&e.end) {
            continue;
        }
        let (Some(la), Some(lb)) = (lanes.of(&e.start), lanes.of(&e.end)) else {
            continue;
        };
        if la == lb {
            continue;
        }
        let (Some(&ia), Some(&ib)) = (source_index.get(la), source_index.get(lb)) else {
            continue;
        };
        let (a, b) = if ia <= ib { (la, lb) } else { (lb, la) };
        match weights.iter_mut().find(|w| w.0 == a && w.1 == b) {
            Some(w) => w.2 += 1,
            None => weights.push((a.to_owned(), b.to_owned(), 1)),
        }
    }
    if weights.is_empty() {
        return source;
    }
    let cost = |order: &[String]| -> usize {
        let pos: HashMap<&str, usize> = order
            .iter()
            .enumerate()
            .map(|(i, l)| (l.as_str(), i))
            .collect();
        weights
            .iter()
            .filter_map(|(a, b, w)| Some(w * pos.get(a.as_str())?.abs_diff(*pos.get(b.as_str())?)))
            .sum()
    };
    let distance = |order: &[String]| -> usize {
        order
            .iter()
            .enumerate()
            .map(|(i, l)| i.abs_diff(source_index.get(l.as_str()).copied().unwrap_or(i)))
            .sum()
    };
    let greedy = |start: Vec<String>| -> (Vec<String>, usize, usize) {
        let mut order = start;
        let mut c = cost(&order);
        let mut changed = true;
        let mut sweeps = 0;
        let max = order.len().max(1);
        while changed && sweeps < max {
            changed = false;
            sweeps += 1;
            for i in 0..order.len() - 1 {
                order.swap(i, i + 1);
                let n = cost(&order);
                if n < c {
                    c = n;
                    changed = true;
                } else {
                    order.swap(i, i + 1);
                }
            }
        }
        let d = distance(&order);
        (order, c, d)
    };
    let mut best = greedy(source.clone());
    let mut sig = weights.clone();
    js_sort(&mut sig, |x, y| {
        if x.0 == y.0 {
            utf16_cmp(&x.1, &y.1)
        } else {
            utf16_cmp(&x.0, &y.0)
        }
    });
    let signature = sig
        .iter()
        .map(|(a, b, w)| format!("{a}:{b}:{w}"))
        .collect::<Vec<_>>()
        .join("|");
    for r in 0..RESTARTS {
        let seed = fnv(&format!("{}#{signature}#{r}", source.join("|")));
        let candidate = greedy(shuffle(&source, seed));
        if candidate.1 < best.1 || (candidate.1 == best.1 && candidate.2 < best.2) {
            best = candidate;
        }
    }
    best.0
}

/// `hashString` (FNV-1a over UTF-16 code units).
fn fnv(input: &str) -> u32 {
    let mut hash: u32 = 2_166_136_261;
    for u in input.encode_utf16() {
        hash ^= u32::from(u);
        hash = hash.wrapping_mul(16_777_619);
    }
    hash
}

/// `deterministicShuffle` with `mulberry32`.
fn shuffle(order: &[String], seed: u32) -> Vec<String> {
    let mut v = order.to_vec();
    let mut state = seed;
    let mut random = move || {
        state = state.wrapping_add(0x6d2b_79f5);
        let mut t = state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    };
    for i in (1..v.len()).rev() {
        let j = (random() * (i + 1) as f64).floor() as usize;
        v.swap(i, j.min(i));
    }
    v
}

/// `sugiyamaLayout`: the ordered layers, the coordinates and the automatic lane order.
pub fn sugiyama(
    layout: &Layout,
    g: &Graph,
    opts: &LayoutOptions,
) -> (Vec<Vec<String>>, Coordinates, Option<Vec<String>>) {
    let g0 = normalize(g);
    let lanes = TopLanes::new(layout, &g0);
    let lane_order = opts
        .automatic_lane_ordering
        .then(|| optimize_top_lane_order(layout, &g0, &lanes));
    let acyclic = remove_cycles(&g0);
    let (layers, ranks) = if opts.ignore_cross_lane_edges {
        layers_lane_aware_compact(&acyclic, &lanes, &opts.direction)
    } else {
        layers_gravity(
            &acyclic,
            &lanes,
            true,
            false,
            opts.optimize_ranks_by_crossings,
        )
    };
    let (proper, with_dummies) = make_proper(&layers, &ranks, &acyclic);
    let order = resolve_top_lane_order(layout, lane_order.as_deref());
    let ordered = order_layers(&proper, &with_dummies, &lanes, &order);
    let coordinates = coords::assign(
        layout,
        &ordered,
        &with_dummies,
        &lanes,
        &coords::CoordOptions {
            layer_gap: opts.layer_gap,
            node_gap: opts.node_gap,
            lane_gap: opts.lane_gap,
            direction: opts.direction.clone(),
            lane_order: order,
        },
    );
    (ordered, coordinates, lane_order)
}
