// Ported from mermaid 12.3.0, the `xyChart` section of `src/schemas/config.schema.yaml` (its
// defaults) as `src/diagrams/xychart/xychartDb.ts` and its chart builder read it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `xyChart` config section.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The largest width or height naiad draws (Mermaid 12 has no limit).
pub const MAX_SIZE: f64 = 100_000.0;

/// Which way the bars go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Orientation {
    /// Categories along the bottom, values up the left.
    #[default]
    Vertical,
    /// Categories down the left, values along the top.
    Horizontal,
}

/// An axis's part of the config (`xAxis`, `yAxis`), with Mermaid 12's defaults.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AxisConfig {
    /// Draw the tick labels.
    pub show_label: bool,
    /// The tick labels' font size (14).
    pub label_font_size: f64,
    /// The space around the tick labels (5).
    pub label_padding: f64,
    /// Draw the axis title.
    pub show_title: bool,
    /// The axis title's font size (16).
    pub title_font_size: f64,
    /// The space around the axis title (5).
    pub title_padding: f64,
    /// Draw the ticks.
    pub show_tick: bool,
    /// The ticks' length (5).
    pub tick_length: f64,
    /// The ticks' stroke width (2).
    pub tick_width: f64,
    /// Draw the axis line.
    pub show_axis_line: bool,
    /// The axis line's stroke width (2).
    pub axis_line_width: f64,
    /// The bottom axis labels' rotation in degrees (0; outside -90 to 90 means 0).
    pub label_rotation: f64,
}

impl Default for AxisConfig {
    fn default() -> Self {
        Self {
            show_label: true,
            label_font_size: 14.0,
            label_padding: 5.0,
            show_title: true,
            title_font_size: 16.0,
            title_padding: 5.0,
            show_tick: true,
            tick_length: 5.0,
            tick_width: 2.0,
            show_axis_line: true,
            axis_line_width: 2.0,
            label_rotation: 0.0,
        }
    }
}

/// The `xyChart` config section, with Mermaid 12's defaults. Read leniently: `null` or a value
/// of the wrong type means the default (with an `XYCHART_CONFIG_IGNORED` warning for a wrong
/// type), lengths must be finite and at least 0, and the width and height at most
/// [`MAX_SIZE`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct XyChartConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The chart's width (700).
    pub width: f64,
    /// The chart's height (500).
    pub height: f64,
    /// The chart title's font size (20).
    pub title_font_size: f64,
    /// The space around the chart title (10).
    pub title_padding: f64,
    /// Write each bar's value on it.
    pub show_data_label: bool,
    /// Write the values beside the bars rather than in them.
    pub show_data_label_outside_bar: bool,
    /// Draw the chart title.
    pub show_title: bool,
    /// Draw a legend for the plots that have titles.
    pub show_legend: bool,
    /// The legend's font size (14).
    pub legend_font_size: f64,
    /// The space around the legend (10).
    pub legend_padding: f64,
    /// The x axis (the categories).
    pub x_axis: AxisConfig,
    /// The y axis (the values).
    pub y_axis: AxisConfig,
    /// Which way the bars go, unless the chart says (`vertical`).
    pub chart_orientation: Orientation,
    /// The share of the width and height first given to the plot, in percent (50).
    pub plot_reserved_space_percent: f64,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for XyChartConfig {
    fn default() -> Self {
        from_map(&Map::new())
    }
}

/// Declares a struct of the keys a section has, each kept as written, so that the facade sees
/// the keys it does not know; `entries` gives them back as a JSON object.
macro_rules! raw {
    ($(#[$m:meta])* $name:ident { $($field:ident: $key:literal),* $(,)? }) => {
        $(#[$m])*
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct $name {
            $(#[serde(rename = $key)] $field: Option<Value>,)*
        }

        impl $name {
            fn entries(self) -> Map<String, Value> {
                let mut m = Map::new();
                $(if let Some(v) = self.$field {
                    m.insert($key.to_owned(), v);
                })*
                m
            }
        }
    };
}

raw!(
    /// An [`AxisConfig`] as written.
    RawAxisKeys {
        show_label: "showLabel",
        label_font_size: "labelFontSize",
        label_padding: "labelPadding",
        show_title: "showTitle",
        title_font_size: "titleFontSize",
        title_padding: "titlePadding",
        show_tick: "showTick",
        tick_length: "tickLength",
        tick_width: "tickWidth",
        show_axis_line: "showAxisLine",
        axis_line_width: "axisLineWidth",
        label_rotation: "labelRotation",
    }
);

/// An axis section as written: an object is read key by key (so unknown keys are seen), any
/// other value is kept to be refused.
#[derive(Default)]
struct RawAxis(Option<Value>);

impl<'de> Deserialize<'de> for RawAxis {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        struct Visit;
        impl<'de> serde::de::Visitor<'de> for Visit {
            type Value = RawAxis;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an axis section")
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<RawAxis, A::Error> {
                let keys =
                    RawAxisKeys::deserialize(serde::de::value::MapAccessDeserializer::new(map))?;
                Ok(RawAxis(Some(Value::Object(keys.entries()))))
            }

            fn visit_unit<E>(self) -> Result<RawAxis, E> {
                Ok(RawAxis(Some(Value::Null)))
            }

            fn visit_none<E>(self) -> Result<RawAxis, E> {
                Ok(RawAxis(Some(Value::Null)))
            }

            fn visit_some<D: serde::Deserializer<'de>>(self, de: D) -> Result<RawAxis, D::Error> {
                de.deserialize_any(self)
            }

            fn visit_bool<E>(self, _: bool) -> Result<RawAxis, E> {
                Ok(RawAxis(Some(Value::Bool(false))))
            }

            fn visit_i64<E>(self, _: i64) -> Result<RawAxis, E> {
                Ok(RawAxis(Some(Value::Bool(false))))
            }

            fn visit_u64<E>(self, _: u64) -> Result<RawAxis, E> {
                Ok(RawAxis(Some(Value::Bool(false))))
            }

            fn visit_f64<E>(self, _: f64) -> Result<RawAxis, E> {
                Ok(RawAxis(Some(Value::Bool(false))))
            }

            fn visit_str<E>(self, _: &str) -> Result<RawAxis, E> {
                Ok(RawAxis(Some(Value::Bool(false))))
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<RawAxis, A::Error> {
                while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {}
                Ok(RawAxis(Some(Value::Bool(false))))
            }
        }
        de.deserialize_any(Visit)
    }
}

const SCALARS: [&str; 13] = [
    "useMaxWidth",
    "width",
    "height",
    "titleFontSize",
    "titlePadding",
    "showDataLabel",
    "showDataLabelOutsideBar",
    "showTitle",
    "showLegend",
    "legendFontSize",
    "legendPadding",
    "chartOrientation",
    "plotReservedSpacePercent",
];

/// [`XyChartConfig`] as written (no `flatten`, so the facade sees the unknown keys).
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    width: Option<Value>,
    height: Option<Value>,
    title_font_size: Option<Value>,
    title_padding: Option<Value>,
    show_data_label: Option<Value>,
    show_data_label_outside_bar: Option<Value>,
    show_title: Option<Value>,
    show_legend: Option<Value>,
    legend_font_size: Option<Value>,
    legend_padding: Option<Value>,
    chart_orientation: Option<Value>,
    plot_reserved_space_percent: Option<Value>,
    x_axis: RawAxis,
    y_axis: RawAxis,
}

impl From<RawConfig> for XyChartConfig {
    fn from(raw: RawConfig) -> Self {
        let scalars = [
            raw.use_max_width,
            raw.width,
            raw.height,
            raw.title_font_size,
            raw.title_padding,
            raw.show_data_label,
            raw.show_data_label_outside_bar,
            raw.show_title,
            raw.show_legend,
            raw.legend_font_size,
            raw.legend_padding,
            raw.chart_orientation,
            raw.plot_reserved_space_percent,
        ];
        let mut m: Map<String, Value> = SCALARS
            .iter()
            .zip(scalars)
            .filter_map(|(k, v)| Some(((*k).to_owned(), v?)))
            .collect();
        for (key, axis) in [("xAxis", raw.x_axis), ("yAxis", raw.y_axis)] {
            if let Some(v) = axis.0 {
                m.insert(key.to_owned(), v);
            }
        }
        from_map(&m)
    }
}

struct Reader(Vec<String>);

impl Reader {
    fn number(
        &mut self,
        m: &Map<String, Value>,
        key: &str,
        path: &str,
        default: f64,
        range: (f64, f64),
    ) -> f64 {
        match m.get(key) {
            None | Some(Value::Null) => default,
            Some(Value::Number(n)) => match n.as_f64() {
                Some(x) if x.is_finite() && x >= range.0 && x <= range.1 => x,
                _ => self.refuse(path, key, default),
            },
            Some(_) => self.refuse(path, key, default),
        }
    }

    fn flag(&mut self, m: &Map<String, Value>, key: &str, path: &str, default: bool) -> bool {
        match m.get(key) {
            None | Some(Value::Null) => default,
            Some(Value::Bool(b)) => *b,
            Some(_) => self.refuse(path, key, default),
        }
    }

    fn refuse<T>(&mut self, path: &str, key: &str, default: T) -> T {
        self.0.push(format!("{path}.{key}"));
        default
    }

    fn axis(&mut self, m: &Map<String, Value>, key: &str) -> AxisConfig {
        let d = AxisConfig::default();
        let path = format!("xyChart.{key}");
        let empty = Map::new();
        let a = match m.get(key) {
            None | Some(Value::Null) => &empty,
            Some(Value::Object(a)) => a,
            Some(_) => {
                self.0.push(path.clone());
                &empty
            }
        };
        let len = (0.0, f64::INFINITY);
        AxisConfig {
            show_label: self.flag(a, "showLabel", &path, d.show_label),
            label_font_size: self.number(a, "labelFontSize", &path, d.label_font_size, len),
            label_padding: self.number(a, "labelPadding", &path, d.label_padding, len),
            show_title: self.flag(a, "showTitle", &path, d.show_title),
            title_font_size: self.number(a, "titleFontSize", &path, d.title_font_size, len),
            title_padding: self.number(a, "titlePadding", &path, d.title_padding, len),
            show_tick: self.flag(a, "showTick", &path, d.show_tick),
            tick_length: self.number(a, "tickLength", &path, d.tick_length, len),
            tick_width: self.number(a, "tickWidth", &path, d.tick_width, len),
            show_axis_line: self.flag(a, "showAxisLine", &path, d.show_axis_line),
            axis_line_width: self.number(a, "axisLineWidth", &path, d.axis_line_width, len),
            label_rotation: self.number(
                a,
                "labelRotation",
                &path,
                d.label_rotation,
                (f64::NEG_INFINITY, f64::INFINITY),
            ),
        }
    }
}

fn from_map(m: &Map<String, Value>) -> XyChartConfig {
    let mut rd = Reader(Vec::new());
    let p = "xyChart";
    let len = (0.0, f64::INFINITY);
    let size = (0.0, MAX_SIZE);
    let chart_orientation = match m.get("chartOrientation") {
        None | Some(Value::Null) => Orientation::Vertical,
        Some(Value::String(s)) if s == "vertical" => Orientation::Vertical,
        Some(Value::String(s)) if s == "horizontal" => Orientation::Horizontal,
        Some(_) => rd.refuse(p, "chartOrientation", Orientation::Vertical),
    };
    XyChartConfig {
        use_max_width: rd.flag(m, "useMaxWidth", p, true),
        width: rd.number(m, "width", p, 700.0, size),
        height: rd.number(m, "height", p, 500.0, size),
        title_font_size: rd.number(m, "titleFontSize", p, 20.0, len),
        title_padding: rd.number(m, "titlePadding", p, 10.0, len),
        show_data_label: rd.flag(m, "showDataLabel", p, false),
        show_data_label_outside_bar: rd.flag(m, "showDataLabelOutsideBar", p, false),
        show_title: rd.flag(m, "showTitle", p, true),
        show_legend: rd.flag(m, "showLegend", p, true),
        legend_font_size: rd.number(m, "legendFontSize", p, 14.0, len),
        legend_padding: rd.number(m, "legendPadding", p, 10.0, len),
        x_axis: rd.axis(m, "xAxis"),
        y_axis: rd.axis(m, "yAxis"),
        chart_orientation,
        plot_reserved_space_percent: rd.number(
            m,
            "plotReservedSpacePercent",
            p,
            50.0,
            (0.0, 100.0),
        ),
        refused: rd.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: XyChartConfig = serde_json::from_value(serde_json::json!({
            "width": -1,
            "height": 1e9,
            "showTitle": null,
            "chartOrientation": "horizontal",
            "xAxis": {"labelFontSize": "big", "labelRotation": -45},
            "yAxis": 3,
        }))
        .unwrap();
        assert_eq!((c.width, c.height), (700.0, 500.0));
        assert!(c.show_title);
        assert_eq!(c.chart_orientation, Orientation::Horizontal);
        assert_eq!(c.x_axis.label_font_size, 14.0);
        assert_eq!(c.x_axis.label_rotation, -45.0);
        assert_eq!(
            c.refused,
            [
                "xyChart.width",
                "xyChart.height",
                "xyChart.xAxis.labelFontSize",
                "xyChart.yAxis"
            ]
        );
    }

    #[test]
    fn round_trips() {
        let c = XyChartConfig {
            width: 900.0,
            chart_orientation: Orientation::Horizontal,
            ..XyChartConfig::default()
        };
        let back: XyChartConfig =
            serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
