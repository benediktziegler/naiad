// Ported from @mermaid-js/diagram-sankey 13.0.0-beta.5, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parsed sankey diagram.

use naiad_core::Range;

/// A node, in order of first occurrence.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// Its name, as v12 read it (trimmed, `""` as `"`).
    pub id: String,
    /// Its AST id, `node:<name>`.
    pub ast: String,
    /// Its first occurrence.
    pub range: Range,
    /// Its first occurrence is a quoted markdown string (`"`…`"`).
    pub markdown: bool,
}

/// A link, one per row.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    /// The source node's name.
    pub source: String,
    /// The target node's name.
    pub target: String,
    /// `parseFloat` of the value field (NaN, negative or infinite included).
    pub value: f64,
    /// The value drawn: `value`, or 0 when it is not a finite number of 0 or more.
    pub flow: f64,
    /// Its AST id, `link:<source>-><target>` (then `@2`, … for repeated rows).
    pub ast: String,
    /// The row, from the source field to the value field.
    pub range: Range,
    /// The source node's index.
    pub from: usize,
    /// The target node's index.
    pub to: usize,
}

/// A sankey diagram.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SankeyModel {
    /// The nodes, in order of first occurrence.
    pub nodes: Vec<Node>,
    /// The links, in row order.
    pub links: Vec<Link>,
    /// The front matter's title: the accessible name, never drawn.
    pub title: Option<String>,
}
