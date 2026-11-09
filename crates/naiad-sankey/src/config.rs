// Ported from mermaid 12.3.0, the `sankey` section of `src/schemas/config.schema.yaml` (its
// defaults) as `src/diagrams/sankey/sankeyRenderer.ts` reads it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `sankey` config section.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The largest width, height, node width and node padding naiad draws (Mermaid 12 has no
/// limit).
pub const MAX_SIZE: f64 = 100_000.0;

/// Which column a node goes into (`nodeAlignment`, d3-sankey's `align` functions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Alignment {
    /// Its depth from the sources.
    Left,
    /// Its height from the sinks, from the right.
    Right,
    /// Next to its targets, sources at their depth.
    Center,
    /// Its depth, with sinks in the last column.
    #[default]
    Justify,
}

/// How labels are drawn (`labelStyle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LabelStyle {
    /// Next to the node, on the side away from the middle of the drawing.
    #[default]
    Legacy,
    /// Outside the drawing's central column, with a halo behind the text.
    Outlined,
}

/// The `sankey` config section, with Mermaid 12's defaults. Read leniently: `null` or a value
/// of the wrong type means the default (with a `SANKEY_CONFIG_IGNORED` warning for a wrong
/// type); sizes must be finite, at least 0 and at most [`MAX_SIZE`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct SankeyConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The layout's width (600).
    pub width: f64,
    /// The layout's height (400).
    pub height: f64,
    /// How links are coloured: `gradient` (from the source's colour to the target's),
    /// `source`, `target`, or a colour.
    pub link_color: String,
    /// Which column a node goes into.
    pub node_alignment: Alignment,
    /// Write each node's value under its name (true).
    pub show_values: bool,
    /// Written before values.
    pub prefix: String,
    /// Written after values.
    pub suffix: String,
    /// The nodes' width (10).
    pub node_width: f64,
    /// The space between nodes of a column (12; 15 more with `showValues`).
    pub node_padding: f64,
    /// How labels are drawn.
    pub label_style: LabelStyle,
    /// Colours for nodes, by id; the others take Tableau10 colours in turn.
    pub node_colors: Map<String, Value>,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for SankeyConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`SankeyConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    width: Option<Value>,
    height: Option<Value>,
    link_color: Option<Value>,
    node_alignment: Option<Value>,
    show_values: Option<Value>,
    prefix: Option<Value>,
    suffix: Option<Value>,
    node_width: Option<Value>,
    node_padding: Option<Value>,
    label_style: Option<Value>,
    node_colors: Option<Value>,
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

    fn text(&mut self, key: &str, v: Option<Value>, default: &str) -> String {
        match v {
            None | Some(Value::Null) => default.to_owned(),
            Some(Value::String(s)) => s,
            Some(_) => self.refuse(key, default.to_owned()),
        }
    }

    fn refuse<T>(&mut self, key: &str, default: T) -> T {
        self.0.push(format!("sankey.{key}"));
        default
    }
}

impl From<RawConfig> for SankeyConfig {
    fn from(r: RawConfig) -> Self {
        let mut rd = Reader(Vec::new());
        let node_alignment = match r.node_alignment {
            None | Some(Value::Null) => Alignment::Justify,
            // v12 fails to render with any other name.
            Some(v) => match v.as_str() {
                Some("left") => Alignment::Left,
                Some("right") => Alignment::Right,
                Some("center") => Alignment::Center,
                Some("justify") => Alignment::Justify,
                _ => rd.refuse("nodeAlignment", Alignment::Justify),
            },
        };
        let label_style = match r.label_style {
            None | Some(Value::Null) => LabelStyle::Legacy,
            Some(Value::String(s)) if s == "outlined" => LabelStyle::Outlined,
            // v12 draws any other name as `legacy`.
            Some(Value::String(_)) => LabelStyle::Legacy,
            Some(_) => rd.refuse("labelStyle", LabelStyle::Legacy),
        };
        let node_colors = match r.node_colors {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(m)) => m,
            Some(_) => rd.refuse("nodeColors", Map::new()),
        };
        Self {
            use_max_width: rd.flag("useMaxWidth", r.use_max_width, true),
            width: rd.number("width", r.width, 600.0),
            height: rd.number("height", r.height, 400.0),
            link_color: rd.text("linkColor", r.link_color, "gradient"),
            node_alignment,
            show_values: rd.flag("showValues", r.show_values, true),
            prefix: rd.text("prefix", r.prefix, ""),
            suffix: rd.text("suffix", r.suffix, ""),
            node_width: rd.number("nodeWidth", r.node_width, 10.0),
            node_padding: rd.number("nodePadding", r.node_padding, 12.0),
            label_style,
            node_colors,
            refused: rd.0,
        }
    }
}

impl SankeyConfig {
    /// The colour `nodeColors` gives node `id` (v12's `nodeColors[id] ?? colour`): any value
    /// but `null`, as JavaScript's `String` writes it.
    pub fn node_color(&self, id: &str) -> Option<String> {
        match self.node_colors.get(id) {
            None | Some(Value::Null) => None,
            Some(v) => Some(js_string(v)),
        }
    }
}

/// JavaScript's `String(v)` for a JSON value.
fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => naiad_core::jsnum::to_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => s.clone(),
        // `Array.prototype.join`: `null` items are empty.
        Value::Array(a) => a
            .iter()
            .map(|v| match v {
                Value::Null => String::new(),
                v => js_string(v),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: SankeyConfig = serde_json::from_value(serde_json::json!({
            "width": -1,
            "height": null,
            "showValues": false,
            "prefix": 3,
            "nodeAlignment": "middle",
            "labelStyle": "fancy",
            "nodeColors": {"A": "red", "B": 3, "C": null, "D": [1, null, "x"], "E": {}},
        }))
        .unwrap();
        assert_eq!(c.width, 600.0);
        assert_eq!(c.height, 400.0);
        assert!(!c.show_values);
        assert_eq!(c.prefix, "");
        assert_eq!(c.node_alignment, Alignment::Justify);
        assert_eq!(c.label_style, LabelStyle::Legacy);
        assert_eq!(c.node_color("A").as_deref(), Some("red"));
        assert_eq!(c.node_color("B").as_deref(), Some("3"));
        assert_eq!(c.node_color("C"), None);
        assert_eq!(c.node_color("D").as_deref(), Some("1,,x"));
        assert_eq!(c.node_color("E").as_deref(), Some("[object Object]"));
        assert_eq!(c.node_color("F"), None);
        assert_eq!(
            c.refused,
            ["sankey.nodeAlignment", "sankey.width", "sankey.prefix"]
        );
    }

    #[test]
    fn round_trips() {
        let c = SankeyConfig {
            width: 800.0,
            node_alignment: Alignment::Center,
            label_style: LabelStyle::Outlined,
            link_color: "source".into(),
            ..SankeyConfig::default()
        };
        let back: SankeyConfig = serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
