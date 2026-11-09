// Ported from @mermaid-js/diagram-journey 13.0.0-alpha.1, `src/model.ts` and the model
// builder in `src/parser/parser.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The journey model, as v12's DB held it.

use serde::{Serialize, Serializer};

/// A parsed user journey.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JourneyModel {
    /// Section lines in source order, repeats included.
    pub sections: Vec<Section>,
    /// Tasks in source order.
    pub tasks: Vec<Task>,
    /// Actors, unique and sorted by UTF-16 code unit.
    pub actors: Vec<String>,
    /// The last `title`, else the front-matter title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
}

/// A `section` line.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Section {
    /// AST id, such as `s:Work`.
    pub ast: String,
    /// The name as written after `section `.
    pub name: String,
}

/// A task.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    /// AST id, such as `t`.
    pub ast: String,
    /// The name as written.
    pub name: String,
    /// The score as JavaScript's `Number` reads it (`NaN` when it is not a number).
    #[serde(serialize_with = "js_number")]
    pub score: f64,
    /// The actors as written, trimmed (`''` included).
    pub people: Vec<String>,
    /// The AST ids of the named actors' mentions.
    pub mentions: Vec<String>,
    /// The name of the section it is under, or `''`.
    pub section: String,
    /// The index of the section line it is under.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section_index: Option<usize>,
}

/// A number as `JSON.stringify` writes it: `null` when it is not finite.
fn js_number<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    if v.is_finite() {
        s.serialize_f64(*v)
    } else {
        s.serialize_none()
    }
}
