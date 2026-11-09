//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/kanban/` is
//! parsed and laid out, and compared with what v12 produced for it
//! (`conformance/experimental/v12/kanban/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`).
//!
//! The layout is compared as v12's SVG elements: the test writes naiad's layout in the shape
//! of v12's document (`tools/geometry/kanban.mjs`) and compares the attributes; numbers in
//! them with a tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_core::jsnum::to_string as js;
use naiad_core::text::{Font, TableMeasurer};
use naiad_kanban::{KanbanConfig, KanbanLayout, KanbanModel, LabelDraw, layout_kanban, parse};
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

fn opt(v: &Option<String>) -> Value {
    v.as_ref().map_or(Value::Null, |s| json!(s))
}

/// The parse model in the shape of `tools/models/kanban.mjs`.
fn model_json(m: &KanbanModel) -> Value {
    json!({
        "nodes": m.nodes.iter().map(|n| json!({
            "id": n.id,
            "label": n.label,
            "section": n.section,
            "parent": opt(&n.parent),
            "level": n.level,
            "ticket": opt(&n.ticket),
            "priority": opt(&n.priority),
            "assigned": opt(&n.assigned),
            "icon": opt(&n.icon),
        })).collect::<Vec<_>>(),
    })
}

/// An element: tag, attributes, then children.
fn el(tag: &str, attrs: &[(&str, Value)], children: Vec<Value>) -> Value {
    let mut o = Map::new();
    o.insert("tag".into(), json!(tag));
    for (k, v) in attrs {
        o.insert((*k).into(), v.clone());
    }
    if !children.is_empty() {
        o.insert("children".into(), Value::Array(children));
    }
    Value::Object(o)
}

fn j(v: f64) -> Value {
    json!(js(v))
}

fn translate(x: f64, y: f64) -> Value {
    json!(format!("translate({}, {})", js(x), js(y)))
}

fn foreign(l: &LabelDraw) -> Value {
    let mut f = el(
        "foreignObject",
        &[("width", j(l.width)), ("height", j(l.height))],
        Vec::new(),
    );
    f["label"] = json!(l.text);
    f
}

fn label(l: &LabelDraw) -> Value {
    el(
        "g",
        &[
            ("class", json!("label")),
            ("transform", translate(l.x, l.y)),
        ],
        vec![el("rect", &[], Vec::new()), foreign(l)],
    )
}

/// The layout in the shape of `tools/geometry/kanban.mjs`.
fn layout_json(l: &KanbanLayout, m: &KanbanModel) -> Value {
    let sections: Vec<Value> = l
        .sections
        .iter()
        .map(|s| {
            let [x, y, w, h] = s.rect;
            el(
                "g",
                &[
                    (
                        "class",
                        json!(format!("cluster undefined section-{}", s.number)),
                    ),
                    ("id", json!(format!("naiad-{}", m.nodes[s.node].id))),
                ],
                vec![
                    el(
                        "rect",
                        &[
                            ("x", j(x)),
                            ("y", j(y)),
                            ("width", j(w)),
                            ("height", j(h)),
                            ("rx", json!("5")),
                            ("ry", json!("5")),
                        ],
                        Vec::new(),
                    ),
                    el(
                        "g",
                        &[
                            ("class", json!("cluster-label")),
                            ("transform", translate(s.label.x, s.label.y)),
                        ],
                        vec![foreign(&s.label)],
                    ),
                ],
            )
        })
        .collect();
    let items: Vec<Value> = l
        .items
        .iter()
        .map(|it| {
            let [x, y, w, h] = it.rect;
            let mut kids = vec![el(
                "rect",
                &[
                    ("class", json!("basic label-container __APA__")),
                    ("x", j(x)),
                    ("y", j(y)),
                    ("width", j(w)),
                    ("height", j(h)),
                    ("rx", json!("5")),
                    ("ry", json!("5")),
                ],
                Vec::new(),
            )];
            // v12's SVG loses the link's `xlink:href` and `target` to DOMPurify.
            if it.link.is_some() {
                kids.push(el(
                    "a",
                    &[("class", json!("kanban-ticket-link"))],
                    vec![label(&it.ticket)],
                ));
                kids.push(label(&it.title));
            } else {
                kids.push(label(&it.title));
                kids.push(label(&it.ticket));
            }
            kids.push(label(&it.assigned));
            if let Some(([x1, y1, x2, y2], color)) = it.priority {
                let mut a = vec![("x1", j(x1)), ("y1", j(y1)), ("x2", j(x2)), ("y2", j(y2))];
                if let Some(c) = color {
                    a.push(("stroke", json!(c)));
                }
                a.push(("stroke-width", json!("4")));
                kids.push(el("line", &a, Vec::new()));
            }
            el(
                "g",
                &[
                    ("class", json!("node undefined")),
                    ("id", json!(format!("naiad-{}", m.nodes[it.node].id))),
                    ("transform", translate(it.x, it.y)),
                ],
                kids,
            )
        })
        .collect();
    let [x, y, w, h] = l.view_box;
    json!({
        "viewBox": format!("{} {} {} {}", js(x), js(y), js(w), js(h)),
        // v12 reads `mindmap.useMaxWidth`, so the kanban key changes nothing.
        "maxWidth": json!(js(w)),
        "width": json!("100%"),
        "height": Value::Null,
        "elements": [
            el("g", &[], Vec::new()),
            el("g", &[("class", json!("sections"))], sections),
            el("g", &[("class", json!("items"))], items),
        ],
    })
}

const FONT: &str = "\"Recursive Variable\", arial, sans-serif";

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/kanban");
    let mut names: Vec<PathBuf> = std::fs::read_dir(&cases)
        .expect("cases")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "mmd"))
        .collect();
    names.sort();
    assert!(!names.is_empty());
    let font = Font {
        family: FONT.into(),
        size: 14.0,
        weight: 400,
    };
    let mut failures = String::new();
    for path in &names {
        let name = path.file_stem().and_then(|s| s.to_str()).expect("name");
        let src = std::fs::read_to_string(path).expect("source");
        let config_json: Value = std::fs::read_to_string(path.with_extension("json"))
            .ok()
            .map(|s| serde_json::from_str(&s).expect("config json"))
            .unwrap_or(json!({}));
        let config: KanbanConfig = config_json
            .get("kanban")
            .map(|g| serde_json::from_value(g.clone()).expect("kanban config"))
            .unwrap_or_default();
        let fixture = root().join(format!("v12/kanban/{name}.json"));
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
                if let Some(layout) = want.get("layout") {
                    match (
                        layout_kanban(m, &config, &font, &TableMeasurer),
                        layout.get("error"),
                    ) {
                        (Err(d), Some(_)) if d.code != "NODE_LIMIT" => {}
                        (Err(d), _) => {
                            let _ = writeln!(out, "naiad layout fails: {d:?}");
                        }
                        (Ok(_), Some(e)) => {
                            let _ = writeln!(out, "v12 render fails ({e}), naiad lays out");
                        }
                        (Ok(laid), None) => {
                            diff("layout", layout, &layout_json(&laid, m), &mut out);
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
