// Ported from @mermaid-js/layout-grid 13.0.0, `src/cells.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Which cell each direct child of one container takes (D879): explicit cells first, then, in
//! graph order, an item with only a row or a column the first free cell there, and the rest row
//! by row. Siblings that name one cell stack in it.

use std::collections::HashMap;

use super::placements::GridPlacement;
use super::settings::GridSettings;
use super::{HorizontalAlign, VerticalAlign};
use crate::layout::LayoutError;

/// One child of a container: its size and resolved placement.
#[derive(Debug, Clone, Copy)]
pub(super) struct Item<'a> {
    pub id: &'a str,
    pub width: f64,
    pub height: f64,
    pub placement: GridPlacement,
}

/// A cell and the items stacked in it (indices into the container's items).
#[derive(Debug, Clone)]
pub(super) struct Cell {
    pub row: i64,
    pub column: i64,
    pub items: Vec<(usize, HorizontalAlign)>,
    pub vertical_align: VerticalAlign,
}

struct Cells<'a, 'b> {
    items: &'b [Item<'a>],
    settings: &'b GridSettings,
    container: &'b str,
    cells: Vec<Cell>,
    at: HashMap<(i64, i64), usize>,
}

impl Cells<'_, '_> {
    fn has(&self, row: i64, column: i64) -> bool {
        self.at.contains_key(&(row, column))
    }

    fn take(&mut self, row: i64, column: i64, k: usize) -> Result<(), LayoutError> {
        let p = &self.items[k].placement;
        let vertical = p.vertical_align.unwrap_or(self.settings.vertical_align);
        let placed = (
            k,
            p.horizontal_align.unwrap_or(self.settings.horizontal_align),
        );
        let Some(&at) = self.at.get(&(row, column)) else {
            self.at.insert((row, column), self.cells.len());
            self.cells.push(Cell {
                row,
                column,
                items: vec![placed],
                vertical_align: vertical,
            });
            return Ok(());
        };
        if self.cells[at].vertical_align != vertical {
            return Err(self.conflict(&self.cells[at], k, vertical));
        }
        self.cells[at].items.push(placed);
        Ok(())
    }

    /// `GRID_CELL_ALIGNMENT_CONFLICT`: siblings in one cell that ask for different alignments.
    fn conflict(&self, cell: &Cell, k: usize, align: VerticalAlign) -> LayoutError {
        let names: Vec<String> = cell
            .items
            .iter()
            .map(|(i, _)| *i)
            .chain([k])
            .map(|i| format!("\"{}\"", self.items[i].id))
            .collect();
        LayoutError::semantic(
            "GRID_CELL_ALIGNMENT_CONFLICT",
            format!(
                "Conflicting vertical alignment in cell ({}, {}) of {}: {} ask for \"{}\" and \"{}\".",
                cell.row,
                cell.column,
                self.container,
                names.join(", "),
                cell.vertical_align.as_str(),
                align.as_str()
            ),
        )
    }
}

/// The cells `items` take in a container named `container` (for the error), sorted by row and
/// then column.
pub(super) fn assign_cells(
    items: &[Item<'_>],
    settings: &GridSettings,
    container: &str,
) -> Result<Vec<Cell>, LayoutError> {
    let mut c = Cells {
        items,
        settings,
        container,
        cells: Vec::new(),
        at: HashMap::new(),
    };
    for (k, item) in items.iter().enumerate() {
        if let (Some(row), Some(column)) = (item.placement.row, item.placement.column) {
            c.take(row, column, k)?;
        }
    }
    // Wider than any count of cells in use is one row.
    let width = if settings.columns > 0.0 {
        settings.columns.min(9e15) as i64
    } else {
        ((items.len() as f64).sqrt().ceil() as i64).max(1)
    };
    let mut next_column: HashMap<i64, i64> = HashMap::new();
    let mut next_row: HashMap<i64, i64> = HashMap::new();
    let mut next = 0i64;
    for (k, item) in items.iter().enumerate() {
        match (item.placement.row, item.placement.column) {
            (Some(_), Some(_)) => {}
            (Some(row), None) => {
                let mut column = next_column.get(&row).copied().unwrap_or(1);
                while c.has(row, column) {
                    column += 1;
                }
                next_column.insert(row, column + 1);
                c.take(row, column, k)?;
            }
            (None, Some(column)) => {
                let mut row = next_row.get(&column).copied().unwrap_or(1);
                while c.has(row, column) {
                    row += 1;
                }
                next_row.insert(column, row + 1);
                c.take(row, column, k)?;
            }
            (None, None) => {
                while c.has(next / width + 1, next % width + 1) {
                    next += 1;
                }
                c.take(next / width + 1, next % width + 1, k)?;
                next += 1;
            }
        }
    }
    let mut cells = c.cells;
    cells.sort_by_key(|c| (c.row, c.column));
    Ok(cells)
}
