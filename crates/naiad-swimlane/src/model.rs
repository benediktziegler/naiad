// Ported from mermaid 12.3.0, `src/diagrams/flowchart/flowDb.ts` (`getData`) and
// `src/diagrams/flowchart/types.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! What a swimlane diagram's DB hands its renderer: v12's `getData`, its nodes (the lanes,
//! which are subgraphs, and the vertices) and edges.

use naiad_core::yaml::{YamlMap, YamlValue, serialize_map};
use serde::Serialize;

/// How a label's text is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LabelType {
    /// Plain text (HTML in it is sanitized).
    #[default]
    Text,
    /// A quoted string.
    String,
    /// A markdown string (`` "`…`" ``).
    Markdown,
}

impl LabelType {
    /// `sanitizeNodeLabelType`: `markdown`, `string` and `text` stay, anything else is
    /// markdown.
    pub fn sanitized(t: Option<&YamlValue>) -> Self {
        match t {
            Some(YamlValue::String(s)) if s == "text" => LabelType::Text,
            Some(YamlValue::String(s)) if s == "string" => LabelType::String,
            _ => LabelType::Markdown,
        }
    }
}

/// A node of the data: a lane (subgraph) or a vertex.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeData {
    /// The id.
    pub id: String,
    /// The label.
    pub label: String,
    /// How the label is read.
    pub label_type: LabelType,
    /// Always empty.
    pub label_style: String,
    /// The subgraph the node is in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// The padding around the label.
    pub padding: f64,
    /// The node's own `style` declarations (vertices only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub css_styles: Option<Vec<String>>,
    /// The styles of its classes.
    pub css_compiled_styles: Vec<String>,
    /// Its classes, space separated.
    pub css_classes: String,
    /// The direction of a subgraph.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// The DOM id of a vertex (`flowchart-<id>-<n>`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dom_id: Option<String>,
    /// A `click … href` link.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// The link's target.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_target: Option<String>,
    /// A tooltip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// An icon (`@{ icon: … }`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<YamlValue>,
    /// The label position of an icon or image node.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pos: Option<YamlValue>,
    /// An image (`@{ img: … }`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub img: Option<YamlValue>,
    /// The asset's width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_width: Option<f64>,
    /// The asset's height.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_height: Option<f64>,
    /// How an image keeps its aspect ratio.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub constraint: Option<YamlValue>,
    /// Whether the node is a subgraph drawn as a group.
    pub is_group: bool,
    /// The shape.
    pub shape: String,
    /// The smallest width of a vertex.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_width: Option<f64>,
    /// A subgraph's colour slot: its position in declaration order, depth first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_index: Option<usize>,
    /// A subgraph's shape data.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_map"
    )]
    pub metadata: Option<YamlMap>,
}

/// An edge of the data.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EdgeData {
    /// The id (`L_<start>_<end>_<n>` or the one written with `id@`).
    pub id: String,
    /// Whether the id was written.
    pub is_user_defined_id: bool,
    /// The start node.
    pub start: String,
    /// The end node.
    pub end: String,
    /// The arrow type (`arrow_point`, `double_arrow_cross`, `arrow_open`, `INVALID`, …).
    #[serde(rename = "type")]
    pub kind: String,
    /// The label.
    pub label: String,
    /// How the label is read.
    pub label_type: LabelType,
    /// Always `c`.
    pub labelpos: String,
    /// `normal`, `thick`, `dotted`, `invisible`, `INVALID`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thickness: Option<String>,
    /// The link's length (extra dashes), at most 10.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minlen: Option<f64>,
    /// The edge's classes.
    pub classes: String,
    /// The marker at the start.
    pub arrow_type_start: String,
    /// The marker at the end.
    pub arrow_type_end: String,
    /// Always `fill: #333`.
    pub arrowhead_style: String,
    /// The styles of its classes.
    pub css_compiled_styles: Vec<String>,
    /// Its `linkStyle` declarations (the same as `style`).
    pub label_style: Vec<String>,
    /// Its `linkStyle` declarations, after the default ones.
    pub style: Vec<String>,
    /// Same as `thickness`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    /// `@{ animate: … }`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animate: Option<YamlValue>,
    /// `@{ animation: … }`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation: Option<YamlValue>,
    /// `@{ step: n }`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    /// The largest step of the diagram (with a step).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_count: Option<f64>,
    /// The seconds a step takes (with a step).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_duration: Option<f64>,
    /// Whether the step's number is drawn (with a step and `stepNumbers`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_step_number: Option<bool>,
    /// The curve.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve: Option<YamlValue>,
}

/// A member a subgraph listed that an earlier subgraph already had.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DroppedMember {
    /// The member.
    pub node: String,
    /// The subgraph that kept it.
    pub kept_by: String,
    /// The subgraph that lost it.
    pub dropped_from: String,
}

/// `getData`'s `other`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Other {
    /// Members lost to earlier subgraphs.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dropped_sub_graph_members: Vec<DroppedMember>,
}

/// What `getData` returns (without the config).
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct SwimlaneData {
    /// The nodes: subgraphs (last declared first), then vertices.
    pub nodes: Vec<NodeData>,
    /// The edges.
    pub edges: Vec<EdgeData>,
    /// Diagnostics of the data.
    pub other: Other,
}

/// A parsed swimlane diagram.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SwimlaneModel {
    /// The data the renderer draws.
    pub data: SwimlaneData,
    /// The direction (`TB`, `LR`, …).
    pub direction: String,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// The title from the front matter.
    pub title: String,
}
