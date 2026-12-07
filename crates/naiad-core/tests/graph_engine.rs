//! Checks the graph-level layout engines against upstream bit for bit, on the random graphs in
//! `conformance/engine/graph.json` (`layered`), `conformance/engine/sides.json` (`layered` with
//! named sides drawn by `honour_sides`), `conformance/engine/ports.json` (`layered` with edge
//! ports, then `honour_sides`), `conformance/engine/compass.json` (`compass`) and
//! `conformance/engine/tree.json` (`tree`); regenerate them with
//! `node conformance/tools/engine-graph.mjs`.

use naiad_core::layout::compass::layout_compass;
use naiad_core::layout::sides::honour_sides;
use naiad_core::layout::units::CELL_ENGINE;
use naiad_core::layout::{
    AlignAxis, AlignHint, Axis, Dir, EdgeBorder, EdgeHeads, EdgePort, EdgePorts, EdgeRouting,
    EdgeSides, EndMarker, LayoutEdge, LayoutError, LayoutGraph, LayoutGroup, LayoutModel,
    LayoutNode, LayoutSpacing, Padding, Side, Size, TitlePosition, layout, layout_tree,
};
use serde_json::Value;

/// A number; JSON writes an infinity as `null`.
fn f(v: &Value) -> f64 {
    if v.is_null() {
        return f64::INFINITY;
    }
    v.as_f64().expect("a number")
}

fn size(v: &Value) -> Option<Size> {
    v.as_object().map(|_| Size {
        width: f(&v["width"]),
        height: f(&v["height"]),
    })
}

fn string(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

fn spacing(v: &Value) -> LayoutSpacing {
    LayoutSpacing {
        node: f(&v["node"]),
        rank: f(&v["rank"]),
        edge: f(&v["edge"]),
    }
}

fn graph(g: &Value) -> LayoutGraph {
    LayoutGraph {
        align: g["align"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|h| AlignHint {
                        axis: if h["axis"] == "row" {
                            AlignAxis::Row
                        } else {
                            AlignAxis::Column
                        },
                        members: h["members"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|m| m.as_str().unwrap().to_owned())
                            .collect(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        direction: Dir::parse(g["direction"].as_str().unwrap()),
        nodes: g["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| LayoutNode {
                shape: None,
                anchor_y: n.get("anchorY").map(f),
                id: string(&n["id"]).unwrap(),
                width: f(&n["width"]),
                height: f(&n["height"]),
                parent: string(&n["parent"]),
                span: n.get("span").map(f),
            })
            .collect(),
        edges: g["edges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                let marker = |v: &Value| {
                    v.as_object().map(|_| EndMarker {
                        length: f(&v["length"]),
                        width: f(&v["width"]),
                    })
                };
                LayoutEdge {
                    sides: EdgeSides {
                        source: e["sides"]["source"].as_str().map(side),
                        target: e["sides"]["target"].as_str().map(side),
                    },
                    border: EdgeBorder {
                        source: e["border"]["source"] == true,
                        target: e["border"]["target"] == true,
                    },
                    ports: EdgePorts {
                        source: port(&e["ports"]["source"]),
                        target: port(&e["ports"]["target"]),
                    },
                    id: string(&e["id"]).unwrap(),
                    source: string(&e["source"]).unwrap(),
                    target: string(&e["target"]).unwrap(),
                    min_len: f(&e["minLen"]),
                    label: size(&e["label"]),
                    start_label: size(&e["startLabel"]),
                    end_label: size(&e["endLabel"]),
                    start_marker: marker(&e["startMarker"]),
                    end_marker: marker(&e["endMarker"]),
                    heads: e.get("heads").map(|h| EdgeHeads {
                        source: h["source"] == true,
                        target: h["target"] == true,
                    }),
                }
            })
            .collect(),
        groups: g["groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| LayoutGroup {
                id: string(&x["id"]).unwrap(),
                parent: string(&x["parent"]),
                direction: x["direction"].as_str().map(Dir::parse),
                padding: Padding {
                    top: f(&x["padding"]["top"]),
                    right: f(&x["padding"]["right"]),
                    bottom: f(&x["padding"]["bottom"]),
                    left: f(&x["padding"]["left"]),
                },
                title: size(&x["title"]),
                title_position: x["titlePosition"].as_str().and_then(TitlePosition::parse),
            })
            .collect(),
        spacing: spacing(&g["spacing"]),
        diagram_padding: g.get("diagramPadding").map(f),
        routing: g["routing"].as_str().map(|r| match r {
            "stepped" => EdgeRouting::Stepped,
            "straight" => EdgeRouting::Straight,
            _ => EdgeRouting::Curved,
        }),
        head_room: g.get("headRoom").map(f),
        available_width: g.get("availableWidth").map(f),
        turned_spacing: g.get("turnedSpacing").map(spacing),
        metrics: g.get("metrics").map(|_| CELL_ENGINE),
        grid: g.get("grid").map(f),
    }
}

fn side(s: &str) -> Side {
    match s {
        "top" => Side::Top,
        "right" => Side::Right,
        "bottom" => Side::Bottom,
        _ => Side::Left,
    }
}

fn port(v: &Value) -> Option<EdgePort> {
    v.as_object().map(|_| EdgePort {
        offset: f(&v["offset"]),
        side: v["side"].as_str().filter(|s| *s != "facing").map(side),
    })
}

fn point(v: &Value) -> Option<(f64, f64)> {
    v.as_array().map(|a| (f(&a[0]), f(&a[1])))
}

fn run(case: &Value, engine: fn(&LayoutGraph) -> Result<LayoutModel, LayoutError>) -> Vec<String> {
    let g = graph(&case["graph"]);
    let out = &case["out"];
    let model = match (engine(&g), out["error"].as_str()) {
        (Err(err), Some(theirs)) if err.to_string() == theirs => return Vec::new(),
        (Err(err), _) => return vec![format!("error {err} vs {out}")],
        (Ok(_), Some(theirs)) => return vec![format!("laid out, upstream threw {theirs}")],
        (Ok(model), None) => model,
    };
    let mut why = Vec::new();
    for (what, ours, theirs) in [
        ("nodes", model.nodes.len(), &out["nodes"]),
        ("groups", model.groups.len(), &out["groups"]),
        ("edges", model.edges.len(), &out["edges"]),
    ] {
        let theirs = theirs.as_array().unwrap().len();
        if ours != theirs {
            return vec![format!("{ours} {what} vs {theirs}")];
        }
    }
    if model.width != f(&out["width"]) || model.height != f(&out["height"]) {
        why.push(format!(
            "size {}x{} vs {}x{}",
            model.width, model.height, out["width"], out["height"]
        ));
    }
    if model.direction.as_str() != out["direction"].as_str().unwrap() {
        why.push(format!("direction {:?}", model.direction));
    }
    for (i, n) in out["nodes"].as_array().unwrap().iter().enumerate() {
        let b = &model.nodes[i];
        if [b.x, b.y, b.width, b.height] != [f(&n[0]), f(&n[1]), f(&n[2]), f(&n[3])] {
            why.push(format!(
                "node {}: {} {} {} {} vs {n}",
                b.id, b.x, b.y, b.width, b.height
            ));
        }
    }
    for (i, n) in out["groups"].as_array().unwrap().iter().enumerate() {
        let b = &model.groups[i];
        let ours = [b.x, b.y, b.width, b.height, b.title.x, b.title.y];
        let theirs: Vec<f64> = n.as_array().unwrap().iter().map(f).collect();
        if ours[..] != theirs[..] {
            why.push(format!("group {}: {ours:?} vs {n}", b.id));
        }
    }
    for (i, e) in out["edges"].as_array().unwrap().iter().enumerate() {
        let m = &model.edges[i];
        let theirs: Vec<(f64, f64, &str)> = e["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (f(&p[0]), f(&p[1]), p[2].as_str().unwrap()))
            .collect();
        let ours: Vec<(f64, f64, &str)> = m
            .points
            .iter()
            .map(|p| (p.x, p.y, if p.axis == Axis::H { "h" } else { "v" }))
            .collect();
        if ours != theirs {
            why.push(format!("edge {} points: {ours:?} vs {theirs:?}", m.id));
            continue;
        }
        let pts = |p: Option<naiad_core::layout::Point>| p.map(|p| (p.x, p.y));
        if pts(m.label) != point(&e["label"])
            || pts(m.start_label) != point(&e["startLabel"])
            || pts(m.end_label) != point(&e["endLabel"])
        {
            why.push(format!(
                "edge {} labels: {:?} {:?} {:?} vs {e}",
                m.id, m.label, m.start_label, m.end_label
            ));
        }
        let ports = (
            side(e["ports"][0].as_str().unwrap()),
            side(e["ports"][1].as_str().unwrap()),
        );
        if m.ports != ports {
            why.push(format!("edge {} ports: {:?} vs {ports:?}", m.id, m.ports));
        }
    }
    why
}

fn check(name: &str, engine: fn(&LayoutGraph) -> Result<LayoutModel, LayoutError>) {
    let path = format!(
        "{}/../../conformance/engine/{name}.json",
        env!("CARGO_MANIFEST_DIR")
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
        let why = run(case, engine);
        if !why.is_empty() {
            failures.push(format!(
                "case {c} (grid {}): {}",
                case["grid"],
                why[..why.len().min(if only.is_some() { 99 } else { 3 })].join("\n  ")
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        cases.len(),
        failures[..failures.len().min(12)].join("\n")
    );
}

#[test]
fn matches_upstream() {
    check("graph", layout);
}

#[test]
fn compass_matches_upstream() {
    check("compass", layout_compass);
}

fn layered_then_sides(graph: &LayoutGraph) -> Result<LayoutModel, LayoutError> {
    layout(graph).map(|model| honour_sides(graph, model))
}

#[test]
fn layered_honours_sides_as_upstream() {
    check("sides", layered_then_sides);
}

#[test]
fn layered_holds_ports_as_upstream() {
    check("ports", layered_then_sides);
}

#[test]
fn tree_matches_upstream() {
    check("tree", layout_tree);
}
