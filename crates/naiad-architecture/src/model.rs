// Ported from @mermaid-js/diagram-architecture 13.0.0-beta.5, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parsed architecture diagram: v12's DB contents, in its insertion order.

/// A side of a service or junction an edge meets: `L`, `R`, `T` or `B`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// `L`.
    Left,
    /// `R`.
    Right,
    /// `T`.
    Top,
    /// `B`.
    Bottom,
}

impl Side {
    /// The side a letter names.
    pub fn from_letter(s: &str) -> Option<Side> {
        Some(match s {
            "L" => Side::Left,
            "R" => Side::Right,
            "T" => Side::Top,
            "B" => Side::Bottom,
            _ => return None,
        })
    }

    /// The side's letter.
    pub fn letter(self) -> &'static str {
        match self {
            Side::Left => "L",
            Side::Right => "R",
            Side::Top => "T",
            Side::Bottom => "B",
        }
    }

    /// Whether it is `L` or `R`.
    pub fn horizontal(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }
}

/// A group (`group id(icon)[title] in parent`).
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// The id.
    pub id: String,
    /// The icon name, if any.
    pub icon: Option<String>,
    /// The label, if any.
    pub title: Option<String>,
    /// The label was written as a markdown string, `"`…`"` (#1368).
    pub title_markdown: bool,
    /// The parent group, when the parent checks passed.
    pub parent: Option<String>,
    /// The statement's AST id (`group:<id>`).
    pub ast_id: String,
}

/// A service (`service id(icon)[title] in group`, or with a `"text icon"`).
#[derive(Clone, Debug, PartialEq)]
pub struct Service {
    /// The id.
    pub id: String,
    /// The icon name, if any.
    pub icon: Option<String>,
    /// The text icon, if any.
    pub icon_text: Option<String>,
    /// The text icon was written as a markdown string.
    pub icon_text_markdown: bool,
    /// The label, if any.
    pub title: Option<String>,
    /// The label was written as a markdown string.
    pub title_markdown: bool,
    /// The group, when the parent checks passed.
    pub parent: Option<String>,
    /// The statement's AST id (`service:<id>`).
    pub ast_id: String,
}

/// A junction (`junction id in group`).
#[derive(Clone, Debug, PartialEq)]
pub struct Junction {
    /// The id.
    pub id: String,
    /// The group, when the parent checks passed.
    pub parent: Option<String>,
    /// The statement's AST id (`junction:<id>`).
    pub ast_id: String,
}

/// An edge (`a:R --> L:b`).
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    /// The left-hand id.
    pub lhs_id: String,
    /// The side the edge leaves the left-hand end by.
    pub lhs_dir: Side,
    /// Whether an arrowhead points into the left-hand end.
    pub lhs_into: bool,
    /// Whether the left-hand end meets its group's border (`{group}` on an end in a group).
    pub lhs_group: bool,
    /// The right-hand id.
    pub rhs_id: String,
    /// The side the edge meets the right-hand end by.
    pub rhs_dir: Side,
    /// Whether an arrowhead points into the right-hand end.
    pub rhs_into: bool,
    /// Whether the right-hand end meets its group's border.
    pub rhs_group: bool,
    /// The label, if any.
    pub title: Option<String>,
    /// The label was written as a markdown string.
    pub title_markdown: bool,
    /// The statement's AST id (`edge:<a>-><b>`, then `@2`, …).
    pub ast_id: String,
}

/// `align row` or `align column`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignDirection {
    /// `row`.
    Row,
    /// `column`.
    Column,
}

impl AlignDirection {
    /// `row` or `column`.
    pub fn name(self) -> &'static str {
        match self {
            AlignDirection::Row => "row",
            AlignDirection::Column => "column",
        }
    }
}

/// An `align` statement whose checks passed.
#[derive(Clone, Debug, PartialEq)]
pub struct Alignment {
    /// Row or column.
    pub direction: AlignDirection,
    /// The services and junctions to line up.
    pub members: Vec<String>,
    /// The statement's AST id (`align:<n>`).
    pub ast_id: String,
}

/// A parsed architecture diagram.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArchitectureModel {
    /// Groups, in declaration order.
    pub groups: Vec<Group>,
    /// Services, in declaration order.
    pub services: Vec<Service>,
    /// Junctions, in declaration order.
    pub junctions: Vec<Junction>,
    /// Edges whose checks passed, in order.
    pub edges: Vec<Edge>,
    /// Alignments whose checks passed, in order.
    pub alignments: Vec<Alignment>,
    /// The in-text title if non-empty, else the front matter's (not drawn).
    pub title: Option<String>,
    /// The AST id of the in-text title that set it.
    pub title_ast_id: Option<String>,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// The codes of the parse warnings, in source order.
    pub warnings: Vec<String>,
}
