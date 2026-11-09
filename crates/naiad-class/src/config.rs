// Ported from @mermaid-js/diagram-class 13.0.0-alpha.1: the `class` config keys that
// `src/layout/prepare.ts` and `src/render/render.ts` read, and `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `class` config section.

use naiad_core::jsnum;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `class` config section, read as upstream reads it: numbers may be written as strings
/// (read with `parseFloat`), numbers outside 0–10000 are ignored, a JSON `null` is a missing
/// key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct ClassConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// Room around each part of a class box, notes and namespaces, in px. Unset, class boxes
    /// get 12, notes 6 and namespaces 16, as in v12.
    pub padding: Option<f64>,
    /// Space between nodes across the flow, in px.
    pub node_spacing: Option<f64>,
    /// Space between ranks along the flow, in px.
    pub rank_spacing: Option<f64>,
    /// The margin around the drawing, in px (8 when unset).
    pub diagram_padding: Option<f64>,
    /// Draw a class without members as its header alone.
    pub hide_empty_members_box: bool,
    /// Nest namespaces written `A.B` inside `A`.
    pub hierarchical_namespaces: bool,
    /// The edge curve. Upstream reads it from the `flowchart` section (`flowchart.curve`), as
    /// v12 did; the facade copies it here when it is built with the `flowchart` feature.
    /// Unset, edges are `rounded`.
    #[serde(skip)]
    pub curve: Option<String>,
}

impl Default for ClassConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`ClassConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    padding: Option<Value>,
    node_spacing: Option<Value>,
    rank_spacing: Option<Value>,
    diagram_padding: Option<Value>,
    hide_empty_members_box: Option<Value>,
    hierarchical_namespaces: Option<Value>,
}

/// Upstream's `num`: a number or a string read with `parseFloat`, kept when `0 <= n < 10000`.
fn number(v: Option<Value>) -> Option<f64> {
    let n = match v? {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => jsnum::parse_float(&s),
        _ => return None,
    };
    (0.0..1e4).contains(&n).then_some(n)
}

impl From<RawConfig> for ClassConfig {
    fn from(r: RawConfig) -> Self {
        Self {
            use_max_width: !matches!(r.use_max_width, Some(Value::Bool(false))),
            padding: number(r.padding),
            node_spacing: number(r.node_spacing),
            rank_spacing: number(r.rank_spacing),
            diagram_padding: number(r.diagram_padding),
            hide_empty_members_box: matches!(r.hide_empty_members_box, Some(Value::Bool(true))),
            hierarchical_namespaces: !matches!(r.hierarchical_namespaces, Some(Value::Bool(false))),
            curve: None,
        }
    }
}
