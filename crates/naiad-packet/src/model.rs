// Ported from @mermaid-js/diagram-packet 13.0.0-beta.5, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The packet model: the fields, split into rows.

use serde::Serialize;

/// One field as written, with its resolved bits.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    /// Its first bit.
    pub start: f64,
    /// Its last bit.
    pub end: f64,
    /// `end - start + 1`.
    pub bits: f64,
    /// Its label, unescaped, not trimmed.
    pub label: String,
    /// Its id in upstream's AST (`field:0-15`, `field:0-15@2`, …).
    pub ast_id: String,
    /// Whether the label is a quoted markdown string (`"`…`"`), its backticks kept.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub markdown: bool,
}

/// The part of a field in one row.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Piece {
    /// The field's index in [`PacketModel::fields`].
    pub field: usize,
    /// The piece's first bit.
    pub start: f64,
    /// The piece's last bit.
    pub end: f64,
}

/// A parsed packet diagram.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PacketModel {
    /// The fields drawn, in order (a field wholly past the row cap is left out).
    pub fields: Vec<Field>,
    /// The rows, each a list of pieces.
    pub rows: Vec<Vec<Piece>>,
    /// The bits in a row.
    pub bits_per_row: f64,
    /// The in-text title if non-empty, else the front matter's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `accTitle`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
    /// Whether the source has an `accTitle` or `accDescr` statement (text output warns that
    /// it drops them, even an empty one).
    #[serde(skip)]
    pub has_acc: bool,
}
