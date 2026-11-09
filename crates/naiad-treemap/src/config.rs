// Ported from mermaid 12.3.0, the `treemap` section of `src/schemas/config.schema.yaml` (its
// defaults) as `src/diagrams/treemap/renderer.ts` reads it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `treemap` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest padding naiad draws; `nodeWidth` and `nodeHeight`, which v12 multiplies by
/// 10, may be a tenth of it. Mermaid 12 has no limit.
pub const MAX_SIZE: f64 = 10_000.0;

/// The `treemap` config section, with Mermaid 12's defaults. Read leniently: `null` or a
/// value of the wrong type means the default (with a `TREEMAP_CONFIG_IGNORED` warning for a
/// wrong type); sizes must be finite, at least 0 and at most [`MAX_SIZE`] (`nodeWidth` and
/// `nodeHeight` a tenth of it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct TreemapConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The space between sibling nodes (10).
    pub padding: f64,
    /// The space around the drawing (8).
    pub diagram_padding: f64,
    /// Write the values (true).
    pub show_values: bool,
    /// A tenth of the drawing's width (100; 0 means a width of 960, as in v12).
    pub node_width: f64,
    /// A tenth of the drawing's height (40; 0 means a height of 500, as in v12).
    pub node_height: f64,
    /// In v12's schema, unused by its renderer (1).
    pub border_width: f64,
    /// In v12's schema, unused by its renderer (12).
    pub value_font_size: f64,
    /// In v12's schema, unused by its renderer (14).
    pub label_font_size: f64,
    /// The d3-format specifier for values (`,`), with v12's `$` forms.
    pub value_format: String,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for TreemapConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`TreemapConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    padding: Option<Value>,
    diagram_padding: Option<Value>,
    show_values: Option<Value>,
    node_width: Option<Value>,
    node_height: Option<Value>,
    border_width: Option<Value>,
    value_font_size: Option<Value>,
    label_font_size: Option<Value>,
    value_format: Option<Value>,
}

struct Reader(Vec<String>);

impl Reader {
    fn number(&mut self, key: &str, v: Option<Value>, default: f64, max: f64) -> f64 {
        match v {
            None | Some(Value::Null) => default,
            Some(Value::Number(n)) => match n.as_f64() {
                Some(x) if x.is_finite() && (0.0..=max).contains(&x) => x,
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

    fn text(&mut self, key: &str, v: Option<Value>, default: &str) -> String {
        match v {
            None | Some(Value::Null) => default.to_owned(),
            Some(Value::String(s)) => s,
            Some(_) => self.refuse(key, default.to_owned()),
        }
    }

    fn refuse<T>(&mut self, key: &str, default: T) -> T {
        self.0.push(format!("treemap.{key}"));
        default
    }
}

impl From<RawConfig> for TreemapConfig {
    fn from(r: RawConfig) -> Self {
        let mut rd = Reader(Vec::new());
        Self {
            use_max_width: rd.flag("useMaxWidth", r.use_max_width, true),
            padding: rd.number("padding", r.padding, 10.0, MAX_SIZE),
            diagram_padding: rd.number("diagramPadding", r.diagram_padding, 8.0, MAX_SIZE),
            show_values: rd.flag("showValues", r.show_values, true),
            node_width: rd.number("nodeWidth", r.node_width, 100.0, MAX_SIZE / 10.0),
            node_height: rd.number("nodeHeight", r.node_height, 40.0, MAX_SIZE / 10.0),
            border_width: rd.number("borderWidth", r.border_width, 1.0, MAX_SIZE),
            value_font_size: rd.number("valueFontSize", r.value_font_size, 12.0, MAX_SIZE),
            label_font_size: rd.number("labelFontSize", r.label_font_size, 14.0, MAX_SIZE),
            value_format: rd.text("valueFormat", r.value_format, ","),
            refused: rd.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: TreemapConfig = serde_json::from_value(serde_json::json!({
            "padding": -1,
            "nodeWidth": null,
            "showValues": false,
            "valueFormat": 3,
            "useMaxWidth": "no",
        }))
        .unwrap();
        assert_eq!(c.padding, 10.0);
        assert_eq!(c.node_width, 100.0);
        assert!(!c.show_values);
        assert_eq!(c.value_format, ",");
        assert!(c.use_max_width);
        assert_eq!(
            c.refused,
            [
                "treemap.useMaxWidth",
                "treemap.padding",
                "treemap.valueFormat"
            ]
        );
    }

    #[test]
    fn round_trips() {
        let c = TreemapConfig {
            padding: 4.0,
            value_format: "$,.2f".into(),
            ..TreemapConfig::default()
        };
        let back: TreemapConfig =
            serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
