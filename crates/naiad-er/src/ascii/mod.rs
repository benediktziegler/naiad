// Ported from @mermaid-js/diagram-er 13.0.0-alpha.2, `src/ascii.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The ER diagram's text output: laid out with the cell measurer and the cell profile, which
//! puts entity tables, ports and stepped routes on the grid; the routes are repaired and
//! drawn with the tables, crow's-foot ends and labels.

mod draw;
mod warnings;

use naiad_core::Diagnostic;
use naiad_core::ascii::{AsciiOptions, CellMeasurer, repair_routes, route_warning};
use naiad_core::layout::units::cell_profile;
use naiad_core::layout::{LayoutError, layout};
use naiad_core::theme::Theme;

use crate::config::ErConfig;
use crate::layout::{ErLayout, prepare};
use crate::model::ErModel;

/// Draws an ER diagram as text: `\n` line ends, no trailing spaces. Warns once per feature
/// kind it drops, and once for relationships no free lane was found for.
///
/// # Errors
///
/// When the layout engine refuses the graph, or the drawing is too large to route.
pub fn ascii(
    model: &ErModel,
    config: &ErConfig,
    theme: &Theme,
    options: &AsciiOptions,
    title: Option<&str>,
    warnings: &mut Vec<Diagnostic>,
) -> Result<String, LayoutError> {
    let units = cell_profile(options.roomy);
    let mut er = prepare(model, config, theme, &CellMeasurer, &units, warnings);
    warnings.extend(theme.inline().take());
    // The width budget is the engine's available width (upstream's `ctx.layout` adds it to
    // every graph a text render lays out), which tightens spacing and may turn the layout.
    er.graph.available_width = options.max_width.map(f64::from);
    let laid = ErLayout {
        model: layout(&er.graph)?,
        er,
    };
    let glyphs = options.glyphs();
    let repaired = repair_routes(&laid.er.graph, &laid.model, theme.limits().max_layout_work)
        .ok_or_else(|| LayoutError("the drawing is too large to draw as text".into()))?;
    warnings.extend(warnings::ascii_warnings(model, &laid.er));
    // A stretch no lane was found for stays as snapped; say which relationships cross or share.
    warnings.extend(route_warning(&repaired.unresolved, "relationships"));
    let text = draw::draw_er(
        &laid.er,
        &laid.model,
        &repaired.routes,
        glyphs,
        title,
        units.builder.node_pad.0 as i64,
        options.max_width,
        theme,
    );
    // The title's markdown warning (#1406).
    warnings.extend(theme.inline().take());
    Ok(text)
}
