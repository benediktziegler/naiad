// Ported from mermaid 12.3.0, the `usecase` section of `src/schemas/config.schema.yaml` (its
// defaults) as `src/diagrams/usecase/usecaseDb.ts` (`getData`) and the renderer read it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `usecase` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest length naiad accepts (Mermaid 12 has no limit).
pub const MAX_SIZE: f64 = 10_000.0;

/// The `usecase` config section, with Mermaid 12's defaults. Read leniently: `null` or a
/// value of the wrong type means the default (with a `USECASE_CONFIG_IGNORED` warning for a
/// wrong one). Lengths and font sizes must be finite, at least 0 and at most [`MAX_SIZE`]. Other keys of the section (`theme`, `look`, `layout`, …) are not read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct UsecaseConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The width labels wrap at (120).
    pub wrapping_width: f64,
    /// The smallest width of a use case, note or JSON table (120).
    pub min_node_width: f64,
    /// The size of actors' labels (14).
    pub actor_font_size: f64,
    /// The font of actors' labels (`"Open Sans", sans-serif`).
    pub actor_font_family: String,
    /// The weight of actors' labels (`normal`).
    pub actor_font_weight: String,
    /// The size of use cases' labels (12).
    pub usecase_font_size: f64,
    /// The font of use cases' labels.
    pub usecase_font_family: String,
    /// The weight of use cases' labels (`normal`).
    pub usecase_font_weight: String,
    /// The space between nodes of a rank (50).
    pub node_spacing: f64,
    /// The space between ranks (50).
    pub rank_spacing: f64,
    /// The space around the drawing (20).
    pub diagram_padding: f64,
    /// How nodes are coloured: `role` (actors, use cases and boundaries each in one colour)
    /// or `rotate` (through the palette).
    pub color_scheme: String,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for UsecaseConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`UsecaseConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    wrapping_width: Option<Value>,
    min_node_width: Option<Value>,
    actor_font_size: Option<Value>,
    actor_font_family: Option<Value>,
    actor_font_weight: Option<Value>,
    usecase_font_size: Option<Value>,
    usecase_font_family: Option<Value>,
    usecase_font_weight: Option<Value>,
    node_spacing: Option<Value>,
    rank_spacing: Option<Value>,
    diagram_padding: Option<Value>,
    color_scheme: Option<Value>,
    // Keys of the schema naiad accepts and does not read.
    #[allow(dead_code)]
    theme: Option<Value>,
    #[allow(dead_code)]
    look: Option<Value>,
    #[allow(dead_code)]
    layout: Option<Value>,
    #[allow(dead_code)]
    use_width: Option<Value>,
}

struct Reader(Vec<String>);

impl Reader {
    fn refuse(&mut self, key: &str) {
        self.0.push(format!("usecase.{key}"));
    }

    fn flag(&mut self, v: Option<Value>, default: bool, key: &str) -> bool {
        match v {
            None | Some(Value::Null) => default,
            Some(Value::Bool(b)) => b,
            Some(_) => {
                self.refuse(key);
                default
            }
        }
    }

    fn number(&mut self, v: Option<Value>, default: f64, key: &str, zero: bool) -> f64 {
        match v {
            None | Some(Value::Null) => default,
            Some(Value::Number(n))
                if n.as_f64().is_some_and(|x| {
                    x.is_finite() && x <= MAX_SIZE && (x > 0.0 || (zero && x == 0.0))
                }) =>
            {
                n.as_f64().unwrap_or(default)
            }
            Some(_) => {
                self.refuse(key);
                default
            }
        }
    }

    fn text(&mut self, v: Option<Value>, default: &str, key: &str, ok: fn(&str) -> bool) -> String {
        match v {
            None | Some(Value::Null) => default.to_owned(),
            Some(Value::String(s)) if ok(&s) => s,
            Some(_) => {
                self.refuse(key);
                default.to_owned()
            }
        }
    }
}

/// A font family or weight naiad can write into a style attribute.
fn css_value(s: &str) -> bool {
    !s.is_empty() && s.len() <= 200 && !s.contains(['<', '>', ';', '{', '}', '\\', '\n', '\r'])
}

const FONT: &str = "\"Open Sans\", sans-serif";

impl From<RawConfig> for UsecaseConfig {
    fn from(r: RawConfig) -> Self {
        let mut c = Reader(Vec::new());
        Self {
            use_max_width: c.flag(r.use_max_width, true, "useMaxWidth"),
            wrapping_width: c.number(r.wrapping_width, 120.0, "wrappingWidth", true),
            min_node_width: c.number(r.min_node_width, 120.0, "minNodeWidth", true),
            actor_font_size: c.number(r.actor_font_size, 14.0, "actorFontSize", true),
            actor_font_family: c.text(r.actor_font_family, FONT, "actorFontFamily", css_value),
            actor_font_weight: c.text(r.actor_font_weight, "normal", "actorFontWeight", css_value),
            usecase_font_size: c.number(r.usecase_font_size, 12.0, "usecaseFontSize", true),
            usecase_font_family: c.text(
                r.usecase_font_family,
                FONT,
                "usecaseFontFamily",
                css_value,
            ),
            usecase_font_weight: c.text(
                r.usecase_font_weight,
                "normal",
                "usecaseFontWeight",
                css_value,
            ),
            node_spacing: c.number(r.node_spacing, 50.0, "nodeSpacing", true),
            rank_spacing: c.number(r.rank_spacing, 50.0, "rankSpacing", true),
            diagram_padding: c.number(r.diagram_padding, 20.0, "diagramPadding", true),
            color_scheme: c.text(r.color_scheme, "role", "colorScheme", |s| {
                matches!(s, "role" | "rotate")
            }),
            refused: c.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: UsecaseConfig = serde_json::from_value(serde_json::json!({
            "useMaxWidth": "no",
            "nodeSpacing": -1,
            "rankSpacing": 30,
            "actorFontSize": -1,
            "actorFontFamily": "a;b",
            "colorScheme": "rotate",
            "theme": "dark",
        }))
        .unwrap();
        assert!(c.use_max_width);
        assert_eq!(
            (c.node_spacing, c.rank_spacing, c.actor_font_size),
            (50.0, 30.0, 14.0)
        );
        assert_eq!(c.color_scheme, "rotate");
        assert_eq!(
            c.refused,
            [
                "usecase.useMaxWidth",
                "usecase.actorFontSize",
                "usecase.actorFontFamily",
                "usecase.nodeSpacing"
            ]
        );
        let back: UsecaseConfig =
            serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back.rank_spacing, 30.0);
    }
}
