// Ported from @mermaid-js/diagram-sequence 13.0.0-alpha.2: the `sequence` config keys that
// `src/layout/env.ts`, `src/layout/metrics.ts` and `src/render/render.ts` read.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `sequence` config section.

use naiad_core::jsnum;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `sequence` config section, read as upstream reads it: numbers may be written as
/// strings, numbers outside 0–10000 are clamped or ignored, a JSON `null` is a missing key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct SequenceConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// Draw the participants again below the diagram.
    pub mirror_actors: bool,
    /// Draw self messages with right angles rather than a curve.
    pub right_angles: bool,
    /// Number every message, as `autonumber` does.
    pub show_sequence_numbers: bool,
    /// Leave out participants no message, note or activation names.
    pub hide_unused_participants: bool,
    /// Wrap every label to the participant width.
    pub wrap: bool,
    /// Message label alignment: `left`, `right`, or centred.
    pub message_align: Option<String>,
    /// Note label alignment: `left`, `right`, or centred.
    pub note_align: Option<String>,
    /// Space between participants, in px.
    pub actor_margin: Option<f64>,
    /// Participant width, in px.
    pub width: Option<f64>,
    /// Participant height, in px.
    pub height: Option<f64>,
    /// Activation bar width, in px.
    pub activation_width: Option<f64>,
    /// Padding around wrapped labels, in px.
    pub wrap_padding: Option<f64>,
    /// Fragment tab width, in px.
    pub label_box_width: Option<f64>,
    /// Fragment tab height, in px.
    pub label_box_height: Option<f64>,
    /// Margin left and right of the drawing, in px.
    pub diagram_margin_x: Option<f64>,
    /// Margin above and below the drawing, in px.
    pub diagram_margin_y: Option<f64>,
    /// Extra room below mirrored participants, in px.
    pub bottom_margin_adj: Option<f64>,
    /// Margin around blocks, in px.
    pub box_margin: Option<f64>,
    /// Margin around block labels, in px.
    pub box_text_margin: Option<f64>,
    /// Margin inside notes, in px.
    pub note_margin: Option<f64>,
    /// Participant label font family.
    pub actor_font_family: Option<String>,
    /// Participant label font size (`16`, `"16px"`, `"1.2em"`).
    pub actor_font_size: Option<String>,
    /// Participant label font weight (`bold`, `600`).
    pub actor_font_weight: Option<String>,
    /// Message label font family.
    pub message_font_family: Option<String>,
    /// Message label font size.
    pub message_font_size: Option<String>,
    /// Message label font weight.
    pub message_font_weight: Option<String>,
    /// Note font family.
    pub note_font_family: Option<String>,
    /// Note font size.
    pub note_font_size: Option<String>,
    /// Note font weight.
    pub note_font_weight: Option<String>,
    /// The root `fontSize`, as written: before the theme's for actor, message and note text,
    /// as v12's `setConf` copied it (D620). Not a `sequence` key; set with
    /// [`with_root_font_size`](Self::with_root_font_size).
    #[serde(skip)]
    pub root_font_size: Option<String>,
}

impl Default for SequenceConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`SequenceConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    mirror_actors: Option<Value>,
    right_angles: Option<Value>,
    show_sequence_numbers: Option<Value>,
    hide_unused_participants: Option<Value>,
    wrap: Option<Value>,
    message_align: Option<Value>,
    note_align: Option<Value>,
    actor_margin: Option<Value>,
    width: Option<Value>,
    height: Option<Value>,
    activation_width: Option<Value>,
    wrap_padding: Option<Value>,
    label_box_width: Option<Value>,
    label_box_height: Option<Value>,
    diagram_margin_x: Option<Value>,
    diagram_margin_y: Option<Value>,
    bottom_margin_adj: Option<Value>,
    box_margin: Option<Value>,
    box_text_margin: Option<Value>,
    note_margin: Option<Value>,
    actor_font_family: Option<Value>,
    actor_font_size: Option<Value>,
    actor_font_weight: Option<Value>,
    message_font_family: Option<Value>,
    message_font_size: Option<Value>,
    message_font_weight: Option<Value>,
    note_font_family: Option<Value>,
    note_font_size: Option<Value>,
    note_font_weight: Option<Value>,
}

const MAX_CONFIG: f64 = 1e4;

/// A number or numeric string, finite and not negative, at most 10000.
fn number(v: Option<Value>) -> Option<f64> {
    let n = match v? {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => jsnum::parse_number(&s),
        _ => return None,
    };
    (n.is_finite() && n >= 0.0).then(|| n.min(MAX_CONFIG))
}

/// `=== true`.
fn yes(v: &Option<Value>) -> bool {
    matches!(v, Some(Value::Bool(true)))
}

/// `!== false` (missing and `null` too).
fn not_no(v: &Option<Value>) -> bool {
    !matches!(v, Some(Value::Bool(false)))
}

fn string(v: Option<Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s),
        _ => None,
    }
}

/// A string or a number, as JavaScript's `String(value)` writes it.
fn text(v: Option<Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s),
        Value::Number(n) => n.as_f64().map(jsnum::to_string),
        _ => None,
    }
}

/// A font weight, written so that [`jsnum::parse_number`] reads it as JavaScript's
/// `Number(value)` does: `true` is `1`, `false` and `[]` are `0`, a one-element array is its
/// element, and other arrays and objects are not a number.
fn weight(v: Option<Value>) -> Option<String> {
    fn number_text(v: Value, nested: bool) -> String {
        match v {
            // `Number(["bold"])` is NaN: only a plain string is matched against `bold`.
            Value::String(s) if nested && matches!(s.as_str(), "bold" | "bolder") => "NaN".into(),
            Value::String(s) => s,
            Value::Number(n) => n.as_f64().map_or_else(|| "NaN".into(), jsnum::to_string),
            Value::Bool(b) => if b { "1" } else { "0" }.into(),
            Value::Null => "0".into(),
            Value::Array(mut a) if a.len() <= 1 => {
                a.pop().map_or_else(|| "0".into(), |x| number_text(x, true))
            }
            _ => "NaN".into(),
        }
    }
    v.map(|v| number_text(v, false))
}

impl From<RawConfig> for SequenceConfig {
    fn from(r: RawConfig) -> Self {
        Self {
            use_max_width: not_no(&r.use_max_width),
            mirror_actors: not_no(&r.mirror_actors),
            right_angles: yes(&r.right_angles),
            show_sequence_numbers: yes(&r.show_sequence_numbers),
            hide_unused_participants: yes(&r.hide_unused_participants),
            wrap: yes(&r.wrap),
            message_align: string(r.message_align),
            note_align: string(r.note_align),
            actor_margin: number(r.actor_margin),
            width: number(r.width),
            height: number(r.height),
            activation_width: number(r.activation_width),
            wrap_padding: number(r.wrap_padding),
            label_box_width: number(r.label_box_width),
            label_box_height: number(r.label_box_height),
            diagram_margin_x: number(r.diagram_margin_x),
            diagram_margin_y: number(r.diagram_margin_y),
            bottom_margin_adj: number(r.bottom_margin_adj),
            box_margin: number(r.box_margin),
            box_text_margin: number(r.box_text_margin),
            note_margin: number(r.note_margin),
            actor_font_family: string(r.actor_font_family),
            actor_font_size: text(r.actor_font_size),
            actor_font_weight: weight(r.actor_font_weight),
            message_font_family: string(r.message_font_family),
            message_font_size: text(r.message_font_size),
            message_font_weight: weight(r.message_font_weight),
            note_font_family: string(r.note_font_family),
            note_font_size: text(r.note_font_size),
            note_font_weight: weight(r.note_font_weight),
            root_font_size: None,
        }
    }
}

impl SequenceConfig {
    /// This config with the root `fontSize` (a JSON string or number; anything else is unset).
    #[must_use]
    pub fn with_root_font_size(mut self, value: Option<Value>) -> Self {
        self.root_font_size = text(value);
        self
    }
}
