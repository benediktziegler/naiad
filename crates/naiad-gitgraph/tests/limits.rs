//! Limits and robustness at scale: the default `maxNodes` cap, and the largest graphs it lets
//! through. Each must fail with a diagnostic or render, quickly, and no config value panics.

use std::time::{Duration, Instant};

use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_core::{Error, Severity};
use naiad_gitgraph::{GitGraphConfig, render_preprocessed, render_svg};
use serde_json::{Value, json};

/// The default `maxNodes` (commits and branches together).
const MAX_COMMITS: usize = naiad_core::limits::DEFAULT_LIMITS.max_nodes as usize;

const QUICK: Duration = Duration::from_secs(10);

fn render(src: &str, config: &GitGraphConfig) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_svg(src, config, &TableMeasurer, "naiad");
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    r
}

fn error_codes(r: Result<String, Error>) -> Vec<String> {
    match r {
        Err(Error::Parse { diagnostics }) => diagnostics
            .into_iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| d.code)
            .collect(),
        other => panic!("expected a parse error, got {other:?}"),
    }
}

#[test]
fn too_many_commits() {
    let mut src = String::from("gitGraph\n");
    for _ in 0..=MAX_COMMITS + 5 {
        src.push_str("commit\n");
    }
    assert_eq!(
        error_codes(render(&src, &GitGraphConfig::default())),
        ["NODE_LIMIT"]
    );
    // Merges and cherry-picks count too.
    let mut src = String::from("gitGraph\ncommit id: \"A\"\nbranch b\n");
    for i in 0..=MAX_COMMITS {
        src.push_str(&format!(
            "commit\ncheckout main\nmerge b id: \"M{i}\"\ncheckout b\n"
        ));
    }
    assert_eq!(
        error_codes(render(&src, &GitGraphConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn too_many_branches() {
    let mut src = String::from("gitGraph\n");
    for i in 0..=MAX_COMMITS {
        src.push_str(&format!("branch b{i}\n"));
    }
    assert_eq!(
        error_codes(render(&src, &GitGraphConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn the_most_commits_lay_out_quickly() {
    // Two branches merged back and forth: every arrow is rerouted around the commits between
    // its ends, and takes a free lane among all the others.
    for parallel in [false, true] {
        for dir in ["", " TB:", " BT:"] {
            let mut src = format!("gitGraph{dir}\ncommit\nbranch b\n");
            let mut n = 1;
            while n + 4 < MAX_COMMITS {
                src.push_str(
                    "commit\ncommit\ncheckout main\ncommit\nmerge b\ncheckout b\nmerge main\n",
                );
                n += 6;
            }
            let config = GitGraphConfig {
                parallel_commits: Some(Value::Bool(parallel)),
                ..GitGraphConfig::default()
            };
            let svg = render(&src, &config).unwrap();
            assert!(svg.contains("commit-merge"));
        }
    }
    // Many branches, each with a tagged commit.
    let mut src = String::from("gitGraph\ncommit\n");
    for i in 0..3000 {
        src.push_str(&format!(
            "branch b{i} order: {}\ncommit tag: \"t{i}\"\ncheckout main\n",
            i % 7
        ));
    }
    render(&src, &GitGraphConfig::default()).unwrap();
}

#[test]
fn no_config_value_panics() {
    let src = "---\ntitle: T\n---\ngitGraph\n  commit tag: \"v1\"\n  branch develop\n  commit\n  checkout main\n  merge develop\n";
    let values = [
        json!(null),
        json!(true),
        json!(false),
        json!(0),
        json!(-1),
        json!(1e300),
        json!(-1e300),
        json!(f64::MAX),
        json!("x"),
        json!("12"),
        json!([1]),
        json!({"a": 1}),
    ];
    let keys = [
        "useMaxWidth",
        "titleTopMargin",
        "diagramPadding",
        "mainBranchName",
        "mainBranchOrder",
        "showCommitLabel",
        "showBranches",
        "rotateCommitLabel",
        "parallelCommits",
    ];
    for key in keys {
        for v in &values {
            let config: GitGraphConfig = serde_json::from_value(json!({ key: v })).unwrap();
            // Huge lengths fail as upstream does (a number SVG can't hold); nothing panics.
            let _ = render(src, &config);
        }
    }
    let themes = [
        json!({"gitCommitRadius": 1e308, "fontSize": "1e308px"}),
        json!({"commitLabelFontSize": "0px", "tagLabelFontSize": "-5px"}),
        json!({"fontWeight": "1e9", "gitArrowWidth": -1}),
    ];
    for t in themes {
        let theme = ThemeConfig {
            variables: t.as_object().cloned(),
            ..ThemeConfig::default()
        };
        let _ = render_preprocessed(
            src,
            &preprocess(src),
            &GitGraphConfig::default(),
            &theme,
            &TableMeasurer,
            "naiad",
        );
    }
}
