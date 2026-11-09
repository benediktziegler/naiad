// Ported from mermaid 12.3.0, the config keys `src/diagrams/requirement/requirementRenderer.ts`
// reads (from the `state` section) and `src/rendering-util/layout-algorithms/dagre/index.js`
// (`nodesep`, `ranksep`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! What a requirement diagram reads from the config.

use naiad_core::jsnum;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest spacing or margin naiad uses (Mermaid 12 has no limit).
pub const MAX_SPACING: f64 = 10_000.0;

/// The settings of a requirement diagram. Mermaid 12's renderer reads them from the `state`
/// config section (`state.useMaxWidth`, `state.nodeSpacing`, `state.rankSpacing`,
/// `state.titleTopMargin`), so this struct reads those keys, leniently: a missing key, `null`
/// or a value of the wrong type is the default; numbers may be strings (read with
/// `parseFloat`) and are kept when finite, at least 0 and at most [`MAX_SPACING`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct RequirementConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// Space between boxes in a rank, in px (50). 0 means 50, as Mermaid 12 then falls back
    /// to `flowchart.nodeSpacing`.
    pub node_spacing: f64,
    /// Space between ranks, in px (50; half of it between a box and an edge label). 0 means
    /// 50.
    pub rank_spacing: f64,
    /// How far above the drawing the title's baseline is, in px (25).
    pub title_top_margin: f64,
}

impl Default for RequirementConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`RequirementConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    node_spacing: Option<Value>,
    rank_spacing: Option<Value>,
    title_top_margin: Option<Value>,
}

fn number(v: Option<Value>, default: f64) -> f64 {
    let n = match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => jsnum::parse_float(&s),
        _ => return default,
    };
    if n.is_finite() && (0.0..=MAX_SPACING).contains(&n) {
        n
    } else {
        default
    }
}

impl From<RawConfig> for RequirementConfig {
    fn from(r: RawConfig) -> Self {
        Self {
            use_max_width: !matches!(r.use_max_width, Some(Value::Bool(false))),
            node_spacing: number(r.node_spacing, 50.0),
            rank_spacing: number(r.rank_spacing, 50.0),
            title_top_margin: number(r.title_top_margin, 25.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: RequirementConfig = serde_json::from_str(
            r#"{"nodeSpacing": "70px", "rankSpacing": -1, "titleTopMargin": null, "useMaxWidth": false, "x": 1}"#,
        )
        .unwrap();
        assert_eq!(c.node_spacing, 70.0);
        assert_eq!(c.rank_spacing, 50.0);
        assert_eq!(c.title_top_margin, 25.0);
        assert!(!c.use_max_width);
        assert_eq!(RequirementConfig::default().node_spacing, 50.0);
    }
}
