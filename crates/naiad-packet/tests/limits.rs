//! naiad's own limits: Mermaid 12 has none, so these inputs have no upstream output. Each
//! must fail with a diagnostic or render, quickly.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::text::TableMeasurer;
use naiad_core::{Error, Severity};
use naiad_packet::{MAX_ROWS, NODE_LIMIT, PacketConfig, TEXT_LIMIT, render_svg};

const QUICK: Duration = Duration::from_secs(5);

fn render(src: &str, config: &PacketConfig) -> Result<String, Error> {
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

fn config(json: serde_json::Value) -> PacketConfig {
    serde_json::from_value(json).unwrap()
}

#[test]
fn too_many_blocks() {
    let mut src = String::from("packet\n");
    for _ in 0..=NODE_LIMIT {
        src.push_str("+1: \"b\"\n");
    }
    assert_eq!(
        error_codes(render(&src, &PacketConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn split_blocks_count_toward_the_limit() {
    // 3-bit blocks in 14-bit rows: fewer blocks written than the limit, but two rows in three
    // split one, which takes the pieces over it.
    let written = NODE_LIMIT * 14 / 15;
    let mut src = String::from("packet\n");
    for _ in 0..written {
        src.push_str("+3: \"b\"\n");
    }
    let c = config(serde_json::json!({"bitsPerRow": 14}));
    assert_eq!(error_codes(render(&src, &c)), ["NODE_LIMIT"]);
    // Without the splits it fits.
    let c = config(serde_json::json!({"bitsPerRow": 15}));
    render(&src, &c).expect("renders");
}

#[test]
fn split_labels_count_toward_the_text_limit() {
    let label = "x".repeat(TEXT_LIMIT / MAX_ROWS * 2);
    let src = format!("packet\n0-{}: \"{label}\"\n", MAX_ROWS * 32);
    assert_eq!(
        error_codes(render(&src, &PacketConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn rows_are_capped() {
    let src = format!("packet\n0-{}: \"long\"\n+5: \"after\"\n", MAX_ROWS * 40);
    let svg = render(&src, &PacketConfig::default()).expect("renders");
    assert_eq!(svg.matches("class=\"packetBlock\"").count(), MAX_ROWS);
    assert!(!svg.contains("after"));
}

#[test]
fn huge_numbers() {
    for src in [
        "packet\n0-99999999999999999999999999: \"x\"\n",
        "packet\n+99999999999999999999999999999999999999: \"x\"\n",
        &format!("packet\n0-{}: \"x\"\n", "9".repeat(400)),
        &format!("packet\n+{}: \"x\"\n", "9".repeat(400)),
    ] {
        let _ = render(src, &PacketConfig::default());
    }
}

#[test]
fn extreme_config() {
    let mut src = String::from("packet\n");
    let mut at = 0;
    for i in 0..200 {
        let _ = writeln!(src, "{at}-{}: \"f{i}\"", at + 40);
        at += 41;
    }
    for c in [
        serde_json::json!({"bitsPerRow": 1e300, "bitWidth": 1e300, "rowHeight": -1}),
        serde_json::json!({"bitsPerRow": 0.5, "paddingX": "x", "paddingY": null}),
        serde_json::json!({"bitsPerRow": 4096, "bitWidth": 10000, "rowHeight": 10000}),
        serde_json::json!({"bitsPerRow": 1, "showBits": false}),
    ] {
        render(&src, &config(c)).expect("renders");
    }
}

#[test]
fn long_label() {
    let src = format!("packet\n0-31: \"{}\"\n", "x".repeat(100_000));
    render(&src, &PacketConfig::default()).expect("renders");
}
