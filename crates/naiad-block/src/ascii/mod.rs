// Ported from @mermaid-js/diagram-block 13.0.0-beta.5, `src/ascii.ts` and `src/ascii/text.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The block diagram as text: laid out in cells from the model (the px layout is not read),
//! drawn with core's text-grid kit, and the warnings for what text cannot show.

mod draw;
mod grid;
mod route;
mod warnings;

pub use draw::MAX_BOARD_CELLS;

use naiad_core::Diagnostic;
use naiad_core::ascii::AsciiOptions;
use naiad_core::theme::Theme;

use crate::layout::TooLarge;
use crate::model::BlockModel;

/// The drawing as text (`\n` line ends, no trailing spaces) and its warnings.
///
/// # Errors
///
/// [`TooLarge`] when the drawing would be too large.
pub fn draw_block_text(
    model: &BlockModel,
    ascii: &AsciiOptions,
    theme: &Theme,
) -> Result<(String, Vec<Diagnostic>), TooLarge> {
    let spacing = if ascii.roomy {
        grid::ROOMY
    } else {
        grid::COMPACT
    };
    let mut drawn = draw::draw_block(model, ascii.glyphs(), spacing, ascii.max_width, theme)?;
    let warnings = warnings::ascii_warnings(model, &mut drawn, theme);
    Ok((drawn.text, warnings))
}
