//! naiad's own limits: Mermaid 12 has none, so these inputs have no upstream output. Each
//! must fail with a diagnostic or render, quickly.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::text::TableMeasurer;
use naiad_core::{Error, Severity};
use naiad_treeview::{NODE_LIMIT, TreeViewConfig, render_svg};

const QUICK: Duration = Duration::from_secs(5);

fn render(src: &str, config: &TreeViewConfig) -> Result<String, Error> {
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
fn too_many_nodes() {
    let mut src = String::from("treeView-beta\n");
    for i in 0..=NODE_LIMIT {
        let _ = writeln!(src, "  n{i}");
    }
    assert_eq!(
        error_codes(render(&src, &TreeViewConfig::default())),
        ["NODE_LIMIT"]
    );
    let mut src = String::from("treeView-beta\n");
    for i in 0..NODE_LIMIT {
        let _ = writeln!(src, "  n{i} :::highlight ## d");
    }
    assert!(render(&src, &TreeViewConfig::default()).is_ok());
}

#[test]
fn deep_trees_render() {
    let mut src = String::from("treeView-beta\n");
    for i in 0..3_000 {
        let _ = writeln!(src, "{}d{i}/", " ".repeat(i + 1));
    }
    assert!(render(&src, &TreeViewConfig::default()).is_ok());
    let mut src = String::from("treeView-beta\n");
    for i in 0..1_000 {
        let _ = writeln!(src, "{}└── d{i}/", "    ".repeat(i));
    }
    assert!(render(&src, &TreeViewConfig::default()).is_ok());
}

#[test]
fn long_names_render() {
    let long = "w".repeat(200_000);
    let src = format!("treeView-beta\n  {long}/ ## {long}\n    \"{long}\" :::highlight\n");
    assert!(render(&src, &TreeViewConfig::default()).is_ok());
}

#[test]
fn extreme_config() {
    let config: TreeViewConfig = serde_json::from_value(serde_json::json!({
        "rowIndent": 1_000,
        "paddingX": 1_000,
        "paddingY": 1e-300,
        "lineThickness": 1_000,
        "showIcons": true,
    }))
    .unwrap();
    let mut src = String::from("treeView-beta\n");
    for i in 0..2_000 {
        let _ = writeln!(src, "{}d{i}/ :::highlight", " ".repeat(i + 1));
    }
    let svg = render(&src, &config).expect("renders");
    assert!(!svg.contains("Infinity") && !svg.contains("NaN"));
}
