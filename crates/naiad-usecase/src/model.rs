// Ported from @mermaid-js/diagram-usecase 13.0.0-alpha.1, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The use case model: plain data in source order, as v12's use case DB held it after a parse.
//! Actors, use cases, boundaries and JSON tables come in the order of their first mention by
//! offset (relation ends included), relations and notes in statement order. Each element
//! carries the AST id of its first mention, which the renderer writes as `data-ast`.

use serde::Serialize;

use crate::json::Json;

/// How a label is drawn: as written, or as Markdown (a text in a quote and a backtick).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LabelType {
    /// As written.
    Text,
    /// Markdown.
    Markdown,
}

/// An actor.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Actor {
    /// The AST id of its first mention.
    pub ast_id: String,
    /// Its id.
    pub id: String,
    /// Its label, as shown.
    pub label: String,
    /// How the label is drawn.
    pub label_type: LabelType,
    /// `normal`, `hollow`, `awesome` or `icon`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The icon's name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// A business actor.
    pub business: bool,
    /// Its stereotype, as shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stereotype: Option<String>,
    /// The system boundary it was declared in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// `:::` and `class` names, in order, each once.
    pub classes: Vec<String>,
    /// `style` declarations, in order.
    pub styles: Vec<String>,
}

/// A use case.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UseCase {
    /// The AST id of its first mention.
    pub ast_id: String,
    /// Its id.
    pub id: String,
    /// Its label, as shown.
    pub label: String,
    /// How the label is drawn.
    pub label_type: LabelType,
    /// `rect` for `Id[label]`, else `ellipse`.
    pub shape: String,
    /// A business use case.
    pub business: bool,
    /// Its stereotype, as shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stereotype: Option<String>,
    /// The system boundary it was declared in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// Class names.
    pub classes: Vec<String>,
    /// `style` declarations.
    pub styles: Vec<String>,
}

/// A system boundary.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Boundary {
    /// Its AST id.
    pub ast_id: String,
    /// Its id.
    pub id: String,
    /// Its title.
    pub label: String,
    /// How the title is drawn.
    pub label_type: LabelType,
    /// `rect` or `package`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The actors and use cases declared inside it, in source order.
    pub members: Vec<String>,
    /// Class names.
    pub classes: Vec<String>,
    /// `style` declarations.
    pub styles: Vec<String>,
}

/// A relationship.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Relationship {
    /// Its AST id.
    pub ast_id: String,
    /// The explicit id (`A e1@--> B`), else `edge-<n>` in statement order.
    pub id: String,
    /// Whether the id is explicit.
    pub explicit_id: bool,
    /// The source id.
    pub source: String,
    /// The target id.
    pub target: String,
    /// `association`, `include`, `extend` or `generalization`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The markers of an association: `point`, `reversedPoint`, `line`, `circle`, …
    pub arrow_type: String,
    /// `include` / `extend`, or an association's label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// How the label is drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_type: Option<LabelType>,
    /// Ranks the edge spans.
    pub minlen: f64,
    /// Class names.
    pub classes: Vec<String>,
    /// `style` declarations.
    pub styles: Vec<String>,
    /// Animated.
    pub animate: bool,
    /// `fast` or `slow`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation: Option<String>,
}

/// A note.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    /// Its AST id.
    pub ast_id: String,
    /// `note-<n>`, in statement order.
    pub id: String,
    /// The actor or use case it is attached to.
    pub target: String,
    /// Its text.
    pub label: String,
    /// How the text is drawn.
    pub label_type: LabelType,
}

/// One row of a JSON table.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonRow {
    /// The key cell: a dotted path; empty on the rows after the first of a scalar array.
    pub key: String,
    /// The key, also on those rows.
    pub accessible_key: String,
    /// The value cell.
    pub value: String,
}

/// A JSON table.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonTable {
    /// Its AST id.
    pub ast_id: String,
    /// Its id.
    pub id: String,
    /// The parsed object.
    #[serde(skip)]
    pub value: Json,
    /// The table rows.
    pub rows: Vec<JsonRow>,
    /// Class names.
    pub classes: Vec<String>,
    /// `style` declarations.
    pub styles: Vec<String>,
}

/// A `classDef`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassDef {
    /// Its name.
    pub id: String,
    /// As written, in order.
    pub styles: Vec<String>,
}

/// A parsed use case diagram.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UsecaseModel {
    /// Actors.
    pub actors: Vec<Actor>,
    /// Use cases.
    pub use_cases: Vec<UseCase>,
    /// System boundaries.
    pub boundaries: Vec<Boundary>,
    /// Relationships.
    pub relationships: Vec<Relationship>,
    /// Notes.
    pub notes: Vec<Note>,
    /// JSON tables.
    pub json_tables: Vec<JsonTable>,
    /// In first-definition order.
    pub class_defs: Vec<ClassDef>,
    /// The last `direction`, `LR` by default (`TD` is `TB`).
    pub direction: String,
    /// The last `accTitle`, trimmed.
    pub acc_title: String,
    /// The last `accDescr`, trimmed.
    pub acc_descr: String,
    /// The front-matter `title`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Whether a `style`, `classDef` or `class` statement parsed (text output drops them).
    #[serde(skip)]
    pub has_style: bool,
    /// Whether an `accTitle` or `accDescr` statement parsed.
    #[serde(skip)]
    pub has_acc: bool,
}
