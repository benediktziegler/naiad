// Ported from @mermaid-js/diagram-wardley 13.0.0-alpha.1, `src/config.ts` and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `wardley-beta` config section. It keeps the values as given (so front matter and
//! `%%{init}%%` round-trip), and reads them as upstream does: a length is a number, or a
//! string that reads as one, in its range, else its default with a `WARDLEY_CONFIG_INVALID`
//! warning; a flag is the value's truth.

use naiad_core::jsnum::{json_stringify, parse_number, to_string as js_string};
use naiad_core::preprocess::js_trim;
use naiad_core::{Diagnostic, Range};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::Size;

/// A `wardley-beta` option or a `size` the layout cannot draw, replaced by a default.
pub const WARDLEY_CONFIG_INVALID: &str = "WARDLEY_CONFIG_INVALID";

/// The config section's name: v12's.
pub const SECTION: &str = "wardley-beta";

/// The `wardley-beta` config section as given; unset keys take upstream's defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WardleyConfig {
    /// Scale the SVG to its container (true).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// v12's per-diagram theme, which wins over the root `theme`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<Value>,
    /// The canvas width (900 px), unless the map has a `size`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<Value>,
    /// The canvas height (600 px).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<Value>,
    /// The space around the chart (48 px).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<Value>,
    /// A component's radius (6 px).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_radius: Option<Value>,
    /// How far a component's label sits from it (8 px).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_label_offset: Option<Value>,
    /// The axis labels' font size (12 px); stage labels are 2 smaller, the title 5 % larger.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis_font_size: Option<Value>,
    /// The node and link labels' font size (10 px).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_font_size: Option<Value>,
    /// Draw the grid of quarters (false).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_grid: Option<Value>,
}

/// The options the layout reads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutConfig {
    /// The canvas width.
    pub width: f64,
    /// The canvas height.
    pub height: f64,
    /// The space around the chart.
    pub padding: f64,
    /// A component's radius.
    pub node_radius: f64,
    /// A component label's offset.
    pub node_label_offset: f64,
    /// The axis font size.
    pub axis_font_size: f64,
    /// The label font size.
    pub label_font_size: f64,
    /// Draw the grid.
    pub show_grid: bool,
}

/// JavaScript's `Boolean(value)`.
fn truth(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// A finite number, or a string that reads as one.
fn config_number(v: &Value) -> Option<f64> {
    let n = match v {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) if !js_trim(s).is_empty() => parse_number(s),
        _ => return None,
    };
    n.is_finite().then_some(n)
}

/// How a value is named in a warning.
fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => format!("\"{s}\""),
        _ => json_stringify(v),
    }
}

/// The range a length must be in: its minimum, whether it is exclusive, and what it says.
#[derive(Clone, Copy)]
struct Bound(f64, bool, &'static str);

const AT_LEAST_1: Bound = Bound(1.0, false, "a number of 1 or more");
const AT_LEAST_0: Bound = Bound(0.0, false, "a number of 0 or more");
const ABOVE_0: Bound = Bound(0.0, true, "a number above 0");

fn in_range(n: f64, b: Bound) -> bool {
    if b.1 { n > b.0 } else { n >= b.0 }
}

const DEFAULT_PADDING: f64 = 48.0;

/// Reads lengths, recording which keys it warned about.
struct Reader<'a> {
    warn: &'a mut Vec<Diagnostic>,
    warned: Vec<&'static str>,
}

impl Reader<'_> {
    fn length(&mut self, key: &'static str, v: Option<&Value>, b: Bound, default: f64) -> f64 {
        let Some(v) = v else {
            return default;
        };
        if let Some(n) = config_number(v).filter(|&n| in_range(n, b)) {
            return n;
        }
        self.warned.push(key);
        self.warning(format!(
            "{SECTION}.{key} is {}, not {}; using the default {}",
            shown(v),
            b.2,
            js_string(default)
        ));
        default
    }

    fn warning(&mut self, message: String) {
        self.warn.push(Diagnostic::warning(
            WARDLEY_CONFIG_INVALID,
            message,
            Range::default(),
        ));
    }
}

impl WardleyConfig {
    /// `useMaxWidth`, as v12 read it: unset or truthy scales to the container.
    pub fn use_max_width(&self) -> bool {
        self.use_max_width.as_ref().is_none_or(truth)
    }

    /// The layout's options from the section and the map's `size`, each checked: the canvas
    /// is the `size`'s, else the config's. Warns about what it replaces.
    pub fn layout(&self, size: Option<&Size>, warn: &mut Vec<Diagnostic>) -> LayoutConfig {
        let mut r = Reader {
            warn,
            warned: Vec::new(),
        };
        let mut width = r.length("width", self.width.as_ref(), AT_LEAST_1, 900.0);
        let mut height = r.length("height", self.height.as_ref(), AT_LEAST_1, 600.0);
        if let Some(size) = size {
            let mut bad = Vec::new();
            if in_range(size.width, AT_LEAST_1) {
                width = size.width;
            } else {
                bad.push("width");
            }
            if in_range(size.height, AT_LEAST_1) {
                height = size.height;
            } else {
                bad.push("height");
            }
            if !bad.is_empty() {
                r.warning(format!(
                    "size [{}, {}] has a {} below 1; using {} × {}",
                    js_string(size.width),
                    js_string(size.height),
                    bad.join(" and a "),
                    js_string(width),
                    js_string(height)
                ));
            }
        }
        let given = r.length(
            "padding",
            self.padding.as_ref(),
            AT_LEAST_0,
            DEFAULT_PADDING,
        );
        // A padding that leaves a chart: as given, else the default, else 0.
        let fits = |p: f64| p * 2.0 < width.min(height);
        let padding = if fits(given) {
            given
        } else {
            let used = if fits(DEFAULT_PADDING) {
                DEFAULT_PADDING
            } else {
                0.0
            };
            // One warning per key: a padding already reported falls back without a second.
            if !r.warned.contains(&"padding") {
                r.warning(format!(
                    "the padding {} leaves no chart on a {} × {} canvas; using {}",
                    js_string(given),
                    js_string(width),
                    js_string(height),
                    js_string(used)
                ));
            }
            used
        };
        LayoutConfig {
            width,
            height,
            padding,
            node_radius: r.length("nodeRadius", self.node_radius.as_ref(), ABOVE_0, 6.0),
            node_label_offset: r.length(
                "nodeLabelOffset",
                self.node_label_offset.as_ref(),
                AT_LEAST_0,
                8.0,
            ),
            axis_font_size: r.length(
                "axisFontSize",
                self.axis_font_size.as_ref(),
                AT_LEAST_0,
                12.0,
            ),
            label_font_size: r.length(
                "labelFontSize",
                self.label_font_size.as_ref(),
                AT_LEAST_0,
                10.0,
            ),
            show_grid: self.show_grid.as_ref().is_some_and(truth),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_leniently() {
        let c: WardleyConfig = serde_json::from_value(json!({
            "useMaxWidth": "",
            "width": "300",
            "height": 0,
            "padding": 400,
            "showGrid": "no",
        }))
        .unwrap();
        assert!(!c.use_max_width());
        let mut w = Vec::new();
        let o = c.layout(None, &mut w);
        assert_eq!((o.width, o.height, o.padding), (300.0, 600.0, 48.0));
        assert!(o.show_grid);
        let codes: Vec<&str> = w.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(
            codes,
            [
                "wardley-beta.height is 0, not a number of 1 or more; using the default 600",
                "the padding 400 leaves no chart on a 300 × 600 canvas; using 48"
            ]
        );
    }
}
