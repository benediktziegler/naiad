// Ported from mermaid 12.3.0, the `ishikawa` section of `src/schemas/config.schema.yaml` (its
// defaults) as `src/diagrams/ishikawa/ishikawaRenderer.ts` reads it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `ishikawa` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest diagram padding naiad draws (Mermaid 12 has no limit).
pub const MAX_PADDING: f64 = 10_000.0;

/// The root `fontSize` Mermaid 12 lays the diagram out with by default.
pub const DEFAULT_FONT_SIZE: f64 = 16.0;

/// The largest root `fontSize` naiad lays the diagram out with.
pub const MAX_FONT_SIZE: f64 = 1_000.0;

/// The `ishikawa` config section, with Mermaid 12's defaults. Read leniently: `null` or a
/// value of the wrong type means the default (with an `ISHIKAWA_CONFIG_IGNORED` warning for a
/// wrong type). The padding must be finite, at least 0 and at most [`MAX_PADDING`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct IshikawaConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The space around the drawing (20).
    pub diagram_padding: f64,
    /// Mermaid's root `fontSize`, which spaces the lines and the bones (16; the facade sets it
    /// from its own `fontSize`). Not part of the `ishikawa` section; a value that is not
    /// finite, positive and at most [`MAX_FONT_SIZE`] means the default.
    #[serde(skip)]
    pub font_size: f64,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for IshikawaConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

impl IshikawaConfig {
    /// The root font size the layout uses: [`font_size`](Self::font_size) when it is valid,
    /// else [`DEFAULT_FONT_SIZE`].
    pub fn layout_font_size(&self) -> f64 {
        let s = self.font_size;
        if s.is_finite() && s > 0.0 && s <= MAX_FONT_SIZE {
            s
        } else {
            DEFAULT_FONT_SIZE
        }
    }
}

/// [`IshikawaConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    diagram_padding: Option<Value>,
}

impl From<RawConfig> for IshikawaConfig {
    fn from(r: RawConfig) -> Self {
        let mut refused = Vec::new();
        let use_max_width = match r.use_max_width {
            None | Some(Value::Null) => true,
            Some(Value::Bool(b)) => b,
            Some(_) => {
                refused.push("ishikawa.useMaxWidth".to_owned());
                true
            }
        };
        let diagram_padding = match r.diagram_padding {
            None | Some(Value::Null) => 20.0,
            Some(Value::Number(n))
                if n.as_f64()
                    .is_some_and(|x| x.is_finite() && (0.0..=MAX_PADDING).contains(&x)) =>
            {
                n.as_f64().unwrap_or(20.0)
            }
            Some(_) => {
                refused.push("ishikawa.diagramPadding".to_owned());
                20.0
            }
        };
        Self {
            use_max_width,
            diagram_padding,
            font_size: DEFAULT_FONT_SIZE,
            refused,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: IshikawaConfig = serde_json::from_value(serde_json::json!({
            "useMaxWidth": "no",
            "diagramPadding": -1,
        }))
        .unwrap();
        assert!(c.use_max_width);
        assert_eq!(c.diagram_padding, 20.0);
        assert_eq!(
            c.refused,
            ["ishikawa.useMaxWidth", "ishikawa.diagramPadding"]
        );
        let c: IshikawaConfig =
            serde_json::from_value(serde_json::json!({"diagramPadding": 0, "useMaxWidth": null}))
                .unwrap();
        assert_eq!(c.diagram_padding, 0.0);
        assert!(c.refused.is_empty());
        let c = IshikawaConfig {
            font_size: f64::NAN,
            ..IshikawaConfig::default()
        };
        assert_eq!(c.layout_font_size(), 16.0);
    }

    #[test]
    fn round_trips() {
        let c = IshikawaConfig {
            diagram_padding: 5.0,
            use_max_width: false,
            ..IshikawaConfig::default()
        };
        let back: IshikawaConfig =
            serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
