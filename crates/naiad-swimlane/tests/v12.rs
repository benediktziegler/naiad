//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/swimlane/` is
//! parsed and compared with what v12 produced for it
//! (`conformance/experimental/v12/swimlane/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`): the data v12's flowchart DB hands its
//! renderer (`tools/models/swimlane.mjs`). Numbers compare with a tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_swimlane::layout::{LayoutConfig, build, helpers};
use naiad_swimlane::measure::measure;
use naiad_swimlane::paint::paint;
use naiad_swimlane::scene::{El, Kind};
use naiad_swimlane::{SwimlaneConfig, parse};
use serde_json::Value;

fn root() -> PathBuf {
    std::env::var_os("NAIAD_EXPERIMENTAL_ROOT").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/experimental"),
        PathBuf::from,
    )
}

const TOLERANCE: f64 = 1e-6;

/// The font family the generator measures with.
const FAMILY: &str = "\"Recursive Variable\", arial, sans-serif";

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOLERANCE * a.abs().max(b.abs()).max(1.0)
}

fn diff(path: &str, want: &Value, got: &Value, out: &mut String) {
    match (want, got) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (
                a.as_f64().unwrap_or(f64::NAN),
                b.as_f64().unwrap_or(f64::NAN),
            );
            if !close(a, b) {
                let _ = writeln!(out, "{path}: want {a}, got {b}");
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                let _ = writeln!(out, "{path}: want {} items, got {}", a.len(), b.len());
            }
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                diff(&format!("{path}[{i}]"), x, y, out);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            for (k, x) in a {
                match b.get(k) {
                    Some(y) => diff(&format!("{path}.{k}"), x, y, out),
                    None => {
                        let _ = writeln!(out, "{path}.{k}: missing");
                    }
                }
            }
            for k in b.keys().filter(|k| !a.contains_key(*k)) {
                let _ = writeln!(out, "{path}.{k}: not in v12");
            }
        }
        _ => {
            if want != got {
                let _ = writeln!(out, "{path}: want {want}, got {got}");
            }
        }
    }
}

/// The case's `flowchart` config section.
fn config(case: &Path) -> SwimlaneConfig {
    let mut c = SwimlaneConfig::default();
    let Ok(text) = std::fs::read_to_string(case.with_extension("json")) else {
        return c;
    };
    let v: Value = serde_json::from_str(&text).expect("config");
    let f = &v["flowchart"];
    if let Some(n) = f["padding"].as_f64() {
        c.padding = n;
    }
    if let Some(n) = f["minNodeWidth"].as_f64() {
        c.min_node_width = n;
    }
    if let Some(s) = f["curve"].as_str() {
        c.curve = s.to_owned();
    }
    if let Some(b) = f["inheritDir"].as_bool() {
        c.inherit_dir = b;
    }
    if let Some(n) = f["stepDuration"].as_f64() {
        c.step_duration = n;
    }
    if let Some(b) = f["stepNumbers"].as_bool() {
        c.step_numbers = b;
    }
    match &v["swimlane"]["lineHops"] {
        Value::Bool(false) => c.line_hops = naiad_swimlane::LineHops::Off,
        Value::String(s) if s == "gap" => c.line_hops = naiad_swimlane::LineHops::Gap,
        _ => {}
    }
    c
}

fn cases() -> Vec<PathBuf> {
    let dir = root().join("cases/swimlane");
    let mut v: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("cases")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "mmd"))
        .collect();
    v.sort();
    v
}

/// Draws the nodes to size them, lays the diagram out and compares each node's size, each
/// node's box and each edge's points with what v12 measured and its layout computed.
///
/// v12's render fails (`want` is `None`) when its router leaves an edge without points,
/// which v12 then cannot draw: naiad's layout must leave one too (the nodes keep naiad's
/// sizes, which do not decide whether an edge is routed).
fn check_layout(
    model: &naiad_swimlane::SwimlaneModel,
    config: &SwimlaneConfig,
    want: Option<&Value>,
    drawing: Option<&Value>,
    out: &mut String,
) {
    use naiad_swimlane::layout::run_core;
    let mut layout = build::from_model(model, LayoutConfig::default());
    helpers::prepare(&mut layout);
    let Some(want) = want else {
        if let Err(e) = measure(&mut layout, model, config, &TableMeasurer, FAMILY) {
            let _ = writeln!(out, "sizes: naiad fails on shape {e}");
        }
        run_core(&mut layout);
        if !layout
            .edges
            .iter()
            .any(|e| !e.is_layout_only && e.points.is_none())
        {
            let _ = writeln!(
                out,
                "layout: v12 fails to draw an unrouted edge, naiad routes every edge"
            );
        }
        return;
    };
    let wanted: Vec<&Value> = want["nodes"]
        .as_array()
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let measured = |id: &str| wanted.iter().find(|n| n["id"] == id).map(|n| &n["box"]);
    let mut sized = layout.clone();
    let mut sized_drawn = Vec::new();
    match measure(&mut sized, model, config, &TableMeasurer, FAMILY) {
        Err(e) => {
            let _ = writeln!(out, "sizes: naiad fails on shape {e}");
        }
        Ok(d) => {
            sized_drawn = d;
            for n in sized.nodes.iter().filter(|n| !n.is_group) {
                if let Some(b) = measured(&n.id) {
                    let (w, h) = (n.width.unwrap_or(0.0), n.height.unwrap_or(0.0));
                    let (ww, wh) = (
                        b[2].as_f64().unwrap_or(f64::NAN),
                        b[3].as_f64().unwrap_or(f64::NAN),
                    );
                    if !close(w, ww) || !close(h, wh) {
                        let _ = writeln!(
                            out,
                            "sizes: node {} ({}): want {ww}x{wh}, got {w}x{h}",
                            n.id, n.shape
                        );
                    }
                }
            }
        }
    }
    for n in &layout.nodes {
        if measured(&n.id).is_none() {
            let _ = writeln!(out, "layout: node {} not in v12", n.id);
        }
    }
    let mut layout = sized;
    run_core(&mut layout);
    let num = |v: Option<f64>| v.map_or(Value::Null, |v| serde_json::json!(v));
    let nodes: Vec<Value> = layout
        .nodes
        .iter()
        .map(|n| {
            serde_json::json!({
                "id": n.id,
                "isGroup": n.is_group,
                "box": [num(n.x), num(n.y), num(n.width), num(n.height)],
            })
        })
        .collect();
    let edges: Vec<Value> = layout
        .edges
        .iter()
        .map(|e| {
            serde_json::json!({
                "id": e.id,
                "layoutOnly": e.is_layout_only,
                "points": e.points.iter().flatten().map(|p| [p.x, p.y]).collect::<Vec<_>>(),
            })
        })
        .collect();
    let got = serde_json::json!({ "nodes": nodes, "edges": edges });
    diff("layout", want, &got, out);
    if let Some(drawing) = drawing {
        check_drawing(&mut layout, &sized_drawn, model, config, drawing, out);
    }
}

fn round(v: f64) -> Value {
    // `Math.round`.
    serde_json::json!(((v * 1000.0) + 0.5).floor() / 1000.0)
}

/// Every `g` (or `<a>`) in `el` with class `class`, depth first.
fn find<'a>(el: &'a El, pred: &dyn Fn(&El) -> bool, out: &mut Vec<&'a El>) {
    if pred(el) {
        out.push(el);
    }
    for c in &el.children {
        find(c, pred, out);
    }
}

/// A path's commands and numbers, as JSON (numbers compare with the tolerance).
fn path_tokens(d: &str) -> Value {
    let mut out = Vec::new();
    let mut num = String::new();
    let flush = |num: &mut String, out: &mut Vec<Value>| {
        if !num.is_empty() {
            out.push(serde_json::json!(num.parse::<f64>().unwrap_or(f64::NAN)));
            num.clear();
        }
    };
    for c in d.chars() {
        if c.is_ascii_digit()
            || c == '.'
            || c == 'e'
            || (c == '-' && (num.is_empty() || num.ends_with('e')))
        {
            num.push(c);
        } else if c == '-' {
            flush(&mut num, &mut out);
            num.push(c);
        } else {
            flush(&mut num, &mut out);
            if c.is_ascii_alphabetic() {
                out.push(Value::String(c.to_string()));
            }
        }
    }
    flush(&mut num, &mut out);
    Value::Array(out)
}

fn classes(c: &str) -> Value {
    Value::String(c.split_ascii_whitespace().collect::<Vec<_>>().join(" "))
}

/// Paints the laid-out diagram and compares the view box, the lanes' rectangles and labels,
/// the nodes' places and boxes, the edges' points, paths, classes and markers, and the edge
/// labels' places with v12's SVG.
fn check_drawing(
    layout: &mut naiad_swimlane::layout::Layout,
    drawn: &[Option<naiad_swimlane::measure::Drawn>],
    model: &naiad_swimlane::SwimlaneModel,
    config: &SwimlaneConfig,
    want: &Value,
    out: &mut String,
) {
    let painted = match paint(
        layout,
        drawn.to_vec(),
        model,
        config,
        &TableMeasurer,
        FAMILY,
        "naiad",
    ) {
        Ok(p) => p,
        Err(e) => {
            let _ = writeln!(out, "drawing: naiad fails: {}", e.message);
            return;
        }
    };
    let (x, y, w, h) = painted.view_box;
    let view_box: Vec<f64> = want["viewBox"]
        .as_str()
        .unwrap_or("")
        .split_ascii_whitespace()
        .map(|v| v.parse().unwrap_or(f64::NAN))
        .collect();
    diff(
        "drawing.viewBox",
        &serde_json::json!(view_box),
        &serde_json::json!([x, y, w, h]),
        out,
    );
    let mut found = Vec::new();
    find(
        &painted.root,
        &|e| matches!(e.kind, Kind::G) && e.has_class("cluster"),
        &mut found,
    );
    let clusters: Vec<Value> = found
        .iter()
        .map(|g| {
            let rects: Vec<Value> = g
                .children
                .iter()
                .filter_map(|c| match c.kind {
                    Kind::Rect { x, y, w, h } => {
                        Some(serde_json::json!([round(x), round(y), round(w), round(h)]))
                    }
                    _ => None,
                })
                .collect();
            let label = g
                .children
                .iter()
                .find(|c| c.has_class("cluster-label"))
                .and_then(|l| l.at)
                .map_or(Value::Null, |(x, y)| {
                    serde_json::json!([round(x), round(y)])
                });
            serde_json::json!({
                "id": g.get("data-id"),
                "class": classes(&g.class),
                "rects": rects,
                "label": label,
            })
        })
        .collect();
    let mut found = Vec::new();
    find(
        &painted.root,
        &|e| matches!(e.kind, Kind::G) && e.has_class("node"),
        &mut found,
    );
    let nodes: Vec<Value> = found
        .iter()
        .map(|g| {
            let (bx, by, bw, bh) = g.bbox_size();
            serde_json::json!({
                "id": g.get("id"),
                "at": g.at.map_or(Value::Null, |(x, y)| serde_json::json!([round(x), round(y)])),
                "box": [round(bx), round(by), round(bw), round(bh)],
            })
        })
        .collect();
    let mut found = Vec::new();
    find(
        &painted.root,
        &|e| e.get("data-edge") == Some("true"),
        &mut found,
    );
    let edges: Vec<Value> = found
        .iter()
        .map(|p| {
            let k = layout
                .edges
                .iter()
                .position(|e| Some(e.id.as_str()) == p.get("data-id"));
            let d = match &p.kind {
                Kind::Path(d) => d.as_str(),
                _ => "",
            };
            let points = k
                .and_then(|k| painted.edges[k].as_ref())
                .map(|e| {
                    e.points
                        .iter()
                        .map(|p| serde_json::json!([round(p.x), round(p.y)]))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            serde_json::json!({
                "id": p.get("data-id"),
                "points": points,
                "d": path_tokens(d),
                "class": classes(&p.class),
                "markers": [p.get("marker-start"), p.get("marker-end")],
            })
        })
        .collect();
    let mut found = Vec::new();
    find(
        &painted.root,
        &|e| matches!(e.kind, Kind::G) && e.has_class("edgeLabel"),
        &mut found,
    );
    let labels: Vec<Value> = found
        .iter()
        .map(|g| {
            serde_json::json!({
                "id": g.get("id"),
                "at": g.at.map_or(Value::Null, |(x, y)| serde_json::json!([round(x), round(y)])),
            })
        })
        .collect();
    let mut found = Vec::new();
    find(
        &painted.root,
        &|e| matches!(e.kind, Kind::G) && e.has_class("edge-step-badge"),
        &mut found,
    );
    let badges: Vec<Value> = found
        .iter()
        .map(|g| {
            serde_json::json!({
                "step": g.get("data-step"),
                "at": g.at.map_or(Value::Null, |(x, y)| serde_json::json!([round(x), round(y)])),
            })
        })
        .collect();
    if want.get("stepBadges").is_some() {
        diff(
            "drawing.stepBadges",
            &want["stepBadges"],
            &Value::Array(badges),
            out,
        );
    }
    let mut want_edges = want["edges"].clone();
    for e in want_edges.as_array_mut().into_iter().flatten() {
        let d = path_tokens(e["d"].as_str().unwrap_or(""));
        e["d"] = d;
        let c = classes(e["class"].as_str().unwrap_or(""));
        e["class"] = c;
        e.as_object_mut().map(|o| o.remove("style"));
    }
    let mut want_clusters = want["clusters"].clone();
    for c in want_clusters.as_array_mut().into_iter().flatten() {
        let k = classes(c["class"].as_str().unwrap_or(""));
        c["class"] = k;
    }
    diff(
        "drawing.clusters",
        &want_clusters,
        &Value::Array(clusters),
        out,
    );
    diff("drawing.nodes", &want["nodes"], &Value::Array(nodes), out);
    diff("drawing.edges", &want_edges, &Value::Array(edges), out);
    diff(
        "drawing.edgeLabels",
        &want["edgeLabels"],
        &Value::Array(labels),
        out,
    );
}

#[test]
fn matches_mermaid_12() {
    let mut failures = String::new();
    let mut count = 0;
    for case in cases() {
        let name = case.file_stem().unwrap().to_string_lossy().into_owned();
        let src = std::fs::read_to_string(&case).unwrap();
        let fixture: Value = serde_json::from_str(
            &std::fs::read_to_string(root().join(format!("v12/swimlane/{name}.json"))).unwrap(),
        )
        .unwrap();
        let pre = preprocess(&src);
        let cfg = config(&case);
        let (model, diagnostics) = parse(&src, Some(&pre), &cfg);
        let errors: Vec<_> = diagnostics
            .iter()
            .filter(|d| d.severity == naiad_core::Severity::Error)
            .collect();
        let want_error = fixture["parse"].get("error");
        let mut out = String::new();
        match (want_error, model) {
            (Some(e), Some(_)) if errors.is_empty() => {
                let _ = writeln!(out, "v12 fails ({e}), naiad parses");
            }
            (Some(_), _) => {}
            (None, Some(m)) if errors.is_empty() => {
                let mut got = serde_json::to_value(&m).unwrap();
                // The title is read from the render, which v12 may fail.
                if fixture["parse"].get("title").is_none() {
                    got.as_object_mut().unwrap().remove("title");
                }
                diff("parse", &fixture["parse"], &got, &mut out);
                if let Some(data) = fixture["layout"].get("data").filter(|d| d.is_object()) {
                    check_layout(&m, &cfg, Some(data), Some(&fixture["layout"]), &mut out);
                } else if let Some(e) = fixture["layout"]["error"]
                    .as_str()
                    .filter(|e| e.starts_with("No such shape"))
                {
                    let mut layout = build::from_model(&m, LayoutConfig::default());
                    helpers::prepare(&mut layout);
                    if measure(&mut layout, &m, &cfg, &TableMeasurer, FAMILY).is_ok() {
                        let _ = writeln!(out, "v12 fails ({e}), naiad draws every node");
                    }
                } else if fixture["layout"]["error"]
                    .as_str()
                    .is_some_and(|e| e.contains("reading 'filter'"))
                {
                    // `insertEdge` reading the points of an edge the router left unrouted.
                    check_layout(&m, &cfg, None, None, &mut out);
                }
            }
            (None, _) => {
                let _ = writeln!(out, "naiad fails: {diagnostics:?}");
            }
        }
        count += 1;
        if !out.is_empty() {
            let _ = writeln!(failures, "--- {name}\n{out}");
        }
    }
    assert!(count > 0);
    eprintln!("{count} cases");
    assert!(failures.is_empty(), "{failures}");
}
