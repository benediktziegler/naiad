// Ported from @mermaid-js/diagram-flowchart 13.0.0-beta.5, `src/ascii.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The flowchart's text output: laid out with the cell measurer and the cell profile, which
//! gives stepped routes on the grid; the routes are snapped, repaired and drawn.

mod draw;
mod shapes;
mod warnings;

use naiad_core::Diagnostic;
use naiad_core::ascii::{AsciiOptions, CellMeasurer, repair_routes, route_warning};
use naiad_core::layout::LayoutError;
use naiad_core::layout::units::cell_profile;
use naiad_core::theme::Theme;

use crate::model::FlowModel;
use crate::render::{FlowchartConfig, layout_flowchart_in};

/// Draws a flowchart as text: `\n` line ends, no trailing spaces. Warns once per feature kind
/// it drops, once for shapes drawn as plain boxes, and once for edges no free lane was found
/// for.
///
/// # Errors
///
/// When the layout engine refuses the graph, or the drawing is too large to route.
pub fn ascii(
    model: &FlowModel,
    config: &FlowchartConfig,
    theme: &Theme,
    options: &AsciiOptions,
    title: Option<&str>,
    warnings: &mut Vec<Diagnostic>,
) -> Result<String, LayoutError> {
    let units = cell_profile(options.roomy);
    let width = options.max_width.map(f64::from);
    let flow = layout_flowchart_in(model, config, theme, &CellMeasurer, &units, width, warnings)?;
    let glyphs = options.glyphs();
    let repaired = repair_routes(
        &flow.flow.graph,
        &flow.model,
        theme.limits().max_layout_work,
    )
    .ok_or_else(|| LayoutError("the drawing is too large to draw as text".into()))?;
    warnings.extend(warnings::ascii_warnings(
        model,
        &flow.flow,
        glyphs,
        // The curve config sets (D733, D761): a swimlane-beta's `swimlane.curve`, then
        // `flowchart.curve`, else `curve`.
        crate::render::config_curve(model, config).or(theme.curve()),
    ));
    // A stretch no lane was found for stays as snapped; say which edges cross or share.
    warnings.extend(route_warning(&repaired.unresolved, "edges"));
    let text = draw::draw_flowchart(
        &flow.flow,
        &flow.model,
        &repaired.routes,
        glyphs,
        title,
        options.max_width,
        theme,
    );
    // The title's markdown warning (#1406).
    warnings.extend(theme.inline().take());
    Ok(text)
}
