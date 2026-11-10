// Ported from @mermaid-js/diagram-packet 13.0.0-alpha.1, `src/config.ts` and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `packet` config section. It keeps the values as given (so front matter and `%%{init}%%`
//! round-trip), and [`PacketConfig::checked`] reads them as upstream's `packetConfig` does: a
//! length that is not a finite number at least its minimum (a whole number for `bitsPerRow`)
//! is the default, with a `PACKET_CONFIG_INVALID` warning.

use naiad_core::jsnum;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `packet` config section as given; unset keys take upstream's defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PacketConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`); only `false` turns
    /// it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// A row's height (32).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_height: Option<Value>,
    /// A bit's width (32).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bit_width: Option<Value>,
    /// The bits in a row (32).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bits_per_row: Option<Value>,
    /// Write the first and last bit number over each block (true).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_bits: Option<Value>,
    /// `ascending` (the default) or `descending`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bit_order: Option<Value>,
    /// The gap between blocks in a row (5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding_x: Option<Value>,
    /// The gap between rows (5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding_y: Option<Value>,
}

/// The options a packet render uses, each checked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PacketOptions {
    /// A row's height.
    pub row_height: f64,
    /// A bit's width.
    pub bit_width: f64,
    /// The bits in a row: a whole number, 1 or more.
    pub bits_per_row: f64,
    /// Whether bit numbers are drawn.
    pub show_bits: bool,
    /// Whether bits are numbered from the right.
    pub descending: bool,
    /// The gap between blocks in a row.
    pub padding_x: f64,
    /// The gap between rows.
    pub padding_y: f64,
}

/// Upstream's defaults (`configDefaults`, less `useMaxWidth`).
pub const DEFAULTS: PacketOptions = PacketOptions {
    row_height: 32.0,
    bit_width: 32.0,
    bits_per_row: 32.0,
    show_bits: true,
    descending: false,
    padding_x: 5.0,
    padding_y: 5.0,
};

/// A config value upstream could not use: its key and the warning's message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The key, as `rowHeight`.
    pub key: &'static str,
    /// The `PACKET_CONFIG_INVALID` message.
    pub message: String,
}

/// `configNumber`: a number, or a non-blank string read as JavaScript's `Number` does.
fn config_number(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) if !naiad_core::preprocess::js_trim(s).is_empty() => {
            jsnum::parse_number(s)
        }
        _ => f64::NAN,
    }
}

/// How a message shows a value: a string in quotes, else its JSON.
fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => format!("\"{s}\""),
        Value::Number(n) => jsnum::to_string(n.as_f64().unwrap_or(f64::NAN)),
        other => js_json(other),
    }
}

/// JavaScript's `JSON.stringify(v)`: numbers as JavaScript writes them (`2`, not `2.0`).
fn js_json(v: &Value) -> String {
    match v {
        Value::Number(n) => jsnum::to_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(js_json).collect();
            format!("[{}]", items.join(","))
        }
        Value::Object(map) => {
            let entries: Vec<String> = map
                .iter()
                .map(|(k, v)| format!("{}:{}", js_json(&Value::String(k.clone())), js_json(v)))
                .collect();
            format!("{{{}}}", entries.join(","))
        }
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// JavaScript `Boolean(v)`.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

impl PacketConfig {
    /// Whether the SVG scales to its container: unless `useMaxWidth` is `false`.
    pub fn use_max_width(&self) -> bool {
        self.use_max_width != Some(Value::Bool(false))
    }

    /// The checked options and the values that could not be used (upstream's `packetConfig`).
    pub fn checked(&self) -> (PacketOptions, Vec<Problem>) {
        let mut out = DEFAULTS;
        let mut problems = Vec::new();
        let mut length =
            |key: &'static str, value: &Option<Value>, min: f64, whole: bool, slot: &mut f64| {
                let Some(value) = value else {
                    return;
                };
                let n = config_number(value);
                if n.is_finite() && n >= min && (!whole || n.fract() == 0.0) {
                    *slot = n;
                    return;
                }
                let wants = match (min, whole) {
                    (_, true) => "a whole number of 1 or more",
                    (0.0, _) => "a number of 0 or more",
                    _ => "a number of 1 or more",
                };
                problems.push(Problem {
                    key,
                    message: format!(
                        "packet.{key} is {}, not {wants}; using the default {}.",
                        shown(value),
                        jsnum::to_string(*slot)
                    ),
                });
            };
        length(
            "rowHeight",
            &self.row_height,
            1.0,
            false,
            &mut out.row_height,
        );
        length("bitWidth", &self.bit_width, 1.0, false, &mut out.bit_width);
        length(
            "bitsPerRow",
            &self.bits_per_row,
            1.0,
            true,
            &mut out.bits_per_row,
        );
        length("paddingX", &self.padding_x, 0.0, false, &mut out.padding_x);
        length("paddingY", &self.padding_y, 0.0, false, &mut out.padding_y);
        if let Some(v) = &self.show_bits {
            out.show_bits = truthy(v);
        }
        if let Some(v) = &self.bit_order {
            out.descending = v.as_str() == Some("descending");
        }
        (out, problems)
    }
}
