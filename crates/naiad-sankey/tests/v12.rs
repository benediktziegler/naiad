//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/sankey/` is
//! parsed and laid out, and compared with what v12 produced for it
//! (`conformance/experimental/v12/sankey/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`).
//!
//! The layout is compared as v12's SVG elements: the test writes naiad's layout in the shape
//! of v12's document (`tools/geometry/sankey.mjs`) and compares the attributes; numbers in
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
use naiad_core::v12::display_entities;
use naiad_sankey::{SankeyConfig, SankeyLayout, SankeyModel, layout_sankey, parse};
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

/// A number as `tools/models/sankey.mjs` writes it: finite ones as numbers, others as text.
fn num(v: f64) -> Value {
    if v.is_finite() {
        json!(v)
    } else {
        json!(js(v))
    }
}
/// The parse model in the shape of `tools/models/sankey.mjs`.
fn model_json(m: &SankeyModel) -> Value {
    json!({
        "title": m.title,
        "accTitle": "",
        "accDescr": "",
        "nodes": m.nodes,
        "links": m.links.iter().map(|l| json!({
            "source": m.nodes[l.source],
            "target": m.nodes[l.target],
            "value": num(l.value),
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

fn j(v: f64) -> Value {
    json!(js(v))
}

/// The layout in the shape of `tools/geometry/sankey.mjs`.
fn layout_json(l: &SankeyLayout, config: &SankeyConfig) -> Value {
    let nodes: Vec<Value> = l
        .nodes
        .iter()
        .map(|n| {
            el(
                "g",
                &[
                    ("class", json!("node")),
                    (
                        "transform",
                        json!(format!("translate({},{})", js(n.x0), js(n.y0))),
                    ),
                    ("x", j(n.x0)),
                    ("y", j(n.y0)),
                ],
                vec![el(
                    "rect",
                    &[
                        ("height", j(n.y1 - n.y0)),
                        ("width", j(n.x1 - n.x0)),
                        ("fill", json!(n.color)),
                    ],
                    Vec::new(),
                    None,
                )],
                None,
            )
        })
        .collect();
    let dy = json!(format!("{}em", l.label_dy));
    let labels = |class: Option<&str>| -> Vec<Value> {
        l.nodes
            .iter()
            .map(|n| {
                let mut a = vec![
                    ("x", j(n.label_x)),
                    ("y", j(n.label_y)),
                    ("text-anchor", json!(n.label_anchor)),
                    ("dy", dy.clone()),
                ];
                if let Some(c) = class {
                    a.push(("class", json!(c)));
                }
                el("text", &a, Vec::new(), Some(&display_entities(&n.label)))
            })
            .collect()
    };
    let label_kids = if config.label_style == naiad_sankey::LabelStyle::Outlined {
        let mut k = labels(Some("sankey-label-bg"));
        k.extend(labels(Some("sankey-label-fg")));
        k
    } else {
        labels(None)
    };
    let links: Vec<Value> = l
        .links
        .iter()
        .map(|k| {
            let mut kids = Vec::new();
            let stroke = match config.link_color.as_str() {
                "gradient" => {
                    let stop = |offset: &str, c: &str| {
                        el(
                            "stop",
                            &[("offset", json!(offset)), ("stop-color", json!(c))],
                            Vec::new(),
                            None,
                        )
                    };
                    kids.push(el(
                        "linearGradient",
                        &[
                            ("x1", j(k.x0)),
                            ("x2", j(k.x1)),
                            ("gradientUnits", json!("userSpaceOnUse")),
                            ("id", json!("gradient")),
                        ],
                        vec![stop("0%", &k.source_color), stop("100%", &k.target_color)],
                        None,
                    ));
                    "url(#gradient)".to_owned()
                }
                "source" => k.source_color.clone(),
                "target" => k.target_color.clone(),
                other => other.to_owned(),
            };
            kids.push(el(
                "path",
                &[
                    ("d", json!(k.path())),
                    ("stroke", json!(stroke)),
                    ("stroke-width", j(k.width)),
                ],
                Vec::new(),
                None,
            ));
            el("g", &[("class", json!("link"))], kids, None)
        })
        .collect();
    let [x, y, w, h] = l.view_box;
    json!({
        "viewBox": format!("{} {} {} {}", js(x), js(y), js(w), js(h)),
        "maxWidth": if config.use_max_width { json!(js(w)) } else { Value::Null },
        "width": if config.use_max_width { json!("100%") } else { json!(js(w)) },
        "height": if config.use_max_width { Value::Null } else { json!(js(h)) },
        "elements": [
            el("g", &[], Vec::new(), None),
            el("g", &[("class", json!("nodes"))], nodes, None),
            el("g", &[("class", json!("node-labels")), ("font-size", json!("14"))], label_kids, None),
            el("g", &[("class", json!("links")), ("fill", json!("none"))], links, None),
        ],
    })
}

const FONT: &str = "\"Recursive Variable\", arial, sans-serif";

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/sankey");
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
        let config: SankeyConfig = config_json
            .get("sankey")
            .map(|g| serde_json::from_value(g.clone()).expect("sankey config"))
            .unwrap_or_default();
        let fixture = root().join(format!("v12/sankey/{name}.json"));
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
                    let laid = layout_sankey(m, &config, &TableMeasurer, FONT);
                    let v12_nan = layout["viewBox"]
                        .as_str()
                        .is_some_and(|v| v.contains("NaN"));
                    match (laid, layout.get("error")) {
                        (Err(d), Some(_)) if d.code != "NODE_LIMIT" => {}
                        (Err(d), None) if d.code == "SANKEY_VALUE" && v12_nan => {}
                        (Err(d), _) => {
                            let _ = writeln!(out, "naiad layout fails: {d:?}");
                        }
                        // A config value v12 cannot draw with: naiad refuses it.
                        (Ok(_), Some(_)) if !config.refused.is_empty() => {}
                        (Ok(_), Some(e)) => {
                            let _ = writeln!(out, "v12 render fails ({e}), naiad lays out");
                        }
                        (Ok(laid), None) => {
                            diff("layout", layout, &layout_json(&laid, &config), &mut out);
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
