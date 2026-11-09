//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/mindmap/` is
//! parsed and laid out, and compared with what v12 produced for it
//! (`conformance/experimental/v12/mindmap/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`).
//!
//! The layout is compared as v12's SVG elements: the test writes naiad's layout in the shape
//! of what `tools/geometry/mindmap.mjs` reads from v12's document (each node's position,
//! shape, label box and rows, each edge's path, the viewBox) and compares the attributes;
//! numbers in them with a tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_core::jsnum::to_string as js;
use naiad_core::text::TableMeasurer;
use naiad_mindmap::{
    Fonts, MindmapConfig, MindmapLayout, MindmapModel, NodeType, Shape, layout_mindmap, parse,
};
use serde_json::{Value, json};

const TOLERANCE: f64 = 1e-6;

fn root() -> PathBuf {
    std::env::var_os("NAIAD_EXPERIMENTAL_ROOT").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/experimental"),
        PathBuf::from,
    )
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOLERANCE * a.abs().max(b.abs()).max(1.0)
}

/// An attribute value as tokens: numbers, and the other characters one by one (white space
/// dropped).
enum Tok {
    Num(f64),
    Char(char),
}

fn tokens(s: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let starts_number = c.is_ascii_digit()
            || (c == '-' || c == '.')
                && chars
                    .get(i + 1)
                    .is_some_and(|d| d.is_ascii_digit() || *d == '.');
        if starts_number {
            let mut j = i + 1;
            while j < chars.len()
                && (chars[j].is_ascii_digit()
                    || chars[j] == '.'
                    || (chars[j] == 'e'
                        && chars
                            .get(j + 1)
                            .is_some_and(|d| d.is_ascii_digit() || *d == '-' || *d == '+'))
                    || ((chars[j] == '-' || chars[j] == '+') && chars[j - 1] == 'e'))
            {
                j += 1;
            }
            let text: String = chars[i..j].iter().collect();
            match text.parse() {
                Ok(v) => out.push(Tok::Num(v)),
                Err(_) => out.extend(text.chars().map(Tok::Char)),
            }
            i = j;
        } else {
            if !c.is_whitespace() {
                out.push(Tok::Char(c));
            }
            i += 1;
        }
    }
    out
}

/// v12's `cleanUpSvgCode` writes every `<br>` of the document as `<br/>`, attributes included.
fn same_tokens(a: &str, b: &str) -> bool {
    let (a, b) = (a.replace("<br/>", "<br>"), b.replace("<br/>", "<br>"));
    let (ta, tb) = (tokens(&a), tokens(&b));
    ta.len() == tb.len()
        && ta.iter().zip(&tb).all(|(x, y)| match (x, y) {
            (Tok::Num(x), Tok::Num(y)) => close(*x, *y),
            (Tok::Char(x), Tok::Char(y)) => x == y,
            _ => false,
        })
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
        (Value::String(a), Value::String(b))
            if path.contains("layout") && !path.contains(".rows") =>
        {
            if !same_tokens(a.trim(), b.trim()) {
                let _ = writeln!(out, "{path}: want {a:?}, got {b:?}");
            }
        }
        _ => {
            if want != got {
                let _ = writeln!(out, "{path}: want {want}, got {got}");
            }
        }
    }
}

/// The parse model in the shape of `tools/models/mindmap.mjs`.
fn model_json(m: &MindmapModel) -> Value {
    json!({
        "nodes": m.nodes.iter().map(|n| json!({
            "id": n.id,
            "nodeId": n.node_id,
            "level": n.level,
            "descr": n.descr,
            "type": n.kind.number(),
            "children": n.children,
            "icon": n.icon,
            "class": n.class,
        })).collect::<Vec<_>>(),
    })
}

fn translate(x: f64, y: f64) -> String {
    format!("translate({}, {})", js(x), js(y))
}

/// The layout in the shape of `tools/geometry/mindmap.mjs`.
fn layout_json(l: &MindmapLayout, config: &MindmapConfig) -> Value {
    let nodes: Vec<Value> = l
        .nodes
        .iter()
        .map(|n| {
            let shapes = match &n.shape {
                Shape::Rect { x, y, width, height, rx } => {
                    let mut o = json!({
                        "tag": "rect", "x": js(*x), "y": js(*y),
                        "width": js(*width), "height": js(*height),
                    });
                    if *rx != 0.0 {
                        o["rx"] = json!(js(*rx));
                        o["ry"] = json!(js(*rx));
                    }
                    vec![o]
                }
                Shape::Circle { r } => vec![json!({"tag": "circle", "r": js(*r)})],
                Shape::Path { d, tx, ty } => vec![json!({
                    "tag": "path", "d": d, "transform": translate(*tx, *ty),
                })],
                Shape::Polygon { points, tx, ty } => vec![json!({
                    "tag": "polygon",
                    "points": points.iter().map(|(x, y)| format!("{},{}", js(*x), js(*y))).collect::<Vec<_>>().join(" "),
                    "transform": format!("translate({},{})", js(*tx), js(*ty)),
                })],
                Shape::Underlined { d, x1, x2, y } => vec![
                    json!({"tag": "path", "d": d}),
                    json!({"tag": "line", "x1": js(*x1), "y1": js(*y), "x2": js(*x2), "y2": js(*y)}),
                ],
            };
            json!({
                "id": format!("naiad-node_{}", n.id),
                "class": format!("node {}", n.classes),
                "transform": translate(n.x, n.y),
                "shapes": shapes,
                "label": translate(n.label_at.0, n.label_at.1),
                "background": n.background.map(|b| json!({
                    "tag": "rect", "x": js(b.x0), "y": js(b.y0),
                    "width": js(b.width()), "height": js(b.height()),
                })),
                "rows": n.label.rows.iter().map(|r| r.iter().map(|w| json!([w.text, w.bold, w.italic])).collect::<Vec<_>>()).collect::<Vec<_>>(),
            })
        })
        .collect();
    let edges: Vec<Value> = l
        .edges
        .iter()
        .map(|e| {
            let mut class = String::from("edge-thickness-normal edge-pattern-solid edge");
            if let Some(s) = e.section {
                class.push_str(&format!(" section-edge-{s}"));
            }
            class.push_str(&format!(" edge-depth-{}", e.depth));
            json!({
                "id": format!("naiad-edge_{}_{}", e.source, e.target),
                "class": class,
                "d": e.d,
            })
        })
        .collect();
    let (x, y, w, h) = l.view_box;
    json!({
        "viewBox": format!("{} {} {} {}", js(x), js(y), js(w), js(h)),
        "maxWidth": if config.use_max_width { json!(js(w)) } else { Value::Null },
        "nodes": nodes,
        "edges": edges,
    })
}

const FONT: &str = "\"Recursive Variable\", arial, sans-serif";

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/mindmap");
    let mut names: Vec<PathBuf> = std::fs::read_dir(&cases)
        .expect("cases")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "mmd"))
        .collect();
    names.sort();
    assert!(!names.is_empty());
    let mut failures = String::new();
    for path in &names {
        let name = path.file_stem().and_then(|s| s.to_str()).expect("name");
        let src = std::fs::read_to_string(path).expect("source");
        let config_json: Value = std::fs::read_to_string(path.with_extension("json"))
            .ok()
            .map(|s| serde_json::from_str(&s).expect("config json"))
            .unwrap_or(json!({}));
        let config: MindmapConfig = config_json
            .get("mindmap")
            .map(|g| serde_json::from_value(g.clone()).expect("mindmap config"))
            .unwrap_or_default();
        let theme = config_json
            .get("theme")
            .and_then(Value::as_str)
            .unwrap_or("redux-color");
        let fonts = Fonts {
            measurer: &TableMeasurer,
            family: FONT,
            size: 14.0,
            radius: if theme.contains("redux") { 12.0 } else { 5.0 },
            redux: theme.contains("redux"),
        };
        let fixture = root().join(format!("v12/mindmap/{name}.json"));
        let want: Value = serde_json::from_str(
            &std::fs::read_to_string(&fixture)
                .unwrap_or_else(|_| panic!("{} (run the generator)", fixture.display())),
        )
        .expect("fixture json");

        let (model, diagnostics) = parse(&src, None);
        let mut out = String::new();
        match (&model, want["parse"].get("error")) {
            (None, Some(_)) => continue,
            (Some(_), Some(e)) => {
                let _ = writeln!(out, "v12 fails ({e}), naiad parses");
            }
            (None, None) => {
                let _ = writeln!(out, "naiad fails: {diagnostics:?}");
            }
            (Some(m), None) => {
                diff("parse", &want["parse"], &model_json(m), &mut out);
                match want.get("layout") {
                    Some(layout) if layout.get("error").is_some() => {
                        let _ = writeln!(
                            out,
                            "v12 render fails ({}), naiad lays out",
                            layout["error"]
                        );
                    }
                    // v12 draws nothing for a mindmap without nodes.
                    Some(_) if m.nodes.is_empty() => {}
                    Some(layout) => {
                        let laid = layout_mindmap(m, &config, &fonts);
                        diff("layout", layout, &layout_json(&laid, &config), &mut out);
                    }
                    None => {}
                }
            }
        }
        if !out.is_empty() {
            let _ = writeln!(failures, "--- {name}\n{out}");
        }
    }
    assert!(failures.is_empty(), "{failures}");
}

#[test]
fn kinds_have_numbers() {
    assert_eq!(NodeType::Hexagon.number(), 6);
}
