// Ported from mermaid 12.3.0, `src/diagrams/treeView/types.ts` and `db.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parsed tree view.

/// A directory or a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// v12's `level`: the node's indentation in characters (`-1` for the root).
    pub level: i64,
    /// The name, without its quotes and without the `/` that makes it a directory.
    pub name: String,
    /// Whether it is a directory (its name ended with `/`; the root is one).
    pub directory: bool,
    /// The class after `:::`.
    pub css_class: Option<String>,
    /// The icon in `icon(…)`: `none` for `icon()`.
    pub icon: Option<String>,
    /// The text after `##`, sanitized.
    pub description: Option<String>,
    /// The depth below the root (the root is 0).
    pub depth: usize,
    /// The children, as indices into [`TreeViewModel::nodes`].
    pub children: Vec<usize>,
}

/// A parsed tree view: the root `/` and the nodes under it, in source order (depth first).
#[derive(Debug, Clone, PartialEq)]
pub struct TreeViewModel {
    /// `title` (or the front matter's).
    pub title: String,
    /// `accTitle`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
    /// The nodes; the first is the root.
    pub nodes: Vec<Node>,
}

impl Default for TreeViewModel {
    fn default() -> Self {
        Self {
            title: String::new(),
            acc_title: String::new(),
            acc_descr: String::new(),
            nodes: vec![Node {
                level: -1,
                name: "/".into(),
                directory: true,
                css_class: None,
                icon: None,
                description: None,
                depth: 0,
                children: Vec::new(),
            }],
        }
    }
}
