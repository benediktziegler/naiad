// Ported from mermaid 12.3.0, `src/diagrams/git/gitGraphTypes.ts` and the state of
// `src/diagrams/git/gitGraphAst.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parsed git graph.

/// A commit's kind (`commitType`), with v12's numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitType {
    /// A plain commit (0).
    Normal,
    /// `type: REVERSE` (1): drawn crossed out.
    Reverse,
    /// `type: HIGHLIGHT` (2): drawn as a square.
    Highlight,
    /// A merge commit (3).
    Merge,
    /// A cherry-picked commit (4).
    CherryPick,
}

impl CommitType {
    /// v12's number for the kind.
    pub fn number(self) -> u8 {
        match self {
            Self::Normal => 0,
            Self::Reverse => 1,
            Self::Highlight => 2,
            Self::Merge => 3,
            Self::CherryPick => 4,
        }
    }

    /// The class v12 gives a commit of this kind (`getCommitClassType`).
    pub fn class(self) -> &'static str {
        match self {
            Self::Normal => "commit-normal",
            Self::Reverse => "commit-reverse",
            Self::Highlight => "commit-highlight",
            Self::Merge => "commit-merge",
            Self::CherryPick => "commit-cherry-pick",
        }
    }
}

/// The direction the graph grows in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Left to right (the default).
    Lr,
    /// Top to bottom.
    Tb,
    /// Bottom to top.
    Bt,
}

impl Direction {
    /// `LR`, `TB` or `BT`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Lr => "LR",
            Self::Tb => "TB",
            Self::Bt => "BT",
        }
    }

    /// Whether branches run down the page.
    pub fn vertical(self) -> bool {
        self != Self::Lr
    }
}

/// A commit.
#[derive(Debug, Clone, PartialEq)]
pub struct Commit {
    /// Its id: the author's, or `<seq>-<7 hex digits>`.
    pub id: String,
    /// Its message.
    pub message: String,
    /// Its place in the order of commands (0, 1, …).
    pub seq: usize,
    /// Its kind.
    pub kind: CommitType,
    /// A merge's `type:`, which it is drawn as.
    pub custom_type: Option<CommitType>,
    /// Whether a merge has an author's id (only those get a label).
    pub custom_id: bool,
    /// Its tags, in source order.
    pub tags: Vec<String>,
    /// Its parents' ids: none, one, or two for a merge or a cherry-pick.
    pub parents: Vec<String>,
    /// The branch it is on.
    pub branch: String,
}

impl Commit {
    /// The kind it is drawn as: a merge's `type:`, else its own.
    pub fn symbol(&self) -> CommitType {
        self.custom_type.unwrap_or(self.kind)
    }
}

/// A branch, as declared.
#[derive(Debug, Clone, PartialEq)]
pub struct Branch {
    /// Its name.
    pub name: String,
    /// Its `order:` (0 without one).
    pub order: f64,
}

/// A parsed git graph.
#[derive(Debug, Clone, PartialEq)]
pub struct GitGraphModel {
    /// The title.
    pub title: String,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// The direction.
    pub direction: Direction,
    /// The branch checked out at the end.
    pub current_branch: String,
    /// The branches in declaration order, the main branch first.
    pub branches: Vec<Branch>,
    /// Each branch's last commit, in declaration order.
    pub heads: Vec<(String, Option<String>)>,
    /// The commits, in the order v12's map keeps them: by first use of their id. A commit
    /// that reuses an id replaces the earlier one in its place.
    pub commits: Vec<Commit>,
}

impl GitGraphModel {
    /// The branches in drawing order: sorted by `order:`, ties in declaration order
    /// (`getBranchesAsObjArray`).
    pub fn ordered_branches(&self) -> Vec<&Branch> {
        let mut b: Vec<&Branch> = self.branches.iter().collect();
        // `(a.order ?? 0) - (b.order ?? 0)`: NaN (∞ - ∞) compares equal.
        b.sort_by(|x, y| {
            let d = x.order - y.order;
            if d < 0.0 {
                std::cmp::Ordering::Less
            } else if d > 0.0 {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        });
        b
    }

    /// The commits by `seq`.
    pub fn commits_by_seq(&self) -> Vec<&Commit> {
        let mut c: Vec<&Commit> = self.commits.iter().collect();
        c.sort_by_key(|c| c.seq);
        c
    }
}
