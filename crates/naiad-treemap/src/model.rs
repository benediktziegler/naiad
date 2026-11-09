// Ported from mermaid 12.3.0, `src/diagrams/treemap/types.ts` and `db.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parsed treemap.

/// A node: a section (which may hold others) or a leaf with a value.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// The name, without its quotes.
    pub name: String,
    /// The depth in the tree (0 for the top-level nodes).
    pub level: usize,
    /// Whether it is a section (v12 gives sections a list of children, leaves none).
    pub section: bool,
    /// A leaf's value (`parseFloat` of the number without its commas: NaN when it has no
    /// digits); `None` for a section.
    pub value: Option<f64>,
    /// The class after `:::`.
    pub class_selector: Option<String>,
    /// The style declarations of that class, as v12 compiles them (empty: none).
    pub styles: Vec<String>,
    /// The children, as indices into [`TreemapModel::nodes`], in order.
    pub children: Vec<usize>,
}

/// A `classDef`: its declarations, split as v12 splits them.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassDef {
    /// The class name.
    pub id: String,
    /// Every declaration, in order (a repeated `classDef` adds to them).
    pub styles: Vec<String>,
    /// The declarations v12 takes for label styles (only bare property names such as `color`
    /// pass its check).
    pub text_styles: Vec<String>,
}

/// A parsed treemap.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TreemapModel {
    /// The title.
    pub title: String,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// Every node, in the order of the source (which is v12's depth-first order).
    pub nodes: Vec<Node>,
    /// The top-level nodes, as indices into `nodes`.
    pub roots: Vec<usize>,
    /// The classes, in the order they were first defined.
    pub classes: Vec<ClassDef>,
}
