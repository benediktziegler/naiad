//! naiad's own limits, which Mermaid 12 does not have: every input renders or fails quickly.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_block::{BlockConfig, DEPTH_LIMIT, EDGE_LIMIT, NODE_LIMIT, render_svg};
use naiad_core::text::TableMeasurer;
use naiad_core::{Error, Severity};

const QUICK: Duration = Duration::from_secs(5);

fn render(src: &str, config: &BlockConfig) -> Result<String, Error> {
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
fn too_many_blocks() {
    let mut src = String::from("block-beta\ncolumns 50\n");
    for i in 0..=NODE_LIMIT {
        let _ = writeln!(src, "n{i}");
    }
    assert_eq!(
        error_codes(render(&src, &BlockConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn too_many_spaces() {
    let src = "block-beta\nspace:4000\nspace:4000\n";
    assert_eq!(
        error_codes(render(src, &BlockConfig::default())),
        ["NODE_LIMIT"]
    );
    let src = "block-beta\nspace:99999999999999999999\n";
    assert_eq!(
        error_codes(render(src, &BlockConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn too_many_edges() {
    let mut src = String::from("block-beta\na b\n");
    for _ in 0..=EDGE_LIMIT {
        src.push_str("a --> b\n");
    }
    // Each edge statement also restates its two blocks, which count as blocks.
    let codes = error_codes(render(&src, &BlockConfig::default()));
    assert!(
        codes == ["EDGE_LIMIT"] || codes == ["NODE_LIMIT"],
        "{codes:?}"
    );
}

#[test]
fn deep_nesting_stops() {
    let nest = |depth: usize| {
        let mut src = String::from("block-beta\n");
        for _ in 0..depth {
            src.push_str("block\n");
        }
        src.push_str("a\n");
        for _ in 0..depth {
            src.push_str("end\n");
        }
        src
    };
    assert!(render(&nest(DEPTH_LIMIT), &BlockConfig::default()).is_ok());
    assert_eq!(
        error_codes(render(&nest(DEPTH_LIMIT + 1), &BlockConfig::default())),
        ["DEPTH_LIMIT"]
    );
    // Far deeper than the limit: no deep recursion anywhere.
    assert_eq!(
        error_codes(render(&nest(100_000), &BlockConfig::default())),
        ["DEPTH_LIMIT"]
    );
}

#[test]
fn wide_deep_trees_stop_or_render() {
    // v12 sizes a block twice per level above it: many blocks at the deepest level.
    let mut src = String::from("block-beta\n");
    for _ in 0..DEPTH_LIMIT {
        src.push_str("block\n");
    }
    for i in 0..4_000 {
        let _ = writeln!(src, "n{i}");
    }
    for _ in 0..DEPTH_LIMIT {
        src.push_str("end\n");
    }
    let codes = error_codes(render(&src, &BlockConfig::default()));
    assert_eq!(codes, ["BLOCK_LIMIT"]);
}

#[test]
fn huge_numbers_render_or_fail() {
    for src in [
        "block-beta\ncolumns 99999999999999999999\na b c\n",
        "block-beta\na:99999999999999999999 b\n",
        "block-beta\ncolumns 3\na:99999999999999999999 b\na --> b\n",
        "block-beta\ncolumns 1\na:3\nb\n",
        "block-beta\na:0 b\n",
    ] {
        let r = render(src, &BlockConfig::default());
        if let Ok(svg) = &r {
            assert!(!svg.contains("NaN") && !svg.contains("inf"), "{src}");
        }
    }
    let config = BlockConfig {
        padding: naiad_block::MAX_PADDING,
        ..BlockConfig::default()
    };
    assert!(render("block-beta\na b\nc\na --> c\n", &config).is_ok());
}

#[test]
fn hostile_labels_render_quickly() {
    let deep = format!("block-beta\na[\"{}x\"]\n", "<b>".repeat(200_000));
    let styles = format!("block-beta\na[\"{}\"]\n", "<style></style>".repeat(40_000));
    let quotes = format!("block-beta\na[\"{}\"]\n", "<a x='".repeat(100_000));
    let tags = format!("block-beta\na[\"{}\"]\n", "<a <a ".repeat(100_000));
    for src in [deep, styles, quotes, tags] {
        // Rendering or failing is fine; a stack overflow or a slow render is not.
        let _ = render(&src, &BlockConfig::default());
    }
}
