//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/requirement/` is
//! parsed and laid out, and compared with what v12 produced for it
//! (`conformance/experimental/v12/requirement/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`).
//!
//! The layout is compared as v12's SVG elements: the test writes naiad's layout in the shape
//! of v12's document (`tools/geometry/requirement.mjs`) and compares the attributes; numbers in
//! them with a tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_core::jsnum::to_string as js;
use naiad_core::text::TableMeasurer;
use naiad_requirement::{
    NodeDraw, RequirementConfig, RequirementLayout, RequirementModel, layout_requirement, parse,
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
            if path.contains("layout") && !path.ends_with(".text") =>
        {
            if !same_tokens(a, b) {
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

/// A number as `tools/models/sankey.mjs` writes it: finite ones as numbers, others as text.
fn num(v: f64) -> Value {
    if v.is_finite() {
        json!(v)
    } else {
        json!(js(v))
    }
}
/// The parse model in the shape of `tools/models/requirement.mjs`.
fn model_json(m: &RequirementModel) -> Value {
    json!({
        "accTitle": m.acc_title,
        "accDescr": m.acc_descr,
        "direction": m.direction,
        "requirements": m.requirements.iter().map(|r| json!({
            "name": r.name,
            "type": r.kind,
            "requirementId": r.requirement_id,
            "text": r.text,
            "risk": r.risk,
            "verifyMethod": r.verify_method,
            "cssStyles": r.css_styles,
            "classes": r.classes,
        })).collect::<Vec<_>>(),
        "elements": m.elements.iter().map(|e| json!({
            "name": e.name,
            "type": e.kind,
            "docRef": e.doc_ref,
            "cssStyles": e.css_styles,
            "classes": e.classes,
        })).collect::<Vec<_>>(),
        "relations": m.relations.iter().map(|r| json!({
            "type": r.kind,
            "src": r.src,
            "dst": r.dst,
        })).collect::<Vec<_>>(),
        "classes": m.classes.iter().map(|c| json!({
            "id": c.id,
            "styles": c.styles,
            "textStyles": c.text_styles,
        })).collect::<Vec<_>>(),
        "title": m.title,
    })
}

fn pair(x: f64, y: f64) -> Value {
    json!([num(x), num(y)])
}

/// The layout in the shape of `tools/geometry/requirement.mjs` (without HTML and colours).
fn layout_json(l: &RequirementLayout, config: &RequirementConfig) -> Value {
    let nodes: Vec<Value> = l
        .nodes
        .iter()
        .map(|n| match n {
            NodeDraw::Box(b) => json!({
                "id": format!("naiad-{}", b.name),
                "class": format!("node {}", b.classes.join(" ")),
                "transform": pair(b.x, b.y),
                "box": pair(-b.width / 2.0, -b.height / 2.0),
                "divider": b.divider.map_or(Value::Null, num),
                "labels": b.labels.iter().map(|l| json!({
                    "transform": pair(l.x, l.y),
                    "width": num(l.label.width),
                    "height": num(l.label.height),
                    "bold": l.bold,
                })).collect::<Vec<_>>(),
            }),
            NodeDraw::Helper { id, x, y } => json!({
                "id": id,
                "dummy": true,
                "transform": pair(*x, *y),
            }),
        })
        .collect();
    let marker = |on: bool, which: &str| {
        if on {
            json!(format!("url(#naiad_requirement-requirement_{which})"))
        } else {
            Value::Null
        }
    };
    let edges: Vec<Value> = l
        .edges
        .iter()
        .map(|e| {
            let numbers: Vec<Value> = e
                .path
                .split(|c: char| c.is_ascii_alphabetic() || c == ',')
                .filter(|s| !s.is_empty())
                .map(|s| num(s.parse().expect("a number")))
                .collect();
            json!({
                "id": e.id,
                "class": format!(
                    "edge-thickness-normal edge-pattern-{} relationshipLine",
                    if e.dashed { "dashed" } else { "solid" }
                ),
                "d": numbers,
                "commands": e.path.chars().filter(char::is_ascii_alphabetic).collect::<String>(),
                "points": e.points.iter().map(|p| json!({"x": num(p.x), "y": num(p.y)})).collect::<Vec<_>>(),
                "markerStart": marker(e.contains_start, "containsStart"),
                "markerEnd": marker(e.arrow_end, "arrowEnd"),
            })
        })
        .collect();
    let edge_labels: Vec<Value> = l
        .edges
        .iter()
        .map(|e| match &e.label {
            Some(lab) => json!({
                "at": pair(lab.x, lab.y),
                "transform": pair(-lab.label.width / 2.0, -lab.label.height / 2.0),
                "width": num(lab.label.width),
                "height": num(lab.label.height),
                "bold": false,
            }),
            None => json!({
                "at": Value::Null,
                "transform": [0, 0],
                "width": 0,
                "height": 0,
                "bold": false,
            }),
        })
        .collect();
    let (x, y, w, h) = l.view_box;
    json!({
        "viewBox": format!("{} {} {} {}", js(x), js(y), js(w), js(h)),
        "maxWidth": if config.use_max_width { json!(js(w)) } else { Value::Null },
        "width": if config.use_max_width { json!("100%") } else { json!(js(w)) },
        "height": if config.use_max_width { Value::Null } else { json!(js(h)) },
        "title": l.title.as_ref().map_or(Value::Null, |t| json!({"x": num(t.x), "y": num(t.y), "text": t.text})),
        "nodes": nodes,
        "edges": edges,
        "edgeLabels": edge_labels,
    })
}

/// v12's geometry without what naiad does not compare.
fn comparable(layout: &Value) -> Value {
    let mut v = layout.clone();
    if let Some(nodes) = v.get_mut("nodes").and_then(Value::as_array_mut) {
        for n in nodes {
            if let Some(o) = n.as_object_mut() {
                o.remove("color");
                if o.contains_key("dummy") {
                    o.remove("class");
                }
            }
            if let Some(labels) = n.get_mut("labels").and_then(Value::as_array_mut) {
                for l in labels {
                    l.as_object_mut().map(|o| o.remove("html"));
                }
            }
        }
    }
    if let Some(labels) = v.get_mut("edgeLabels").and_then(Value::as_array_mut) {
        for l in labels {
            l.as_object_mut().map(|o| o.remove("html"));
        }
    }
    v
}

const FONT: &str = "\"Recursive Variable\", arial, sans-serif";

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/requirement");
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
        let config: RequirementConfig = config_json
            .get("state")
            .map(|g| serde_json::from_value(g.clone()).expect("state config"))
            .unwrap_or_default();
        let fixture = root().join(format!("v12/requirement/{name}.json"));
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
                let mut got = model_json(m);
                // v12's title comes from the render, which may fail.
                if want["parse"].get("title").is_none() {
                    got.as_object_mut().map(|o| o.remove("title"));
                }
                diff("parse", &want["parse"], &got, &mut out);
                if let Some(layout) = want.get("layout") {
                    match (
                        layout_requirement(m, &config, &TableMeasurer, FONT),
                        layout.get("error"),
                    ) {
                        (Err(_), Some(_)) => {}
                        (Err(d), None) => {
                            let _ = writeln!(out, "naiad layout fails: {d:?}");
                        }
                        (Ok(_), Some(e)) => {
                            let _ = writeln!(out, "v12 render fails ({e}), naiad lays out");
                        }
                        (Ok(laid), None) => {
                            diff(
                                "layout",
                                &comparable(layout),
                                &layout_json(&laid, &config),
                                &mut out,
                            );
                        }
                    }
                }
            }
        }
        if !out.is_empty() {
            let _ = writeln!(failures, "--- {name}\n{out}");
        }
    }
    assert!(failures.is_empty(), "{failures}");
}
