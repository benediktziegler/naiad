// Ported from mermaid 12.3.0, the `mindmap` section of `src/schemas/config.schema.yaml` (its
// defaults) as `src/diagrams/mindmap/mindmapDb.ts` and `mindmapRenderer.ts` read it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `mindmap` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest padding and node width naiad draws (Mermaid 12 has no limit).
pub const MAX_SIZE: f64 = 10_000.0;

/// How nodes get their colour section (`colorBy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ColorBy {
    /// Each branch of the root has its own colour.
    #[default]
    Branch,
    /// Each depth has its own colour.
    Depth,
}

/// The `mindmap` config section, with Mermaid 12's defaults. Read leniently: `null` or a
/// value of the wrong type means the default (with a `MINDMAP_CONFIG_IGNORED` warning); sizes
/// must be finite, at least 0 and at most [`MAX_SIZE`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct MindmapConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The space around a node's label (10; twice that for rectangles and hexagons) and
    /// around the drawing.
    pub padding: f64,
    /// The width labels wrap at (200).
    pub max_node_width: f64,
    /// How nodes get their colour.
    pub color_by: ColorBy,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for MindmapConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`MindmapConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    padding: Option<Value>,
    max_node_width: Option<Value>,
    color_by: Option<Value>,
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
        self.0.push(format!("mindmap.{key}"));
        default
    }
}

impl From<RawConfig> for MindmapConfig {
    fn from(r: RawConfig) -> Self {
        let mut rd = Reader(Vec::new());
        let color_by = match r.color_by {
            None | Some(Value::Null) => ColorBy::Branch,
            // v12 colours by depth for `depth` and by branch for anything else.
            Some(Value::String(s)) if s == "depth" => ColorBy::Depth,
            Some(Value::String(_)) => ColorBy::Branch,
            Some(_) => rd.refuse("colorBy", ColorBy::Branch),
        };
        Self {
            use_max_width: rd.flag("useMaxWidth", r.use_max_width, true),
            padding: rd.number("padding", r.padding, 10.0),
            max_node_width: rd.number("maxNodeWidth", r.max_node_width, 200.0),
            color_by,
            refused: rd.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: MindmapConfig = serde_json::from_value(serde_json::json!({
            "padding": -1,
            "maxNodeWidth": null,
            "useMaxWidth": "no",
            "colorBy": "rainbow",
        }))
        .unwrap();
        assert_eq!(c.padding, 10.0);
        assert_eq!(c.max_node_width, 200.0);
        assert!(c.use_max_width);
        assert_eq!(c.color_by, ColorBy::Branch);
        assert_eq!(c.refused, ["mindmap.useMaxWidth", "mindmap.padding"]);
    }

    #[test]
    fn round_trips() {
        let c = MindmapConfig {
            padding: 4.0,
            color_by: ColorBy::Depth,
            ..MindmapConfig::default()
        };
        let back: MindmapConfig =
            serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
