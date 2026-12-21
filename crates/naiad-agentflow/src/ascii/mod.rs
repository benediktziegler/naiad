// Ported from @mermaid-js/diagram-agentflow 13.0.0, `src/ascii.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The agentflow's text output: laid out with the cell measurer and the cell profile, which
//! gives text-form boxes and stepped routes on the grid; the routes are repaired and drawn.

mod draw;
mod shapes;
mod warnings;

use naiad_core::Diagnostic;
use naiad_core::ascii::{AsciiOptions, CellMeasurer, repair_routes, route_warning};
use naiad_core::layout::LayoutError;
use naiad_core::layout::units::cell_profile;
use naiad_core::theme::Theme;

use crate::config::AgentflowConfig;
use crate::layout::layout_agentflow_in;
use crate::model::AgentflowModel;

/// Draws an agentflow as text: `\n` line ends, no trailing spaces. Warns once per feature
/// kind it drops, and once for edges no free lane was found for.
///
/// # Errors
///
/// When the layout engine refuses the graph, or the drawing is too large to route.
pub fn ascii(
    model: &AgentflowModel,
    config: &AgentflowConfig,
    theme: &Theme,
    options: &AsciiOptions,
    title: Option<&str>,
    warnings: &mut Vec<Diagnostic>,
) -> Result<String, LayoutError> {
    let units = cell_profile(options.roomy);
    // The pipeline fits the layout to `ascii.maxWidth`.
    let width = options.max_width.map(f64::from);
    let laid = layout_agentflow_in(model, config, theme, &CellMeasurer, &units, width, warnings)?;
    let glyphs = options.glyphs();
    let repaired = repair_routes(
        &laid.flow.graph,
        &laid.model,
        theme.limits().max_layout_work,
    )
    .ok_or_else(|| LayoutError("the drawing is too large to draw as text".into()))?;
    warnings.extend(warnings::ascii_warnings(
        model,
        &laid.flow,
        config,
        theme.curve(),
    ));
    // The title's formatting is one more warning of the same kind, after the drawing's (D82).
    let emphasis = warnings::title_emphasis(title, theme, warnings);
    warnings.extend(emphasis);
    // A stretch no lane was found for stays as snapped; say which edges cross or share.
    warnings.extend(route_warning(&repaired.unresolved, "edges"));
    let text = draw::draw_agentflow(
        &laid.flow,
        &laid.model,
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
