// Ported from @mermaid-js/layout-grid 13.0.0, `src/avoid.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Moves routes off the labels of other edges, once the labels are placed.

use super::labels::place_labels;
use super::router::{Placing, Routing};
use super::scene::{PlacedBoxes, Rect, rect_at};
use crate::layout::{LayoutError, LayoutGraph};
use crate::{Diagnostic, Range};

/// How often routes are moved off labels and the labels placed again.
const PASSES: usize = 2;
/// Room kept around a label.
const ROOM: f64 = 4.0;

/// Paints every placed label onto the lattice, as 1 + its edge's index.
fn paint_labels(r: &mut Routing<'_>, graph: &LayoutGraph) {
    let Some((l, _)) = &mut r.lattice else { return };
    l.label_h.fill(0);
    l.label_v.fill(0);
    for (index, (e, placed)) in graph.edges.iter().zip(&r.edges).enumerate() {
        let Some(placed) = placed else { continue };
        for (at, size) in [
            (placed.label, e.label),
            (placed.start_label, e.start_label),
            (placed.end_label, e.end_label),
        ] {
            let (Some(at), Some(size)) = (at, size) else {
                continue;
            };
            let b = rect_at(at, size);
            let room = Rect {
                x0: b.x0 - ROOM,
                y0: b.y0 - ROOM,
                x1: b.x1 + ROOM,
                y1: b.y1 + ROOM,
            };
            l.paint_label(room, index as u32 + 1);
        }
    }
}

/// Whether the route of edge `k` runs through a label of another edge.
fn crosses_label(r: &Routing<'_>, k: usize) -> bool {
    r.lattice.as_ref().is_some_and(|(l, _)| {
        r.path(k).windows(2).any(|w| {
            let label = l.label_on(w[0], w[1]);
            label != 0 && label != k as u32 + 1
        })
    })
}

/// Moves the routes of `r` off the labels of other edges, as far as `PASSES` passes do it, and
/// warns once when a route is left on a label (`GRID_ROUTE_THROUGH_LABEL`).
pub(super) fn avoid_labels(
    r: &mut Routing<'_>,
    graph: &LayoutGraph,
    placed: &PlacedBoxes,
    warnings: &mut Vec<Diagnostic>,
) -> Result<(), LayoutError> {
    if r.lattice.is_none() {
        return Ok(());
    }
    for pass in 0..=PASSES {
        paint_labels(r, graph);
        let moved: Vec<usize> = r
            .order
            .iter()
            .copied()
            .filter(|&k| crosses_label(r, k))
            .collect();
        let Some(&first) = moved.first() else {
            return Ok(());
        };
        if pass == PASSES {
            let more = moved.len() - 1;
            let more = if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            };
            warnings.push(Diagnostic::warning(
                match r.placing {
                    Placing::Grid => "GRID_ROUTE_THROUGH_LABEL",
                    Placing::Pinned => "PINNED_ROUTE_THROUGH_LABEL",
                },
                format!(
                    "The {} layout found no way around a label: edge \"{}\"{more} runs through the label of another edge.",
                    r.placing.name(),
                    graph.edges[first].id
                ),
                Range::default(),
            ));
            return Ok(());
        }
        for k in moved {
            r.reroute(k)?;
        }
        place_labels(graph, placed, &mut r.edges, &r.loop_labels);
    }
    Ok(())
}
