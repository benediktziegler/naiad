// Ported from @mermaid-js/diagram-ishikawa 13.0.0-alpha.1, `src/config.ts` and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `ishikawa` config section. It keeps the values as given (so front matter and
//! `%%{init}%%` round-trip) and reads them as upstream does: a value it cannot use means the
//! default, without a warning.

use naiad_core::jsnum;
use naiad_core::preprocess::js_trim;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The default `diagramPadding`, px.
pub const DIAGRAM_PADDING: f64 = 20.0;

/// The `ishikawa` config section as given; unset keys take upstream's defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IshikawaConfig {
    /// Scale the SVG to its container (true); a value that is not a boolean is the default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// The space around the drawing (20 px): a finite number or numeric string, at least 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagram_padding: Option<Value>,
}

/// A finite number, or a string that reads as one.
fn config_number(value: Option<&Value>) -> Option<f64> {
    let n = match value? {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) if !js_trim(s).is_empty() => jsnum::parse_number(s),
        _ => return None,
    };
    n.is_finite().then_some(n)
}

impl IshikawaConfig {
    /// Whether the SVG scales to its container.
    pub fn use_max_width(&self) -> bool {
        match &self.use_max_width {
            Some(Value::Bool(b)) => *b,
            _ => true,
        }
    }

    /// The padding around the drawing, px.
    pub fn diagram_padding(&self) -> f64 {
        match config_number(self.diagram_padding.as_ref()) {
            Some(p) if p >= 0.0 => p,
            _ => DIAGRAM_PADDING,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(v: Value) -> IshikawaConfig {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn reads_as_upstream() {
        let c = config(serde_json::json!({"useMaxWidth": "no", "diagramPadding": -1}));
        assert!(c.use_max_width());
        assert_eq!(c.diagram_padding(), 20.0);
        let c = config(serde_json::json!({"useMaxWidth": false, "diagramPadding": " 0x10 "}));
        assert!(!c.use_max_width());
        assert_eq!(c.diagram_padding(), 16.0);
        assert_eq!(
            config(serde_json::json!({"diagramPadding": "  "})).diagram_padding(),
            20.0
        );
        assert_eq!(
            config(serde_json::json!({"diagramPadding": "Infinity"})).diagram_padding(),
            20.0
        );
        assert_eq!(
            config(serde_json::json!({"diagramPadding": 0})).diagram_padding(),
            0.0
        );
    }

    #[test]
    fn round_trips() {
        let c = config(serde_json::json!({"diagramPadding": "5", "useMaxWidth": 1}));
        let back: IshikawaConfig =
            serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
