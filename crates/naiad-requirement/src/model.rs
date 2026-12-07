// Ported from @mermaid-js/diagram-requirement 13.0.0-alpha.1, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The requirement diagram model: v12's DB contents after the parse.

use serde::Serialize;

/// What a box holds besides its name: a requirement's fields or an element's.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "is")]
pub enum BoxFields {
    /// A requirement of one of the six kinds.
    #[serde(rename_all = "camelCase")]
    Requirement {
        /// `Requirement`, `Functional Requirement`, …, `Design Constraint`.
        kind: String,
        /// The `id` field.
        requirement_id: String,
        /// The `text` field.
        text: String,
        /// `Low`, `Medium`, `High` or empty.
        risk: String,
        /// `Analysis`, `Demonstration`, `Inspection`, `Test` or empty.
        verify_method: String,
    },
    /// An element.
    #[serde(rename_all = "camelCase")]
    Element {
        /// The `type` field.
        #[serde(rename = "type")]
        ty: String,
        /// The `docref` field.
        doc_ref: String,
    },
}

/// A drawn text of a box that may be a markdown string: its name or a written field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MarkdownField {
    /// The box's name.
    Name,
    /// The `id` field.
    RequirementId,
    /// The `text` field.
    Text,
    /// The `type` field.
    Type,
    /// The `docref` field.
    DocRef,
}

/// A requirement or an element.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReqBox {
    /// Its AST id (`requirement:<name>`, `element:<name>`), also its layout id.
    pub ast: String,
    /// Its name.
    pub name: String,
    /// `default` and the classes it has, in the order given.
    pub classes: Vec<String>,
    /// Its style declarations, in the order copied.
    pub styles: Vec<String>,
    /// Its palette slot: requirements first, then elements.
    pub slot: usize,
    /// Its fields.
    #[serde(flatten)]
    pub fields: BoxFields,
    /// The texts written as a markdown string (`"`…`"`), in field order: the parser drops the
    /// quotes, so such a text keeps its backticks, as v12 stored it, and only this mark says it
    /// is markdown. Empty when there is none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub markdown: Vec<MarkdownField>,
}

impl ReqBox {
    /// Whether it is an element.
    pub fn is_element(&self) -> bool {
        matches!(self.fields, BoxFields::Element { .. })
    }
}

/// A relation between two boxes.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Relation {
    /// Its AST id (`relation:<src>-><dst>`).
    pub ast: String,
    /// `contains`, `copies`, `derives`, `satisfies`, `verifies`, `refines` or `traces`.
    pub kind: String,
    /// The source name.
    pub src: String,
    /// The target name.
    pub dst: String,
    /// The AST id of the source box, when one has that name.
    pub from: Option<String>,
    /// The AST id of the target box, when one has that name.
    pub to: Option<String>,
}

/// A `classDef`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequirementClass {
    /// The class name.
    pub name: String,
    /// Its styles, as written.
    pub styles: Vec<String>,
    /// The label forms of its colour styles.
    pub text_styles: Vec<String>,
}

/// A requirement diagram.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequirementModel {
    /// Requirements, first definitions in source order.
    pub requirements: Vec<ReqBox>,
    /// Elements, first definitions in source order.
    pub elements: Vec<ReqBox>,
    /// Relations in source order, whatever their ends name.
    pub relations: Vec<Relation>,
    /// Classes in definition order.
    pub classes: Vec<RequirementClass>,
    /// `TB`, `BT`, `LR` or `RL`.
    pub direction: String,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// The front-matter title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The style-copy limit's message when the parse passed it.
    #[serde(skip)]
    pub style_copies: Option<String>,
    /// Whether the text has `style`, `classDef` or `class` statements.
    #[serde(skip)]
    pub has_style: bool,
    /// Whether the text has `accTitle` or `accDescr` statements.
    #[serde(skip)]
    pub has_acc: bool,
}
