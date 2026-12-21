// Ported from @mermaid-js/diagram-venn 13.0.0, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The venn model: the sets and overlaps in source order, the text nodes and the styles.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde::ser::SerializeMap;

/// A set (one id) or an overlap (two or more, sorted).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Subset {
    /// The AST id of its statement.
    pub ast: String,
    /// Its set ids.
    pub sets: Vec<String>,
    /// Its size as written, else `10 / n²` for `n` ids written.
    pub size: f64,
    /// Its size was not written, so it is the default (`10`, or `10 / n²`).
    #[serde(rename = "defaultSize", skip_serializing_if = "std::ops::Not::not")]
    pub default_size: bool,
    /// Its label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Its label (or, without one, its id) was written as a markdown string (#1368).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub markdown: bool,
}

/// A text node in a set's or overlap's area.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TextNode {
    /// The AST id of its statement.
    pub ast: String,
    /// The sets of its area (sorted).
    pub sets: Vec<String>,
    /// Its id.
    pub id: String,
    /// Its label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Its label (or, without one, its id) was written as a markdown string (#1368).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub markdown: bool,
}

/// CSS-like properties in the order first written; a later value replaces an earlier one in
/// place, as in a JavaScript object.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Properties(pub Vec<(String, String)>);

impl Properties {
    /// `obj[key] = value`.
    pub fn set(&mut self, key: &str, value: &str) {
        match self.0.iter_mut().find(|(k, _)| k == key) {
            Some(e) => value.clone_into(&mut e.1),
            None => self.0.push((key.to_owned(), value.to_owned())),
        }
    }

    /// `obj[key]`.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

impl Serialize for Properties {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            m.serialize_entry(k, v)?;
        }
        m.end()
    }
}

/// A `style` statement.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Style {
    /// The AST id of its statement.
    pub ast: String,
    /// The ids it names (sorted).
    pub targets: Vec<String>,
    /// Its properties.
    pub properties: Properties,
}

/// A parsed venn diagram.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VennModel {
    /// The sets and overlaps, in source order (repeats kept).
    pub subsets: Vec<Subset>,
    /// The text nodes.
    pub text_nodes: Vec<TextNode>,
    /// The styles.
    pub styles: Vec<Style>,
    /// The title: the in-text one, else the front matter's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The in-text title was written as a markdown string (#1368).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub title_markdown: bool,
}

/// The id of a set entry (one id), or `None` for an overlap.
pub fn set_id_of(sets: &[String]) -> Option<&str> {
    match sets {
        [one] => Some(one),
        _ => None,
    }
}

/// The least number of sets of an overlap whose pairs v12 adds.
const WIDE: usize = 3;

/// v12's `ensurePairwiseSubsets`: which pairs the wide overlaps (three sets or more) cover.
pub struct PairwiseRule<'a> {
    entries: Vec<&'a [String]>,
    /// For each id, the wide overlaps it is in (indexes into `entries`).
    wide: HashMap<&'a str, HashSet<usize>>,
}

impl<'a> PairwiseRule<'a> {
    /// The rule over `entries` (subsets' sets, in source order).
    pub fn new(entries: Vec<&'a [String]>) -> Self {
        let mut wide: HashMap<&str, HashSet<usize>> = HashMap::new();
        for (n, sets) in entries.iter().enumerate() {
            if sets.len() < WIDE {
                continue;
            }
            for id in sets.iter() {
                wide.entry(id.as_str()).or_default().insert(n);
            }
        }
        Self { entries, wide }
    }

    /// Whether some wide overlap holds both `a` and `b`.
    pub fn covers(&self, a: &str, b: &str) -> bool {
        let (Some(x), Some(y)) = (self.wide.get(a), self.wide.get(b)) else {
            return false;
        };
        let (few, many) = if x.len() < y.len() { (x, y) } else { (y, x) };
        few.iter().any(|n| many.contains(n))
    }

    /// The pairs v12 adds: each pair of each wide overlap that no entry (nor an earlier added
    /// pair) has, in order.
    /// Each pair spends from `work`; `None` when the budget runs out.
    pub fn added(&self, work: &crate::solver::Work) -> Option<Vec<[String; 2]>> {
        let mut existing: HashSet<Vec<String>> = self.entries.iter().map(|e| e.to_vec()).collect();
        let mut out = Vec::new();
        for sets in &self.entries {
            if sets.len() < WIDE {
                continue;
            }
            let mut members: Vec<&String> = sets.iter().collect();
            members.sort_by(|a, b| js_cmp(a, b));
            for i in 0..members.len() - 1 {
                for j in i + 1..members.len() {
                    // Each pair becomes an area the solver works on: weighed so that at
                    // most 100,000 are added.
                    work.spend(crate::solver::WORK_LIMIT / 100_000);
                    if work.exhausted() {
                        return None;
                    }
                    let pair = vec![members[i].clone(), members[j].clone()];
                    if existing.contains(&pair) {
                        continue;
                    }
                    existing.insert(pair.clone());
                    out.push([pair[0].clone(), pair[1].clone()]);
                }
            }
        }
        Some(out)
    }
}

/// JavaScript's default string order: by UTF-16 code units.
pub fn js_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// JavaScript's `[...ids].sort()`.
pub fn js_sorted(ids: &[String]) -> Vec<String> {
    let mut out = ids.to_vec();
    out.sort_by(|a, b| js_cmp(a, b));
    out
}
