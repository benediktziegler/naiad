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
    match measure(&mut sized, model, config, &TableMeasurer, FAMILY) {
        Err(e) => {
            let _ = writeln!(out, "sizes: naiad fails on shape {e}");
        }
        Ok(_) => {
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
                    check_layout(&m, &cfg, Some(data), &mut out);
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
                    check_layout(&m, &cfg, None, &mut out);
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
