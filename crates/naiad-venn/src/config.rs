// Ported from @mermaid-js/diagram-venn 13.0.0-alpha.2, `src/config.ts` and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `venn` config section. It keeps the values as given (so front matter and `%%{init}%%`
//! round-trip), and reads them as upstream does, without a warning: a length is a number, or
//! a numeric string as its number, at least the schema's minimum, else its default; a flag is a
//! boolean, else its default.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `venn` config section as given; unset keys take upstream's defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VennConfig {
    /// Scale the SVG to its container (true; only `false` turns it off).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// v12's per-diagram theme (`redux-color`); not read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<Value>,
    /// The canvas width (800 px).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<Value>,
    /// The canvas height (450 px).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<Value>,
    /// The margin the circles are laid out within (15 px).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<Value>,
    /// Outline the text nodes' areas and cells (false).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_debug_layout: Option<Value>,
}

/// The options the layout reads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// The canvas width.
    pub width: f64,
    /// The canvas height.
    pub height: f64,
    /// The margin of the solve.
    pub padding: f64,
    /// Draw the debug shapes.
    pub use_debug_layout: bool,
    /// `width="100%"` and a `max-width`.
    pub use_max_width: bool,
}

/// A finite number, or a string that reads as one.
fn config_number(v: Option<&Value>) -> Option<f64> {
    let n = match v? {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) if !naiad_core::preprocess::js_trim(s).is_empty() => {
            naiad_core::jsnum::parse_number(s)
        }
        _ => return None,
    };
    n.is_finite().then_some(n)
}

impl VennConfig {
    /// The layout's options.
    pub fn options(&self) -> Options {
        let length = |v: &Option<Value>, min: f64, default: f64| {
            config_number(v.as_ref())
                .filter(|&n| n >= min)
                .unwrap_or(default)
        };
        Options {
            width: length(&self.width, 1.0, 800.0),
            height: length(&self.height, 1.0, 450.0),
            padding: length(&self.padding, 0.0, 15.0),
            use_debug_layout: matches!(self.use_debug_layout, Some(Value::Bool(true))),
            use_max_width: !matches!(self.use_max_width, Some(Value::Bool(false))),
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
            "width": "300",
            "height": 0,
            "padding": -1,
            "useDebugLayout": "yes",
        }))
        .unwrap();
        let o = c.options();
        assert!(o.use_max_width);
        assert_eq!((o.width, o.height, o.padding), (300.0, 450.0, 15.0));
        assert!(!o.use_debug_layout);
        let c: VennConfig = serde_json::from_value(serde_json::json!({"width": " "})).unwrap();
        assert_eq!(c.options().width, 800.0);
    }
}
