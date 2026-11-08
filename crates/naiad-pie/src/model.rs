// Ported from @mermaid-js/diagram-pie 13.0.0-alpha.1, `src/model.ts`, `src/shares.ts` and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The pie model and the `pie` config section.

use serde::{Deserialize, Serialize};

/// One section of a pie chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// The label as written, unescaped.
    pub label: String,
    /// The value, finite and not negative.
    pub value: f64,
    /// The section's AST id (`slice:Dogs`), written as `data-id`.
    pub ast_id: String,
}

/// A parsed pie chart.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PieModel {
    /// `showData`: legend rows show the values.
    pub show_data: bool,
    /// Sections in source order, the first of each label only.
    pub sections: Vec<Section>,
    /// The in-text title if not empty, else the front-matter one.
    pub title: Option<String>,
    /// `accTitle:`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
}

/// Where the legend goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LegendPosition {
    /// Above the pie.
    Top,
    /// Below the pie.
    Bottom,
    /// Left of the pie.
    Left,
    /// Right of the pie (default).
    #[default]
    Right,
    /// Over the pie.
    Center,
}

/// The `pie` config section, with v12's defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PieConfig {
    /// Scale to the container width (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// Where the percentages sit, as a share of the radius.
    pub text_position: f64,
    /// The donut hole as a share of the radius; counts only in (0, 0.9].
    pub donut_hole: f64,
    /// Where the legend goes.
    pub legend_position: LegendPosition,
    /// A slice label to draw enlarged and opaque, or `hover`.
    pub highlight_slice: String,
}

impl Default for PieConfig {
    fn default() -> Self {
        Self {
            use_max_width: true,
            text_position: 0.75,
            donut_hole: 0.0,
            legend_position: LegendPosition::Right,
            highlight_slice: String::new(),
        }
    }
}

/// The shares' sum: a value's share is `value / unit / sum`. With `unit` 1, the usual case,
/// that is v12's `value / sum` bit for bit; a larger unit keeps the sum finite.
pub(crate) fn pie_sum(values: &[f64]) -> (f64, f64) {
    let sum: f64 = values.iter().sum();
    if sum.is_finite() {
        return (1.0, sum);
    }
    let largest = values.iter().copied().fold(0.0, f64::max);
    (largest, values.iter().map(|v| v / largest).sum())
}
