// Ported from mermaid 12.3.0, `src/diagrams/git/gitGraphAst.ts` (the DB: `commit`, `branch`,
// `merge`, `cherryPick`, `checkout`) and `src/utils.ts` (`random`, whose ids naiad makes
// deterministic).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The git graph DB: what each command does to the graph, and the errors v12 throws.

use std::collections::HashMap;

use naiad_core::v12::sanitize_text;

use crate::config::GitGraphConfig;
use crate::model::{Branch, Commit, CommitType, Direction, GitGraphModel};

/// The most commits and branches naiad lays out (Mermaid 12 has no limit; its layout takes
/// quadratic time).
pub const NODE_LIMIT: usize = 5_000;

/// An error v12 throws: a diagnostic code and message.
#[derive(Debug, Clone, PartialEq)]
pub struct DbError {
    /// The diagnostic code.
    pub code: &'static str,
    /// The message.
    pub message: String,
}

fn fail<T>(code: &'static str, message: impl Into<String>) -> Result<T, DbError> {
    Err(DbError {
        code,
        message: message.into(),
    })
}

/// The DB's records (`state.records`).
pub struct Db {
    model: GitGraphModel,
    /// Index of each id in `model.commits`.
    index: HashMap<String, usize>,
    /// Index of each branch in `model.heads`.
    branch_index: HashMap<String, usize>,
    /// The checked-out commit's id.
    head: Option<String>,
    seq: usize,
    /// How many random hex digits the ids have used.
    random_calls: u32,
}

/// The `n`-th hex digit naiad uses where v12 calls `Math.random()`. The generator of the test
/// fixtures makes v12's `Math.random` return the same digits.
fn random_digit(n: u32) -> char {
    let d = n.wrapping_mul(0x9e37_79b1) >> 28;
    char::from_digit(d, 16).expect("a hex digit")
}

impl Db {
    /// An empty graph with the main branch.
    pub fn new(config: &GitGraphConfig) -> Self {
        let main = config.main_branch_name.clone();
        let mut branch_index = HashMap::new();
        branch_index.insert(main.clone(), 0);
        Self {
            model: GitGraphModel {
                title: String::new(),
                acc_title: String::new(),
                acc_descr: String::new(),
                direction: Direction::Lr,
                current_branch: main.clone(),
                branches: vec![Branch {
                    name: main.clone(),
                    order: config.main_branch_order,
                }],
                heads: vec![(main, None)],
                commits: Vec::new(),
            },
            index: HashMap::new(),
            branch_index,
            head: None,
            seq: 0,
            random_calls: 0,
        }
    }

    /// The model, for the setters that need no logic.
    pub fn model_mut(&mut self) -> &mut GitGraphModel {
        &mut self.model
    }

    /// The finished model.
    pub fn finish(self) -> GitGraphModel {
        self.model
    }

    /// How many commits and branches there are (what [`NODE_LIMIT`] counts).
    pub fn len(&self) -> usize {
        self.model.commits.len() + self.model.branches.len()
    }

    /// `random({ length: 7 })`.
    fn random_id(&mut self) -> String {
        (0..7)
            .map(|_| {
                let d = random_digit(self.random_calls);
                self.random_calls = self.random_calls.wrapping_add(1);
                d
            })
            .collect()
    }

    fn get(&self, id: &str) -> Option<&Commit> {
        self.index.get(id).map(|&i| &self.model.commits[i])
    }

    /// The branch's last commit: `None` for an unknown branch, `Some(None)` for one without
    /// commits.
    fn branch_head(&self, name: &str) -> Option<Option<&str>> {
        self.branch_index
            .get(name)
            .map(|&i| self.model.heads[i].1.as_deref())
    }

    fn set_branch_head(&mut self, name: &str, id: Option<String>) {
        match self.branch_index.get(name) {
            Some(&i) => self.model.heads[i].1 = id,
            None => {
                self.branch_index
                    .insert(name.to_owned(), self.model.heads.len());
                self.model.heads.push((name.to_owned(), id));
            }
        }
    }

    /// Adds `commit` as the new head (`commits.set`, `branches.set`).
    fn push(&mut self, commit: Commit) {
        let id = commit.id.clone();
        let branch = commit.branch.clone();
        match self.index.get(&id) {
            Some(&i) => self.model.commits[i] = commit,
            None => {
                self.index.insert(id.clone(), self.model.commits.len());
                self.model.commits.push(commit);
            }
        }
        self.head = Some(id.clone());
        self.set_branch_head(&branch, Some(id));
    }

    fn next_seq(&mut self) -> usize {
        let s = self.seq;
        self.seq += 1;
        s
    }

    fn parents(&self, second: Option<String>) -> Vec<String> {
        match &self.head {
            None => Vec::new(),
            Some(h) => std::iter::once(h.clone()).chain(second).collect(),
        }
    }

    /// `commit`.
    pub fn commit(
        &mut self,
        id: Option<&str>,
        msg: &str,
        kind: CommitType,
        tags: &[String],
    ) -> Result<(), DbError> {
        let id = id.map(sanitize_text).filter(|id| !id.is_empty());
        let message = sanitize_text(msg);
        let tags = tags.iter().map(|t| sanitize_text(t)).collect();
        let seq = self.seq;
        let id = match id {
            Some(id) => id,
            None => format!("{seq}-{}", self.random_id()),
        };
        self.next_seq();
        let commit = Commit {
            id,
            message,
            seq,
            kind,
            custom_type: None,
            custom_id: false,
            tags,
            parents: self.parents(None),
            branch: self.model.current_branch.clone(),
        };
        self.push(commit);
        Ok(())
    }

    /// `branch`.
    pub fn branch(&mut self, name: &str, order: f64) -> Result<(), DbError> {
        let name = sanitize_text(name);
        if self.branch_index.contains_key(&name) {
            return fail(
                "GITGRAPH_BRANCH_EXISTS",
                format!(
                    "Trying to create an existing branch. (Help: Either use a new name if you want create a new branch or try using \"checkout {name}\")"
                ),
            );
        }
        let head = self.head.clone();
        self.set_branch_head(&name, head);
        self.model.branches.push(Branch {
            name: name.clone(),
            order,
        });
        self.checkout(&name)
    }

    /// `checkout`.
    pub fn checkout(&mut self, name: &str) -> Result<(), DbError> {
        let name = sanitize_text(name);
        let Some(head) = self.branch_head(&name) else {
            return fail(
                "GITGRAPH_NO_BRANCH",
                format!(
                    "Trying to checkout branch which is not yet created. (Help try using \"branch {name}\")"
                ),
            );
        };
        self.head = head
            .filter(|id| !id.is_empty())
            .and_then(|id| self.get(id))
            .map(|c| c.id.clone());
        self.model.current_branch = name;
        Ok(())
    }

    /// `merge`.
    pub fn merge(
        &mut self,
        branch: &str,
        id: &str,
        kind: Option<CommitType>,
        tags: &[String],
    ) -> Result<(), DbError> {
        let other = sanitize_text(branch);
        let custom_id = sanitize_text(id);
        let current = self.model.current_branch.clone();
        let current_head = self.branch_head(&current).flatten().map(str::to_owned);
        let other_head = self.branch_head(&other).flatten().map(str::to_owned);
        let current_commit = current_head
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|i| self.get(i));
        let other_commit = other_head
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|i| self.get(i));
        if let (Some(c), Some(_)) = (current_commit, other_commit)
            && c.branch == other
        {
            return fail(
                "GITGRAPH_MERGE_ITSELF",
                format!("Cannot merge branch '{other}' into itself."),
            );
        }
        if current == other {
            return fail(
                "GITGRAPH_MERGE_ITSELF",
                "Incorrect usage of \"merge\". Cannot merge a branch to itself",
            );
        }
        let Some(current_commit) = current_commit else {
            return fail(
                "GITGRAPH_MERGE_NO_COMMITS",
                format!("Incorrect usage of \"merge\". Current branch ({current})has no commits"),
            );
        };
        if !self.branch_index.contains_key(&other) {
            return fail(
                "GITGRAPH_NO_BRANCH",
                format!(
                    "Incorrect usage of \"merge\". Branch to be merged ({other}) does not exist"
                ),
            );
        }
        let Some(other_commit) = other_commit else {
            return fail(
                "GITGRAPH_MERGE_NO_COMMITS",
                format!(
                    "Incorrect usage of \"merge\". Branch to be merged ({other}) has no commits"
                ),
            );
        };
        if current_commit.id == other_commit.id {
            return fail(
                "GITGRAPH_MERGE_SAME_HEAD",
                "Incorrect usage of \"merge\". Both branches have same head",
            );
        }
        if !custom_id.is_empty() && self.index.contains_key(&custom_id) {
            return fail(
                "GITGRAPH_DUPLICATE_ID",
                format!(
                    "Incorrect usage of \"merge\". Commit with id:{custom_id} already exists, use different custom id"
                ),
            );
        }
        let seq = self.seq;
        let id = if custom_id.is_empty() {
            format!("{seq}-{}", self.random_id())
        } else {
            custom_id.clone()
        };
        self.next_seq();
        let commit = Commit {
            id,
            message: format!("merged branch {other} into {current}"),
            seq,
            kind: CommitType::Merge,
            custom_type: kind,
            custom_id: !custom_id.is_empty(),
            // v12 does not sanitize a merge's tags.
            tags: tags.to_vec(),
            parents: self.parents(Some(other_head.unwrap_or_default())),
            branch: current,
        };
        self.push(commit);
        Ok(())
    }

    /// `cherryPick`. `tags` is `None` without `tag:`.
    pub fn cherry_pick(
        &mut self,
        id: Option<&str>,
        tags: Option<&[String]>,
        parent: Option<&str>,
    ) -> Result<(), DbError> {
        let source_id = id.map(sanitize_text).unwrap_or_default();
        let tags: Option<Vec<String>> = tags.map(|t| t.iter().map(|t| sanitize_text(t)).collect());
        let parent = parent.map(sanitize_text).filter(|p| !p.is_empty());
        let missing = || {
            fail(
                "GITGRAPH_CHERRY_PICK",
                "Incorrect usage of \"cherryPick\". Source commit id should exist and provided",
            )
        };
        if source_id.is_empty() {
            return missing();
        }
        let Some(source) = self.get(&source_id).cloned() else {
            return missing();
        };
        if let Some(p) = &parent
            && !source.parents.contains(p)
        {
            return fail(
                "GITGRAPH_CHERRY_PICK",
                "Invalid operation: The specified parent commit is not an immediate parent of the cherry-picked commit.",
            );
        }
        if source.kind == CommitType::Merge && parent.is_none() {
            return fail(
                "GITGRAPH_CHERRY_PICK",
                "Incorrect usage of cherry-pick: If the source commit is a merge commit, an immediate parent commit must be specified.",
            );
        }
        let current = self.model.current_branch.clone();
        if source.branch == current {
            return fail(
                "GITGRAPH_CHERRY_PICK",
                "Incorrect usage of \"cherryPick\". Source commit is already on current branch",
            );
        }
        let current_has_commit = self
            .branch_head(&current)
            .flatten()
            .filter(|s| !s.is_empty())
            .is_some_and(|i| self.get(i).is_some());
        if !current_has_commit {
            return fail(
                "GITGRAPH_CHERRY_PICK",
                format!(
                    "Incorrect usage of \"cherry-pick\". Current branch ({current})has no commits"
                ),
            );
        }
        let seq = self.seq;
        let id = format!("{seq}-{}", self.random_id());
        self.next_seq();
        let tags = match tags {
            Some(t) => t.into_iter().filter(|t| !t.is_empty()).collect(),
            None => vec![format!(
                "cherry-pick:{}{}",
                source.id,
                if source.kind == CommitType::Merge {
                    format!("|parent:{}", parent.as_deref().unwrap_or("undefined"))
                } else {
                    String::new()
                }
            )],
        };
        let commit = Commit {
            id,
            message: format!("cherry-picked {} into {current}", source.message),
            seq,
            kind: CommitType::CherryPick,
            custom_type: None,
            custom_id: false,
            tags,
            parents: self.parents(Some(source.id.clone())),
            branch: current,
        };
        self.push(commit);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_deterministic() {
        let mut db = Db::new(&GitGraphConfig::default());
        db.commit(None, "", CommitType::Normal, &[]).unwrap();
        db.commit(None, "", CommitType::Normal, &[]).unwrap();
        let m = db.finish();
        // The ids the fixture generator gets from v12 with the same digits.
        assert_eq!(m.commits[0].id, "0-093d71b");
        assert_eq!(m.commits[1].id, "1-5f82c60");
    }
}
