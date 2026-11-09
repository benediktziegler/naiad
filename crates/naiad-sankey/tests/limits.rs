//! naiad's own limits, which Mermaid 12 does not have: every input renders or fails quickly.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::text::TableMeasurer;
use naiad_core::{Error, Severity};
use naiad_sankey::{EDGE_LIMIT, SankeyConfig, render_svg};

const QUICK: Duration = Duration::from_secs(5);

fn render(src: &str, config: &SankeyConfig) -> Result<String, Error> {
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
fn too_many_links() {
    let mut src = String::from("sankey-beta\n");
    for i in 0..=EDGE_LIMIT {
        let _ = writeln!(src, "a{},b{},1", i % 100, i % 77);
    }
    assert_eq!(
        error_codes(render(&src, &SankeyConfig::default())),
        ["EDGE_LIMIT"]
    );
    // The error points at the record past the limit.
    let Err(Error::Parse { diagnostics: d }) = render(&src, &SankeyConfig::default()) else {
        panic!("not a parse error");
    };
    let at = d.last().unwrap().range.start;
    assert!(src[..at].lines().count() > EDGE_LIMIT, "{at}");
}

#[test]
fn many_links_render() {
    // A long chain (d3's depth search revisits it quadratically) and a fan.
    let mut src = String::from("sankey-beta\n");
    for i in 0..1_000 {
        let _ = writeln!(src, "n{i},n{},1", i + 1);
    }
    for i in 0..200 {
        let _ = writeln!(src, "hub,m{i},1");
    }
    let r = render(&src, &SankeyConfig::default());
    assert!(r.is_ok(), "{:?}", error_codes(r));
}

#[test]
fn fans_without_flow_stop() {
    // No sorts run when no link carries flow, but finding each link's place in the hub's
    // links still is quadratic.
    for value in ["-1", "0"] {
        let mut src = String::from("sankey-beta\n");
        for i in 0..EDGE_LIMIT {
            let _ = writeln!(src, "hub,m{i},{value}");
        }
        let codes = error_codes(render(&src, &SankeyConfig::default()));
        assert!(codes.len() <= 1, "{codes:?}");
    }
}

#[test]
fn wide_fans_stop() {
    // Moving each target re-sorts the hub's links: quadratic, so naiad stops.
    let mut src = String::from("sankey-beta\n");
    for i in 0..5_000 {
        let _ = writeln!(src, "hub,m{i},1");
    }
    assert_eq!(
        error_codes(render(&src, &SankeyConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn deep_graphs_stop() {
    // Every node links to every later one: the levels revisit nodes quadratically.
    let mut src = String::from("sankey-beta\n");
    let n = 140;
    for i in 0..n {
        for k in i + 1..n {
            let _ = writeln!(src, "n{i},n{k},1");
        }
    }
    let codes = error_codes(render(&src, &SankeyConfig::default()));
    assert!(codes.is_empty() || codes == ["NODE_LIMIT"], "{codes:?}");
}

#[test]
fn odd_values() {
    for (src, want) in [
        ("sankey-beta\nA,B,abc\n", "SANKEY_VALUE"),
        ("sankey-beta\nA,B,0\n", "SANKEY_VALUE"),
        ("sankey-beta\nA,B,1e308\nA,C,1e308\n", ""),
        ("sankey-beta\nA,B,-5\nA,C,1\n", ""),
        ("sankey-beta\nA,B,1\nB,A,1\n", "SANKEY_CYCLE"),
    ] {
        let codes = error_codes(render(src, &SankeyConfig::default()));
        if want.is_empty() {
            assert!(
                codes.is_empty() || codes == ["SANKEY_VALUE"],
                "{src}: {codes:?}"
            );
        } else {
            assert_eq!(codes, [want], "{src}");
        }
    }
}

#[test]
fn extreme_config() {
    let src = "sankey-beta\nA,B,1\nB,C,2\n";
    for json in [
        r#"{"width": 0, "height": 0, "nodeWidth": 0, "nodePadding": 0}"#,
        r#"{"width": 100000, "height": 100000, "nodeWidth": 100000}"#,
        r#"{"width": 1e300, "nodePadding": -5, "nodeAlignment": 3}"#,
        r#"{"linkColor": "<script>", "prefix": "<&>", "nodeColors": {"A": "\"x"}}"#,
    ] {
        let config: SankeyConfig = serde_json::from_str(json).unwrap();
        let r = render(src, &config);
        if let Ok(svg) = r {
            assert!(!svg.contains("<script>"), "{svg}");
        }
    }
}
