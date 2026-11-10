// Ported from @mermaid-js/diagram-gitgraph 13.0.0-alpha.1, `src/plugin.ts` (`option`) and
// `src/layout/env.ts` (`envOf`, `lengthOf`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `gitGraph` config section. It keeps the values as given (so front matter and
//! `%%{init}%%` round-trip), and reads them as upstream does: each key only when it has the
//! type it must have.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::parser::ParseOptions;

/// A `gitGraph` config length the layout can't honour: it draws with the default instead.
pub const GIT_CONFIG_IGNORED: &str = "GIT_CONFIG_IGNORED";

/// The `gitGraph` config section as given; unset keys take upstream's defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GitGraphConfig {
    /// Scale the SVG to its container (true); only `false` turns it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// How far above the drawing the title's baseline is (25 px), a number of at least 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_top_margin: Option<Value>,
    /// The space around the drawing (8 px), a number of at least 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagram_padding: Option<Value>,
    /// The first branch's name (`main`), when a string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_branch_name: Option<Value>,
    /// The first branch's `order:` (0), when a number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_branch_order: Option<Value>,
    /// Label commits with their ids (true); only `false` turns it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_commit_label: Option<Value>,
    /// Draw the branch lines and names (true); only `false` turns it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_branches: Option<Value>,
    /// Turn commit labels by 45 degrees (true); only `false` turns it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotate_commit_label: Option<Value>,
    /// Place each commit one step after its closest parent rather than one after the other
    /// (false); only `true` turns it on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parallel_commits: Option<Value>,
}

/// A value upstream sees: the core drops a `null` before the plugin reads the section.
fn given(v: &Option<Value>) -> Option<&Value> {
    v.as_ref().filter(|v| !v.is_null())
}

/// One config warning: its message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ignored {
    /// The message.
    pub message: String,
    /// `gitGraph.<key>`.
    pub path: String,
}

/// The config as the layout reads it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// `showCommitLabel`.
    pub show_commit_label: bool,
    /// `showBranches`.
    pub show_branches: bool,
    /// `rotateCommitLabel`.
    pub rotate_commit_label: bool,
    /// `parallelCommits`.
    pub parallel_commits: bool,
    /// `titleTopMargin`, px.
    pub title_top_margin: f64,
    /// `diagramPadding`, px.
    pub diagram_padding: f64,
}

/// The default `titleTopMargin`, px.
pub const TITLE_TOP_MARGIN: f64 = 25.0;
/// The default `diagramPadding`, px.
pub const DIAGRAM_PADDING: f64 = 8.0;

impl GitGraphConfig {
    /// Whether the SVG scales to its container: only `false` turns it off.
    pub fn use_max_width(&self) -> bool {
        given(&self.use_max_width) != Some(&Value::Bool(false))
    }

    fn off(v: &Option<Value>) -> bool {
        given(v) == Some(&Value::Bool(false))
    }

    /// The parse options: `mainBranchName` when a string, `mainBranchOrder` when a number.
    pub fn parse_options(&self) -> ParseOptions {
        let mut o = ParseOptions::default();
        if let Some(Value::String(s)) = given(&self.main_branch_name) {
            o.main_branch_name = s.clone();
        }
        if let Some(Value::Number(n)) = given(&self.main_branch_order)
            && let Some(f) = n.as_f64()
        {
            o.main_branch_order = f;
        }
        o
    }

    /// The layout's settings, with a warning for each length it could not use.
    pub fn settings(&self) -> (Settings, Vec<Ignored>) {
        let mut ignored = Vec::new();
        let mut length = |key: &str, v: &Option<Value>, fallback: f64| -> f64 {
            let Some(v) = given(v) else {
                return fallback;
            };
            if let Value::Number(n) = v
                && let Some(f) = n.as_f64()
                && f.is_finite()
                && f >= 0.0
            {
                return f;
            }
            let path = format!("gitGraph.{key}");
            ignored.push(Ignored {
                message: format!(
                    "Ignored {path}: it is not a number of at least 0; using {}",
                    naiad_core::jsnum::to_string(fallback)
                ),
                path,
            });
            fallback
        };
        let title_top_margin = length("titleTopMargin", &self.title_top_margin, TITLE_TOP_MARGIN);
        let diagram_padding = length("diagramPadding", &self.diagram_padding, DIAGRAM_PADDING);
        let settings = Settings {
            show_commit_label: !Self::off(&self.show_commit_label),
            show_branches: !Self::off(&self.show_branches),
            rotate_commit_label: !Self::off(&self.rotate_commit_label),
            parallel_commits: given(&self.parallel_commits) == Some(&Value::Bool(true)),
            title_top_margin,
            diagram_padding,
        };
        (settings, ignored)
    }
}
