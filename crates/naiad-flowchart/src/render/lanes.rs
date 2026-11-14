// Ported from @mermaid-js/diagram-flowchart 13.0.0-alpha.3, `src/render/lanes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Flowchart's swimlane lane drawing and warnings (spec #528, D536): only on a render the
//! `swimlane` layout laid out.

use std::collections::HashSet;

use naiad_core::layout::{LayoutModel, LayoutModelGroup};
use naiad_core::{Diagnostic, Range};

use super::prepare::Prepared;
use crate::model::FlowModel;

/// The lanes of a render the swimlane engine laid out: its top-level groups (D535), a group
/// with no subgraph (the engine's default lane) included, in the engine's order.
pub fn lanes_of(layout: &LayoutModel, flow: &Prepared<'_>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for g in &layout.groups {
        if flow.view(&g.id).is_none_or(|v| v.parent.is_none()) && !out.contains(&g.id) {
            out.push(g.id.clone());
        }
    }
    out
}

/// The title band and body of a lane, each `(x, y, width, height)`, and whether the band is
/// on the left (LR and RL).
pub struct LaneBox {
    /// The title band.
    pub title: [f64; 4],
    /// The body.
    pub body: [f64; 4],
    /// Whether the band is on the left.
    pub turned: bool,
}

/// `laneBox`: the engine reserves the band inside the lane box and puts the title at its
/// centre, so the band runs from the box's start to twice that far.
pub fn lane_box(b: &LayoutModelGroup, direction: naiad_core::layout::Dir) -> LaneBox {
    use naiad_core::jsnum::{max, min};
    use naiad_core::layout::Dir;
    let turned = matches!(direction, Dir::LR | Dir::RL);
    let left = b.x - b.width / 2.0;
    let top = b.y - b.height / 2.0;
    if turned {
        let band = min(b.width, max(0.0, 2.0 * (b.title.x - left)));
        return LaneBox {
            title: [left, top, band, b.height],
            body: [left + band, top, b.width - band, b.height],
            turned,
        };
    }
    let band = min(b.height, max(0.0, 2.0 * (b.title.y - top)));
    LaneBox {
        title: [left, top, b.width, band],
        body: [left, top + band, b.width, b.height - band],
        turned,
    }
}

/// v12's swimlane warnings (D536), raised at layout: `SWIMLANE_SHARED_NODE` for a node (or
/// subgraph) listed in two lanes, directly or through a subgraph nested in one (kept in the
/// first), and `SWIMLANE_NESTED_LANE` for each subgraph inside a lane (drawn as a box).
pub fn lane_warnings(
    model: &FlowModel,
    flow: &Prepared<'_>,
    lanes: &[String],
    warnings: &mut Vec<Diagnostic>,
) {
    let is_lane = |id: &str| lanes.iter().any(|l| l == id);
    let parent_of = |id: &str| flow.view(id).and_then(|v| v.parent.clone());
    // The lane `id` sits in (or is), following the drawn nesting.
    let lane_of = |id: &str| -> Option<String> {
        let mut seen = HashSet::new();
        let mut c = Some(id.to_owned());
        while let Some(cur) = c {
            if seen.contains(&cur) {
                break;
            }
            if is_lane(&cur) {
                return Some(cur);
            }
            c = parent_of(&cur);
            seen.insert(cur);
        }
        None
    };
    let subgraphs: HashSet<&str> = model.subgraphs.iter().map(|sg| sg.id.as_str()).collect();
    for sg in &model.subgraphs {
        let own: HashSet<&str> = sg.nodes.iter().map(String::as_str).collect();
        let mut listed: Vec<&str> = Vec::new();
        for node in sg.listed.iter().flatten() {
            if !listed.contains(&node.as_str()) {
                listed.push(node);
            }
        }
        for node in listed {
            if node == sg.id || own.contains(node) {
                continue;
            }
            let kept = lane_of(&parent_of(node).unwrap_or_default());
            let dropped = lane_of(&sg.id);
            let (Some(kept), Some(dropped)) = (kept, dropped) else {
                continue;
            };
            if kept == dropped {
                continue;
            }
            let what = if subgraphs.contains(node) {
                "subgraph"
            } else {
                "node"
            };
            warnings.push(Diagnostic::warning(
                "SWIMLANE_SHARED_NODE",
                format!(
                    "Swimlane {what} \"{node}\" is listed in lanes \"{kept}\" and \"{dropped}\"; it is drawn in \"{kept}\" only."
                ),
                Range::default(),
            ));
        }
    }
    for g in &flow.groups {
        let Some(parent) = g.parent.as_deref() else {
            continue;
        };
        if is_lane(&g.id) {
            continue;
        }
        warnings.push(Diagnostic::warning(
            "SWIMLANE_NESTED_LANE",
            format!(
                "Swimlane subgraph \"{}\" is nested in \"{parent}\"; only top-level subgraphs are lanes, so it is drawn as a plain box.",
                g.id
            ),
            Range::default(),
        ));
    }
}
