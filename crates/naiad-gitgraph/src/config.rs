// Ported from mermaid 12.3.0, the `gitGraph` section of `src/schemas/config.schema.yaml` (its
// defaults) as `src/diagrams/git/gitGraphAst.ts` and `gitGraphRenderer.ts` read it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `gitGraph` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `gitGraph` config section, with Mermaid 12's defaults. Read leniently: `null` or a value
/// of the wrong type means the default (with a `GITGRAPH_CONFIG_IGNORED` warning for a wrong
/// type), and a length must be a finite number of at least 0.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct GitGraphConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// How far above the drawing the title's baseline is (25).
    pub title_top_margin: f64,
    /// The space around the drawing (8).
    pub diagram_padding: f64,
    /// The first branch's name (`main`).
    pub main_branch_name: String,
    /// The first branch's place among the branches (0); branches are sorted by `order:`.
    pub main_branch_order: f64,
    /// Label commits with their ids.
    pub show_commit_label: bool,
    /// Draw the branches' lines and names.
    pub show_branches: bool,
    /// Turn commit labels by 45 degrees.
    pub rotate_commit_label: bool,
    /// Place commits by their distance from their parents rather than one after the other.
    pub parallel_commits: bool,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for GitGraphConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`GitGraphConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    title_top_margin: Option<Value>,
    diagram_padding: Option<Value>,
    main_branch_name: Option<Value>,
    main_branch_order: Option<Value>,
    show_commit_label: Option<Value>,
    show_branches: Option<Value>,
    rotate_commit_label: Option<Value>,
    parallel_commits: Option<Value>,
}

struct Reader(Vec<String>);

impl Reader {
    fn number(&mut self, key: &str, v: Option<Value>, default: f64, min: f64) -> f64 {
        match v {
            None | Some(Value::Null) => default,
            Some(Value::Number(n)) => match n.as_f64() {
                Some(x) if x.is_finite() && x >= min => x,
                _ => self.refuse(key, default),
            },
            Some(_) => self.refuse(key, default),
        }
    }

    fn string(&mut self, key: &str, v: Option<Value>, default: &str) -> String {
        match v {
            None | Some(Value::Null) => default.to_owned(),
            Some(Value::String(s)) => s,
            Some(_) => self.refuse(key, default.to_owned()),
        }
    }

    fn flag(&mut self, key: &str, v: Option<Value>, default: bool) -> bool {
        match v {
            None | Some(Value::Null) => default,
            Some(Value::Bool(b)) => b,
            Some(_) => self.refuse(key, default),
        }
    }

    fn refuse<T>(&mut self, key: &str, default: T) -> T {
        self.0.push(format!("gitGraph.{key}"));
        default
    }
}

impl From<RawConfig> for GitGraphConfig {
    fn from(r: RawConfig) -> Self {
        let mut rd = Reader(Vec::new());
        Self {
            use_max_width: rd.flag("useMaxWidth", r.use_max_width, true),
            title_top_margin: rd.number("titleTopMargin", r.title_top_margin, 25.0, 0.0),
            diagram_padding: rd.number("diagramPadding", r.diagram_padding, 8.0, 0.0),
            main_branch_name: rd.string("mainBranchName", r.main_branch_name, "main"),
            main_branch_order: rd.number(
                "mainBranchOrder",
                r.main_branch_order,
                0.0,
                f64::NEG_INFINITY,
            ),
            show_commit_label: rd.flag("showCommitLabel", r.show_commit_label, true),
            show_branches: rd.flag("showBranches", r.show_branches, true),
            rotate_commit_label: rd.flag("rotateCommitLabel", r.rotate_commit_label, true),
            parallel_commits: rd.flag("parallelCommits", r.parallel_commits, false),
            refused: rd.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: GitGraphConfig = serde_json::from_value(serde_json::json!({
            "diagramPadding": -1,
            "showBranches": null,
            "mainBranchName": 3,
            "mainBranchOrder": -2,
        }))
        .unwrap();
        assert_eq!(c.diagram_padding, 8.0);
        assert!(c.show_branches);
        assert_eq!(c.main_branch_name, "main");
        assert_eq!(c.main_branch_order, -2.0);
        assert_eq!(
            c.refused,
            ["gitGraph.diagramPadding", "gitGraph.mainBranchName"]
        );
    }
}
