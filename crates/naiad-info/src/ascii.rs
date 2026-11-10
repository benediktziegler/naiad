// Ported from @mermaid-js/diagram-info 13.0.0-alpha.1, `src/ascii.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The info diagram as text: `v<version>`, no trailing spaces.

use naiad_core::ascii::{Canvas, draw_text};

use crate::layout::InfoLayout;

/// Draws the version line.
pub fn ascii(layout: &InfoLayout) -> String {
    let mut canvas = Canvas::new();
    draw_text(&mut canvas, 0, 0, &layout.text);
    canvas.to_string()
}
