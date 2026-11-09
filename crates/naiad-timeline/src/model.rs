// Ported from @mermaid-js/diagram-timeline 13.0.0-alpha.1, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The timeline model: what the parser reads, as v12's DB kept it (text raw and untrimmed).

use serde::Serialize;

/// `timeline LR` (and a bare `timeline`) or `timeline TD`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub enum Direction {
    /// Left to right.
    #[default]
    LR,
    /// Top down.
    TD,
}

/// A `section` line.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Section {
    /// `sec:<n>`.
    pub ast: String,
    /// The name as written after `section `, untrimmed.
    pub text: String,
}

/// An event of a period.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Event {
    /// `ev:<p>.<k>`.
    pub ast: String,
    /// The text after `: `, untrimmed.
    pub text: String,
}

/// A time period.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Period {
    /// `per:<n>`.
    pub ast: String,
    /// The period as written, untrimmed.
    pub text: String,
    /// The section it follows; `None` before the first section.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<usize>,
    /// Its events, in source order.
    pub events: Vec<Event>,
}

/// A parsed timeline.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineModel {
    /// The direction.
    pub direction: Direction,
    /// The title: the last non-blank in-text one, else the front matter's, else a blank one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `accTitle`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
    /// Sections in source order; names may repeat.
    pub sections: Vec<Section>,
    /// Periods in source order.
    pub periods: Vec<Period>,
}
