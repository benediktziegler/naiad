// Ported from mermaid 12.3.0, the `eventmodeling` section of `src/schemas/config.schema.yaml`
// (its defaults) as `src/diagrams/eventmodeling/renderer.ts` reads it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `eventmodeling` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest padding naiad takes. Mermaid 12 has no limit.
pub const MAX_PADDING: f64 = 1_000.0;

/// The `eventmodeling` config section, with Mermaid 12's defaults. Read leniently: `null` means
/// the default, and a value of the wrong type or a padding that is not a finite number from 0
/// to [`MAX_PADDING`] means the default with an `EVENTMODELING_CONFIG_IGNORED` warning.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct EventModelingConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The space around the diagram (30).
    pub padding: f64,
    /// Declared by Mermaid 12's schema (32) but not read by its renderer.
    pub row_height: f64,
    /// Accepted and unused, as in Mermaid's schema (`theme`, `look`, `layout`, `useWidth`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<Value>,
    /// Accepted and unused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<Value>,
    /// Accepted and unused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<Value>,
    /// Accepted and unused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_width: Option<Value>,
    /// Keys whose values were refused.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for EventModelingConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`EventModelingConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    padding: Option<Value>,
    row_height: Option<Value>,
    theme: Option<Value>,
    look: Option<Value>,
    layout: Option<Value>,
    use_width: Option<Value>,
}

fn length(v: Option<Value>, default: f64, key: &str, refused: &mut Vec<String>) -> f64 {
    match v {
        None | Some(Value::Null) => default,
        Some(Value::Number(n)) if n.as_f64().is_some_and(|n| (0.0..=MAX_PADDING).contains(&n)) => {
            n.as_f64().unwrap_or(default)
        }
        Some(_) => {
            refused.push(format!("eventmodeling.{key}"));
            default
        }
    }
}

impl From<RawConfig> for EventModelingConfig {
    fn from(raw: RawConfig) -> Self {
        let mut refused = Vec::new();
        let use_max_width = match raw.use_max_width {
            None | Some(Value::Null) => true,
            Some(Value::Bool(b)) => b,
            Some(_) => {
                refused.push("eventmodeling.useMaxWidth".to_owned());
                true
            }
        };
        let padding = length(raw.padding, 30.0, "padding", &mut refused);
        let row_height = length(raw.row_height, 32.0, "rowHeight", &mut refused);
        Self {
            use_max_width,
            padding,
            row_height,
            theme: raw.theme.filter(|v| !v.is_null()),
            look: raw.look.filter(|v| !v.is_null()),
            layout: raw.layout.filter(|v| !v.is_null()),
            use_width: raw.use_width.filter(|v| !v.is_null()),
            refused,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: EventModelingConfig =
            serde_json::from_str(r#"{"padding": -1, "useMaxWidth": false, "rowHeight": null}"#)
                .unwrap();
        assert_eq!(c.padding, 30.0);
        assert!(!c.use_max_width);
        assert_eq!(c.refused, ["eventmodeling.padding"]);
        let c: EventModelingConfig = serde_json::from_str(r#"{"padding": 5}"#).unwrap();
        assert_eq!(c.padding, 5.0);
        let back: EventModelingConfig =
            serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
