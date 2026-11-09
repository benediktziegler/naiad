// Ported from mermaid 12.3.0, `src/diagrams/kanban/kanbanDb.ts` (`getData`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parse model: the nodes v12's kanban DB hands its renderer.

/// A section (a column) or an item (a card).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KanbanNode {
    /// The id (the text when none is written, or `kbn<n>` when that is empty).
    pub id: String,
    /// The label, as markdown.
    pub label: String,
    /// A section, not an item.
    pub section: bool,
    /// An item's section id.
    pub parent: Option<String>,
    /// The indentation (UTF-16 units of white space before the node).
    pub level: usize,
    /// `@{ ticket: … }`.
    pub ticket: Option<String>,
    /// `@{ priority: … }` (`Very High`, `High`, `Medium`, `Low`, `Very Low` set a colour).
    pub priority: Option<String>,
    /// `@{ assigned: … }`.
    pub assigned: Option<String>,
    /// `::icon(…)` or `@{ icon: … }` (v12 does not draw it).
    pub icon: Option<String>,
}

/// A parsed kanban diagram: each section followed by its items, as `getData` lists them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KanbanModel {
    /// The nodes.
    pub nodes: Vec<KanbanNode>,
}
