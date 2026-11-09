// Ported from mermaid 12.3.0, `src/diagrams/packet/renderer.ts` (`draw`, `drawWord`) and the
// `paddingY` adjustment of `src/diagrams/packet/db.ts` (`getConfig`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Where v12 draws each block, label and bit number. Packets measure no text.

use naiad_core::jsnum::to_string as js;

use crate::config::{BitOrder, PacketConfig};
use crate::model::PacketModel;

/// A bit number over a block.
#[derive(Debug, Clone, PartialEq)]
pub struct BitNumber {
    /// The number, as JavaScript writes it.
    pub text: String,
    /// Its anchor point.
    pub x: f64,
    /// Its baseline.
    pub y: f64,
    /// `text-anchor`: `start`, `middle` or `end`.
    pub anchor: &'static str,
    /// Whether it is the block's first (`start`) or last (`end`) number.
    pub first: bool,
}

/// A drawn block.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockDraw {
    /// The rectangle's left.
    pub x: f64,
    /// Its top.
    pub y: f64,
    /// Its width.
    pub width: f64,
    /// Its height.
    pub height: f64,
    /// The label.
    pub label: String,
    /// The label's centre.
    pub label_at: (f64, f64),
    /// The bit numbers (none without `showBits`; one over a one-bit block).
    pub bits: Vec<BitNumber>,
}

/// A laid-out packet.
#[derive(Debug, Clone, PartialEq)]
pub struct PacketLayout {
    /// The drawing's width.
    pub width: f64,
    /// Its height.
    pub height: f64,
    /// The rows, each a group of blocks.
    pub words: Vec<Vec<BlockDraw>>,
    /// The title's centre (v12 always writes the title element, empty or not).
    pub title_at: (f64, f64),
}

/// Lays the packet out.
pub fn layout_packet(model: &PacketModel, config: &PacketConfig) -> PacketLayout {
    let row_height = config.row_height;
    let padding_y = config.padding_y + if config.show_bits { 10.0 } else { 0.0 };
    let bits_per_row = config.bits_per_row;
    let total_row_height = row_height + padding_y;
    let height = total_row_height * (model.words.len() as f64 + 1.0)
        - if model.title.is_empty() {
            row_height
        } else {
            0.0
        };
    let width = config.bit_width * bits_per_row + 2.0;
    let descending = config.bit_order == BitOrder::Descending;
    let words = model
        .words
        .iter()
        .enumerate()
        .map(|(r, word)| {
            let word_y = r as f64 * (row_height + padding_y) + padding_y;
            word.iter()
                .map(|b| {
                    let bits = b.end - b.start + 1.0;
                    let first_column = b.start % bits_per_row;
                    let column = if descending {
                        bits_per_row - first_column - bits
                    } else {
                        first_column
                    };
                    let x = column * config.bit_width + 1.0;
                    let w = bits * config.bit_width - config.padding_x;
                    let mut numbers = Vec::new();
                    if config.show_bits {
                        let (leading, trailing) = if descending {
                            (b.end, b.start)
                        } else {
                            (b.start, b.end)
                        };
                        let single = bits == 1.0;
                        let y = word_y - 2.0;
                        numbers.push(BitNumber {
                            text: js(leading),
                            x: x + if single { w / 2.0 } else { 0.0 },
                            y,
                            anchor: if single { "middle" } else { "start" },
                            first: true,
                        });
                        if !single {
                            numbers.push(BitNumber {
                                text: js(trailing),
                                x: x + w,
                                y,
                                anchor: "end",
                                first: false,
                            });
                        }
                    }
                    BlockDraw {
                        x,
                        y: word_y,
                        width: w,
                        height: row_height,
                        label: b.label.clone(),
                        label_at: (x + w / 2.0, word_y + row_height / 2.0),
                        bits: numbers,
                    }
                })
                .collect()
        })
        .collect();
    PacketLayout {
        width,
        height,
        words,
        title_at: (width / 2.0, height - total_row_height / 2.0),
    }
}
