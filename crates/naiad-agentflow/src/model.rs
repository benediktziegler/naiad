// Ported from mermaid 12.3.0, `src/diagrams/agentflow/agentflowDb.ts` (`getData`) and
// `src/diagrams/flowchart/types.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! What an agentflow diagram's DB hands its renderer: v12's `getData`, its nodes (the flows,
//! which are subgraphs, and the vertices), edges and connectors.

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

/// A node of the data: a flow (subgraph) or a vertex.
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
    /// The flow the node is in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// The padding around the label.
    pub padding: f64,
    /// The node's own `style` declarations (vertices, and flows a vertex statement named).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub css_styles: Option<Vec<String>>,
    /// The styles of its classes.
    pub css_compiled_styles: Vec<String>,
    /// Its classes, space separated, with its kind's `af-kind-<kind>` last.
    pub css_classes: String,
    /// The direction of a flow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// The DOM id of a vertex (`agentflow-<id>-<n>`).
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
    /// The shape data (`@{ … }`); a collapsed flow's also has its `containerType`.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_map"
    )]
    pub metadata: Option<YamlMap>,
    /// Whether the node is a flow drawn as a group.
    pub is_group: bool,
    /// The shape.
    pub shape: String,
    /// The width a vertex's label wraps at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrapping_width: Option<f64>,
    /// The smallest width of a vertex.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_width: Option<f64>,
    /// A flow's colour slot in the theme's palette.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_index: Option<usize>,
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
    /// The arrow type (`arrow_point`, `arrow_cross`, `arrow_open`).
    #[serde(rename = "type")]
    pub kind: String,
    /// The label.
    pub label: String,
    /// How the label is read.
    pub label_type: LabelType,
    /// Always `c`.
    pub labelpos: String,
    /// `normal` or `dotted`.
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
    /// The curve.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve: Option<YamlValue>,
    /// The edge's shape data.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_map"
    )]
    pub metadata: Option<YamlMap>,
}

/// A `connector` declaration, as the DB keeps it (a vertex with `isConnector`).
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connector {
    /// The id.
    pub id: String,
    /// How the title is read.
    pub label_type: LabelType,
    /// The DOM id (`agentflow-<id>-<n>`).
    pub dom_id: String,
    /// `style` declarations.
    pub styles: Vec<String>,
    /// Classes.
    pub classes: Vec<String>,
    /// Always true.
    pub is_connector: bool,
    /// The title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The shape a vertex statement gave it.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Set once a vertex statement named it (always empty).
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_map"
    )]
    pub props: Option<YamlMap>,
    /// A `click … href` link.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// The link's target.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_target: Option<String>,
    /// The shape data.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_map"
    )]
    pub metadata: Option<YamlMap>,
}

/// `getData`'s `other`: always empty.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct Other {}

/// What `getData` returns (without the config).
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct AgentflowData {
    /// The nodes: flows (last declared first), then vertices.
    pub nodes: Vec<NodeData>,
    /// The edges.
    pub edges: Vec<EdgeData>,
    /// Always empty.
    pub other: Other,
    /// The `connector` declarations.
    pub connectors: Vec<Connector>,
}

/// A problem the DB records while it builds the data (it does not stop the render).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentflowDiagnostic {
    /// `SHAPE_REMOVED`, `SHAPE_UNSUPPORTED` or `CONTAINMENT_VIOLATION`.
    pub id: String,
    /// `error` or `warning` (v12 draws the diagram either way).
    pub severity: String,
    /// v12's message.
    pub message: String,
}

/// A parsed agentflow diagram.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentflowModel {
    /// The data the renderer draws.
    pub data: AgentflowData,
    /// The direction (`TB`, `LR`, …).
    pub direction: String,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// What the DB recorded while building the data.
    pub diagnostics: Vec<AgentflowDiagnostic>,
    /// The title from the front matter.
    pub title: String,
}
