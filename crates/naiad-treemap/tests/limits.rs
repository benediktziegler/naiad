//! naiad's own limits: Mermaid 12 has none, so these inputs have no upstream output. Each
//! must fail with a diagnostic or render, quickly.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::text::TableMeasurer;
use naiad_core::{Error, Severity};
use naiad_treemap::{NODE_LIMIT, TEXT_LIMIT, TreemapConfig, render_svg};

const QUICK: Duration = Duration::from_secs(5);

fn render(src: &str, config: &TreemapConfig) -> Result<String, Error> {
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
    let mut src = String::from("treemap\n");
    for i in 0..=NODE_LIMIT {
        let _ = writeln!(src, "\"n{i}\": 1");
    }
    assert_eq!(
        error_codes(render(&src, &TreemapConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn many_nodes_render() {
    let mut src = String::from("treemap\n");
    for s in 0..100 {
        let _ = writeln!(src, "\"s{s}\"");
        for i in 0..400 {
            let _ = writeln!(src, "  \"n{s}-{i}\": {}", i % 17 + 1);
        }
    }
    assert!(render(&src, &TreemapConfig::default()).is_ok());
}

#[test]
fn class_styles_count_per_node() {
    // A short source whose class styles every node repeats.
    let styles = vec!["stroke:red"; 5_000].join(",");
    let mut src = format!("treemap\nclassDef big {styles}\n");
    for i in 0..(TEXT_LIMIT / 50_000 + 1) {
        let _ = writeln!(src, "\"n{i}\": 1:::big");
    }
    assert_eq!(
        error_codes(render(&src, &TreemapConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn long_labels_fit_quickly() {
    let long = "w".repeat(200_000);
    let src = format!("treemap\n\"{long}\"\n  \"{long}\": 1\n  \"x\": 1");
    assert!(render(&src, &TreemapConfig::default()).is_ok());
}

#[test]
fn huge_font_sizes_fit_quickly() {
    let digits = "9".repeat(400);
    for size in ["99999999", digits.as_str()] {
        let src = format!(
            "treemap\nclassDef big font-size:{size}px\n\"s\":::big\n  \"a\": 1:::big\n  \"\": 2:::big"
        );
        let start = Instant::now();
        let svg = render(&src, &TreemapConfig::default()).expect("renders");
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(!svg.contains("Infinity") && !svg.contains("NaN"), "{svg}");
    }
}

#[test]
fn huge_values() {
    let digits = "9".repeat(400);
    assert_eq!(
        error_codes(render(
            &format!("treemap\n\"a\": {digits}"),
            &TreemapConfig::default()
        )),
        ["TREEMAP_VALUE"]
    );
    let big = format!("1{}", "0".repeat(308));
    let src = format!("treemap\n\"a\": {big}\n\"b\": {big}");
    assert_eq!(
        error_codes(render(&src, &TreemapConfig::default())),
        ["TREEMAP_VALUE"]
    );
    assert!(render(&format!("treemap\n\"a\": {big}"), &TreemapConfig::default()).is_ok());
}

#[test]
fn extreme_config() {
    let config: TreemapConfig = serde_json::from_value(serde_json::json!({
        "padding": 10_000,
        "nodeWidth": 1_000,
        "nodeHeight": 1e-300,
        "diagramPadding": 10_000,
        "valueFormat": "*^99,.20f",
    }))
    .unwrap();
    let src = "treemap\n\"s\"\n  \"a\": 1\n  \"b\": 2\n\"c\": 3";
    assert!(render(src, &config).is_ok());
    for spec in ["$101", "101", "$~~"] {
        let config = TreemapConfig {
            value_format: spec.into(),
            ..TreemapConfig::default()
        };
        let r = render(src, &config);
        if spec.starts_with('$') {
            assert_eq!(error_codes(r), ["TREEMAP_VALUE_FORMAT"], "{spec}");
        } else {
            assert!(r.is_ok(), "{spec}");
        }
    }
}
