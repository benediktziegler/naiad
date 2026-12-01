// Ported from @mermaid-js/diagram-usecase 13.0.0-alpha.1, `src/parser/build.ts` and
// `src/parser/assemble.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Collects the drafts of one parse and resolves them into the model, as v12's
//! `UsecaseModelBuilder` did: declarations in offset order, relation ends, metadata, notes,
//! classes and styles, with v12's checks as error diagnostics.

use std::collections::{HashMap, HashSet};

use naiad_core::limits::{Limits, limit_breach};

use crate::json::{Json, json_rows};
use crate::model::{
    Actor, Boundary, ClassDef, JsonRow, JsonTable, LabelType, Note, Relationship, UseCase,
    UsecaseModel,
};
use crate::text::{esc, shown};

/// A source range in UTF-16 units.
pub type Span = (usize, usize);

/// A second declaration that disagrees with the first (label, shape, kind or boundary).
pub const USECASE_CONFLICT: &str = "USECASE_CONFLICT";
/// An id declared twice in a way upstream refuses.
pub const USECASE_DUPLICATE_ID: &str = "USECASE_DUPLICATE_ID";
/// A relationship, note or style naming an element that does not exist.
pub const USECASE_UNRESOLVED: &str = "USECASE_UNRESOLVED";
/// An `@{ … }` metadata block with an unknown key or value.
pub const USECASE_INVALID_METADATA: &str = "USECASE_INVALID_METADATA";
/// A relationship upstream refuses (an include or extend between actors, a boundary end).
pub const USECASE_INVALID_RELATION: &str = "USECASE_INVALID_RELATION";
/// A `:::` or `class` naming a class no `classDef` declares.
pub const USECASE_UNDECLARED_CLASS: &str = "USECASE_UNDECLARED_CLASS";
/// An element upstream refuses, such as an empty name.
pub const USECASE_INVALID_ELEMENT: &str = "USECASE_INVALID_ELEMENT";
/// A note upstream refuses.
pub const USECASE_INVALID_NOTE: &str = "USECASE_INVALID_NOTE";
/// A `json` table whose value is not a JSON object.
pub const USECASE_INVALID_JSON: &str = "USECASE_INVALID_JSON";
/// A `<<` without its `>>`.
pub const USECASE_UNCLOSED_STEREOTYPE: &str = "USECASE_UNCLOSED_STEREOTYPE";
/// A markdown label without its closing backtick and quote.
pub const USECASE_UNCLOSED_MARKDOWN: &str = "USECASE_UNCLOSED_MARKDOWN";
/// A `json` table whose object is not closed.
pub const USECASE_UNCLOSED_JSON: &str = "USECASE_UNCLOSED_JSON";
/// A `systemBoundary` without its `end`.
pub const USECASE_UNCLOSED_BOUNDARY: &str = "USECASE_UNCLOSED_BOUNDARY";
/// An `accDescr {` block without its `}`.
pub const USECASE_UNCLOSED_ACC_DESCR: &str = "USECASE_UNCLOSED_ACC_DESCR";

/// A `class` statement: its targets with their ranges, and its classes.
type ClassAssignment = (Vec<(String, Span)>, Vec<String>);

/// A label as v12's lexer read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub raw: String,
    pub kind: LabelType,
}

impl Label {
    pub fn text(raw: impl Into<String>) -> Self {
        Self {
            raw: raw.into(),
            kind: LabelType::Text,
        }
    }
}

/// A metadata value: a word or text, or `true` / `false`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetaValue {
    Str(String),
    Bool(bool),
}

impl MetaValue {
    fn str(&self) -> Option<&str> {
        match self {
            MetaValue::Str(s) => Some(s),
            MetaValue::Bool(_) => None,
        }
    }

    fn bool(&self) -> Option<bool> {
        match self {
            MetaValue::Bool(b) => Some(*b),
            MetaValue::Str(_) => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Property {
    pub key: String,
    pub value: MetaValue,
    pub range: Span,
}

#[derive(Debug, Clone, Default)]
pub struct Metadata {
    pub properties: Vec<Property>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementKind {
    Actor,
    Usecase,
}

impl ElementKind {
    fn name(self) -> &'static str {
        match self {
            ElementKind::Actor => "actor",
            ElementKind::Usecase => "usecase",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ElementDraft {
    pub id: String,
    pub kind: ElementKind,
    pub label: Label,
    pub range: Span,
    pub generated: bool,
    pub classes: Vec<String>,
    pub parent: Option<(String, Span)>,
    pub shape: Option<&'static str>,
    pub metadata: Option<Metadata>,
    pub stereotype: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BoundaryDraft {
    pub id: String,
    pub label: Label,
    pub range: Span,
    pub generated: bool,
    pub classes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct JsonDraft {
    pub id: String,
    pub range: Span,
    pub value: Json,
    pub classes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct EndDraft {
    pub id: String,
    pub label: Label,
    pub range: Span,
    pub generated: bool,
    pub declaration: bool,
    pub classes: bool,
}

#[derive(Debug, Clone)]
pub struct RelationDraft {
    pub ast_id: String,
    pub source: EndDraft,
    pub target: EndDraft,
    pub range: Span,
    pub kind: &'static str,
    pub arrow_type: &'static str,
    pub minlen: f64,
    pub explicit_id: Option<(String, Span)>,
    pub label: Option<Label>,
}

struct NoteDraft {
    ast_id: String,
    target: String,
    target_range: Span,
    label: Label,
}

struct Assignment {
    target: String,
    target_range: Span,
    metadata: Metadata,
}

/// One model check's error: code, message, range.
pub type Report = (&'static str, String, Span);

#[derive(Clone)]
struct Symbol {
    kind: &'static str,
    generated: bool,
}

#[derive(Clone)]
struct ElementState {
    kind: ElementKind,
    id: String,
    label: Label,
    range: Span,
    classes: Vec<String>,
    styles: Vec<String>,
    parent: Option<(String, Span)>,
    shape: Option<&'static str>,
    stereotype: Option<String>,
    stereotype_range: Option<Span>,
    business: Option<bool>,
    actor_type: Option<String>,
    icon: Option<String>,
}

struct BoundaryState {
    id: String,
    range: Span,
    label: Label,
    classes: Vec<String>,
    styles: Vec<String>,
    members: Vec<String>,
    kind: Option<String>,
}

/// An insertion-ordered map from id to index.
struct Ordered<T> {
    items: Vec<T>,
    index: HashMap<String, usize>,
}

impl<T> Default for Ordered<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            index: HashMap::new(),
        }
    }
}

impl<T> Ordered<T> {
    fn get(&self, id: &str) -> Option<usize> {
        self.index.get(id).copied()
    }

    fn insert(&mut self, id: &str, v: T) -> usize {
        match self.index.get(id) {
            Some(&i) => {
                self.items[i] = v;
                i
            }
            None => {
                self.items.push(v);
                self.index.insert(id.to_owned(), self.items.len() - 1);
                self.items.len() - 1
            }
        }
    }
}

/// Appends the `values` `target` lacks, in order (v12's `pushUnique`).
fn push_unique(target: &mut Vec<String>, values: &[String]) {
    let mut set: HashSet<String> = target.iter().cloned().collect();
    for v in values {
        if set.insert(v.clone()) {
            target.push(v.clone());
        }
    }
}

const GEOMETRIES: [&str; 3] = ["normal", "hollow", "awesome"];
const BOUNDARY_TYPES: [&str; 2] = ["rect", "package"];
const ANIMATIONS: [&str; 2] = ["fast", "slow"];

fn is_in(v: &MetaValue, list: &[&str]) -> bool {
    v.str().is_some_and(|s| list.contains(&s))
}

fn label_suffix(label: Option<&str>) -> String {
    label.map_or(String::new(), |l| format!(" (label \"{}\")", shown(l)))
}

struct Conflict<'a> {
    code: &'static str,
    message: String,
    at: Span,
    label: Option<&'a str>,
}

/// The drafts of one parse.
#[derive(Default)]
pub struct Builder {
    elements: Vec<ElementDraft>,
    boundary_drafts: Vec<BoundaryDraft>,
    json_drafts: Vec<JsonDraft>,
    relation_drafts: Vec<RelationDraft>,
    note_drafts: Vec<NoteDraft>,
    assignments: Vec<Assignment>,
    class_assignments: Vec<ClassAssignment>,
    style_assignments: Vec<(String, Span, Vec<String>)>,
    class_definitions: Vec<(Vec<String>, Vec<String>)>,
    direction: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
    reports: Vec<Report>,
    /// The integrator's limits (`maxNodes`, `maxEdges`).
    pub limits: Limits,
    /// The target ranges of the notes kept, in order.
    noted: Vec<Span>,
}

impl Builder {
    pub fn add_element(&mut self, d: ElementDraft) {
        self.elements.push(d);
    }

    pub fn add_boundary(&mut self, d: BoundaryDraft) {
        self.boundary_drafts.push(d);
    }

    pub fn add_json(&mut self, d: JsonDraft) {
        self.json_drafts.push(d);
    }

    pub fn add_relationship(&mut self, d: RelationDraft) {
        self.relation_drafts.push(d);
    }

    pub fn add_note(&mut self, ast_id: String, target: String, target_range: Span, label: Label) {
        self.note_drafts.push(NoteDraft {
            ast_id,
            target,
            target_range,
            label,
        });
    }

    pub fn add_metadata(&mut self, target: String, target_range: Span, metadata: Metadata) {
        self.assignments.push(Assignment {
            target,
            target_range,
            metadata,
        });
    }

    pub fn add_class_def(&mut self, ids: Vec<String>, styles: Vec<String>) {
        self.class_definitions.push((ids, styles));
    }

    pub fn add_class_assignment(&mut self, targets: Vec<(String, Span)>, classes: Vec<String>) {
        self.class_assignments.push((targets, classes));
    }

    pub fn add_style(&mut self, target: String, range: Span, styles: Vec<String>) {
        self.style_assignments.push((target, range, styles));
    }

    pub fn set_direction(&mut self, d: &str) {
        self.direction = Some(if d == "TD" { "TB".into() } else { d.into() });
    }

    fn error(&mut self, code: &'static str, message: String, at: Span) {
        self.reports.push((code, message, at));
    }

    /// v12's `conflict()`: the message at `at`, the earlier declaration as related info.
    fn conflict(&mut self, c: Conflict<'_>) {
        let message = format!("{}{}", c.message, label_suffix(c.label));
        self.error(c.code, message, c.at);
    }

    fn invalid_metadata(&mut self, id: &str, kind: &str, p: &Property) {
        self.error(
            USECASE_INVALID_METADATA,
            format!("Metadata property '{}' is invalid for {kind} '{id}'", p.key),
            p.range,
        );
    }

    /// Resolves the drafts into the model; the model checks' errors in the order found.
    pub fn build(mut self, title: Option<String>) -> (UsecaseModel, Vec<Report>) {
        let mut symbols: HashMap<String, Symbol> = HashMap::new();
        let mut elements: Ordered<ElementState> = Ordered::default();
        let mut boundaries: Ordered<BoundaryState> = Ordered::default();
        let mut first: HashMap<String, usize> = HashMap::new();
        fn seen(first: &mut HashMap<String, usize>, id: &str, at: usize) {
            match first.get_mut(id) {
                Some(was) if at < *was => *was = at,
                Some(_) => {}
                None => {
                    first.insert(id.to_owned(), at);
                }
            }
        }
        for r in &self.relation_drafts {
            seen(&mut first, &r.source.id, r.source.range.0);
            seen(&mut first, &r.target.id, r.target.range.0);
        }
        for d in &self.elements {
            seen(&mut first, &d.id, d.range.0);
        }
        for d in &self.boundary_drafts {
            seen(&mut first, &d.id, d.range.0);
        }
        for d in &self.json_drafts {
            seen(&mut first, &d.id, d.range.0);
        }
        self.declarations(&mut symbols, &mut elements, &mut boundaries);
        let mut relationships = self.relationships(&mut symbols, &mut elements, &mut first);
        let mut edges: HashMap<String, usize> = HashMap::new();
        for (i, r) in relationships.iter().enumerate() {
            edges.insert(r.id.clone(), i);
        }
        self.apply_metadata(
            &symbols,
            &mut elements,
            &mut boundaries,
            &mut relationships,
            &edges,
        );
        self.check_elements(&elements);
        self.members(&mut boundaries);
        let notes = self.notes(&symbols);
        let by_first = |id: &str| first.get(id).copied().unwrap_or(0);

        // What `class` and `style` reach, by the kind the id resolves to (v12's `getStylable`).
        #[derive(Clone, Copy)]
        enum Target {
            Element(usize),
            Boundary(usize),
            Json(usize),
            Edge(usize),
        }
        let mut json_order: Vec<usize> = (0..self.json_drafts.len()).collect();
        json_order.sort_by_key(|&i| by_first(&self.json_drafts[i].id));
        let mut json_tables: Vec<(String, Json, Vec<String>, Vec<String>)> = json_order
            .iter()
            .map(|&i| {
                let j = &self.json_drafts[i];
                (j.id.clone(), j.value.clone(), j.classes.clone(), Vec::new())
            })
            .collect();
        let mut boundary_order: Vec<usize> = (0..boundaries.items.len()).collect();
        boundary_order.sort_by_key(|&i| by_first(&boundaries.items[i].id));
        let mut stylables: HashMap<String, Target> = HashMap::new();
        let kind_of = |id: &str| symbols.get(id).map(|s| s.kind);
        for (i, e) in elements.items.iter().enumerate() {
            if kind_of(&e.id) == Some(e.kind.name()) {
                stylables.insert(e.id.clone(), Target::Element(i));
            }
        }
        for &i in &boundary_order {
            let b = &boundaries.items[i];
            if kind_of(&b.id) == Some("boundary") {
                stylables.insert(b.id.clone(), Target::Boundary(i));
            }
        }
        for (i, j) in json_tables.iter().enumerate() {
            if kind_of(&j.0) == Some("json") {
                stylables.insert(j.0.clone(), Target::Json(i));
            }
        }
        for (i, r) in relationships.iter().enumerate() {
            if r.explicit_id && kind_of(&r.id) == Some("edge") {
                stylables.insert(r.id.clone(), Target::Edge(i));
            }
        }
        let class_assignments = std::mem::take(&mut self.class_assignments);
        let style_assignments = std::mem::take(&mut self.style_assignments);
        let target = |b: &mut Self, id: &str, range: Span| -> Option<Target> {
            let found = stylables.get(id).copied();
            if found.is_none() {
                b.error(
                    USECASE_UNRESOLVED,
                    format!("Class/style target '{id}' is unresolved or anonymous"),
                    range,
                );
            }
            found
        };
        for (targets, classes) in &class_assignments {
            for (id, range) in targets {
                let list = match target(&mut self, id, *range) {
                    Some(Target::Element(i)) => &mut elements.items[i].classes,
                    Some(Target::Boundary(i)) => &mut boundaries.items[i].classes,
                    Some(Target::Json(i)) => &mut json_tables[i].2,
                    Some(Target::Edge(i)) => &mut relationships[i].classes,
                    None => continue,
                };
                push_unique(list, classes);
            }
        }
        for (id, range, styles) in &style_assignments {
            let list = match target(&mut self, id, *range) {
                Some(Target::Element(i)) => &mut elements.items[i].styles,
                Some(Target::Boundary(i)) => &mut boundaries.items[i].styles,
                Some(Target::Json(i)) => &mut json_tables[i].3,
                Some(Target::Edge(i)) => &mut relationships[i].styles,
                None => continue,
            };
            list.extend(styles.iter().cloned());
        }
        self.check_limits(&elements, &boundaries);

        // The actors and use cases, in the order of their first mention.
        let mut element_order: Vec<usize> = (0..elements.items.len()).collect();
        element_order.sort_by_key(|&i| by_first(&elements.items[i].id));
        let shown_all = |v: &[String]| v.iter().map(|s| shown(s)).collect::<Vec<_>>();
        let mut actors = Vec::new();
        let mut use_cases = Vec::new();
        for &i in &element_order {
            let s = &elements.items[i];
            match s.kind {
                ElementKind::Actor => actors.push(Actor {
                    ast_id: format!("actor:{}", esc(&s.id)),
                    id: s.id.clone(),
                    label: shown(&s.label.raw),
                    label_type: s.label.kind,
                    kind: if s.icon.as_deref().is_some_and(|i| !i.is_empty()) {
                        "icon".into()
                    } else {
                        s.actor_type.clone().unwrap_or_else(|| "normal".into())
                    },
                    icon: s.icon.clone().filter(|i| !i.is_empty()),
                    business: s.business.unwrap_or(false),
                    stereotype: s.stereotype.as_deref().map(shown),
                    parent_id: s.parent.as_ref().map(|p| p.0.clone()),
                    classes: s.classes.clone(),
                    styles: shown_all(&s.styles),
                }),
                ElementKind::Usecase => use_cases.push(UseCase {
                    ast_id: format!("usecase:{}", esc(&s.id)),
                    id: s.id.clone(),
                    label: shown(&s.label.raw),
                    label_type: s.label.kind,
                    shape: s.shape.unwrap_or("ellipse").into(),
                    business: s.business.unwrap_or(false),
                    stereotype: s.stereotype.as_deref().map(shown),
                    parent_id: s.parent.as_ref().map(|p| p.0.clone()),
                    classes: s.classes.clone(),
                    styles: shown_all(&s.styles),
                }),
            }
        }
        let boundary_list = boundary_order
            .iter()
            .map(|&i| {
                let b = &boundaries.items[i];
                Boundary {
                    ast_id: format!("boundary:{}", esc(&b.id)),
                    id: b.id.clone(),
                    label: shown(&b.label.raw),
                    label_type: b.label.kind,
                    kind: b.kind.clone().unwrap_or_else(|| "rect".into()),
                    members: b.members.clone(),
                    classes: b.classes.clone(),
                    styles: shown_all(&b.styles),
                }
            })
            .collect();
        let json_tables = json_tables
            .into_iter()
            .map(|(id, value, classes, styles)| JsonTable {
                ast_id: format!("json:{}", esc(&id)),
                rows: json_rows(&value)
                    .into_iter()
                    .map(|(k, a, v)| JsonRow {
                        key: shown(&k),
                        accessible_key: shown(&a),
                        value: shown(&v),
                    })
                    .collect(),
                id,
                value,
                classes,
                styles: shown_all(&styles),
            })
            .collect();
        let mut class_defs: Ordered<ClassDef> = Ordered::default();
        for (ids, styles) in &self.class_definitions {
            for id in ids {
                class_defs.insert(
                    id,
                    ClassDef {
                        id: id.clone(),
                        styles: shown_all(styles),
                    },
                );
            }
        }
        for r in &mut relationships {
            r.styles = shown_all(&r.styles);
            if let Some(l) = &r.label {
                r.label = Some(shown(l));
            }
        }
        let model = UsecaseModel {
            actors,
            use_cases,
            boundaries: boundary_list,
            relationships,
            notes,
            json_tables,
            class_defs: class_defs.items,
            direction: self.direction.clone().unwrap_or_else(|| "LR".into()),
            acc_title: shown(&self.acc_title),
            acc_descr: shown(&self.acc_descr),
            title,
            has_style: false,
            has_acc: false,
        };
        (model, self.reports)
    }

    /// The integrator's limits (#721), read from the resolved model (an element is one node
    /// however often it is named, at the first place that makes it): each cap once, at the
    /// first one over it in source order.
    fn check_limits(
        &mut self,
        elements: &Ordered<ElementState>,
        boundaries: &Ordered<BoundaryState>,
    ) {
        let mut nodes: Vec<Span> = elements.items.iter().map(|e| e.range).collect();
        nodes.extend(boundaries.items.iter().map(|b| b.range));
        nodes.extend(self.json_drafts.iter().map(|j| j.range));
        nodes.extend(self.noted.iter().copied());
        // Stable, as JavaScript's sort.
        nodes.sort_by_key(|r| r.0);
        let what = "actors, use cases, boundaries, JSON nodes and notes";
        let max = self.limits.max_nodes;
        for (i, &range) in nodes.iter().enumerate() {
            if let Some(m) = limit_breach(i + 1, max, what) {
                self.error("NODE_LIMIT", m, range);
            }
        }
        // From the source's name: a draft's own range starts at its arrow.
        let edges: Vec<Span> = self
            .relation_drafts
            .iter()
            .map(|r| (r.source.range.0, r.range.1))
            .collect();
        let max = self.limits.max_edges;
        for (i, &range) in edges.iter().enumerate() {
            if let Some(m) = limit_breach(i + 1, max, "relationships") {
                self.error("EDGE_LIMIT", m, range);
            }
        }
    }

    /// Registers the declarations in offset order: elements, boundaries, JSON, edge ids.
    fn declarations(
        &mut self,
        symbols: &mut HashMap<String, Symbol>,
        elements: &mut Ordered<ElementState>,
        boundaries: &mut Ordered<BoundaryState>,
    ) {
        enum D {
            Element(usize),
            Boundary(usize),
            Json(usize),
            Edge(usize),
        }
        let mut list: Vec<(usize, D)> = Vec::new();
        for (i, d) in self.elements.iter().enumerate() {
            list.push((d.range.0, D::Element(i)));
        }
        for (i, d) in self.boundary_drafts.iter().enumerate() {
            list.push((d.range.0, D::Boundary(i)));
        }
        for (i, d) in self.json_drafts.iter().enumerate() {
            list.push((d.range.0, D::Json(i)));
        }
        for (i, r) in self.relation_drafts.iter().enumerate() {
            if let Some((_, range)) = &r.explicit_id {
                list.push((range.0, D::Edge(i)));
            }
        }
        list.sort_by_key(|(at, _)| *at);
        for (_, d) in list {
            match d {
                D::Element(i) => {
                    let draft = self.elements[i].clone();
                    self.collect_element(&draft, symbols, elements);
                }
                D::Boundary(i) => {
                    let draft = self.boundary_drafts[i].clone();
                    self.collect_boundary(&draft, symbols, boundaries);
                }
                D::Json(i) => {
                    let (id, range) = (self.json_drafts[i].id.clone(), self.json_drafts[i].range);
                    self.register_unique(symbols, &id, "json", range);
                }
                D::Edge(i) => {
                    if let Some((id, range)) = self.relation_drafts[i].explicit_id.clone() {
                        self.register_unique(symbols, &id, "edge", range);
                    }
                }
            }
        }
    }

    /// v12's checks of a declaration against the id's earlier one. Whether one failed.
    fn clash(
        &mut self,
        id: &str,
        label: &Label,
        range: Span,
        generated: bool,
        kind: &'static str,
        origin: Option<&Symbol>,
    ) -> bool {
        let Some(origin) = origin else {
            return false;
        };
        let (code, message) = if origin.kind != kind {
            (
                USECASE_CONFLICT,
                format!("ID '{id}' is declared as both {} and {kind}", origin.kind),
            )
        } else if origin.generated || generated {
            (
                USECASE_DUPLICATE_ID,
                format!("Generated ID '{id}' collides with another declaration"),
            )
        } else {
            return false;
        };
        self.conflict(Conflict {
            code,
            message,
            at: range,
            label: generated.then_some(label.raw.as_str()),
        });
        true
    }

    fn collect_element(
        &mut self,
        draft: &ElementDraft,
        symbols: &mut HashMap<String, Symbol>,
        states: &mut Ordered<ElementState>,
    ) {
        let origin = symbols.get(&draft.id).cloned();
        if self.clash(
            &draft.id,
            &draft.label,
            draft.range,
            draft.generated,
            draft.kind.name(),
            origin.as_ref(),
        ) {
            return;
        }
        match states.get(&draft.id) {
            None => {
                let mut state = ElementState {
                    kind: draft.kind,
                    id: draft.id.clone(),
                    label: draft.label.clone(),
                    range: draft.range,
                    classes: draft.classes.clone(),
                    styles: Vec::new(),
                    parent: draft.parent.clone(),
                    shape: draft.shape,
                    stereotype: draft.stereotype.clone(),
                    stereotype_range: draft.stereotype.as_ref().map(|_| draft.range),
                    business: None,
                    actor_type: None,
                    icon: None,
                };
                self.declaration_metadata(&mut state, draft.metadata.as_ref());
                states.insert(&draft.id, state);
                symbols.insert(
                    draft.id.clone(),
                    Symbol {
                        kind: draft.kind.name(),
                        generated: draft.generated,
                    },
                );
            }
            Some(i) => {
                let mut existing = states.items[i].clone();
                self.merge(&mut existing, draft);
                states.items[i] = existing;
            }
        }
    }

    /// A later declaration of an element: v12's checks, then what it adds.
    fn merge(&mut self, existing: &mut ElementState, draft: &ElementDraft) {
        if existing.label != draft.label {
            self.conflict(Conflict {
                code: USECASE_CONFLICT,
                message: format!("ID '{}' has conflicting labels", draft.id),
                at: draft.range,
                label: None,
            });
        }
        if let (Some(a), Some(b)) = (draft.shape, existing.shape)
            && a != b
        {
            self.conflict(Conflict {
                code: USECASE_CONFLICT,
                message: format!("Use case '{}' has conflicting shapes", draft.id),
                at: draft.range,
                label: None,
            });
        }
        if let (Some(a), Some(b)) = (&draft.parent, &existing.parent)
            && a.0 != b.0
        {
            self.conflict(Conflict {
                code: USECASE_CONFLICT,
                message: format!(
                    "Element '{}' belongs to more than one system boundary",
                    draft.id
                ),
                at: a.1,
                label: None,
            });
        }
        if let (Some(a), Some(b)) = (&draft.stereotype, &existing.stereotype)
            && a != b
        {
            self.conflict(Conflict {
                code: USECASE_CONFLICT,
                message: format!("Element '{}' has conflicting stereotypes", draft.id),
                at: draft.range,
                label: None,
            });
        }
        if existing.shape.is_none() {
            existing.shape = draft.shape;
        }
        if existing.parent.is_none() {
            existing.parent = draft.parent.clone();
        }
        if existing.stereotype.is_none() && draft.stereotype.is_some() {
            existing.stereotype = draft.stereotype.clone();
            existing.stereotype_range = Some(draft.range);
        }
        push_unique(&mut existing.classes, &draft.classes);
        self.declaration_metadata(existing, draft.metadata.as_ref());
    }

    fn collect_boundary(
        &mut self,
        draft: &BoundaryDraft,
        symbols: &mut HashMap<String, Symbol>,
        states: &mut Ordered<BoundaryState>,
    ) {
        let origin = symbols.get(&draft.id).cloned();
        let registered = !self.clash(
            &draft.id,
            &draft.label,
            draft.range,
            draft.generated,
            "boundary",
            origin.as_ref(),
        );
        if let Some(i) = states.get(&draft.id) {
            if states.items[i].label != draft.label {
                self.conflict(Conflict {
                    code: USECASE_CONFLICT,
                    message: format!("Boundary '{}' has conflicting titles", draft.id),
                    at: draft.range,
                    label: None,
                });
            }
            push_unique(&mut states.items[i].classes, &draft.classes);
            return;
        }
        states.insert(
            &draft.id,
            BoundaryState {
                id: draft.id.clone(),
                range: draft.range,
                label: draft.label.clone(),
                classes: draft.classes.clone(),
                styles: Vec::new(),
                members: Vec::new(),
                kind: None,
            },
        );
        if registered {
            symbols.insert(
                draft.id.clone(),
                Symbol {
                    kind: "boundary",
                    generated: draft.generated,
                },
            );
        }
    }

    fn register_unique(
        &mut self,
        symbols: &mut HashMap<String, Symbol>,
        id: &str,
        kind: &'static str,
        range: Span,
    ) {
        if let Some(previous) = symbols.get(id) {
            let message = format!(
                "ID '{id}' is declared more than once ({} and {kind})",
                previous.kind
            );
            self.conflict(Conflict {
                code: USECASE_DUPLICATE_ID,
                message,
                at: range,
                label: None,
            });
            return;
        }
        symbols.insert(
            id.to_owned(),
            Symbol {
                kind,
                generated: false,
            },
        );
    }

    fn relationships(
        &mut self,
        symbols: &mut HashMap<String, Symbol>,
        states: &mut Ordered<ElementState>,
        first: &mut HashMap<String, usize>,
    ) -> Vec<Relationship> {
        let mut out = Vec::new();
        let mut anonymous = 0;
        let drafts = std::mem::take(&mut self.relation_drafts);
        for draft in &drafts {
            let source_kind = self.resolve_endpoint(&draft.source, symbols, states, first);
            let target_kind = self.resolve_endpoint(&draft.target, symbols, states, first);
            self.check_relationship(draft, source_kind, target_kind, symbols);
            let id = match &draft.explicit_id {
                Some((id, _)) => id.clone(),
                None => {
                    anonymous += 1;
                    format!("edge-{}", anonymous - 1)
                }
            };
            out.push(Relationship {
                ast_id: draft.ast_id.clone(),
                id,
                explicit_id: draft.explicit_id.is_some(),
                source: draft.source.id.clone(),
                target: draft.target.id.clone(),
                kind: draft.kind.into(),
                arrow_type: draft.arrow_type.into(),
                label: draft.label.as_ref().map(|l| l.raw.clone()),
                label_type: draft.label.as_ref().map(|l| l.kind),
                minlen: draft.minlen,
                classes: Vec::new(),
                styles: Vec::new(),
                animate: false,
                animation: None,
            });
        }
        self.relation_drafts = drafts;
        out
    }

    fn resolve_endpoint(
        &mut self,
        end: &EndDraft,
        symbols: &mut HashMap<String, Symbol>,
        states: &mut Ordered<ElementState>,
        first: &mut HashMap<String, usize>,
    ) -> &'static str {
        if end.classes && !end.declaration {
            self.error(
                USECASE_UNDECLARED_CLASS,
                format!(
                    "Relationship endpoint '{}' uses ::: without declaring the node",
                    end.id
                ),
                end.range,
            );
        }
        if let Some(origin) = symbols.get(&end.id) {
            return origin.kind;
        }
        states.insert(
            &end.id,
            ElementState {
                kind: ElementKind::Usecase,
                id: end.id.clone(),
                label: end.label.clone(),
                range: end.range,
                classes: Vec::new(),
                styles: Vec::new(),
                parent: None,
                shape: Some("ellipse"),
                stereotype: None,
                stereotype_range: None,
                business: None,
                actor_type: None,
                icon: None,
            },
        );
        symbols.insert(
            end.id.clone(),
            Symbol {
                kind: "usecase",
                generated: end.generated,
            },
        );
        match first.get_mut(&end.id) {
            Some(was) if end.range.0 < *was => *was = end.range.0,
            Some(_) => {}
            None => {
                first.insert(end.id.clone(), end.range.0);
            }
        }
        "usecase"
    }

    fn check_relationship(
        &mut self,
        draft: &RelationDraft,
        source_kind: &str,
        target_kind: &str,
        _symbols: &HashMap<String, Symbol>,
    ) {
        let allowed = |k: &str| k == "actor" || k == "usecase" || k == "json";
        if !allowed(source_kind) {
            self.conflict(Conflict {
                code: USECASE_INVALID_RELATION,
                message: format!(
                    "Relationship source '{}' cannot be {source_kind}",
                    draft.source.id
                ),
                at: draft.source.range,
                label: None,
            });
            return;
        }
        if !allowed(target_kind) {
            self.conflict(Conflict {
                code: USECASE_INVALID_RELATION,
                message: format!(
                    "Relationship target '{}' cannot be {target_kind}",
                    draft.target.id
                ),
                at: draft.target.range,
                label: None,
            });
            return;
        }
        let message = if (draft.kind == "include" || draft.kind == "extend")
            && (source_kind != "usecase" || target_kind != "usecase")
        {
            Some(format!(
                "{} relationship requires use-case endpoints",
                draft.kind
            ))
        } else if draft.kind == "generalization"
            && ((source_kind != "actor" && source_kind != "usecase") || source_kind != target_kind)
        {
            Some("Generalization requires actor-to-actor or use-case-to-use-case endpoints".into())
        } else if draft.kind == "association"
            && (source_kind == "json" || target_kind == "json")
            && !matches!(draft.arrow_type, "point" | "reversedPoint" | "line")
        {
            Some(format!(
                "JSON relationship '{}' to '{}' permits only point, reversed-point, or markerless solid association",
                draft.source.id, draft.target.id
            ))
        } else {
            None
        };
        if let Some(m) = message {
            self.error(USECASE_INVALID_RELATION, m, draft.range);
        }
    }

    fn apply_metadata(
        &mut self,
        symbols: &HashMap<String, Symbol>,
        elements: &mut Ordered<ElementState>,
        boundaries: &mut Ordered<BoundaryState>,
        relationships: &mut [Relationship],
        edges: &HashMap<String, usize>,
    ) {
        let assignments = std::mem::take(&mut self.assignments);
        for a in &assignments {
            let Some(origin) = symbols.get(&a.target) else {
                let inferred = infer_kind(&a.metadata);
                self.error(
                    USECASE_UNRESOLVED,
                    format!(
                        "Metadata target '{}' is unresolved{}",
                        a.target,
                        inferred.map_or(String::new(), |k| format!(" (metadata implies {k})"))
                    ),
                    a.target_range,
                );
                continue;
            };
            let element = elements.get(&a.target);
            if (origin.kind == "actor" || origin.kind == "usecase")
                && let Some(i) = element
            {
                let mut e = elements.items[i].clone();
                self.element_metadata(&mut e, &a.metadata);
                elements.items[i] = e;
            } else if origin.kind == "boundary" {
                let b = boundaries.get(&a.target);
                for p in &a.metadata.properties {
                    if p.key != "type" || !is_in(&p.value, &BOUNDARY_TYPES) {
                        self.invalid_metadata(&a.target, origin.kind, p);
                    } else if let Some(i) = b {
                        boundaries.items[i].kind = p.value.str().map(str::to_owned);
                    }
                }
            } else if origin.kind == "edge" {
                match edges.get(&a.target) {
                    None => self.error(
                        USECASE_UNRESOLVED,
                        format!("Metadata target '{}' is not an explicit edge", a.target),
                        a.target_range,
                    ),
                    Some(&i) => {
                        for p in &a.metadata.properties {
                            let edge = &mut relationships[i];
                            if p.key == "animate"
                                && let Some(v) = p.value.bool()
                            {
                                edge.animate = v;
                            } else if p.key == "animation" && is_in(&p.value, &ANIMATIONS) {
                                edge.animation = p.value.str().map(str::to_owned);
                                edge.animate = true;
                            } else {
                                self.invalid_metadata(&a.target, "edge", p);
                            }
                        }
                    }
                }
            } else {
                for p in &a.metadata.properties {
                    self.invalid_metadata(&a.target, origin.kind, p);
                }
            }
        }
        self.assignments = assignments;
        for &i in edges.values() {
            if relationships[i].animation.is_some() {
                relationships[i].animate = true;
            }
        }
    }

    /// A standalone `Id@{ … }` on an actor or use case: it replaces what declarations set.
    fn element_metadata(&mut self, element: &mut ElementState, metadata: &Metadata) {
        for p in &metadata.properties {
            if element.kind == ElementKind::Actor {
                self.actor_property(element, p, true);
            } else if p.key == "business"
                && let Some(v) = p.value.bool()
            {
                element.business = Some(v);
            } else {
                let id = element.id.clone();
                self.invalid_metadata(&id, element.kind.name(), p);
            }
        }
    }

    fn declaration_metadata(&mut self, state: &mut ElementState, metadata: Option<&Metadata>) {
        let Some(metadata) = metadata else {
            return;
        };
        for p in &metadata.properties {
            if state.kind == ElementKind::Actor {
                self.actor_property(state, p, false);
            } else if p.key == "business"
                && let Some(v) = p.value.bool()
            {
                if state.business.is_some_and(|b| b != v) {
                    self.conflict(Conflict {
                        code: USECASE_CONFLICT,
                        message: format!(
                            "Use case '{}' has conflicting business metadata",
                            state.id
                        ),
                        at: p.range,
                        label: None,
                    });
                    continue;
                }
                state.business = Some(v);
            } else {
                let id = state.id.clone();
                self.invalid_metadata(&id, state.kind.name(), p);
            }
        }
    }

    /// `type`, `icon` or `business` of an actor; a standalone `X@{…}` replaces, a declaration
    /// may not.
    fn actor_property(&mut self, state: &mut ElementState, p: &Property, replace: bool) {
        let clash = |b: &mut Self, what: &str| {
            b.conflict(Conflict {
                code: USECASE_CONFLICT,
                message: format!("Actor '{}' has conflicting {what} metadata", state.id),
                at: p.range,
                label: None,
            });
        };
        if p.key == "type" && is_in(&p.value, &GEOMETRIES) {
            let v = p.value.str().map(str::to_owned);
            if !replace && state.actor_type.is_some() && state.actor_type != v {
                clash(self, "type");
            } else {
                state.actor_type = v;
            }
        } else if p.key == "icon"
            && let Some(v) = p.value.str()
        {
            if !replace && state.icon.as_deref().is_some_and(|i| i != v) {
                clash(self, "icon");
            } else {
                state.icon = Some(v.to_owned());
            }
        } else if p.key == "business"
            && let Some(v) = p.value.bool()
        {
            if !replace && state.business.is_some_and(|b| b != v) {
                clash(self, "business");
            } else {
                state.business = Some(v);
            }
        } else {
            let id = state.id.clone();
            self.invalid_metadata(&id, state.kind.name(), p);
        }
    }

    fn check_elements(&mut self, states: &Ordered<ElementState>) {
        for s in &states.items {
            let icon = s.icon.as_deref().is_some_and(|i| !i.is_empty());
            let kind = if icon {
                "icon"
            } else {
                s.actor_type.as_deref().unwrap_or("normal")
            };
            let message = if s.kind == ElementKind::Actor {
                if icon
                    && s.actor_type
                        .as_deref()
                        .is_some_and(|t| !t.is_empty() && t != "normal")
                {
                    Some(format!(
                        "Actor '{}' cannot combine icon with type '{}'",
                        s.id,
                        s.actor_type.as_deref().unwrap_or("")
                    ))
                } else if s.business == Some(true) && (kind == "icon" || kind == "awesome") {
                    Some(format!(
                        "Business actor '{}' must use normal or hollow geometry",
                        s.id
                    ))
                } else {
                    None
                }
            } else if s.shape.unwrap_or("ellipse") == "rect" && s.business == Some(true) {
                Some(format!(
                    "Rectangular use case '{}' cannot be a business use case",
                    s.id
                ))
            } else {
                None
            };
            if let Some(m) = message {
                self.error(USECASE_INVALID_ELEMENT, m, s.range);
            }
        }
    }

    /// Each boundary's members, in declaration order.
    fn members(&self, boundaries: &mut Ordered<BoundaryState>) {
        let mut drafts: Vec<&ElementDraft> = self.elements.iter().collect();
        drafts.sort_by_key(|d| d.range.0);
        for d in drafts {
            let Some((parent, _)) = &d.parent else {
                continue;
            };
            if let Some(i) = boundaries.get(parent) {
                push_unique(
                    &mut boundaries.items[i].members,
                    std::slice::from_ref(&d.id),
                );
            }
        }
    }

    fn notes(&mut self, symbols: &HashMap<String, Symbol>) -> Vec<Note> {
        let mut out = Vec::new();
        let drafts = std::mem::take(&mut self.note_drafts);
        for d in &drafts {
            let Some(origin) = symbols.get(&d.target) else {
                self.error(
                    USECASE_UNRESOLVED,
                    format!("Note target '{}' is unresolved", d.target),
                    d.target_range,
                );
                continue;
            };
            if origin.kind != "actor" && origin.kind != "usecase" {
                self.conflict(Conflict {
                    code: USECASE_INVALID_NOTE,
                    message: format!(
                        "Note target '{}' must be an actor or use case, not {}",
                        d.target, origin.kind
                    ),
                    at: d.target_range,
                    label: None,
                });
                continue;
            }
            self.noted.push(d.target_range);
            out.push(Note {
                ast_id: d.ast_id.clone(),
                id: format!("note-{}", out.len()),
                target: d.target.clone(),
                label: shown(&d.label.raw),
                label_type: d.label.kind,
            });
        }
        out
    }
}

/// v12's `inferMetadataKind`: the one kind the keys allow, for the unresolved-target message.
fn infer_kind(metadata: &Metadata) -> Option<&'static str> {
    let mut possible: Vec<&'static str> = vec!["actor", "usecase", "boundary", "edge"];
    for p in &metadata.properties {
        match p.key.as_str() {
            "icon" => possible = vec!["actor"],
            "animate" | "animation" => possible = vec!["edge"],
            "type" => {
                possible.clear();
                if is_in(&p.value, &BOUNDARY_TYPES) {
                    possible.push("boundary");
                } else if is_in(&p.value, &GEOMETRIES) {
                    possible.push("actor");
                }
            }
            "business" => possible.retain(|k| *k != "boundary" && *k != "edge"),
            _ => return None,
        }
    }
    (possible.len() == 1).then(|| possible[0])
}
