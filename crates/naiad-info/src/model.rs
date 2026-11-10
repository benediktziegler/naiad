// Ported from @mermaid-js/diagram-info 13.0.0-alpha.1, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parse model of an info diagram.

use serde::Serialize;

/// An info diagram. v12's DB read none of the values; v13 keeps the accessibility texts for
/// the SVG's title and description.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InfoModel {
    /// Whether the source says `showInfo` (read, not drawn).
    pub show_info: bool,
    /// The in-text `title` if non-empty, else the front matter's (drawn nowhere).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The `accTitle`, or empty.
    pub acc_title: String,
    /// The `accDescr`, or empty.
    pub acc_descr: String,
}
