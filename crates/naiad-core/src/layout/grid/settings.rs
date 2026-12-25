// Ported from @mermaid-js/layout-grid 13.0.0, `src/settings.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `grid` config section as the engine reads it (D879): a value of the wrong kind falls back
//! to its default.

use serde_json::Value;

use super::{HorizontalAlign, VerticalAlign};

/// The `grid` config section as written, every key optional and kept as its JSON value (the
/// facade's `Options.grid`). `lineHops` (default `arc`) is the line-hop style of renders the
/// engine lays out; the engine reads the rest.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[allow(missing_docs)]
pub struct GridSection {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placements: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_gap: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column_gap: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell_gap: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container_padding: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_gap: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub horizontal_align: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertical_align: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge_corner_radius: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_hops: Option<Value>,
}

impl GridSection {
    /// The engine laid out with this section.
    pub fn engine(&self) -> crate::layout::GraphEngine {
        let section = serde_json::to_value(self).unwrap_or_default();
        crate::layout::GraphEngine::Grid(std::sync::Arc::new(section))
    }
}

/// The section's lengths and alignments, with v12's defaults.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct GridSettings {
    /// Automatic placement's width in columns; 0 picks `ceil(sqrt(n))`.
    pub columns: f64,
    pub row_gap: f64,
    pub column_gap: f64,
    /// Between items stacked in one cell.
    pub cell_gap: f64,
    /// The least padding inside a group.
    pub container_padding: f64,
    /// Between a group's title and its content.
    pub title_gap: f64,
    pub horizontal_align: HorizontalAlign,
    pub vertical_align: VerticalAlign,
}

/// `section`'s settings with v12's defaults for what is missing or not of its kind.
pub(super) fn grid_settings(section: &Value) -> GridSettings {
    let length = |key: &str, default: f64| {
        section
            .get(key)
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(default)
    };
    let name = |key: &str| section.get(key).and_then(Value::as_str);
    GridSettings {
        columns: length("columns", 0.0).trunc(),
        row_gap: length("rowGap", 50.0),
        column_gap: length("columnGap", 50.0),
        cell_gap: length("cellGap", 20.0),
        container_padding: length("containerPadding", 20.0),
        title_gap: length("titleGap", 8.0),
        horizontal_align: name("horizontalAlign")
            .and_then(HorizontalAlign::parse)
            .unwrap_or(HorizontalAlign::Center),
        vertical_align: name("verticalAlign")
            .and_then(VerticalAlign::parse)
            .unwrap_or(VerticalAlign::Center),
    }
}
