//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/treemap/` is
//! parsed and laid out, and compared with what v12 produced for it
//! (`conformance/experimental/v12/treemap/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`).
//!
//! The layout is compared as v12's SVG elements: the test writes naiad's layout in the shape
//! of v12's document (`tools/geometry/treemap.mjs`), with v12's classes and the elements v12
//! hides, and compares the attributes; numbers in them with a tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_core::jsnum::to_string as js;
use naiad_core::text::TableMeasurer;
use naiad_core::v12::display_entities;
use naiad_treemap::{TreemapConfig, TreemapLayout, TreemapModel, layout_treemap, parse};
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

/// A number as `tools/models/treemap.mjs` writes it: finite ones as numbers, others as text.
fn num(v: f64) -> Value {
    if v.is_finite() {
        json!(v)
    } else {
        json!(js(v))
    }
}

/// The parse model in the shape of `tools/models/treemap.mjs`.
fn model_json(m: &TreemapModel) -> Value {
    json!({
        "title": m.title,
        "accTitle": m.acc_title,
        "accDescr": m.acc_descr,
        "nodes": m.nodes.iter().map(|n| json!({
            "name": n.name,
            "level": n.level,
            "section": n.section,
            "value": n.value.map_or(Value::Null, num),
            "classSelector": n.class_selector,
            "styles": if n.styles.is_empty() { Value::Null } else { json!(n.styles) },
        })).collect::<Vec<_>>(),
        "classes": m.classes.iter().map(|c| json!({
            "id": c.id,
            "styles": c.styles,
            "textStyles": c.text_styles,
        })).collect::<Vec<_>>(),
    })
}

/// An element: tag, attributes, then children or text.
fn el(tag: &str, attrs: &[(&str, Value)], children: Vec<Value>, text: Option<&str>) -> Value {
    let mut o = Map::new();
    o.insert("tag".into(), json!(tag));
    for (k, v) in attrs {
        o.insert((*k).into(), v.clone());
    }
    if !children.is_empty() {
        o.insert("children".into(), Value::Array(children));
    } else if let Some(t) = text {
        o.insert("text".into(), json!(t));
    }
    Value::Object(o)
}

fn px(v: f64) -> Value {
    json!(format!("{}px", js(v)))
}

/// The layout in the shape of `tools/geometry/treemap.mjs`.
fn layout_json(l: &TreemapLayout, m: &TreemapModel, config: &TreemapConfig) -> Value {
    let none = || ("display", json!("none"));
    let mut kids = Vec::new();
    for (i, s) in l.sections.iter().enumerate() {
        let root = s.depth == 0;
        let hidden = |mut a: Vec<(&'static str, Value)>| {
            if root {
                a.push(none());
            }
            a
        };
        let mut g = vec![
            el(
                "rect",
                &hidden(vec![
                    ("class", json!("treemapSectionHeader")),
                    ("width", json!(js(s.width))),
                    ("height", json!("25")),
                ]),
                Vec::new(),
                None,
            ),
            el(
                "clipPath",
                &[],
                vec![el(
                    "rect",
                    &[
                        ("width", json!(js(f64::max(0.0, s.width - 12.0)))),
                        ("height", json!("25")),
                    ],
                    Vec::new(),
                    None,
                )],
                None,
            ),
            el(
                "rect",
                &hidden(vec![
                    ("class", json!(format!("treemapSection section{i}"))),
                    ("width", json!(js(s.width))),
                    ("height", json!(js(s.height))),
                ]),
                Vec::new(),
                None,
            ),
        ];
        let size = |v: f64| if root { Value::Null } else { px(v) };
        g.push(el(
            "text",
            &hidden(vec![
                ("class", json!("treemapSectionLabel")),
                ("x", json!("6")),
                ("y", json!("12.5")),
                ("dominant-baseline", json!("middle")),
                ("font-weight", json!("bold")),
                ("fontSize", size(s.label_size)),
            ]),
            Vec::new(),
            Some(&display_entities(&s.label)),
        ));
        if config.show_values {
            g.push(el(
                "text",
                &hidden(vec![
                    ("class", json!("treemapSectionValue")),
                    ("x", json!(js(s.width - 10.0))),
                    ("y", json!("12.5")),
                    ("text-anchor", json!("end")),
                    ("dominant-baseline", json!("middle")),
                    ("fontSize", size(s.value_size)),
                ]),
                Vec::new(),
                Some(&s.value),
            ));
        }
        kids.push(el(
            "g",
            &[
                ("class", json!("treemapSection")),
                (
                    "transform",
                    json!(format!("translate({},{})", js(s.x), js(s.y))),
                ),
            ],
            g,
            None,
        ));
    }
    for (i, f) in l.leaves.iter().enumerate() {
        let selector = f
            .node
            .and_then(|k| m.nodes[k].class_selector.as_deref())
            .map(|c| format!(" {c}"))
            .unwrap_or_default();
        let mut label = vec![
            ("class", json!("treemapLabel")),
            ("x", json!(js(f.width / 2.0))),
            ("y", json!(js(f.height / 2.0))),
            ("fontSize", px(f.label_size)),
        ];
        if !f.label_shown {
            label.push(none());
        }
        let mut g = vec![
            el(
                "rect",
                &[
                    ("class", json!("treemapLeaf")),
                    ("width", json!(js(f.width))),
                    ("height", json!(js(f.height))),
                ],
                Vec::new(),
                None,
            ),
            el(
                "clipPath",
                &[],
                vec![el(
                    "rect",
                    &[
                        ("width", json!(js(f64::max(0.0, f.width - 4.0)))),
                        ("height", json!(js(f64::max(0.0, f.height - 4.0)))),
                    ],
                    Vec::new(),
                    None,
                )],
                None,
            ),
            el(
                "text",
                &label,
                Vec::new(),
                Some(&display_entities(&f.label)),
            ),
        ];
        if config.show_values {
            let mut value = vec![
                ("class", json!("treemapValue")),
                ("x", json!(js(f.width / 2.0))),
                ("y", json!(js(f.value_y))),
                ("fontSize", px(f.value_size)),
            ];
            if !f.value_shown {
                value.push(none());
            }
            g.push(el("text", &value, Vec::new(), Some(&f.value)));
        }
        kids.push(el(
            "g",
            &[
                (
                    "class",
                    json!(format!("treemapNode treemapLeafGroup leaf{i}{selector}x")),
                ),
                (
                    "transform",
                    json!(format!("translate({},{})", js(f.x), js(f.y))),
                ),
            ],
            g,
            None,
        ));
    }
    let mut elements = Vec::new();
    if l.title_height > 0.0 {
        elements.push(el(
            "text",
            &[
                ("class", json!("treemapTitle")),
                ("x", json!(js(l.width / 2.0))),
                ("y", json!(js(l.title_height / 2.0))),
                ("text-anchor", json!("middle")),
                ("dominant-baseline", json!("middle")),
                ("fontSize", Value::Null),
            ],
            Vec::new(),
            Some(&display_entities(&m.title)),
        ));
    }
    elements.push(el(
        "g",
        &[
            ("class", json!("treemapContainer")),
            (
                "transform",
                json!(format!("translate(0, {})", js(l.title_height))),
            ),
        ],
        kids,
        None,
    ));
    let [x, y, w, h] = l.view_box;
    json!({
        "viewBox": format!("{} {} {} {}", js(x), js(y), js(w), js(h)),
        "maxWidth": if config.use_max_width { json!(js(w)) } else { Value::Null },
        "width": if config.use_max_width { json!("100%") } else { json!(js(w)) },
        "height": if config.use_max_width { Value::Null } else { json!(js(h)) },
        "elements": elements,
    })
}

const FONT: &str = "\"Recursive Variable\", arial, sans-serif";

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/treemap");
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
        let config: TreemapConfig = config_json
            .get("treemap")
            .map(|g| serde_json::from_value(g.clone()).expect("treemap config"))
            .unwrap_or_default();
        let fixture = root().join(format!("v12/treemap/{name}.json"));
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
                    let laid = layout_treemap(m, &config, &TableMeasurer, FONT);
                    let v12_nan = layout["viewBox"]
                        .as_str()
                        .is_some_and(|v| v.contains("NaN"));
                    match (laid, layout.get("error")) {
                        (Err(d), Some(_)) if d.code == "TREEMAP_VALUE_FORMAT" => {}
                        (Err(d), None) if d.code == "TREEMAP_VALUE" && v12_nan => {}
                        (Err(d), _) => {
                            let _ = writeln!(out, "naiad layout fails: {d:?}");
                        }
                        (Ok(_), Some(e)) => {
                            let _ = writeln!(out, "v12 render fails ({e}), naiad lays out");
                        }
                        (Ok(laid), None) => {
                            diff("layout", layout, &layout_json(&laid, m, &config), &mut out);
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
