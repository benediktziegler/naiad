//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/eventmodeling/` is
//! parsed and laid out, and compared with what v12 produced for it
//! (`conformance/experimental/v12/eventmodeling/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`): the Langium AST and the DB's state
//! (`tools/models/eventmodeling.mjs`) and the swimlanes, boxes and relations of v12's SVG
//! (`tools/geometry/eventmodeling.mjs`), numbers with a tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_core::config::{merge, resolve_text, text_config};
use naiad_core::jsnum::to_string as num;
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::v12::decode_entities;
use naiad_core::v12::html::{Node, parse as parse_html};
use naiad_eventmodeling::{
    EventModel, EventModelLayout, EventModelingConfig, layout_event_model, parse,
};
use serde_json::{Map, Value, json};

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

/// v12's default fill and stroke for an entity type (`calculateEntityVisualProps`).
fn visual(entity_type: &str) -> (&'static str, &'static str) {
    match entity_type {
        "ui" => ("white", "#dbdada"),
        "pcr" | "processor" => ("#edb3f6", "#b88cbf"),
        "rmo" | "readmodel" => ("#d3f1a2", "#a3b732"),
        "cmd" | "command" => ("#bcd6fe", "#679ac3"),
        _ => ("#ffb778", "#c19a0f"),
    }
}

fn model_json(m: &EventModel, l: &EventModelLayout) -> Value {
    let frames: Vec<Value> = m
        .frames
        .iter()
        .map(|f| {
            json!({
                "reset": f.reset,
                "name": f.name,
                "modelEntityType": f.entity_type,
                "entityIdentifier": f.entity,
                "sourceFrames": f.sources,
                "dataReference": f.data_reference,
                "dataType": f.data_type,
                "dataInlineValue": f.data_inline,
            })
        })
        .collect();
    let boxes: Vec<Value> = l
        .boxes
        .iter()
        .map(|b| {
            let f = &m.frames[b.frame];
            let (fill, stroke) = visual(&f.entity_type);
            json!({
                "frame": f.name,
                "x": b.x,
                "y": b.y,
                "r": b.r,
                "width": b.width,
                "height": b.height,
                "swimlane": b.swimlane,
                "fill": fill,
                "stroke": stroke,
                "text": b.html(),
            })
        })
        .collect();
    json!({
        "title": m.title,
        "accTitle": m.acc_title,
        "accDescr": m.acc_descr,
        "ast": {
            "frames": frames,
            "modelEntities": m.entities,
            "dataEntities": m.data.iter().map(|d| json!({
                "name": d.name, "dataType": d.data_type, "dataBlockValue": d.block,
            })).collect::<Vec<_>>(),
            "noteEntities": m.notes.iter().map(|n| json!({
                "sourceFrame": n.frame, "dataType": n.data_type, "dataBlockValue": n.block,
            })).collect::<Vec<_>>(),
            "gwtEntities": m.gwts.iter().map(|g| json!({
                "sourceFrame": g.frame, "given": g.given, "when": g.when, "then": g.then,
            })).collect::<Vec<_>>(),
        },
        "boxes": boxes,
        "swimlanes": l.swimlanes.iter().map(|s| json!({
            "index": s.index, "label": s.label, "y": s.y, "height": s.height, "r": s.r,
            "maxHeight": s.max_height,
        })).collect::<Vec<_>>(),
        "relations": l.relations.iter().map(|r| json!({
            "source": m.frames[l.boxes[r.source].frame].name,
            "target": m.frames[l.boxes[r.target].frame].name,
        })).collect::<Vec<_>>(),
        "maxR": l.max_r,
    })
}

fn text_content(nodes: &[Node], out: &mut String) {
    for n in nodes {
        match n {
            Node::Text(t) => out.push_str(t),
            Node::Element { children, .. } => text_content(children, out),
        }
    }
}

fn layout_json(l: &EventModelLayout, config: &EventModelingConfig) -> Value {
    let mut elements: Vec<Value> = Vec::new();
    for s in &l.swimlanes {
        elements.push(json!({
            "tag": "g",
            "class": "em-swimlane",
            "children": [
                {"tag": "rect", "x": "0", "y": num(s.y), "width": num(l.max_r + 15.0),
                 "height": num(s.height), "rx": "3"},
                {"tag": "text", "x": "30", "y": num(s.y + 30.0), "font-weight": "bold",
                 "text": s.label},
            ],
        }));
    }
    for b in &l.boxes {
        let y = l.box_y(b);
        let mut text = String::new();
        text_content(&parse_html(&decode_entities(&b.html())), &mut text);
        elements.push(json!({
            "tag": "g",
            "class": "em-box",
            "children": [
                {"tag": "rect", "x": num(b.x), "y": num(y), "width": num(b.width),
                 "height": num(b.height), "rx": "3"},
                {"tag": "foreignObject", "x": num(b.x + 10.0), "y": num(y + 10.0),
                 "width": num(b.width - 20.0), "height": num(b.height - 20.0), "text": text},
            ],
        }));
    }
    for r in &l.relations {
        elements.push(json!({
            "tag": "path",
            "class": "em-relation",
            "d": format!("M{} {} L{} {}", num(r.from.0), num(r.from.1), num(r.to.0), num(r.to.1)),
            "stroke-width": "1",
            "marker-end": "url(#em-arrowhead-naiad)",
        }));
    }
    let [x, y, w, h] = l.view_box;
    json!({
        "viewBox": format!("{} {} {} {}", num(x), num(y), num(w), num(h)),
        "maxWidth": config.use_max_width.then(|| num(w)),
        "width": if config.use_max_width { "100%".to_owned() } else { num(w) },
        "height": (!config.use_max_width).then(|| num(h)),
        "elements": elements,
    })
}

/// The case's render config (its `.json`) with the source's front matter and directives
/// merged over it, as the facade merges them.
fn config(path: &Path, src: &str) -> Map<String, Value> {
    let mut merged = std::fs::read_to_string(path.with_extension("json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let pre = preprocess(src);
    let text = resolve_text(&text_config(&pre, Some("eventmodeling")), &mut Vec::new());
    merge(&mut merged, &text);
    merged
}

fn strip_colours(v: &mut Value) {
    if let Some(boxes) = v["parse"]["boxes"].as_array_mut() {
        for b in boxes {
            if let Some(o) = b.as_object_mut() {
                o.remove("fill");
                o.remove("stroke");
            }
        }
    }
}

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/eventmodeling");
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
        let merged = config(path, &src);
        let config: EventModelingConfig = merged
            .get("eventmodeling")
            .map(|g| serde_json::from_value(g.clone()).expect("eventmodeling config"))
            .unwrap_or_default();
        let fixture = root().join(format!("v12/eventmodeling/{name}.json"));
        let mut want: Value = serde_json::from_str(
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
                let laid = layout_event_model(m, &config, &TableMeasurer);
                let mut got = json!({"parse": model_json(m, &laid)});
                if merged.contains_key("theme") || merged.contains_key("themeVariables") {
                    strip_colours(&mut want);
                    strip_colours(&mut got);
                }
                diff("parse", &want["parse"], &got["parse"], &mut out);
                if let Some(layout) = want.get("layout") {
                    if let Some(e) = layout.get("error") {
                        let _ = writeln!(out, "v12 render fails ({e}), naiad lays out");
                    } else {
                        diff("layout", layout, &layout_json(&laid, &config), &mut out);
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
