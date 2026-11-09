// Ported from @mermaid-js/core 13.0.0-alpha.1, `src/ascii/canvas.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Upstream ports it from mermaid-ascii (https://github.com/AlexanderGrooff/mermaid-ascii,
// commit 5a9df15, pkg/graph/draw.go: `mkDrawing`, `increaseSize`, `drawTextCells`,
// `drawingToString`), Copyright (c) 2023 Alexander Grooff. MIT License (see THIRD_PARTY_NOTICES).

//! The text-grid canvas: rows of cells that grow on write, keep wide graphemes whole when
//! overwritten, merge line glyphs through [`junction`], and trim trailing spaces.

use std::collections::HashMap;

use super::glyphs::junction;

/// The content of a cell covered by the right half of a wide grapheme.
const CONTINUATION: &str = "";

/// The interned id of a space, the content of an empty cell.
const SPACE: u32 = 0;
/// The interned id of [`CONTINUATION`].
const CONT: u32 = 1;

/// Rows × columns of cells, addressed (x = column, y = row) from the top left. Cells hold ids
/// of interned graphemes, so a large canvas costs four bytes a cell.
#[derive(Debug, Clone)]
pub struct Canvas {
    grid: Vec<Vec<u32>>,
    width: usize,
    graphemes: Vec<String>,
    ids: HashMap<String, u32>,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            grid: Vec::new(),
            width: 0,
            graphemes: vec![" ".to_owned(), CONTINUATION.to_owned()],
            ids: HashMap::from([(" ".to_owned(), SPACE), (CONTINUATION.to_owned(), CONT)]),
        }
    }
}

impl Canvas {
    /// An empty canvas.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of columns.
    pub fn columns(&self) -> usize {
        self.width
    }

    /// Number of rows.
    pub fn rows(&self) -> usize {
        self.grid.len()
    }

    /// The grapheme at a cell: a space when empty or outside, `""` in a continuation cell.
    pub fn get(&self, x: i64, y: i64) -> &str {
        if x < 0 || y < 0 {
            return " ";
        }
        self.grid
            .get(y as usize)
            .and_then(|row| row.get(x as usize))
            .map_or(" ", |&id| self.graphemes[id as usize].as_str())
    }

    fn intern(&mut self, grapheme: &str) -> u32 {
        if let Some(&id) = self.ids.get(grapheme) {
            return id;
        }
        let id = self.graphemes.len() as u32;
        self.graphemes.push(grapheme.to_owned());
        self.ids.insert(grapheme.to_owned(), id);
        id
    }

    /// Writes one grapheme `width` cells wide, growing the canvas to fit. A wide grapheme
    /// partly overwritten is blanked rather than left torn. Cells left of or above the origin
    /// are dropped.
    pub fn set(&mut self, x: i64, y: i64, grapheme: &str, width: usize) {
        if x < 0 || y < 0 {
            return;
        }
        let (x, y) = (x as usize, y as usize);
        let w = width.max(1);
        let id = self.intern(grapheme);
        self.grow(x + w, y + 1);
        let row = &mut self.grid[y];
        let mut head = x;
        while head > 0 && row[head] == CONT {
            head -= 1;
        }
        row[head..x].fill(SPACE);
        row[x] = id;
        for k in 1..width {
            row[x + k] = CONT;
        }
        let mut k = x + w;
        while k < row.len() && row[k] == CONT {
            row[k] = SPACE;
            k += 1;
        }
    }

    /// Draws a line glyph, merging it with the one already there ([`junction`]).
    pub fn draw(&mut self, x: i64, y: i64, glyph: &str) {
        let merged = junction(self.get(x, y), glyph);
        self.set(x, y, &merged, 1);
    }

    fn grow(&mut self, columns: usize, rows: usize) {
        if columns > self.width {
            for row in &mut self.grid {
                row.resize(columns, SPACE);
            }
            self.width = columns;
        }
        while self.grid.len() < rows {
            self.grid.push(vec![SPACE; self.width]);
        }
    }
}

impl std::fmt::Display for Canvas {
    /// Rows joined with `\n`, trailing spaces trimmed from each.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, row) in self.grid.iter().enumerate() {
            if i > 0 {
                f.write_str("\n")?;
            }
            let mut end = row.len();
            while end > 0 && (row[end - 1] == SPACE || row[end - 1] == CONT) {
                end -= 1;
            }
            for &id in &row[..end] {
                f.write_str(&self.graphemes[id as usize])?;
            }
        }
        Ok(())
    }
}
