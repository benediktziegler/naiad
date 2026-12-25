// Ported from @mermaid-js/diagram-usecase 13.0.0, `src/ascii.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The use case diagram's text output: laid out with the cell measurer and the cell profile,
//! which puts the nodes and stepped routes on the grid; the routes are repaired and drawn
//! with the nodes, markers and labels.

mod draw;
mod warnings;

pub use warnings::ascii_warnings;

use naiad_core::Diagnostic;
use naiad_core::ascii::{AsciiOptions, CellMeasurer, Charset, repair_routes, route_warning};
use naiad_core::layout::units::cell_profile;
use naiad_core::layout::{LayoutError, layout};
use naiad_core::theme::Theme;

use crate::config::UsecaseConfig;
use crate::layout::{lay_out, prepare};
use crate::model::UsecaseModel;

/// Draws a use case diagram as text: `\n` line ends, no trailing spaces. Warns once per
/// feature kind it drops, and once for relationships no free lane was found for.
///
/// # Errors
///
/// When the layout engine refuses the graph, or the drawing is too large to route.
pub fn ascii(
    model: &UsecaseModel,
    config: &UsecaseConfig,
    theme: &Theme,
    options: &AsciiOptions,
    warnings: &mut Vec<Diagnostic>,
) -> Result<String, LayoutError> {
    let units = cell_profile(options.roomy);
    let glyphs = options.glyphs();
    let ascii = glyphs.name == Charset::Ascii;
    let mut p = prepare(
        model,
        config,
        theme,
        &CellMeasurer,
        Some((units, ascii)),
        warnings,
    );
    warnings.extend(theme.inline().take());
    // The width budget is the engine's available width, which tightens spacing and may turn
    // the layout.
    p.graph.available_width = options.max_width.map(f64::from);
    let laid = lay_out(p, &mut layout)?;
    let repaired = repair_routes(
        &laid.prepared.graph,
        &laid.model,
        theme.limits().max_layout_work,
    )
    .ok_or_else(|| LayoutError::new("the drawing is too large to draw as text"))?;
    warnings.extend(ascii_warnings(model, &laid.prepared, config, theme.curve()));
    warnings.extend(route_warning(&repaired.unresolved, "relationships"));
    let text = draw::draw_usecase(
        &laid.prepared,
        &laid.model,
        &repaired.routes,
        glyphs,
        model.title.as_deref(),
        options.max_width,
        units.builder.node_pad.0 as i64,
        theme,
    );
    // The title's markdown warning (#1406).
    warnings.extend(theme.inline().take());
    Ok(text)
}
