// Ported from mermaid 12.3.0, `src/rendering-util/render.ts` and
// `src/diagrams/flowchart/flowRenderer-v3-unified.ts` (the layout data the renderer hands the
// swimlane layout).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The layout data of a parsed diagram: the flowchart DB's `getData` with the direction.

use naiad_core::yaml::{self, YamlValue};

use super::{LEdge, LNode, Layout, LayoutConfig, anchored};
use crate::model::SwimlaneModel;

/// The layout data of a diagram, before `prepare` and before its nodes are measured.
pub fn from_model(model: &SwimlaneModel, config: LayoutConfig) -> Layout {
    let data = &model.data;
    let nodes = data
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| LNode {
            id: n.id.clone(),
            is_group: n.is_group,
            parent_id: n.parent_id.clone(),
            shape: n.shape.clone(),
            padding: Some(n.padding),
            color_index: n.color_index.map(|c| c as f64),
            anchor: anchored::read_anchor(
                &n.id,
                n.metadata.as_ref().and_then(|m| yaml::get(m, "anchorTo")),
            ),
            data: Some(i),
            ..LNode::default()
        })
        .collect();
    let edges = data
        .edges
        .iter()
        .enumerate()
        .map(|(i, e)| LEdge {
            id: e.id.clone(),
            start: e.start.clone(),
            end: e.end.clone(),
            has_label: !e.label.is_empty(),
            curve: match &e.curve {
                Some(YamlValue::String(s)) => Some(s.clone()),
                _ => None,
            },
            arrow_type_start: e.arrow_type_start.clone(),
            arrow_type_end: e.arrow_type_end.clone(),
            data: Some(i),
            ..LEdge::default()
        })
        .collect();
    Layout {
        nodes,
        edges,
        direction: model.direction.clone(),
        dropped: data
            .other
            .dropped_sub_graph_members
            .iter()
            .map(|d| (d.node.clone(), d.kept_by.clone(), d.dropped_from.clone()))
            .collect(),
        config,
        look: "classic".into(),
    }
}
