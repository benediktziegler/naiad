// Ported from @mermaid-js/diagram-flowchart 13.0.0-alpha.2, `src/render/nesting.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Subgraph nesting: parents, depths, inherited directions, collapsed subgraphs and the
//! palette order.

use std::collections::{HashMap, HashSet};

use naiad_core::layout::Dir;
use naiad_core::yaml::{YamlValue, get};

use crate::model::{FlowModel, Subgraph};

/// A direction keyword (`TD` is `TB`), or `None`.
pub fn dir_of(d: Option<&str>) -> Option<Dir> {
    match d?.to_uppercase().as_str() {
        "TB" | "TD" => Some(Dir::TB),
        "BT" => Some(Dir::BT),
        "LR" => Some(Dir::LR),
        "RL" => Some(Dir::RL),
        _ => None,
    }
}

pub struct Nesting<'a> {
    pub subgraphs: HashMap<&'a str, &'a Subgraph>,
    /// Members (vertices and subgraphs) folded into a collapsed subgraph, and that subgraph.
    pub collapsed_into: HashMap<String, String>,
    pub parent_of: HashMap<String, String>,
    pub order: HashMap<String, usize>,
    depth: HashMap<String, usize>,
    flow_dir: HashMap<String, Dir>,
    straight: bool,
    root_dir: Dir,
}

impl<'a> Nesting<'a> {
    pub fn is_collapsed(&self, id: &str) -> bool {
        is_collapsed(&self.subgraphs, id)
    }

    pub fn depth_of(&self, id: &str) -> usize {
        if self.straight {
            return upward(&self.parent_of, id, &self.depth, 0, |_, above| above + 1);
        }
        let mut d = 0;
        walk_up(&self.parent_of, id, false, |_| {
            d += 1;
            false
        });
        d
    }

    pub fn flow_dir(&self, id: &str) -> Dir {
        let own = |p: &str| dir_of(self.subgraphs.get(p).and_then(|s| s.dir.as_deref()));
        if self.straight {
            return upward(
                &self.parent_of,
                id,
                &self.flow_dir,
                self.root_dir,
                |p, above| own(p).unwrap_or(above),
            );
        }
        let mut dir = None;
        walk_up(&self.parent_of, id, false, |p| {
            dir = own(p);
            dir.is_some()
        });
        dir.unwrap_or(self.root_dir)
    }
}

fn is_collapsed(subgraphs: &HashMap<&str, &Subgraph>, id: &str) -> bool {
    subgraphs
        .get(id)
        .and_then(|s| s.metadata.as_ref())
        .and_then(|m| get(m, "view"))
        .is_some_and(|v| matches!(v, YamlValue::String(s) if s == "collapsed"))
}

pub fn nesting(model: &FlowModel, root_dir: Dir) -> Nesting<'_> {
    let mut subgraphs: HashMap<&str, &Subgraph> = HashMap::new();
    for sg in &model.subgraphs {
        subgraphs.insert(sg.id.as_str(), sg);
    }
    let mut sg_parent: HashMap<String, String> = HashMap::new();
    for sg in &model.subgraphs {
        for id in &sg.nodes {
            if subgraphs.contains_key(id.as_str()) {
                sg_parent.insert(id.clone(), sg.id.clone());
            }
        }
    }
    let collapsed_into = collapsed(model, &sg_parent, &subgraphs);
    let mut parent_of: HashMap<String, String> = HashMap::new();
    for sg in model.subgraphs.iter().rev() {
        if collapsed_into.contains_key(&sg.id) {
            continue;
        }
        for id in &sg.nodes {
            parent_of.insert(id.clone(), sg.id.clone());
        }
    }
    let straight = acyclic(&parent_of);
    let order = palette_order(model, &sg_parent);
    let mut n = Nesting {
        subgraphs,
        collapsed_into,
        parent_of,
        order,
        depth: HashMap::new(),
        flow_dir: HashMap::new(),
        straight,
        root_dir,
    };
    if straight {
        // Memoise every chain once, as upstream's `upward` does lazily.
        let ids: Vec<String> = n.parent_of.keys().cloned().collect();
        let mut depth = HashMap::new();
        let mut dirs = HashMap::new();
        for id in &ids {
            fill(&n.parent_of, id, &mut depth, 0, |_, above| above + 1);
            let subs = &n.subgraphs;
            fill(&n.parent_of, id, &mut dirs, root_dir, |p, above| {
                dir_of(subs.get(p).and_then(|s| s.dir.as_deref())).unwrap_or(above)
            });
        }
        n.depth = depth;
        n.flow_dir = dirs;
    }
    n
}

fn collapsed(
    model: &FlowModel,
    sg_parent: &HashMap<String, String>,
    subgraphs: &HashMap<&str, &Subgraph>,
) -> HashMap<String, String> {
    let mut into = HashMap::new();
    for sg in &model.subgraphs {
        let mut outer = is_collapsed(subgraphs, &sg.id).then(|| sg.id.clone());
        walk_up(sg_parent, &sg.id, true, |p| {
            if is_collapsed(subgraphs, p) {
                outer = Some(p.to_owned());
            }
            false
        });
        let Some(outer) = outer else { continue };
        if sg.id != outer {
            into.insert(sg.id.clone(), outer.clone());
        }
        for id in &sg.nodes {
            if *id != outer {
                into.insert(id.clone(), outer.clone());
            }
        }
    }
    into
}

fn palette_order(model: &FlowModel, sg_parent: &HashMap<String, String>) -> HashMap<String, usize> {
    let mut order: HashMap<String, usize> = HashMap::new();
    let mut children_of: HashMap<&str, Vec<&str>> = HashMap::new();
    for sg in &model.subgraphs {
        if let Some(p) = sg_parent.get(&sg.id) {
            children_of
                .entry(p.as_str())
                .or_default()
                .push(sg.id.as_str());
        }
    }
    fn walk(id: &str, order: &mut HashMap<String, usize>, children: &HashMap<&str, Vec<&str>>) {
        let mut stack = vec![id];
        // Pre-order, children in order: push them reversed.
        while let Some(x) = stack.pop() {
            if order.contains_key(x) {
                continue;
            }
            let n = order.len();
            order.insert(x.to_owned(), n);
            if let Some(cs) = children.get(x) {
                for c in cs.iter().rev() {
                    stack.push(c);
                }
            }
        }
    }
    for sg in &model.subgraphs {
        if !sg_parent.contains_key(&sg.id) {
            walk(&sg.id, &mut order, &children_of);
        }
    }
    for sg in &model.subgraphs {
        walk(&sg.id, &mut order, &children_of);
    }
    order
}

/// Calls `visit` on each ancestor of `id`, nearest first, until it returns true or an ancestor
/// repeats. With `self_seen`, a repeat of `id` itself also ends the walk.
fn walk_up(
    parents: &HashMap<String, String>,
    id: &str,
    self_seen: bool,
    mut visit: impl FnMut(&str) -> bool,
) {
    let mut seen: HashSet<&str> = HashSet::new();
    if self_seen {
        seen.insert(id);
    }
    let mut p = parents.get(id);
    while let Some(x) = p {
        if !seen.insert(x.as_str()) {
            return;
        }
        if visit(x) {
            return;
        }
        p = parents.get(x);
    }
}

fn acyclic(parents: &HashMap<String, String>) -> bool {
    let mut done: HashSet<&str> = HashSet::new();
    for start in parents.keys() {
        let mut path: Vec<&str> = Vec::new();
        let mut on_path: HashSet<&str> = HashSet::new();
        let mut x = Some(start.as_str());
        while let Some(id) = x {
            if done.contains(id) {
                break;
            }
            if !on_path.insert(id) {
                return false;
            }
            path.push(id);
            x = parents.get(id).map(String::as_str);
        }
        done.extend(path);
    }
    true
}

fn fill<T: Copy>(
    parents: &HashMap<String, String>,
    id: &str,
    memo: &mut HashMap<String, T>,
    base: T,
    step: impl Fn(&str, T) -> T,
) -> T {
    let mut chain: Vec<&str> = Vec::new();
    let mut x = id;
    let mut value: T;
    loop {
        if let Some(&v) = memo.get(x) {
            value = v;
            break;
        }
        match parents.get(x) {
            None => {
                memo.insert(x.to_owned(), base);
                value = base;
                break;
            }
            Some(p) => {
                chain.push(x);
                x = p;
            }
        }
    }
    for c in chain.iter().rev() {
        value = step(&parents[*c], value);
        memo.insert((*c).to_owned(), value);
    }
    value
}

/// A memoised value; every id below a subgraph is memoised, so a miss is a root.
fn upward<T: Copy>(
    _parents: &HashMap<String, String>,
    id: &str,
    memo: &HashMap<String, T>,
    base: T,
    _step: impl Fn(&str, T) -> T,
) -> T {
    memo.get(id).copied().unwrap_or(base)
}
