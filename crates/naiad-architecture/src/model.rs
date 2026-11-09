// Ported from mermaid 12.3.0, `src/diagrams/architecture/architectureTypes.ts` and
// `src/diagrams/architecture/architectureDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parsed architecture diagram, and the structures v12's DB derives from it for the
//! layout: each node's neighbours by direction, the grid positions they imply, and how groups
//! line up.

use std::collections::{HashMap, HashSet, VecDeque};

use naiad_core::{Diagnostic, Range};

/// A side of a node: where an edge leaves or enters it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dir {
    /// `L`: the left side.
    L,
    /// `R`: the right side.
    R,
    /// `T`: the top.
    T,
    /// `B`: the bottom.
    B,
}

impl Dir {
    /// The letter, as written.
    pub fn letter(self) -> char {
        match self {
            Dir::L => 'L',
            Dir::R => 'R',
            Dir::T => 'T',
            Dir::B => 'B',
        }
    }

    /// `L` or `R`.
    pub fn is_x(self) -> bool {
        matches!(self, Dir::L | Dir::R)
    }

    /// `T` or `B`.
    pub fn is_y(self) -> bool {
        !self.is_x()
    }

    /// `getOppositeArchitectureDirection`.
    pub fn opposite(self) -> Dir {
        match self {
            Dir::L => Dir::R,
            Dir::R => Dir::L,
            Dir::T => Dir::B,
            Dir::B => Dir::T,
        }
    }

    /// `ArchitectureDirectionName`.
    pub fn name(self) -> &'static str {
        match self {
            Dir::L => "left",
            Dir::R => "right",
            Dir::T => "top",
            Dir::B => "bottom",
        }
    }

    fn parse(c: &str) -> Option<Dir> {
        match c {
            "L" => Some(Dir::L),
            "R" => Some(Dir::R),
            "T" => Some(Dir::T),
            "B" => Some(Dir::B),
            _ => None,
        }
    }

    pub(crate) fn from_letter(c: &str) -> Option<Dir> {
        Dir::parse(c)
    }
}

/// `isArchitectureDirectionXY`: one side horizontal, the other vertical.
pub fn is_xy(a: Dir, b: Dir) -> bool {
    a.is_x() != b.is_x()
}

/// A pair of sides that is not the same side twice (`getArchitectureDirectionPair`).
pub fn pair(a: Dir, b: Dir) -> Option<(Dir, Dir)> {
    (a != b).then_some((a, b))
}

/// `shiftPositionByArchitectureDirectionPair`: the grid cell across an edge.
pub fn shift((x, y): (i64, i64), (lhs, rhs): (Dir, Dir)) -> (i64, i64) {
    let dx = |d: Dir| if d == Dir::L { -1 } else { 1 };
    if lhs.is_x() {
        if rhs.is_y() {
            (x + dx(lhs), y + if rhs == Dir::T { 1 } else { -1 })
        } else {
            (x + dx(lhs), y)
        }
    } else if rhs.is_x() {
        (
            x + if rhs == Dir::L { 1 } else { -1 },
            y + if lhs == Dir::T { 1 } else { -1 },
        )
    } else {
        (x, y + if lhs == Dir::T { 1 } else { -1 })
    }
}

/// `getArchitectureDirectionXYFactors`.
pub fn xy_factors(pair: (Dir, Dir)) -> (f64, f64) {
    use Dir::*;
    match pair {
        (L, T) | (T, L) => (1.0, 1.0),
        (B, L) | (L, B) => (1.0, -1.0),
        (B, R) | (R, B) => (-1.0, -1.0),
        _ => (-1.0, 1.0),
    }
}

/// How the edges between two groups line them up (`getArchitectureDirectionAlignment`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
    /// Side by side.
    Horizontal,
    /// One above the other.
    Vertical,
    /// Around a corner.
    Bend,
}

/// `getArchitectureDirectionAlignment`.
pub fn alignment(a: Dir, b: Dir) -> Alignment {
    if is_xy(a, b) {
        Alignment::Bend
    } else if a.is_x() {
        Alignment::Horizontal
    } else {
        Alignment::Vertical
    }
}

/// What a node is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeKind {
    /// `service id(icon)[title]` or `service id "text"[title]`.
    Service {
        /// The icon's name, as written between the parentheses.
        icon: Option<String>,
        /// The text drawn instead of an icon.
        icon_text: Option<String>,
        /// The label under it.
        title: Option<String>,
    },
    /// `junction id`: a point edges meet at.
    Junction,
}

/// A service or a junction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// The id.
    pub id: String,
    /// Service or junction.
    pub kind: NodeKind,
    /// The group it is in.
    pub parent: Option<String>,
}

/// A group of nodes and groups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// The id.
    pub id: String,
    /// The icon's name.
    pub icon: Option<String>,
    /// The label.
    pub title: Option<String>,
    /// The group it is in.
    pub parent: Option<String>,
}

/// An edge: `lhs{group}:L <-[title]-> R:rhs{group}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    /// The node it leaves.
    pub lhs_id: String,
    /// The side it leaves from.
    pub lhs_dir: Dir,
    /// An arrow at the left end.
    pub lhs_into: bool,
    /// It leaves from the border of the node's group.
    pub lhs_group: bool,
    /// The node it enters.
    pub rhs_id: String,
    /// The side it enters.
    pub rhs_dir: Dir,
    /// An arrow at the right end.
    pub rhs_into: bool,
    /// It enters at the border of the node's group.
    pub rhs_group: bool,
    /// The label.
    pub title: Option<String>,
}

/// `align row a b c` or `align column a b c`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutHint {
    /// `row` (true) or `column`.
    pub row: bool,
    /// The nodes, in order.
    pub members: Vec<String>,
}

/// A parsed architecture diagram, as v12's DB holds it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArchitectureModel {
    /// The diagram's title (front matter or `title`).
    pub title: String,
    /// `accTitle`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
    /// The services, then the junctions, each in the order written.
    pub nodes: Vec<Node>,
    /// The groups, in the order written.
    pub groups: Vec<Group>,
    /// The edges, in the order written.
    pub edges: Vec<Edge>,
    /// The `align` hints, in the order written.
    pub hints: Vec<LayoutHint>,
}

impl ArchitectureModel {
    /// The node with this id.
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }
}

/// How an id is in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Registered {
    Node,
    Group,
}

/// The DB's checks as statements arrive (`addGroup`, `addService`, `addJunction`, `addEdge`,
/// `addLayoutHint`), with v12's messages.
#[derive(Default)]
pub(crate) struct Db {
    pub model: ArchitectureModel,
    registered: HashMap<String, Registered>,
    node_index: HashMap<String, usize>,
}

impl Db {
    pub fn new(model: ArchitectureModel) -> Self {
        Db {
            model,
            ..Db::default()
        }
    }
}

fn kind_name(r: Registered) -> &'static str {
    match r {
        Registered::Node => "node",
        Registered::Group => "group",
    }
}

fn fail(message: String, range: Range) -> Diagnostic {
    Diagnostic::error("ARCHITECTURE_DB", message, range)
}

impl Db {
    fn check_parent(
        &self,
        what: &str,
        id: &str,
        parent: Option<&str>,
        range: Range,
    ) -> Result<(), Diagnostic> {
        if let Some(r) = self.registered.get(id) {
            return Err(fail(
                format!(
                    "The {what} id [{id}] is already in use by another {}",
                    kind_name(*r)
                ),
                range,
            ));
        }
        if let Some(parent) = parent {
            if id == parent {
                return Err(fail(
                    format!("The {what} [{id}] cannot be placed within itself"),
                    range,
                ));
            }
            match self.registered.get(parent) {
                None => {
                    return Err(fail(
                        format!(
                            "The {what} [{id}]'s parent does not exist. Please make sure the \
                             parent is created before this {what}"
                        ),
                        range,
                    ));
                }
                Some(Registered::Node) => {
                    return Err(fail(
                        format!("The {what} [{id}]'s parent is not a group"),
                        range,
                    ));
                }
                Some(Registered::Group) => {}
            }
        }
        Ok(())
    }

    pub fn add_group(&mut self, g: Group, range: Range) -> Result<(), Diagnostic> {
        self.check_parent("group", &g.id, g.parent.as_deref(), range)?;
        self.registered.insert(g.id.clone(), Registered::Group);
        self.model.groups.push(g);
        Ok(())
    }

    pub fn add_node(&mut self, n: Node, range: Range) -> Result<(), Diagnostic> {
        let what = match n.kind {
            NodeKind::Service { .. } => "service",
            NodeKind::Junction => "junction",
        };
        self.check_parent(what, &n.id, n.parent.as_deref(), range)?;
        self.registered.insert(n.id.clone(), Registered::Node);
        self.node_index.insert(n.id.clone(), self.model.nodes.len());
        self.model.nodes.push(n);
        Ok(())
    }

    pub fn add_edge(&mut self, e: Edge, range: Range) -> Result<(), Diagnostic> {
        let exists = |id: &str| self.registered.contains_key(id);
        if !exists(&e.lhs_id) {
            return Err(fail(
                format!(
                    "The left-hand id [{}] does not yet exist. Please create the service/group \
                     before declaring an edge to it.",
                    e.lhs_id
                ),
                range,
            ));
        }
        if !exists(&e.rhs_id) {
            return Err(fail(
                format!(
                    "The right-hand id [{}] does not yet exist. Please create the service/group \
                     before declaring an edge to it.",
                    e.rhs_id
                ),
                range,
            ));
        }
        // v12 reads `this.nodes.get(id).in`, which throws for a group.
        let lhs = self.node_index.get(&e.lhs_id);
        let rhs = self.node_index.get(&e.rhs_id);
        let (Some(&lhs), Some(&rhs)) = (lhs, rhs) else {
            return Err(fail(
                "Cannot read properties of undefined (reading 'in')".to_owned(),
                range,
            ));
        };
        let lhs_group = self.model.nodes[lhs].parent.as_deref();
        let rhs_group = self.model.nodes[rhs].parent.as_deref();
        let same = lhs_group.is_some() && lhs_group == rhs_group;
        if e.lhs_group && same {
            return Err(fail(
                format!(
                    "The left-hand id [{}] is modified to traverse the group boundary, but the \
                     edge does not pass through two groups.",
                    e.lhs_id
                ),
                range,
            ));
        }
        if e.rhs_group && same {
            return Err(fail(
                format!(
                    "The right-hand id [{}] is modified to traverse the group boundary, but the \
                     edge does not pass through two groups.",
                    e.rhs_id
                ),
                range,
            ));
        }
        self.model.edges.push(e);
        Ok(())
    }

    pub fn add_hint(&mut self, h: LayoutHint, range: Range) -> Result<(), Diagnostic> {
        let direction = if h.row { "row" } else { "column" };
        let mut seen = HashSet::new();
        for id in &h.members {
            if self.registered.get(id) != Some(&Registered::Node) {
                return Err(fail(
                    format!(
                        "align {direction} references [{id}], which is not a service or junction"
                    ),
                    range,
                ));
            }
            if !seen.insert(id.as_str()) {
                return Err(fail(
                    format!("align {direction} lists [{id}] more than once"),
                    range,
                ));
            }
        }
        self.model.hints.push(h);
        Ok(())
    }
}

/// A JavaScript `Map` with string keys: insertion order, and `set` on a known key keeps its
/// place.
#[derive(Debug, Clone, Default)]
pub struct OrderedMap<K, V> {
    entries: Vec<(K, V)>,
    index: HashMap<K, usize>,
}

impl<K: Clone + Eq + std::hash::Hash, V> OrderedMap<K, V> {
    /// An empty map.
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            index: HashMap::new(),
        }
    }

    /// `map.set(k, v)`.
    pub fn set(&mut self, k: K, v: V) {
        match self.index.get(&k) {
            Some(&i) => self.entries[i].1 = v,
            None => {
                self.index.insert(k.clone(), self.entries.len());
                self.entries.push((k, v));
            }
        }
    }

    /// `map.get(k)`.
    pub fn get(&self, k: &K) -> Option<&V> {
        self.index.get(k).map(|&i| &self.entries[i].1)
    }

    /// `map.get(k)`, mutably.
    pub fn get_mut(&mut self, k: &K) -> Option<&mut V> {
        self.index.get(k).map(|&i| &mut self.entries[i].1)
    }

    /// `map.has(k)`.
    pub fn has(&self, k: &K) -> bool {
        self.index.contains_key(k)
    }

    /// The entries in order.
    pub fn iter(&self) -> impl Iterator<Item = &(K, V)> {
        self.entries.iter()
    }

    /// `map.size`.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// `map.size === 0`.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// What `getDataStructures` derives: for each connected part of the diagram, the grid cell of
/// each of its nodes (`spatialMaps`), and how edges between two groups line them up
/// (`groupAlignments`, keyed by the two group ids in sorted order).
#[derive(Debug, Clone, Default)]
pub struct DataStructures {
    /// One map per part, from node id to its cell `(x, y)` (y up).
    pub spatial_maps: Vec<OrderedMap<String, (i64, i64)>>,
    /// The alignment of each pair of groups.
    pub group_alignments: HashMap<(String, String), Alignment>,
}

/// The most nodes v12's breadth-first search may queue (it queues a node once per neighbour
/// that reaches it, so some graphs make it grow exponentially): past this naiad fails with
/// `LAYOUT_LIMIT`, where v12 hangs.
pub const QUEUE_LIMIT: usize = 1_000_000;

/// `String.prototype.localeCompare`-free `sort()`: by UTF-16 code units.
fn utf16_less(a: &str, b: &str) -> bool {
    a.encode_utf16().lt(b.encode_utf16())
}

/// The key of a pair of groups in [`DataStructures::group_alignments`].
pub fn group_key(a: &str, b: &str) -> (String, String) {
    if utf16_less(b, a) {
        (b.to_owned(), a.to_owned())
    } else {
        (a.to_owned(), b.to_owned())
    }
}

/// `getDataStructures`.
///
/// # Errors
///
/// `LAYOUT_LIMIT` when the search would queue more than [`QUEUE_LIMIT`] nodes.
pub fn data_structures(model: &ArchitectureModel) -> Result<DataStructures, Diagnostic> {
    let index: HashMap<&str, usize> = model
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let parent = |id: &str| {
        index
            .get(id)
            .and_then(|&i| model.nodes[i].parent.as_deref())
    };
    // Each node's edges, in the order they were added.
    let mut node_edges: Vec<Vec<usize>> = vec![Vec::new(); model.nodes.len()];
    for (k, e) in model.edges.iter().enumerate() {
        if let (Some(&a), Some(&b)) = (index.get(e.lhs_id.as_str()), index.get(e.rhs_id.as_str())) {
            node_edges[a].push(k);
            node_edges[b].push(k);
        }
    }
    let mut group_alignments = HashMap::new();
    let mut adj: Vec<OrderedMap<(Dir, Dir), usize>> = Vec::with_capacity(model.nodes.len());
    for (i, node) in model.nodes.iter().enumerate() {
        let mut directions = OrderedMap::new();
        for &k in &node_edges[i] {
            let e = &model.edges[k];
            if let (Some(lg), Some(rg)) = (parent(&e.lhs_id), parent(&e.rhs_id))
                && lg != rg
            {
                let a = alignment(e.lhs_dir, e.rhs_dir);
                if a != Alignment::Bend {
                    group_alignments.insert(group_key(lg, rg), a);
                }
            }
            if e.lhs_id == node.id {
                if let Some(p) = pair(e.lhs_dir, e.rhs_dir) {
                    directions.set(p, index[e.rhs_id.as_str()]);
                }
            } else if let Some(p) = pair(e.rhs_dir, e.lhs_dir) {
                directions.set(p, index[e.lhs_id.as_str()]);
            }
        }
        adj.push(directions);
    }
    let n = model.nodes.len();
    let mut visited = vec![false; n];
    // `notVisited`, a Set in node order: the first left is the next start.
    let mut next_start = 0;
    let mut queued = 0usize;
    let mut spatial_maps = Vec::new();
    loop {
        while next_start < n && visited[next_start] {
            next_start += 1;
        }
        if next_start == n {
            break;
        }
        let mut map: OrderedMap<usize, (i64, i64)> = OrderedMap::new();
        map.set(next_start, (0, 0));
        let mut queue = VecDeque::from([next_start]);
        while let Some(id) = queue.pop_front() {
            visited[id] = true;
            let pos = *map.get(&id).unwrap_or(&(0, 0));
            for &(dir, rhs) in adj[id].iter() {
                if !visited[rhs] {
                    map.set(rhs, shift(pos, dir));
                    queue.push_back(rhs);
                    queued += 1;
                    if queued > QUEUE_LIMIT {
                        return Err(Diagnostic::error(
                            "LAYOUT_LIMIT",
                            "The diagram's edges take too long to place: Mermaid 12 would not \
                             finish laying it out.",
                            Range::default(),
                        ));
                    }
                }
            }
        }
        let mut named = OrderedMap::new();
        for &(id, pos) in map.iter() {
            named.set(model.nodes[id].id.clone(), pos);
        }
        spatial_maps.push(named);
    }
    Ok(DataStructures {
        spatial_maps,
        group_alignments,
    })
}
