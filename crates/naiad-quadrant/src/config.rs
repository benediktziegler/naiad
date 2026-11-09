// Ported from @mermaid-js/diagram-quadrant 13.0.0-alpha.1, `src/config.ts` and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `quadrantChart` config section.

use naiad_core::jsnum;
use naiad_core::{Diagnostic, Range};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `quadrantChart` config section, kept as written (`null` is unset, as upstream's config
/// merge reads it): the layout reads each key as upstream
/// does ([`QuadrantChartConfig::resolve`]), falling back to the default with a
/// `QUADRANT_CONFIG_INVALID` warning where a value is refused.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[allow(missing_docs)]
pub struct QuadrantChartConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`); default true.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart_width: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart_height: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_font_size: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_padding: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quadrant_padding: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x_axis_label_padding: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y_axis_label_padding: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x_axis_label_font_size: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y_axis_label_font_size: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quadrant_label_font_size: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quadrant_text_top_padding: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_text_padding: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_label_font_size: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_radius: Option<Value>,
    /// `"top"` or `"bottom"` (default top; points move it to the bottom).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x_axis_position: Option<Value>,
    /// `"left"` or `"right"` (default left).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y_axis_position: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quadrant_internal_border_stroke_width: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quadrant_external_border_stroke_width: Option<Value>,
}

/// The layout's options: every length checked, every side one of its two.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct Resolved {
    pub chart_width: f64,
    pub chart_height: f64,
    pub title_font_size: f64,
    pub title_padding: f64,
    pub quadrant_padding: f64,
    pub x_axis_label_padding: f64,
    pub y_axis_label_padding: f64,
    pub x_axis_label_font_size: f64,
    pub y_axis_label_font_size: f64,
    pub quadrant_label_font_size: f64,
    pub quadrant_text_top_padding: f64,
    pub point_text_padding: f64,
    pub point_label_font_size: f64,
    pub point_radius: f64,
    /// The x axis at the bottom (else the top).
    pub x_axis_bottom: bool,
    /// The y axis at the right (else the left).
    pub y_axis_right: bool,
    pub quadrant_internal_border_stroke_width: f64,
    pub quadrant_external_border_stroke_width: f64,
}

impl Default for Resolved {
    fn default() -> Self {
        Self {
            chart_width: 500.0,
            chart_height: 500.0,
            title_font_size: 20.0,
            title_padding: 10.0,
            quadrant_padding: 5.0,
            x_axis_label_padding: 5.0,
            y_axis_label_padding: 5.0,
            x_axis_label_font_size: 16.0,
            y_axis_label_font_size: 16.0,
            quadrant_label_font_size: 16.0,
            quadrant_text_top_padding: 5.0,
            point_text_padding: 5.0,
            point_label_font_size: 12.0,
            point_radius: 5.0,
            x_axis_bottom: false,
            y_axis_right: false,
            quadrant_internal_border_stroke_width: 1.0,
            quadrant_external_border_stroke_width: 2.0,
        }
    }
}

/// A length in px: a finite number ≥ 0, or a string that reads as one.
fn config_number(v: &Value) -> Option<f64> {
    let n = match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) if !s.trim_matches(naiad_core::preprocess::is_space).is_empty() => {
            jsnum::parse_number(s)
        }
        _ => f64::NAN,
    };
    (n.is_finite() && n >= 0.0).then_some(n)
}

/// JavaScript `JSON.stringify` of a config value.
fn json(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => jsnum::to_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => jsnum::json_string(s),
        Value::Array(a) => format!("[{}]", a.iter().map(json).collect::<Vec<_>>().join(",")),
        Value::Object(o) => format!(
            "{{{}}}",
            o.iter()
                .map(|(k, v)| format!("{}:{}", jsnum::json_string(k), json(v)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

/// How a message shows a value: a string in quotes as written, else as JSON.
fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => format!("\"{s}\""),
        other => json(other),
    }
}

fn invalid(key: &str, value: &Value, wants: &str, used: &str) -> Diagnostic {
    Diagnostic::warning(
        "QUADRANT_CONFIG_INVALID",
        format!(
            "quadrantChart.{key} is {}, not {wants}; using the default {used}",
            shown(value)
        ),
        Range::default(),
    )
}

impl QuadrantChartConfig {
    /// Whether the SVG scales to its container (`useMaxWidth`, anything but `false`).
    pub fn use_max_width(&self) -> bool {
        !matches!(self.use_max_width, Some(Value::Bool(false)))
    }

    /// The layout's options, each checked; a warning for each value refused.
    pub fn resolve(&self, warnings: &mut Vec<Diagnostic>) -> Resolved {
        let mut out = Resolved::default();
        let d = Resolved::default();
        let numbers: [(&str, &Option<Value>, &mut f64, f64); 16] = [
            (
                "chartWidth",
                &self.chart_width,
                &mut out.chart_width,
                d.chart_width,
            ),
            (
                "chartHeight",
                &self.chart_height,
                &mut out.chart_height,
                d.chart_height,
            ),
            (
                "titleFontSize",
                &self.title_font_size,
                &mut out.title_font_size,
                d.title_font_size,
            ),
            (
                "titlePadding",
                &self.title_padding,
                &mut out.title_padding,
                d.title_padding,
            ),
            (
                "quadrantPadding",
                &self.quadrant_padding,
                &mut out.quadrant_padding,
                d.quadrant_padding,
            ),
            (
                "xAxisLabelPadding",
                &self.x_axis_label_padding,
                &mut out.x_axis_label_padding,
                d.x_axis_label_padding,
            ),
            (
                "yAxisLabelPadding",
                &self.y_axis_label_padding,
                &mut out.y_axis_label_padding,
                d.y_axis_label_padding,
            ),
            (
                "xAxisLabelFontSize",
                &self.x_axis_label_font_size,
                &mut out.x_axis_label_font_size,
                d.x_axis_label_font_size,
            ),
            (
                "yAxisLabelFontSize",
                &self.y_axis_label_font_size,
                &mut out.y_axis_label_font_size,
                d.y_axis_label_font_size,
            ),
            (
                "quadrantLabelFontSize",
                &self.quadrant_label_font_size,
                &mut out.quadrant_label_font_size,
                d.quadrant_label_font_size,
            ),
            (
                "quadrantTextTopPadding",
                &self.quadrant_text_top_padding,
                &mut out.quadrant_text_top_padding,
                d.quadrant_text_top_padding,
            ),
            (
                "pointTextPadding",
                &self.point_text_padding,
                &mut out.point_text_padding,
                d.point_text_padding,
            ),
            (
                "pointLabelFontSize",
                &self.point_label_font_size,
                &mut out.point_label_font_size,
                d.point_label_font_size,
            ),
            (
                "pointRadius",
                &self.point_radius,
                &mut out.point_radius,
                d.point_radius,
            ),
            (
                "quadrantInternalBorderStrokeWidth",
                &self.quadrant_internal_border_stroke_width,
                &mut out.quadrant_internal_border_stroke_width,
                d.quadrant_internal_border_stroke_width,
            ),
            (
                "quadrantExternalBorderStrokeWidth",
                &self.quadrant_external_border_stroke_width,
                &mut out.quadrant_external_border_stroke_width,
                d.quadrant_external_border_stroke_width,
            ),
        ];
        for (key, given, slot, default) in numbers {
            let Some(v) = given else { continue };
            match config_number(v) {
                Some(n) => *slot = n,
                None => warnings.push(invalid(
                    key,
                    v,
                    "a number of 0 or more",
                    &jsnum::to_string(default),
                )),
            }
        }
        let sides = [
            ("xAxisPosition", &self.x_axis_position, ["top", "bottom"]),
            ("yAxisPosition", &self.y_axis_position, ["left", "right"]),
        ];
        for (key, given, [first, second]) in sides {
            let Some(v) = given else { continue };
            match v.as_str() {
                Some(s) if s == first || s == second => {
                    if key == "xAxisPosition" {
                        out.x_axis_bottom = s == second;
                    } else {
                        out.y_axis_right = s == second;
                    }
                }
                _ => warnings.push(invalid(
                    key,
                    v,
                    &format!("\"{first}\" or \"{second}\""),
                    &format!("\"{first}\""),
                )),
            }
        }
        out
    }
}
