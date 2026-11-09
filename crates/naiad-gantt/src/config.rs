// Ported from mermaid 12.3.0, the `gantt` section of `src/schemas/config.schema.yaml` (its
// defaults) as `src/diagrams/gantt/ganttRenderer.js` reads it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `gantt` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `gantt` config section, with Mermaid 12's defaults. Read leniently: `null` or a value of
/// the wrong type means the default (with a `GANTT_CONFIG_IGNORED` warning for a wrong type),
/// and a length must be a finite number of at least 0.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct GanttConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The chart's width. Mermaid 12 takes the container's width; naiad has none, so 1200.
    pub use_width: f64,
    /// The title's baseline (25).
    pub title_top_margin: f64,
    /// A bar's height (20).
    pub bar_height: f64,
    /// The gap between bars (4).
    pub bar_gap: f64,
    /// The space above the first bar (50).
    pub top_padding: f64,
    /// The space right of the axis (75).
    pub right_padding: f64,
    /// The space left of the axis, for the section names (75).
    pub left_padding: f64,
    /// Where the grid lines start (35).
    pub grid_line_start_padding: f64,
    /// The task text's size (11).
    pub font_size: f64,
    /// The section names' size (11).
    pub section_font_size: f64,
    /// How many section colours cycle (4).
    pub number_section_styles: f64,
    /// The axis labels' d3 time format (`%Y-%m-%d`); the chart's `axisFormat` wins.
    pub axis_format: String,
    /// The axis tick interval (`1day`, `2week`, …); the chart's `tickInterval` wins.
    pub tick_interval: Option<String>,
    /// Draw a second axis above the chart.
    pub top_axis: bool,
    /// `compact` packs tasks of a section that do not overlap into one row.
    pub display_mode: String,
    /// The day weeks start on for `tickInterval` weeks. Mermaid 12 never reads it (the chart's
    /// `weekday`, default Sunday, always wins), so neither does naiad.
    pub weekday: String,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for GanttConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`GanttConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    use_width: Option<Value>,
    title_top_margin: Option<Value>,
    bar_height: Option<Value>,
    bar_gap: Option<Value>,
    top_padding: Option<Value>,
    right_padding: Option<Value>,
    left_padding: Option<Value>,
    grid_line_start_padding: Option<Value>,
    font_size: Option<Value>,
    section_font_size: Option<Value>,
    number_section_styles: Option<Value>,
    axis_format: Option<Value>,
    tick_interval: Option<Value>,
    top_axis: Option<Value>,
    display_mode: Option<Value>,
    weekday: Option<Value>,
}

struct Reader(Vec<String>);

impl Reader {
    fn length(&mut self, key: &str, v: Option<Value>, default: f64) -> f64 {
        match v {
            None | Some(Value::Null) => default,
            Some(Value::Number(n)) => match n.as_f64() {
                Some(x) if x.is_finite() && x >= 0.0 => x,
                _ => self.refuse(key, default),
            },
            Some(_) => self.refuse(key, default),
        }
    }

    fn string(&mut self, key: &str, v: Option<Value>, default: &str) -> String {
        match v {
            None | Some(Value::Null) => default.to_owned(),
            Some(Value::String(s)) => s,
            Some(_) => self.refuse(key, default.to_owned()),
        }
    }

    fn flag(&mut self, key: &str, v: Option<Value>, default: bool) -> bool {
        match v {
            None | Some(Value::Null) => default,
            Some(Value::Bool(b)) => b,
            Some(_) => self.refuse(key, default),
        }
    }

    fn refuse<T>(&mut self, key: &str, default: T) -> T {
        self.0.push(format!("gantt.{key}"));
        default
    }
}

impl From<RawConfig> for GanttConfig {
    fn from(r: RawConfig) -> Self {
        let mut rd = Reader(Vec::new());
        let tick_interval = match r.tick_interval {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s),
            Some(_) => rd.refuse("tickInterval", None),
        };
        Self {
            use_max_width: rd.flag("useMaxWidth", r.use_max_width, true),
            use_width: rd.length("useWidth", r.use_width, 1200.0),
            title_top_margin: rd.length("titleTopMargin", r.title_top_margin, 25.0),
            bar_height: rd.length("barHeight", r.bar_height, 20.0),
            bar_gap: rd.length("barGap", r.bar_gap, 4.0),
            top_padding: rd.length("topPadding", r.top_padding, 50.0),
            right_padding: rd.length("rightPadding", r.right_padding, 75.0),
            left_padding: rd.length("leftPadding", r.left_padding, 75.0),
            grid_line_start_padding: rd.length(
                "gridLineStartPadding",
                r.grid_line_start_padding,
                35.0,
            ),
            font_size: rd.length("fontSize", r.font_size, 11.0),
            section_font_size: rd.length("sectionFontSize", r.section_font_size, 11.0),
            number_section_styles: {
                let n = rd
                    .length("numberSectionStyles", r.number_section_styles, 4.0)
                    .floor();
                if n >= 1.0 {
                    n
                } else {
                    rd.refuse("numberSectionStyles", 4.0)
                }
            },
            axis_format: rd.string("axisFormat", r.axis_format, "%Y-%m-%d"),
            tick_interval,
            top_axis: rd.flag("topAxis", r.top_axis, false),
            display_mode: rd.string("displayMode", r.display_mode, ""),
            weekday: rd.string("weekday", r.weekday, "sunday"),
            refused: rd.0,
        }
    }
}
