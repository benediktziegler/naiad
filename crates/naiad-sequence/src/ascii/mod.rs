// Ported from @mermaid-js/diagram-sequence 13.0.0-alpha.2, `src/ascii.ts` and
// `src/ascii/symbols.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Sequence diagrams as text: laid out in cells with the cell measurer and the cell profile,
//! then drawn on the text grid.

mod draw;
mod warnings;

use naiad_core::Diagnostic;
use naiad_core::ascii::{AsciiOptions, BoxForm, BoxOptions, CellMeasurer, MAX_CELLS};
use naiad_core::layout::LayoutError;
use naiad_core::layout::units::cell_profile;
use naiad_core::theme::Theme;

use crate::config::SequenceConfig;
use crate::layout::layout_sequence;
use crate::model::SequenceModel;

/// The box a participant kind is drawn as, or `None` when it has no text form (it is drawn
/// as a plain box, with an `ASCII_SHAPE` warning).
pub(crate) fn symbol_form(kind: &str) -> Option<BoxOptions> {
    let form = match kind {
        "participant" => BoxForm::Square,
        "actor" => BoxForm::Rounded,
        "database" => BoxForm::Caps,
        _ => return None,
    };
    Some(BoxOptions {
        form,
        ..BoxOptions::default()
    })
}

/// The text drawing of a sequence diagram: `\n` line ends, no trailing spaces. Warns once per
/// feature kind it drops and once for the participant symbols drawn as plain boxes. `title`
/// is the front-matter title, drawn on top when the diagram has no `title` statement.
///
/// # Errors
///
/// When the drawing would have more than [`MAX_CELLS`] cells (a naiad-only limit, as for
/// flowcharts).
pub fn ascii(
    model: &SequenceModel,
    config: &SequenceConfig,
    theme: &Theme,
    options: &AsciiOptions,
    title: Option<&str>,
    warnings: &mut Vec<Diagnostic>,
) -> Result<String, LayoutError> {
    let units = cell_profile(options.roomy);
    let laid = layout_sequence(model, config, theme, &CellMeasurer, &units, warnings);
    // Also refuses NaN sizes.
    let cells = laid.bounds.width * laid.bounds.height;
    if cells.is_nan() || cells > MAX_CELLS {
        return Err(LayoutError(
            "the drawing is too large to draw as text".into(),
        ));
    }
    let glyphs = options.glyphs();
    warnings.extend(warnings::ascii_warnings(model, &laid, glyphs, config));
    let align = |v: Option<&str>| -> &'static str {
        match v {
            Some("left") => "left",
            Some("right") => "right",
            _ => "center",
        }
    };
    let title = if laid.title.is_some() { None } else { title };
    Ok(draw::draw_sequence(
        &laid,
        glyphs,
        title,
        align(config.message_align.as_deref()),
        align(config.note_align.as_deref()),
    ))
}
