// Ported from @mermaid-js/diagram-state 13.0.0-beta.6, `dist/layout/symbol-ends.js`, with
// @mermaid-js/shared 13.0.0-beta.3, `dist/layout/symbol-end.js` (`endOnOutline`, `endsOnSymbols`,
// `rectPolygon`) and `dist/layout/grown.js` (`grownBox`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Edge ends on the pseudo-states drawn at a size other than their box: a choice with rounded
//! tips, and a symbol the layout grew. Each end moves from the box onto the outline drawn.

use std::collections::HashMap;

use naiad_core::layout::{LayoutModel, RoutePoint};
use naiad_core::shared::shapes::kit::{TIP_STEPS, ellipse_polygon, rounded_polygon, toward_centre};

use crate::layout::Shape;

/// How much larger than measured a box must be to count as grown, so that rounding is not.
const EPSILON: f64 = 0.01;

/// A node's centre and its outline about it.
type Outline = ((f64, f64), Vec<Vec<f64>>);

/// A pseudo-state as laid out: its id, what it draws and its measured size.
pub struct Pseudo<'a> {
    pub id: &'a str,
    pub shape: Shape,
    pub w: f64,
    pub h: f64,
}

/// An edge's layout ends.
pub struct Ends<'a> {
    pub id: &'a str,
    pub source: &'a str,
    pub target: &'a str,
}

/// The outline a pseudo-state is drawn with, about its centre, where it has one.
fn outline_of(shape: Shape, w: f64, h: f64, choice_radius: f64) -> Option<Vec<Vec<f64>>> {
    match shape {
        Shape::Start | Shape::End => Some(vec![ellipse_polygon(0.0, 0.0, w / 2.0, w / 2.0, 64)]),
        Shape::Choice => {
            let sharp = vec![0.0, -w / 2.0, w / 2.0, 0.0, 0.0, w / 2.0, -w / 2.0, 0.0];
            Some(vec![if choice_radius > 0.0 {
                rounded_polygon(&sharp, choice_radius, TIP_STEPS)
            } else {
                sharp
            }])
        }
        Shape::Fork | Shape::Join => Some(vec![vec![
            -w / 2.0,
            -h / 2.0,
            w / 2.0,
            -h / 2.0,
            w / 2.0,
            h / 2.0,
            -w / 2.0,
            h / 2.0,
        ]]),
        Shape::Note | Shape::Described | Shape::State => None,
    }
}

/// `endOnOutline`: `p`, straight toward the centre `at` to the outline `polygons`.
fn end_on_outline(p: RoutePoint, at: (f64, f64), polygons: &[Vec<f64>]) -> RoutePoint {
    let local = (p.x - at.0, p.y - at.1);
    let s = toward_centre(local, polygons);
    RoutePoint {
        x: p.x - s * local.0,
        y: p.y - s * local.1,
        ..p
    }
}

/// The size a pseudo-state is drawn at in its layout box `(bw, bh)`, and the shift of its centre
/// (`dx`, `dy`) from the measured centre: a box no larger than measured on an axis keeps it.
fn grown_box(w: f64, h: f64, bw: f64, bh: f64) -> (f64, f64) {
    let width = if bw > w + EPSILON { bw } else { w };
    let height = if bh > h + EPSILON { bh } else { h };
    ((width - w) / 2.0, (height - h) / 2.0)
}

/// Takes each edge end on a pseudo-state with an outline (`endsOnPseudoStates`): a choice with
/// rounded tips (`choice_radius`, the theme's `stateChoiceRadius`, D909) stands back from its
/// box even when the box is not grown, and any other pseudo-state the layout grew is taken to
/// the outline it is drawn with (D785).
pub fn ends_on_pseudo_states(
    model: &mut LayoutModel,
    views: &[Pseudo<'_>],
    ends: &[Ends<'_>],
    choice_radius: f64,
) {
    let views: HashMap<&str, &Pseudo<'_>> = views.iter().map(|v| (v.id, v)).collect();
    let ends: HashMap<&str, &Ends<'_>> = ends.iter().map(|e| (e.id, e)).collect();
    let boxes: HashMap<&str, (f64, f64, f64, f64)> = model
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), (n.x, n.y, n.width, n.height)))
        .collect();
    // The node's centre and outline, where it has one: `endsOnSymbols`' `outline`.
    let outline = |id: &str| -> Option<Outline> {
        let &(x, y, bw, bh) = boxes.get(id)?;
        let view = views.get(id)?;
        let (dx, dy) = grown_box(view.w, view.h, bw, bh);
        let rounded = view.shape == Shape::Choice && choice_radius > 0.0;
        if dx == 0.0 && dy == 0.0 && !rounded {
            return None;
        }
        Some((
            (x, y),
            outline_of(view.shape, view.w, view.h, choice_radius)?,
        ))
    };
    for edge in &mut model.edges {
        let Some(e) = ends.get(edge.id.as_str()) else {
            continue;
        };
        let (from, to) = (outline(e.source), outline(e.target));
        if let Some((at, polygons)) = from
            && let Some(first) = edge.points.first_mut()
        {
            *first = end_on_outline(*first, at, &polygons);
        }
        if let Some((at, polygons)) = to
            && let Some(last) = edge.points.last_mut()
        {
            *last = end_on_outline(*last, at, &polygons);
        }
    }
}
