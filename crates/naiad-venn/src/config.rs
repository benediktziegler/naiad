// Ported from mermaid 12.3.0, the `venn` section of `src/schemas/config.schema.yaml` (its
// defaults) as `src/diagrams/venn/vennRenderer.ts` reads it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `venn` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest width, height and padding naiad draws (Mermaid 12 has no limit).
pub const MAX_SIZE: f64 = 10_000.0;

/// The `venn` config section, with Mermaid 12's defaults. Read leniently: `null` or a value
/// of the wrong type means the default (with a `VENN_CONFIG_IGNORED` warning for a wrong
/// type). The width and height must be finite, more than 0 and at most [`MAX_SIZE`]; the
/// padding at least 0 and at most [`MAX_SIZE`]. Other keys of the section (`theme`, `look`,
/// …) are not read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct VennConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The drawing's width (800).
    pub width: f64,
    /// The drawing's height (450).
    pub height: f64,
    /// The space the layout of the text nodes leaves around the circles (8; the circles
    /// themselves keep venn.js's own 15).
    pub padding: f64,
    /// Outline the text nodes' areas and cells.
    pub use_debug_layout: bool,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for VennConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`VennConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    width: Option<Value>,
    height: Option<Value>,
    padding: Option<Value>,
    use_debug_layout: Option<Value>,
}

fn flag(v: Option<Value>, default: bool, key: &str, refused: &mut Vec<String>) -> bool {
    match v {
        None | Some(Value::Null) => default,
        Some(Value::Bool(b)) => b,
        Some(_) => {
            refused.push(format!("venn.{key}"));
            default
        }
    }
}

fn number(v: Option<Value>, default: f64, key: &str, zero: bool, refused: &mut Vec<String>) -> f64 {
    match v {
        None | Some(Value::Null) => default,
        Some(Value::Number(n))
            if n.as_f64().is_some_and(|x| {
                x.is_finite() && x <= MAX_SIZE && (x > 0.0 || (zero && x == 0.0))
            }) =>
        {
            n.as_f64().unwrap_or(default)
        }
        Some(_) => {
            refused.push(format!("venn.{key}"));
            default
        }
    }
}

impl From<RawConfig> for VennConfig {
    fn from(r: RawConfig) -> Self {
        let mut refused = Vec::new();
        let use_max_width = flag(r.use_max_width, true, "useMaxWidth", &mut refused);
        let width = number(r.width, 800.0, "width", false, &mut refused);
        let height = number(r.height, 450.0, "height", false, &mut refused);
        let padding = number(r.padding, 8.0, "padding", true, &mut refused);
        let use_debug_layout = flag(r.use_debug_layout, false, "useDebugLayout", &mut refused);
        Self {
            use_max_width,
            width,
            height,
            padding,
            use_debug_layout,
            refused,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: VennConfig = serde_json::from_value(serde_json::json!({
            "useMaxWidth": "no",
            "width": -1,
            "height": 300,
            "padding": 0,
            "useDebugLayout": true,
            "theme": "dark",
        }))
        .unwrap();
        assert!(c.use_max_width);
        assert_eq!((c.width, c.height, c.padding), (800.0, 300.0, 0.0));
        assert!(c.use_debug_layout);
        assert_eq!(c.refused, ["venn.useMaxWidth", "venn.width"]);
        let c: VennConfig = serde_json::from_value(serde_json::json!({"width": null})).unwrap();
        assert_eq!(c, VennConfig::default());
    }
}
