// Ported from mermaid 12.3.0, the `wardley-beta` section of `src/schemas/config.schema.yaml`
// as `src/diagrams/wardley/wardleyRenderer.ts` (`getConfigValues`) reads it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `wardley-beta` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest width, height, padding, radius, offset or font size naiad draws (Mermaid 12
/// has no limit). A `size [w, h]` in the source is clamped to it too.
pub const MAX_SIZE: f64 = 10_000.0;

/// The `wardley-beta` config section, with the renderer's defaults. Read leniently: `null`
/// or a value of the wrong type means the default (with a `WARDLEY_CONFIG_IGNORED` warning
/// for a wrong type). Numbers must be finite, at least 0 and at most [`MAX_SIZE`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct WardleyConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The map's width (900), unless the source sets a `size`.
    pub width: f64,
    /// Its height (600).
    pub height: f64,
    /// The space around the axes (48).
    pub padding: f64,
    /// A component's radius (6).
    pub node_radius: f64,
    /// How far a component's label sits from it (8).
    pub node_label_offset: f64,
    /// The axis labels' font size (12); stage labels are 2 smaller, the title 5 % larger.
    pub axis_font_size: f64,
    /// The node and link labels' font size (10).
    pub label_font_size: f64,
    /// Draw a grid of quarters.
    pub show_grid: bool,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for WardleyConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`WardleyConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    width: Option<Value>,
    height: Option<Value>,
    padding: Option<Value>,
    node_radius: Option<Value>,
    node_label_offset: Option<Value>,
    axis_font_size: Option<Value>,
    label_font_size: Option<Value>,
    show_grid: Option<Value>,
}

struct Reader(Vec<String>);

impl Reader {
    fn number(&mut self, key: &str, v: Option<Value>, default: f64) -> f64 {
        match v {
            None | Some(Value::Null) => default,
            Some(Value::Number(n)) => match n.as_f64() {
                Some(x) if x.is_finite() && (0.0..=MAX_SIZE).contains(&x) => x,
                _ => self.refuse(key, default),
            },
            Some(_) => self.refuse(key, default),
        }
    }

    fn flag(&mut self, key: &str, v: Option<Value>, default: bool) -> bool {
        match v {
            None | Some(Value::Null) => default,
            Some(Value::Bool(b)) => b,
            Some(_) => self.refuse(key, default),
        }
    }

    fn refuse<T>(&mut self, key: &str, default: T) -> T {
        self.0.push(format!("wardley-beta.{key}"));
        default
    }
}

impl From<RawConfig> for WardleyConfig {
    fn from(r: RawConfig) -> Self {
        let mut rd = Reader(Vec::new());
        Self {
            use_max_width: rd.flag("useMaxWidth", r.use_max_width, true),
            width: rd.number("width", r.width, 900.0),
            height: rd.number("height", r.height, 600.0),
            padding: rd.number("padding", r.padding, 48.0),
            node_radius: rd.number("nodeRadius", r.node_radius, 6.0),
            node_label_offset: rd.number("nodeLabelOffset", r.node_label_offset, 8.0),
            axis_font_size: rd.number("axisFontSize", r.axis_font_size, 12.0),
            label_font_size: rd.number("labelFontSize", r.label_font_size, 10.0),
            show_grid: rd.flag("showGrid", r.show_grid, false),
            refused: rd.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: WardleyConfig = serde_json::from_value(serde_json::json!({
            "width": -1,
            "height": null,
            "padding": "wide",
            "nodeRadius": 3.5,
            "showGrid": true,
        }))
        .unwrap();
        assert_eq!(c.width, 900.0);
        assert_eq!(c.height, 600.0);
        assert_eq!(c.padding, 48.0);
        assert_eq!(c.node_radius, 3.5);
        assert!(c.show_grid);
        assert_eq!(c.refused, ["wardley-beta.width", "wardley-beta.padding"]);
    }

    #[test]
    fn round_trips() {
        let c = WardleyConfig {
            width: 500.0,
            show_grid: true,
            ..WardleyConfig::default()
        };
        let back: WardleyConfig =
            serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
