// Ported from @mermaid-js/diagram-er 13.0.0: the `er` config keys that
// `src/layout/prepare.ts` and `src/render/render.ts` read, and `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `er` config section.

use naiad_core::config::ConfigLength;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `er` config section, read as upstream reads it. A missing key or a JSON `null` takes
/// upstream's default. Lengths are numbers or numeric strings (`"12"`) from 0 up to 10000;
/// any other length draws with the default and warns (`ER_CONFIG_IGNORED`,
/// [`ConfigLength`]). Upstream's other `er` keys (v12's, which it no longer reads) are not
/// kept: the facade reports them as `OPTION_UNKNOWN` warnings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct ErConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The margin around the drawing, in px (default 20).
    pub diagram_padding: ConfigLength,
    /// The least width of an entity without attributes, in px (default 100).
    pub min_entity_width: ConfigLength,
    /// Room around the text of every table cell, in px (default 15).
    pub entity_padding: ConfigLength,
    /// Space between entities across the flow, in px (default 140; in px, unset, the default
    /// and an invalid value draw v12's gap of 40).
    pub node_spacing: ConfigLength,
    /// Space between ranks along the flow, in px (default 80).
    pub rank_spacing: ConfigLength,
    /// Where the name of an entity without attributes wraps, in px (default 120).
    pub wrapping_width: ConfigLength,
    /// The room between the front-matter title's baseline and the drawing, in px (25 when
    /// unset).
    pub title_top_margin: Option<f64>,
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
    wrapping_width: Option<Value>,
    title_top_margin: Option<Value>,
}

/// Upstream's `configDefaults` for the `er` section's px sizes.
pub(crate) mod defaults {
    pub const DIAGRAM_PADDING: f64 = 20.0;
    pub const MIN_ENTITY_WIDTH: f64 = 100.0;
    pub const ENTITY_PADDING: f64 = 15.0;
    pub const NODE_SPACING: f64 = 140.0;
    /// The px gap between entities on a rank when `nodeSpacing` is not set: what v12 drew (D921).
    pub const V12_NODE_GAP: f64 = 40.0;
    pub const RANK_SPACING: f64 = 80.0;
    pub const WRAPPING_WIDTH: f64 = 120.0;
}

impl From<RawConfig> for ErConfig {
    fn from(r: RawConfig) -> Self {
        Self {
            use_max_width: !matches!(r.use_max_width, Some(Value::Bool(false))),
            diagram_padding: ConfigLength::from_value(r.diagram_padding),
            min_entity_width: ConfigLength::from_value(r.min_entity_width),
            entity_padding: ConfigLength::from_value(r.entity_padding),
            node_spacing: ConfigLength::from_value(r.node_spacing),
            rank_spacing: ConfigLength::from_value(r.rank_spacing),
            wrapping_width: ConfigLength::from_value(r.wrapping_width),
            title_top_margin: r.title_top_margin.as_ref().and_then(Value::as_f64),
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
        assert_eq!(c.node_spacing, ConfigLength::Refused((-1).into()));
        assert_eq!(c.rank_spacing, ConfigLength::Px(40.0));
        let again: ErConfig = serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(again, c);
    }
}
