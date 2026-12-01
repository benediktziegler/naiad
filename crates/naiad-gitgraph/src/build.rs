// Ported from @mermaid-js/diagram-gitgraph 13.0.0-alpha.4, `src/parser/build.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The model builder: v12's `GitGraphState` (its DB), whose checks are diagnostics.

use std::collections::{HashMap, HashSet};

use naiad_core::Severity;
use naiad_core::limits::limit_breach;

use crate::model::{Branch, Commit, CommitType};
use crate::parser::Found;

/// The 32-bit golden-ratio constant of Pele's `nextId`.
const GOLDEN: u64 = 0x9e37_79b1;

/// A value with its range (UTF-16 units).
#[derive(Debug, Clone)]
pub struct Spanned {
    pub value: String,
    pub range: (usize, usize),
}

/// What a `commit` statement gives the builder.
pub struct CommitInput {
    /// The statement keyword, where the `maxNodes` check points without an id.
    pub keyword: (usize, usize),
    pub id: Option<Spanned>,
    pub message: String,
    pub kind: Option<CommitType>,
    pub tags: Vec<String>,
    pub ast: String,
}

/// What a `merge` statement gives the builder.
pub struct MergeInput {
    /// The statement keyword, where the `maxNodes` check points without an id.
    pub keyword: (usize, usize),
    pub branch: Spanned,
    pub id: Option<Spanned>,
    pub kind: Option<CommitType>,
    pub tags: Vec<String>,
    pub ast: String,
}

/// What a `cherry-pick` statement gives the builder.
pub struct PickInput {
    /// The statement keyword, where the `maxNodes` check points without an id.
    pub keyword: (usize, usize),
    pub id: Option<Spanned>,
    pub parent: Option<Spanned>,
    /// `None` without any `tag:` (v12's empty array became `undefined`).
    pub tags: Option<Vec<String>>,
    pub ast: String,
    /// Where a missing `id:` is reported.
    pub missing: (usize, usize),
}

/// One parse's git state.
pub struct GitBuilder {
    pub main_branch: String,
    /// Every `id:` value a `commit` or `merge` writes, which derived ids keep clear of.
    written: HashSet<String>,
    /// In first-insertion order; a later commit with the same id replaces the value in place.
    commits: Vec<Commit>,
    by_id: HashMap<String, usize>,
    /// Each branch's head id, by name; `branches` keeps the creation order.
    heads: HashMap<String, Option<String>>,
    /// Name, order and AST id, in creation order.
    branches: Vec<(String, f64, Option<String>)>,
    /// The index into `commits` of the checked-out commit.
    head: Option<usize>,
    pub current: String,
    seq: usize,
    /// The integrator's cap on commits and branches (`maxNodes`).
    max_nodes: f64,
    /// Commits and branches so far, the main branch included.
    items: usize,
}

impl GitBuilder {
    pub fn new(
        main_branch: String,
        main_order: f64,
        written: HashSet<String>,
        max_nodes: f64,
    ) -> Self {
        let mut heads = HashMap::new();
        heads.insert(main_branch.clone(), None);
        Self {
            branches: vec![(main_branch.clone(), main_order, None)],
            current: main_branch.clone(),
            main_branch,
            written,
            commits: Vec::new(),
            by_id: HashMap::new(),
            heads,
            head: None,
            seq: 0,
            max_nodes,
            items: 1,
        }
    }

    /// Pele's `nextId`: `<seq>-` and seven hex digits of a multiplicative hash of the sequence
    /// number; an id already in use, or written anywhere in the text, moves to the next salt.
    fn next_id(&self) -> String {
        let mut salt = self.seq as u64 + 1;
        loop {
            // `Math.imul(salt, GOLDEN) >>> 0`: both operands taken modulo 2^32.
            let h = (salt as u32).wrapping_mul(GOLDEN as u32);
            let hex = format!("{h:08x}");
            let id = format!("{}-{}", self.seq, &hex[..7]);
            if !self.by_id.contains_key(&id) && !self.written.contains(&id) {
                return id;
            }
            salt += GOLDEN;
        }
    }

    fn get(&self, id: &str) -> Option<&Commit> {
        self.by_id.get(id).map(|&i| &self.commits[i])
    }

    fn add(&mut self, commit: Commit, at: (usize, usize), out: &mut Vec<Found>) {
        let id = commit.id.clone();
        let index = match self.by_id.get(&id) {
            Some(&i) => {
                self.commits[i] = commit;
                i
            }
            None => {
                self.commits.push(commit);
                self.by_id.insert(id.clone(), self.commits.len() - 1);
                self.commits.len() - 1
            }
        };
        self.head = Some(index);
        self.heads.insert(self.current.clone(), Some(id));
        self.check_nodes(at, out);
    }

    /// The integrator's cap, after a commit or a branch is added (#721).
    fn check_nodes(&mut self, at: (usize, usize), out: &mut Vec<Found>) {
        self.items += 1;
        if let Some(m) = limit_breach(self.items, self.max_nodes, "commits and branches") {
            out.push(("NODE_LIMIT", Severity::Error, m, at));
        }
    }

    fn head_of(&self, branch: &str) -> Option<&Commit> {
        self.heads
            .get(branch)
            .and_then(|h| h.as_deref())
            .and_then(|id| self.get(id))
    }

    fn head_id(&self) -> Option<String> {
        self.head.map(|i| self.commits[i].id.clone())
    }

    /// v12 `commit`.
    pub fn commit(&mut self, input: CommitInput, out: &mut Vec<Found>) {
        let given = input
            .id
            .as_ref()
            .map(|i| i.value.clone())
            .filter(|v| !v.is_empty());
        let id = given.clone().unwrap_or_else(|| self.next_id());
        let at = match (&input.id, &given) {
            (Some(spanned), Some(_)) => spanned.range,
            _ => input.keyword,
        };
        if let (Some(spanned), Some(g)) = (&input.id, &given)
            && self.by_id.contains_key(&id)
        {
            out.push((
                "GIT_DUPLICATE_ID",
                Severity::Warning,
                format!(
                    "The commit id `{g}` is already used: this commit replaces the earlier one, \
                     which is no longer drawn. Give each commit its own id."
                ),
                spanned.range,
            ));
        }
        let commit = Commit {
            id,
            custom_id: given.is_some(),
            message: input.message,
            seq: self.seq,
            kind: input.kind.unwrap_or(CommitType::Normal),
            custom_type: None,
            tags: input.tags,
            parents: self.head_id().into_iter().collect(),
            branch: self.current.clone(),
            ast: input.ast,
        };
        self.seq += 1;
        self.add(commit, at, out);
    }

    /// v12 `branch`: create it at the current head and check it out.
    pub fn branch(&mut self, name: Spanned, order: f64, ast: String, out: &mut Vec<Found>) {
        if self.heads.contains_key(&name.value) {
            let n = &name.value;
            out.push((
                "GIT_BRANCH_EXISTS",
                Severity::Error,
                format!(
                    "The branch `{n}` already exists. Give the new branch another name, or write \
                     `checkout {n}` to switch to it."
                ),
                name.range,
            ));
            return;
        }
        self.heads.insert(name.value.clone(), self.head_id());
        self.branches.push((name.value.clone(), order, Some(ast)));
        self.check_nodes(name.range, out);
        self.switch_to(name.value);
    }

    /// v12 `checkout` (and `switch`).
    pub fn checkout(&mut self, name: Spanned, out: &mut Vec<Found>) {
        if !self.heads.contains_key(&name.value) {
            let n = &name.value;
            out.push((
                "GIT_UNKNOWN_BRANCH",
                Severity::Error,
                format!(
                    "There is no branch `{n}` to check out yet. Create it first with `branch {n}`."
                ),
                name.range,
            ));
            return;
        }
        self.switch_to(name.value);
    }

    fn switch_to(&mut self, name: String) {
        self.head = self
            .heads
            .get(&name)
            .and_then(|h| h.as_deref())
            .and_then(|id| self.by_id.get(id).copied());
        self.current = name;
    }

    /// v12 `merge`: its seven checks in v12's order, then the merge commit.
    pub fn merge(&mut self, input: MergeInput, out: &mut Vec<Found>) {
        let current = self.current.clone();
        let other = input.branch.value.clone();
        let at = input.branch.range;
        let custom_id = input
            .id
            .as_ref()
            .map(|i| i.value.clone())
            .filter(|v| !v.is_empty());
        let current_commit = self
            .head_of(&current)
            .map(|c| (c.id.clone(), c.branch.clone()));
        let other_head = self.heads.get(&other).cloned().flatten();
        let other_commit = other_head
            .as_deref()
            .and_then(|id| self.get(id))
            .map(|c| c.id.clone());
        let mut fail = |code: &'static str, message: String, range: (usize, usize)| {
            out.push((code, Severity::Error, message, range));
        };
        if let (Some((_, branch)), Some(_)) = (&current_commit, &other_commit)
            && *branch == other
        {
            fail(
                "GIT_MERGE_INTO_ITSELF",
                format!(
                    "Cannot merge `{other}` here: the head of the current branch `{current}` is a \
                     commit of `{other}`, so the branch would be merged into itself. Add a commit \
                     on `{current}` first."
                ),
                at,
            );
            return;
        }
        if current == other {
            fail(
                "GIT_MERGE_CURRENT_BRANCH",
                format!(
                    "Cannot merge `{other}` into itself: it is the current branch. Check out the \
                     branch to merge into first, e.g. `checkout {}`.",
                    self.main_branch
                ),
                at,
            );
            return;
        }
        let Some((current_id, _)) = current_commit else {
            fail(
                "GIT_MERGE_NO_COMMITS",
                format!(
                    "Cannot merge into `{current}`: the current branch has no commits yet. Add a \
                     `commit` on `{current}` before the merge."
                ),
                at,
            );
            return;
        };
        if !self.heads.contains_key(&other) {
            fail(
                "GIT_MERGE_UNKNOWN_BRANCH",
                format!(
                    "There is no branch `{other}` to merge. Create it with `branch {other}` and \
                     commit on it first."
                ),
                at,
            );
            return;
        }
        let Some(other_id) = other_commit else {
            fail(
                "GIT_MERGE_EMPTY_BRANCH",
                format!(
                    "Cannot merge `{other}`: it has no commits yet. Add a `commit` on `{other}` \
                     before the merge."
                ),
                at,
            );
            return;
        };
        // Both heads are looked up by id, so the same id is the same commit.
        if current_id == other_id {
            fail(
                "GIT_MERGE_SAME_HEAD",
                format!(
                    "Cannot merge `{other}` into `{current}`: both branches end at the same \
                     commit, so there is nothing to merge. Add a commit on `{other}` first."
                ),
                at,
            );
            return;
        }
        if let (Some(spanned), Some(cid)) = (&input.id, &custom_id)
            && self.by_id.contains_key(cid)
        {
            fail(
                "GIT_MERGE_DUPLICATE_ID",
                format!(
                    "The commit id `{cid}` is already used, and a merge needs an id of its own. \
                     Choose another id."
                ),
                spanned.range,
            );
            return;
        }
        let parents = match self.head_id() {
            Some(h) => vec![h, other_head.unwrap_or_default()],
            None => Vec::new(),
        };
        let at = match (&input.id, &custom_id) {
            (Some(spanned), Some(_)) => spanned.range,
            _ => input.keyword,
        };
        let commit = Commit {
            id: custom_id.clone().unwrap_or_else(|| self.next_id()),
            custom_id: custom_id.is_some(),
            message: format!("merged branch {other} into {current}"),
            seq: self.seq,
            kind: CommitType::Merge,
            custom_type: input.kind,
            tags: input.tags,
            parents,
            branch: current,
            ast: input.ast,
        };
        self.seq += 1;
        self.add(commit, at, out);
    }

    /// v12 `cherryPick`: its five reachable checks in v12's order, then the new commit.
    pub fn cherry_pick(&mut self, input: PickInput, out: &mut Vec<Found>) {
        let Some(source) = self.pick_source(&input, out) else {
            return;
        };
        let current = self.current.clone();
        let parent = input.parent.as_ref().map(|p| p.value.clone());
        let tag = if source.kind == CommitType::Merge {
            format!(
                "cherry-pick:{}|parent:{}",
                source.id,
                parent.unwrap_or_default()
            )
        } else {
            format!("cherry-pick:{}", source.id)
        };
        let tags = match input.tags {
            Some(t) => t.into_iter().filter(|t| !t.is_empty()).collect(),
            None => vec![tag],
        };
        let parents = match self.head_id() {
            Some(h) => vec![h, source.id.clone()],
            None => Vec::new(),
        };
        let commit = Commit {
            id: self.next_id(),
            custom_id: false,
            message: format!("cherry-picked {} into {current}", source.message),
            seq: self.seq,
            kind: CommitType::CherryPick,
            custom_type: None,
            tags,
            parents,
            branch: current,
            ast: input.ast,
        };
        self.seq += 1;
        self.add(commit, input.keyword, out);
    }

    /// The commit a cherry-pick copies, or `None` after reporting the check that failed.
    fn pick_source(&self, input: &PickInput, out: &mut Vec<Found>) -> Option<Commit> {
        let current = &self.current;
        let source_id = input
            .id
            .as_ref()
            .map(|i| i.value.as_str())
            .filter(|v| !v.is_empty());
        let at = input.id.as_ref().map_or(input.missing, |i| i.range);
        let mut fail = |code: &'static str, message: String, range: (usize, usize)| {
            out.push((code, Severity::Error, message, range));
        };
        let Some(source) = source_id.and_then(|id| self.get(id)) else {
            let message = match source_id {
                Some(id) => format!(
                    "There is no commit `{id}` to cherry-pick. Name the commit with `id:` where \
                     it is made, and cherry-pick it after that."
                ),
                None => "A cherry-pick needs the id of the commit to copy, e.g. `cherry-pick \
                         id:\"A\"`."
                    .to_owned(),
            };
            fail("GIT_CHERRY_PICK_UNKNOWN_COMMIT", message, at);
            return None;
        };
        let parent = input
            .parent
            .as_ref()
            .map(|p| p.value.as_str())
            .filter(|v| !v.is_empty());
        if let (Some(p), Some(spanned)) = (parent, &input.parent)
            && !source.parents.iter().any(|x| x == p)
        {
            let message = if source.parents.is_empty() {
                format!(
                    "`{p}` is not a parent of `{}`, which has none: leave `parent:` out.",
                    source.id
                )
            } else {
                let names: Vec<String> = source.parents.iter().map(|x| format!("`{x}`")).collect();
                format!(
                    "`{p}` is not a parent of `{}`: `parent:` names one of {}.",
                    source.id,
                    names.join(" or ")
                )
            };
            fail("GIT_CHERRY_PICK_NOT_A_PARENT", message, spanned.range);
            return None;
        }
        if source.kind == CommitType::Merge && parent.is_none() {
            fail(
                "GIT_CHERRY_PICK_MERGE_PARENT",
                format!(
                    "`{id}` is a merge commit: say which of its parents to follow with \
                     `parent:`, e.g. `cherry-pick id:\"{id}\" parent:\"{first}\"`.",
                    id = source.id,
                    first = source.parents.first().map_or("", String::as_str)
                ),
                at,
            );
            return None;
        }
        if source.branch == *current {
            fail(
                "GIT_CHERRY_PICK_SAME_BRANCH",
                format!(
                    "`{}` is already on the current branch `{current}`. Check out another branch \
                     before cherry-picking it.",
                    source.id
                ),
                at,
            );
            return None;
        }
        if self.head_of(current).is_none() {
            fail(
                "GIT_CHERRY_PICK_NO_COMMITS",
                format!(
                    "Cannot cherry-pick onto `{current}`: the current branch has no commits yet. \
                     Add a `commit` on `{current}` first."
                ),
                at,
            );
            return None;
        }
        Some(source.clone())
    }

    /// The commits by `seq` (v12 `getCommitsArray`).
    pub fn commit_list(&self) -> Vec<Commit> {
        let mut list = self.commits.clone();
        list.sort_by_key(|c| c.seq);
        list
    }

    /// The branches in drawing order (v12 `getBranchesAsObjArray`: by order, a stable sort).
    pub fn branch_list(&self) -> Vec<Branch> {
        let mut list: Vec<Branch> = self
            .branches
            .iter()
            .map(|(name, order, ast)| Branch {
                name: name.clone(),
                order: *order,
                head: self.heads.get(name).cloned().flatten(),
                ast: ast.clone(),
            })
            .collect();
        list.sort_by(|a, b| js_compare(a.order - b.order));
        list
    }

    /// The id of the commit checked out at the end.
    pub fn head(&self) -> Option<String> {
        self.head_id()
    }
}

/// How `Array.prototype.sort` reads a comparator's result: NaN counts as equal.
fn js_compare(d: f64) -> std::cmp::Ordering {
    if d < 0.0 {
        std::cmp::Ordering::Less
    } else if d > 0.0 {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    }
}
