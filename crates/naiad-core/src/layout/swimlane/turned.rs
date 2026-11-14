// Ported from @mermaid-js/core 13.0.0-alpha.3, `src/layout/swimlane/turnedRouting.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `routeForDirection`: LR and RL route on the sizes the nodes are drawn at once turned.

use super::Layout;
use super::direction::lr_transform::flow_axis_stretch;
use super::router::route_edges_orthogonal;

/// Routes `data` (TB coordinates) for `direction`, with turned sizes for LR and RL.
pub fn route_for_direction(data: &mut Layout, direction: &str) {
    if direction != "LR" && direction != "RL" {
        route_edges_orthogonal(data, direction);
        return;
    }
    let content: Vec<_> = data.nodes.iter().filter(|n| !n.is_group).cloned().collect();
    let stretch = flow_axis_stretch(&content);
    let saved: Vec<_> = data
        .nodes
        .iter()
        .map(|n| (n.y, n.width, n.height))
        .collect();
    for n in &mut data.nodes {
        if let Some(y) = n.y.as_mut() {
            *y *= stretch;
        }
        if n.width.is_none() || n.height.is_none() {
            continue;
        }
        std::mem::swap(&mut n.width, &mut n.height);
    }
    route_edges_orthogonal(data, "TB");
    for (n, (y, w, h)) in data.nodes.iter_mut().zip(saved) {
        n.y = y;
        n.width = w;
        n.height = h;
    }
    for e in &mut data.edges {
        for p in e.points.iter_mut().flatten() {
            p.y /= stretch;
        }
    }
}
