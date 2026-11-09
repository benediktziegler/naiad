// Ported from mermaid 12.3.0, `src/diagrams/sankey/sankeyDB.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parse model: v12's sankey DB.

/// A flow between two nodes.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    /// The source node's index in [`SankeyModel::nodes`].
    pub source: usize,
    /// The target node's index.
    pub target: usize,
    /// The value, `parseFloat` of the field (`NaN` when it is not a number).
    pub value: f64,
}

/// A parsed sankey diagram.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SankeyModel {
    /// The front matter's title (v12 does not draw it).
    pub title: String,
    /// The node ids (sanitized, as v12 keys them), in order of first use.
    pub nodes: Vec<String>,
    /// The links, in source order.
    pub links: Vec<Link>,
}
