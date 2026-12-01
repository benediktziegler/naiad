// Ported from @mermaid-js/diagram-c4 13.0.0-alpha.1, `src/config.ts` and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `c4` config section. It keeps the values as given, so front matter and `%%{init}%%`
//! round-trip, and reads them as upstream's layout and renderer do.

use naiad_core::Diagnostic;
use naiad_core::jsnum::parse_number;
use naiad_core::svg::{Value as AttrValue, check_style};
use naiad_core::text::font_size_px;
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// The twenty element kinds, each base kind then its external twin.
pub const ELEMENT_KINDS: [&str; 20] = [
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

/// The `c4` config section as given (known keys only).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct C4Config {
    /// The section's values by key.
    pub section: Map<String, Value>,
    /// The root config's `wrap`, which the facade copies in: relation and boundary texts wrap
    /// only when it is on too. Not part of the section.
    pub root_wrap: Option<bool>,
    /// The `c4beta` section, which the facade copies in for a c4-beta diagram. Not part of the
    /// section.
    pub beta: C4BetaConfig,
    /// The root config's `layout` when it is a string, which the facade copies in: c4-beta
    /// warns that it ignores another engine. Not part of the section.
    pub root_layout: Option<String>,
}

impl Serialize for C4Config {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.section.serialize(s)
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
                        let v = map.next_value::<Value>()?;
                        out.insert(key, v);
                    } else {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
                Ok(C4Config {
                    section: out,
                    root_wrap: None,
                    beta: C4BetaConfig::default(),
                    root_layout: None,
                })
            }
        }
        d.deserialize_map(V)
    }
}

/// Whether `key` is a key of the `c4` section in upstream's schema.
fn is_known_key(key: &str) -> bool {
    const FIXED: [&str; 18] = [
        "useMaxWidth",
        "useWidth",
        "diagramMarginX",
        "diagramMarginY",
        "c4ShapeMargin",
        "c4ShapePadding",
        "width",
        "height",
        "boxMargin",
        "c4ShapeInRow",
        "nextLinePaddingX",
        "c4BoundaryInRow",
        "wrap",
        "wrapPadding",
        "layout",
        "look",
        "theme",
        "themeVariables",
    ];
    if FIXED.contains(&key) {
        return key != "themeVariables";
    }
    for prefix in ELEMENT_KINDS.iter().copied().chain(["boundary", "message"]) {
        if let Some(rest) = key.strip_prefix(prefix)
            && matches!(rest, "Font" | "FontFamily" | "FontSize" | "FontWeight")
        {
            return true;
        }
    }
    ELEMENT_KINDS.iter().any(|k| {
        key.strip_prefix(k)
            .is_some_and(|rest| rest == "_bg_color" || rest == "_border_color")
    })
}

/// A key's default: upstream's generated `configDefaults`.
pub fn default_color(key: &str) -> &'static str {
    let (kind, part) = key
        .rsplit_once("_color")
        .and_then(|(k, _)| k.rsplit_once('_'))
        .unwrap_or(("person", "bg"));
    let external = kind.starts_with("external_");
    let base = kind.trim_start_matches("external_");
    let family = base.split('_').next().unwrap_or(base);
    let (bg, border) = match (family, external) {
        ("person", false) => ("#08427B", "#073B6F"),
        ("person", true) => ("#686868", "#8A8A8A"),
        ("system", false) => ("#1168BD", "#3C7FC0"),
        ("system", true) => ("#999999", "#8A8A8A"),
        ("container", false) => ("#438DD5", "#3C7FC0"),
        ("container", true) => ("#B3B3B3", "#A6A6A6"),
        ("component", false) => ("#85BBF0", "#78A8D8"),
        _ => ("#CCCCCC", "#BFBFBF"),
    };
    if part == "bg" { bg } else { border }
}

/// The layout's options from the section (and the root `wrap`).
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct LayoutConfig {
    pub diagram_margin_x: f64,
    pub diagram_margin_y: f64,
    pub c4_shape_margin: f64,
    pub c4_shape_padding: f64,
    pub width: f64,
    pub next_line_padding_x: f64,
    pub c4_shape_in_row: f64,
    pub c4_boundary_in_row: f64,
    pub wrap: bool,
    /// Relation and boundary texts wrap too: `wrap` and the root `wrap` both on.
    pub wrap_all: bool,
}

/// A finite number, or a string that reads as one.
fn config_number(value: Option<&Value>) -> Option<f64> {
    let n = match value? {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) if !naiad_core::preprocess::js_trim(s).is_empty() => parse_number(s),
        _ => return None,
    };
    n.is_finite().then_some(n)
}

/// A font as the layout measures it.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct C4Font {
    pub family: String,
    pub size: f64,
    pub weight: f64,
}

/// The fonts of the `c4` section.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct Fonts {
    elements: Vec<C4Font>,
    pub boundary: C4Font,
    pub message: C4Font,
}

impl Fonts {
    /// An element kind's font (an unknown kind takes the person's).
    pub fn element(&self, kind: &str) -> &C4Font {
        let i = ELEMENT_KINDS.iter().position(|k| *k == kind).unwrap_or(0);
        &self.elements[i]
    }
}

/// A CSS font weight as a number: `bold` and `bolder` are 700, anything else not a number 400.
fn weight_of(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::String(s)) if s == "bold" || s == "bolder" => 700.0,
        _ => {
            let n = match value {
                None => f64::NAN,
                Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
                Some(Value::String(s)) => parse_number(s),
                Some(Value::Bool(b)) => f64::from(u8::from(*b)),
                Some(Value::Null) => 0.0,
                Some(_) => f64::NAN,
            };
            if n.is_finite() && n > 0.0 { n } else { 400.0 }
        }
    }
}

impl C4Config {
    fn get(&self, key: &str) -> Option<&Value> {
        self.section.get(key)
    }

    /// Whether the SVG scales to its container.
    pub fn use_max_width(&self) -> bool {
        self.get("useMaxWidth") != Some(&Value::Bool(false))
    }

    /// The layout's options; `root_wrap` is the root config's `wrap`.
    pub fn layout(&self, root_wrap: Option<bool>) -> LayoutConfig {
        let length = |key: &str, d: f64| match config_number(self.get(key)) {
            Some(n) if n >= 0.0 => n,
            _ => d,
        };
        let count = |key: &str, d: f64| match config_number(self.get(key)) {
            Some(n) if n.fract() == 0.0 && n >= 1.0 => n,
            _ => d,
        };
        let wrap = match self.get("wrap") {
            Some(Value::Bool(b)) => *b,
            _ => true,
        };
        LayoutConfig {
            diagram_margin_x: length("diagramMarginX", 50.0),
            diagram_margin_y: length("diagramMarginY", 10.0),
            c4_shape_margin: length("c4ShapeMargin", 50.0),
            c4_shape_padding: length("c4ShapePadding", 20.0),
            width: length("width", 216.0),
            next_line_padding_x: config_number(self.get("nextLinePaddingX")).unwrap_or(0.0),
            c4_shape_in_row: count("c4ShapeInRow", 4.0),
            c4_boundary_in_row: count("c4BoundaryInRow", 2.0),
            wrap,
            wrap_all: wrap && root_wrap == Some(true),
        }
    }

    /// The `<prefix>FontFamily`, `FontSize` and `FontWeight` fonts. A family the style check
    /// refuses falls back to the theme's `family`, with one warning per key.
    pub fn fonts(&self, family: &str, warnings: &mut Vec<Diagnostic>) -> Fonts {
        let mut font = |prefix: &str| -> C4Font {
            let size = if prefix == "message" { 12.0 } else { 14.0 };
            let key = format!("{prefix}FontFamily");
            let mut safe = None;
            if let Some(Value::String(f)) = self.get(&key)
                && !naiad_core::preprocess::js_trim(f).is_empty()
            {
                let checked = check_style(&[format!("font-family:{f}")], &mut Vec::new());
                safe = match checked.text.get("font-family") {
                    Some(AttrValue::Str(s)) => Some(s.clone()),
                    _ => None,
                };
                if safe.is_none() {
                    warnings.push(Diagnostic::warning(
                        "STYLE_VALUE_DROPPED",
                        format!(
                            "Dropped c4.{key} {}: it is not a font family Mermaid allows",
                            naiad_core::jsnum::json_string(f)
                        ),
                        naiad_core::Range::default(),
                    ));
                }
            }
            let given = match self.get(&format!("{prefix}FontSize")) {
                Some(Value::String(s)) => font_size_px(s, size),
                Some(Value::Number(n)) => n
                    .as_f64()
                    .and_then(|v| font_size_px(&naiad_core::jsnum::to_string(v), size)),
                _ => None,
            };
            C4Font {
                family: safe.unwrap_or_else(|| family.to_owned()),
                size: given.filter(|s| *s > 0.0).unwrap_or(size),
                weight: weight_of(self.get(&format!("{prefix}FontWeight"))),
            }
        };
        let elements = ELEMENT_KINDS.iter().map(|k| font(k)).collect();
        let boundary = font("boundary");
        let message = font("message");
        Fonts {
            elements,
            boundary,
            message,
        }
    }

    /// A palette key's value as given (`person_bg_color`, …).
    pub fn palette(&self, key: &str) -> Option<&Value> {
        self.get(key)
    }
}

/// The `c4beta` config section as given (known keys only): c4-beta reads it alone for its
/// own options, and the `c4` section for its lengths and fonts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct C4BetaConfig {
    /// The section's values by key.
    pub section: Map<String, Value>,
}

impl Serialize for C4BetaConfig {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.section.serialize(s)
    }
}

/// Reads the known keys and skips the others, so that a caller watching for ignored keys sees
/// them.
impl<'de> Deserialize<'de> for C4BetaConfig {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = C4BetaConfig;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("the c4beta config section")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<C4BetaConfig, A::Error> {
                const KNOWN: [&str; 9] = [
                    "diagramPadding",
                    "hideStereotypes",
                    "layout",
                    "look",
                    "personWrappingWidth",
                    "showStereotypes",
                    "theme",
                    "useMaxWidth",
                    "useWidth",
                ];
                let mut out = Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    if KNOWN.contains(&key.as_str()) {
                        let v = map.next_value::<Value>()?;
                        out.insert(key, v);
                    } else {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
                Ok(C4BetaConfig { section: out })
            }
        }
        d.deserialize_map(V)
    }
}

impl C4BetaConfig {
    /// Whether the SVG scales to its container.
    pub fn use_max_width(&self) -> bool {
        self.section.get("useMaxWidth") != Some(&Value::Bool(false))
    }

    /// The margin round the drawing: `diagramPadding` when it is a number of at least 0, else
    /// 10.
    pub fn diagram_padding(&self) -> f64 {
        config_number(self.section.get("diagramPadding"))
            .filter(|n| *n >= 0.0)
            .unwrap_or(10.0)
    }

    /// Whether an element of `kind` shows its type line: `showStereotypes` is not `false` and
    /// `hideStereotypes`, when it is a list, does not name the kind.
    pub fn stereotype_shown(&self, kind: &str) -> bool {
        let hidden = match self.section.get("hideStereotypes") {
            Some(Value::Array(list)) => list.iter().any(|v| v.as_str() == Some(kind)),
            _ => false,
        };
        self.section.get("showStereotypes") != Some(&Value::Bool(false)) && !hidden
    }

    /// The width a person's text wraps at, when `personWrappingWidth` is a number of at least 0.
    pub fn person_wrapping_width(&self) -> Option<f64> {
        config_number(self.section.get("personWrappingWidth")).filter(|n| *n >= 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_schema_keys() {
        assert!(is_known_key("personFontSize"));
        assert!(is_known_key("external_component_queue_border_color"));
        assert!(is_known_key("messageFont"));
        assert!(!is_known_key("nope"));
        assert_eq!(default_color("external_system_db_bg_color"), "#999999");
        assert_eq!(default_color("component_queue_border_color"), "#78A8D8");
    }
}
