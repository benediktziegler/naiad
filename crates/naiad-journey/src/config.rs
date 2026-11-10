// Ported from @mermaid-js/diagram-journey 13.0.0-alpha.2: the `journey` config keys that
// `src/layout/metrics.ts`, `src/layout/env.ts` and `src/render/paint.ts` read, and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `journey` config section.

use naiad_core::jsnum;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest length `journey` config may set, in px.
pub const MAX_LENGTH: f64 = 10000.0;

/// A config length: a JSON number from 0 to [`MAX_LENGTH`]. Anything else is kept as written,
/// so the layout can warn about it (`JOURNEY_CONFIG`) and use the default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Length {
    /// A usable length in px.
    Px(f64),
    /// A refused value, as written.
    Refused(Value),
}

impl Length {
    fn read(v: Option<Value>, default: f64) -> Self {
        match v {
            None | Some(Value::Null) => Self::Px(default),
            Some(Value::Number(n)) => match n.as_f64() {
                Some(x) if (0.0..=MAX_LENGTH).contains(&x) => Self::Px(x),
                _ => Self::Refused(Value::Number(n)),
            },
            Some(other) => Self::Refused(other),
        }
    }
}

/// The `journey` config section, read as upstream reads it. A missing key or a JSON `null`
/// takes upstream's default. Lengths that are not numbers from 0 to 10000 fall back to the
/// default with a `JOURNEY_CONFIG` warning; colours and font families are checked when the
/// diagram is drawn. Upstream's other `journey` keys (v12's, which it no longer reads) are not
/// kept: the facade reports them as `OPTION_UNKNOWN` warnings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct JourneyConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The margin left and right of the drawing (default 50).
    pub diagram_margin_x: Length,
    /// The margin above and below the drawing (default 10).
    pub diagram_margin_y: Length,
    /// Where the tasks start when the legend fits left of it (default 150).
    pub left_margin: Length,
    /// Where actor names in the legend wrap (default 360).
    pub max_label_width: Length,
    /// A task's width (default 150).
    pub width: Length,
    /// A task's height (default 50).
    pub height: Length,
    /// The gap between tasks (default 50).
    pub task_margin: Length,
    /// Half the gap between a legend dot's column and its name (default 5).
    pub box_text_margin: Length,
    /// The font family of section and task names.
    pub task_font_family: Option<String>,
    /// The font size of section and task names (a CSS size, or a number in px).
    pub task_font_size: Option<String>,
    /// The title's font family.
    pub title_font_family: Option<String>,
    /// The title's font size (default `4ex`).
    pub title_font_size: Option<String>,
    /// The title's colour (default: the text colour).
    pub title_color: Option<String>,
    /// Colours of section and task names, by section.
    pub section_colours: Option<Vec<Value>>,
    /// Colours of the actors' dots, in place of v12's six.
    pub actor_colours: Option<Vec<Value>>,
}

impl Default for JourneyConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`JourneyConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    diagram_margin_x: Option<Value>,
    diagram_margin_y: Option<Value>,
    left_margin: Option<Value>,
    max_label_width: Option<Value>,
    width: Option<Value>,
    height: Option<Value>,
    task_margin: Option<Value>,
    box_text_margin: Option<Value>,
    task_font_family: Option<Value>,
    task_font_size: Option<Value>,
    title_font_family: Option<Value>,
    title_font_size: Option<Value>,
    title_color: Option<Value>,
    section_colours: Option<Value>,
    actor_colours: Option<Value>,
}

fn text(v: Option<Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s),
        _ => None,
    }
}

/// A font size as `fontSizePx` takes it: a string, or a number as JavaScript writes it.
fn size(v: Option<Value>, default: Option<&str>) -> Option<String> {
    match v {
        None | Some(Value::Null) => default.map(str::to_owned),
        Some(Value::String(s)) => Some(s),
        Some(Value::Number(n)) => n.as_f64().map(jsnum::to_string),
        Some(_) => None,
    }
}

fn list(v: Option<Value>) -> Option<Vec<Value>> {
    match v? {
        Value::Array(a) => Some(a),
        _ => None,
    }
}

impl From<RawConfig> for JourneyConfig {
    fn from(r: RawConfig) -> Self {
        Self {
            use_max_width: !matches!(r.use_max_width, Some(Value::Bool(false))),
            diagram_margin_x: Length::read(r.diagram_margin_x, 50.0),
            diagram_margin_y: Length::read(r.diagram_margin_y, 10.0),
            left_margin: Length::read(r.left_margin, 150.0),
            max_label_width: Length::read(r.max_label_width, 360.0),
            width: Length::read(r.width, 150.0),
            height: Length::read(r.height, 50.0),
            task_margin: Length::read(r.task_margin, 50.0),
            box_text_margin: Length::read(r.box_text_margin, 5.0),
            task_font_family: text(r.task_font_family),
            task_font_size: size(r.task_font_size, None),
            title_font_family: text(r.title_font_family),
            title_font_size: size(r.title_font_size, Some("4ex")),
            title_color: text(r.title_color).or(Some(String::new())),
            section_colours: list(r.section_colours),
            actor_colours: list(r.actor_colours),
        }
    }
}
