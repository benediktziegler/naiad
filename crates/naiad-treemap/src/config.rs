// Ported from @mermaid-js/diagram-treemap 13.0.0-alpha.1, `src/config.ts`, `src/options.ts`
// and `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `treemap` config section. It keeps the values as given (so front matter and
//! `%%{init}%%` round-trip), and [`TreemapConfig::checked`] reads them as upstream's
//! `treemapLayoutConfig` does: a value it cannot use is the default, with a
//! `TREEMAP_CONFIG_INVALID` warning.

use naiad_core::jsnum;
use naiad_core::preprocess::js_trim;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A config value the layout could not use.
pub const TREEMAP_CONFIG_INVALID: &str = "TREEMAP_CONFIG_INVALID";

/// The `treemap` config section as given; unset keys take upstream's defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TreemapConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`); a falsy value turns
    /// it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// The space between a section's rows (10), a number of 0 or more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<Value>,
    /// The space around the drawing (8), a number of 0 or more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagram_padding: Option<Value>,
    /// Print the values (true); only `false` turns it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_values: Option<Value>,
    /// A tenth of the canvas width (100), a number of 0 or more; 0 is a 960 px canvas.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_width: Option<Value>,
    /// A tenth of the canvas height (40), a number of 0 or more; 0 is a 500 px canvas.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_height: Option<Value>,
    /// Read but unused, as upstream (1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<Value>,
    /// Read but unused, as upstream (12).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_font_size: Option<Value>,
    /// Read but unused, as upstream (14).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_font_size: Option<Value>,
    /// The d3-format specifier of the values (`,`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_format: Option<Value>,
}

/// The options a treemap layout uses, each checked.
#[derive(Debug, Clone, PartialEq)]
pub struct TreemapOptions {
    /// A tenth of the canvas width.
    pub node_width: f64,
    /// A tenth of the canvas height.
    pub node_height: f64,
    /// The space between a section's rows.
    pub padding: f64,
    /// The space around the drawing.
    pub diagram_padding: f64,
    /// Whether values are printed.
    pub show_values: bool,
    /// The d3-format specifier of the values.
    pub value_format: String,
}

/// Upstream's defaults for the lengths.
pub const NODE_WIDTH: f64 = 100.0;
/// The default `nodeHeight`.
pub const NODE_HEIGHT: f64 = 40.0;
/// The default `padding`.
pub const PADDING: f64 = 10.0;
/// The default `diagramPadding`.
pub const DIAGRAM_PADDING: f64 = 8.0;
/// The default `valueFormat`.
pub const VALUE_FORMAT: &str = ",";

/// A value as upstream's message shows it: a string quoted, else `JSON.stringify`.
fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => format!("\"{s}\""),
        Value::Number(n) => jsnum::to_string(n.as_f64().unwrap_or(f64::NAN)),
        _ => jsnum::json_stringify(v),
    }
}

/// Upstream's `configNumber`: a number, or a non-blank string that reads as one; else NaN.
fn config_number(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) if !js_trim(s).is_empty() => jsnum::parse_number(s),
        _ => f64::NAN,
    }
}

/// JavaScript `Boolean(value)`.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// A value upstream sees: the core drops a `null` before the plugin reads the section.
fn given(v: &Option<Value>) -> Option<&Value> {
    v.as_ref().filter(|v| !v.is_null())
}

impl TreemapConfig {
    /// Whether the SVG scales to its container (v12's `useMaxWidth`: only a falsy value turns
    /// it off).
    pub fn use_max_width(&self) -> bool {
        given(&self.use_max_width).is_none_or(truthy)
    }

    /// The checked options and the messages of the values that could not be used, in
    /// upstream's order.
    pub fn checked(&self) -> (TreemapOptions, Vec<String>) {
        let mut problems = Vec::new();
        let mut length = |key: &str, value: &Option<Value>, default: f64| -> f64 {
            let Some(v) = given(value) else {
                return default;
            };
            let n = config_number(v);
            if n.is_finite() && n >= 0.0 {
                n
            } else {
                problems.push(format!(
                    "treemap.{key} is {}, not a number of 0 or more; using the default {}",
                    shown(v),
                    jsnum::to_string(default)
                ));
                default
            }
        };
        let node_width = length("nodeWidth", &self.node_width, NODE_WIDTH);
        let node_height = length("nodeHeight", &self.node_height, NODE_HEIGHT);
        let padding = length("padding", &self.padding, PADDING);
        let diagram_padding = length("diagramPadding", &self.diagram_padding, DIAGRAM_PADDING);
        let value_format = match given(&self.value_format) {
            None => VALUE_FORMAT.to_owned(),
            Some(Value::String(s)) if s.is_empty() => VALUE_FORMAT.to_owned(),
            Some(Value::String(s)) => s.clone(),
            Some(v) => {
                problems.push(format!(
                    "treemap.valueFormat is {}, not a d3-format specifier; using the default \
                     \"{VALUE_FORMAT}\"",
                    shown(v)
                ));
                VALUE_FORMAT.to_owned()
            }
        };
        let show_values = given(&self.show_values) != Some(&Value::Bool(false));
        (
            TreemapOptions {
                node_width,
                node_height,
                padding,
                diagram_padding,
                show_values,
                value_format,
            },
            problems,
        )
    }
}
