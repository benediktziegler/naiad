// Ported from @mermaid-js/diagram-kanban 13.0.0-alpha.1, `src/model.ts` and `src/priority.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The kanban model: the items in source order and the columns that hold them.

use serde::Serialize;

/// The priorities a card draws a bar for, most urgent first.
pub const BAR_PRIORITIES: [&str; 4] = ["Very High", "High", "Low", "Very Low"];

/// The priority v12 accepts without a bar.
pub const NO_BAR_PRIORITY: &str = "Medium";

/// Whether a card with priority `p` draws a bar.
pub fn is_bar_priority(p: &str) -> bool {
    BAR_PRIORITIES.contains(&p)
}

/// Whether `p` is one of the five priorities v12 knows.
pub fn is_known_priority(p: &str) -> bool {
    is_bar_priority(p) || p == NO_BAR_PRIORITY
}

/// How a priority was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PriorityKind {
    /// A YAML string.
    Text,
    /// Any other truthy YAML value, kept as its source text.
    Other,
}

/// One item: a column or a card.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// The AST id of its statement.
    pub ast: String,
    /// Its id as written (the text when it has none).
    pub id: String,
    /// Its label: the shape's text, or `label` from its data.
    pub label: String,
    /// Its label was written as a markdown string.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub markdown: bool,
    /// Its indent, in code units.
    pub level: usize,
    /// Whether it is a column (indented as deep as the first item).
    pub is_column: bool,
    /// The index of its column (its own for a column).
    pub column: usize,
    /// Its `:::` classes.
    pub classes: Vec<String>,
    /// Its icon (`::icon(…)` or `icon` data); not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// `assigned` from its data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assigned: Option<String>,
    /// `ticket` from its data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket: Option<String>,
    /// `priority` from its data: the string, or the source text of another value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<String>,
    /// How `priority` was written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority_kind: Option<PriorityKind>,
    /// A card's column id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
}

/// A column: its item and its cards, as indices into [`KanbanModel::items`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Column {
    /// The column's item.
    pub item: usize,
    /// Its cards, in source order.
    pub cards: Vec<usize>,
}

/// A parsed kanban board.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct KanbanModel {
    /// Every item, in source order.
    pub items: Vec<Item>,
    /// The columns, in source order.
    pub columns: Vec<Column>,
}

impl KanbanModel {
    /// The items in board order: each column, then its cards.
    pub fn board_order(&self) -> impl Iterator<Item = &Item> {
        self.columns.iter().flat_map(|c| {
            std::iter::once(c.item)
                .chain(c.cards.iter().copied())
                .filter_map(|k| self.items.get(k))
        })
    }
}
