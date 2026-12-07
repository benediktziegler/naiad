// Ported from @mermaid-js/diagram-usecase 13.0.0-alpha.1, `src/config.ts` and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `usecase` config section. It keeps the values as given (so front matter and
//! `%%{init}%%` round-trip) and reads them as upstream does, once per render: a value the
//! layout cannot use is the default, with one `USECASE_CONFIG_IGNORED` warning per key.

use std::collections::HashSet;

use naiad_core::svg::check_style;
use naiad_core::{Diagnostic, Range, jsnum};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A `usecase` config value the layout cannot use: it draws with the default.
pub const USECASE_CONFIG_IGNORED: &str = "USECASE_CONFIG_IGNORED";

/// Lengths at or above this are not taken; styled font sizes neither.
pub const MAX_LENGTH: f64 = 1e4;

/// The CSS weight of `normal`.
pub const NORMAL: u16 = 400;
/// The CSS weight of `bold`.
pub const BOLD: u16 = 700;

/// The `usecase` config section as given; unset keys take upstream's defaults. A JSON `null`
/// is a missing key. `theme` and `layout` are read by the facade; `look`
/// and `useWidth` are accepted and read by nothing.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UsecaseConfig {
    /// Scale the SVG to its container; only `false` turns it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// The relationship and note line curve (`curved`, `linear`, `step`, …); unset, the root
    /// `curve` and then `curved` apply. A value that is not a string is drawn as an unknown name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve: Option<Value>,
    /// The width labels wrap at (120).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrapping_width: Option<Value>,
    /// The least width of a use case, a note or a JSON table (120).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_node_width: Option<Value>,
    /// Between nodes of a rank (50).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_spacing: Option<Value>,
    /// Between ranks (50).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rank_spacing: Option<Value>,
    /// Around the drawing (20).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagram_padding: Option<Value>,
    /// Actors' label size (14).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_font_size: Option<Value>,
    /// Actors' label weight (`normal`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_font_weight: Option<Value>,
    /// Actors' label family (the theme's `fontFamily`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_font_family: Option<Value>,
    /// Use cases' label size (12).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usecase_font_size: Option<Value>,
    /// Use cases' label weight (`normal`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usecase_font_weight: Option<Value>,
    /// Use cases' label family (the theme's `fontFamily`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usecase_font_family: Option<Value>,
    /// `role` (each kind in its colour) or `rotate` (actors and use cases through the
    /// palette).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_scheme: Option<Value>,
    /// The diagram's theme, which beats the root `theme` (the facade reads it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<Value>,
    /// In the schema; accepted and unused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<Value>,
    /// The layout engine, which beats the root `layout` (the facade reads it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<Value>,
    /// In the schema; accepted and unused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_width: Option<Value>,
}

/// A config font: its family when the author set one, its size and weight.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigFont {
    /// The family, when set.
    pub family: Option<String>,
    /// Size in px.
    pub size: f64,
    /// CSS weight.
    pub weight: u16,
}

/// The options the layout and the renderer read (upstream's `UsecaseLayoutConfig`).
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutConfig {
    /// The width labels wrap at.
    pub wrapping_width: f64,
    /// The least width of a use case, a note or a JSON table.
    pub min_node_width: f64,
    /// Between nodes of a rank.
    pub node_spacing: f64,
    /// Between ranks.
    pub rank_spacing: f64,
    /// Around the drawing.
    pub diagram_padding: f64,
    /// Actors' font.
    pub actor_font: ConfigFont,
    /// Use cases' font.
    pub usecase_font: ConfigFont,
    /// Actors and use cases take their palette slot.
    pub rotate: bool,
    /// Scale the SVG to its container.
    pub use_max_width: bool,
    /// The keys the author set to a value taken and off its default.
    pub set: HashSet<&'static str>,
}

/// A whole decimal number, blanks round it allowed (`^\s*[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?\s*$`).
fn numeric(s: &str) -> bool {
    let t = naiad_core::preprocess::js_trim(s).as_bytes();
    let mut i = 0;
    if matches!(t.first(), Some(b'+' | b'-')) {
        i += 1;
    }
    let digits = |i: &mut usize| {
        let s = *i;
        while t.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        *i > s
    };
    if digits(&mut i) {
        if t.get(i) == Some(&b'.') {
            i += 1;
            digits(&mut i);
        }
    } else if t.get(i) == Some(&b'.') {
        i += 1;
        if !digits(&mut i) {
            return false;
        }
    } else {
        return false;
    }
    if matches!(t.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(t.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        if !digits(&mut i) {
            return false;
        }
    }
    i == t.len()
}

/// A CSS `font-weight` as the number a label is measured with: `bold`/`bolder` 700,
/// `normal`/`lighter` 400, a whole number as itself; `None` for anything else.
pub fn font_weight(value: &str) -> Option<u16> {
    match value {
        "bold" | "bolder" => return Some(BOLD),
        "normal" | "lighter" => return Some(NORMAL),
        _ => {}
    }
    let n = jsnum::parse_number(value);
    (n.is_finite() && n.fract() == 0.0 && n > 0.0).then(|| n.min(f64::from(u16::MAX)) as u16)
}

/// The schema's weight pattern: a keyword or `[1-9][0-9]{0,3}`.
fn weight_pattern(t: &str) -> bool {
    matches!(
        t,
        "normal" | "bold" | "bolder" | "lighter" | "inherit" | "initial" | "revert" | "unset"
    ) || (!t.is_empty()
        && t.len() <= 4
        && t.bytes().all(|b| b.is_ascii_digit())
        && !t.starts_with('0'))
}

struct Reader<'a> {
    set: HashSet<&'static str>,
    warnings: &'a mut Vec<Diagnostic>,
}

impl Reader<'_> {
    fn ignored(&mut self, key: &str, using: &str) {
        self.warnings.push(Diagnostic::warning(
            USECASE_CONFIG_IGNORED,
            format!(
                "Ignored usecase.{key}: it is not a value the usecase layout can use; using {using}"
            ),
            Range::default(),
        ));
    }

    fn length(&mut self, key: &'static str, given: &Option<Value>, default: f64, min: f64) -> f64 {
        let Some(v) = given.as_ref().filter(|v| !v.is_null()) else {
            return default;
        };
        let n = match v {
            Value::Number(n) => n.as_f64(),
            Value::String(s) if numeric(s) => Some(jsnum::parse_number(s)),
            _ => None,
        };
        match n {
            Some(n) if n.is_finite() && n >= min && n < MAX_LENGTH => {
                if n != default {
                    self.set.insert(key);
                }
                n
            }
            _ => {
                self.ignored(key, &jsnum::to_string(default));
                default
            }
        }
    }

    fn font(
        &mut self,
        keys: [&'static str; 3],
        given: [&Option<Value>; 3],
        default_size: f64,
    ) -> ConfigFont {
        let [family_key, weight_key, size_key] = keys;
        let family = match given[0].as_ref().filter(|v| !v.is_null()) {
            None => None,
            Some(v) => {
                let safe = match v {
                    Value::String(f) if !naiad_core::preprocess::js_trim(f).is_empty() => {
                        let mut quiet = Vec::new();
                        check_style(&[format!("font-family:{f}")], &mut quiet)
                            .text
                            .str("font-family")
                            .map(str::to_owned)
                    }
                    _ => None,
                };
                match safe {
                    Some(f) => {
                        self.set.insert(family_key);
                        Some(f)
                    }
                    None => {
                        self.ignored(family_key, "the theme's fontFamily");
                        None
                    }
                }
            }
        };
        let weight = match given[1].as_ref().filter(|v| !v.is_null()) {
            None => NORMAL,
            Some(v) => {
                let text = match v {
                    Value::Number(n) => n.as_f64().map(jsnum::to_string),
                    Value::String(s) => Some(s.clone()),
                    _ => None,
                };
                match text.filter(|t| weight_pattern(t)) {
                    Some(t) => {
                        let w = font_weight(&t).unwrap_or(NORMAL);
                        if w != NORMAL {
                            self.set.insert(weight_key);
                        }
                        w
                    }
                    None => {
                        self.ignored(weight_key, "normal");
                        NORMAL
                    }
                }
            }
        };
        let size = self.length(size_key, given[2], default_size, 1.0);
        ConfigFont {
            family,
            size,
            weight,
        }
    }
}

impl UsecaseConfig {
    /// The options the layout reads, with a warning for each key whose value it cannot use,
    /// in upstream's order.
    pub fn layout_config(&self, warnings: &mut Vec<Diagnostic>) -> LayoutConfig {
        let mut r = Reader {
            set: HashSet::new(),
            warnings,
        };
        let wrapping_width = r.length("wrappingWidth", &self.wrapping_width, 120.0, 0.0);
        let min_node_width = r.length("minNodeWidth", &self.min_node_width, 120.0, 0.0);
        let node_spacing = r.length("nodeSpacing", &self.node_spacing, 50.0, 0.0);
        let rank_spacing = r.length("rankSpacing", &self.rank_spacing, 50.0, 0.0);
        let diagram_padding = r.length("diagramPadding", &self.diagram_padding, 20.0, 0.0);
        let actor_font = r.font(
            ["actorFontFamily", "actorFontWeight", "actorFontSize"],
            [
                &self.actor_font_family,
                &self.actor_font_weight,
                &self.actor_font_size,
            ],
            14.0,
        );
        let usecase_font = r.font(
            ["usecaseFontFamily", "usecaseFontWeight", "usecaseFontSize"],
            [
                &self.usecase_font_family,
                &self.usecase_font_weight,
                &self.usecase_font_size,
            ],
            12.0,
        );
        let rotate = match self.color_scheme.as_ref().filter(|v| !v.is_null()) {
            None => false,
            Some(Value::String(s)) if s == "role" => false,
            Some(Value::String(s)) if s == "rotate" => {
                r.set.insert("colorScheme");
                true
            }
            Some(_) => {
                r.ignored("colorScheme", "role");
                false
            }
        };
        let use_max_width = !matches!(self.use_max_width, Some(Value::Bool(false)));
        if !use_max_width {
            r.set.insert("useMaxWidth");
        }
        LayoutConfig {
            wrapping_width,
            min_node_width,
            node_spacing,
            rank_spacing,
            diagram_padding,
            actor_font,
            usecase_font,
            rotate,
            use_max_width,
            set: r.set,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: UsecaseConfig = serde_json::from_str(
            r#"{"wrappingWidth":" 80 ","nodeSpacing":"20px","actorFontWeight":"bold","colorScheme":"x","rankSpacing":null}"#,
        )
        .unwrap();
        let mut w = Vec::new();
        let l = c.layout_config(&mut w);
        assert_eq!(l.wrapping_width, 80.0);
        assert_eq!(l.node_spacing, 50.0);
        assert_eq!(l.actor_font.weight, BOLD);
        assert!(!l.rotate);
        assert_eq!(w.len(), 2);
        assert!(l.set.contains("wrappingWidth") && l.set.contains("actorFontWeight"));
        let again: UsecaseConfig =
            serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(again, c);
    }
}
