// Ported from @mermaid-js/diagram-flowchart 13.0.0-alpha.1, `src/ascii.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The flowchart's text output: laid out with the cell measurer and the cell profile, which
//! gives stepped routes on the grid; the routes are snapped, repaired and drawn.

mod draw;
mod shapes;
mod warnings;

use naiad_core::ascii::{AsciiOptions, CellMeasurer, repair_routes};
use naiad_core::layout::LayoutError;
use naiad_core::layout::units::cell_profile;
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use crate::model::FlowModel;
use crate::render::{FlowchartConfig, layout_flowchart_in};

pub use draw::finish;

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
    let repaired = repair_routes(&flow.flow.graph, &flow.model)
        .ok_or_else(|| LayoutError("the drawing is too large to draw as text".into()))?;
    warnings.extend(warnings::ascii_warnings(
        model,
        &flow.flow,
        glyphs,
        config.curve.as_deref(),
    ));
    // A stretch no lane was found for stays as snapped; say which edges cross or share.
    if !repaired.unresolved.is_empty() {
        let mut edges: Vec<&str> = Vec::new();
        for c in &repaired.unresolved {
            if !edges.contains(&c.edge.as_str()) {
                edges.push(&c.edge);
            }
        }
        warnings.push(Diagnostic::warning(
            "ASCII_ROUTE",
            format!(
                "No free lane for edges {}; their lines touch other lines or text.",
                edges.join(", ")
            ),
            Range::default(),
        ));
    }
    Ok(draw::draw_flowchart(
        &flow.flow,
        &flow.model,
        &repaired.routes,
        glyphs,
        title,
        options.max_width,
    ))
}
