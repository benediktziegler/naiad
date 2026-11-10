//! naiad's limits, which Mermaid 12 does not have (except the edge limit, its `maxEdges`):
//! large inputs fail with a diagnostic, fast, instead of using unbounded time or memory.

use std::time::{Duration, Instant};

use naiad_swimlane::{EDGE_LIMIT, NODE_LIMIT, SUBGRAPH_LIMIT, SwimlaneConfig, parse};

fn codes(src: &str) -> (Vec<String>, Duration) {
    let start = Instant::now();
    let (_, d) = parse(src, None, &SwimlaneConfig::default());
    (
        d.into_iter().map(|d| d.code.to_string()).collect(),
        start.elapsed(),
    )
}

#[test]
fn too_many_edges() {
    let mut src = String::from("swimlane-beta LR\n");
    for i in 0..=EDGE_LIMIT {
        src.push_str(&format!("n{i} --> n{}\n", i + 1));
    }
    assert_eq!(codes(&src).0, ["EDGE_LIMIT"]);
    // A product of node groups stops at the limit too.
    let group = |p: &str| {
        (0..2000)
            .map(|i| format!("{p}{i}"))
            .collect::<Vec<_>>()
            .join(" & ")
    };
    let src = format!("swimlane-beta\n{} --> {}\n", group("a"), group("b"));
    let (c, t) = codes(&src);
    assert_eq!(c, ["EDGE_LIMIT"]);
    assert!(t < Duration::from_secs(5), "{t:?}");
}

#[test]
fn too_many_nodes() {
    let mut src = String::from("swimlane-beta LR\n");
    for i in 0..=NODE_LIMIT {
        src.push_str(&format!("n{i}\n"));
    }
    let (c, t) = codes(&src);
    assert_eq!(c, ["NODE_LIMIT"]);
    assert!(t < Duration::from_secs(5), "{t:?}");
}

#[test]
fn too_many_subgraphs() {
    let depth = SUBGRAPH_LIMIT + 1;
    let mut src = String::from("swimlane-beta LR\n");
    for i in 0..depth {
        src.push_str(&format!("subgraph s{i}\n"));
    }
    src.push_str("a\n");
    for _ in 0..depth {
        src.push_str("end\n");
    }
    let (c, t) = codes(&src);
    assert_eq!(c, ["NODE_LIMIT"]);
    assert!(t < Duration::from_secs(5), "{t:?}");
}

/// Lays a diagram out (nodes sized as v12 might) and returns how long the layout took, or the
/// size check's diagnostic code.
fn layout(src: &str) -> Result<Duration, String> {
    use naiad_swimlane::layout::{LayoutConfig, build, check_size, helpers, run_core};
    let (model, _) = parse(src, None, &SwimlaneConfig::default());
    let mut layout = build::from_model(&model.expect("parses"), LayoutConfig::default());
    helpers::prepare(&mut layout);
    check_size(&layout).map_err(|d| d.code.to_string())?;
    for n in layout.nodes.iter_mut().filter(|n| !n.is_group) {
        n.width = Some(100.0);
        n.height = Some(40.0);
    }
    let start = Instant::now();
    run_core(&mut layout);
    Ok(start.elapsed())
}

/// A diagram of `nodes` nodes in `lanes` lanes and `edges` pseudo-random edges.
fn diagram(nodes: usize, lanes: usize, edges: usize) -> String {
    let mut src = String::from("swimlane-beta LR\n");
    for l in 0..lanes {
        src.push_str(&format!("subgraph L{l}\n"));
        for i in (0..nodes).filter(|i| i % lanes == l) {
            src.push_str(&format!("n{i}[Node {i}]\n"));
        }
        src.push_str("end\n");
    }
    let mut x: u64 = 7;
    for i in 0..edges {
        x = x
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let (a, b) = ((x >> 33) as usize % nodes, (x >> 13) as usize % nodes);
        src.push_str(&format!(
            "n{a} -->{} n{b}\n",
            if i % 4 == 0 { "|yes|" } else { "" }
        ));
    }
    src
}

#[test]
fn too_large_to_lay_out() {
    use naiad_swimlane::layout::{LAYOUT_EDGE_LIMIT, LAYOUT_NODE_LIMIT};
    assert_eq!(
        layout(&diagram(LAYOUT_NODE_LIMIT + 1, 2, 0)),
        Err("LAYOUT_LIMIT".into())
    );
    assert_eq!(
        layout(&diagram(10, 2, LAYOUT_EDGE_LIMIT + 1)),
        Err("LAYOUT_LIMIT".into())
    );
    // Lanes do not count.
    let mut lanes = String::from("swimlane-beta\n");
    for i in 0..500 {
        lanes.push_str(&format!("subgraph L{i}\nn{i}\nend\n"));
    }
    assert_eq!(layout(&lanes), Err("LAYOUT_LIMIT".into()));
    lanes = String::from("swimlane-beta\n");
    for i in 0..500 {
        lanes.push_str(&format!("subgraph L{i}\nend\n"));
    }
    assert!(layout(&lanes).is_ok());
}

/// The largest diagrams naiad lays out, in one lane (the slowest) and in several. In release
/// builds each takes a few seconds; debug builds are slower, so this runs with `--release`
/// (`cargo test --release -p naiad-swimlane --test limits -- --ignored`).
#[test]
#[ignore = "slow in debug builds"]
fn largest_layouts_finish() {
    use naiad_swimlane::layout::{LAYOUT_EDGE_LIMIT, LAYOUT_NODE_LIMIT};
    for lanes in [1, 6] {
        let t = layout(&diagram(LAYOUT_NODE_LIMIT, lanes, LAYOUT_EDGE_LIMIT)).expect("fits");
        assert!(t < Duration::from_secs(8), "{lanes} lanes: {t:?}");
    }
}
