// Ported from mermaid 12.3.0, the `block` section of `src/schemas/config.schema.yaml` (its
// defaults) as `src/diagrams/block/` reads it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `block` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest padding naiad lays out with (Mermaid 12 has no limit).
pub const MAX_PADDING: f64 = 1_000.0;

/// The `block` config section, with Mermaid 12's defaults. Read leniently: `null` or a value
/// of the wrong type means the default (with a `BLOCK_CONFIG_IGNORED` warning for a wrong
/// type); the padding must be finite, at least 0 and at most [`MAX_PADDING`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct BlockConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The space between blocks, and inside them around their labels (8).
    pub padding: f64,
    /// The edge curve. v12 reads it from the `flowchart` section (`flowchart.curve`); the
    /// facade copies it here when it is built with the `flowchart` feature. Every curve of
    /// v12's `insertEdge` is drawn; unset or unknown, edges are `basis` B-splines.
    #[serde(skip)]
    pub curve: Option<String>,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for BlockConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`BlockConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    padding: Option<Value>,
}

impl From<RawConfig> for BlockConfig {
    fn from(r: RawConfig) -> Self {
        let mut refused = Vec::new();
        let use_max_width = match r.use_max_width {
            None | Some(Value::Null) => true,
            Some(Value::Bool(b)) => b,
            Some(_) => {
                refused.push("block.useMaxWidth".to_owned());
                true
            }
        };
        let padding = match r.padding {
            None | Some(Value::Null) => 8.0,
            Some(Value::Number(n)) => match n.as_f64() {
                Some(x) if x.is_finite() && (0.0..=MAX_PADDING).contains(&x) => x,
                _ => {
                    refused.push("block.padding".to_owned());
                    8.0
                }
            },
            Some(_) => {
                refused.push("block.padding".to_owned());
                8.0
            }
        };
        Self {
            use_max_width,
            padding,
            curve: None,
            refused,
        }
    }
}

impl BlockConfig {
    /// The edge curve, as v12's `insertEdge` picks it from `flowchart.curve`.
    pub fn curve(&self) -> naiad_core::v12::curve::Curve {
        naiad_core::v12::curve::Curve::from_name(self.curve.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: BlockConfig = serde_json::from_value(serde_json::json!({
            "useMaxWidth": "no",
            "padding": -1,
        }))
        .unwrap();
        assert!(c.use_max_width);
        assert_eq!(c.padding, 8.0);
        assert_eq!(c.refused, ["block.useMaxWidth", "block.padding"]);
        let c: BlockConfig =
            serde_json::from_value(serde_json::json!({"padding": 3, "useMaxWidth": null})).unwrap();
        assert_eq!(c.padding, 3.0);
        assert!(c.refused.is_empty());
    }

    #[test]
    fn round_trips() {
        let c = BlockConfig {
            padding: 12.5,
            use_max_width: false,
            ..BlockConfig::default()
        };
        let back: BlockConfig = serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
