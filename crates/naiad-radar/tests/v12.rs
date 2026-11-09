//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/radar/` is
//! parsed and laid out, and compared with what v12 produced for it
//! (`conformance/experimental/v12/radar/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`).
//!
//! The layout is compared as v12's SVG elements: the test writes naiad's layout in the shape
//! of v12's document (`tools/geometry/radar.mjs`), with v12's classes, and compares the
//! attributes; numbers in them with a tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_core::jsnum::to_string as js;
use naiad_radar::{
    Graticule, RadarConfig, RadarLayout, RadarModel, Ring, Shape, layout_radar, parse, point_list,
    round_path,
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

/// A number as `tools/models/radar.mjs` writes it: finite ones as numbers, others as text.
fn num(v: f64) -> Value {
    if v.is_finite() {
        json!(v)
    } else {
        json!(js(v))
    }
}

/// The parse model in the shape of `tools/models/radar.mjs`.
fn model_json(m: &RadarModel) -> Value {
    let o = &m.options;
    json!({
        "title": m.title,
        "accTitle": m.acc_title,
        "accDescr": m.acc_descr,
        "axes": m.axes.iter().map(|a| json!({"name": a.name, "label": a.label})).collect::<Vec<_>>(),
        "curves": m.curves.iter().map(|c| json!({
            "name": c.name,
            "label": c.label,
            "entries": c.entries.iter().map(|v| num(*v)).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "options": {
            "showLegend": o.show_legend,
            "ticks": num(o.ticks),
            "max": o.max.map_or(Value::Null, num),
            "min": num(o.min),
            "graticule": match o.graticule {
                Graticule::Circle => "circle",
                Graticule::Polygon => "polygon",
            },
        },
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

/// The layout in the shape of `tools/geometry/radar.mjs`.
fn layout_json(l: &RadarLayout, title: &str, config: &RadarConfig) -> Value {
    let mut kids = Vec::new();
    for r in &l.rings {
        kids.push(match r {
            Ring::Circle(r) => el(
                "circle",
                &[("class", "radarGraticule".into()), ("r", js(*r))],
                Vec::new(),
                None,
            ),
            Ring::Polygon(p) => el(
                "polygon",
                &[
                    ("class", "radarGraticule".into()),
                    ("points", point_list(p, &js)),
                ],
                Vec::new(),
                None,
            ),
        });
    }
    for a in &l.axes {
        kids.push(el(
            "line",
            &[
                ("class", "radarAxisLine".into()),
                ("x1", "0".into()),
                ("y1", "0".into()),
                ("x2", js(a.end.0)),
                ("y2", js(a.end.1)),
            ],
            Vec::new(),
            None,
        ));
        kids.push(el(
            "text",
            &[
                ("class", "radarAxisLabel".into()),
                ("x", js(a.label_at.0)),
                ("y", js(a.label_at.1)),
                ("text-anchor", a.anchor.into()),
                ("dominant-baseline", a.baseline.into()),
            ],
            Vec::new(),
            Some(&a.label),
        ));
    }
    for c in &l.curves {
        let class = format!("radarCurve-{}", c.index);
        kids.push(match &c.shape {
            Shape::Path(p) => el(
                "path",
                &[
                    ("class", class),
                    ("d", round_path(p, config.curve_tension, &js)),
                ],
                Vec::new(),
                None,
            ),
            Shape::Polygon(p) => el(
                "polygon",
                &[("class", class), ("points", point_list(p, &js))],
                Vec::new(),
                None,
            ),
        });
    }
    for item in &l.legend {
        kids.push(el(
            "g",
            &[(
                "transform",
                format!("translate({}, {})", js(item.at.0), js(item.at.1)),
            )],
            vec![
                el(
                    "rect",
                    &[
                        ("class", format!("radarLegendBox-{}", item.index)),
                        ("width", "12".into()),
                        ("height", "12".into()),
                    ],
                    Vec::new(),
                    None,
                ),
                el(
                    "text",
                    &[
                        ("class", "radarLegendText".into()),
                        ("x", "16".into()),
                        ("y", "0".into()),
                    ],
                    Vec::new(),
                    Some(&item.label),
                ),
            ],
            None,
        ));
    }
    kids.push(el(
        "text",
        &[
            ("class", "radarTitle".into()),
            ("x", js(l.title_at.0)),
            ("y", js(l.title_at.1)),
        ],
        Vec::new(),
        Some(title),
    ));
    let (w, h) = (js(l.width), js(l.height));
    json!({
        "viewBox": format!("0 0 {w} {h}"),
        "maxWidth": if config.use_max_width { json!(w) } else { Value::Null },
        "width": if config.use_max_width { json!("100%") } else { json!(w) },
        "height": if config.use_max_width { Value::Null } else { json!(h) },
        "elements": [el(
            "g",
            &[("transform", format!("translate({}, {})", js(l.center.0), js(l.center.1)))],
            kids,
            None,
        )],
    })
}

/// v12's layout without the curves whose points are `NaN` (they draw nothing; naiad leaves
/// them out).
fn without_nan_curves(layout: &Value) -> Value {
    let mut layout = layout.clone();
    if let Some(kids) = layout
        .pointer_mut("/elements/0/children")
        .and_then(Value::as_array_mut)
    {
        kids.retain(|k| {
            let shape = k.get("d").or_else(|| k.get("points"));
            let curve = k["class"]
                .as_str()
                .is_some_and(|c| c.starts_with("radarCurve-"));
            !(curve
                && shape
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.contains("NaN")))
        });
    }
    layout
}

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/radar");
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
        let config: RadarConfig = config_json
            .get("radar")
            .map(|g| serde_json::from_value(g.clone()).expect("radar config"))
            .unwrap_or_default();
        let fixture = root().join(format!("v12/radar/{name}.json"));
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
                    if let Some(e) = layout.get("error") {
                        let _ = writeln!(out, "v12 render fails ({e}), naiad lays out");
                    } else {
                        let laid = layout_radar(m, &config);
                        let layout = &without_nan_curves(layout);
                        diff(
                            "layout",
                            layout,
                            &layout_json(&laid, &m.title, &config),
                            &mut out,
                        );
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
