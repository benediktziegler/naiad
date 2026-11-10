// Ported from mermaid 12.3.0, `src/diagrams/usecase/parser/usecase.visitor.ts`,
// `parser/usecaseModelBuilder.ts` and `usecaseDb.ts` (`getData`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The use case model. The visitor turns statements into drafts; the builder resolves them
//! (declarations in source order, use cases created for unknown relationship endpoints,
//! metadata, boundaries' members, notes, classes and styles), failing on the many conflicts
//! v12 rejects; [`UsecaseData`] is what v12's `getData` hands the renderer.

use std::collections::{HashMap, HashSet};

use naiad_core::preprocess::js_trim;
use serde::Serialize;

use crate::config::UsecaseConfig;
use crate::json::{self, Json, JsonRow};
use crate::lexer::{Kind, Token};
use crate::parser::{
    ArrowAst, BoundaryElementAst, ItemAst, LabelAst, MetadataAst, NameAst, StmtAst, TailAst,
};

/// Whether a label is plain text or markdown (a string in backticks).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LabelType {
    /// Plain text.
    Text,
    /// Markdown.
    Markdown,
}

/// A label and where it was written (a span of the cleaned text).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Label {
    text: String,
    kind: LabelType,
}

/// An error v12 throws while building the model: the message and the span (of the cleaned
/// text) it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelError {
    /// What is wrong.
    pub message: String,
    /// Where (cleaned offsets).
    pub span: (usize, usize),
}

type R<T> = Result<T, ModelError>;

fn err<T>(message: String, span: (usize, usize)) -> R<T> {
    Err(ModelError { message, span })
}

/// A JS `Map`: insertion order, and `set` on a present key keeps its place.
#[derive(Debug, Clone)]
struct Ordered<T> {
    keys: Vec<String>,
    map: HashMap<String, T>,
}

impl<T> Default for Ordered<T> {
    fn default() -> Self {
        Self {
            keys: Vec::new(),
            map: HashMap::new(),
        }
    }
}

impl<T> Ordered<T> {
    fn set(&mut self, k: &str, v: T) {
        if self.map.insert(k.to_owned(), v).is_none() {
            self.keys.push(k.to_owned());
        }
    }
    fn get(&self, k: &str) -> Option<&T> {
        self.map.get(k)
    }
    fn get_mut(&mut self, k: &str) -> Option<&mut T> {
        self.map.get_mut(k)
    }
    fn has(&self, k: &str) -> bool {
        self.map.contains_key(k)
    }
    fn delete(&mut self, k: &str) {
        if self.map.remove(k).is_some() {
            self.keys.retain(|x| x != k);
        }
    }
    fn values(&self) -> impl Iterator<Item = &T> {
        self.keys.iter().map(|k| &self.map[k])
    }
    fn len(&self) -> usize {
        self.keys.len()
    }
}

/// `pushUnique`.
fn push_unique(target: &mut Vec<String>, values: &[String]) {
    let mut seen: HashSet<String> = target.iter().cloned().collect();
    for v in values {
        if seen.insert(v.clone()) {
            target.push(v.clone());
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ElementKind {
    Actor,
    Usecase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SymbolKind {
    Actor,
    Usecase,
    Boundary,
    Json,
    Edge,
}

impl SymbolKind {
    fn name(self) -> &'static str {
        match self {
            Self::Actor => "actor",
            Self::Usecase => "usecase",
            Self::Boundary => "boundary",
            Self::Json => "json",
            Self::Edge => "edge",
        }
    }
}

impl From<ElementKind> for SymbolKind {
    fn from(k: ElementKind) -> Self {
        match k {
            ElementKind::Actor => Self::Actor,
            ElementKind::Usecase => Self::Usecase,
        }
    }
}

/// A metadata value.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    Bool(bool),
    Str(String),
}

impl Value {
    fn str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            Self::Bool(_) => None,
        }
    }
    fn bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            Self::Str(_) => None,
        }
    }
}

#[derive(Debug, Clone)]
struct Prop {
    key: String,
    value: Value,
    span: (usize, usize),
}

/// A name as the visitor reads it.
#[derive(Debug, Clone)]
struct Named {
    id: String,
    label: Label,
    span: (usize, usize),
    generated: bool,
    shape: Option<&'static str>,
    metadata: Option<Vec<Prop>>,
    stereotype: Option<String>,
    classes: Vec<String>,
    explicit: bool,
}

#[derive(Debug, Clone)]
struct ElementDraft {
    id: String,
    kind: ElementKind,
    label: Label,
    span: (usize, usize),
    generated: bool,
    parent: Option<(String, (usize, usize))>,
    shape: Option<&'static str>,
    metadata: Option<Vec<Prop>>,
    stereotype: Option<String>,
    classes: Vec<String>,
}

#[derive(Debug, Clone)]
struct BoundaryDraft {
    id: String,
    label: Label,
    span: (usize, usize),
    generated: bool,
    classes: Vec<String>,
}

#[derive(Debug, Clone)]
struct JsonDraft {
    id: String,
    value: Json,
    span: (usize, usize),
    classes: Vec<String>,
}

#[derive(Debug, Clone)]
struct Endpoint {
    id: String,
    label: Label,
    span: (usize, usize),
    generated: bool,
    declaration: bool,
    classes_on_reference: bool,
}

/// A `class` statement: the ids it names, with their spans, and the classes.
type ClassAssignment = (Vec<(String, (usize, usize))>, Vec<String>);

/// The relationship types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RelType {
    Association,
    Include,
    Extend,
    Generalization,
}

impl RelType {
    fn name(self) -> &'static str {
        match self {
            Self::Association => "association",
            Self::Include => "include",
            Self::Extend => "extend",
            Self::Generalization => "generalization",
        }
    }
}

/// `ARROW_TYPE`.
const SOLID_ARROW: u8 = 0;
const BACK_ARROW: u8 = 1;
const LINE_SOLID: u8 = 2;
const CIRCLE_ARROW: u8 = 3;
const CROSS_ARROW: u8 = 4;
const CIRCLE_ARROW_REVERSED: u8 = 5;
const CROSS_ARROW_REVERSED: u8 = 6;

#[derive(Debug, Clone)]
struct Arrow {
    kind: RelType,
    arrow: u8,
    label: Option<Label>,
    minlen: usize,
}

#[derive(Debug, Clone)]
struct RelDraft {
    source: Endpoint,
    target: Endpoint,
    span: (usize, usize),
    explicit: Option<(String, (usize, usize))>,
    arrow: Arrow,
}

#[derive(Debug, Clone)]
struct NoteDraft {
    target: String,
    target_span: (usize, usize),
    label: Label,
}

#[derive(Debug, Clone)]
struct ElementState {
    kind: ElementKind,
    id: String,
    label: Label,
    span: (usize, usize),
    classes: Vec<String>,
    parent: Option<(String, (usize, usize))>,
    shape: Option<&'static str>,
    stereotype: Option<String>,
    stereotype_span: Option<(usize, usize)>,
    business: Option<bool>,
    actor_type: Option<String>,
    icon: Option<String>,
}

#[derive(Debug, Clone)]
struct BoundaryState {
    label: Label,
    classes: Vec<String>,
    members: Vec<String>,
    kind: Option<String>,
}

#[derive(Debug, Clone)]
struct Symbol {
    kind: SymbolKind,
    generated: bool,
}

/// An actor of the model.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Actor {
    id: String,
    label: Label,
    kind: String,
    icon: Option<String>,
    business: bool,
    stereotype: Option<String>,
    parent: Option<String>,
    classes: Vec<String>,
    styles: Vec<String>,
}

/// A use case of the model.
#[derive(Debug, Clone, PartialEq, Eq)]
struct UseCase {
    id: String,
    label: Label,
    shape: &'static str,
    business: bool,
    stereotype: Option<String>,
    parent: Option<String>,
    classes: Vec<String>,
    styles: Vec<String>,
}

#[derive(Debug, Clone)]
struct Boundary {
    id: String,
    label: Label,
    kind: String,
    classes: Vec<String>,
    styles: Vec<String>,
}

#[derive(Debug, Clone)]
struct JsonNode {
    id: String,
    value: Json,
    classes: Vec<String>,
    styles: Vec<String>,
}

#[derive(Debug, Clone)]
struct Relationship {
    id: String,
    explicit: bool,
    source: String,
    target: String,
    kind: RelType,
    arrow: u8,
    label: Option<Label>,
    minlen: usize,
    classes: Vec<String>,
    styles: Vec<String>,
    animate: bool,
    animation: Option<String>,
}

#[derive(Debug, Clone)]
struct Note {
    id: String,
    target: String,
    label: Label,
}

/// The parsed diagram: what v12's DB holds after `commit`.
#[derive(Debug, Clone, Default)]
pub struct UsecaseModel {
    actors: Ordered<Actor>,
    use_cases: Ordered<UseCase>,
    boundaries: Ordered<Boundary>,
    relationships: Vec<Relationship>,
    notes: Vec<Note>,
    json: Ordered<JsonNode>,
    class_defs: Ordered<Vec<String>>,
    /// `LR`, `RL`, `TB` or `BT`.
    pub direction: String,
    /// The accessible title, as written.
    pub acc_title: String,
    /// The accessible description, as written.
    pub acc_descr: String,
}

impl UsecaseModel {
    /// How many nodes the diagram draws.
    pub fn node_count(&self) -> usize {
        self.actors.len()
            + self.use_cases.len()
            + self.boundaries.len()
            + self.notes.len()
            + self.json.len()
    }
}

// --- The visitor ---------------------------------------------------------------------------

/// The text a node's statements are written in, and the drafts read from them.
struct Visitor<'a> {
    text: &'a str,
    parent: Option<(String, (usize, usize))>,
    elements: Vec<ElementDraft>,
    boundaries: Vec<BoundaryDraft>,
    json: Vec<JsonDraft>,
    relationships: Vec<RelDraft>,
    notes: Vec<NoteDraft>,
    metadata: Vec<(String, (usize, usize), Vec<Prop>)>,
    class_assignments: Vec<ClassAssignment>,
    style_assignments: Vec<(String, (usize, usize), Vec<String>)>,
    class_defs: Vec<(Vec<String>, Vec<String>)>,
    directions: Vec<String>,
    acc_title: String,
    acc_descr: String,
}

/// `generateId`: every UTF-16 unit that is not `[A-Za-z0-9_]` becomes `_`.
fn generate_id(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    for c in label.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else {
            for _ in 0..c.len_utf16() {
                out.push('_');
            }
        }
    }
    out
}

/// `solidMinlen`: the dashes of an arrow, less one, at least 1.
fn solid_minlen(image: &str) -> usize {
    image
        .bytes()
        .filter(|&b| b == b'-')
        .count()
        .saturating_sub(1)
        .max(1)
}

impl Visitor<'_> {
    fn image(&self, t: Token) -> &str {
        &self.text[t.start..t.end]
    }

    /// `tokenLabel`: a string without its quotes (and backticks), or the token itself.
    fn token_label(&self, t: Token) -> (Label, (usize, usize)) {
        let (kind, trim) = match t.kind {
            Kind::MarkdownString => (LabelType::Markdown, 2),
            Kind::PlainString => (LabelType::Text, 1),
            _ => (LabelType::Text, 0),
        };
        let span = (t.start + trim, (t.end - trim).max(t.start + trim));
        (
            Label {
                text: self.text[span.0..span.1].to_owned(),
                kind,
            },
            span,
        )
    }

    fn node_label(&self, l: LabelAst) -> Label {
        match l {
            LabelAst::Str(t) => self.token_label(t).0,
            LabelAst::Text(s, e) => Label {
                text: self.text[s..e].to_owned(),
                kind: LabelType::Text,
            },
        }
    }

    fn decode_plain(&self, t: Token) -> String {
        let image = self.image(t);
        if t.kind == Kind::PlainString {
            image[1..image.len() - 1].to_owned()
        } else {
            image.to_owned()
        }
    }

    fn metadata(&self, m: &MetadataAst) -> Vec<Prop> {
        m.props
            .iter()
            .map(|p| Prop {
                key: self.decode_plain(p.key),
                value: match p.value.kind {
                    Kind::True => Value::Bool(true),
                    Kind::False => Value::Bool(false),
                    _ => Value::Str(self.decode_plain(p.value)),
                },
                span: self.token_label(p.key).1,
            })
            .collect()
    }

    /// `actorName` and `entityName` (`entity` reads the shape).
    fn name(&self, name: &NameAst, entity: bool) -> Named {
        let t = name.token;
        if t.kind == Kind::Identifier {
            let label = match name.label {
                Some(l) => self.node_label(l),
                None => self.token_label(t).0,
            };
            let shape = match (entity, name.label.is_some(), name.bracket) {
                (true, true, true) => Some("rect"),
                (true, true, false) => Some("ellipse"),
                _ => None,
            };
            Named {
                id: self.image(t).to_owned(),
                label,
                span: (t.start, t.end),
                generated: false,
                shape,
                metadata: None,
                stereotype: None,
                classes: Vec::new(),
                explicit: shape.is_some(),
            }
        } else {
            let (label, span) = self.token_label(t);
            Named {
                id: generate_id(&label.text),
                label,
                span,
                generated: true,
                shape: None,
                metadata: None,
                stereotype: None,
                classes: Vec::new(),
                explicit: false,
            }
        }
    }

    fn item(&self, item: &ItemAst, entity: bool) -> Named {
        let mut n = self.name(&item.name, entity);
        n.metadata = item.metadata.as_ref().map(|m| self.metadata(m));
        n.stereotype = item.stereotype.map(|t| js_trim(self.image(t)).to_owned());
        n.classes = item
            .classes
            .iter()
            .map(|&t| self.image(t).to_owned())
            .collect();
        n.explicit |= n.metadata.is_some() || n.stereotype.is_some();
        n
    }

    fn draft(&self, n: &Named, kind: ElementKind) -> ElementDraft {
        ElementDraft {
            id: n.id.clone(),
            kind,
            label: n.label.clone(),
            span: n.span,
            generated: n.generated,
            parent: self.parent.clone(),
            shape: if kind == ElementKind::Usecase {
                n.shape
            } else {
                None
            },
            metadata: n.metadata.clone(),
            stereotype: n.stereotype.clone(),
            classes: n.classes.clone(),
        }
    }

    fn endpoint(n: &Named, declaration: bool) -> Endpoint {
        Endpoint {
            id: n.id.clone(),
            label: n.label.clone(),
            span: n.span,
            generated: n.generated,
            declaration,
            classes_on_reference: !n.classes.is_empty(),
        }
    }

    fn arrow(&self, a: &ArrowAst) -> Arrow {
        let assoc = |arrow, minlen, label| Arrow {
            kind: RelType::Association,
            arrow,
            label,
            minlen,
        };
        match a {
            ArrowAst::Semantic(t) => {
                let (kind, text) = if t.kind == Kind::Include {
                    (RelType::Include, "include")
                } else {
                    (RelType::Extend, "extend")
                };
                Arrow {
                    kind,
                    arrow: SOLID_ARROW,
                    label: Some(Label {
                        text: text.to_owned(),
                        kind: LabelType::Text,
                    }),
                    minlen: 1,
                }
            }
            ArrowAst::Generalization => Arrow {
                kind: RelType::Generalization,
                arrow: SOLID_ARROW,
                label: None,
                minlen: 1,
            },
            ArrowAst::Forward(t) => assoc(SOLID_ARROW, solid_minlen(self.image(*t)), None),
            ArrowAst::Backward(t, label) => match label {
                Some((l, end)) => assoc(
                    BACK_ARROW,
                    solid_minlen(self.image(*end)),
                    Some(self.node_label(*l)),
                ),
                None => assoc(BACK_ARROW, solid_minlen(self.image(*t)), None),
            },
            ArrowAst::Markerless(t, label) => match label {
                None => assoc(LINE_SOLID, solid_minlen(self.image(*t)), None),
                Some((l, end)) => {
                    let arrow = match end.kind {
                        Kind::ForwardSolid => SOLID_ARROW,
                        Kind::ForwardCircle => CIRCLE_ARROW,
                        Kind::ForwardCross => CROSS_ARROW,
                        _ => LINE_SOLID,
                    };
                    let minlen = if arrow == SOLID_ARROW || arrow == LINE_SOLID {
                        solid_minlen(self.image(*end))
                    } else {
                        1
                    };
                    assoc(arrow, minlen, Some(self.node_label(*l)))
                }
            },
            ArrowAst::ForwardCircle => assoc(CIRCLE_ARROW, 1, None),
            ArrowAst::BackwardCircle(l) => {
                assoc(CIRCLE_ARROW_REVERSED, 1, l.map(|l| self.node_label(l)))
            }
            ArrowAst::ForwardCross => assoc(CROSS_ARROW, 1, None),
            ArrowAst::BackwardCross(l) => {
                assoc(CROSS_ARROW_REVERSED, 1, l.map(|l| self.node_label(l)))
            }
        }
    }

    /// A relation from `source` (an endpoint already) through `tail`.
    fn relation(&mut self, source: Endpoint, tail: &TailAst, span: (usize, usize)) {
        let target = self.item(&tail.target, true);
        if target.explicit {
            let d = self.draft(&target, ElementKind::Usecase);
            self.elements.push(d);
        }
        self.relationships.push(RelDraft {
            source,
            target: Self::endpoint(&target, target.explicit),
            span,
            explicit: tail
                .explicit
                .map(|t| (self.image(t).to_owned(), (t.start, t.end))),
            arrow: self.arrow(&tail.arrow),
        });
    }

    fn statement(&mut self, s: &StmtAst) -> Result<(), ModelError> {
        match s {
            StmtAst::AccTitle(t) => {
                let image = self.image(*t);
                self.acc_title = js_trim(&image[image.find(':').map_or(0, |i| i + 1)..]).to_owned();
            }
            StmtAst::AccDescr(t) => {
                let image = self.image(*t);
                self.acc_descr = if t.kind == Kind::AccDescrLine {
                    js_trim(&image[image.find(':').map_or(0, |i| i + 1)..]).to_owned()
                } else {
                    let open = image.find('{').map_or(0, |i| i + 1);
                    let close = image.rfind('}').unwrap_or(image.len()).max(open);
                    js_trim(&image[open..close]).to_owned()
                };
            }
            StmtAst::Direction(t) => {
                let d = self.image(*t);
                self.directions.push(if d == "TD" {
                    "TB".to_owned()
                } else {
                    d.to_owned()
                });
            }
            StmtAst::Actor(items, tail) => {
                let items: Vec<Named> = items.iter().map(|i| self.item(i, false)).collect();
                for item in &items {
                    let d = self.draft(item, ElementKind::Actor);
                    self.elements.push(d);
                }
                if let Some(tail) = tail {
                    let source = Self::endpoint(&items[0], true);
                    let span = self.tail_span(tail);
                    self.relation(source, tail, span);
                }
            }
            StmtAst::Entity(item, tail) => {
                let mut source = self.item(item, true);
                match tail {
                    None => {
                        source.explicit = true;
                        source.shape.get_or_insert("ellipse");
                        let d = self.draft(&source, ElementKind::Usecase);
                        self.elements.push(d);
                    }
                    Some(tail) => {
                        if source.explicit {
                            let d = self.draft(&source, ElementKind::Usecase);
                            self.elements.push(d);
                        }
                        let span = self.tail_span(tail);
                        self.relation(Self::endpoint(&source, source.explicit), tail, span);
                    }
                }
            }
            StmtAst::Boundary {
                name,
                metadata,
                classes,
                content,
            } => {
                let n = self.name(name, false);
                self.boundaries.push(BoundaryDraft {
                    id: n.id.clone(),
                    label: n.label.clone(),
                    span: n.span,
                    generated: n.generated,
                    classes: classes.iter().map(|&t| self.image(t).to_owned()).collect(),
                });
                let previous = self.parent.replace((n.id.clone(), n.span));
                for e in content {
                    match e {
                        BoundaryElementAst::Actors(items) => {
                            for i in items {
                                let item = self.item(i, false);
                                let d = self.draft(&item, ElementKind::Actor);
                                self.elements.push(d);
                            }
                        }
                        BoundaryElementAst::Entity(i) => {
                            let mut item = self.item(i, true);
                            item.shape.get_or_insert("ellipse");
                            let d = self.draft(&item, ElementKind::Usecase);
                            self.elements.push(d);
                        }
                    }
                }
                self.parent = previous;
                if let Some(m) = metadata {
                    let props = self.metadata(m);
                    self.metadata.push((n.id, n.span, props));
                }
            }
            StmtAst::Note(target, label) => {
                let label = self.node_label(*label);
                self.notes.push(NoteDraft {
                    target: self.image(*target).to_owned(),
                    target_span: (target.start, target.end),
                    label,
                });
            }
            StmtAst::Json(start, literal, classes) => {
                // `/^json[\t ]+(\w+)/`.
                let image = self.image(*start);
                let rest = image[4..].trim_start_matches([' ', '\t']);
                let at = start.start + image.len() - rest.len();
                let id: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                let span = (at, at + id.len());
                let value = match json::parse_object(self.image(*literal)) {
                    Ok(v) => v,
                    Err(json::JsonError::TooDeep) => {
                        return err(
                            format!("JSON nests more than {} levels deep", json::DEPTH_LIMIT),
                            (literal.start, literal.end),
                        );
                    }
                    Err(json::JsonError::NotObject) => {
                        return err(
                            "JSON value must have an object root".to_owned(),
                            (literal.start, literal.end),
                        );
                    }
                    Err(json::JsonError::Invalid(at)) => {
                        let at = literal.start + at.min(literal.end - literal.start);
                        return err("Invalid JSON".to_owned(), (at, at));
                    }
                };
                self.json.push(JsonDraft {
                    id,
                    value,
                    span,
                    classes: classes.iter().map(|&t| self.image(t).to_owned()).collect(),
                });
            }
            StmtAst::ClassDef(ids, styles) => {
                let ids = ids.iter().map(|&t| self.image(t).to_owned()).collect();
                let styles = self.styles(styles);
                self.class_defs.push((ids, styles));
            }
            StmtAst::Class(ids) => {
                let mut split = 1;
                while split < ids.len()
                    && self.text[ids[split - 1].end..ids[split].start].contains(',')
                {
                    split += 1;
                }
                let targets = ids[..split]
                    .iter()
                    .map(|&t| (self.image(t).to_owned(), (t.start, t.end)))
                    .collect();
                let classes = ids[split..]
                    .iter()
                    .map(|&t| self.image(t).to_owned())
                    .collect();
                self.class_assignments.push((targets, classes));
            }
            StmtAst::Style(target, styles) => {
                let styles = self.styles(styles);
                self.style_assignments.push((
                    self.image(*target).to_owned(),
                    (target.start, target.end),
                    styles,
                ));
            }
            StmtAst::MetadataAssignment(target, m) => {
                let (label, span) = self.token_label(*target);
                let id = if target.kind == Kind::Identifier {
                    self.image(*target).to_owned()
                } else {
                    generate_id(&label.text)
                };
                let props = self.metadata(m);
                self.metadata.push((id, span, props));
            }
        }
        Ok(())
    }

    fn tail_span(&self, tail: &TailAst) -> (usize, usize) {
        let start = tail
            .explicit
            .map_or(tail.target.name.token.start, |t| t.start);
        (start, tail.target.name.token.end)
    }

    fn styles(&self, spans: &[(usize, usize)]) -> Vec<String> {
        spans
            .iter()
            .map(|&(s, e)| self.text[s..e].replace("\\,", ","))
            .collect()
    }
}

// --- The builder ---------------------------------------------------------------------------

fn conflict<T>(message: String, span: (usize, usize)) -> R<T> {
    err(message, span)
}

fn invalid_metadata<T>(id: &str, kind: &str, p: &Prop) -> R<T> {
    err(
        format!("Metadata property '{}' is invalid for {kind} '{id}'", p.key),
        p.span,
    )
}

struct Builder {
    v: VisitorOut,
    model: UsecaseModel,
    symbols: HashMap<String, Symbol>,
    first: HashMap<String, usize>,
}

/// The drafts the visitor read.
struct VisitorOut {
    elements: Vec<ElementDraft>,
    boundaries: Vec<BoundaryDraft>,
    json: Vec<JsonDraft>,
    relationships: Vec<RelDraft>,
    notes: Vec<NoteDraft>,
    metadata: Vec<(String, (usize, usize), Vec<Prop>)>,
    class_assignments: Vec<ClassAssignment>,
    style_assignments: Vec<(String, (usize, usize), Vec<String>)>,
    class_defs: Vec<(Vec<String>, Vec<String>)>,
    directions: Vec<String>,
}

fn record_first(map: &mut HashMap<String, usize>, id: &str, at: usize) {
    let e = map.entry(id.to_owned()).or_insert(at);
    if at < *e {
        *e = at;
    }
}

/// `applyActorProperty`.
fn apply_actor_property(s: &mut ElementState, p: &Prop, replace: bool) -> R<()> {
    match (p.key.as_str(), &p.value) {
        ("type", Value::Str(v)) if matches!(v.as_str(), "normal" | "hollow" | "awesome") => {
            if !replace && s.actor_type.as_ref().is_some_and(|t| t != v) {
                return conflict(
                    format!("Actor '{}' has conflicting type metadata", s.id),
                    p.span,
                );
            }
            s.actor_type = Some(v.clone());
        }
        ("icon", Value::Str(v)) => {
            if !replace && s.icon.as_ref().is_some_and(|t| t != v) {
                return conflict(
                    format!("Actor '{}' has conflicting icon metadata", s.id),
                    p.span,
                );
            }
            s.icon = Some(v.clone());
        }
        ("business", Value::Bool(b)) => {
            if !replace && s.business.is_some_and(|t| t != *b) {
                return conflict(
                    format!("Actor '{}' has conflicting business metadata", s.id),
                    p.span,
                );
            }
            s.business = Some(*b);
        }
        _ => return invalid_metadata(&s.id, "actor", p),
    }
    Ok(())
}

/// `applyDeclarationMetadata`.
fn apply_declaration_metadata(s: &mut ElementState, metadata: Option<&Vec<Prop>>) -> R<()> {
    for p in metadata.into_iter().flatten() {
        if s.kind == ElementKind::Actor {
            apply_actor_property(s, p, false)?;
        } else if let ("business", Some(b)) = (p.key.as_str(), p.value.bool()) {
            if s.business.is_some_and(|t| t != b) {
                return conflict(
                    format!("Use case '{}' has conflicting business metadata", s.id),
                    p.span,
                );
            }
            s.business = Some(b);
        } else {
            return invalid_metadata(&s.id, "usecase", p);
        }
    }
    Ok(())
}

fn actor_type(s: &ElementState) -> String {
    if s.icon.as_deref().is_some_and(|i| !i.is_empty()) {
        "icon".to_owned()
    } else {
        s.actor_type.clone().unwrap_or_else(|| "normal".to_owned())
    }
}

impl Builder {
    fn sorted_by_first<'s, T>(&self, items: impl Iterator<Item = (&'s str, T)>) -> Vec<T> {
        let mut v: Vec<(usize, T)> = items
            .map(|(id, t)| (self.first.get(id).copied().unwrap_or(0), t))
            .collect();
        v.sort_by_key(|p| p.0);
        v.into_iter().map(|p| p.1).collect()
    }

    fn generated_conflict<T>(&self, id: &str, span: (usize, usize)) -> R<T> {
        conflict(
            format!("Generated ID '{id}' collides with another declaration"),
            span,
        )
    }

    fn collect_element(&mut self, d: &ElementDraft, states: &mut Ordered<ElementState>) -> R<()> {
        if let Some(origin) = self.symbols.get(&d.id) {
            let kind = SymbolKind::from(d.kind);
            if origin.kind != kind {
                return conflict(
                    format!(
                        "ID '{}' is declared as both {} and {}",
                        d.id,
                        origin.kind.name(),
                        kind.name()
                    ),
                    d.span,
                );
            }
            if origin.generated || d.generated {
                return self.generated_conflict(&d.id, d.span);
            }
        }
        let Some(existing) = states.get_mut(&d.id) else {
            let mut s = ElementState {
                kind: d.kind,
                id: d.id.clone(),
                label: d.label.clone(),
                span: d.span,
                classes: d.classes.clone(),
                parent: d.parent.clone(),
                shape: d.shape,
                stereotype: d.stereotype.clone(),
                stereotype_span: d.stereotype.as_ref().map(|_| d.span),
                business: None,
                actor_type: None,
                icon: None,
            };
            apply_declaration_metadata(&mut s, d.metadata.as_ref())?;
            states.set(&d.id, s);
            self.symbols.insert(
                d.id.clone(),
                Symbol {
                    kind: d.kind.into(),
                    generated: d.generated,
                },
            );
            return Ok(());
        };
        if existing.label != d.label {
            return conflict(format!("ID '{}' has conflicting labels", d.id), d.span);
        }
        if let (Some(a), Some(b)) = (d.shape, existing.shape)
            && a != b
        {
            return conflict(
                format!("Use case '{}' has conflicting shapes", d.id),
                d.span,
            );
        }
        if let (Some(a), Some(b)) = (&d.parent, &existing.parent)
            && !a.0.is_empty()
            && !b.0.is_empty()
            && a.0 != b.0
        {
            return conflict(
                format!(
                    "Element '{}' belongs to more than one system boundary",
                    d.id
                ),
                a.1,
            );
        }
        if let (Some(a), Some(b)) = (&d.stereotype, &existing.stereotype)
            && a != b
        {
            return conflict(
                format!("Element '{}' has conflicting stereotypes", d.id),
                d.span,
            );
        }
        if existing.shape.is_none() {
            existing.shape = d.shape;
        }
        if existing.parent.is_none() {
            existing.parent = d.parent.clone();
        }
        if existing.stereotype.is_none() {
            existing.stereotype = d.stereotype.clone();
        }
        if existing.stereotype_span.is_none() && d.stereotype.is_some() {
            existing.stereotype_span = Some(d.span);
        }
        push_unique(&mut existing.classes, &d.classes);
        apply_declaration_metadata(existing, d.metadata.as_ref())
    }

    fn collect_boundary(
        &mut self,
        d: &BoundaryDraft,
        states: &mut Ordered<BoundaryState>,
    ) -> R<()> {
        if let Some(origin) = self.symbols.get(&d.id) {
            if origin.kind != SymbolKind::Boundary {
                return conflict(
                    format!(
                        "ID '{}' is declared as both {} and boundary",
                        d.id,
                        origin.kind.name()
                    ),
                    d.span,
                );
            }
            if origin.generated || d.generated {
                return self.generated_conflict(&d.id, d.span);
            }
        }
        if let Some(existing) = states.get_mut(&d.id) {
            if existing.label != d.label {
                return conflict(
                    format!("Boundary '{}' has conflicting titles", d.id),
                    d.span,
                );
            }
            push_unique(&mut existing.classes, &d.classes);
            return Ok(());
        }
        states.set(
            &d.id,
            BoundaryState {
                label: d.label.clone(),
                classes: d.classes.clone(),
                members: Vec::new(),
                kind: None,
            },
        );
        self.symbols.insert(
            d.id.clone(),
            Symbol {
                kind: SymbolKind::Boundary,
                generated: d.generated,
            },
        );
        Ok(())
    }

    fn register_unique(&mut self, id: &str, kind: SymbolKind, span: (usize, usize)) -> R<()> {
        if let Some(previous) = self.symbols.get(id) {
            return conflict(
                format!(
                    "ID '{id}' is declared more than once ({} and {})",
                    previous.kind.name(),
                    kind.name()
                ),
                span,
            );
        }
        self.symbols.insert(
            id.to_owned(),
            Symbol {
                kind,
                generated: false,
            },
        );
        Ok(())
    }

    fn resolve_endpoint(
        &mut self,
        e: &Endpoint,
        states: &mut Ordered<ElementState>,
    ) -> R<SymbolKind> {
        if e.classes_on_reference && !e.declaration {
            return err(
                format!(
                    "Relationship endpoint '{}' uses ::: without declaring the node",
                    e.id
                ),
                e.span,
            );
        }
        if let Some(origin) = self.symbols.get(&e.id) {
            return Ok(origin.kind);
        }
        states.set(
            &e.id,
            ElementState {
                kind: ElementKind::Usecase,
                id: e.id.clone(),
                label: e.label.clone(),
                span: e.span,
                classes: Vec::new(),
                parent: None,
                shape: Some("ellipse"),
                stereotype: None,
                stereotype_span: None,
                business: None,
                actor_type: None,
                icon: None,
            },
        );
        self.symbols.insert(
            e.id.clone(),
            Symbol {
                kind: SymbolKind::Usecase,
                generated: e.generated,
            },
        );
        record_first(&mut self.first, &e.id, e.span.0);
        Ok(SymbolKind::Usecase)
    }

    fn validate_relationship(&self, d: &RelDraft, source: SymbolKind, target: SymbolKind) -> R<()> {
        let allowed = |k| {
            matches!(
                k,
                SymbolKind::Actor | SymbolKind::Usecase | SymbolKind::Json
            )
        };
        if !allowed(source) {
            return conflict(
                format!(
                    "Relationship source '{}' cannot be {}",
                    d.source.id,
                    source.name()
                ),
                d.source.span,
            );
        }
        if !allowed(target) {
            return conflict(
                format!(
                    "Relationship target '{}' cannot be {}",
                    d.target.id,
                    target.name()
                ),
                d.target.span,
            );
        }
        let kind = d.arrow.kind;
        if matches!(kind, RelType::Include | RelType::Extend)
            && (source != SymbolKind::Usecase || target != SymbolKind::Usecase)
        {
            return err(
                format!("{} relationship requires use-case endpoints", kind.name()),
                d.span,
            );
        }
        if kind == RelType::Generalization
            && (!matches!(source, SymbolKind::Actor | SymbolKind::Usecase) || source != target)
        {
            return err(
                "Generalization requires actor-to-actor or use-case-to-use-case endpoints"
                    .to_owned(),
                d.span,
            );
        }
        if kind == RelType::Association
            && (source == SymbolKind::Json || target == SymbolKind::Json)
            && d.arrow.arrow > LINE_SOLID
        {
            return err(
                format!(
                    "JSON relationship '{}' to '{}' permits only point, reversed-point, or markerless solid association",
                    d.source.id, d.target.id
                ),
                d.span,
            );
        }
        Ok(())
    }

    /// `setElementModel`.
    fn set_element_model(&mut self, s: &ElementState) {
        if s.kind == ElementKind::Actor {
            let styles = self
                .model
                .actors
                .get(&s.id)
                .map(|a| a.styles.clone())
                .unwrap_or_default();
            self.model.use_cases.delete(&s.id);
            self.model.actors.set(
                &s.id,
                Actor {
                    id: s.id.clone(),
                    label: s.label.clone(),
                    kind: actor_type(s),
                    icon: s.icon.clone().filter(|i| !i.is_empty()),
                    business: s.business.unwrap_or(false),
                    stereotype: s.stereotype.clone().filter(|x| !x.is_empty()),
                    parent: s
                        .parent
                        .as_ref()
                        .map(|p| p.0.clone())
                        .filter(|p| !p.is_empty()),
                    classes: s.classes.clone(),
                    styles,
                },
            );
        } else {
            let styles = self
                .model
                .use_cases
                .get(&s.id)
                .map(|a| a.styles.clone())
                .unwrap_or_default();
            self.model.actors.delete(&s.id);
            self.model.use_cases.set(
                &s.id,
                UseCase {
                    id: s.id.clone(),
                    label: s.label.clone(),
                    shape: s.shape.unwrap_or("ellipse"),
                    business: s.business.unwrap_or(false),
                    stereotype: s.stereotype.clone().filter(|x| !x.is_empty()),
                    parent: s
                        .parent
                        .as_ref()
                        .map(|p| p.0.clone())
                        .filter(|p| !p.is_empty()),
                    classes: s.classes.clone(),
                    styles,
                },
            );
        }
    }

    fn finalize(mut self) -> R<UsecaseModel> {
        let mut first = HashMap::new();
        for r in &self.v.relationships {
            record_first(&mut first, &r.source.id, r.source.span.0);
            record_first(&mut first, &r.target.id, r.target.span.0);
        }
        for d in &self.v.elements {
            record_first(&mut first, &d.id, d.span.0);
        }
        for d in &self.v.boundaries {
            record_first(&mut first, &d.id, d.span.0);
        }
        for d in &self.v.json {
            record_first(&mut first, &d.id, d.span.0);
        }
        self.first = first;

        enum Decl {
            Element(usize),
            Boundary(usize),
            Json(usize),
            Edge(usize),
        }
        let mut decls: Vec<(usize, Decl)> = Vec::new();
        decls.extend(
            self.v
                .elements
                .iter()
                .enumerate()
                .map(|(i, d)| (d.span.0, Decl::Element(i))),
        );
        decls.extend(
            self.v
                .boundaries
                .iter()
                .enumerate()
                .map(|(i, d)| (d.span.0, Decl::Boundary(i))),
        );
        decls.extend(
            self.v
                .json
                .iter()
                .enumerate()
                .map(|(i, d)| (d.span.0, Decl::Json(i))),
        );
        decls.extend(
            self.v
                .relationships
                .iter()
                .enumerate()
                .filter_map(|(i, r)| r.explicit.as_ref().map(|e| (e.1.0, Decl::Edge(i)))),
        );
        decls.sort_by_key(|d| d.0);

        let mut elements: Ordered<ElementState> = Ordered::default();
        let mut boundaries: Ordered<BoundaryState> = Ordered::default();
        let drafts = std::mem::take(&mut self.v.elements);
        let boundary_drafts = std::mem::take(&mut self.v.boundaries);
        for (_, d) in &decls {
            match *d {
                Decl::Element(i) => self.collect_element(&drafts[i], &mut elements)?,
                Decl::Boundary(i) => self.collect_boundary(&boundary_drafts[i], &mut boundaries)?,
                Decl::Json(i) => {
                    let (id, span) = (self.v.json[i].id.clone(), self.v.json[i].span);
                    self.register_unique(&id, SymbolKind::Json, span)?;
                }
                Decl::Edge(i) => {
                    let (id, span) = self.v.relationships[i].explicit.clone().unwrap_or_default();
                    self.register_unique(&id, SymbolKind::Edge, span)?;
                }
            }
        }

        // materializeBoundaries, materializeJson.
        let order = self.sorted_by_first(boundaries.keys.iter().map(|k| (k.as_str(), k.clone())));
        for id in order {
            let s = &boundaries.map[&id];
            self.model.boundaries.set(
                &id,
                Boundary {
                    id: id.clone(),
                    label: s.label.clone(),
                    kind: "rect".to_owned(),
                    classes: s.classes.clone(),
                    styles: Vec::new(),
                },
            );
        }
        let json_drafts = std::mem::take(&mut self.v.json);
        for d in self.sorted_by_first(json_drafts.iter().map(|d| (d.id.as_str(), d))) {
            self.model.json.set(
                &d.id,
                JsonNode {
                    id: d.id.clone(),
                    value: d.value.clone(),
                    classes: d.classes.clone(),
                    styles: Vec::new(),
                },
            );
        }

        // materializeRelationships.
        let mut edges: HashMap<String, usize> = HashMap::new();
        let mut anonymous = 0;
        let rel_drafts = std::mem::take(&mut self.v.relationships);
        for d in &rel_drafts {
            let source = self.resolve_endpoint(&d.source, &mut elements)?;
            let target = self.resolve_endpoint(&d.target, &mut elements)?;
            self.validate_relationship(d, source, target)?;
            let id = match &d.explicit {
                Some(e) => e.0.clone(),
                None => {
                    anonymous += 1;
                    format!("edge-{}", anonymous - 1)
                }
            };
            edges.insert(id.clone(), self.model.relationships.len());
            self.model.relationships.push(Relationship {
                id,
                explicit: d.explicit.is_some(),
                source: d.source.id.clone(),
                target: d.target.id.clone(),
                kind: d.arrow.kind,
                arrow: d.arrow.arrow,
                label: d.arrow.label.clone(),
                minlen: d.arrow.minlen,
                classes: Vec::new(),
                styles: Vec::new(),
                animate: false,
                animation: None,
            });
        }

        // materializeElements and reorderElements: the elements in the order they first appear.
        let order = self.sorted_by_first(elements.keys.iter().map(|k| (k.as_str(), k.clone())));
        for id in &order {
            let s = elements.map[id].clone();
            self.set_element_model(&s);
        }

        // applyMetadataAssignments.
        let assignments = std::mem::take(&mut self.v.metadata);
        for (target, span, props) in &assignments {
            let Some(origin) = self.symbols.get(target) else {
                return err(format!("Metadata target '{target}' is unresolved"), *span);
            };
            match origin.kind {
                SymbolKind::Actor | SymbolKind::Usecase => {
                    let Some(s) = elements.get_mut(target) else {
                        continue;
                    };
                    for p in props {
                        if s.kind == ElementKind::Actor {
                            apply_actor_property(s, p, true)?;
                        } else if let ("business", Some(b)) = (p.key.as_str(), p.value.bool()) {
                            s.business = Some(b);
                        } else {
                            return invalid_metadata(target, "usecase", p);
                        }
                    }
                }
                SymbolKind::Boundary => {
                    let Some(b) = boundaries.get_mut(target) else {
                        continue;
                    };
                    for p in props {
                        match p.value.str() {
                            Some(v @ ("rect" | "package")) if p.key == "type" => {
                                b.kind = Some(v.to_owned())
                            }
                            _ => return invalid_metadata(target, "boundary", p),
                        }
                    }
                }
                SymbolKind::Edge => {
                    let Some(&i) = edges.get(target) else {
                        return err(
                            format!("Metadata target '{target}' is not an explicit edge"),
                            *span,
                        );
                    };
                    let r = &mut self.model.relationships[i];
                    for p in props {
                        match (p.key.as_str(), &p.value) {
                            ("animate", Value::Bool(b)) => r.animate = *b,
                            ("animation", Value::Str(v)) if v == "fast" || v == "slow" => {
                                r.animation = Some(v.clone());
                                r.animate = true;
                            }
                            _ => return invalid_metadata(target, "edge", p),
                        }
                    }
                }
                SymbolKind::Json => {
                    if let Some(p) = props.first() {
                        return invalid_metadata(target, "json", p);
                    }
                }
            }
        }
        for r in &mut self.model.relationships {
            if r.animation.is_some() {
                r.animate = true;
            }
        }

        // validateAndRefreshElements.
        for id in &elements.keys {
            let s = elements.map[id].clone();
            if s.kind == ElementKind::Actor {
                let icon = s.icon.as_deref().is_some_and(|i| !i.is_empty());
                if let Some(t) = s.actor_type.as_deref().filter(|t| icon && *t != "normal") {
                    return err(
                        format!("Actor '{id}' cannot combine icon with type '{t}'"),
                        s.span,
                    );
                }
                let t = actor_type(&s);
                if s.business == Some(true) && (t == "icon" || t == "awesome") {
                    return err(
                        format!("Business actor '{id}' must use normal or hollow geometry"),
                        s.span,
                    );
                }
            } else if s.shape.unwrap_or("ellipse") == "rect" && s.business == Some(true) {
                return err(
                    format!("Rectangular use case '{id}' cannot be a business use case"),
                    s.span,
                );
            }
            self.set_element_model(&s);
        }

        // refreshBoundaries.
        let mut sorted: Vec<&ElementDraft> = drafts.iter().collect();
        sorted.sort_by_key(|d| d.span.0);
        for d in sorted {
            let Some((parent, parent_span)) = d.parent.as_ref().filter(|p| !p.0.is_empty()) else {
                continue;
            };
            let Some(b) = boundaries.get_mut(parent) else {
                return err(
                    format!("Parent boundary '{parent}' for '{}' is unresolved", d.id),
                    *parent_span,
                );
            };
            if !b.members.contains(&d.id) {
                b.members.push(d.id.clone());
            }
        }
        for s in elements.values() {
            if let Some((p, span)) = &s.parent
                && !p.is_empty()
                && !boundaries.has(p)
            {
                return err(
                    format!("Parent boundary '{p}' for '{}' is unresolved", s.id),
                    *span,
                );
            }
        }
        for id in &boundaries.keys {
            let s = &boundaries.map[id];
            if let Some(m) = self.model.boundaries.get_mut(id) {
                m.kind = s.kind.clone().unwrap_or_else(|| "rect".to_owned());
                m.classes = s.classes.clone();
            }
        }

        // materializeNotes.
        let notes = std::mem::take(&mut self.v.notes);
        for (i, d) in notes.into_iter().enumerate() {
            let Some(origin) = self.symbols.get(&d.target) else {
                return err(
                    format!("Note target '{}' is unresolved", d.target),
                    d.target_span,
                );
            };
            if !matches!(origin.kind, SymbolKind::Actor | SymbolKind::Usecase) {
                return conflict(
                    format!(
                        "Note target '{}' must be an actor or use case, not {}",
                        d.target,
                        origin.kind.name()
                    ),
                    d.target_span,
                );
            }
            self.model.notes.push(Note {
                id: format!("note-{i}"),
                target: d.target,
                label: d.label,
            });
        }

        // applyClassDefinitions.
        for (ids, styles) in std::mem::take(&mut self.v.class_defs) {
            for id in ids {
                self.model.class_defs.set(&id, styles.clone());
            }
        }

        // applyClassesAndStyles.
        for (targets, classes) in std::mem::take(&mut self.v.class_assignments) {
            for (id, span) in targets {
                push_unique(self.stylable(&id, &edges, span)?.0, &classes);
            }
        }
        for (id, span, styles) in std::mem::take(&mut self.v.style_assignments) {
            self.stylable(&id, &edges, span)?.1.extend(styles);
        }

        if let Some(d) = self.v.directions.last() {
            self.model.direction.clone_from(d);
        }
        Ok(self.model)
    }

    /// `getStylable`: the classes and styles of `id`.
    fn stylable(
        &mut self,
        id: &str,
        edges: &HashMap<String, usize>,
        span: (usize, usize),
    ) -> R<(&mut Vec<String>, &mut Vec<String>)> {
        let m = &mut self.model;
        let found = match self.symbols.get(id).map(|s| s.kind) {
            Some(SymbolKind::Actor) => m
                .actors
                .get_mut(id)
                .map(|a| (&mut a.classes, &mut a.styles)),
            Some(SymbolKind::Usecase) => m
                .use_cases
                .get_mut(id)
                .map(|a| (&mut a.classes, &mut a.styles)),
            Some(SymbolKind::Boundary) => m
                .boundaries
                .get_mut(id)
                .map(|a| (&mut a.classes, &mut a.styles)),
            Some(SymbolKind::Json) => m.json.get_mut(id).map(|a| (&mut a.classes, &mut a.styles)),
            Some(SymbolKind::Edge) => match edges.get(id) {
                Some(&i) => {
                    let r = &mut m.relationships[i];
                    Some((&mut r.classes, &mut r.styles))
                }
                None => None,
            },
            None => None,
        };
        match found {
            Some(f) => Ok(f),
            None => err(
                format!("Class/style target '{id}' is unresolved or anonymous"),
                span,
            ),
        }
    }
}

/// How many nodes (elements, boundaries, notes and JSON tables, as written) a diagram may
/// have. Mermaid 12 has no limit; more fail with `NODE_LIMIT`.
pub const NODE_LIMIT: usize = 1_000;
/// How many relationships a diagram may have; more fail with `EDGE_LIMIT`.
pub const EDGE_LIMIT: usize = 2_000;

/// A limit the diagram broke.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// [`NODE_LIMIT`].
    Nodes,
    /// [`EDGE_LIMIT`].
    Edges,
}

/// Why the model could not be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildError {
    /// v12 throws.
    Model(ModelError),
    /// A limit of naiad's.
    Limit(Limit),
}

/// The visitor and the builder: the model of `statements`, written in `text` (the cleaned
/// text).
pub fn build(text: &str, statements: &[StmtAst]) -> Result<UsecaseModel, BuildError> {
    let mut v = Visitor {
        text,
        parent: None,
        elements: Vec::new(),
        boundaries: Vec::new(),
        json: Vec::new(),
        relationships: Vec::new(),
        notes: Vec::new(),
        metadata: Vec::new(),
        class_assignments: Vec::new(),
        style_assignments: Vec::new(),
        class_defs: Vec::new(),
        directions: Vec::new(),
        acc_title: String::new(),
        acc_descr: String::new(),
    };
    for s in statements {
        v.statement(s).map_err(BuildError::Model)?;
        if v.elements.len() + v.boundaries.len() + v.notes.len() + v.json.len() > NODE_LIMIT {
            return Err(BuildError::Limit(Limit::Nodes));
        }
        if v.relationships.len() > EDGE_LIMIT {
            return Err(BuildError::Limit(Limit::Edges));
        }
    }
    let model = UsecaseModel {
        direction: "LR".to_owned(),
        acc_title: std::mem::take(&mut v.acc_title),
        acc_descr: std::mem::take(&mut v.acc_descr),
        ..UsecaseModel::default()
    };
    let b = Builder {
        v: VisitorOut {
            elements: v.elements,
            boundaries: v.boundaries,
            json: v.json,
            relationships: v.relationships,
            notes: v.notes,
            metadata: v.metadata,
            class_assignments: v.class_assignments,
            style_assignments: v.style_assignments,
            class_defs: v.class_defs,
            directions: v.directions,
        },
        model,
        symbols: HashMap::new(),
        first: HashMap::new(),
    };
    let model = b.finalize().map_err(BuildError::Model)?;
    if model.node_count() > NODE_LIMIT {
        return Err(BuildError::Limit(Limit::Nodes));
    }
    Ok(model)
}

// --- getData -------------------------------------------------------------------------------

/// A node as `getData` hands it to the renderer.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeData {
    /// The id.
    pub id: String,
    /// The label, sanitized.
    pub label: String,
    /// `text` or `markdown`.
    pub label_type: LabelType,
    /// The shape v12 draws it with (`usecaseActor`, `usecaseEllipse`, `note`, …).
    pub shape: &'static str,
    /// A system boundary.
    pub is_group: bool,
    /// The space inside it.
    pub padding: f64,
    /// Its place in the palette.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_index: Option<usize>,
    /// Its classes.
    pub css_classes: String,
    /// Its `style` declarations.
    pub css_styles: Vec<String>,
    /// The declarations of its classes (and `default`).
    pub css_compiled_styles: Vec<String>,
    /// An actor's figure: `normal`, `hollow`, `awesome` or `icon`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_type: Option<String>,
    /// A business actor or use case.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub business: Option<bool>,
    /// An actor's icon.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The stereotype, sanitized.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stereotype: Option<String>,
    /// The boundary it is in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// A note's element.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note_target: Option<String>,
    /// That element's label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note_target_label: Option<String>,
    /// A JSON table's rows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub json_rows: Option<Vec<JsonRow>>,
    /// A boundary's look: `rect` or `package`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boundary_type: Option<String>,
    /// The width its label wraps at.
    pub wrapping_width: f64,
    /// Its smallest width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_width: Option<f64>,
    /// Edges spread over its outline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spread_ports: Option<bool>,
}

/// An edge as `getData` hands it to the renderer.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EdgeData {
    /// The id (`edge-N`, `note-N-edge` or the one written).
    pub id: String,
    /// The source.
    pub start: String,
    /// The target.
    pub end: String,
    /// The source.
    pub source: String,
    /// The target.
    pub target: String,
    /// The source's label.
    pub source_label: String,
    /// The target's label.
    pub target_label: String,
    /// `edge`.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// `association`, `include`, `extend`, `generalization` or `note`.
    pub relationship_type: &'static str,
    /// A note's edge.
    pub internal: bool,
    /// The marker at the source.
    pub arrow_type_start: &'static str,
    /// The marker at the target.
    pub arrow_type_end: &'static str,
    /// `solid` or `dotted`.
    pub pattern: &'static str,
    /// The label's type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_type: Option<LabelType>,
    /// The label, sanitized.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// `c`.
    pub labelpos: &'static str,
    /// Its classes.
    pub classes: String,
    /// Its `style` declarations.
    pub style: Vec<String>,
    /// The declarations of its classes.
    pub css_compiled_styles: Vec<String>,
    /// Animated.
    pub animate: bool,
    /// `fast` or `slow`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation: Option<String>,
    /// `normal`.
    pub thickness: &'static str,
    /// The ranks it spans at least.
    pub minlen: usize,
    /// Its id was written.
    pub is_user_defined_id: bool,
}

/// What `getData` hands the renderer.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsecaseData {
    /// Actors, use cases, notes, JSON tables, then boundaries.
    pub nodes: Vec<NodeData>,
    /// Relationships, then notes' edges.
    pub edges: Vec<EdgeData>,
    /// `usecase`.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// `dagre`.
    pub layout_algorithm: &'static str,
    /// `LR`, `RL`, `TB` or `BT`.
    pub direction: String,
    /// From the config.
    pub node_spacing: f64,
    /// From the config.
    pub rank_spacing: f64,
    /// From the config.
    pub actor_font_size: f64,
    /// From the config.
    pub actor_font_family: String,
    /// From the config.
    pub actor_font_weight: String,
    /// From the config.
    pub usecase_font_size: f64,
    /// From the config.
    pub usecase_font_family: String,
    /// From the config.
    pub usecase_font_weight: String,
    /// From the config.
    pub diagram_padding: f64,
    /// From the config.
    pub use_max_width: bool,
    /// The markers the renderer defines.
    pub markers: [&'static str; 4],
}

fn class_names(parts: &[&str], extra: &[String], more: &[String]) -> String {
    let mut out: Vec<&str> = parts.iter().copied().filter(|s| !s.is_empty()).collect();
    out.extend(
        extra
            .iter()
            .chain(more)
            .map(String::as_str)
            .filter(|s| !s.is_empty()),
    );
    out.join(" ")
}

impl UsecaseModel {
    /// `getCompiledStyles`: the declarations of `default` and `classes`, the last of each
    /// property winning in the place of its first.
    fn compiled_styles(&self, classes: &[String]) -> Vec<String> {
        let mut order: Vec<String> = Vec::new();
        let mut values: HashMap<String, String> = HashMap::new();
        for name in std::iter::once("default").chain(classes.iter().map(String::as_str)) {
            let Some(styles) = self.class_defs.get(name) else {
                continue;
            };
            for raw in styles {
                let style = js_trim(raw);
                let property = js_trim(style.find(':').map_or(style, |i| &style[..i]));
                if !property.is_empty()
                    && values
                        .insert(property.to_owned(), style.to_owned())
                        .is_none()
                {
                    order.push(property.to_owned());
                }
            }
        }
        order
            .into_iter()
            .map(|p| values.remove(&p).unwrap_or_default())
            .collect()
    }

    /// `getData`, with `sanitize` as v12's `sanitizeText`.
    pub fn data(&self, config: &UsecaseConfig, sanitize: &dyn Fn(&str) -> String) -> UsecaseData {
        let label_of = |id: &str| -> String {
            let l = self
                .actors
                .get(id)
                .map(|a| a.label.text.as_str())
                .or_else(|| self.use_cases.get(id).map(|u| u.label.text.as_str()))
                .or_else(|| self.json.get(id).map(|j| j.id.as_str()));
            l.map(str::to_owned).unwrap_or_else(|| {
                self.notes
                    .iter()
                    .find(|n| n.id == id)
                    .map_or_else(|| id.to_owned(), |n| n.label.text.clone())
            })
        };
        let node = |id: &str, label: &Label, shape, padding| NodeData {
            id: id.to_owned(),
            label: sanitize(&label.text),
            label_type: label.kind,
            shape,
            is_group: false,
            padding,
            color_index: None,
            css_classes: String::new(),
            css_styles: Vec::new(),
            css_compiled_styles: Vec::new(),
            actor_type: None,
            business: None,
            icon: None,
            stereotype: None,
            parent_id: None,
            note_target: None,
            note_target_label: None,
            json_rows: None,
            boundary_type: None,
            wrapping_width: config.wrapping_width,
            min_width: None,
            spread_ports: None,
        };
        let mut nodes = Vec::new();
        let mut color = 0;
        for a in self.actors.values() {
            let shape = match a.kind.as_str() {
                "hollow" => "usecaseActorHollow",
                "awesome" => "usecaseActorAwesome",
                "icon" => "usecaseActorIcon",
                _ => "usecaseActor",
            };
            let mut n = node(&a.id, &a.label, shape, 10.0);
            n.color_index = Some(color);
            color += 1;
            let kind = format!("usecase-actor-{}", a.kind);
            n.css_classes = class_names(
                &[
                    "default",
                    "usecase-actor",
                    &kind,
                    if a.business { "usecase-business" } else { "" },
                ],
                &a.classes,
                &[],
            );
            n.css_styles.clone_from(&a.styles);
            n.css_compiled_styles = self.compiled_styles(&a.classes);
            n.actor_type = Some(a.kind.clone());
            n.business = Some(a.business);
            n.icon.clone_from(&a.icon);
            n.stereotype = a.stereotype.as_deref().map(sanitize);
            n.parent_id.clone_from(&a.parent);
            nodes.push(n);
        }
        for u in self.use_cases.values() {
            let shape = match (u.shape, u.business) {
                ("ellipse", true) => "usecaseBusiness",
                ("ellipse", false) => "usecaseEllipse",
                _ => "rect",
            };
            let mut n = node(
                &u.id,
                &u.label,
                shape,
                if u.shape == "ellipse" { 20.0 } else { 10.0 },
            );
            n.color_index = Some(color);
            color += 1;
            let kind = format!("usecase-{}", u.shape);
            n.css_classes = class_names(
                &[
                    "default",
                    "usecase-element",
                    &kind,
                    if u.business { "usecase-business" } else { "" },
                ],
                &u.classes,
                &[],
            );
            n.css_styles.clone_from(&u.styles);
            n.css_compiled_styles = self.compiled_styles(&u.classes);
            n.business = Some(u.business);
            n.stereotype = u.stereotype.as_deref().map(sanitize);
            n.parent_id.clone_from(&u.parent);
            nodes.push(n);
        }
        for note in &self.notes {
            let mut n = node(&note.id, &note.label, "note", 10.0);
            n.css_classes = "default usecase-note".to_owned();
            n.css_compiled_styles = self.compiled_styles(&[]);
            n.note_target = Some(note.target.clone());
            let target = self
                .actors
                .get(&note.target)
                .map(|a| a.label.text.clone())
                .or_else(|| {
                    self.use_cases
                        .get(&note.target)
                        .map(|u| u.label.text.clone())
                })
                .or_else(|| self.json.get(&note.target).map(|j| j.id.clone()))
                .unwrap_or_else(|| note.target.clone());
            n.note_target_label = Some(sanitize(&target));
            nodes.push(n);
        }
        for j in self.json.values() {
            let label = Label {
                text: j.id.clone(),
                kind: LabelType::Text,
            };
            let mut n = node(&j.id, &label, "usecaseJsonTable", 10.0);
            n.css_classes = class_names(&["default", "usecase-json-table"], &j.classes, &[]);
            n.css_styles.clone_from(&j.styles);
            n.css_compiled_styles = self.compiled_styles(&j.classes);
            n.json_rows = Some(json::rows(&j.value, sanitize));
            nodes.push(n);
        }
        for (i, b) in self.boundaries.values().enumerate() {
            let mut n = node(&b.id, &b.label, "usecaseSystemBoundary", 20.0);
            n.is_group = true;
            n.color_index = Some(i);
            let kind = format!("system-boundary-{}", b.kind);
            n.css_classes = class_names(&["default", "system-boundary", &kind], &b.classes, &[]);
            n.css_styles.clone_from(&b.styles);
            n.css_compiled_styles = self.compiled_styles(&b.classes);
            n.boundary_type = Some(b.kind.clone());
            nodes.push(n);
        }
        for n in &mut nodes {
            if !n.is_group && !n.shape.starts_with("usecaseActor") {
                n.min_width = Some(config.min_node_width);
            }
            if matches!(n.shape, "usecaseEllipse" | "usecaseBusiness") {
                n.spread_ports = Some(true);
            }
        }

        let mut edges = Vec::new();
        for r in &self.relationships {
            let (start, end, pattern, label, label_type) = match r.kind {
                RelType::Include | RelType::Extend => (
                    "none",
                    "arrow_point",
                    "solid",
                    Some(format!("\u{ab}{}\u{bb}", r.kind.name())),
                    Some(LabelType::Text),
                ),
                RelType::Generalization => ("none", "extension", "solid", None, None),
                RelType::Association => {
                    let (s, e) = match r.arrow {
                        SOLID_ARROW => ("none", "arrow_point"),
                        BACK_ARROW => ("arrow_point", "none"),
                        CIRCLE_ARROW => ("none", "arrow_circle"),
                        CROSS_ARROW => ("none", "arrow_cross"),
                        CIRCLE_ARROW_REVERSED => ("arrow_circle", "none"),
                        CROSS_ARROW_REVERSED => ("arrow_cross", "none"),
                        _ => ("none", "none"),
                    };
                    (
                        s,
                        e,
                        "solid",
                        r.label
                            .as_ref()
                            .map(|l| l.text.clone())
                            .filter(|t| !t.is_empty()),
                        r.label.as_ref().map(|l| l.kind),
                    )
                }
            };
            let pattern = if matches!(r.kind, RelType::Include | RelType::Extend) {
                "dotted"
            } else {
                pattern
            };
            let animation: Vec<String> = if r.animate || r.animation.is_some() {
                vec![format!(
                    "edge-animation-{}",
                    r.animation.as_deref().unwrap_or("fast")
                )]
            } else {
                Vec::new()
            };
            let kind = format!("relationship-{}", r.kind.name());
            edges.push(EdgeData {
                id: r.id.clone(),
                start: r.source.clone(),
                end: r.target.clone(),
                source: r.source.clone(),
                target: r.target.clone(),
                source_label: sanitize(&label_of(&r.source)),
                target_label: sanitize(&label_of(&r.target)),
                kind: "edge",
                relationship_type: r.kind.name(),
                internal: false,
                arrow_type_start: start,
                arrow_type_end: end,
                pattern,
                label_type,
                label: label.map(|l| sanitize(&l)),
                labelpos: "c",
                classes: class_names(&["default", "relationship", &kind], &r.classes, &animation),
                style: r.styles.clone(),
                css_compiled_styles: self.compiled_styles(&r.classes),
                animate: r.animate,
                animation: r.animation.clone(),
                thickness: "normal",
                minlen: r.minlen,
                is_user_defined_id: r.explicit,
            });
        }
        for note in &self.notes {
            edges.push(EdgeData {
                id: format!("{}-edge", note.id),
                start: note.id.clone(),
                end: note.target.clone(),
                source: note.id.clone(),
                target: note.target.clone(),
                source_label: sanitize(&label_of(&note.id)),
                target_label: sanitize(&label_of(&note.target)),
                kind: "edge",
                relationship_type: "note",
                internal: true,
                arrow_type_start: "none",
                arrow_type_end: "none",
                pattern: "dotted",
                label_type: None,
                label: None,
                labelpos: "c",
                classes: "default relationship relationship-note".to_owned(),
                style: Vec::new(),
                css_compiled_styles: self.compiled_styles(&[]),
                animate: false,
                animation: None,
                thickness: "normal",
                minlen: 1,
                is_user_defined_id: false,
            });
        }
        UsecaseData {
            nodes,
            edges,
            kind: "usecase",
            layout_algorithm: "dagre",
            direction: self.direction.clone(),
            node_spacing: config.node_spacing,
            rank_spacing: config.rank_spacing,
            actor_font_size: config.actor_font_size,
            actor_font_family: config.actor_font_family.clone(),
            actor_font_weight: config.actor_font_weight.clone(),
            usecase_font_size: config.usecase_font_size,
            usecase_font_family: config.usecase_font_family.clone(),
            usecase_font_weight: config.usecase_font_weight.clone(),
            diagram_padding: config.diagram_padding,
            use_max_width: config.use_max_width,
            markers: ["point", "circle", "cross", "extension"],
        }
    }
}
