// Ported from @mermaid-js/diagram-xychart 13.0.0-alpha.2, `src/config.ts` and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `xyChart` config section. It keeps the values as given (so front matter and
//! `%%{init}%%` round-trip), and reads them as upstream does: a number or boolean key when it
//! has its default's type (a number also as a numeric string); any other value warns once and
//! keeps the default.

use naiad_core::jsnum;
use naiad_core::preprocess::js_trim;
use naiad_core::{Diagnostic, Range};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::model::Orientation;

/// A config value the chart cannot use: it draws with the default instead.
pub const XYCHART_CONFIG_INVALID: &str = "XYCHART_CONFIG_INVALID";

/// v12's config section name (the diagram's id is `xychart`).
pub const XYCHART_SECTION: &str = "xyChart";

/// The `xyChart` config section as given; unset keys take upstream's defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct XyChartConfig {
    /// Scale the SVG to its container (true).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// The canvas width (700 px).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<Value>,
    /// The canvas height (500 px).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<Value>,
    /// The title's font size (20 px).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_font_size: Option<Value>,
    /// The space above and below the title (10 px).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_padding: Option<Value>,
    /// Write each bar's value on it (false).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_data_label: Option<Value>,
    /// Write the values past the bars' ends (false).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_data_label_outside_bar: Option<Value>,
    /// Draw the title (true).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_title: Option<Value>,
    /// Draw the legend of named plots (true).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_legend: Option<Value>,
    /// The legend's font size (14 px).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend_font_size: Option<Value>,
    /// The space around the legend (10 px).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend_padding: Option<Value>,
    /// The x axis (an object of [`AxisOptions`] keys).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x_axis: Option<Value>,
    /// The y axis (an object of [`AxisOptions`] keys).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y_axis: Option<Value>,
    /// `vertical` (the default) or `horizontal`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart_orientation: Option<Value>,
    /// The share of the canvas the plot reserves before the rest is laid out (50 %).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plot_reserved_space_percent: Option<Value>,
}

/// An axis's options.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AxisOptions {
    /// Draw the tick labels.
    pub show_label: bool,
    /// The tick labels' font size.
    pub label_font_size: f64,
    /// The space around the tick labels.
    pub label_padding: f64,
    /// Draw the axis title.
    pub show_title: bool,
    /// The axis title's font size.
    pub title_font_size: f64,
    /// The space around the axis title.
    pub title_padding: f64,
    /// Draw the ticks.
    pub show_tick: bool,
    /// The ticks' length.
    pub tick_length: f64,
    /// The ticks' stroke width.
    pub tick_width: f64,
    /// Draw the axis line.
    pub show_axis_line: bool,
    /// The axis line's stroke width.
    pub axis_line_width: f64,
    /// The labels' rotation in degrees, within ±90 (else 0).
    pub label_rotation: f64,
}

/// The options the layout reads, each checked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// `useMaxWidth`.
    pub use_max_width: bool,
    /// `width`.
    pub width: f64,
    /// `height`.
    pub height: f64,
    /// `titleFontSize`.
    pub title_font_size: f64,
    /// `titlePadding`.
    pub title_padding: f64,
    /// `showDataLabel`.
    pub show_data_label: bool,
    /// `showDataLabelOutsideBar`.
    pub show_data_label_outside_bar: bool,
    /// `showTitle`.
    pub show_title: bool,
    /// `showLegend`.
    pub show_legend: bool,
    /// `legendFontSize`.
    pub legend_font_size: f64,
    /// `legendPadding`.
    pub legend_padding: f64,
    /// `plotReservedSpacePercent`.
    pub plot_reserved_space_percent: f64,
    /// `chartOrientation`.
    pub chart_orientation: Orientation,
    /// `xAxis`.
    pub x_axis: AxisOptions,
    /// `yAxis`.
    pub y_axis: AxisOptions,
}

/// A default: a boolean or a number.
#[derive(Clone, Copy)]
enum D {
    B(bool),
    N(f64),
}

const TOP: [(&str, D); 12] = [
    ("useMaxWidth", D::B(true)),
    ("width", D::N(700.0)),
    ("height", D::N(500.0)),
    ("titleFontSize", D::N(20.0)),
    ("titlePadding", D::N(10.0)),
    ("showDataLabel", D::B(false)),
    ("showDataLabelOutsideBar", D::B(false)),
    ("showTitle", D::B(true)),
    ("showLegend", D::B(true)),
    ("legendFontSize", D::N(14.0)),
    ("legendPadding", D::N(10.0)),
    ("plotReservedSpacePercent", D::N(50.0)),
];

const AXIS: [(&str, D); 12] = [
    ("showLabel", D::B(true)),
    ("labelFontSize", D::N(14.0)),
    ("labelPadding", D::N(5.0)),
    ("showTitle", D::B(true)),
    ("titleFontSize", D::N(16.0)),
    ("titlePadding", D::N(5.0)),
    ("showTick", D::B(true)),
    ("tickLength", D::N(5.0)),
    ("tickWidth", D::N(2.0)),
    ("showAxisLine", D::B(true)),
    ("axisLineWidth", D::N(2.0)),
    ("labelRotation", D::N(0.0)),
];

/// A finite number, or a string that reads as one; else `None`.
pub fn config_number(value: &Value) -> Option<f64> {
    let n = match value {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) if !js_trim(s).is_empty() => jsnum::parse_number(s),
        _ => f64::NAN,
    };
    n.is_finite().then_some(n)
}

/// A value as a warning quotes it.
fn quoted(value: &Value) -> String {
    match value {
        Value::String(s) => format!("\"{s}\""),
        other => jsnum::json_stringify(other),
    }
}

/// One `XYCHART_CONFIG_INVALID` warning: `path` is `value`, not `wants`; `fallback` is drawn.
fn invalid(path: &str, value: &Value, wants: &str, fallback: &str) -> Diagnostic {
    Diagnostic::warning(
        XYCHART_CONFIG_INVALID,
        format!("{path} is {}, not {wants}; using {fallback}", quoted(value)),
        Range::default(),
    )
}

/// `defaults` with each key of `given` taken when it has the default's type; any other value
/// warns once and keeps the default.
fn read<const N: usize>(
    defaults: &[(&str, D); N],
    given: Option<&Map<String, Value>>,
    path: &str,
    warnings: &mut Vec<Diagnostic>,
) -> [D; N] {
    let mut out = defaults.map(|(_, d)| d);
    let Some(given) = given else {
        return out;
    };
    for (slot, &(key, d)) in out.iter_mut().zip(defaults) {
        let Some(v) = given.get(key).filter(|v| !v.is_null()) else {
            continue;
        };
        match (d, v) {
            (D::B(_), Value::Bool(b)) => *slot = D::B(*b),
            (D::N(_), _) if config_number(v).is_some() => {
                *slot = D::N(config_number(v).unwrap_or(0.0));
            }
            (D::B(b), _) => warnings.push(invalid(
                &format!("{path}.{key}"),
                v,
                "a boolean",
                &format!("the default {b}"),
            )),
            (D::N(n), _) => warnings.push(invalid(
                &format!("{path}.{key}"),
                v,
                "a number",
                &format!("the default {}", jsnum::to_string(n)),
            )),
        }
    }
    out
}

fn b(d: D) -> bool {
    matches!(d, D::B(true))
}

fn n(d: D) -> f64 {
    match d {
        D::N(n) => n,
        D::B(_) => 0.0,
    }
}

/// A value upstream sees: the core drops a `null` before the plugin reads the section.
fn given(v: &Option<Value>) -> Option<&Value> {
    v.as_ref().filter(|v| !v.is_null())
}

impl XyChartConfig {
    /// The section as a JSON object, its keys as given.
    fn as_map(&self) -> Map<String, Value> {
        match serde_json::to_value(self) {
            Ok(Value::Object(m)) => m,
            _ => Map::new(),
        }
    }

    /// The layout's options from the section, with a warning for each value it cannot use.
    pub fn options(&self, warnings: &mut Vec<Diagnostic>) -> Options {
        let section = self.as_map();
        let top = read(&TOP, Some(&section), XYCHART_SECTION, warnings);
        let orientation = given(&self.chart_orientation);
        if let Some(v) = orientation
            && v.as_str() != Some("vertical")
            && v.as_str() != Some("horizontal")
        {
            warnings.push(invalid(
                &format!("{XYCHART_SECTION}.chartOrientation"),
                v,
                "\"vertical\" or \"horizontal\"",
                "\"vertical\"",
            ));
        }
        let chart_orientation = if orientation.and_then(Value::as_str) == Some("horizontal") {
            Orientation::Horizontal
        } else {
            Orientation::Vertical
        };
        let mut axis = |key: &str, v: &Option<Value>| -> AxisOptions {
            let path = format!("{XYCHART_SECTION}.{key}");
            let map = match given(v) {
                None => None,
                Some(Value::Object(m)) => Some(m),
                // An array is an object to JavaScript: no warning, and no keys.
                Some(Value::Array(_)) => None,
                Some(other) => {
                    warnings.push(invalid(&path, other, "an object", "the defaults"));
                    None
                }
            };
            let a = read(&AXIS, map, &path, warnings);
            let rotation = n(a[11]);
            AxisOptions {
                show_label: b(a[0]),
                label_font_size: n(a[1]),
                label_padding: n(a[2]),
                show_title: b(a[3]),
                title_font_size: n(a[4]),
                title_padding: n(a[5]),
                show_tick: b(a[6]),
                tick_length: n(a[7]),
                tick_width: n(a[8]),
                show_axis_line: b(a[9]),
                axis_line_width: n(a[10]),
                // v12's rotation rule: inside ±90 as given, else 0.
                label_rotation: if (-90.0..=90.0).contains(&rotation) {
                    rotation
                } else {
                    0.0
                },
            }
        };
        let x_axis = axis("xAxis", &self.x_axis);
        let y_axis = axis("yAxis", &self.y_axis);
        Options {
            use_max_width: b(top[0]),
            width: n(top[1]),
            height: n(top[2]),
            title_font_size: n(top[3]),
            title_padding: n(top[4]),
            show_data_label: b(top[5]),
            show_data_label_outside_bar: b(top[6]),
            show_title: b(top[7]),
            show_legend: b(top[8]),
            legend_font_size: n(top[9]),
            legend_padding: n(top[10]),
            plot_reserved_space_percent: n(top[11]),
            chart_orientation,
            x_axis,
            y_axis,
        }
    }
}
