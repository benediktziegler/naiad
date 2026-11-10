//! Checks `naiad_core::v12::dagre` against dagre-d3-es (as Mermaid 12.3.0 bundles it) on the
//! generated graphs, with and without clusters, in `conformance/experimental/dagre.json` (regenerate with
//! `node conformance/experimental/tools/dagre.mjs`).

use naiad_core::v12::dagre::{Config, EdgeInput, LabelPos, NodeInput, Point, RankDir, layout};
use serde_json::Value;

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn close(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || (a - b).abs() <= 1e-6 * (1.0 + b.abs())
}

fn point(v: &Value) -> Point {
    Point {
        x: num(&v["x"]),
        y: num(&v["y"]),
    }
}

fn run(case: &Value) -> Vec<String> {
    let c = &case["config"];
    let config = Config {
        rankdir: match c["rankdir"].as_str() {
            Some("BT") => RankDir::BT,
            Some("LR") => RankDir::LR,
            Some("RL") => RankDir::RL,
            _ => RankDir::TB,
        },
        nodesep: num(&c["nodesep"]),
        ranksep: num(&c["ranksep"]),
        marginx: num(&c["marginx"]),
        marginy: num(&c["marginy"]),
        ..Config::default()
    };
    let nodes: Vec<NodeInput> = case["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .map(|n| NodeInput {
            id: n["id"].as_str().expect("id").to_owned(),
            width: num(&n["width"]),
            height: num(&n["height"]),
            parent: n["parent"].as_str().map(str::to_owned),
        })
        .collect();
    let edges: Vec<EdgeInput> = case["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .map(|e| EdgeInput {
            v: e["v"].as_str().expect("v").to_owned(),
            w: e["w"].as_str().expect("w").to_owned(),
            name: e["name"].as_str().map(str::to_owned),
            width: num(&e["width"]),
            height: num(&e["height"]),
            minlen: u32::try_from(e["minlen"].as_u64().expect("minlen")).expect("small"),
            weight: num(&e["weight"]),
            labelpos: match e["labelpos"].as_str() {
                Some("l") => LabelPos::L,
                Some("c") => LabelPos::C,
                _ => LabelPos::R,
            },
            labeloffset: num(&e["labeloffset"]),
        })
        .collect();
    let want = &case["output"];
    let mut why = Vec::new();
    let got = match layout(&config, &nodes, &edges) {
        Ok(got) => got,
        Err(e) => {
            if want.get("error").is_none() {
                why.push(format!("naiad failed: {e}"));
            }
            return why;
        }
    };
    if let Some(e) = want.get("error") {
        why.push(format!("dagre failed ({e}), naiad did not"));
        return why;
    }
    for (k, key) in ["width", "height"].iter().enumerate() {
        let g = if k == 0 { got.width } else { got.height };
        if !close(g, num(&want[key])) {
            why.push(format!("{key}: {g} vs {}", want[key]));
        }
    }
    if got.nodes.len() != nodes.len() || got.edges.len() != edges.len() {
        why.push("counts differ".to_owned());
    }
    for (i, (n, w)) in got
        .nodes
        .iter()
        .zip(want["nodes"].as_array().expect("nodes"))
        .enumerate()
    {
        if let Some(width) = w.get("width") {
            let (gw, gh) = got.sizes[i];
            if !close(gw, num(width)) || !close(gh, num(&w["height"])) {
                why.push(format!(
                    "node {} size {gw}x{gh}, dagre {}x{}",
                    nodes[i].id, w["width"], w["height"]
                ));
            }
        }
        let w = point(w);
        if !close(n.x, w.x) || !close(n.y, w.y) {
            why.push(format!("node {} at {n:?}, dagre {w:?}", nodes[i].id));
        }
    }
    for (i, (e, w)) in got
        .edges
        .iter()
        .zip(want["edges"].as_array().expect("edges"))
        .enumerate()
    {
        let points: Vec<Point> = w["points"]
            .as_array()
            .map(|p| p.iter().map(point).collect())
            .unwrap_or_default();
        let same = e.points.len() == points.len()
            && e.points
                .iter()
                .zip(&points)
                .all(|(a, b)| close(a.x, b.x) && close(a.y, b.y));
        if !same {
            why.push(format!("edge {i} points {:?}, dagre {points:?}", e.points));
        }
        let label = (!w["label"].is_null()).then(|| point(&w["label"]));
        let same = match (e.label, label) {
            (None, None) => true,
            (Some(a), Some(b)) => close(a.x, b.x) && close(a.y, b.y),
            _ => false,
        };
        if !same {
            why.push(format!("edge {i} label {:?}, dagre {label:?}", e.label));
        }
    }
    why
}

#[test]
fn matches_dagre() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../conformance/experimental/dagre.json"
    );
    let cases: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("json");
    let only: Option<usize> = std::env::var("NAIAD_CASE")
        .ok()
        .and_then(|s| s.parse().ok());
    let mut failures = Vec::new();
    for (c, case) in cases.iter().enumerate() {
        if only.is_some_and(|o| o != c) {
            continue;
        }
        let why = run(case);
        if !why.is_empty() {
            failures.push(format!("case {c}: {}", why[..why.len().min(3)].join("; ")));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        cases.len(),
        failures[..failures.len().min(20)].join("\n")
    );
}

fn node(id: &str, parent: Option<&str>) -> NodeInput {
    NodeInput {
        id: id.to_owned(),
        width: 10.0,
        height: 10.0,
        parent: parent.map(str::to_owned),
    }
}

#[test]
fn refuses_what_dagre_cannot_lay_out() {
    use naiad_core::v12::dagre::Error;
    let config = Config::default();
    // A cluster inside itself (graphlib's setParent throws).
    let nodes = [node("a", Some("b")), node("b", Some("a"))];
    assert_eq!(layout(&config, &nodes, &[]), Err(Error::ParentCycle));
    // An edge to a cluster (dagre reads an undefined rank).
    let nodes = [node("a", Some("c")), node("b", None), node("c", None)];
    let edges = [EdgeInput::new("c", "b", None)];
    assert_eq!(layout(&config, &nodes, &edges), Err(Error::Disconnected));
    // Clusters nested deeper than naiad's limit.
    let deep: Vec<NodeInput> = (0..=naiad_core::v12::dagre::MAX_DEPTH + 1)
        .map(|i| node(&format!("n{i}"), Some(&format!("n{}", i + 1))))
        .collect();
    assert_eq!(layout(&config, &deep, &[]), Err(Error::TooLarge));
}

#[test]
fn sizes_clusters_to_their_contents() {
    let nodes = [node("a", Some("c")), node("b", Some("c")), node("c", None)];
    let edges = [EdgeInput::new("a", "b", None)];
    let out = layout(&Config::default(), &nodes, &edges).expect("laid out");
    assert_eq!(out.sizes[0], (10.0, 10.0));
    let (w, h) = out.sizes[2];
    assert!(w > 10.0 && h > 70.0, "{w}x{h}");
}
