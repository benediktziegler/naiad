// Ported from @mermaid-js/diagram-usecase 13.0.0-alpha.1, `src/layout/notes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Notes beside their targets: when a note lands away from its target, the graph is laid out
//! once more with those notes' lines turned round, and the layout with fewer notes away wins.

use std::collections::{HashMap, HashSet};

use naiad_core::layout::{Dir, LayoutError, LayoutGraph, LayoutModel, LayoutModelNode};

use super::{EdgeKind, EdgeView, Prepared};

/// How far a point may lie off an outline and count as on it, in px.
pub const SLACK: f64 = 0.5;

/// A box's edges: (x0, y0, x1, y1).
pub type Rect = (f64, f64, f64, f64);

/// A placed node's box.
pub fn rect_of(b: &LayoutModelNode) -> Rect {
    (
        b.x - b.width / 2.0,
        b.y - b.height / 2.0,
        b.x + b.width / 2.0,
        b.y + b.height / 2.0,
    )
}

/// Whether the segment from `a` to `b` runs through the inside of `r` (Liang–Barsky).
fn crosses(a: (f64, f64), b: (f64, f64), r: Rect) -> bool {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    let inner = (r.0 + SLACK, r.1 + SLACK, r.2 - SLACK, r.3 - SLACK);
    for (p, q) in [
        (-dx, a.0 - inner.0),
        (dx, inner.2 - a.0),
        (-dy, a.1 - inner.1),
        (dy, inner.3 - a.1),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
            continue;
        }
        let t = q / p;
        if p < 0.0 {
            t0 = t0.max(t);
        } else {
            t1 = t1.min(t);
        }
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// Whether a note is away from its target: along the flow another node lies wholly in the
/// gap between them, or the line joining their centres crosses another node.
fn is_away(
    layout: &LayoutModel,
    index: &HashMap<&str, &LayoutModelNode>,
    e: &EdgeView<'_>,
) -> bool {
    let EdgeKind::Note(n) = e.kind else {
        return false;
    };
    let id = n.ast_id.as_str();
    let other = if e.source == id { &e.target } else { &e.source };
    let (Some(note), Some(target)) = (index.get(id), index.get(other.as_str())) else {
        return false;
    };
    let across = matches!(layout.direction, Dir::LR | Dir::RL);
    let span = |r: Rect| if across { (r.0, r.2) } else { (r.1, r.3) };
    let (n0, n1) = span(rect_of(note));
    let (t0, t1) = span(rect_of(target));
    let gap = (n1.min(t1), n0.max(t0));
    for node in &layout.nodes {
        if node.id == id || node.id == *other {
            continue;
        }
        let r = rect_of(node);
        let (lo, hi) = span(r);
        if gap.0 < gap.1 && lo >= gap.0 - SLACK && hi <= gap.1 + SLACK {
            return true;
        }
        if crosses((note.x, note.y), (target.x, target.y), r) {
            return true;
        }
    }
    false
}

/// The ids of the note edges whose note is not beside its target.
fn away(prepared: &Prepared<'_>, layout: &LayoutModel) -> HashSet<String> {
    let index: HashMap<&str, &LayoutModelNode> =
        layout.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    prepared
        .edges
        .iter()
        .filter(|e| is_away(layout, &index, e))
        .map(|e| e.id.clone())
        .collect()
}

/// `prepared` with the edges `ids` names running the other way, in the views and the graph.
fn turned<'a>(prepared: &Prepared<'a>, ids: &HashSet<String>) -> Prepared<'a> {
    let mut again = prepared.clone();
    for e in &mut again.edges {
        if ids.contains(&e.id) {
            std::mem::swap(&mut e.source, &mut e.target);
        }
    }
    for e in &mut again.graph.edges {
        if ids.contains(&e.id) {
            std::mem::swap(&mut e.source, &mut e.target);
        }
    }
    again
}

/// Lays `prepared` out with `engine`; when a note lands away from its target, once more with
/// those notes after their target, keeping the second layout if fewer notes are away in it.
///
/// # Errors
///
/// When the layout engine refuses a graph.
pub fn place_notes<'a>(
    prepared: Prepared<'a>,
    engine: &mut dyn FnMut(&LayoutGraph) -> Result<LayoutModel, LayoutError>,
) -> Result<(Prepared<'a>, LayoutModel), LayoutError> {
    let laid = engine(&prepared.graph)?;
    let first = away(&prepared, &laid);
    if first.is_empty() {
        return Ok((prepared, laid));
    }
    let again = turned(&prepared, &first);
    let relaid = engine(&again.graph)?;
    Ok(if away(&again, &relaid).len() < first.len() {
        (again, relaid)
    } else {
        (prepared, laid)
    })
}
