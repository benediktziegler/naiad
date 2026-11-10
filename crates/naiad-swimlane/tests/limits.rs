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
