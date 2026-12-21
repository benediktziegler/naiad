// Ported from @mermaid-js/diagram-quadrant 13.0.0, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The quadrant chart model: what the parser reads, as v12's DB kept it.

use serde::Serialize;

/// A label as written: its text (trimmed) and whether it was a markdown string.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct Text {
    /// The text.
    pub text: String,
    /// Written as a markdown string (`` "`…`" ``).
    pub markdown: bool,
    /// The text ends with the axis arrow ` ⟶`, which the axis has when it has no end label.
    #[serde(rename = "trailingArrow", skip_serializing_if = "std::ops::Not::not")]
    pub trailing_arrow: bool,
}

/// A `quadrant-N` label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuadrantLabel {
    /// `q:<n>`.
    pub ast: String,
    /// The label.
    #[serde(flatten)]
    pub label: Text,
}

/// An axis: its start and end labels.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct Axis {
    /// `ax:x` or `ax:y`.
    pub ast: String,
    /// The start label (with ` ⟶ ` when the axis has an arrow and no end label).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<Text>,
    /// The end label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<Text>,
}

/// A point's styles, each one set only where written.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PointStyles {
    /// `radius: <n>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// `color: <hex>`, as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// `stroke-color: <hex>`, as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_color: Option<String>,
    /// `stroke-width: <n>px`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<f64>,
}

impl PointStyles {
    /// `{ ...self, ...over }`.
    pub fn merged(&self, over: &PointStyles) -> PointStyles {
        PointStyles {
            radius: over.radius.or(self.radius),
            color: over.color.clone().or_else(|| self.color.clone()),
            stroke_color: over
                .stroke_color
                .clone()
                .or_else(|| self.stroke_color.clone()),
            stroke_width: over.stroke_width.or(self.stroke_width),
        }
    }
}

/// A point.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    /// `pt:<name>`, `pt:<name>@2` for a repeat.
    pub ast: String,
    /// The label.
    pub label: Text,
    /// The x coordinate as lexed.
    pub x: String,
    /// The y coordinate as lexed.
    pub y: String,
    /// Its own styles.
    pub styles: PointStyles,
    /// The class after `:::`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_name: Option<String>,
}

/// A `classDef`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClassDef {
    /// `c:<name>`.
    pub ast: String,
    /// Its styles.
    pub styles: PointStyles,
}

/// A parsed quadrant chart.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuadrantModel {
    /// `accTitle`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
    /// The labels of quadrants 1 to 4.
    pub quadrants: [Option<QuadrantLabel>; 4],
    /// The points, in source order.
    pub points: Vec<Point>,
    /// The classes by name, in the order first defined (the last definition's styles).
    pub classes: Vec<(String, ClassDef)>,
    /// The title (the last `title`, else the front matter's).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The id of the `title` statement that set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_ast: Option<String>,
    /// The x axis.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x_axis: Option<Axis>,
    /// The y axis.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y_axis: Option<Axis>,
}

impl QuadrantModel {
    /// The styles of class `name`.
    pub fn class(&self, name: &str) -> Option<&PointStyles> {
        self.classes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, c)| &c.styles)
    }
}
