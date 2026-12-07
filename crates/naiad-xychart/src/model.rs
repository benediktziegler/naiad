// Ported from @mermaid-js/diagram-xychart 13.0.0-alpha.2, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The XY chart model: what the parser reads, as v12's DB held it after the same statements.
//!
//! Text is kept as written, trimmed as v12's DB trimmed it. An `x-axis` with categories or a
//! range replaces the x axis; one with only a title changes the title. Without x data, the
//! first plot sets the x axis to the range `1 --> n`; without a y range, the y axis spans the
//! values of every plot read before one is given. A plot keeps the x values of the axis it
//! saw. Against a band axis a plot's values are cut to the category count, and a missing
//! value has no `y`.

use serde::Serialize;

/// The chart's orientation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    /// Bars upright, the x axis at the bottom.
    Vertical,
    /// Bars across, the x axis at the left.
    Horizontal,
}

/// A `bar` or `line` plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlotKind {
    /// Bars.
    Bar,
    /// A line.
    Line,
}

/// The x axis.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum XAxis {
    /// An axis with categories (`x-axis [a, b]`).
    Band {
        /// The title, trimmed.
        title: String,
        /// The categories, trimmed, duplicates kept.
        categories: Vec<String>,
        /// The AST id of the last `x-axis` statement.
        #[serde(skip_serializing_if = "Option::is_none")]
        ast: Option<String>,
    },
    /// A numeric axis (`min --> max`, given or inferred).
    Linear {
        /// The title, trimmed.
        title: String,
        /// The range's start.
        min: f64,
        /// The range's end.
        max: f64,
        /// The AST id of the last `x-axis` statement.
        #[serde(skip_serializing_if = "Option::is_none")]
        ast: Option<String>,
    },
}

impl XAxis {
    /// The title.
    pub fn title(&self) -> &str {
        match self {
            XAxis::Band { title, .. } | XAxis::Linear { title, .. } => title,
        }
    }

    /// The AST id of the last `x-axis` statement.
    pub fn ast(&self) -> Option<&str> {
        match self {
            XAxis::Band { ast, .. } | XAxis::Linear { ast, .. } => ast.as_deref(),
        }
    }
}

/// The y axis, always numeric.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct YAxis {
    /// Always `linear`.
    pub kind: &'static str,
    /// The title, trimmed.
    pub title: String,
    /// The range's start (0 for a chart with no plot and no range).
    pub min: f64,
    /// The range's end.
    pub max: f64,
    /// Whether a `y-axis` gave the range (else it spans the plots' values).
    pub explicit: bool,
    /// The AST id of the last `y-axis` statement.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ast: Option<String>,
}

/// One point of a plot: v12's `[x, y]` pair.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Datum {
    /// A category, or a number as JavaScript writes it on a linear axis.
    pub x: String,
    /// Absent for a category the plot has no value for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
}

/// A `bar` or `line` statement.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plot {
    /// `plot:<n>`, n from 1 in statement order.
    pub ast: String,
    /// Bars or a line.
    pub kind: PlotKind,
    /// Trimmed; empty for an unnamed plot (no legend entry).
    pub name: String,
    /// Position among the plots, from 0: the palette slot is `index` mod the palette length.
    pub index: usize,
    /// The values as written, before any cut.
    pub values: Vec<f64>,
    /// The points v12 computed against the x axis this plot saw.
    pub data: Vec<Datum>,
    /// A line's point labels, trimmed, one per value; only when one is non-empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_labels: Option<Vec<String>>,
}

/// A parsed XY chart.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct XyChartModel {
    /// The orientation of the last header that gives one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orientation: Option<Orientation>,
    /// The title shown: the last in-text `title`, else the front-matter `title`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The AST id of the last in-text `title`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_ast: Option<String>,
    /// `accTitle`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
    /// The x axis.
    pub x_axis: XAxis,
    /// The y axis.
    pub y_axis: YAxis,
    /// The plots, in statement order.
    pub plots: Vec<Plot>,
    /// The texts above written as a quoted markdown string (`"`…`"`), as the model holds them:
    /// with their backticks, as v12's DB kept them. The layout reads the text inside the
    /// backticks as markdown. Unquoted text cannot hold a backtick (a lexical error, as in
    /// v12), so a text wholly in backticks was quoted. Empty when there is none; never the
    /// front-matter title.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub markdown_strings: Vec<String>,
}
