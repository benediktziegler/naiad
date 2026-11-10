// Ported from @mermaid-js/diagram-radar 13.0.0-alpha.1, `src/config.ts` and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `radar` config section. It keeps the values as given (so front matter and `%%{init}%%`
//! round-trip), and [`RadarConfig::checked`] reads them as upstream's `radarLayoutConfig`
//! does: a value it cannot use is the default, with a `RADAR_CONFIG_INVALID` warning.

use naiad_core::jsnum;
use naiad_core::preprocess::js_trim;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `radar` config section as given; unset keys take upstream's defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RadarConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`); only `false` turns
    /// it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// The chart's width (600), a number of 1 or more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<Value>,
    /// The chart's height (600), a number of 1 or more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<Value>,
    /// The space above the chart (50), a number of 0 or more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_top: Option<Value>,
    /// The space right of the chart (50), a number of 0 or more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_right: Option<Value>,
    /// The space below the chart (50), a number of 0 or more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_bottom: Option<Value>,
    /// The space left of the chart (50), a number of 0 or more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_left: Option<Value>,
    /// The axes' length in radii (1), a number of 0 or more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis_scale_factor: Option<Value>,
    /// The axis labels' distance in radii (1.05), a number of 0 or more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis_label_factor: Option<Value>,
    /// How round the curves are (0.17), a number from 0 to 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve_tension: Option<Value>,
}

/// The options a radar layout uses, each checked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadarOptions {
    /// The chart's width.
    pub width: f64,
    /// The chart's height.
    pub height: f64,
    /// The space above the chart.
    pub margin_top: f64,
    /// The space right of the chart.
    pub margin_right: f64,
    /// The space below the chart.
    pub margin_bottom: f64,
    /// The space left of the chart.
    pub margin_left: f64,
    /// The axes' length in radii.
    pub axis_scale_factor: f64,
    /// The axis labels' distance in radii.
    pub axis_label_factor: f64,
    /// How round the curves are.
    pub curve_tension: f64,
}

/// Upstream's defaults (`configDefaults`, less `useMaxWidth`).
pub const DEFAULTS: RadarOptions = RadarOptions {
    width: 600.0,
    height: 600.0,
    margin_top: 50.0,
    margin_right: 50.0,
    margin_bottom: 50.0,
    margin_left: 50.0,
    axis_scale_factor: 1.0,
    axis_label_factor: 1.05,
    curve_tension: 0.17,
};

/// A config value upstream could not use: the `RADAR_CONFIG_INVALID` warning's message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The message: `radar.width is "x", not a number of 1 or more; using the default 600`.
    pub message: String,
}

/// A value as upstream's message shows it: a string quoted, else `JSON.stringify`.
fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => format!("\"{s}\""),
        Value::Number(n) => jsnum::to_string(n.as_f64().unwrap_or(f64::NAN)),
        _ => jsnum::json_stringify(v),
    }
}

/// Upstream's `configNumber`: a finite number, or a non-blank string that reads as one.
fn config_number(v: &Value) -> Option<f64> {
    let n = match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) if !js_trim(s).is_empty() => jsnum::parse_number(s),
        _ => f64::NAN,
    };
    n.is_finite().then_some(n)
}

/// A schema range: the least and the largest value, and what the message says it wants.
type Range = (f64, f64, &'static str);

/// A key to check: its name, its value, its range, its default and where the result goes.
type Key<'a> = (&'static str, &'a Option<Value>, Range, f64, &'a mut f64);

impl RadarConfig {
    /// Whether the SVG scales to its container: anything but `false`.
    pub fn use_max_width(&self) -> bool {
        self.use_max_width != Some(Value::Bool(false))
    }

    /// The checked options and the values that could not be used, in upstream's order.
    pub fn checked(&self) -> (RadarOptions, Vec<Problem>) {
        const AT_LEAST_1: Range = (1.0, f64::INFINITY, "a number of 1 or more");
        const AT_LEAST_0: Range = (0.0, f64::INFINITY, "a number of 0 or more");
        const UNIT: Range = (0.0, 1.0, "a number from 0 to 1");
        let mut out = DEFAULTS;
        let mut problems = Vec::new();
        let d = DEFAULTS;
        let keys: [Key<'_>; 9] = [
            ("width", &self.width, AT_LEAST_1, d.width, &mut out.width),
            (
                "height",
                &self.height,
                AT_LEAST_1,
                d.height,
                &mut out.height,
            ),
            (
                "marginTop",
                &self.margin_top,
                AT_LEAST_0,
                d.margin_top,
                &mut out.margin_top,
            ),
            (
                "marginRight",
                &self.margin_right,
                AT_LEAST_0,
                d.margin_right,
                &mut out.margin_right,
            ),
            (
                "marginBottom",
                &self.margin_bottom,
                AT_LEAST_0,
                d.margin_bottom,
                &mut out.margin_bottom,
            ),
            (
                "marginLeft",
                &self.margin_left,
                AT_LEAST_0,
                d.margin_left,
                &mut out.margin_left,
            ),
            (
                "axisScaleFactor",
                &self.axis_scale_factor,
                AT_LEAST_0,
                d.axis_scale_factor,
                &mut out.axis_scale_factor,
            ),
            (
                "axisLabelFactor",
                &self.axis_label_factor,
                AT_LEAST_0,
                d.axis_label_factor,
                &mut out.axis_label_factor,
            ),
            (
                "curveTension",
                &self.curve_tension,
                UNIT,
                d.curve_tension,
                &mut out.curve_tension,
            ),
        ];
        for (key, value, (min, max, wants), default, slot) in keys {
            // The core drops a `null` before the plugin sees it.
            let Some(v) = value.as_ref().filter(|v| !v.is_null()) else {
                continue;
            };
            match config_number(v) {
                Some(n) if n >= min && n <= max => *slot = n,
                _ => problems.push(Problem {
                    message: format!(
                        "radar.{key} is {}, not {wants}; using the default {}",
                        shown(v),
                        jsnum::to_string(default)
                    ),
                }),
            }
        }
        (out, problems)
    }
}
