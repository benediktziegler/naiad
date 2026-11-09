// Ported from @mermaid-js/diagram-er 13.0.0-alpha.1: the `er` config keys that
// `src/layout/prepare.ts` and `src/render/render.ts` read, and `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `er` config section.

use naiad_core::jsnum;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `er` config section, read as upstream reads it. A missing key or a JSON `null` takes
/// upstream's default; numbers may be written as strings (read with `parseFloat`), and a value
/// that is not a number from 0 up to 10000 is `None`, where the layout's own length applies.
/// Upstream's other `er` keys (v12's, which it no longer reads) are not kept: the facade
/// reports them as `OPTION_UNKNOWN` warnings. A `None` serializes as `false`, which reads back
/// as `None` (a `null` would read back as the default).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct ErConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The margin around the drawing, in px (default 20).
    #[serde(serialize_with = "none_is_false")]
    pub diagram_padding: Option<f64>,
    /// The least width of an entity without attributes, in px (default 100).
    #[serde(serialize_with = "none_is_false")]
    pub min_entity_width: Option<f64>,
    /// Room around the text of every table cell, in px (default 15).
    #[serde(serialize_with = "none_is_false")]
    pub entity_padding: Option<f64>,
    /// Space between entities across the flow, in px (default 140).
    #[serde(serialize_with = "none_is_false")]
    pub node_spacing: Option<f64>,
    /// Space between ranks along the flow, in px (default 80).
    #[serde(serialize_with = "none_is_false")]
    pub rank_spacing: Option<f64>,
}

/// Writes `None` as `false`, a value [`number`] reads as `None`.
fn none_is_false<S: serde::Serializer>(v: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(n) => s.serialize_f64(*n),
        None => s.serialize_bool(false),
    }
}

impl Default for ErConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`ErConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    diagram_padding: Option<Value>,
    min_entity_width: Option<Value>,
    entity_padding: Option<Value>,
    node_spacing: Option<Value>,
    rank_spacing: Option<Value>,
}

/// Upstream's `configDefaults` for the `er` section's px sizes.
pub(crate) mod defaults {
    pub const DIAGRAM_PADDING: f64 = 20.0;
    pub const MIN_ENTITY_WIDTH: f64 = 100.0;
    pub const ENTITY_PADDING: f64 = 15.0;
    pub const NODE_SPACING: f64 = 140.0;
    pub const RANK_SPACING: f64 = 80.0;
}

/// Upstream's `configNumber` over the resolved config: a missing or `null` key is the
/// section default; a number or a string read with `parseFloat` is kept when `0 <= n < 10000`.
fn number(v: Option<Value>, default: f64) -> Option<f64> {
    let n = match v {
        None | Some(Value::Null) => return Some(default),
        Some(Value::Number(n)) => n.as_f64()?,
        Some(Value::String(s)) => jsnum::parse_float(&s),
        Some(_) => return None,
    };
    (0.0..1e4).contains(&n).then_some(n)
}

impl From<RawConfig> for ErConfig {
    fn from(r: RawConfig) -> Self {
        Self {
            use_max_width: !matches!(r.use_max_width, Some(Value::Bool(false))),
            diagram_padding: number(r.diagram_padding, defaults::DIAGRAM_PADDING),
            min_entity_width: number(r.min_entity_width, defaults::MIN_ENTITY_WIDTH),
            entity_padding: number(r.entity_padding, defaults::ENTITY_PADDING),
            node_spacing: number(r.node_spacing, defaults::NODE_SPACING),
            rank_spacing: number(r.rank_spacing, defaults::RANK_SPACING),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let c: ErConfig =
            serde_json::from_str(r#"{"nodeSpacing":-1,"rankSpacing":"40","useMaxWidth":false}"#)
                .unwrap();
        assert_eq!(c.node_spacing, None);
        assert_eq!(c.rank_spacing, Some(40.0));
        let again: ErConfig = serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(again, c);
    }
}
