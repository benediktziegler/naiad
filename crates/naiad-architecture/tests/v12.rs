//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/architecture/` is
//! parsed and laid out, and compared with what v12 produced for it
//! (`conformance/experimental/v12/architecture/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`).
//!
//! The layout is compared as v12's SVG elements: the test writes naiad's layout in the shape
//! of v12's document (`tools/geometry/architecture.mjs`), with v12's classes, and compares the
//! attributes; numbers in them with a tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_architecture::{
    Alignment, ArchitectureConfig, ArchitectureDrawing, ArchitectureModel, DataStructures, Element,
    NodeKind, data_structures, draw_architecture, layout_architecture, parse,
};
use naiad_core::text::TableMeasurer;
use serde_json::{Value, json};

const TOLERANCE: f64 = 1e-6;
const FONT: &str = "\"Recursive Variable\", arial, sans-serif";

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

/// The parse model in the shape of `tools/models/architecture.mjs`.
fn model_json(m: &ArchitectureModel, ds: &DataStructures) -> Value {
    let mut groups: Vec<(String, &str)> = ds
        .group_alignments
        .iter()
        .map(|((a, b), al)| {
            let key = format!(
                "{}-{}",
                serde_json::to_string(a).expect("json"),
                serde_json::to_string(b).expect("json")
            );
            let al = match al {
                Alignment::Horizontal => "horizontal",
                Alignment::Vertical => "vertical",
                Alignment::Bend => "bend",
            };
            (key, al)
        })
        .collect();
    groups.sort();
    json!({
        "accTitle": m.acc_title,
        "accDescr": m.acc_descr,
        "nodes": m.nodes.iter().map(|n| match &n.kind {
            NodeKind::Service { icon, icon_text, title } => json!({
                "id": n.id, "type": "service", "icon": icon, "iconText": icon_text,
                "title": title, "in": n.parent,
            }),
            NodeKind::Junction => json!({
                "id": n.id, "type": "junction", "icon": null, "iconText": null,
                "title": null, "in": n.parent,
            }),
        }).collect::<Vec<_>>(),
        "groups": m.groups.iter().map(|g| json!({
            "id": g.id, "icon": g.icon, "title": g.title, "in": g.parent,
        })).collect::<Vec<_>>(),
        "edges": m.edges.iter().map(|e| json!({
            "lhsId": e.lhs_id, "lhsDir": e.lhs_dir.letter().to_string(),
            "lhsInto": e.lhs_into, "lhsGroup": e.lhs_group,
            "rhsId": e.rhs_id, "rhsDir": e.rhs_dir.letter().to_string(),
            "rhsInto": e.rhs_into, "rhsGroup": e.rhs_group,
            "title": e.title,
        })).collect::<Vec<_>>(),
        "alignments": m.hints.iter().map(|h| json!({
            "direction": if h.row { "row" } else { "column" },
            "members": h.members,
        })).collect::<Vec<_>>(),
        "spatialMaps": ds.spatial_maps.iter().map(|map| map.iter().map(|(id, (x, y))| json!([id, [x, y]])).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "groupAlignments": groups.iter().map(|(k, a)| json!([k, a])).collect::<Vec<_>>(),
        "title": m.title,
    })
}

/// v12's group alignments sorted by key, as [`model_json`] writes naiad's.
fn sorted_alignments(parse: &Value) -> Value {
    let mut parse = parse.clone();
    if let Some(a) = parse
        .get_mut("groupAlignments")
        .and_then(Value::as_array_mut)
    {
        a.sort_by(|x, y| x[0].as_str().cmp(&y[0].as_str()));
    }
    parse
}

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/architecture");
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
        let fixture = root().join(format!("v12/architecture/{name}.json"));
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
            (Some(m), None) => match data_structures(m) {
                Err(d) => {
                    let _ = writeln!(out, "naiad fails: {d:?}");
                }
                Ok(ds) => {
                    let mut got = model_json(m, &ds);
                    // v12's title is read after rendering, which a layout error stops.
                    if want["parse"].get("title").is_none() {
                        got.as_object_mut().map(|o| o.remove("title"));
                    }
                    diff("parse", &sorted_alignments(&want["parse"]), &got, &mut out);
                }
            },
        }
        if !out.is_empty() {
            let _ = writeln!(failures, "--- {name}\n{out}");
        }
    }
    assert!(failures.is_empty(), "{failures}");
}

const KEEP: [&str; 17] = [
    "class",
    "id",
    "transform",
    "x",
    "y",
    "width",
    "height",
    "viewBox",
    "d",
    "points",
    "dy",
    "text-anchor",
    "dominant-baseline",
    "alignment-baseline",
    "font-style",
    "font-weight",
    "fill-opacity",
];

/// An element in the shape of `tools/geometry/architecture.mjs`.
fn element_json(e: &Element) -> Value {
    let mut out = serde_json::Map::new();
    out.insert("tag".into(), json!(e.tag));
    for k in KEEP {
        if let Some(v) = e.attr(k) {
            out.insert(k.into(), json!(v));
        }
    }
    if e.tag == "svg" {
        out.insert("icon".into(), json!(e.attr("data-icon")));
        return Value::Object(out);
    }
    if e.tag == "foreignObject" {
        out.insert("text".into(), json!(e.text_content()));
        return Value::Object(out);
    }
    if !e.children.is_empty() {
        out.insert(
            "children".into(),
            Value::Array(e.children.iter().map(element_json).collect()),
        );
    } else if e.tag == "text" || e.tag == "tspan" {
        out.insert("text".into(), json!(e.text_content()));
    }
    Value::Object(out)
}

fn layout_json(d: &ArchitectureDrawing, config: &ArchitectureConfig) -> Value {
    let [x, y, w, h] = d.view_box;
    let js = naiad_core::jsnum::to_string;
    let mut elements = vec![json!({"tag": "g"})];
    elements.extend(d.layers.iter().map(element_json));
    json!({
        "viewBox": format!("{} {} {} {}", js(x), js(y), js(w), js(h)),
        "maxWidth": config.use_max_width.then(|| js(w)),
        "width": if config.use_max_width { js_str("100%") } else { json!(js(w)) },
        "height": if config.use_max_width { Value::Null } else { json!(js(h)) },
        "elements": elements,
    })
}

fn js_str(s: &str) -> Value {
    json!(s)
}

#[test]
fn layout_matches_mermaid_12() {
    let cases = root().join("cases/architecture");
    let mut names: Vec<PathBuf> = std::fs::read_dir(&cases)
        .expect("cases")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "mmd"))
        .collect();
    names.sort();
    let mut failures = String::new();
    for path in &names {
        let name = path.file_stem().and_then(|s| s.to_str()).expect("name");
        let src = std::fs::read_to_string(path).expect("source");
        let config: ArchitectureConfig = std::fs::read_to_string(path.with_extension("json"))
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.get("architecture").cloned())
            .map(|g| serde_json::from_value(g).expect("config"))
            .unwrap_or_default();
        let want: Value = serde_json::from_str(
            &std::fs::read_to_string(root().join(format!("v12/architecture/{name}.json")))
                .expect("fixture"),
        )
        .expect("json");
        let (Some(m), Some(layout)) = (parse(&src, None).0, want.get("layout")) else {
            continue;
        };
        let mut out = String::new();
        let laid = layout_architecture(&m, &config, &TableMeasurer, FONT)
            .and_then(|l| draw_architecture(&m, &l, &config, &TableMeasurer, FONT, "naiad"));
        match (laid, layout.get("error")) {
            (Err(_), Some(_)) => {}
            (Err(d), None) => {
                let _ = writeln!(out, "naiad fails: {d:?}");
            }
            (Ok(_), Some(e)) => {
                let _ = writeln!(out, "v12 fails ({e}), naiad lays out");
            }
            (Ok(d), None) => {
                diff("layout", layout, &layout_json(&d, &config), &mut out);
            }
        }
        if !out.is_empty() {
            let _ = writeln!(failures, "--- {name}\n{out}");
        }
    }
    assert!(failures.is_empty(), "{failures}");
}
