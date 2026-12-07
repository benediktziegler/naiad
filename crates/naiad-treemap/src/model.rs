// Ported from @mermaid-js/diagram-treemap 13.0.0-beta.5, `src/model.ts` and
// `src/parser/ast.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parse model of a treemap.

use std::collections::HashMap;

/// A row of the tree: a section (a name with rows under it) or a leaf (a name and a value).
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// Whether it is a leaf (it has a value) or a section.
    pub leaf: bool,
    /// The name, without its quotes.
    pub name: String,
    /// The depth in the tree: 0 for a top row.
    pub depth: usize,
    /// The rows under a section.
    pub children: Vec<Node>,
    /// The AST id: `node:` and the name path, with `@n` for a repeat.
    pub ast_id: String,
    /// A leaf's value as v12 read it (`parseFloat` with the commas removed; may be NaN).
    pub value: Option<f64>,
    /// The class after `:::`.
    pub class_selector: Option<String>,
    /// The name is a markdown string (`"`…`"`), its backticks kept (#1368).
    pub markdown: bool,
}

impl Drop for Node {
    /// Without recursion, so that a deep tree does not overflow the stack.
    fn drop(&mut self) {
        let mut stack = std::mem::take(&mut self.children);
        while let Some(mut n) = stack.pop() {
            stack.append(&mut n.children);
        }
    }
}

/// A class from `classDef`: every `classDef` of a name, its styles appended in source order.
#[derive(Debug, Clone, PartialEq)]
pub struct Class {
    /// The class name.
    pub name: String,
    /// The style declarations (`fill:#f00`).
    pub styles: Vec<String>,
    /// The styles that are just a text property name (v12's `isLabelStyle`).
    pub text_styles: Vec<String>,
    /// The AST id of the first `classDef` of the name.
    pub ast_id: String,
}

/// A parsed treemap.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TreemapModel {
    /// The top rows.
    pub roots: Vec<Node>,
    /// The classes, in order of their first `classDef`.
    pub classes: Vec<Class>,
    /// The `title` (or the front matter's), if any.
    pub title: Option<String>,
    /// The AST id of the `title` statement that set it.
    pub title_ast_id: Option<String>,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// Each class's index in `classes`, by name.
    pub(crate) class_index: HashMap<String, usize>,
}

impl TreemapModel {
    /// The styles v12 wrote on a node of class `name`: the class's styles, or none when no
    /// `classDef` defines it.
    pub fn class_styles(&self, name: Option<&str>) -> &[String] {
        let found = name.and_then(|n| match self.class_index.get(n) {
            Some(&i) => self.classes.get(i),
            // A model built by hand, without the index.
            None if self.class_index.is_empty() => self.classes.iter().find(|c| c.name == n),
            None => None,
        });
        found.map_or(&[], |c| &c.styles)
    }

    /// Indexes the classes by name (the first of a name wins).
    pub(crate) fn index_classes(&mut self) {
        self.class_index.clear();
        for (i, c) in self.classes.iter().enumerate() {
            self.class_index.entry(c.name.clone()).or_insert(i);
        }
    }
}
