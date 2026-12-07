// Ported from @mermaid-js/diagram-architecture 13.0.0-beta.5, `src/parser/normalise.ts` and
// `src/codes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The model as v12's `ArchitectureDB` built it: its checks, in its order, over its id table.
//! Each failed check is an error with v12's message (D504's group-end check takes Pele's).
//! Unlike v12's DB, a declaration whose parent check fails is still registered, without its
//! parent, and the parse goes on. Upstream's `related` locations are not kept.

use std::collections::{HashMap, HashSet};

use naiad_core::Severity;

use crate::model::{
    AlignDirection, Alignment, ArchitectureModel, Edge, Group, Junction, Service, Side,
};
use crate::parser::Found;

/// v12: `The service id [a] is already in use by another node` (services, junctions, groups).
pub const ARCHITECTURE_DUPLICATE_ID: &str = "ARCHITECTURE_DUPLICATE_ID";
/// v12: `The service [a] cannot be placed within itself`.
pub const ARCHITECTURE_SELF_PARENT: &str = "ARCHITECTURE_SELF_PARENT";
/// v12: `The service [a]'s parent does not exist. Please make sure …`.
pub const ARCHITECTURE_UNKNOWN_PARENT: &str = "ARCHITECTURE_UNKNOWN_PARENT";
/// v12: `The service [a]'s parent is not a group`.
pub const ARCHITECTURE_PARENT_NOT_GROUP: &str = "ARCHITECTURE_PARENT_NOT_GROUP";
/// v12: `The left-hand id [a] does not yet exist. Please create …` (or `right-hand`).
pub const ARCHITECTURE_UNKNOWN_ID: &str = "ARCHITECTURE_UNKNOWN_ID";
/// An edge end that names a group, where v12 threw a `TypeError`.
pub const ARCHITECTURE_GROUP_EDGE_END: &str = "ARCHITECTURE_GROUP_EDGE_END";
/// v12: `The left-hand id [a] is modified to traverse the group boundary, but …`.
pub const ARCHITECTURE_GROUP_EDGE_SAME_GROUP: &str = "ARCHITECTURE_GROUP_EDGE_SAME_GROUP";
/// v12: `align row references [x], which is not a service or junction`.
pub const ARCHITECTURE_ALIGN_MEMBER: &str = "ARCHITECTURE_ALIGN_MEMBER";
/// v12: `align row lists [x] more than once`.
pub const ARCHITECTURE_ALIGN_REPEAT: &str = "ARCHITECTURE_ALIGN_REPEAT";
/// v12: `An align directive requires at least two members; got 1` (the grammar asks for two).
pub const ARCHITECTURE_ALIGN_SHORT: &str = "ARCHITECTURE_ALIGN_SHORT";
/// Warning: `{group}` on an edge end whose service or junction is in no group; ignored.
pub const ARCHITECTURE_GROUP_EDGE_UNGROUPED: &str = "ARCHITECTURE_GROUP_EDGE_UNGROUPED";

/// A name and its range (UTF-16).
#[derive(Clone, Debug)]
pub struct Name {
    pub value: String,
    pub range: (usize, usize),
}

/// A parsed `group` statement.
pub struct GroupNode {
    pub ast: String,
    pub name: Name,
    pub icon: Option<String>,
    pub label: Option<String>,
    /// The label was written as a markdown string (#1368).
    pub label_markdown: bool,
    pub parent: Option<Name>,
}

/// A parsed `service` statement.
pub struct ServiceNode {
    pub ast: String,
    pub name: Name,
    pub icon: Option<String>,
    pub icon_text: Option<String>,
    /// The text icon was written as a markdown string.
    pub icon_text_markdown: bool,
    pub label: Option<String>,
    pub label_markdown: bool,
    pub parent: Option<Name>,
}

/// A parsed `junction` statement.
pub struct JunctionNode {
    pub ast: String,
    pub name: Name,
    pub parent: Option<Name>,
}

/// One end of a parsed edge.
pub struct EndNode {
    pub name: Name,
    pub side: Side,
    pub into: bool,
    /// The range of its `{group}`, when written.
    pub group: Option<(usize, usize)>,
}

/// A parsed edge.
pub struct EdgeNode {
    pub ast: String,
    pub lhs: EndNode,
    pub rhs: EndNode,
    pub label: Option<String>,
    pub label_markdown: bool,
}

/// A parsed `align` statement.
pub struct AlignNode {
    pub ast: String,
    pub range: (usize, usize),
    pub direction: AlignDirection,
    pub members: Vec<Name>,
}

/// What the parser read.
pub struct Parts {
    pub groups: Vec<GroupNode>,
    pub services: Vec<ServiceNode>,
    pub junctions: Vec<JunctionNode>,
    pub edges: Vec<EdgeNode>,
    pub alignments: Vec<AlignNode>,
    /// Ids declared by a statement with a syntax error.
    pub broken: HashSet<String>,
    pub title: String,
    pub title_ast: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
    pub front_matter_title: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Entry {
    Group,
    Node,
}

/// Where a failed check points.
#[derive(Clone, Copy, PartialEq, Eq)]
enum At {
    Id,
    Parent,
    Lhs,
    Rhs,
    Member(usize),
}

struct Problem {
    code: &'static str,
    message: String,
    at: At,
}

fn problem(code: &'static str, message: String, at: At) -> Problem {
    Problem { code, message, at }
}

/// v12's `ArchitectureDB` checks over its id table.
#[derive(Default)]
struct Registry {
    ids: HashMap<String, Entry>,
    /// Each service's and junction's group (`None`: none).
    parents: HashMap<String, Option<String>>,
}

impl Registry {
    /// v12's `addService`, `addJunction` and `addGroup`: (problem, added, kept parent).
    fn add(
        &mut self,
        kind: &str,
        id: &str,
        parent: Option<&str>,
    ) -> (Option<Problem>, bool, Option<String>) {
        if let Some(known) = self.ids.get(id) {
            let other = match known {
                Entry::Group => "group",
                Entry::Node => "node",
            };
            let taken = problem(
                ARCHITECTURE_DUPLICATE_ID,
                format!("The {kind} id [{id}] is already in use by another {other}"),
                At::Id,
            );
            return (Some(taken), false, None);
        }
        let failed = parent.and_then(|p| self.parent_problem(kind, id, p));
        let kept = if failed.is_some() {
            None
        } else {
            parent.map(str::to_owned)
        };
        self.ids.insert(
            id.to_owned(),
            if kind == "group" {
                Entry::Group
            } else {
                Entry::Node
            },
        );
        if kind != "group" {
            self.parents.insert(id.to_owned(), kept.clone());
        }
        (failed, true, kept)
    }

    fn parent_problem(&self, kind: &str, id: &str, parent: &str) -> Option<Problem> {
        if id == parent {
            return Some(problem(
                ARCHITECTURE_SELF_PARENT,
                format!("The {kind} [{id}] cannot be placed within itself"),
                At::Parent,
            ));
        }
        match self.ids.get(parent) {
            None => Some(problem(
                ARCHITECTURE_UNKNOWN_PARENT,
                format!(
                    "The {kind} [{id}]'s parent does not exist. Please make sure the parent is created before this {kind}"
                ),
                At::Parent,
            )),
            Some(Entry::Node) => Some(problem(
                ARCHITECTURE_PARENT_NOT_GROUP,
                format!("The {kind} [{id}]'s parent is not a group"),
                At::Parent,
            )),
            Some(Entry::Group) => None,
        }
    }

    fn has(&self, id: &str) -> bool {
        self.ids.contains_key(id)
    }

    fn group_of(&self, id: &str) -> Option<&str> {
        self.parents.get(id).and_then(|p| p.as_deref())
    }

    /// v12's `addEdge` checks.
    fn edge(&self, lhs: &str, rhs: &str, lhs_group: bool, rhs_group: bool) -> Option<Problem> {
        for (side, id, at) in [("left", lhs, At::Lhs), ("right", rhs, At::Rhs)] {
            if !self.ids.contains_key(id) {
                return Some(problem(
                    ARCHITECTURE_UNKNOWN_ID,
                    format!(
                        "The {side}-hand id [{id}] does not yet exist. Please create the service/group before declaring an edge to it."
                    ),
                    at,
                ));
            }
        }
        for (side, id, at) in [("left", lhs, At::Lhs), ("right", rhs, At::Rhs)] {
            if self.ids.get(id) == Some(&Entry::Group) {
                return Some(problem(
                    ARCHITECTURE_GROUP_EDGE_END,
                    format!(
                        "The {side}-hand id [{id}] is a group. Add {{group}} to a service inside it instead."
                    ),
                    at,
                ));
            }
        }
        let a = self.group_of(lhs);
        let b = self.group_of(rhs);
        if a.is_none() || a != b {
            return None;
        }
        for (side, id, crosses, at) in [
            ("left", lhs, lhs_group, At::Lhs),
            ("right", rhs, rhs_group, At::Rhs),
        ] {
            if crosses {
                return Some(problem(
                    ARCHITECTURE_GROUP_EDGE_SAME_GROUP,
                    format!(
                        "The {side}-hand id [{id}] is modified to traverse the group boundary, but the edge does not pass through two groups."
                    ),
                    at,
                ));
            }
        }
        None
    }

    /// v12's `addLayoutHint` checks.
    fn align(&self, direction: &str, members: &[String]) -> Option<Problem> {
        if members.len() < 2 {
            return Some(problem(
                ARCHITECTURE_ALIGN_SHORT,
                format!(
                    "An align directive requires at least two members; got {}",
                    members.len()
                ),
                At::Member(0),
            ));
        }
        self.members(direction, members)
    }

    fn members(&self, direction: &str, members: &[String]) -> Option<Problem> {
        let mut seen = HashSet::new();
        for (k, id) in members.iter().enumerate() {
            if self.ids.get(id.as_str()) != Some(&Entry::Node) {
                return Some(problem(
                    ARCHITECTURE_ALIGN_MEMBER,
                    format!(
                        "align {direction} references [{id}], which is not a service or junction"
                    ),
                    At::Member(k),
                ));
            }
            if !seen.insert(id.as_str()) {
                return Some(problem(
                    ARCHITECTURE_ALIGN_REPEAT,
                    format!("align {direction} lists [{id}] more than once"),
                    At::Member(k),
                ));
            }
        }
        None
    }
}

/// Builds the model; errors and the warning go to `found`.
pub fn normalise(parts: Parts, found: &mut Vec<Found>) -> ArchitectureModel {
    let mut n = Normaliser {
        parts: &parts,
        found,
        db: Registry::default(),
        parent_dropped: HashSet::new(),
        ungrouped: Vec::new(),
    };
    // v12's order: every group, then services, junctions, edges and alignments.
    let groups = n.groups();
    let services = n.services();
    let junctions = n.junctions();
    let edges = parts.edges.iter().filter_map(|e| n.edge(e)).collect();
    let alignments = n.alignments();
    n.flush_ungrouped();
    let title = if parts.title.is_empty() {
        parts.front_matter_title.clone().filter(|t| !t.is_empty())
    } else {
        Some(parts.title.clone())
    };
    ArchitectureModel {
        groups,
        services,
        junctions,
        edges,
        alignments,
        title,
        title_ast_id: if parts.title.is_empty() {
            None
        } else {
            parts.title_ast.clone()
        },
        acc_title: parts.acc_title.clone(),
        acc_descr: parts.acc_descr.clone(),
        warnings: Vec::new(),
    }
}

struct Normaliser<'a> {
    parts: &'a Parts,
    found: &'a mut Vec<Found>,
    db: Registry,
    /// Ids registered without the parent they named (the parent check failed).
    parent_dropped: HashSet<String>,
    /// `{group}` ends in no group: (range, id).
    ungrouped: Vec<((usize, usize), String)>,
}

impl Normaliser<'_> {
    fn error(&mut self, p: &Problem, range: (usize, usize)) {
        self.found
            .push((p.code, Severity::Error, p.message.clone(), range));
    }

    fn groups(&mut self) -> Vec<Group> {
        let parts = self.parts;
        let mut out = Vec::new();
        for g in &parts.groups {
            let Some(parent) = self.declare("group", &g.name, g.parent.as_ref()) else {
                continue;
            };
            out.push(Group {
                id: g.name.value.clone(),
                icon: g.icon.clone(),
                title: g.label.clone(),
                title_markdown: g.label.is_some() && g.label_markdown,
                parent,
                ast_id: g.ast.clone(),
            });
        }
        out
    }

    fn services(&mut self) -> Vec<Service> {
        let parts = self.parts;
        let mut out = Vec::new();
        for s in &parts.services {
            let Some(parent) = self.declare("service", &s.name, s.parent.as_ref()) else {
                continue;
            };
            out.push(Service {
                id: s.name.value.clone(),
                icon: s.icon.clone(),
                icon_text: s.icon_text.clone(),
                icon_text_markdown: s.icon_text.is_some() && s.icon_text_markdown,
                title: s.label.clone(),
                title_markdown: s.label.is_some() && s.label_markdown,
                parent,
                ast_id: s.ast.clone(),
            });
        }
        out
    }

    fn junctions(&mut self) -> Vec<Junction> {
        let parts = self.parts;
        let mut out = Vec::new();
        for j in &parts.junctions {
            let Some(parent) = self.declare("junction", &j.name, j.parent.as_ref()) else {
                continue;
            };
            out.push(Junction {
                id: j.name.value.clone(),
                parent,
                ast_id: j.ast.clone(),
            });
        }
        out
    }

    /// v12's `addLayoutHint` for each `align`; one that fails a check is left out.
    fn alignments(&mut self) -> Vec<Alignment> {
        let parts = self.parts;
        let mut out = Vec::new();
        for a in &parts.alignments {
            let checked: Vec<&Name> = a
                .members
                .iter()
                .filter(|m| !self.is_broken(&m.value))
                .collect();
            let broken = checked.len() < a.members.len();
            let members: Vec<String> = checked.iter().map(|m| m.value.clone()).collect();
            let direction = a.direction.name();
            let failed = if broken {
                self.db.members(direction, &members)
            } else {
                self.db.align(direction, &members)
            };
            if let Some(f) = &failed {
                let range = match f.at {
                    At::Member(k) => checked.get(k).map_or(a.range, |m| m.range),
                    _ => a.range,
                };
                self.error(f, range);
            }
            if failed.is_some() || broken {
                continue;
            }
            out.push(Alignment {
                direction: a.direction,
                members,
                ast_id: a.ast.clone(),
            });
        }
        out
    }

    /// Whether `id` was declared only by a statement with a syntax error.
    fn is_broken(&self, id: &str) -> bool {
        self.parts.broken.contains(id) && !self.db.has(id)
    }

    /// Registers a declaration: `Some(parent)` once added, `None` when its id was taken.
    fn declare(
        &mut self,
        kind: &str,
        name: &Name,
        parent: Option<&Name>,
    ) -> Option<Option<String>> {
        let id = name.value.as_str();
        let (failed, added, kept) = self.db.add(kind, id, parent.map(|p| p.value.as_str()));
        if let Some(f) = &failed {
            if f.at == At::Parent {
                self.parent_dropped.insert(id.to_owned());
            }
            // A parent whose own declaration had a syntax error: no second error.
            let quiet = f.code == ARCHITECTURE_UNKNOWN_PARENT
                && parent.is_some_and(|p| self.parts.broken.contains(&p.value));
            if !quiet {
                let range = match (f.at, parent) {
                    (At::Parent, Some(p)) => p.range,
                    _ => name.range,
                };
                self.error(f, range);
            }
        }
        added.then_some(kept)
    }

    fn edge(&mut self, e: &EdgeNode) -> Option<Edge> {
        let (lhs, rhs) = (&e.lhs, &e.rhs);
        let lhs_broken = self.is_broken(&lhs.name.value);
        if lhs_broken || self.is_broken(&rhs.name.value) {
            // An end whose declaration had a syntax error: no error for it, but the other end
            // is still checked; the edge is left out.
            let (other, side) = if lhs_broken {
                (rhs, "right")
            } else {
                (lhs, "left")
            };
            if !self.is_broken(&other.name.value) && !self.db.has(&other.name.value) {
                self.found.push((
                    ARCHITECTURE_UNKNOWN_ID,
                    Severity::Error,
                    format!(
                        "The {side}-hand id [{}] does not yet exist. Please create the service/group before declaring an edge to it.",
                        other.name.value
                    ),
                    other.name.range,
                ));
            }
            return None;
        }
        if let Some(f) = self.db.edge(
            &lhs.name.value,
            &rhs.name.value,
            lhs.group.is_some(),
            rhs.group.is_some(),
        ) {
            let range = if f.at == At::Lhs {
                lhs.name.range
            } else {
                rhs.name.range
            };
            self.error(&f, range);
            return None;
        }
        let lhs_group = self.group_flag(lhs);
        let rhs_group = self.group_flag(rhs);
        Some(Edge {
            lhs_id: lhs.name.value.clone(),
            lhs_dir: lhs.side,
            lhs_into: lhs.into,
            lhs_group,
            rhs_id: rhs.name.value.clone(),
            rhs_dir: rhs.side,
            rhs_into: rhs.into,
            rhs_group,
            title: e.label.clone(),
            title_markdown: e.label.is_some() && e.label_markdown,
            ast_id: e.ast.clone(),
        })
    }

    /// An end's `{group}`: kept when its id is in a group, else ignored with the warning.
    fn group_flag(&mut self, end: &EndNode) -> bool {
        let Some(range) = end.group else {
            return false;
        };
        if self.db.group_of(&end.name.value).is_some() {
            return true;
        }
        // Its `in` failed and was reported: no second diagnostic.
        if self.parent_dropped.contains(&end.name.value) {
            return false;
        }
        self.ungrouped.push((range, end.name.value.clone()));
        false
    }

    /// One `ARCHITECTURE_GROUP_EDGE_UNGROUPED` at the first place.
    fn flush_ungrouped(&mut self) {
        let Some((range, id)) = self.ungrouped.first().cloned() else {
            return;
        };
        self.found.push((
            ARCHITECTURE_GROUP_EDGE_UNGROUPED,
            Severity::Warning,
            format!(
                "`{{group}}` after `{id}` is ignored: `{id}` is in no group, so the edge has no group border to meet. Put `{id}` in a group with `in`, or drop the `{{group}}`."
            ),
            range,
        ));
    }
}
