//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/xychart/` is
//! parsed and laid out, and compared with what v12 produced for it
//! (`conformance/experimental/v12/xychart/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`).
//!
//! The layout is compared as v12's SVG elements: the test writes naiad's layout in the shape
//! of v12's document (`tools/geometry/xychart.mjs`), with v12's classes, and compares the
//! attributes; numbers in them with a tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_core::jsnum::to_string as js;
use naiad_core::text::TableMeasurer;
use naiad_xychart::{
    Axis, Fonts, HPos, Node, Orientation, PALETTE, PlotKind, VPos, XyChartConfig, XyChartLayout,
    XyChartModel, layout_xychart, parse,
};
use serde_json::{Map, Value, json};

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

/// A number as `tools/models/xychart.mjs` writes it: finite ones as numbers, others as text.
fn num(v: f64) -> Value {
    if v.is_finite() {
        json!(v)
    } else {
        json!(js(v))
    }
}

fn axis_json(a: &Axis) -> Value {
    match a {
        Axis::Band { title, categories } => {
            json!({ "type": "band", "title": title, "categories": categories })
        }
        Axis::Linear { title, min, max } => {
            json!({ "type": "linear", "title": title, "min": num(*min), "max": num(*max) })
        }
    }
}

/// The parse model in the shape of `tools/models/xychart.mjs`.
fn model_json(m: &XyChartModel) -> Value {
    json!({
        "title": m.title,
        "accTitle": m.acc_title,
        "accDescr": m.acc_descr,
        "orientation": match m.orientation {
            Orientation::Vertical => "vertical",
            Orientation::Horizontal => "horizontal",
        },
        "xAxis": axis_json(&m.x_axis),
        "yAxis": axis_json(&m.y_axis),
        "plots": m.plots.iter().map(|p| json!({
            "type": match p.kind { PlotKind::Line => "line", PlotKind::Bar => "bar" },
            "title": p.title,
            "color": PALETTE[p.color],
            "data": p.data.iter().map(|(x, y)| json!([x, y.map_or(Value::Null, num)])).collect::<Vec<_>>(),
            "pointLabels": p.point_labels,
        })).collect::<Vec<_>>(),
    })
}

/// An element: tag, attributes, then children or text.
fn el(tag: &str, attrs: &[(&str, String)], children: Vec<Value>, text: Option<&str>) -> Value {
    let mut o = Map::new();
    o.insert("tag".into(), json!(tag));
    for (k, v) in attrs {
        o.insert((*k).into(), json!(v));
    }
    if !children.is_empty() {
        o.insert("children".into(), Value::Array(children));
    } else if let Some(t) = text {
        o.insert("text".into(), json!(t));
    }
    Value::Object(o)
}

fn node_json(n: &Node) -> Value {
    let undef = |v: Option<f64>| v.map_or_else(|| "undefined".to_owned(), js);
    match n {
        Node::Group { class, children } => el(
            "g",
            &[("class", class.clone())],
            children.iter().map(node_json).collect(),
            None,
        ),
        Node::Rect(r) => {
            let mut a = Vec::new();
            if let Some(x) = r.x {
                a.push(("x", js(x)));
            }
            if let Some(y) = r.y {
                a.push(("y", js(y)));
            }
            a.push(("width", js(r.width)));
            a.push(("height", js(r.height)));
            a.push(("stroke-width", "0".to_owned()));
            el("rect", &a, Vec::new(), None)
        }
        Node::Path(p) => el(
            "path",
            &[("d", p.d.clone()), ("stroke-width", js(p.stroke_width))],
            Vec::new(),
            None,
        ),
        Node::Text(t) => el(
            "text",
            &[
                ("x", "0".to_owned()),
                ("y", "0".to_owned()),
                (
                    "transform",
                    format!(
                        "translate({}, {}) rotate({})",
                        undef(t.x),
                        undef(t.y),
                        js(if t.rotation.is_nan() { 0.0 } else { t.rotation })
                    ),
                ),
                (
                    "text-anchor",
                    match t.horizontal {
                        HPos::Left => "start",
                        HPos::Center => "middle",
                        HPos::Right => "end",
                    }
                    .to_owned(),
                ),
                (
                    "dominant-baseline",
                    match t.vertical {
                        VPos::Top => "text-before-edge",
                        VPos::Middle => "middle",
                    }
                    .to_owned(),
                ),
                ("font-size", js(t.font_size)),
            ],
            Vec::new(),
            Some(&t.text),
        ),
        Node::DataLabel(l) => el(
            "text",
            &[
                ("x", js(l.x)),
                ("y", js(l.y)),
                ("text-anchor", l.anchor.to_owned()),
                ("dominant-baseline", l.baseline.to_owned()),
                ("font-size", format!("{}px", js(l.font_size))),
            ],
            Vec::new(),
            Some(&l.text),
        ),
    }
}

/// The layout in the shape of `tools/geometry/xychart.mjs`. v12 always sets `max-width`.
fn layout_json(l: &XyChartLayout) -> Value {
    let mut main = vec![el(
        "rect",
        &[
            ("class", "background".to_owned()),
            ("width", js(l.width)),
            ("height", js(l.height)),
        ],
        Vec::new(),
        None,
    )];
    main.extend(l.nodes.iter().map(node_json));
    json!({
        "viewBox": format!("0 0 {} {}", js(l.width), js(l.height)),
        "maxWidth": js(l.width),
        "elements": [el("g", &[("class", "main".to_owned())], main, None)],
    })
}

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/xychart");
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
        let config: XyChartConfig = config_json
            .get("xyChart")
            .map(|g| serde_json::from_value(g.clone()).expect("xyChart config"))
            .unwrap_or_default();
        let fixture = root().join(format!("v12/xychart/{name}.json"));
        let want: Value = serde_json::from_str(
            &std::fs::read_to_string(&fixture)
                .unwrap_or_else(|_| panic!("{} (run the generator)", fixture.display())),
        )
        .expect("fixture json");

        let (model, diagnostics) = parse(&src, None, &config);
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
                    let fonts = Fonts {
                        measurer: &TableMeasurer,
                        family: FONT,
                    };
                    match (layout_xychart(m, &config, &fonts), layout.get("error")) {
                        (Err(_), Some(_)) => {}
                        (Err(d), None) => {
                            let _ = writeln!(out, "naiad layout fails: {d:?}");
                        }
                        (Ok(_), Some(e)) => {
                            let _ = writeln!(out, "v12 render fails ({e}), naiad lays out");
                        }
                        (Ok(laid), None) => {
                            diff("layout", layout, &layout_json(&laid), &mut out);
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
