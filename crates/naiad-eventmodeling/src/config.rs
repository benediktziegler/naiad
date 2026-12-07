// Ported from @mermaid-js/diagram-eventmodeling 13.0.0-alpha.1, `src/config.ts` and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `eventmodeling` config section. It keeps the values as given (so front matter and
//! `%%{init}%%` round-trip), and reads them as upstream does: an invalid `padding` or
//! `useMaxWidth` is replaced by its default with one `EVENTMODELING_CONFIG_INVALID` warning.

use naiad_core::jsnum::{json_stringify, parse_number};
use naiad_core::preprocess::js_trim;
use naiad_core::{Diagnostic, Range};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// An `eventmodeling.padding` or `useMaxWidth` that is replaced by its default.
pub const EVENTMODELING_CONFIG_INVALID: &str = "EVENTMODELING_CONFIG_INVALID";

/// The default `padding`.
pub const DEFAULT_PADDING: f64 = 30.0;

/// The padding must stay finite times this, so no sum of the bounds overflows.
const PADDING_HEADROOM: f64 = 4.0;

/// The `eventmodeling` config section as given; unset keys take upstream's defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EventModelingConfig {
    /// Scale the SVG to its container (true).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// The margin around the content (30 px).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<Value>,
    /// In the schema (32), read by nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_height: Option<Value>,
    /// The curve every relation but a self relation is drawn with; unset, the root `curve`
    /// applies, and unset too the relations keep v12's straight segments (D760).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve: Option<Value>,
}

impl EventModelingConfig {
    /// The `curve` name as written: a value that is not a string reads as an unknown name.
    pub fn curve_name(&self) -> Option<&str> {
        match &self.curve {
            Some(Value::String(s)) => Some(s),
            Some(_) => Some(""),
            None => None,
        }
    }

    /// `padding`, checked: a number (or a string that reads as one) of 0 or more that keeps
    /// the diagram finite, else the default with a warning.
    pub fn padding(&self, warn: &mut Vec<Diagnostic>) -> f64 {
        let Some(given) = &self.padding else {
            return DEFAULT_PADDING;
        };
        let n = match given {
            Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
            Value::String(s) if !js_trim(s).is_empty() => parse_number(s),
            _ => f64::NAN,
        };
        if n >= 0.0 && (n * PADDING_HEADROOM).is_finite() {
            return n;
        }
        warn.push(Diagnostic::warning(
            EVENTMODELING_CONFIG_INVALID,
            format!(
                "Ignored eventmodeling.padding: {} is not a number of 0 or more that keeps the diagram finite; using 30",
                json_stringify(given)
            ),
            Range::default(),
        ));
        DEFAULT_PADDING
    }

    /// `useMaxWidth`: a boolean as given; anything else is true with a warning.
    pub fn use_max_width(&self, warn: &mut Vec<Diagnostic>) -> bool {
        match &self.use_max_width {
            None => true,
            Some(Value::Bool(b)) => *b,
            Some(given) => {
                warn.push(Diagnostic::warning(
                    EVENTMODELING_CONFIG_INVALID,
                    format!(
                        "Ignored eventmodeling.useMaxWidth: {} is not true or false; using true",
                        json_stringify(given)
                    ),
                    Range::default(),
                ));
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_leniently() {
        let c: EventModelingConfig =
            serde_json::from_value(json!({"padding": " 12 ", "useMaxWidth": "no"})).unwrap();
        let mut w = Vec::new();
        assert_eq!(c.padding(&mut w), 12.0);
        assert!(c.use_max_width(&mut w));
        assert_eq!(w.len(), 1);
        let c: EventModelingConfig =
            serde_json::from_value(json!({"padding": 1e308, "useMaxWidth": false})).unwrap();
        assert_eq!(c.padding(&mut w), 30.0);
        assert!(!c.use_max_width(&mut w));
        assert_eq!(
            w[1].message,
            "Ignored eventmodeling.padding: 1e+308 is not a number of 0 or more that keeps the diagram finite; using 30"
        );
    }
}
