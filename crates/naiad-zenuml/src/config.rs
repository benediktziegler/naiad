// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/generated/config-defaults.ts` and
// the config reads of `src/layout/metrics.ts` and `src/render/render.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `zenuml` config section. It keeps the values as given, so front matter and directives
//! round-trip; the reads below take what upstream takes and fall back to the defaults.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `zenuml` config section as given; unset keys take upstream's defaults
/// (`useMaxWidth` true, `mirrorActors` false, `actorMargin` 20, `showSequenceNumbers` true).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ZenumlConfig {
    /// Scale the SVG to its container; only `false` turns it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// The space between two participants' columns, in px (20).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_margin: Option<Value>,
    /// Draw each participant again under its lifeline (`true` only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mirror_actors: Option<Value>,
    /// Number the messages (on unless set to something other than `true`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_sequence_numbers: Option<Value>,
}

impl ZenumlConfig {
    /// `useMaxWidth !== false`.
    pub fn use_max_width(&self) -> bool {
        self.use_max_width != Some(Value::Bool(false))
    }

    /// `mirrorActors === true`.
    pub fn mirror_actors(&self) -> bool {
        self.mirror_actors == Some(Value::Bool(true))
    }

    /// `showSequenceNumbers === true`, with the default `true` when unset.
    pub fn show_sequence_numbers(&self) -> bool {
        self.show_sequence_numbers
            .as_ref()
            .is_none_or(|v| *v == Value::Bool(true))
    }
}
