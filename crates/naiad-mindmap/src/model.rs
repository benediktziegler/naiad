// Ported from mermaid 12.3.0, `src/diagrams/mindmap/mindmapDb.ts` (the node model and
// `getType`) and `src/diagrams/mindmap/mindmapTypes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! A parsed mindmap: a tree of nodes, as v12's DB holds it.

use serde::Serialize;

/// A node's shape, as written (v12's `nodeType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NodeType {
    /// No brackets, or `(-…-)`: v12's `DEFAULT` (and `NO_BORDER`, the same number).
    Default,
    /// `(…)`.
    RoundedRect,
    /// `[…]`.
    Rect,
    /// `((…))`.
    Circle,
    /// `)…(`, or `(…` closed by anything but `)`.
    Cloud,
    /// `))…((`.
    Bang,
    /// `{{…}}`.
    Hexagon,
}

impl NodeType {
    /// v12's number for the type.
    pub fn number(self) -> u8 {
        match self {
            Self::Default => 0,
            Self::RoundedRect => 1,
            Self::Rect => 2,
            Self::Circle => 3,
            Self::Cloud => 4,
            Self::Bang => 5,
            Self::Hexagon => 6,
        }
    }

    /// `getType(startStr, endStr)`: the type the brackets give.
    pub fn from_brackets(start: &str, end: &str) -> Self {
        match start {
            "[" => Self::Rect,
            "(" if end == ")" => Self::RoundedRect,
            "(" | ")" => Self::Cloud,
            "((" => Self::Circle,
            "))" => Self::Bang,
            "{{" => Self::Hexagon,
            _ => Self::Default,
        }
    }
}

/// A node.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MindmapNode {
    /// Its id, numbered from 0 in source order.
    pub id: usize,
    /// The id written in the source, sanitized.
    pub node_id: String,
    /// Its indentation relative to the root's (the root is 0; may be negative for a node that
    /// is then rejected).
    pub level: i64,
    /// Its text, sanitized.
    pub descr: String,
    /// Its shape.
    #[serde(rename = "type")]
    pub kind: NodeType,
    /// Its children, by id, in source order.
    pub children: Vec<usize>,
    /// `::icon(...)`'s text, sanitized.
    pub icon: Option<String>,
    /// `:::`'s class names, sanitized.
    pub class: Option<String>,
}

/// A parsed mindmap: its nodes in source order; the first one is the root.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MindmapModel {
    /// The nodes, by id.
    pub nodes: Vec<MindmapNode>,
}
