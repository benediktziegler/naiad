//! Text output: the kit diagrams draw ASCII and Unicode box-drawing text with
//! (`@mermaid-js/core/ascii`). A grid canvas that merges line glyphs, the glyph sets, the cell
//! measurer the layout runs with, and the router that snaps edge routes to cells and repairs
//! the ones that collide.
//!
//! Parts of it are ported, through upstream, from mermaid-ascii, Copyright (c) 2023 Alexander
//! Grooff, MIT License (see `THIRD_PARTY_NOTICES`).

mod canvas;
mod draw;
mod finish;
mod glyphs;
mod lines;
mod measurer;
mod options;
mod repair;
mod snap;
mod tables;

pub use canvas::Canvas;
pub use draw::{BoxForm, BoxOptions, CellRect, Marks, cell_rect, draw_box, draw_text, split_lines};
pub use finish::finish;
pub use glyphs::{
    ASCII, Cardinality, Charset, DOWN, DX, DY, Dir, Glyphs, LEFT, RIGHT, Sides, Stroke, UNICODE,
    UP, arm_of, glyph_for, into, junction, opposite, side_of,
};
pub use lines::{cell_dir, draw_tee, layout_warning, route_cells, route_warning};
pub use measurer::{CellMeasurer, Grapheme, cell_width, grapheme_width, graphemes};
pub use options::{AsciiConfig, AsciiOptions, ascii_options};
pub use repair::{Collision, HitKind, MAX_CELLS, Repaired, repair_routes};
pub use snap::{Cell, snap_route};

/// Text output as upstream returns it: the drawing (`\n` line ends, no trailing spaces), its
/// size in cells, and the warnings found on the way.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TextRendered {
    /// The drawing.
    pub text: String,
    /// The widest line in cells (a wide character takes 2).
    pub columns: usize,
    /// The number of lines.
    pub rows: usize,
    /// Warnings only; errors fail the render instead.
    pub warnings: Vec<crate::Diagnostic>,
}

impl TextRendered {
    /// Wraps a drawing, measuring its columns and rows.
    pub fn new(text: String, warnings: Vec<crate::Diagnostic>) -> Self {
        let lines: Vec<&str> = if text.is_empty() {
            Vec::new()
        } else {
            text.split('\n').collect()
        };
        Self {
            columns: lines.iter().map(|l| cell_width(l)).max().unwrap_or(0),
            rows: lines.len(),
            text,
            warnings,
        }
    }
}
