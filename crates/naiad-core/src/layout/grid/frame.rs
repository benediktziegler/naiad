// Ported from @mermaid-js/layout-grid 13.0.0, `src/frame.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The tracks of one container: how large each row and column is, where it starts, and where the
//! items sit in it. Gaps widen for the label of an edge between neighbours.

use std::collections::{BTreeMap, HashMap};

use super::cells::{Cell, Item};
use super::settings::GridSettings;
use crate::jsnum::max;
use crate::layout::{Point, Size};

/// Room a label needs along its edge beyond its own length: v12's 12 at each end, and 2.
const LABEL_ROOM: f64 = 12.0 + 12.0 + 2.0;

/// The room a container keeps around its content.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Insets {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub min_width: f64,
}

/// A labelled edge between two children of one container.
#[derive(Debug, Clone, Copy)]
pub(super) struct Labelled<'a> {
    pub source: &'a str,
    pub target: &'a str,
    pub label: Size,
}

/// A container laid out: its size, and its items' centres from its top left corner.
#[derive(Debug, Clone, Default)]
pub(super) struct Frame {
    pub width: f64,
    pub height: f64,
    pub centres: Vec<Point>,
}

/// Tracks in order, each with its size.
struct Tracks {
    keys: Vec<i64>,
    sizes: Vec<f64>,
}

impl Tracks {
    fn new(cells: &[Cell], of: impl Fn(&Cell) -> i64, sizes: &[f64]) -> Self {
        let mut out: BTreeMap<i64, f64> = BTreeMap::new();
        for (c, &size) in cells.iter().zip(sizes) {
            let at = out.entry(of(c)).or_insert(0.0);
            *at = max(*at, size);
        }
        Self {
            keys: out.keys().copied().collect(),
            sizes: out.values().copied().collect(),
        }
    }

    fn index(&self, key: i64) -> usize {
        self.keys.binary_search(&key).unwrap_or(0)
    }

    /// Whether a label `cross` wide, centred on track `track`, stays off every other track.
    fn fits_across(&self, track: usize, cross: f64, gap: f64) -> bool {
        let mut at = 0.0;
        let mut starts = Vec::with_capacity(self.sizes.len());
        for size in &self.sizes {
            starts.push(at);
            at += size + gap;
        }
        let mid = starts[track] + self.sizes[track] / 2.0;
        // Tracks are in order, so only the neighbours can be in the way.
        let clear = |t: usize| {
            mid + cross / 2.0 <= starts[t] || mid - cross / 2.0 >= starts[t] + self.sizes[t]
        };
        (track == 0 || clear(track - 1)) && (track + 1 >= self.sizes.len() || clear(track + 1))
    }

    /// Each track's start, from 0, with the gap after each but the last, and the end of the last.
    fn origins(&self, gap: f64, widened: &[f64]) -> (Vec<f64>, f64) {
        let mut out = Vec::with_capacity(self.sizes.len());
        let mut at = 0.0;
        for (i, size) in self.sizes.iter().enumerate() {
            if i > 0 {
                at += max(gap, widened[i - 1]);
            }
            out.push(at);
            at += size;
        }
        (out, at)
    }
}

/// The gap after each row and column that a labelled edge between it and the next one widens.
fn label_gaps(
    cells: &[Cell],
    items: &[Item<'_>],
    edges: &[Labelled<'_>],
    rows: &Tracks,
    columns: &Tracks,
    s: &GridSettings,
) -> (Vec<f64>, Vec<f64>) {
    let mut row = vec![0.0; rows.sizes.len()];
    let mut column = vec![0.0; columns.sizes.len()];
    if edges.is_empty() {
        return (row, column);
    }
    let mut at: HashMap<&str, (usize, usize)> = HashMap::new();
    for c in cells {
        for (k, _) in &c.items {
            at.insert(items[*k].id, (rows.index(c.row), columns.index(c.column)));
        }
    }
    for e in edges {
        let (Some(&a), Some(&b)) = (at.get(e.source), at.get(e.target)) else {
            continue;
        };
        if a.0 == b.0 && a.1.abs_diff(b.1) == 1 {
            if rows.fits_across(a.0, e.label.height, s.row_gap) {
                let gap = &mut column[a.1.min(b.1)];
                *gap = max(*gap, e.label.width + LABEL_ROOM);
            }
        } else if a.1 == b.1
            && a.0.abs_diff(b.0) == 1
            && columns.fits_across(a.1, e.label.width, s.column_gap)
        {
            let gap = &mut row[a.0.min(b.0)];
            *gap = max(*gap, e.label.height + LABEL_ROOM);
        }
    }
    (row, column)
}

/// Lays the cells of one container out inside `insets`.
pub(super) fn layout_frame(
    cells: &[Cell],
    items: &[Item<'_>],
    edges: &[Labelled<'_>],
    insets: &Insets,
    s: &GridSettings,
) -> Frame {
    let widths: Vec<f64> = cells
        .iter()
        .map(|c| {
            c.items
                .iter()
                .fold(0.0, |w, (k, _)| max(w, items[*k].width))
        })
        .collect();
    let heights: Vec<f64> = cells
        .iter()
        .map(|c| {
            c.items
                .iter()
                .fold(0.0, |sum, (k, _)| sum + items[*k].height)
                + s.cell_gap * (c.items.len() as f64 - 1.0)
        })
        .collect();
    let columns = Tracks::new(cells, |c| c.column, &widths);
    let rows = Tracks::new(cells, |c| c.row, &heights);
    let (row_gaps, column_gaps) = label_gaps(cells, items, edges, &rows, &columns, s);
    let (column_at, content_width) = columns.origins(s.column_gap, &column_gaps);
    let (row_at, content_height) = rows.origins(s.row_gap, &row_gaps);
    let width = max(content_width + insets.left + insets.right, insets.min_width);
    // A title wider than the content centres the content between the insets.
    let left = insets.left + (width - insets.left - insets.right - content_width) / 2.0;
    let mut centres = vec![Point::default(); items.len()];
    for (cell, height) in cells.iter().zip(&heights) {
        let (c, r) = (columns.index(cell.column), rows.index(cell.row));
        let x0 = left + column_at[c];
        let w = columns.sizes[c];
        let mut y =
            insets.top + row_at[r] + (rows.sizes[r] - height) * cell.vertical_align.factor();
        for (k, align) in &cell.items {
            let item = &items[*k];
            centres[*k] = Point {
                x: x0 + (w - item.width) * align.factor() + item.width / 2.0,
                y: y + item.height / 2.0,
            };
            y += item.height + s.cell_gap;
        }
    }
    Frame {
        width,
        height: content_height + insets.top + insets.bottom,
        centres,
    }
}
