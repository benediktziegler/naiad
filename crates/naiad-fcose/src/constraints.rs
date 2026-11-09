// Ported from cose-base 2.2.0, `src/ConstraintHandler.js` (the enforcement of alignment and
// relative placement constraints; fcose's path without a randomized start does not transform
// the draft layout) and `src/CoSELayout.js` (`initConstraintVariables` and
// `updateDisplacements`).
// cose-base: Copyright (c) 2018 - present, iVis-at-Bilkent. MIT License (see THIRD_PARTY_NOTICES).

//! Constraints: enforced once on the starting positions, then kept on every move.

use std::collections::VecDeque;

use crate::layout::Layout;
use crate::omap::{OMap, OSet};
use crate::{Constraints, Error, Relative};

fn node(l: &Layout, id: &str) -> Result<usize, Error> {
    l.id_to_node
        .get(id)
        .copied()
        .ok_or_else(|| Error::UnknownNode(id.to_owned()))
}

/// An edge of a constraint DAG: `{id, gap, direction}`.
#[derive(Debug, Clone)]
struct Adjacent {
    id: String,
    gap: f64,
    horizontal: bool,
}

/// The simple nodes' centres, by index (`nodeIndexes`, `xCoords`, `yCoords`).
struct Coords {
    index: OMap<usize>,
    x: Vec<f64>,
    y: Vec<f64>,
}

impl Coords {
    fn at(&self, id: &str, horizontal: bool, dummies: &OMap<f64>) -> f64 {
        match self.index.get(id) {
            Some(&i) => {
                if horizontal {
                    self.x[i]
                } else {
                    self.y[i]
                }
            }
            None => dummies.get(id).copied().unwrap_or(f64::NAN),
        }
    }

    fn get(&self, id: &str, horizontal: bool) -> Result<f64, Error> {
        let i = *self
            .index
            .get(id)
            .ok_or_else(|| Error::UnknownNode(id.to_owned()))?;
        Ok(if horizontal { self.x[i] } else { self.y[i] })
    }

    fn set(&mut self, id: &str, horizontal: bool, v: f64) {
        if let Some(&i) = self.index.get(id) {
            if horizontal {
                self.x[i] = v;
            } else {
                self.y[i] = v;
            }
        }
    }
}

/// `dagToUndirected`.
fn undirected(dag: &OMap<Vec<Adjacent>>) -> OMap<Vec<Adjacent>> {
    let mut u: OMap<Vec<Adjacent>> = OMap::default();
    for k in dag.keys() {
        u.set(k, Vec::new());
    }
    for (k, adj) in dag.iter() {
        for a in adj {
            if let Some(v) = u.get_mut(k) {
                v.push(a.clone());
            }
            if let Some(v) = u.get_mut(&a.id) {
                v.push(Adjacent {
                    id: k.to_owned(),
                    gap: a.gap,
                    horizontal: a.horizontal,
                });
            }
        }
    }
    u
}

/// `dagToReversed`.
fn reversed(dag: &OMap<Vec<Adjacent>>) -> OMap<Vec<Adjacent>> {
    let mut r: OMap<Vec<Adjacent>> = OMap::default();
    for k in dag.keys() {
        r.set(k, Vec::new());
    }
    for (k, adj) in dag.iter() {
        for a in adj {
            if let Some(v) = r.get_mut(&a.id) {
                v.push(Adjacent {
                    id: k.to_owned(),
                    gap: a.gap,
                    horizontal: a.horizontal,
                });
            }
        }
    }
    r
}

/// `findComponents`.
fn components(graph: &OMap<Vec<Adjacent>>) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut visited = OSet::default();
    for key in graph.keys() {
        if visited.has(key) {
            continue;
        }
        let mut comp = vec![key.to_owned()];
        let mut queue = VecDeque::from([key.to_owned()]);
        visited.add(key);
        while let Some(cur) = queue.pop_front() {
            for nb in graph.get(&cur).into_iter().flatten() {
                if !visited.has(&nb.id) {
                    queue.push_back(nb.id.clone());
                    visited.add(&nb.id);
                    comp.push(nb.id.clone());
                }
            }
        }
        out.push(comp);
    }
    out
}

/// `findAppropriatePositionForRelativePlacement` in the enforcement phase (with an empty set
/// of fixed nodes).
fn place(
    graph: &OMap<Vec<Adjacent>>,
    horizontal: bool,
    coords: &Coords,
    dummies: &OMap<f64>,
    sources: &[Vec<String>],
) -> OMap<f64> {
    let mut in_degrees: OMap<usize> = OMap::default();
    for k in graph.keys() {
        in_degrees.set(k, 0);
    }
    for (_, adj) in graph.iter() {
        for a in adj {
            let d = in_degrees.get(&a.id).copied().unwrap_or(0);
            in_degrees.set(&a.id, d + 1);
        }
    }
    let mut position: OMap<f64> = OMap::default();
    let mut past: OMap<OSet> = OMap::default();
    let mut queue = VecDeque::new();
    for (key, &d) in in_degrees.iter() {
        if d == 0 {
            queue.push_back(key.to_owned());
        } else {
            position.set(key, f64::NEG_INFINITY);
        }
        let mut s = OSet::default();
        s.add(key);
        past.set(key, s);
    }
    for component in sources {
        let mut p = 0.0;
        for id in component {
            p += coords.at(id, horizontal, dummies);
        }
        p /= component.len() as f64;
        for id in component {
            position.set(id, p);
        }
    }
    while let Some(cur) = queue.pop_front() {
        for nb in graph.get(&cur).into_iter().flatten() {
            let here = position.get(&cur).copied().unwrap_or(f64::NAN);
            let there = position.get(&nb.id).copied().unwrap_or(f64::NAN);
            if there < here + nb.gap {
                position.set(&nb.id, here + nb.gap);
            }
            let d = in_degrees.get(&nb.id).copied().unwrap_or(0).wrapping_sub(1);
            in_degrees.set(&nb.id, d);
            if d == 0 {
                queue.push_back(nb.id.clone());
            }
            let mut union = past.get(&cur).cloned().unwrap_or_default();
            for m in past.get(&nb.id).into_iter().flat_map(OSet::iter) {
                union.add(m);
            }
            past.set(&nb.id, union);
        }
    }
    // Readjust each component (of sinks' pasts) to its former centre.
    let sinks: Vec<&str> = graph
        .iter()
        .filter(|(_, v)| v.is_empty())
        .map(|(k, _)| k)
        .collect();
    let mut comps: Vec<OSet> = Vec::new();
    for (key, value) in past.iter() {
        if !sinks.contains(&key) {
            continue;
        }
        let first = value.first();
        let mut exist_at = None;
        for (i, c) in comps.iter().enumerate() {
            if first.is_some_and(|f| c.has(f)) {
                exist_at = Some(i);
            }
        }
        match exist_at {
            None => comps.push(value.clone()),
            Some(i) => {
                for m in value.iter() {
                    comps[i].add(m);
                }
            }
        }
    }
    for comp in &comps {
        let (mut min_b, mut min_a) = (f64::INFINITY, f64::INFINITY);
        let (mut max_b, mut max_a) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for id in comp.iter() {
            let before = coords.at(id, horizontal, dummies);
            let after = position.get(id).copied().unwrap_or(f64::NAN);
            if before < min_b {
                min_b = before;
            }
            if before > max_b {
                max_b = before;
            }
            if after < min_a {
                min_a = after;
            }
            if after > max_a {
                max_a = after;
            }
        }
        let diff = (min_b + max_b) / 2.0 - (min_a + max_a) / 2.0;
        for id in comp.iter() {
            let v = position.get(id).copied().unwrap_or(f64::NAN);
            position.set(id, v + diff);
        }
    }
    position
}

/// The average centre of a set of nodes (`calculateAvgPosition`).
fn average(coords: &Coords, set: &OSet, horizontal: bool) -> Result<f64, Error> {
    let mut sum = 0.0;
    for id in set.iter() {
        sum += coords.get(id, horizontal)?;
    }
    Ok(sum / set.len() as f64)
}

fn set_of(ids: &[String]) -> OSet {
    let mut s = OSet::default();
    for id in ids {
        s.add(id);
    }
    s
}

/// The dummy node of each alignment (`"dummy" + i`): node → dummy and dummy → nodes.
fn dummies(lists: Option<&Vec<Vec<String>>>) -> (OMap<String>, OMap<Vec<String>>) {
    let mut to_dummy: OMap<String> = OMap::default();
    let mut to_nodes: OMap<Vec<String>> = OMap::default();
    for (i, list) in lists.into_iter().flatten().enumerate() {
        let d = format!("dummy{i}");
        to_nodes.set(&d, Vec::new());
        for id in list {
            to_dummy.set(id, d.clone());
            if let Some(v) = to_nodes.get_mut(&d) {
                v.push(id.clone());
            }
        }
    }
    (to_dummy, to_nodes)
}

/// `ConstraintHandler.handleConstraints`: enforces the constraints on the simple nodes'
/// starting positions.
pub(crate) fn handle_constraints(l: &mut Layout, c: &Constraints) -> Result<(), Error> {
    let mut coords = Coords {
        index: OMap::default(),
        x: Vec::new(),
        y: Vec::new(),
    };
    for &n in &l.all_nodes {
        let node = &l.nodes[n];
        if node.child.is_none() {
            coords.index.set(&node.id, coords.x.len());
            coords.x.push(node.rect.center_x());
            coords.y.push(node.rect.center_y());
        }
    }
    let mut dag: OMap<Vec<Adjacent>> = OMap::default();
    for r in c.relative.iter().flatten() {
        let (from, to, gap, horizontal) = match r {
            Relative::Horizontal { left, right, gap } => (left, right, *gap, true),
            Relative::Vertical { top, bottom, gap } => (top, bottom, *gap, false),
        };
        let a = Adjacent {
            id: to.clone(),
            gap,
            horizontal,
        };
        match dag.get_mut(from) {
            Some(v) => v.push(a),
            None => dag.set(from, vec![a]),
        }
        if !dag.has(to) {
            dag.set(to, Vec::new());
        }
    }
    // Alignment.
    if let Some(al) = &c.alignment {
        for (lists, horizontal) in [(&al.vertical, true), (&al.horizontal, false)] {
            for list in lists.iter().flatten() {
                let set = set_of(list);
                let p = average(&coords, &set, horizontal)?;
                for id in set.iter() {
                    coords.set(id, horizontal, p);
                }
            }
        }
    }
    // Relative placement.
    if c.relative.is_some() {
        let al = c.alignment.clone().unwrap_or_default();
        let (to_dummy_v, dummy_to_v) = dummies(al.vertical.as_ref());
        let (to_dummy_h, dummy_to_h) = dummies(al.horizontal.as_ref());
        let mut dummy_pos_v: OMap<f64> = OMap::default();
        for (i, list) in al.vertical.iter().flatten().enumerate() {
            let first = list
                .first()
                .map_or(Ok(f64::NAN), |id| coords.get(id, true))?;
            dummy_pos_v.set(&format!("dummy{i}"), first);
        }
        let mut dummy_pos_h: OMap<f64> = OMap::default();
        for (i, list) in al.horizontal.iter().flatten().enumerate() {
            let first = list
                .first()
                .map_or(Ok(f64::NAN), |id| coords.get(id, false))?;
            dummy_pos_h.set(&format!("dummy{i}"), first);
        }
        let mut dag_h: OMap<Vec<Adjacent>> = OMap::default();
        let mut dag_v: OMap<Vec<Adjacent>> = OMap::default();
        for (id, adj) in dag.iter() {
            for a in adj {
                let (to_dummy, sub) = if a.horizontal {
                    (&to_dummy_v, &mut dag_h)
                } else {
                    (&to_dummy_h, &mut dag_v)
                };
                let source = to_dummy.get(id).cloned().unwrap_or_else(|| id.to_owned());
                let target = match to_dummy.get(&a.id) {
                    Some(d) => Adjacent {
                        id: d.clone(),
                        gap: a.gap,
                        horizontal: a.horizontal,
                    },
                    None => a.clone(),
                };
                let tid = target.id.clone();
                match sub.get_mut(&source) {
                    Some(v) => v.push(target),
                    None => sub.set(&source, vec![target]),
                }
                if !sub.has(&tid) {
                    sub.set(&tid, Vec::new());
                }
            }
        }
        let sources = |sub: &OMap<Vec<Adjacent>>| -> Vec<Vec<String>> {
            let rev = reversed(sub);
            components(&undirected(sub))
                .into_iter()
                .map(|comp| {
                    comp.into_iter()
                        .filter(|id| rev.get(id).is_some_and(Vec::is_empty))
                        .collect()
                })
                .collect()
        };
        let src_h = sources(&dag_h);
        let src_v = sources(&dag_v);
        let pos_h = place(&dag_h, true, &coords, &dummy_pos_v, &src_h);
        let pos_v = place(&dag_v, false, &coords, &dummy_pos_h, &src_v);
        for (key, &p) in pos_h.iter() {
            match dummy_to_v.get(key) {
                Some(members) => {
                    for m in members {
                        coords.set(m, true, p);
                    }
                }
                None => coords.set(key, true, p),
            }
        }
        for (key, &p) in pos_v.iter() {
            match dummy_to_h.get(key) {
                Some(members) => {
                    for m in members {
                        coords.set(m, false, p);
                    }
                }
                None => coords.set(key, false, p),
            }
        }
    }
    for k in 0..l.all_nodes.len() {
        let n = l.all_nodes[k];
        if l.nodes[n].child.is_none() {
            let i = *coords.index.get(&l.nodes[n].id).unwrap_or(&0);
            let (cx, cy) = (coords.x[i], coords.y[i]);
            let r = &mut l.nodes[n].rect;
            r.x = cx - r.width / 2.0;
            r.y = cy - r.height / 2.0;
        }
    }
    Ok(())
}

/// One side of a relative placement: the other node and whether it comes after this one.
#[derive(Debug, Clone)]
struct Side {
    other: String,
    after: bool,
    gap: f64,
}

/// The state `initConstraintVariables` sets up for relative placement constraints.
pub(crate) struct Vars {
    dummy_to_v: OMap<Vec<String>>,
    dummy_to_h: OMap<Vec<String>>,
    in_h: Vec<String>,
    in_v: Vec<String>,
    sides_h: OMap<Vec<Side>>,
    sides_v: OMap<Vec<Side>>,
    temp_h: OMap<f64>,
    temp_v: OMap<f64>,
}

/// `CoSELayout.initConstraintVariables` (with `RELAX_MOVEMENT_ON_CONSTRAINTS`).
pub(crate) fn init_vars(l: &Layout, c: &Constraints) -> Result<Option<Vars>, Error> {
    let Some(relative) = &c.relative else {
        return Ok(None);
    };
    let al = c.alignment.clone().unwrap_or_default();
    let (to_dummy_v, dummy_to_v) = dummies(al.vertical.as_ref());
    let (to_dummy_h, dummy_to_h) = dummies(al.horizontal.as_ref());
    let mut v = Vars {
        dummy_to_v,
        dummy_to_h,
        in_h: Vec::new(),
        in_v: Vec::new(),
        sides_h: OMap::default(),
        sides_v: OMap::default(),
        temp_h: OMap::default(),
        temp_v: OMap::default(),
    };
    for r in relative {
        let (a, b, gap, horizontal) = match r {
            Relative::Horizontal { left, right, gap } => (left, right, *gap, true),
            Relative::Vertical { top, bottom, gap } => (top, bottom, *gap, false),
        };
        let (to_dummy, dummy_to, list, sides, temp) = if horizontal {
            (
                &to_dummy_v,
                &v.dummy_to_v,
                &mut v.in_h,
                &mut v.sides_h,
                &mut v.temp_h,
            )
        } else {
            (
                &to_dummy_h,
                &v.dummy_to_h,
                &mut v.in_v,
                &mut v.sides_v,
                &mut v.temp_v,
            )
        };
        let a = to_dummy.get(a).cloned().unwrap_or_else(|| a.clone());
        let b = to_dummy.get(b).cloned().unwrap_or_else(|| b.clone());
        for id in [&a, &b] {
            if !list.contains(id) {
                list.push(id.clone());
                sides.set(id, Vec::new());
                let at = match dummy_to.get(id) {
                    Some(members) => members.first().map(String::as_str).unwrap_or(""),
                    None => id.as_str(),
                };
                let r = l.nodes[node(l, at)?].rect;
                temp.set(
                    id,
                    if horizontal {
                        r.center_x()
                    } else {
                        r.center_y()
                    },
                );
            }
        }
        if let Some(s) = sides.get_mut(&a) {
            s.push(Side {
                other: b.clone(),
                after: true,
                gap,
            });
        }
        if let Some(s) = sides.get_mut(&b) {
            s.push(Side {
                other: a.clone(),
                after: false,
                gap,
            });
        }
    }
    Ok(Some(v))
}

/// `this.shuffle`: shuffles the last third of the array.
fn shuffle(list: &mut [String], random: &mut dyn FnMut() -> f64) {
    let len = list.len() as f64;
    let mut i = list.len() as f64 - 1.0;
    while i >= 2.0 * len / 3.0 {
        let j = (random() * (i + 1.0)).floor();
        list.swap(i as usize, j as usize);
        i -= 1.0;
    }
}

/// `CoSELayout.updateDisplacements`: keeps the constraints as the nodes move.
pub(crate) fn update_displacements(
    l: &mut Layout,
    c: &Constraints,
    vars: Option<&mut Vars>,
    random: &mut dyn FnMut() -> f64,
) -> Result<(), Error> {
    if let Some(al) = &c.alignment {
        for (lists, horizontal) in [(&al.vertical, true), (&al.horizontal, false)] {
            for list in lists.iter().flatten() {
                let mut total = 0.0;
                for id in list {
                    let d = l.nodes[node(l, id)?].displacement;
                    total += if horizontal { d.0 } else { d.1 };
                }
                let avg = total / list.len() as f64;
                for id in list {
                    let n = node(l, id)?;
                    if horizontal {
                        l.nodes[n].displacement.0 = avg;
                    } else {
                        l.nodes[n].displacement.1 = avg;
                    }
                }
            }
        }
    }
    let Some(v) = vars else { return Ok(()) };
    if l.total_iterations.is_multiple_of(10) {
        shuffle(&mut v.in_h, random);
        shuffle(&mut v.in_v, random);
    }
    for horizontal in [true, false] {
        let (list, dummy_to, sides, temp) = if horizontal {
            (&v.in_h, &v.dummy_to_v, &v.sides_h, &mut v.temp_h)
        } else {
            (&v.in_v, &v.dummy_to_h, &v.sides_v, &mut v.temp_v)
        };
        for id in list {
            let members = dummy_to.get(id);
            let first = match members {
                Some(m) => m.first().map(String::as_str).unwrap_or(""),
                None => id.as_str(),
            };
            let d0 = l.nodes[node(l, first)?].displacement;
            let mut d = if horizontal { d0.0 } else { d0.1 };
            let here = temp.get(id).copied().unwrap_or(f64::NAN);
            for s in sides.get(id).into_iter().flatten() {
                let there = temp.get(&s.other).copied().unwrap_or(f64::NAN);
                if s.after {
                    let diff = (there - here) - d;
                    if diff < s.gap {
                        d -= s.gap - diff;
                    }
                } else {
                    let diff = (here - there) + d;
                    if diff < s.gap {
                        d += s.gap - diff;
                    }
                }
            }
            temp.set(id, here + d);
            let targets: Vec<&str> = match members {
                Some(m) => m.iter().map(String::as_str).collect(),
                None => vec![id.as_str()],
            };
            for t in targets {
                let n = node(l, t)?;
                if horizontal {
                    l.nodes[n].displacement.0 = d;
                } else {
                    l.nodes[n].displacement.1 = d;
                }
            }
        }
    }
    Ok(())
}
