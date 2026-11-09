// Ported from mermaid 12.3.0, `src/diagrams/info/infoDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parse model of an info diagram.

/// The version Mermaid 12's info diagram draws (`DEFAULT_INFO_DB.version`): naiad ports
/// Mermaid 12.3.0's diagram, so it draws that release's version.
pub const VERSION: &str = "12.3.0";

/// An info diagram. Mermaid 12 keeps nothing from the source: `showInfo`, titles and
/// accessibility texts are read and dropped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InfoModel {
    /// Whether the source says `showInfo` (read, not used, as in Mermaid 12).
    pub show_info: bool,
}

impl InfoModel {
    /// The version the diagram draws (`getVersion`).
    pub fn version(&self) -> &'static str {
        VERSION
    }
}
