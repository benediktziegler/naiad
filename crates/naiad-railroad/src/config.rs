// Ported from @mermaid-js/diagram-railroad 13.0.0-alpha.1, `src/config.ts` and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `railroad` config section, which all four notations read. It keeps the values as given
//! (so front matter and `%%{init}%%` round-trip), and [`RailroadConfig::checked`] reads them as
//! upstream's `railroadConfig` does: a length it cannot use is the default, a colour or font
//! the theme's, each named in one `RAILROAD_CONFIG_INVALID` warning.

use naiad_core::jsnum;
use naiad_core::preprocess::js_trim;
use naiad_core::svg::{check_css_color, check_style};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A `railroad` length, colour or font the renderer cannot use.
pub const RAILROAD_CONFIG_INVALID: &str = "RAILROAD_CONFIG_INVALID";

/// Lengths and sizes at or above this are not drawn.
pub const MAX_LENGTH: f64 = 1e4;

/// The `railroad` config section as given; unset keys take upstream's defaults, and the
/// colours and fonts the theme's.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[allow(missing_docs)]
pub struct RailroadConfig {
    /// Scale the SVG to its container; only `false` turns it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// Accepted and unused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact_mode: Option<Value>,
    /// The space inside boxes and around the diagram (10).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<Value>,
    /// The space between stacked alternatives and between rules (8).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertical_separation: Option<Value>,
    /// The space between the elements of a sequence (10).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub horizontal_separation: Option<Value>,
    /// The radius of the track's bends (10).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arc_radius: Option<Value>,
    /// The width of the track and the borders (2).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<Value>,
    /// Accepted and unused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_markers: Option<Value>,
    /// The radius of the start and end markers (5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marker_radius: Option<Value>,
    /// The font family; the theme's when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_family: Option<Value>,
    /// The font size; the theme's when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<Value>,
    /// A terminal's fill.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal_fill: Option<Value>,
    /// A terminal's border.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal_stroke: Option<Value>,
    /// A terminal's text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal_text_color: Option<Value>,
    /// A nonterminal's fill.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub non_terminal_fill: Option<Value>,
    /// A nonterminal's border.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub non_terminal_stroke: Option<Value>,
    /// A nonterminal's (and a special's) text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub non_terminal_text_color: Option<Value>,
    /// The track.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_color: Option<Value>,
    /// The start and end markers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marker_fill: Option<Value>,
    /// A special's fill.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub special_fill: Option<Value>,
    /// A special's dashed border.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub special_stroke: Option<Value>,
    /// The rule names.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule_name_color: Option<Value>,
    /// Accepted and unused, as in v12.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment_fill: Option<Value>,
    /// Accepted and unused, as in v12.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment_stroke: Option<Value>,
    /// Accepted and unused, as in v12.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment_text_color: Option<Value>,
}

/// The lengths the layout reads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lengths {
    /// The space inside boxes and around the diagram.
    pub padding: f64,
    /// The space between stacked branches and between rules.
    pub vertical_separation: f64,
    /// The space between the elements of a sequence.
    pub horizontal_separation: f64,
    /// The radius of the track's bends.
    pub arc_radius: f64,
    /// The radius of the markers.
    pub marker_radius: f64,
    /// The width of the track and the borders.
    pub stroke_width: f64,
}

/// The generated defaults of the lengths (`RAILROAD_LAYOUT_DEFAULTS`).
pub const DEFAULTS: Lengths = Lengths {
    padding: 10.0,
    vertical_separation: 8.0,
    horizontal_separation: 10.0,
    arc_radius: 10.0,
    marker_radius: 5.0,
    stroke_width: 2.0,
};

/// The colour keys the renderer draws, in upstream's order, with the theme variable each one
/// beats (`RAILROAD_COLOUR_KEYS`).
pub const COLOUR_KEYS: [(&str, &str); 11] = [
    ("terminalFill", "railroadTerminalFill"),
    ("terminalStroke", "railroadTerminalStroke"),
    ("terminalTextColor", "railroadTerminalTextColor"),
    ("nonTerminalFill", "railroadNonTerminalFill"),
    ("nonTerminalStroke", "railroadNonTerminalStroke"),
    ("nonTerminalTextColor", "railroadNonTerminalTextColor"),
    ("lineColor", "railroadLineColor"),
    ("markerFill", "railroadMarkerFill"),
    ("specialFill", "railroadSpecialFill"),
    ("specialStroke", "railroadSpecialStroke"),
    ("ruleNameColor", "railroadRuleNameColor"),
];

/// The length keys, in upstream's order (`LENGTH_KEYS`).
pub const LENGTH_KEYS: [&str; 6] = [
    "padding",
    "verticalSeparation",
    "horizontalSeparation",
    "arcRadius",
    "markerRadius",
    "strokeWidth",
];

/// The section read as the layout and renderer read it.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    /// The lengths, unusable ones the defaults.
    pub lengths: Lengths,
    /// The font family, where usable.
    pub family: Option<String>,
    /// The font size, where usable.
    pub size: Option<f64>,
    /// The usable colours, by key (`terminalFill`, …), in [`COLOUR_KEYS`] order.
    pub colours: Vec<(&'static str, String)>,
    /// `useMaxWidth`: anything but `false`.
    pub use_max_width: bool,
    /// What could not be used, as the warning names each.
    pub dropped: Vec<String>,
}

impl Checked {
    /// The config's colour for `key`, where usable.
    pub fn colour(&self, key: &str) -> Option<&str> {
        self.colours
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.as_str())
    }
}

/// JavaScript `String(value)`.
fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => jsnum::to_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|x| match x {
                Value::Null => String::new(),
                x => js_string(x),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// A value as the warning shows it: a string quoted, else `String(v)`.
fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => jsnum::json_string(s),
        _ => js_string(v),
    }
}

/// Upstream's `configLength`: a number, or a string through `parseFloat`, finite, from 0 up
/// to [`MAX_LENGTH`].
pub fn config_length(v: &Value) -> Option<f64> {
    let n = match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => jsnum::parse_float(s),
        _ => f64::NAN,
    };
    (n.is_finite() && (0.0..MAX_LENGTH).contains(&n)).then_some(n)
}

/// A `font-family` value that passes core's style check.
fn check_font_family(v: &Value) -> Option<String> {
    let Value::String(s) = v else { return None };
    let s = js_trim(s);
    if s.is_empty() {
        return None;
    }
    let checked = check_style(&[format!("font-family:{s}")], &mut Vec::new());
    checked.text.str("font-family").map(str::to_owned)
}

impl RailroadConfig {
    /// The value of a key by its upstream name.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match key {
            "useMaxWidth" => self.use_max_width.as_ref(),
            "compactMode" => self.compact_mode.as_ref(),
            "padding" => self.padding.as_ref(),
            "verticalSeparation" => self.vertical_separation.as_ref(),
            "horizontalSeparation" => self.horizontal_separation.as_ref(),
            "arcRadius" => self.arc_radius.as_ref(),
            "strokeWidth" => self.stroke_width.as_ref(),
            "showMarkers" => self.show_markers.as_ref(),
            "markerRadius" => self.marker_radius.as_ref(),
            "fontFamily" => self.font_family.as_ref(),
            "fontSize" => self.font_size.as_ref(),
            "terminalFill" => self.terminal_fill.as_ref(),
            "terminalStroke" => self.terminal_stroke.as_ref(),
            "terminalTextColor" => self.terminal_text_color.as_ref(),
            "nonTerminalFill" => self.non_terminal_fill.as_ref(),
            "nonTerminalStroke" => self.non_terminal_stroke.as_ref(),
            "nonTerminalTextColor" => self.non_terminal_text_color.as_ref(),
            "lineColor" => self.line_color.as_ref(),
            "markerFill" => self.marker_fill.as_ref(),
            "specialFill" => self.special_fill.as_ref(),
            "specialStroke" => self.special_stroke.as_ref(),
            "ruleNameColor" => self.rule_name_color.as_ref(),
            "commentFill" => self.comment_fill.as_ref(),
            "commentStroke" => self.comment_stroke.as_ref(),
            "commentTextColor" => self.comment_text_color.as_ref(),
            _ => None,
        }
    }

    /// The section checked once (`railroadConfig`): what the layout and the renderer read.
    pub fn checked(&self) -> Checked {
        let mut dropped = Vec::new();
        let mut l = DEFAULTS;
        let defaults = [
            DEFAULTS.padding,
            DEFAULTS.vertical_separation,
            DEFAULTS.horizontal_separation,
            DEFAULTS.arc_radius,
            DEFAULTS.marker_radius,
            DEFAULTS.stroke_width,
        ];
        let mut read = defaults;
        for (i, key) in LENGTH_KEYS.iter().enumerate() {
            if let Some(v) = self.get(key) {
                match config_length(v) {
                    Some(n) => read[i] = n,
                    None => dropped.push(format!(
                        "railroad.{key} {} (the default {})",
                        shown(v),
                        jsnum::to_string(defaults[i])
                    )),
                }
            }
        }
        [
            l.padding,
            l.vertical_separation,
            l.horizontal_separation,
            l.arc_radius,
            l.marker_radius,
            l.stroke_width,
        ] = read;
        let mut colours = Vec::new();
        for (key, _) in COLOUR_KEYS {
            let Some(v) = self.get(key) else { continue };
            let colour = match v {
                Value::String(s) => check_css_color(js_trim(s)),
                _ => None,
            };
            match colour {
                Some(c) => colours.push((key, c)),
                None => dropped.push(format!("railroad.{key} {} (the theme's)", shown(v))),
            }
        }
        let family = self.font_family.as_ref().and_then(check_font_family);
        let size = self.font_size.as_ref().and_then(config_length);
        if let Some(v) = &self.font_family
            && family.is_none()
        {
            dropped.push(format!("railroad.fontFamily {} (the theme's)", shown(v)));
        }
        if let Some(v) = &self.font_size
            && size.is_none()
        {
            dropped.push(format!("railroad.fontSize {} (the theme's)", shown(v)));
        }
        Checked {
            lengths: l,
            family,
            size,
            colours,
            use_max_width: self.use_max_width != Some(Value::Bool(false)),
            dropped,
        }
    }
}

impl Checked {
    /// The `RAILROAD_CONFIG_INVALID` message and path, or `None` when everything is usable.
    pub fn warning(&self) -> Option<(String, String)> {
        let first = self.dropped.first()?;
        Some((
            format!(
                "Not usable, so drawn with what each names instead: {}",
                self.dropped.join(", ")
            ),
            first.split(' ').next().unwrap_or_default().to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_as_upstream() {
        let c: RailroadConfig = serde_json::from_value(serde_json::json!({
            "padding": "12px", "arcRadius": -1, "lineColor": "red", "markerFill": "url(x)",
            "fontSize": 20000, "fontFamily": " Courier "
        }))
        .unwrap();
        let k = c.checked();
        assert_eq!(k.lengths.padding, 12.0);
        assert_eq!(k.lengths.arc_radius, 10.0);
        assert_eq!(k.colour("lineColor"), Some("red"));
        assert_eq!(k.family.as_deref(), Some("Courier"));
        assert_eq!(k.size, None);
        assert_eq!(
            k.dropped,
            [
                "railroad.arcRadius -1 (the default 10)",
                "railroad.markerFill \"url(x)\" (the theme's)",
                "railroad.fontSize 20000 (the theme's)"
            ]
        );
        assert_eq!(k.warning().unwrap().1, "railroad.arcRadius");
    }
}
