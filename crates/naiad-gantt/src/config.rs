// Ported from @mermaid-js/diagram-gantt 13.0.0-alpha.2, the config reading of
// `src/layout/env.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `gantt` config section. It keeps the values as given (so front matter and `%%{init}%%`
//! round-trip); the layout reads them as upstream does (`layout::env`): a length is a finite
//! number of at least its minimum, a font size a number or a CSS size, and any other value
//! set warns `GANTT_CONFIG_IGNORED` and keeps the default. Upstream has no config defaults
//! for gantt: an unset key takes Mermaid 12's effective value.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `gantt` config section as given.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GanttConfig {
    /// Scale the SVG to its container (true; only `false` turns it off).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// v12's per-diagram theme; a string beats the root `theme`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<Value>,
    /// The chart's width (1200, the width naiad lays out at).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_width: Option<Value>,
    /// The title's baseline (25).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_top_margin: Option<Value>,
    /// A bar's height (20).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bar_height: Option<Value>,
    /// The gap between bars (4).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bar_gap: Option<Value>,
    /// The space above the first bar (50).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_padding: Option<Value>,
    /// The space right of the plot (75).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right_padding: Option<Value>,
    /// The space left of the plot, for the section names (75).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_padding: Option<Value>,
    /// Where the grid lines start (35).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid_line_start_padding: Option<Value>,
    /// The task text's size (11).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<Value>,
    /// The section names' size (11).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section_font_size: Option<Value>,
    /// How many section colours cycle (4).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number_section_styles: Option<Value>,
    /// The axis labels' d3 time format (`%Y-%m-%d`); the chart's `axisFormat` wins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis_format: Option<Value>,
    /// The axis tick interval (`1day`, `2week`, …); the chart's `tickInterval` wins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick_interval: Option<Value>,
    /// Draw a second axis above the chart (`true`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_axis: Option<Value>,
    /// `compact` packs a section's tasks that do not overlap into one row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_mode: Option<Value>,
    /// The day weeks start on for `tickInterval` weeks; the chart's `weekday` wins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weekday: Option<Value>,
}

/// A value upstream sees: the core drops a `null` before the plugin reads the section.
pub(crate) fn given(v: &Option<Value>) -> Option<&Value> {
    v.as_ref().filter(|v| !v.is_null())
}

impl GanttConfig {
    /// `useMaxWidth !== false`.
    pub fn use_max_width(&self) -> bool {
        !matches!(given(&self.use_max_width), Some(Value::Bool(false)))
    }
}
