// Ported from mermaid 12.3.0, the `c4` section of `src/schemas/config.schema.yaml` (its
// defaults) as `src/diagrams/c4/c4Renderer.ts`, `c4ShapeAdapter.ts` and `styles.js` read it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `c4` config section.

use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// The largest margin, padding or width naiad lays out with. Mermaid 12 has no limit.
pub const MAX_SIZE: f64 = 10_000.0;
/// The largest font size naiad measures with.
pub const MAX_FONT_SIZE: f64 = 1_000.0;

/// The element types, in v12's order (`C4_ELEMENT_TYPES`).
pub const ELEMENT_TYPES: [&str; 20] = [
    "person",
    "external_person",
    "system",
    "external_system",
    "system_db",
    "external_system_db",
    "system_queue",
    "external_system_queue",
    "container",
    "external_container",
    "container_db",
    "external_container_db",
    "container_queue",
    "external_container_queue",
    "component",
    "external_component",
    "component_db",
    "external_component_db",
    "component_queue",
    "external_component_queue",
];

/// The font of one kind of text.
#[derive(Debug, Clone, PartialEq)]
pub struct FontConfig {
    /// `…FontSize` (14; 12 for relations).
    pub size: f64,
    /// `…FontFamily` (`"Open Sans", sans-serif`).
    pub family: String,
    /// `…FontWeight` (`normal`).
    pub weight: String,
}

impl FontConfig {
    fn new(size: f64) -> Self {
        Self {
            size,
            family: "\"Open Sans\", sans-serif".to_owned(),
            weight: "normal".to_owned(),
        }
    }

    /// Whether the weight is bold, as CSS reads it.
    pub fn bold(&self) -> bool {
        is_bold(&self.weight)
    }
}

/// Whether a CSS `font-weight` is bold.
pub fn is_bold(w: &str) -> bool {
    matches!(w, "bold" | "bolder") || w.parse::<f64>().is_ok_and(|n| n >= 600.0)
}

/// An element type's look.
#[derive(Debug, Clone, PartialEq)]
pub struct ElementStyle {
    /// The label's font.
    pub font: FontConfig,
    /// `<type>_bg_color`.
    pub bg_color: String,
    /// `<type>_border_color`.
    pub border_color: String,
}

/// The `c4` config section, with Mermaid 12's defaults. Read leniently: `null` or a value of
/// the wrong type means the default (with a `C4_CONFIG_IGNORED` warning for a wrong type);
/// sizes must be finite, at least 0 and at most [`MAX_SIZE`], font sizes above 0 and at most
/// [`MAX_FONT_SIZE`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(into = "Value")]
pub struct C4Config {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The space left and right of the drawing and between boundaries (50).
    pub diagram_margin_x: f64,
    /// The space above and below the drawing and boundaries (10).
    pub diagram_margin_y: f64,
    /// The space around elements (50).
    pub c4_shape_margin: f64,
    /// The space inside elements (20).
    pub c4_shape_padding: f64,
    /// The width of elements (216).
    pub width: f64,
    /// In v12's schema, unused by its renderer (60).
    pub height: f64,
    /// In v12's schema, unused by its renderer (10).
    pub box_margin: f64,
    /// In v12's schema; the renderer uses `UpdateLayoutConfig`'s value (4).
    pub c4_shape_in_row: f64,
    /// In v12's schema; the renderer uses `UpdateLayoutConfig`'s value (2).
    pub c4_boundary_in_row: f64,
    /// Added to the left of each new row of elements (0).
    pub next_line_padding_x: f64,
    /// Wrap element labels to the element width, and (with the root `wrap`) relation and
    /// boundary texts (true).
    pub wrap: bool,
    /// In v12's schema, unused by its renderer (10).
    pub wrap_padding: f64,
    /// Each element type's font and colours, in [`ELEMENT_TYPES`] order.
    pub elements: Vec<ElementStyle>,
    /// Boundary texts' font.
    pub boundary_font: FontConfig,
    /// Relation texts' font.
    pub message_font: FontConfig,
    /// Keys whose values were refused, as dotted paths.
    pub refused: Vec<String>,
    /// The root config's `wrap` (not part of the `c4` section): v12 records it on every
    /// element, and wraps relation and boundary texts only where it is true. The facade sets
    /// it.
    pub root_wrap: Option<bool>,
}

impl Default for C4Config {
    fn default() -> Self {
        Value::Object(Map::new()).into()
    }
}

impl C4Config {
    /// The `…FontFamily` keys set to another family than Mermaid 12's default: naiad draws
    /// C4 text in the theme's font, so these have no effect.
    pub fn custom_families(&self) -> Vec<String> {
        let default = FontConfig::new(0.0).family;
        ELEMENT_TYPES
            .iter()
            .zip(&self.elements)
            .map(|(ty, e)| (*ty, &e.font))
            .chain([
                ("boundary", &self.boundary_font),
                ("message", &self.message_font),
            ])
            .filter(|(_, f)| f.family != default)
            .map(|(prefix, _)| format!("c4.{prefix}FontFamily"))
            .collect()
    }

    /// The style of element type `ty` (`person`, `external_system_db`, …).
    pub fn element(&self, ty: &str) -> Option<&ElementStyle> {
        ELEMENT_TYPES
            .iter()
            .position(|t| *t == ty)
            .and_then(|i| self.elements.get(i))
    }
}

/// v12's default colours: background, border.
fn default_colors(ty: &str) -> (&'static str, &'static str) {
    let external = ty.starts_with("external_");
    let base = ty.trim_start_matches("external_");
    let base = base
        .strip_suffix("_db")
        .or_else(|| base.strip_suffix("_queue"))
        .unwrap_or(base);
    match (base, external) {
        ("person", false) => ("#08427B", "#073B6F"),
        ("person", true) => ("#686868", "#8A8A8A"),
        ("system", false) => ("#1168BD", "#3C7FC0"),
        ("system", true) => ("#999999", "#8A8A8A"),
        ("container", false) => ("#438DD5", "#3C7FC0"),
        ("container", true) => ("#B3B3B3", "#A6A6A6"),
        ("component", false) => ("#85BBF0", "#78A8D8"),
        _ => ("#CCCCCC", "#BFBFBF"),
    }
}

struct Reader<'a> {
    map: &'a Map<String, Value>,
    refused: Vec<String>,
}

impl Reader<'_> {
    fn get(&self, key: &str) -> Option<&Value> {
        self.map.get(key).filter(|v| !v.is_null())
    }

    fn refuse<T>(&mut self, key: &str, default: T) -> T {
        self.refused.push(format!("c4.{key}"));
        default
    }

    fn number(&mut self, key: &str, default: f64, min: f64, max: f64, open_min: bool) -> f64 {
        match self.get(key) {
            None => default,
            Some(Value::Number(n)) => match n.as_f64() {
                Some(x) if x.is_finite() && x <= max && (x > min || !open_min && x == min) => x,
                _ => self.refuse(key, default),
            },
            Some(_) => self.refuse(key, default),
        }
    }

    fn flag(&mut self, key: &str, default: bool) -> bool {
        match self.get(key) {
            None => default,
            Some(Value::Bool(b)) => *b,
            Some(_) => self.refuse(key, default),
        }
    }

    fn text(&mut self, key: &str, default: &str) -> String {
        match self.get(key) {
            None => default.to_owned(),
            Some(Value::String(s)) => s.clone(),
            Some(_) => self.refuse(key, default.to_owned()),
        }
    }

    /// A font weight: text or a number.
    fn weight(&mut self, key: &str, default: &str) -> String {
        match self.get(key) {
            None => default.to_owned(),
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) if n.as_f64().is_some_and(f64::is_finite) => {
                naiad_core::jsnum::to_string(n.as_f64().unwrap_or_default())
            }
            Some(_) => self.refuse(key, default.to_owned()),
        }
    }

    fn font(&mut self, prefix: &str, size: f64) -> FontConfig {
        let d = FontConfig::new(size);
        FontConfig {
            size: self.number(
                &format!("{prefix}FontSize"),
                d.size,
                0.0,
                MAX_FONT_SIZE,
                true,
            ),
            family: self.text(&format!("{prefix}FontFamily"), &d.family),
            weight: self.weight(&format!("{prefix}FontWeight"), &d.weight),
        }
    }
}

impl From<Value> for C4Config {
    fn from(v: Value) -> Self {
        let empty = Map::new();
        let map = match &v {
            Value::Object(m) => m,
            _ => &empty,
        };
        let mut r = Reader {
            map,
            refused: Vec::new(),
        };
        let elements = ELEMENT_TYPES
            .iter()
            .map(|ty| {
                let (bg, border) = default_colors(ty);
                ElementStyle {
                    font: r.font(ty, 14.0),
                    bg_color: r.text(&format!("{ty}_bg_color"), bg),
                    border_color: r.text(&format!("{ty}_border_color"), border),
                }
            })
            .collect();
        Self {
            use_max_width: r.flag("useMaxWidth", true),
            diagram_margin_x: r.number("diagramMarginX", 50.0, 0.0, MAX_SIZE, false),
            diagram_margin_y: r.number("diagramMarginY", 10.0, 0.0, MAX_SIZE, false),
            c4_shape_margin: r.number("c4ShapeMargin", 50.0, 0.0, MAX_SIZE, false),
            c4_shape_padding: r.number("c4ShapePadding", 20.0, 0.0, MAX_SIZE, false),
            width: r.number("width", 216.0, 0.0, MAX_SIZE, false),
            height: r.number("height", 60.0, 0.0, MAX_SIZE, false),
            box_margin: r.number("boxMargin", 10.0, 0.0, MAX_SIZE, false),
            c4_shape_in_row: r.number("c4ShapeInRow", 4.0, 0.0, MAX_SIZE, false),
            c4_boundary_in_row: r.number("c4BoundaryInRow", 2.0, 0.0, MAX_SIZE, false),
            next_line_padding_x: r.number("nextLinePaddingX", 0.0, 0.0, MAX_SIZE, false),
            wrap: r.flag("wrap", true),
            wrap_padding: r.number("wrapPadding", 10.0, 0.0, MAX_SIZE, false),
            elements,
            boundary_font: r.font("boundary", 14.0),
            message_font: r.font("message", 12.0),
            refused: r.refused,
            root_wrap: None,
        }
    }
}

/// Reads the known keys and skips the others, so that a caller watching for ignored keys
/// (the facade's `OPTION_UNKNOWN`) sees them.
impl<'de> Deserialize<'de> for C4Config {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = C4Config;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("the c4 config section")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<C4Config, A::Error> {
                let mut out = Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    if is_known_key(&key) {
                        out.insert(key, map.next_value::<Value>()?);
                    } else {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
                Ok(Value::Object(out).into())
            }
        }
        d.deserialize_map(V)
    }
}

/// Whether `key` is a key of the `c4` section.
fn is_known_key(key: &str) -> bool {
    const FIXED: [&str; 13] = [
        "useMaxWidth",
        "diagramMarginX",
        "diagramMarginY",
        "c4ShapeMargin",
        "c4ShapePadding",
        "width",
        "height",
        "boxMargin",
        "c4ShapeInRow",
        "c4BoundaryInRow",
        "nextLinePaddingX",
        "wrap",
        "wrapPadding",
    ];
    let element = |ty: &str| ELEMENT_TYPES.contains(&ty);
    FIXED.contains(&key)
        || ["FontSize", "FontFamily", "FontWeight"]
            .iter()
            .any(|suffix| {
                key.strip_suffix(suffix)
                    .is_some_and(|p| element(p) || p == "boundary" || p == "message")
            })
        || ["_bg_color", "_border_color"]
            .iter()
            .any(|suffix| key.strip_suffix(suffix).is_some_and(element))
}

impl From<C4Config> for Value {
    fn from(c: C4Config) -> Self {
        let mut m = Map::new();
        let mut put = |k: String, v: Value| {
            m.insert(k, v);
        };
        put("useMaxWidth".into(), c.use_max_width.into());
        put("diagramMarginX".into(), c.diagram_margin_x.into());
        put("diagramMarginY".into(), c.diagram_margin_y.into());
        put("c4ShapeMargin".into(), c.c4_shape_margin.into());
        put("c4ShapePadding".into(), c.c4_shape_padding.into());
        put("width".into(), c.width.into());
        put("height".into(), c.height.into());
        put("boxMargin".into(), c.box_margin.into());
        put("c4ShapeInRow".into(), c.c4_shape_in_row.into());
        put("c4BoundaryInRow".into(), c.c4_boundary_in_row.into());
        put("nextLinePaddingX".into(), c.next_line_padding_x.into());
        put("wrap".into(), c.wrap.into());
        put("wrapPadding".into(), c.wrap_padding.into());
        let font = |put: &mut dyn FnMut(String, Value), prefix: &str, f: &FontConfig| {
            put(format!("{prefix}FontSize"), f.size.into());
            put(format!("{prefix}FontFamily"), f.family.clone().into());
            let w = match f.weight.parse::<f64>() {
                Ok(n) if f.weight == naiad_core::jsnum::to_string(n) => Value::from(n),
                _ => Value::from(f.weight.clone()),
            };
            put(format!("{prefix}FontWeight"), w);
        };
        for (ty, e) in ELEMENT_TYPES.iter().zip(&c.elements) {
            font(&mut put, ty, &e.font);
            put(format!("{ty}_bg_color"), e.bg_color.clone().into());
            put(format!("{ty}_border_color"), e.border_color.clone().into());
        }
        font(&mut put, "boundary", &c.boundary_font);
        font(&mut put, "message", &c.message_font);
        Value::Object(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently_and_round_trips() {
        let c: C4Config = serde_json::from_value(serde_json::json!({
            "width": -1,
            "personFontSize": 20,
            "messageFontSize": 0,
            "system_bg_color": "red",
            "wrap": "no",
            "boundaryFontWeight": 700,
        }))
        .unwrap();
        assert_eq!(c.width, 216.0);
        assert_eq!(c.element("person").unwrap().font.size, 20.0);
        assert_eq!(c.message_font.size, 12.0);
        assert_eq!(c.element("system").unwrap().bg_color, "red");
        assert!(c.wrap);
        assert!(c.boundary_font.bold());
        assert_eq!(c.refused.len(), 3, "{:?}", c.refused);
        assert!(c.refused.contains(&"c4.messageFontSize".to_owned()));
        let keys = Value::from(C4Config::default());
        let keys = keys.as_object().unwrap();
        assert!(keys.keys().all(|k| is_known_key(k)));
        assert_eq!(keys.len(), 13 + 22 * 3 + 20 * 2);
        assert!(!is_known_key("nope") && !is_known_key("FontSize") && !is_known_key("x_bg_color"));
        let back: C4Config = serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back.refused, Vec::<String>::new());
        assert_eq!(
            C4Config {
                refused: Vec::new(),
                ..c
            },
            back
        );
    }
}
