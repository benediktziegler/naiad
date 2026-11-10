// Ported from mermaid 12.3.0, `src/diagrams/railroad/styles.ts` (`buildRailroadStyleOptions`
// and its sanitizers) and `railroadTypes.ts` (`DEFAULT_RAILROAD_CONFIG`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `railroad` config section, which all four dialects read.

use naiad_core::jsnum::parse_float;
use naiad_core::preprocess::{is_space, js_trim};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest length naiad accepts (Mermaid 12 has no limit).
pub const MAX_SIZE: f64 = 10_000.0;

/// The `railroad` config section. Read leniently, as v12 reads it: a number may be written as
/// a string (`"12px"`), and a value that is not a finite number from 0 to [`MAX_SIZE`], a
/// colour or a font family (by v12's patterns) is ignored with a `RAILROAD_CONFIG_IGNORED`
/// warning. `None` means the default, which for the font and the colours comes from the theme.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct RailroadConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// Accepted and unused, as in v12.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact_mode: Option<bool>,
    /// The space inside boxes and around the diagram (10).
    pub padding: f64,
    /// The space between stacked alternatives and between rules (8).
    pub vertical_separation: f64,
    /// The space between elements in a sequence (10).
    pub horizontal_separation: f64,
    /// The radius of the tracks' bends (10).
    pub arc_radius: f64,
    /// The font size; the theme's `fontSize` when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    /// The font family; the theme's when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    /// A terminal's fill.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal_fill: Option<String>,
    /// A terminal's border.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal_stroke: Option<String>,
    /// A terminal's text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal_text_color: Option<String>,
    /// A non-terminal's fill.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub non_terminal_fill: Option<String>,
    /// A non-terminal's border.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub non_terminal_stroke: Option<String>,
    /// A non-terminal's (and a special sequence's) text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub non_terminal_text_color: Option<String>,
    /// The tracks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_color: Option<String>,
    /// The width of tracks and borders (2).
    pub stroke_width: f64,
    /// The start and end markers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marker_fill: Option<String>,
    /// Accepted and unused, as in v12.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment_fill: Option<String>,
    /// Accepted and unused, as in v12.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment_stroke: Option<String>,
    /// Accepted and unused, as in v12.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment_text_color: Option<String>,
    /// A special sequence's fill.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub special_fill: Option<String>,
    /// A special sequence's dashed border.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub special_stroke: Option<String>,
    /// The rule names.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule_name_color: Option<String>,
    /// Accepted and unused, as in v12 (the markers are always drawn).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_markers: Option<bool>,
    /// The start and end markers' radius (5).
    pub marker_radius: f64,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for RailroadConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`RailroadConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    compact_mode: Option<Value>,
    padding: Option<Value>,
    vertical_separation: Option<Value>,
    horizontal_separation: Option<Value>,
    arc_radius: Option<Value>,
    font_size: Option<Value>,
    font_family: Option<Value>,
    terminal_fill: Option<Value>,
    terminal_stroke: Option<Value>,
    terminal_text_color: Option<Value>,
    non_terminal_fill: Option<Value>,
    non_terminal_stroke: Option<Value>,
    non_terminal_text_color: Option<Value>,
    line_color: Option<Value>,
    stroke_width: Option<Value>,
    marker_fill: Option<Value>,
    comment_fill: Option<Value>,
    comment_stroke: Option<Value>,
    comment_text_color: Option<Value>,
    special_fill: Option<Value>,
    special_stroke: Option<Value>,
    rule_name_color: Option<Value>,
    show_markers: Option<Value>,
    marker_radius: Option<Value>,
}

/// v12's `COLOR_VALUE_PATTERN`: a hex colour, a colour function of digits, blanks and
/// `%+,./-`, or a word.
fn is_color(v: &str) -> bool {
    if let Some(hex) = v.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    if !v.is_empty() && v.bytes().all(|b| b.is_ascii_alphabetic()) {
        return true;
    }
    let lower = v.to_ascii_lowercase();
    [
        "rgba", "rgb", "hsla", "hsl", "hwb", "lab", "lch", "oklab", "oklch",
    ]
    .iter()
    .any(|f| {
        lower
            .strip_prefix(f)
            .and_then(|r| r.strip_prefix('('))
            .and_then(|r| r.strip_suffix(')'))
            .is_some_and(|args| {
                !args.is_empty()
                    && args
                        .chars()
                        .all(|c| c.is_ascii_digit() || is_space(c) || "%+,./-".contains(c))
            })
    })
}

/// v12's `FONT_FAMILY_PATTERN`: `/^[\w "',.-]+$/`.
fn is_font_family(v: &str) -> bool {
    !v.is_empty()
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_ \"',.-".contains(&b))
}

struct Reader(Vec<String>);

impl Reader {
    fn refuse<T>(&mut self, key: &str, default: T) -> T {
        self.0.push(format!("railroad.{key}"));
        default
    }

    /// `sanitizeNumberValue`: a number, or a string read with `parseFloat`.
    fn number(&mut self, key: &str, v: Option<Value>) -> Option<f64> {
        let x = match v {
            None | Some(Value::Null) => return None,
            Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
            Some(Value::String(s)) => parse_float(&s),
            Some(_) => f64::NAN,
        };
        if x.is_finite() && (0.0..=MAX_SIZE).contains(&x) {
            Some(x)
        } else {
            self.refuse(key, None)
        }
    }

    fn length(&mut self, key: &str, v: Option<Value>, default: f64) -> f64 {
        self.number(key, v).unwrap_or(default)
    }

    fn flag(&mut self, key: &str, v: Option<Value>) -> Option<bool> {
        match v {
            None | Some(Value::Null) => None,
            Some(Value::Bool(b)) => Some(b),
            Some(_) => self.refuse(key, None),
        }
    }

    fn text(&mut self, key: &str, v: Option<Value>, ok: fn(&str) -> bool) -> Option<String> {
        match v {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if ok(js_trim(&s)) => Some(js_trim(&s).to_owned()),
            Some(_) => self.refuse(key, None),
        }
    }
}

impl From<RawConfig> for RailroadConfig {
    fn from(r: RawConfig) -> Self {
        let mut rd = Reader(Vec::new());
        let color = |rd: &mut Reader, key: &str, v| rd.text(key, v, is_color);
        Self {
            use_max_width: rd.flag("useMaxWidth", r.use_max_width).unwrap_or(true),
            compact_mode: rd.flag("compactMode", r.compact_mode),
            padding: rd.length("padding", r.padding, 10.0),
            vertical_separation: rd.length("verticalSeparation", r.vertical_separation, 8.0),
            horizontal_separation: rd.length("horizontalSeparation", r.horizontal_separation, 10.0),
            arc_radius: rd.length("arcRadius", r.arc_radius, 10.0),
            font_size: rd.number("fontSize", r.font_size),
            font_family: rd.text("fontFamily", r.font_family, is_font_family),
            terminal_fill: color(&mut rd, "terminalFill", r.terminal_fill),
            terminal_stroke: color(&mut rd, "terminalStroke", r.terminal_stroke),
            terminal_text_color: color(&mut rd, "terminalTextColor", r.terminal_text_color),
            non_terminal_fill: color(&mut rd, "nonTerminalFill", r.non_terminal_fill),
            non_terminal_stroke: color(&mut rd, "nonTerminalStroke", r.non_terminal_stroke),
            non_terminal_text_color: color(
                &mut rd,
                "nonTerminalTextColor",
                r.non_terminal_text_color,
            ),
            line_color: color(&mut rd, "lineColor", r.line_color),
            stroke_width: rd.length("strokeWidth", r.stroke_width, 2.0),
            marker_fill: color(&mut rd, "markerFill", r.marker_fill),
            comment_fill: color(&mut rd, "commentFill", r.comment_fill),
            comment_stroke: color(&mut rd, "commentStroke", r.comment_stroke),
            comment_text_color: color(&mut rd, "commentTextColor", r.comment_text_color),
            special_fill: color(&mut rd, "specialFill", r.special_fill),
            special_stroke: color(&mut rd, "specialStroke", r.special_stroke),
            rule_name_color: color(&mut rd, "ruleNameColor", r.rule_name_color),
            show_markers: rd.flag("showMarkers", r.show_markers),
            marker_radius: rd.length("markerRadius", r.marker_radius, 5.0),
            refused: rd.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: RailroadConfig = serde_json::from_value(serde_json::json!({
            "padding": "12px",
            "arcRadius": -1,
            "fontSize": null,
            "terminalFill": " #abc ",
            "lineColor": "url(#x)",
            "specialStroke": "rgb(1, 2, 3)",
            "fontFamily": "monospace",
            "useMaxWidth": false,
        }))
        .unwrap();
        assert_eq!(c.padding, 12.0);
        assert_eq!(c.arc_radius, 10.0);
        assert_eq!(c.font_size, None);
        assert_eq!(c.terminal_fill.as_deref(), Some("#abc"));
        assert_eq!(c.line_color, None);
        assert_eq!(c.special_stroke.as_deref(), Some("rgb(1, 2, 3)"));
        assert_eq!(c.font_family.as_deref(), Some("monospace"));
        assert!(!c.use_max_width);
        assert_eq!(c.refused, ["railroad.arcRadius", "railroad.lineColor"]);
    }

    #[test]
    fn round_trips() {
        let c = RailroadConfig {
            padding: 4.0,
            font_size: Some(20.0),
            rule_name_color: Some("red".into()),
            ..RailroadConfig::default()
        };
        let back: RailroadConfig =
            serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
