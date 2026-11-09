//! naiad's own limits, which Mermaid 12 does not have: every input renders or fails quickly.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_architecture::{ArchitectureConfig, EDGE_LIMIT, NODE_LIMIT, render_svg};
use naiad_core::text::TableMeasurer;
use naiad_core::{Error, Severity};

/// Generous: a debug build on a slow machine.
const QUICK: Duration = Duration::from_secs(20);

fn render(src: &str, config: &ArchitectureConfig) -> Result<String, Error> {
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
        Err(e) => vec![format!("{e:?}")],
        Ok(_) => Vec::new(),
    }
}

#[test]
fn too_many_nodes() {
    let mut src = String::from("architecture-beta\n");
    for i in 0..=NODE_LIMIT {
        let _ = writeln!(src, "junction j{i}");
    }
    assert_eq!(
        error_codes(render(&src, &ArchitectureConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn too_many_edges() {
    let mut src = String::from("architecture-beta\nservice a\nservice b\n");
    for _ in 0..=EDGE_LIMIT {
        src.push_str("a:R -- L:b\n");
    }
    assert_eq!(
        error_codes(render(&src, &ArchitectureConfig::default())),
        ["EDGE_LIMIT"]
    );
}

#[test]
fn big_layouts_stop() {
    // A tree of vertical edges: every node is constrained, and the layout's work grows with
    // the square of the nodes. It stops at the work budget.
    let mut src = String::from("architecture-beta\n");
    let n = 1500;
    for i in 0..n {
        let _ = writeln!(src, "service s{i}");
    }
    let mut x: u64 = 1;
    for i in 1..n {
        x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let _ = writeln!(src, "s{}:B -- T:s{i}", (x >> 33) as usize % i);
    }
    let codes = error_codes(render(&src, &ArchitectureConfig::default()));
    assert!(codes.is_empty() || codes == ["LAYOUT_LIMIT"], "{codes:?}");
}

#[test]
fn extreme_config() {
    let src = "architecture-beta\ngroup g(cloud)[G]\nservice a(server)[A] in g\n\
               service b(disk)[B]\na:R --> L:b\nb:B -[x]- T:b\n";
    for json in [
        r#"{"iconSize": 1, "padding": 0, "fontSize": 1}"#,
        r#"{"iconSize": 10000, "padding": 10000, "fontSize": 10000}"#,
        r#"{"numIter": 100000, "nodeSeparation": 10000, "idealEdgeLengthMultiplier": 100}"#,
        r#"{"numIter": 0, "edgeElasticity": 0, "seed": -4294967296}"#,
        r#"{"seed": 4294967296, "randomize": true, "edgeElasticity": 100}"#,
        r#"{"iconSize": 1e300, "padding": -5, "seed": "x", "numIter": 1e300}"#,
    ] {
        let config: ArchitectureConfig = serde_json::from_str(json).unwrap();
        let _ = render(src, &config);
    }
}
