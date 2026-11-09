// Ported from mermaid 12.3.0, `src/diagrams/packet/types.ts` and `db.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parsed packet.

/// A block of a row: bits `start` to `end` with a label. Numbers are JavaScript numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// The first bit.
    pub start: f64,
    /// The last bit.
    pub end: f64,
    /// The bit count v12 keeps (one less than the block's size where a block was split).
    pub bits: f64,
    /// The label.
    pub label: String,
}

/// A parsed packet diagram.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PacketModel {
    /// The title.
    pub title: String,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// The rows ("words"), each a list of blocks.
    pub words: Vec<Vec<Block>>,
}
