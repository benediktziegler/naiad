// Ported from @mermaid-js/layout-grid 13.0.0, `src/check.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Checks a graph before the grid layout.

use std::collections::HashSet;

use crate::layout::graph::finite;
use crate::layout::{LayoutEdge, LayoutError, LayoutGraph, LayoutGroup};

fn check_group(g: &LayoutGroup) -> Result<(), LayoutError> {
    let p = g.padding;
    for side in [p.top, p.right, p.bottom, p.left] {
        finite(side, format_args!("padding of group '{}'", g.id))?;
    }
    if let Some(t) = g.title {
        finite(t.width, format_args!("title width of group '{}'", g.id))?;
        finite(t.height, format_args!("title height of group '{}'", g.id))?;
    }
    Ok(())
}

fn check_edges(edges: &[LayoutEdge], known: &HashSet<&str>) -> Result<(), LayoutError> {
    let mut ids = HashSet::new();
    for e in edges {
        if !ids.insert(e.id.as_str()) {
            return Err(LayoutError::new(format!("duplicate edge id '{}'", e.id)));
        }
        for (end, id) in [("source", &e.source), ("target", &e.target)] {
            if !known.contains(id.as_str()) {
                return Err(LayoutError::new(format!(
                    "edge '{}' has unknown {end} '{id}'",
                    e.id
                )));
            }
        }
        for l in [e.label, e.start_label, e.end_label].into_iter().flatten() {
            finite(l.width, format_args!("label width of edge '{}'", e.id))?;
            finite(l.height, format_args!("label height of edge '{}'", e.id))?;
        }
    }
    Ok(())
}

/// Fails on the first fault of `graph`.
pub(super) fn check(graph: &LayoutGraph) -> Result<(), LayoutError> {
    let mut seen = HashSet::new();
    let duplicate = |kind: &str, id: &str| LayoutError::new(format!("duplicate {kind} id '{id}'"));
    for n in &graph.nodes {
        if !seen.insert(n.id.as_str()) {
            return Err(duplicate("node", &n.id));
        }
        finite(n.width, format_args!("width of node '{}'", n.id))?;
        finite(n.height, format_args!("height of node '{}'", n.id))?;
    }
    for g in &graph.groups {
        if !seen.insert(g.id.as_str()) {
            return Err(duplicate("group", &g.id));
        }
        check_group(g)?;
    }
    check_edges(&graph.edges, &seen)?;
    finite(graph.spacing.node, format_args!("spacing.node"))?;
    finite(graph.spacing.rank, format_args!("spacing.rank"))?;
    finite(graph.spacing.edge, format_args!("spacing.edge"))?;
    finite(
        graph.diagram_padding.unwrap_or(0.0),
        format_args!("diagramPadding"),
    )?;
    finite(graph.head_room.unwrap_or(0.0), format_args!("headRoom"))
}
