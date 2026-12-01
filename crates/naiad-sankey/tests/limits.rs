//! Behaviour upstream's fixtures do not cover: the integrator's node and link limits, large
//! inputs that must stay fast, and configs that must not panic.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::Error;
use naiad_core::text::TableMeasurer;
use naiad_sankey::{SankeyConfig, render_svg};

fn config(v: serde_json::Value) -> SankeyConfig {
    serde_json::from_value(v).expect("config")
}

fn render(src: &str, c: &SankeyConfig) -> Result<String, Error> {
    render_svg(src, c, &TableMeasurer, "t")
}

fn codes(e: &Error) -> Vec<String> {
    match e {
        Error::Parse { diagnostics } => diagnostics.iter().map(|d| d.code.clone()).collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn link_and_node_limits() {
    let mut src = String::from("sankey\n");
    for i in 0..5_001 {
        let _ = writeln!(src, "A,B{i},1");
    }
    let e = render(&src, &SankeyConfig::default()).unwrap_err();
    assert_eq!(codes(&e), ["EDGE_LIMIT"]);
    let mut src = String::from("sankey\n");
    for i in 0..5_001 {
        let _ = writeln!(src, "S{i},T{i},1");
    }
    let c = codes(&render(&src, &SankeyConfig::default()).unwrap_err());
    // 10,002 nodes and 5,001 links: one error for each limit, at the first over it.
    assert_eq!(c, ["NODE_LIMIT", "EDGE_LIMIT"]);
}

#[test]
fn a_wide_hub_is_fast() {
    let mut src = String::from("sankey\n");
    for i in 0..5_000 {
        let _ = writeln!(src, "Hub,T{i},{}", i % 7 + 1);
    }
    let start = Instant::now();
    let svg = render(&src, &SankeyConfig::default()).expect("renders");
    assert!(svg.contains("T4999"));
    assert!(
        start.elapsed() < Duration::from_secs(20),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn a_long_chain_is_fast() {
    let mut src = String::from("sankey\n");
    for i in 0..5_000 {
        let _ = writeln!(src, "N{i},N{},1", i + 1);
    }
    let start = Instant::now();
    render(&src, &SankeyConfig::default()).expect("renders");
    assert!(
        start.elapsed() < Duration::from_secs(20),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn extreme_config() {
    let src = "sankey\nA,B,10\nB,C,4\nA,C,1e300\nC,D,5e-324\nD,E,0\n";
    for c in [
        serde_json::json!({"width": 0, "height": 0, "nodeWidth": 0, "nodePadding": 0}),
        serde_json::json!({"width": 1e308, "height": 1e308}),
        serde_json::json!({"nodePadding": 1e308, "showValues": false}),
        serde_json::json!({"nodeWidth": 1e308, "labelStyle": "outlined"}),
        serde_json::json!({"width": "1e999", "height": "-0", "nodeAlignment": "center"}),
        serde_json::json!({"nodeColors": {"A": "red", "B": "x".repeat(300)}}),
    ] {
        // A size that overflows to infinity fails as upstream does (INTERNAL); the rest draw.
        match render(src, &config(c)) {
            Ok(svg) => assert!(svg.starts_with("<svg")),
            Err(Error::Internal { message }) => {
                assert!(message.starts_with("Cannot write the number"), "{message}");
            }
            Err(e) => panic!("{e:?}"),
        }
    }
}

#[test]
fn crowded_zero_values_do_not_panic() {
    // Every value 0 in a column too tall for the padding: d3 scales by -Infinity and the
    // positions are NaN, which upstream refuses to write.
    let mut src = String::from("sankey\n");
    for i in 0..40 {
        let _ = writeln!(src, "S,T{i},0");
    }
    match render(&src, &SankeyConfig::default()) {
        Ok(_) | Err(Error::Internal { .. }) => {}
        Err(e) => panic!("{e:?}"),
    }
}

#[test]
fn the_parse_reads_on_past_a_limit() {
    // As upstream: each cap is reported once and the rest of the text is still read (a later
    // syntax error too), quickly.
    let mut src = String::from("sankey\n");
    for i in 0..200_000 {
        let _ = writeln!(src, "A,B{i},1");
    }
    src.push_str("not a row\n");
    let start = Instant::now();
    let e = render(&src, &SankeyConfig::default()).unwrap_err();
    assert_eq!(codes(&e), ["EDGE_LIMIT", "NODE_LIMIT", "UNEXPECTED"]);
    assert!(
        start.elapsed() < Duration::from_secs(10),
        "{:?}",
        start.elapsed()
    );
}
