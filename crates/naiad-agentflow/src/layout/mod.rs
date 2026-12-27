// Ported from @mermaid-js/diagram-agentflow 13.0.0-alpha.1, `src/layout/layout.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Measures an agentflow and lays it out with core's layered engine; in px, each route then
//! ends on the outline of the node or frame it meets.

pub mod ends;
pub mod prepare;
pub mod shapes;

use std::collections::HashMap;
use std::rc::Rc;

use naiad_core::Diagnostic;
use naiad_core::layout::units::{PX_PROFILE, UnitProfile};
use naiad_core::layout::{LayoutError, LayoutModel, RoutePoint};
use naiad_core::shared::path_controls::apply_path_controls;
use naiad_core::text::Measurer;
use naiad_core::theme::Theme;

use crate::config::AgentflowConfig;
use crate::model::AgentflowModel;
use ends::{BoxRect, EndShape, end_on_outline, frame_outline, member_to_frame, within};
pub use prepare::{EdgeView, GroupView, Prepared, View};
use shapes::{metrics, shape_outline};

/// A laid-out agentflow.
pub struct AgentflowLayout<'a> {
    /// The engine's output, the routes ending on the outlines (in px).
    pub model: LayoutModel,
    /// The measured views the engine laid out.
    pub flow: Prepared<'a>,
}

/// Measures the model and lays it out in px.
///
/// # Errors
///
/// When the layout engine refuses the graph.
pub fn layout_agentflow<'a>(
    model: &'a AgentflowModel,
    config: &AgentflowConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    warnings: &mut Vec<Diagnostic>,
) -> Result<AgentflowLayout<'a>, LayoutError> {
    layout_agentflow_in(model, config, theme, measurer, &PX_PROFILE, None, warnings)
}

/// [`layout_agentflow`] in the lengths of a unit profile (the cell profile lays out in
/// character cells for text output, where the routes stay on the grid), fitting
/// `available_width` when given.
///
/// # Errors
///
/// When the layout engine refuses the graph.
pub fn layout_agentflow_in<'a>(
    model: &'a AgentflowModel,
    config: &AgentflowConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    units: &UnitProfile,
    available_width: Option<f64>,
    warnings: &mut Vec<Diagnostic>,
) -> Result<AgentflowLayout<'a>, LayoutError> {
    let mut flow = prepare::prepare(model, config, theme, measurer, units, warnings);
    warnings.extend(theme.inline().take());
    flow.graph.available_width = available_width;
    let paths = model.edges.iter().map(|e| (e.id.as_str(), &e.path));
    apply_path_controls(&mut flow.graph, theme.engine(), paths, warnings);
    let mut laid = naiad_core::layout::layout_with(theme.engine(), &flow.graph)?;
    laid.report(warnings);
    if flow.graph.grid.is_none() {
        ends_on_outlines(&flow, &mut laid);
    }
    Ok(AgentflowLayout { model: laid, flow })
}

/// The route's first point other than the one at `from`, walking by `step`, if any.
fn next_distinct_point(points: &[RoutePoint], from: usize, step: isize) -> Option<RoutePoint> {
    let p = points[from];
    let mut i = from as isize + step;
    while i >= 0 && (i as usize) < points.len() {
        let q = points[i as usize];
        if q.x != p.x || q.y != p.y {
            return Some(q);
        }
        i += step;
    }
    None
}

/// Moves each route's ends onto the outline of the node or frame it meets.
fn ends_on_outlines(prepared: &Prepared<'_>, laid: &mut LayoutModel) {
    let views: HashMap<&str, &View<'_>> = prepared
        .nodes
        .iter()
        .rev()
        .map(|v| (v.id.as_str(), v))
        .collect();
    let nodes: HashMap<&str, BoxRect> = laid
        .nodes
        .iter()
        .rev()
        .map(|n| {
            (
                n.id.as_str(),
                BoxRect {
                    x: n.x,
                    y: n.y,
                    width: n.width,
                    height: n.height,
                },
            )
        })
        .collect();
    let groups: HashMap<&str, BoxRect> = laid
        .groups
        .iter()
        .rev()
        .map(|g| {
            (
                g.id.as_str(),
                BoxRect {
                    x: g.x,
                    y: g.y,
                    width: g.width,
                    height: g.height,
                },
            )
        })
        .collect();
    let mut ends: HashMap<String, Option<Rc<EndShape>>> = HashMap::new();
    let mut end_of = |id: &str| -> Option<Rc<EndShape>> {
        if let Some(e) = ends.get(id) {
            return e.clone();
        }
        let end = match (views.get(id), nodes.get(id), groups.get(id)) {
            (Some(view), Some(&rect), _) => Some(Rc::new(EndShape {
                rect,
                outline: shape_outline(&view.shape, view.w, view.h, &prepared.pads),
                frame: false,
            })),
            (_, _, Some(&rect)) => Some(Rc::new(EndShape {
                rect,
                outline: frame_outline(rect.width, rect.height),
                frame: true,
            })),
            _ => None,
        };
        ends.insert(id.to_owned(), end.clone());
        end
    };
    let routed: HashMap<&str, usize> = laid
        .edges
        .iter()
        .enumerate()
        .map(|(i, r)| (r.id.as_str(), i))
        .collect();
    let on_side = metrics::ON_SIDE;
    let mut routes: HashMap<String, Vec<RoutePoint>> = HashMap::new();
    for e in &prepared.edges {
        let Some(&ri) = routed.get(e.id.as_str()) else {
            continue;
        };
        let route = &laid.edges[ri];
        let source = end_of(&e.source);
        let target = end_of(&e.target);
        let (Some(source), Some(target)) = (source, target) else {
            continue;
        };
        if route.points.len() < 2 {
            continue;
        }
        let points = if e.source != e.target && target.frame && within(&source.rect, &target.rect) {
            member_to_frame(&source, &target.rect, on_side)
        } else if e.source != e.target && source.frame && within(&target.rect, &source.rect) {
            let mut p = member_to_frame(&target, &source.rect, on_side);
            p.reverse();
            p
        } else {
            let mut points = route.points.clone();
            let last = points.len() - 1;
            points[0] = end_on_outline(
                points[0],
                next_distinct_point(&points, 0, 1),
                &source,
                on_side,
            );
            points[last] = end_on_outline(
                points[last],
                next_distinct_point(&points, last, -1),
                &target,
                on_side,
            );
            points
        };
        routes.insert(e.id.clone(), points);
    }
    for r in &mut laid.edges {
        if let Some(points) = routes.remove(&r.id) {
            r.points = points;
        }
    }
}
