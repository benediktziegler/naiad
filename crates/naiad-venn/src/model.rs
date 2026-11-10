// Ported from mermaid 12.3.0, `src/diagrams/venn/vennDB.ts` (what the DB keeps).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parse model: what v12's venn DB hands its renderer.

/// A set (one name) or an intersection of sets (`union`), as declared.
#[derive(Debug, Clone, PartialEq)]
pub struct Subset {
    /// The set names, sorted (by UTF-16 code units, as JavaScript sorts).
    pub sets: Vec<String>,
    /// The size: the declared one, else `10 / n²` for `n` names.
    pub size: f64,
    /// The label, when one was given.
    pub label: Option<String>,
}

/// A `text` node: a label placed inside a set or an intersection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextNode {
    /// The sets of the area it belongs to, sorted.
    pub sets: Vec<String>,
    /// Its id (also its text when it has no label).
    pub id: String,
    /// Its label.
    pub label: Option<String>,
}

/// A `style` statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleEntry {
    /// The sets it styles (an area, or a text node's id), sorted.
    pub targets: Vec<String>,
    /// The declarations, by name, in the order JavaScript keeps an object's keys.
    pub styles: Vec<(String, String)>,
}

/// A parsed venn diagram.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VennModel {
    /// The title (sanitized), or empty.
    pub title: String,
    /// The sets and intersections, in source order.
    pub subsets: Vec<Subset>,
    /// The text nodes, in source order.
    pub text_nodes: Vec<TextNode>,
    /// The styles, in source order.
    pub styles: Vec<StyleEntry>,
}

/// JavaScript's default `Array.prototype.sort` order for strings: by UTF-16 code units.
pub fn js_sort(names: &mut [String]) {
    names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
}
