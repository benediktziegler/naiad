//! naiad's own limits, which Mermaid 12 does not have: every input renders or fails quickly.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::text::TableMeasurer;
use naiad_core::{Error, Severity};
use naiad_mindmap::{DEPTH_LIMIT, MindmapConfig, NODE_LIMIT, render_svg};

const QUICK: Duration = Duration::from_secs(20);

fn render(src: &str) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_svg(src, &MindmapConfig::default(), &TableMeasurer, "naiad");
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
    let mut src = String::from("mindmap\nroot\n");
    for i in 0..NODE_LIMIT {
        let _ = writeln!(src, "  n{i}");
    }
    assert_eq!(error_codes(render(&src)), ["NODE_LIMIT"]);
}

#[test]
fn too_deep() {
    let mut src = String::from("mindmap\n");
    for i in 0..=DEPTH_LIMIT + 1 {
        let _ = writeln!(src, "{}n{i}", " ".repeat(i));
    }
    assert_eq!(error_codes(render(&src)), ["DEPTH_LIMIT"]);
}

#[test]
fn a_full_fan_renders() {
    // Every node a child of the root: they all repel each other.
    let mut src = String::from("mindmap\nroot\n");
    for i in 0..NODE_LIMIT - 1 {
        let _ = writeln!(src, "  n{i}");
    }
    let r = render(&src);
    assert!(r.is_ok(), "{:?}", error_codes(r));
}

#[test]
fn the_most_nodes_render() {
    // A fan under the root and a tree three levels deep, at the limit.
    let mut src = String::from("mindmap\nroot\n");
    for i in 0..NODE_LIMIT / 2 - 1 {
        let _ = writeln!(src, "  n{i}");
    }
    for i in 0..NODE_LIMIT / 2 {
        let _ = writeln!(src, "{}m{i}", " ".repeat(2 + 2 * (i % 3)));
    }
    let r = render(&src);
    assert!(r.is_ok(), "{:?}", error_codes(r));
}

#[test]
fn long_words_wrap_quickly() {
    // A word far wider than any row is cut into rows in one pass.
    let word = "a".repeat(200_000);
    let r = render(&format!("mindmap\n  root(({word}))\n"));
    assert!(r.is_ok(), "{:?}", error_codes(r));
    let config = MindmapConfig {
        max_node_width: 0.5,
        ..MindmapConfig::default()
    };
    let src = format!("mindmap\n  root(({}))\n", "b".repeat(30_000));
    let start = Instant::now();
    let r = render_svg(&src, &config, &TableMeasurer, "naiad");
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    assert!(r.is_ok());
    // Many short words on wide rows.
    let config = MindmapConfig {
        max_node_width: 10_000.0,
        ..MindmapConfig::default()
    };
    let words = "ab ".repeat(30_000);
    let start = Instant::now();
    let r = render_svg(
        &format!("mindmap\n  root(({words}))\n"),
        &config,
        &TableMeasurer,
        "naiad",
    );
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    assert!(r.is_ok());
}
