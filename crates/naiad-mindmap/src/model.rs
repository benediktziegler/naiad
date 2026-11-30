// Ported from @mermaid-js/diagram-mindmap 13.0.0-alpha.1, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The mindmap model: the nodes in source order, each with its parent, children, shape and
//! decorations.

use naiad_core::Range;

/// The number of non-root sections; v12's `MAX_SECTIONS - 1`.
pub const MINDMAP_SECTIONS: usize = 11;

/// How nodes get their colour section (`mindmap.colorBy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorBy {
    /// Each branch of the root has its own colour.
    #[default]
    Branch,
    /// Each depth has its own colour.
    Depth,
}

impl ColorBy {
    /// The name upstream uses.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Branch => "branch",
            Self::Depth => "depth",
        }
    }
}

/// A node's shape (v12 `getType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// No brackets: a plain node with a rule under it.
    Default,
    /// `(text)`.
    Rounded,
    /// `[text]`.
    Rect,
    /// `((text))`.
    Circle,
    /// `)text(`.
    Cloud,
    /// `))text((`.
    Bang,
    /// `{{text}}`.
    Hexagon,
}

impl Shape {
    /// The name upstream uses.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Rounded => "rounded",
            Self::Rect => "rect",
            Self::Circle => "circle",
            Self::Cloud => "cloud",
            Self::Bang => "bang",
            Self::Hexagon => "hexagon",
        }
    }
}

/// A node's `::icon(…)`.
#[derive(Debug, Clone, PartialEq)]
pub struct Icon {
    /// The reference as written.
    pub text: String,
    /// Its range in the source (UTF-8 bytes).
    pub range: Range,
}

/// One node.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// The AST id (`n:<id>`).
    pub ast: String,
    /// The id as written (the label when the node has none).
    pub id: String,
    /// The text drawn.
    pub label: String,
    /// The shape.
    pub shape: Shape,
    /// The indent less the root's (v12's `level`).
    pub level: usize,
    /// The depth in the tree: 0 for the root.
    pub depth: usize,
    /// The index of the parent; `None` for the root.
    pub parent: Option<usize>,
    /// The children's indices, in source order.
    pub children: Vec<usize>,
    /// The `:::` classes.
    pub classes: Vec<String>,
    /// The `::icon(…)`.
    pub icon: Option<Icon>,
    /// The colour section; `None` for the root.
    pub section: Option<usize>,
    /// The label was written as a markdown string, whose backticks are not in `label`; v13
    /// reads bullets and inline code there only (D564).
    pub markdown: bool,
}

/// A parsed mindmap.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MindmapModel {
    /// The nodes in source order; the first is the root.
    pub nodes: Vec<Node>,
    /// How sections were assigned.
    pub color_by: ColorBy,
}

/// Each node's section for `colorBy` (v12 `assignSections`), for nodes in source order:
/// `None` for the root; per top-level branch, the branch's index among the root's children
/// modulo [`MINDMAP_SECTIONS`]; per depth, `(depth - 1)` modulo it.
pub fn mindmap_sections(nodes: &[Node], color_by: ColorBy) -> Vec<Option<usize>> {
    let mut out: Vec<Option<usize>> = Vec::with_capacity(nodes.len());
    let mut branch = 0usize;
    for node in nodes {
        let s = match node.parent {
            None => None,
            Some(_) if color_by == ColorBy::Depth => Some((node.depth - 1) % MINDMAP_SECTIONS),
            Some(_) if node.depth == 1 => {
                branch += 1;
                Some((branch - 1) % MINDMAP_SECTIONS)
            }
            Some(p) => out[p],
        };
        out.push(s);
    }
    out
}
