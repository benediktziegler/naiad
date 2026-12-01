//! Limits: more blocks or edges than upstream's limits, or nesting deeper than its
//! `maxDepth`, fail with `NODE_LIMIT`, `EDGE_LIMIT` or `DEPTH_LIMIT`; the largest inputs
//! within them render quickly, as SVG and as text, or fail with naiad's own size limit.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_block::{BlockConfig, ParseOptions, render_ascii_preprocessed, render_svg};
use naiad_core::ascii::AsciiOptions;
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_core::{Error, Severity};

const QUICK: Duration = Duration::from_secs(10);

fn svg(src: &str) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_svg(src, &BlockConfig::default(), &TableMeasurer, "naiad");
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    r
}

fn text(src: &str) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_ascii_preprocessed(
        src,
        &preprocess(src),
        &BlockConfig::default(),
        &ThemeConfig::default(),
        &AsciiOptions::default(),
        "naiad",
    );
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    r.map(|r| r.text)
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
fn too_many_blocks() {
    let max = ParseOptions::default().max_nodes as usize;
    let mut src = String::from("block-beta\ncolumns 50\n");
    for i in 0..=max {
        let _ = writeln!(src, "n{i}");
    }
    assert_eq!(error_codes(svg(&src)), ["NODE_LIMIT"]);
}

#[test]
fn too_many_edges() {
    let max = ParseOptions::default().max_edges as usize;
    let mut src = String::from("block-beta\na b\n");
    for _ in 0..=max {
        src.push_str("a --> b\n");
    }
    assert_eq!(error_codes(svg(&src)), ["EDGE_LIMIT"]);
}

#[test]
fn deep_nesting_fails() {
    let nest = |depth: usize| {
        let mut src = String::from("block-beta\n");
        src.push_str(&"block\n".repeat(depth));
        src.push_str("a\n");
        src.push_str(&"end\n".repeat(depth));
        src
    };
    let max = ParseOptions::default().max_depth as usize;
    assert_eq!(error_codes(svg(&nest(max + 1))), ["DEPTH_LIMIT"]);
    // Past the block limit too, and nested far deeper than the stack would allow.
    assert_eq!(
        error_codes(svg(&nest(100_000))),
        ["DEPTH_LIMIT", "NODE_LIMIT"]
    );
    assert!(svg(&nest(max)).is_ok());
    assert!(text(&nest(max)).is_ok());
}

#[test]
fn the_largest_diagrams_are_quick() {
    // Many blocks and edges.
    let mut src = String::from("block-beta\ncolumns 40\n");
    for i in 0..1000 {
        let _ = writeln!(src, "n{i}[\"Block {i}\"]");
    }
    for i in 0..300 {
        let _ = writeln!(src, "n{i} -- \"edge\" --> n{}", (i * 7 + 3) % 1000);
    }
    assert!(svg(&src).is_ok());
    assert!(text(&src).is_ok());
}

#[test]
fn huge_grids_fail_cleanly() {
    // Spaces repeat a cell up to 100,000 times: past a million cells the layout gives up.
    let mut src = String::from("block-beta\n");
    for _ in 0..20 {
        src.push_str("space:100000\n");
    }
    src.push_str("a\n");
    let too_large = |r: Result<String, Error>| matches!(r, Err(Error::Internal { .. }));
    assert!(too_large(svg(&src)));
    assert!(too_large(text(&src)));
    // A grid within the cell limit but too large to draw as text.
    let src = "block-beta\ncolumns 1\nspace:100000\na:1000\nb:1000\nc:1000\n";
    let r = text(src);
    assert!(r.is_ok() || too_large(r));
}
