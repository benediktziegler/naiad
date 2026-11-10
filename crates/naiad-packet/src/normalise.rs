// Ported from @mermaid-js/diagram-packet 13.0.0-alpha.1, `src/normalise.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Splitting fields into rows, as v12 did, up to its 10,000-row cap.

use naiad_core::jsnum;

use crate::model::{Field, Piece};

/// v12's `maxPacketSize`: rows past it are dropped.
pub const MAX_PACKET_ROWS: usize = 10_000;

/// The rows of one parse. [`add`](Self::add) splits each field at its row's end, as v12 did,
/// until the cap; [`rows`](Self::rows) closes the row being filled.
pub struct RowSplitter {
    bits_per_row: f64,
    /// The fields with at least one piece placed.
    pub fields: Vec<Field>,
    done: Vec<Vec<Piece>>,
    /// The row being filled (v12's `word`) and its 1-based number (v12's `row`).
    word: Vec<Piece>,
    row: f64,
    capped: bool,
}

impl RowSplitter {
    /// A splitter for rows of `bits_per_row` bits.
    pub fn new(bits_per_row: f64) -> Self {
        Self {
            bits_per_row,
            fields: Vec::new(),
            done: Vec::new(),
            word: Vec::new(),
            row: 1.0,
            capped: false,
        }
    }

    /// Adds `field`'s pieces. A field none of whose pieces fit is left out of `fields`.
    /// Returns the first bit the cap drops, the first time it drops one.
    pub fn add(&mut self, field: Field) -> Option<f64> {
        let index = self.fields.len();
        let bpr = self.bits_per_row;
        let mut start = field.start;
        let mut placed = false;
        let mut dropped = None;
        loop {
            if self.done.len() >= MAX_PACKET_ROWS {
                if !self.capped {
                    dropped = Some(start);
                }
                self.capped = true;
                break;
            }
            let row_end = self.row * bpr - 1.0;
            let end = jsnum::min(field.end, row_end);
            self.word.push(Piece {
                field: index,
                start,
                end,
            });
            placed = true;
            if end == row_end {
                self.done.push(std::mem::take(&mut self.word));
                self.row += 1.0;
            }
            // NaN never comes from the parser; the check keeps the loop finite whatever it gets.
            if end == field.end || end.is_nan() {
                break;
            }
            start = end + 1.0;
        }
        if placed {
            self.fields.push(field);
        }
        dropped
    }

    /// Every row, the one being filled included.
    pub fn rows(mut self) -> (Vec<Field>, Vec<Vec<Piece>>) {
        if !self.word.is_empty() {
            self.done.push(std::mem::take(&mut self.word));
        }
        (self.fields, self.done)
    }
}
