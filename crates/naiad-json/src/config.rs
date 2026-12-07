// Ported from @mermaid-js/diagram-json 13.0.0-beta.5, `src/generated/config-defaults.ts` and the
// reads of `ctx.config.json` in `src/layout/layout.ts`, `src/layout/boxes.ts` and
// `src/render/render.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `json` config section. It keeps the values as given (so front matter and `%%{init}%%`
//! round-trip) and reads them as upstream's JavaScript does, without a warning: a number in
//! arithmetic and comparisons, a flag only by `=== false`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `json` config section as given; unset keys take upstream's defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct JsonConfig {
    /// The widest a value's text runs before it wraps (300 px).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_value_width: Option<Value>,
    /// The deepest box drawn open; deeper ones fold (none).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collapse_depth: Option<Value>,
    /// Scale the SVG to its container (true; only `false` turns it off).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
}

/// The options the layout and the renderer read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// `json.maxValueWidth` in px (NaN for a value JavaScript reads as none).
    pub max_value_width: f64,
    /// `json.collapseDepth`, when set (NaN for a value JavaScript reads as none).
    pub collapse_depth: Option<f64>,
    /// `width="100%"` and a `max-width`.
    pub use_max_width: bool,
}

/// JavaScript's `Number(v)` for a config value.
fn to_number(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => naiad_core::jsnum::parse_number(s),
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Null => 0.0,
        Value::Array(a) if a.is_empty() => 0.0,
        Value::Array(a) if a.len() == 1 => match &a[0] {
            // `Number([x])` reads `String(x)`: `"true"` is NaN, `""` is 0.
            Value::Array(_) | Value::Object(_) | Value::Bool(_) => f64::NAN,
            Value::Null => 0.0,
            v => to_number(v),
        },
        _ => f64::NAN,
    }
}

impl JsonConfig {
    /// The options, read as upstream reads them.
    pub fn options(&self) -> Options {
        Options {
            // `json.maxValueWidth ?? 300`.
            max_value_width: match &self.max_value_width {
                None | Some(Value::Null) => 300.0,
                Some(v) => to_number(v),
            },
            // `f.depth ?? Infinity` in each comparison.
            collapse_depth: match &self.collapse_depth {
                None | Some(Value::Null) => None,
                Some(v) => Some(to_number(v)),
            },
            use_max_width: !matches!(self.use_max_width, Some(Value::Bool(false))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_like_javascript() {
        let o = JsonConfig::default().options();
        assert_eq!(o.max_value_width, 300.0);
        assert_eq!(o.collapse_depth, None);
        assert!(o.use_max_width);
        let c: JsonConfig = serde_json::from_value(serde_json::json!({
            "maxValueWidth": "120",
            "collapseDepth": true,
            "useMaxWidth": "no",
        }))
        .unwrap();
        let o = c.options();
        assert_eq!(o.max_value_width, 120.0);
        assert_eq!(o.collapse_depth, Some(1.0));
        assert!(o.use_max_width);
        let c: JsonConfig = serde_json::from_value(serde_json::json!({
            "maxValueWidth": [false],
            "collapseDepth": ["2"],
        }))
        .unwrap();
        let o = c.options();
        assert!(o.max_value_width.is_nan());
        assert_eq!(o.collapse_depth, Some(2.0));
    }
}
