// Ported from dagre-d3-es 7.0.14 (as Mermaid 12.3.0 bundles it), `src/dagre/position/index.js`
// and `position/bk.js`.
// dagre and graphlib: Copyright (c) 2012-2014 Chris Pettitt; dagre-d3-es: Copyright (c)
// 2022-2024 Thibaut Lassalle, David Newell, Alois Klink, Sidharth Vinod and dagre-es
// contributors. MIT License (see THIRD_PARTY_NOTICES).

//! Coordinates: y by rank, x by Brandes and Köpf's algorithm (with dagre's changes).

use std::collections::{HashMap, HashSet};

use super::graph::{Graph, Id};
use super::{Dummy, LabelPos, Layout, Side};

/// `Math.max`, which is NaN when either is.
pub(crate) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `Math.min`, which is NaN when either is.
pub(crate) fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// lodash's `_.max` / `_.min` of numbers: NaN skipped, `None` when none is left.
fn extreme(values: impl Iterator<Item = f64>, max: bool) -> Option<f64> {
    values
        .filter(|v| !v.is_nan())
        .fold(None, |acc, v| match acc {
            None => Some(v),
            Some(a) if (max && v > a) || (!max && v < a) => Some(v),
            a => a,
        })
}

/// `position(g)`.
pub(crate) fn position(l: &mut Layout) {
    position_y(l);
    let xs = position_x(l);
    for (v, x) in xs {
        l.node_mut(v).x = x;
    }
}

/// `positionY`: each rank below the previous one, nodes centred on the tallest.
fn position_y(l: &mut Layout) {
    let layering = l.layer_matrix();
    let rank_sep = l.config.ranksep;
    let mut prev_y = 0.0;
    for layer in layering {
        let max_height = extreme(layer.iter().map(|&v| l.node(v).height), true).unwrap_or(f64::NAN);
        for &v in &layer {
            l.node_mut(v).y = prev_y + max_height / 2.0;
        }
        prev_y += max_height + rank_sep;
    }
}

type Conflicts = HashSet<(u32, u32)>;

fn conflict_key(v: Id, w: Id) -> (u32, u32) {
    let (a, b) = (v.number(), w.number());
    (a.min(b), a.max(b))
}

/// `findType1Conflicts`: non-inner segments that cross inner segments.
fn find_type1_conflicts(l: &Layout, layering: &[Vec<Id>]) -> Conflicts {
    let mut conflicts = Conflicts::new();
    for pair in layering.windows(2) {
        let (prev, layer) = (&pair[0], &pair[1]);
        let mut k0 = 0;
        let mut scan_pos = 0;
        let last = layer.last().copied();
        for (i, &v) in layer.iter().enumerate() {
            let w = other_inner_segment_node(l, v);
            let k1 = w.map_or(prev.len(), |w| l.node(w).order);
            if w.is_some() || Some(v) == last {
                for &scan in &layer[scan_pos..=i] {
                    for u in l.g.predecessors(scan) {
                        let u_label = l.node(u);
                        let u_pos = u_label.order;
                        if (u_pos < k0 || k1 < u_pos)
                            && !(u_label.is_dummy() && l.node(scan).is_dummy())
                        {
                            conflicts.insert(conflict_key(u, scan));
                        }
                    }
                }
                scan_pos = i + 1;
                k0 = k1;
            }
        }
    }
    conflicts
}

/// `findType2Conflicts`: inner segments that cross a cluster's border segments.
fn find_type2_conflicts(l: &Layout, layering: &[Vec<Id>], conflicts: &mut Conflicts) {
    // `scan`; a bound that is `undefined` compares false.
    let scan = |conflicts: &mut Conflicts,
                south: &[Id],
                from: usize,
                to: usize,
                prev: Option<f64>,
                next: Option<f64>| {
        for &v in south.iter().take(to).skip(from) {
            if !l.node(v).is_dummy() {
                continue;
            }
            for u in l.g.predecessors(v) {
                let u_node = l.node(u);
                let order = u_node.order as f64;
                if u_node.is_dummy()
                    && (prev.is_some_and(|p| order < p) || next.is_some_and(|n| order > n))
                {
                    conflicts.insert(conflict_key(u, v));
                }
            }
        }
    };
    for pair in layering.windows(2) {
        let (north, south) = (&pair[0], &pair[1]);
        let mut prev_north_pos = Some(-1.0);
        let mut next_north_pos: Option<f64> = None;
        let mut south_pos = 0;
        for (lookahead, &v) in south.iter().enumerate() {
            if l.node(v).dummy == Dummy::Border
                && let Some(&p) = l.g.predecessors(v).first()
            {
                next_north_pos = Some(l.node(p).order as f64);
                scan(
                    conflicts,
                    south,
                    south_pos,
                    lookahead,
                    prev_north_pos,
                    next_north_pos,
                );
                south_pos = lookahead;
                prev_north_pos = next_north_pos;
            }
            scan(
                conflicts,
                south,
                south_pos,
                south.len(),
                next_north_pos,
                Some(north.len() as f64),
            );
        }
    }
}

fn other_inner_segment_node(l: &Layout, v: Id) -> Option<Id> {
    if !l.node(v).is_dummy() {
        return None;
    }
    l.g.predecessors(v)
        .into_iter()
        .find(|&u| l.node(u).is_dummy())
}

/// `verticalAlignment`: blocks of nodes aligned with a median neighbour.
fn vertical_alignment(
    l: &Layout,
    layering: &[Vec<Id>],
    conflicts: &Conflicts,
    up: bool,
) -> (HashMap<Id, Id>, HashMap<Id, Id>) {
    let mut root = HashMap::new();
    let mut align = HashMap::new();
    let mut pos = HashMap::new();
    for layer in layering {
        for (order, &v) in layer.iter().enumerate() {
            root.insert(v, v);
            align.insert(v, v);
            pos.insert(v, order);
        }
    }
    for layer in layering {
        let mut prev_idx: i64 = -1;
        for &v in layer {
            let mut ws = if up {
                l.g.predecessors(v)
            } else {
                l.g.successors(v)
            };
            if ws.is_empty() {
                continue;
            }
            ws.sort_by_key(|w| pos.get(w).copied().unwrap_or(usize::MAX));
            let mp = (ws.len() - 1) as f64 / 2.0;
            for &w in &ws[(mp.floor() as usize)..=(mp.ceil() as usize)] {
                let Some(&w_pos) = pos.get(&w) else { continue };
                if align.get(&v) == Some(&v)
                    && prev_idx < w_pos as i64
                    && !conflicts.contains(&conflict_key(v, w))
                {
                    let w_root = root.get(&w).copied().unwrap_or(w);
                    align.insert(w, v);
                    root.insert(v, w_root);
                    align.insert(v, w_root);
                    prev_idx = w_pos as i64;
                }
            }
        }
    }
    (root, align)
}

/// `sep(nodeSep, edgeSep, reverseSep)(g, v, w)`.
fn sep(l: &Layout, v: Id, w: Id, reverse: bool) -> f64 {
    let (nodesep, edgesep) = (l.config.nodesep, l.config.edgesep);
    let v_label = l.node(v);
    let w_label = l.node(w);
    let mut sum = v_label.width / 2.0;
    let delta = match v_label.labelpos {
        Some(LabelPos::L) => -v_label.width / 2.0,
        Some(LabelPos::R) => v_label.width / 2.0,
        _ => 0.0,
    };
    if delta != 0.0 && !delta.is_nan() {
        sum += if reverse { delta } else { -delta };
    }
    sum += if v_label.dummy != Dummy::None {
        edgesep
    } else {
        nodesep
    } / 2.0;
    sum += if w_label.dummy != Dummy::None {
        edgesep
    } else {
        nodesep
    } / 2.0;
    sum += w_label.width / 2.0;
    let delta = match w_label.labelpos {
        Some(LabelPos::L) => w_label.width / 2.0,
        Some(LabelPos::R) => -w_label.width / 2.0,
        _ => 0.0,
    };
    if delta != 0.0 && !delta.is_nan() {
        sum += if reverse { delta } else { -delta };
    }
    sum
}

/// `horizontalCompaction`: block coordinates, smallest first, then pushed right.
fn horizontal_compaction(
    l: &Layout,
    layering: &[Vec<Id>],
    root: &HashMap<Id, Id>,
    align: &HashMap<Id, Id>,
    reverse: bool,
) -> HashMap<Id, f64> {
    let root_of = |v: Id| root.get(&v).copied().unwrap_or(v);
    // `buildBlockGraph`.
    let mut block: Graph<(), f64> = Graph::new(true, false, false);
    for layer in layering {
        let mut u: Option<Id> = None;
        for &v in layer {
            let v_root = root_of(v);
            block.ensure_node(v_root);
            if let Some(u) = u {
                let u_root = root_of(u);
                let prev = block
                    .edge(&l.ids, u_root, v_root, None)
                    .copied()
                    .unwrap_or(0.0);
                let s = js_max(
                    sep(l, v, u, reverse),
                    if prev.is_nan() { 0.0 } else { prev },
                );
                block.set_edge(&l.ids, u_root, v_root, None, s);
            }
            u = Some(v);
        }
    }
    let mut xs: HashMap<Id, f64> = HashMap::new();
    let iterate = |xs: &mut HashMap<Id, f64>, forward: bool| {
        let mut stack = block.nodes();
        let mut visited = HashSet::new();
        // `while (elem)`: an empty id stops it.
        while let Some(elem) = stack.pop() {
            if l.ids.name(elem).is_empty() {
                break;
            }
            if visited.contains(&elem) {
                if forward {
                    let x = block.in_edges(elem).iter().fold(0.0, |acc, &e| {
                        let from = xs.get(&e.v).copied().unwrap_or(f64::NAN);
                        js_max(acc, from + block.label(&l.ids, e).copied().unwrap_or(0.0))
                    });
                    xs.insert(elem, x);
                } else {
                    let min = block.out_edges(elem).iter().fold(f64::INFINITY, |acc, &e| {
                        let to = xs.get(&e.w).copied().unwrap_or(f64::NAN);
                        js_min(acc, to - block.label(&l.ids, e).copied().unwrap_or(0.0))
                    });
                    // A border on the side compaction pushes towards stays.
                    let border = if reverse { Side::Left } else { Side::Right };
                    if min != f64::INFINITY && l.node(elem).border_type != Some(border) {
                        let x = xs.get(&elem).copied().unwrap_or(f64::NAN);
                        xs.insert(elem, js_max(x, min));
                    }
                }
            } else {
                visited.insert(elem);
                stack.push(elem);
                stack.extend(if forward {
                    block.predecessors(elem)
                } else {
                    block.successors(elem)
                });
            }
        }
    };
    iterate(&mut xs, true);
    iterate(&mut xs, false);
    for &v in align.values() {
        let x = xs.get(&root_of(v)).copied().unwrap_or(f64::NAN);
        xs.insert(v, x);
    }
    xs
}

/// `positionX`: the balanced x of the four alignments.
fn position_x(l: &Layout) -> Vec<(Id, f64)> {
    let layering = l.layer_matrix();
    let mut conflicts = find_type1_conflicts(l, &layering);
    find_type2_conflicts(l, &layering, &mut conflicts);
    let mut xss: Vec<HashMap<Id, f64>> = Vec::with_capacity(4);
    for up in [true, false] {
        let mut adjusted: Vec<Vec<Id>> = if up {
            layering.clone()
        } else {
            layering.iter().rev().cloned().collect()
        };
        for right in [false, true] {
            if right {
                adjusted = adjusted
                    .into_iter()
                    .map(|mut layer| {
                        layer.reverse();
                        layer
                    })
                    .collect();
            }
            let (root, align) = vertical_alignment(l, &adjusted, &conflicts, up);
            let mut xs = horizontal_compaction(l, &adjusted, &root, &align, right);
            if right {
                for x in xs.values_mut() {
                    *x = -*x;
                }
            }
            xss.push(xs);
        }
    }
    // `findSmallestWidthAlignment`.
    let mut smallest: Option<(usize, f64)> = None;
    for (i, xs) in xss.iter().enumerate() {
        let mut max = f64::NEG_INFINITY;
        let mut min = f64::INFINITY;
        for (&v, &x) in xs {
            let half = l.node(v).width / 2.0;
            max = js_max(x + half, max);
            min = js_min(x - half, min);
        }
        let width = max - min;
        if !width.is_nan() && smallest.is_none_or(|(_, w)| width < w) {
            smallest = Some((i, width));
        }
    }
    // `alignCoordinates`.
    if let Some((k, _)) = smallest {
        let to_min = extreme(xss[k].values().copied(), false);
        let to_max = extreme(xss[k].values().copied(), true);
        for (i, xs) in xss.iter_mut().enumerate() {
            if i == k {
                continue;
            }
            let left = i % 2 == 0;
            let delta = if left {
                to_min.unwrap_or(f64::NAN)
                    - extreme(xs.values().copied(), false).unwrap_or(f64::NAN)
            } else {
                to_max.unwrap_or(f64::NAN) - extreme(xs.values().copied(), true).unwrap_or(f64::NAN)
            };
            if delta != 0.0 && !delta.is_nan() {
                for x in xs.values_mut() {
                    *x += delta;
                }
            }
        }
    }
    // `balance` without `align`: the mean of the two middle values.
    xss[0]
        .keys()
        .map(|&v| {
            let mut vals: Vec<f64> = xss
                .iter()
                .map(|xs| xs.get(&v).copied().unwrap_or(f64::NAN))
                .collect();
            vals.sort_by(|a, b| match (a.is_nan(), b.is_nan()) {
                (false, false) => a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal),
                (x, y) => x.cmp(&y),
            });
            (v, (vals[1] + vals[2]) / 2.0)
        })
        .collect()
}
