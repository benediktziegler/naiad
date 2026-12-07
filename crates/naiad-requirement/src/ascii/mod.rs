// Ported from @mermaid-js/diagram-requirement 13.0.0-alpha.1, `src/ascii.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The requirement diagram's text output: laid out with the cell measurer and the cell
//! profile, which puts the boxes and stepped routes on the grid; the routes are repaired and
//! drawn with the boxes, marks and labels.

mod draw;
mod warnings;

use naiad_core::Diagnostic;
use naiad_core::ascii::{AsciiOptions, CellMeasurer, repair_routes, route_warning};
use naiad_core::layout::units::cell_profile;
use naiad_core::layout::{LayoutError, layout};
use naiad_core::theme::Theme;

use crate::layout::prepare;
use crate::model::RequirementModel;

/// Draws a requirement diagram as text: `\n` line ends, no trailing spaces. Warns once per
/// feature kind it drops, and once for relations no free lane was found for. `curve` is the
/// `requirement.curve` the config sets; the root `curve` stands in for it where it sets none.
///
/// # Errors
///
/// When the layout engine refuses the graph, or the drawing is too large to route.
pub fn ascii(
    model: &RequirementModel,
    theme: &Theme,
    options: &AsciiOptions,
    curve: Option<&str>,
    title: Option<&str>,
    warnings: &mut Vec<Diagnostic>,
) -> Result<String, LayoutError> {
    let units = cell_profile(options.roomy);
    let mut p = prepare(model, theme, &CellMeasurer, &units, curve, warnings);
    warnings.extend(theme.inline().take());
    // The width budget is the engine's available width, which tightens spacing and may turn
    // the layout.
    p.graph.available_width = options.max_width.map(f64::from);
    let laid = layout(&p.graph)?;
    let repaired = repair_routes(&p.graph, &laid, theme.limits().max_layout_work)
        .ok_or_else(|| LayoutError("the drawing is too large to draw as text".into()))?;
    // The curve the config sets (D733): `requirement.curve`, else the root `curve`.
    warnings.extend(warnings::ascii_warnings(
        model,
        &p,
        curve.or_else(|| theme.curve()),
    ));
    warnings.extend(route_warning(&repaired.unresolved, "relations"));
    let text = draw::draw_requirement(
        &p,
        &laid,
        &repaired.routes,
        options.glyphs(),
        title,
        options.max_width,
        theme,
    );
    // The title's markdown warning (#1406).
    warnings.extend(theme.inline().take());
    Ok(text)
}
