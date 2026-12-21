// Ported from @mermaid-js/diagram-block 13.0.0, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The block model: the plain-data result of a block parse and the input of the layout. It
//! keeps v12's DB data with v13's fixes: blocks form a tree in source order (a later mention
//! merges into the first), a chain declares every block and draws every edge, `class` and
//! `style` apply to ids declared later, degenerate sizes are read sanely, and generated ids
//! are `id-<n>` in source order.

use serde::Serialize;

/// One block: a leaf, a composite, or a space.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    /// The AST id of the block's first occurrence (`block:<id>`, `block:id-<n>`).
    pub ast: String,
    /// v12's `id`: as written, or `id-<n>` for a space or an anonymous composite.
    pub id: String,
    /// v12's block type (`na`, `square`, …, `composite`, `space`).
    #[serde(rename = "type")]
    pub kind: String,
    /// The quoted label, the id for a leaf without one, `''` for a composite without one.
    pub label: String,
    /// Columns taken, 1 to 1,000.
    pub span: u32,
    /// A composite's last `columns` (-1 for `auto`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<f64>,
    /// For a space: how many cells of one column it takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cells: Option<u32>,
    /// Block-arrow directions as written (trimmed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directions: Option<Vec<String>>,
    /// The label was written as a markdown string, `"`…`"` (#1401).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub markdown: bool,
    /// One entry per `class` statement naming the block, in source order.
    pub classes: Vec<String>,
    /// The last `style` statement's text split at `,`, as written.
    pub styles: Vec<String>,
    /// True for an anonymous `block … end`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub anonymous: bool,
    /// A composite's palette slot: composites numbered in declaration order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_index: Option<usize>,
    /// The blocks inside, in source order.
    pub children: Vec<Block>,
}

impl Drop for Block {
    /// Drops the tree without recursion: a parse that stops at `DEPTH_LIMIT` still returns
    /// its composites nested as deep as the source.
    fn drop(&mut self) {
        let mut stack = std::mem::take(&mut self.children);
        while let Some(mut b) = stack.pop() {
            stack.append(&mut b.children);
        }
    }
}

impl Block {
    /// Whether the block is drawn as a composite, a frame around its children: its type, never
    /// whether it holds children (`isComposite`).
    pub fn is_composite(&self) -> bool {
        self.kind == "composite"
    }
}

/// An edge between two blocks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockEdge {
    /// `edge:<start>-><end>`, `@2`, `@3` for repeats.
    pub ast: String,
    /// v12's `id`: `<k>-<start>-<end>` for the k-th edge between the two.
    pub id: String,
    /// The start block's id.
    pub start: String,
    /// The end block's id.
    pub end: String,
    /// The quoted label, or `''`.
    pub label: String,
    /// The label was written as a markdown string.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub markdown: bool,
    /// `arrow_point`, `arrow_circle`, `arrow_cross` or `arrow_open`.
    pub arrow_type_start: String,
    /// `arrow_point`, `arrow_circle`, `arrow_cross` or `''`.
    pub arrow_type_end: String,
    /// `normal` or `thick`.
    pub thickness: String,
    /// `solid` or `dotted`.
    pub pattern: String,
}

/// A `classDef`; repeats add to the first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockClassDef {
    /// The class name.
    pub id: String,
    /// The styles.
    pub styles: Vec<String>,
    /// The styles with `color` in them, `fill` → `bgFill` and `color` → `fill`.
    pub text_styles: Vec<String>,
}

/// A parsed block diagram.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockModel {
    /// The top-level blocks in source order.
    pub blocks: Vec<Block>,
    /// The top level's last `columns` (-1 for `auto` or none).
    pub columns: f64,
    /// In source order.
    pub edges: Vec<BlockEdge>,
    /// In order of first definition.
    pub class_defs: Vec<BlockClassDef>,
    /// Whether the source has a `classDef`, `class` or `style` statement, named blocks or not:
    /// the text output drops them all (`ASCII_DROPPED`). Not part of the model's JSON form.
    #[serde(skip)]
    pub style_statements: bool,
}
