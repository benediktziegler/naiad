// Ported from @mermaid-js/diagram-eventmodeling 13.0.0-alpha.1, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The event model: frames in source order, the entities, data blocks, notes and
//! given/when/then blocks, and the title and accessibility texts.

use serde::Serialize;

/// Data shown in a box: text, and the type written between backticks.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Data {
    /// The text, dedented and trimmed.
    pub text: String,
    /// The data type (`json`, `md`, …), when written.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub data_type: Option<String>,
}

/// A time frame (`tf`) or reset frame (`rf`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    /// The frame id (`01`).
    pub id: String,
    /// A reset frame: no relation is inferred into it.
    pub reset: bool,
    /// The kind's short form: `ui`, `pcr`, `cmd`, `rmo` or `evt`.
    pub kind: &'static str,
    /// The kind as written (`command`, `cmd`, …).
    pub keyword: String,
    /// The qualified name (`Cart.AddItem`).
    pub name: String,
    /// The source frame ids of its `->>`s, as written.
    pub sources: Vec<String>,
    /// The AST id of each `->>`.
    pub source_ast_ids: Vec<String>,
    /// The `[[name]]` data reference.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_ref: Option<String>,
    /// The inline data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Data>,
    /// `frame:<id>`.
    pub ast_id: String,
}

/// An `entity` declaration.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entity {
    /// The qualified name.
    pub name: String,
    /// The AST id.
    pub ast_id: String,
}

/// A `data` block.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataBlock {
    /// Its name.
    pub name: String,
    /// Its data.
    pub data: Data,
    /// The AST id.
    pub ast_id: String,
}

/// A `note` on a frame.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    /// The frame id.
    pub frame: String,
    /// Its data.
    pub data: Data,
    /// The AST id.
    pub ast_id: String,
}

/// One step of a given/when/then block.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    /// The kind's short form.
    pub kind: &'static str,
    /// The kind as written.
    pub keyword: String,
    /// The entity name.
    pub name: String,
}

/// A `gwt` block on a frame.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gwt {
    /// The frame id.
    pub frame: String,
    /// The `given` steps.
    pub given: Vec<Step>,
    /// The `when` steps.
    pub when: Vec<Step>,
    /// The `then` steps.
    pub then: Vec<Step>,
    /// The AST id.
    pub ast_id: String,
}

/// A parsed event model.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventModel {
    /// Frames, in source order.
    pub frames: Vec<Frame>,
    /// Entities.
    pub entities: Vec<Entity>,
    /// Data blocks.
    pub data_blocks: Vec<DataBlock>,
    /// Notes.
    pub notes: Vec<Note>,
    /// Given/when/then blocks.
    pub gwts: Vec<Gwt>,
    /// The in-text title if non-empty, else the front matter's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The in-text title's AST id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_ast_id: Option<String>,
    /// `accTitle`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
    /// The codes of the `EVENTMODELING_*` warnings.
    pub warnings: Vec<String>,
}

impl EventModel {
    /// The model as upstream's JSON (warnings as their codes), for comparing with fixtures.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_default()
    }
}
