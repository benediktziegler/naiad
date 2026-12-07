// Ported from @mermaid-js/diagram-treeview 13.0.0-beta.5, `src/model.ts`, `src/config.ts`
// (`highlighted`) and `src/parser/normalise.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The treeView model: the nodes in source order (the tree read depth first), each with the
//! indices of its children, and the top ones.

use std::collections::HashMap;

use naiad_core::Range;

use crate::convert::node_icon;

/// One node of the tree.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeNode {
    /// The name, a directory's without its `/`.
    pub name: String,
    /// Whether the name ended with `/`.
    pub directory: bool,
    /// Its name was written as a markdown string.
    pub markdown: bool,
    /// How deep it sits: 0 for the top nodes.
    pub depth: usize,
    /// Its indent as written (UTF-16 units of blanks).
    pub level: usize,
    /// The indices of its children in [`TreeViewModel::nodes`].
    pub children: Vec<usize>,
    /// Its AST id: `node:` and its name path (`@n` for a repeat in one directory).
    pub ast_id: String,
    /// The name and its annotations in the source (bytes).
    pub range: Range,
    /// `icon(…)`: `none` for `icon()`.
    pub icon: Option<String>,
    /// `:::class`.
    pub css_class: Option<String>,
    /// `## description`.
    pub description: Option<String>,
}

/// A parsed treeView.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TreeViewModel {
    /// The indices of the top nodes.
    pub roots: Vec<usize>,
    /// Every node, in source order.
    pub nodes: Vec<TreeNode>,
    /// The title (the in-text one, else front matter's).
    pub title: Option<String>,
    /// The in-text title's AST id.
    pub title_ast_id: Option<String>,
    /// `accTitle`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
    /// Whether the source has an `accTitle` or `accDescr` statement.
    pub acc_statements: bool,
    /// The parse's warning codes, in source order.
    pub warnings: Vec<String>,
}

/// Whether a node's row is highlighted: its class is `highlight`.
pub fn highlighted(node: &TreeNode) -> bool {
    node.css_class.as_deref() == Some("highlight")
}

/// A node as the parser read it.
#[derive(Debug, Clone)]
pub struct ParsedNode {
    pub name: String,
    pub markdown: bool,
    pub directory: bool,
    pub level: usize,
    pub range: Range,
    pub icon: Option<String>,
    pub css_class: Option<String>,
    pub description: Option<String>,
}

/// `%`, `/` and `@` percent-encoded, so a name path reads back one way.
fn escape_name(name: &str) -> String {
    if !name.contains(['%', '/', '@']) {
        return name.to_owned();
    }
    let mut out = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        match c {
            '%' => out.push_str("%25"),
            '/' => out.push_str("%2F"),
            '@' => out.push_str("%40"),
            c => out.push(c),
        }
    }
    out
}

/// Places the nodes in the tree (v12 `addNode`): each one's depth, id and children. Returns
/// the nodes in source order and the top ones. No recursion.
pub fn build_tree(parsed: Vec<ParsedNode>) -> (Vec<TreeNode>, Vec<usize>) {
    let mut roots = Vec::new();
    let mut all: Vec<TreeNode> = Vec::with_capacity(parsed.len());
    // The open nodes: index, level and name path.
    let mut stack: Vec<(usize, usize, String)> = Vec::new();
    let mut paths: HashMap<String, usize> = HashMap::new();
    for n in parsed {
        while stack.last().is_some_and(|s| n.level <= s.1) {
            stack.pop();
        }
        let parent = stack.last();
        let path = match parent {
            Some(p) => format!("{}/{}", p.2, escape_name(&n.name)),
            None => escape_name(&n.name),
        };
        let count = paths.entry(path.clone()).or_insert(0);
        *count += 1;
        let ast_id = if *count == 1 {
            format!("node:{path}")
        } else {
            format!("node:{path}@{count}")
        };
        let index = all.len();
        match parent {
            Some(p) => all[p.0].children.push(index),
            None => roots.push(index),
        }
        let depth = stack.len();
        all.push(TreeNode {
            name: n.name,
            markdown: n.markdown,
            directory: n.directory,
            depth,
            level: n.level,
            children: Vec::new(),
            ast_id,
            range: n.range,
            icon: n.icon.as_deref().map(node_icon),
            css_class: n.css_class.filter(|c| !c.is_empty()),
            description: n.description.filter(|d| !d.is_empty()),
        });
        stack.push((index, n.level, path));
    }
    (all, roots)
}
