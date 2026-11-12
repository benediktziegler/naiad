// Ported from @mermaid-js/diagram-block 13.0.0-alpha.1, `src/generated/config-defaults.ts`,
// `src/codes.ts` and `blockPadding` of `src/layout/layout.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `block` config section. It keeps the values as given, so front matter and
//! `%%{init}%%` round-trip, and [`BlockConfig::padding`] reads `padding` as upstream does.

use naiad_core::jsnum;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `block.padding` that is not a finite number of 0 or more, or over 1,000.
pub const BLOCK_CONFIG_INVALID: &str = "BLOCK_CONFIG_INVALID";

/// The default padding between cells.
pub const DEFAULT_PADDING: f64 = 8.0;
/// The largest padding laid out.
pub const MAX_PADDING: f64 = 1000.0;

/// The `block` config section as given; unset keys take upstream's defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BlockConfig {
    /// Scale the SVG to its container; only `false` turns it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// The space between cells and around a composite's grid (8).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<Value>,
}

/// A config value as upstream's messages show it.
fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => format!("\"{s}\""),
        Value::Number(n) => n.as_f64().map_or_else(|| n.to_string(), jsnum::to_string),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

impl BlockConfig {
    /// Whether the SVG scales to its container.
    pub fn use_max_width(&self) -> bool {
        self.use_max_width != Some(Value::Bool(false))
    }

    /// The padding laid out, and the warning when the given one cannot be used.
    pub fn padding(&self) -> (f64, Option<String>) {
        let Some(p) = &self.padding else {
            return (DEFAULT_PADDING, None);
        };
        match p.as_f64().filter(|_| p.is_number()) {
            Some(v) if v.is_finite() && v >= 0.0 => {
                if v > MAX_PADDING {
                    (
                        MAX_PADDING,
                        Some(format!(
                            "block.padding is {}, over 1000; using 1000",
                            jsnum::to_string(v)
                        )),
                    )
                } else {
                    (v, None)
                }
            }
            _ => (
                DEFAULT_PADDING,
                Some(format!(
                    "block.padding is {}, not a finite number of 0 or more; using 8",
                    shown(p)
                )),
            ),
        }
    }
}
