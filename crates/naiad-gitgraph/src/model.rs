// Ported from @mermaid-js/diagram-gitgraph 13.0.0-alpha.1, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The git graph model: what v12's `gitGraphAst.ts` DB held after a parse. Text is kept as
//! written: ids, messages, tags and branch names are the source values after string conversion
//! (quotes off, `\x` unescaped).

/// The direction of the commit axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    /// Left to right (the default).
    #[default]
    LR,
    /// Top to bottom.
    TB,
    /// Bottom to top.
    BT,
}

impl Direction {
    /// The direction as written.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LR => "LR",
            Self::TB => "TB",
            Self::BT => "BT",
        }
    }
}

/// What a commit is drawn as (v12's `commitType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitType {
    /// A plain commit.
    Normal,
    /// A reverted commit: a cross.
    Reverse,
    /// A highlighted commit: a square.
    Highlight,
    /// A merge.
    Merge,
    /// A cherry-pick.
    CherryPick,
}

impl CommitType {
    /// v12's name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Reverse => "REVERSE",
            Self::Highlight => "HIGHLIGHT",
            Self::Merge => "MERGE",
            Self::CherryPick => "CHERRY_PICK",
        }
    }
}

/// A commit.
#[derive(Debug, Clone, PartialEq)]
pub struct Commit {
    /// The `id:` value, or a derived `<seq>-<7 hex digits>`.
    pub id: String,
    /// Whether `id:` gave the id (a non-empty one). v12 draws a merge's label only then.
    pub custom_id: bool,
    /// `msg:` (or the bare string); for a merge `merged branch <b> into <c>`, for a cherry-pick
    /// `cherry-picked <source message> into <c>`.
    pub message: String,
    /// Creation order, from 0.
    pub seq: usize,
    /// Its type.
    pub kind: CommitType,
    /// A merge's `type:`, which it is drawn as (v12 `customType`).
    pub custom_type: Option<CommitType>,
    /// Tags in source order.
    pub tags: Vec<String>,
    /// Parent ids. A duplicate id can make a parent itself or a later commit: the parent graph
    /// may have cycles.
    pub parents: Vec<String>,
    /// The branch the commit was made on.
    pub branch: String,
    /// The statement that made it: `c:<id>`, `c#<k>`, `m:<branch>#<k>` or `cp:<source>#<k>`.
    pub ast: String,
}

/// A branch.
#[derive(Debug, Clone, PartialEq)]
pub struct Branch {
    /// Its name.
    pub name: String,
    /// `order:`, 0 without one; the main branch's is `mainBranchOrder`.
    pub order: f64,
    /// The id of its latest commit.
    pub head: Option<String>,
    /// `b:<name>`; `None` for the main branch, which no statement makes.
    pub ast: Option<String>,
}

/// A parsed git graph.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GitGraphModel {
    /// The header's direction.
    pub direction: Direction,
    /// Commits by `seq`; a commit whose id a later commit reuses is gone.
    pub commits: Vec<Commit>,
    /// Branches in drawing order: by `order`, ties in creation order.
    pub branches: Vec<Branch>,
    /// `mainBranchName`.
    pub main_branch: String,
    /// The branch checked out at the end.
    pub current_branch: String,
    /// The id of the commit checked out at the end.
    pub head: Option<String>,
    /// The in-text `title` if non-empty, else the front-matter `title`.
    pub title: Option<String>,
    /// `accTitle`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
}
