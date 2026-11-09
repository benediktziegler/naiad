// Ported from dagre-d3-es 7.0.14 (as Mermaid 12.3.0 bundles it), `src/graphlib/graph.js` and
// `src/graphlib/alg/{dfs,preorder,postorder}.js`.
// dagre and graphlib: Copyright (c) 2012-2014 Chris Pettitt; dagre-d3-es: Copyright (c)
// 2022-2024 Thibaut Lassalle, David Newell, Alois Klink, Sidharth Vinod and dagre-es
// contributors. MIT License (see THIRD_PARTY_NOTICES).

//! graphlib's `Graph`, with JavaScript's iteration orders: graphlib keeps nodes, predecessors,
//! successors and children in plain objects keyed by node id, so ids that are array indices
//! (`"0"`, `"17"`) come first in numeric order and the others follow in insertion order; edges
//! are keyed by strings that are never array indices, so they keep insertion order.

use std::collections::{BTreeMap, HashMap};

/// A node id (or an edge name), interned: its number and, when the string is an array index
/// as JavaScript defines it, that index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Id {
    n: u32,
    index: u32,
}

const NOT_INDEX: u32 = u32::MAX;

impl Id {
    /// The interned number.
    pub fn number(self) -> u32 {
        self.n
    }
}

/// The strings behind [`Id`]s, and lodash's `uniqueId` counter.
#[derive(Debug, Clone, Default)]
pub struct Ids {
    names: Vec<String>,
    map: HashMap<String, Id>,
    counter: u64,
}

/// Whether `s` is an array index (a canonical `uint32` below 2³² − 1), which JavaScript
/// objects iterate first, in numeric order.
fn array_index(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 10 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if s.len() > 1 && s.starts_with('0') {
        return None;
    }
    let n: u64 = s.parse().ok()?;
    (n < u64::from(u32::MAX)).then_some(n as u32)
}

impl Ids {
    /// The id of `s`, interning it.
    pub fn intern(&mut self, s: &str) -> Id {
        if let Some(&id) = self.map.get(s) {
            return id;
        }
        let id = Id {
            n: u32::try_from(self.names.len()).expect("fewer than 2^32 ids"),
            index: array_index(s).unwrap_or(NOT_INDEX),
        };
        self.names.push(s.to_owned());
        self.map.insert(s.to_owned(), id);
        id
    }

    /// The id of `s`, if it was interned.
    pub fn get(&self, s: &str) -> Option<Id> {
        self.map.get(s).copied()
    }

    /// The string of `id`.
    pub fn name(&self, id: Id) -> &str {
        &self.names[id.n as usize]
    }

    /// lodash's `uniqueId(prefix)` until `taken` says no: a fresh id.
    pub fn unique(&mut self, prefix: &str, taken: impl Fn(Id) -> bool) -> Id {
        loop {
            self.counter += 1;
            let id = self.intern(&format!("{prefix}{}", self.counter));
            if !taken(id) {
                return id;
            }
        }
    }

    /// JavaScript's `a < b` on the two strings (UTF-16 code unit order).
    pub fn less(&self, a: Id, b: Id) -> bool {
        self.name(a).encode_utf16().lt(self.name(b).encode_utf16())
    }
}

/// Keys of a JavaScript object keyed by node id, in its iteration order.
#[derive(Debug, Clone, Default)]
pub(crate) struct Keys {
    indices: BTreeMap<u32, Id>,
    strings: BTreeMap<u64, Id>,
    at: HashMap<u32, u64>,
    seq: u64,
}

impl Keys {
    pub(crate) fn contains(&self, id: Id) -> bool {
        self.at.contains_key(&id.n)
    }

    /// Adds `id` (at the end, unless it is an array index); `false` when it was there.
    pub(crate) fn insert(&mut self, id: Id) -> bool {
        if self.contains(id) {
            return false;
        }
        if id.index == NOT_INDEX {
            self.seq += 1;
            self.strings.insert(self.seq, id);
            self.at.insert(id.n, self.seq);
        } else {
            self.indices.insert(id.index, id);
            self.at.insert(id.n, 0);
        }
        true
    }

    pub(crate) fn remove(&mut self, id: Id) -> bool {
        let Some(seq) = self.at.remove(&id.n) else {
            return false;
        };
        if id.index == NOT_INDEX {
            self.strings.remove(&seq);
        } else {
            self.indices.remove(&id.index);
        }
        true
    }

    pub(crate) fn len(&self) -> usize {
        self.at.len()
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = Id> + '_ {
        self.indices.values().chain(self.strings.values()).copied()
    }

    pub(crate) fn to_vec(&self) -> Vec<Id> {
        self.iter().collect()
    }
}

/// A node-keyed object of counts (graphlib's `_preds` and `_sucs`).
#[derive(Debug, Clone, Default)]
struct Counts {
    keys: Keys,
    count: HashMap<u32, usize>,
}

impl Counts {
    fn increment(&mut self, id: Id) {
        self.keys.insert(id);
        *self.count.entry(id.n).or_insert(0) += 1;
    }

    fn decrement(&mut self, id: Id) {
        if let Some(c) = self.count.get_mut(&id.n) {
            *c -= 1;
            if *c == 0 {
                self.count.remove(&id.n);
                self.keys.remove(id);
            }
        }
    }
}

/// An edge: its ends and its name (multigraphs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Edge {
    /// The tail.
    pub v: Id,
    /// The head.
    pub w: Id,
    /// The name.
    pub name: Option<Id>,
}

#[derive(Debug, Clone, Default)]
struct Adj {
    ins: Vec<usize>,
    outs: Vec<usize>,
    preds: Counts,
    sucs: Counts,
}

#[derive(Debug, Clone)]
struct Slot<E> {
    edge: Edge,
    label: E,
    seq: u64,
}

/// graphlib's `Graph`: node labels of type `N`, edge labels of type `E`.
#[derive(Debug, Clone)]
pub struct Graph<N, E> {
    directed: bool,
    multigraph: bool,
    compound: bool,
    nodes: Keys,
    labels: HashMap<u32, N>,
    adj: HashMap<u32, Adj>,
    slots: Vec<Option<Slot<E>>>,
    order: BTreeMap<u64, usize>,
    index: HashMap<(u32, u32, u32), usize>,
    seq: u64,
    parent: HashMap<u32, Id>,
    children: HashMap<u32, Keys>,
    root_children: Keys,
}

/// The key of an edge name: none is graphlib's default name, `\0`.
fn name_key(name: Option<Id>) -> u32 {
    name.map_or(u32::MAX, |n| n.n)
}

impl<N: Default, E> Graph<N, E> {
    /// A graph: `directed` (or not), `multigraph` (named edges), `compound` (parents).
    pub fn new(directed: bool, multigraph: bool, compound: bool) -> Self {
        Self {
            directed,
            multigraph,
            compound,
            nodes: Keys::default(),
            labels: HashMap::new(),
            adj: HashMap::new(),
            slots: Vec::new(),
            order: BTreeMap::new(),
            index: HashMap::new(),
            seq: 0,
            parent: HashMap::new(),
            children: HashMap::new(),
            root_children: Keys::default(),
        }
    }

    /// Whether the graph is directed.
    pub fn is_directed(&self) -> bool {
        self.directed
    }

    /// Whether edges have names.
    pub fn is_multigraph(&self) -> bool {
        self.multigraph
    }

    /// `setNode(v, label)`: adds `v` or replaces its label.
    pub fn set_node(&mut self, v: Id, label: N) {
        if self.has_node(v) {
            self.labels.insert(v.n, label);
            return;
        }
        self.add(v, label);
    }

    /// `setNode(v)`: adds `v` with the default label unless it is there.
    pub fn ensure_node(&mut self, v: Id) {
        if !self.has_node(v) {
            self.add(v, N::default());
        }
    }

    fn add(&mut self, v: Id, label: N) {
        self.nodes.insert(v);
        self.labels.insert(v.n, label);
        if self.compound {
            self.root_children.insert(v);
            self.children.insert(v.n, Keys::default());
        }
        self.adj.insert(v.n, Adj::default());
    }

    /// Whether `v` is a node.
    pub fn has_node(&self, v: Id) -> bool {
        self.nodes.contains(v)
    }

    /// `v`'s label.
    pub fn node(&self, v: Id) -> Option<&N> {
        self.labels.get(&v.n)
    }

    /// `v`'s label, to change it.
    pub fn node_mut(&mut self, v: Id) -> Option<&mut N> {
        self.labels.get_mut(&v.n)
    }

    /// The nodes, in graphlib's order.
    pub fn nodes(&self) -> Vec<Id> {
        self.nodes.to_vec()
    }

    /// The number of nodes.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// The nodes without in-edges.
    pub fn sources(&self) -> Vec<Id> {
        self.nodes
            .iter()
            .filter(|v| self.adj[&v.n].ins.is_empty())
            .collect()
    }

    /// `removeNode(v)` with its edges.
    pub fn remove_node(&mut self, v: Id) {
        if !self.has_node(v) {
            return;
        }
        self.nodes.remove(v);
        self.labels.remove(&v.n);
        if self.compound {
            let parent = self.parent.remove(&v.n);
            match parent {
                Some(p) => {
                    if let Some(k) = self.children.get_mut(&p.n) {
                        k.remove(v);
                    }
                }
                None => {
                    self.root_children.remove(v);
                }
            }
            if let Some(kids) = self.children.remove(&v.n) {
                for c in kids.to_vec() {
                    self.set_parent(c, None);
                }
            }
        }
        let adj = self.adj[&v.n].clone();
        for s in adj.ins {
            if let Some(e) = self.slots[s].as_ref().map(|s| s.edge) {
                self.remove_edge(e);
            }
        }
        for s in adj.outs {
            if let Some(e) = self.slots[s].as_ref().map(|s| s.edge) {
                self.remove_edge(e);
            }
        }
        self.adj.remove(&v.n);
    }

    /// `setParent(v, parent)` (compound graphs); `None` is the root.
    pub fn set_parent(&mut self, v: Id, parent: Option<Id>) {
        debug_assert!(self.compound);
        if let Some(p) = parent {
            self.ensure_node(p);
        }
        self.ensure_node(v);
        match self.parent.remove(&v.n) {
            Some(old) => {
                if let Some(k) = self.children.get_mut(&old.n) {
                    k.remove(v);
                }
            }
            None => {
                self.root_children.remove(v);
            }
        }
        match parent {
            Some(p) => {
                self.parent.insert(v.n, p);
                self.children.entry(p.n).or_default().insert(v);
            }
            None => {
                self.root_children.insert(v);
            }
        }
    }

    /// `parent(v)`.
    pub fn parent(&self, v: Id) -> Option<Id> {
        self.parent.get(&v.n).copied()
    }

    /// `children(v)`; `None` lists the root's children.
    pub fn children(&self, v: Option<Id>) -> Vec<Id> {
        match v {
            None if self.compound => self.root_children.to_vec(),
            None => self.nodes(),
            Some(v) if self.compound => self
                .children
                .get(&v.n)
                .map(Keys::to_vec)
                .unwrap_or_default(),
            Some(_) => Vec::new(),
        }
    }

    /// `predecessors(v)`.
    pub fn predecessors(&self, v: Id) -> Vec<Id> {
        self.adj
            .get(&v.n)
            .map(|a| a.preds.keys.to_vec())
            .unwrap_or_default()
    }

    /// `successors(v)`.
    pub fn successors(&self, v: Id) -> Vec<Id> {
        self.adj
            .get(&v.n)
            .map(|a| a.sucs.keys.to_vec())
            .unwrap_or_default()
    }

    /// `neighbors(v)`: the predecessors, then the successors that are not predecessors.
    pub fn neighbors(&self, v: Id) -> Vec<Id> {
        let mut out = self.predecessors(v);
        let seen: std::collections::HashSet<u32> = out.iter().map(|i| i.n).collect();
        out.extend(
            self.successors(v)
                .into_iter()
                .filter(|w| !seen.contains(&w.n)),
        );
        out
    }

    fn key(&self, ids: &Ids, v: Id, w: Id, name: Option<Id>) -> (u32, u32, u32) {
        let (v, w) = if !self.directed && ids.less(w, v) {
            (w, v)
        } else {
            (v, w)
        };
        (v.n, w.n, name_key(name))
    }

    /// `setEdge(v, w, label, name)`: adds the edge, or replaces its label.
    pub fn set_edge(&mut self, ids: &Ids, v: Id, w: Id, name: Option<Id>, label: E) {
        let key = self.key(ids, v, w, name);
        if let Some(&s) = self.index.get(&key) {
            self.slots[s].as_mut().expect("indexed").label = label;
            return;
        }
        self.insert_edge(ids, v, w, name, key, label);
    }

    /// `setEdge(v, w, undefined, name)` without a value: adds the edge with `label` unless it
    /// is there.
    pub fn ensure_edge(&mut self, ids: &Ids, v: Id, w: Id, name: Option<Id>, label: E) {
        let key = self.key(ids, v, w, name);
        if !self.index.contains_key(&key) {
            self.insert_edge(ids, v, w, name, key, label);
        }
    }

    fn insert_edge(
        &mut self,
        ids: &Ids,
        v: Id,
        w: Id,
        name: Option<Id>,
        key: (u32, u32, u32),
        label: E,
    ) {
        debug_assert!(name.is_none() || self.multigraph);
        self.ensure_node(v);
        self.ensure_node(w);
        let (v, w) = if !self.directed && ids.less(w, v) {
            (w, v)
        } else {
            (v, w)
        };
        self.seq += 1;
        let s = self.slots.len();
        self.slots.push(Some(Slot {
            edge: Edge { v, w, name },
            label,
            seq: self.seq,
        }));
        self.order.insert(self.seq, s);
        self.index.insert(key, s);
        let a = self.adj.get_mut(&w.n).expect("node added");
        a.preds.increment(v);
        a.ins.push(s);
        let a = self.adj.get_mut(&v.n).expect("node added");
        a.sucs.increment(w);
        a.outs.push(s);
    }

    fn slot(&self, ids: &Ids, v: Id, w: Id, name: Option<Id>) -> Option<usize> {
        self.index.get(&self.key(ids, v, w, name)).copied()
    }

    /// The label of edge `v → w` named `name`.
    pub fn edge(&self, ids: &Ids, v: Id, w: Id, name: Option<Id>) -> Option<&E> {
        self.slot(ids, v, w, name)
            .and_then(|s| self.slots[s].as_ref())
            .map(|s| &s.label)
    }

    /// The label of edge `v → w` named `name`, to change it.
    pub fn edge_mut(&mut self, ids: &Ids, v: Id, w: Id, name: Option<Id>) -> Option<&mut E> {
        let s = self.slot(ids, v, w, name)?;
        self.slots[s].as_mut().map(|s| &mut s.label)
    }

    /// The label of `e`.
    pub fn label(&self, ids: &Ids, e: Edge) -> Option<&E> {
        self.edge(ids, e.v, e.w, e.name)
    }

    /// The label of `e`, to change it.
    pub fn label_mut(&mut self, ids: &Ids, e: Edge) -> Option<&mut E> {
        self.edge_mut(ids, e.v, e.w, e.name)
    }

    /// Whether the edge exists.
    pub fn has_edge(&self, ids: &Ids, v: Id, w: Id, name: Option<Id>) -> bool {
        self.slot(ids, v, w, name).is_some()
    }

    /// `removeEdge(e)`.
    pub fn remove_edge(&mut self, e: Edge) {
        let key = (e.v.n, e.w.n, name_key(e.name));
        // graphlib swaps the ends only in undirected graphs.
        let key = if self.directed || self.index.contains_key(&key) {
            key
        } else {
            (e.w.n, e.v.n, name_key(e.name))
        };
        let Some(s) = self.index.remove(&key) else {
            return;
        };
        let slot = self.slots[s].take().expect("indexed");
        self.order.remove(&slot.seq);
        let (v, w) = (slot.edge.v, slot.edge.w);
        if let Some(a) = self.adj.get_mut(&w.n) {
            a.preds.decrement(v);
            a.ins.retain(|&x| x != s);
        }
        if let Some(a) = self.adj.get_mut(&v.n) {
            a.sucs.decrement(w);
            a.outs.retain(|&x| x != s);
        }
    }

    /// The edges, in insertion order.
    pub fn edges(&self) -> Vec<Edge> {
        self.order
            .values()
            .map(|&s| self.slots[s].as_ref().expect("ordered").edge)
            .collect()
    }

    /// The number of edges.
    pub fn edge_count(&self) -> usize {
        self.order.len()
    }

    /// `inEdges(v)`.
    pub fn in_edges(&self, v: Id) -> Vec<Edge> {
        self.adj
            .get(&v.n)
            .map(|a| {
                a.ins
                    .iter()
                    .map(|&s| self.slots[s].as_ref().expect("live").edge)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `outEdges(v)`.
    pub fn out_edges(&self, v: Id) -> Vec<Edge> {
        self.adj
            .get(&v.n)
            .map(|a| {
                a.outs
                    .iter()
                    .map(|&s| self.slots[s].as_ref().expect("live").edge)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `nodeEdges(v)`: the in-edges, then the out-edges.
    pub fn node_edges(&self, v: Id) -> Vec<Edge> {
        let mut out = self.in_edges(v);
        out.extend(self.out_edges(v));
        out
    }

    /// graphlib's `alg.preorder` (`post` false) or `alg.postorder` from each of `roots`,
    /// following successors (directed) or neighbors (undirected).
    pub fn dfs(&self, roots: &[Id], post: bool) -> Vec<Id> {
        let mut visited = std::collections::HashSet::new();
        let mut acc = Vec::new();
        for &root in roots {
            if !visited.insert(root.n) {
                continue;
            }
            if !post {
                acc.push(root);
            }
            let next = |v: Id| {
                if self.directed {
                    self.successors(v)
                } else {
                    self.neighbors(v)
                }
            };
            let mut stack: Vec<(Id, Vec<Id>, usize)> = vec![(root, next(root), 0)];
            while let Some(top) = stack.last_mut() {
                if top.2 < top.1.len() {
                    let w = top.1[top.2];
                    top.2 += 1;
                    if visited.insert(w.n) {
                        if !post {
                            acc.push(w);
                        }
                        let ws = next(w);
                        stack.push((w, ws, 0));
                    }
                } else {
                    let (v, _, _) = stack.pop().expect("not empty");
                    if post {
                        acc.push(v);
                    }
                }
            }
        }
        acc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_a_missing_directed_edge_keeps_the_reverse_one() {
        let mut ids = Ids::default();
        let (a, b) = (ids.intern("a"), ids.intern("b"));
        let mut g: Graph<(), ()> = Graph::new(true, false, false);
        g.set_edge(&ids, b, a, None, ());
        g.remove_edge(Edge {
            v: a,
            w: b,
            name: None,
        });
        assert_eq!(g.edge_count(), 1);
        let mut u: Graph<(), ()> = Graph::new(false, false, false);
        u.set_edge(&ids, b, a, None, ());
        u.remove_edge(Edge {
            v: a,
            w: b,
            name: None,
        });
        assert_eq!(u.edge_count(), 0);
    }

    #[test]
    fn keeps_javascript_key_order() {
        let mut ids = Ids::default();
        let mut g: Graph<(), ()> = Graph::new(true, true, false);
        for s in ["b", "10", "a", "2", "01", "4294967295", "0"] {
            let id = ids.intern(s);
            g.ensure_node(id);
        }
        let names: Vec<&str> = g.nodes().iter().map(|&i| ids.name(i)).collect();
        assert_eq!(names, ["0", "2", "10", "b", "a", "01", "4294967295"]);
        let (b, a) = (ids.intern("b"), ids.intern("a"));
        g.remove_node(b);
        g.ensure_node(b);
        let names: Vec<&str> = g.nodes().iter().map(|&i| ids.name(i)).collect();
        assert_eq!(names, ["0", "2", "10", "a", "01", "4294967295", "b"]);
        g.set_edge(&ids, a, b, None, ());
        g.set_edge(&ids, a, b, Some(ids.get("0").unwrap()), ());
        assert_eq!(g.successors(a), [b]);
        assert_eq!(g.out_edges(a).len(), 2);
        g.remove_node(b);
        assert_eq!(g.edge_count(), 0);
        assert!(g.successors(a).is_empty());
    }
}
