//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/c4/` is parsed
//! and laid out, and compared with what v12 produced for it
//! (`conformance/experimental/v12/c4/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`).
//!
//! The parse model is compared as v12's DB holds it (`tools/models/c4.mjs`), the layout as
//! v12's SVG elements: the test writes naiad's layout in the shape of v12's document
//! (`tools/geometry/c4.mjs`) and compares the attributes; numbers in them with a tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_core::jsnum::to_string as js;
use naiad_core::text::TableMeasurer;
use serde_json::{Map, Value, json};

const TOLERANCE: f64 = 1e-6;

fn root() -> PathBuf {
    std::env::var_os("NAIAD_EXPERIMENTAL_ROOT").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/experimental"),
        PathBuf::from,
    )
}

fn close(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= TOLERANCE * a.abs().max(b.abs()).max(1.0)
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

use naiad_c4::{
    Bag, C4Config, C4Layout, C4Model, Item, Outline, Prop, TextLine, Val, layout_c4, parse,
};
use naiad_core::config::{merge, resolve_text, text_config};
use naiad_core::preprocess::preprocess;
use naiad_core::v12::display_entities;

fn val_json(v: &Val) -> Value {
    match v {
        Val::Str(s) => json!(s),
        Val::Kv { key, value, .. } => {
            let mut o = Map::new();
            o.insert(key.clone(), json!(value));
            Value::Object(o)
        }
    }
}

fn bag_json(b: &Bag) -> Value {
    let mut o = Map::new();
    for (k, p) in &b.props {
        let v = match p {
            Prop::Null => Value::Null,
            Prop::Bool(x) => json!(x),
            Prop::Num(x) if x.is_finite() => json!(x),
            Prop::Num(x) => json!(js(*x)),
            Prop::Val(v) => val_json(v),
            Prop::Text(v) => json!({ "text": val_json(v) }),
        };
        o.insert(k.clone(), v);
    }
    Value::Object(o)
}

/// The parse model in the shape of `tools/models/c4.mjs`.
fn model_json(m: &C4Model) -> Value {
    json!({
        "c4Type": m.c4_type,
        "title": m.title,
        "accTitle": m.acc_title,
        "accDescr": m.acc_descr,
        "shapeInRow": m.shape_in_row,
        "boundaryInRow": m.boundary_in_row,
        "shapes": m.shapes.iter().map(bag_json).collect::<Vec<_>>(),
        "boundaries": m.boundaries.iter().map(bag_json).collect::<Vec<_>>(),
        "rels": m.rels.iter().map(bag_json).collect::<Vec<_>>(),
    })
}

fn j(v: f64) -> Value {
    json!(js(v))
}

fn obj(pairs: &[(&str, Value)]) -> Value {
    let mut o = Map::new();
    for (k, v) in pairs {
        o.insert((*k).into(), v.clone());
    }
    Value::Object(o)
}

fn text_json(t: &TextLine) -> Value {
    let mut pairs = vec![
        ("tag", json!("text")),
        ("x", j(t.x)),
        ("y", j(t.y)),
        ("fill", json!(t.fill)),
        ("dy", j(t.dy)),
        ("text", json!(display_entities(&t.text))),
    ];
    if t.italic {
        pairs.push(("font-style", json!("italic")));
    }
    obj(&pairs)
}

fn translate(x: f64, y: f64) -> Value {
    json!(format!("translate({}, {})", js(x), js(y)))
}

fn outline_json(o: &Outline) -> Value {
    match o {
        Outline::Person {
            x,
            y,
            width,
            height,
            r,
            cy,
            head,
        } => obj(&[
            ("tag", json!("g")),
            (
                "children",
                json!([
                    obj(&[
                        ("tag", json!("rect")),
                        ("x", j(*x)),
                        ("y", j(*y)),
                        ("width", j(*width)),
                        ("height", j(*height)),
                        ("rx", j(*r)),
                        ("ry", j(*r)),
                    ]),
                    obj(&[
                        ("tag", json!("circle")),
                        ("cx", j(0.0)),
                        ("cy", j(*cy)),
                        ("r", j(*head)),
                    ]),
                ]),
            ),
        ]),
        Outline::Rect {
            x,
            y,
            width,
            height,
        } => obj(&[
            ("tag", json!("rect")),
            ("x", j(*x)),
            ("y", j(*y)),
            ("width", j(*width)),
            ("height", j(*height)),
            ("rx", j(naiad_c4::RADIUS)),
            ("ry", j(naiad_c4::RADIUS)),
        ]),
        Outline::Cylinder { .. } | Outline::HCyl { .. } => {
            let (tx, ty) = o.at();
            obj(&[
                ("tag", json!("path")),
                (
                    "transform",
                    json!(format!("translate({}, {})", js(tx), js(ty))),
                ),
                ("d", json!(o.path(&js).unwrap_or_default())),
            ])
        }
        Outline::Frame { .. } => {
            let (tx, ty) = o.at();
            let points: Vec<String> = o
                .points()
                .unwrap_or_default()
                .iter()
                .map(|(x, y)| format!("{},{}", js(*x), js(*y)))
                .collect();
            obj(&[
                ("tag", json!("polygon")),
                ("points", json!(points.join(" "))),
                (
                    "transform",
                    json!(format!("translate({},{})", js(tx), js(ty))),
                ),
            ])
        }
    }
}

/// The layout in the shape of `tools/geometry/c4.mjs`.
fn layout_json(l: &C4Layout, config: &C4Config) -> Value {
    // v12's render starts the document with an empty group.
    let mut elements = vec![json!({"kind": "rels", "items": []})];
    for item in &l.items {
        match item {
            Item::Shape(d) => {
                let mut class = format!("node c4-shape c4-{}", d.ty);
                if d.ty.starts_with("external_") {
                    class.push_str(" c4-external");
                }
                let sections: Vec<Value> = d
                    .sections
                    .iter()
                    .map(|s| {
                        json!({
                            "class": s.class,
                            "transform": translate(s.at.0, s.at.1),
                            "lines": s.lines.iter().map(|l| l.join(" ")).collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                elements.push(json!({
                    "kind": "shape",
                    "transform": translate(d.center.0, d.center.1),
                    "class": class,
                    "id": format!("naiad-{}", d.alias),
                    "outline": [outline_json(&d.outline)],
                    "label": translate(d.label_at.0, d.label_at.1),
                    "sections": sections,
                }));
            }
            Item::Boundary(b) => {
                let mut rect = vec![
                    ("tag", json!("rect")),
                    ("x", j(b.x)),
                    ("y", j(b.y)),
                    ("width", j(b.width)),
                    ("height", j(b.height)),
                    ("rx", json!("2.5")),
                    ("ry", json!("2.5")),
                    ("fill", json!(b.fill)),
                    ("stroke", json!(b.stroke)),
                ];
                if b.dashed {
                    rect.push(("stroke-dasharray", json!("7.0,7.0")));
                }
                elements.push(json!({
                    "kind": "boundary",
                    "rect": obj(&rect),
                    "texts": b.texts.iter().map(text_json).collect::<Vec<_>>(),
                }));
            }
        }
    }
    let mut items = Vec::new();
    for r in &l.rels {
        let mut pairs = Vec::new();
        if r.straight {
            pairs.extend([
                ("tag", json!("line")),
                ("x1", j(r.start.0)),
                ("y1", j(r.start.1)),
                ("x2", j(r.end.0)),
                ("y2", j(r.end.1)),
            ]);
        } else {
            let c = r.control();
            let d = format!(
                "M{},{} Q{},{} {},{} ",
                js(r.start.0),
                js(r.start.1),
                js(c.0),
                js(c.1),
                js(r.end.0),
                js(r.end.1)
            );
            pairs.extend([
                ("tag", json!("path")),
                ("fill", json!("none")),
                ("d", json!(d)),
            ]);
        }
        pairs.push(("stroke", json!(r.stroke)));
        if r.arrow_end {
            pairs.push(("marker-end", json!("url(#naiad-arrowhead)")));
        }
        if r.arrow_start {
            pairs.push(("marker-start", json!("url(#naiad-arrowend)")));
        }
        items.push(obj(&pairs));
        items.extend(r.texts.iter().map(text_json));
    }
    elements.push(json!({"kind": "rels", "items": items}));
    if let Some((x, y, text)) = &l.title {
        elements.push(json!({"kind": "title", "tag": "text", "x": j(*x), "y": j(*y), "text": display_entities(text)}));
    }
    let [x, y, w, h] = l.view_box;
    json!({
        "viewBox": format!("{} -{} {} {}", js(x), js(-y), js(w), js(h)),
        "maxWidth": if config.use_max_width { json!(js(w)) } else { Value::Null },
        "width": if config.use_max_width { json!("100%") } else { json!(js(w)) },
        "height": if config.use_max_width { Value::Null } else { json!(js(h)) },
        "elements": elements,
    })
}

const FONT: &str = "\"Recursive Variable\", arial, sans-serif";

/// The case's config with the source's front matter and directives merged over it, and the
/// root `wrap`.
fn config_of(src: &str, case: &Value) -> (C4Config, Option<bool>) {
    let pre = preprocess(src);
    let mut merged = case.as_object().cloned().unwrap_or_default();
    let text = resolve_text(&text_config(&pre, Some("c4")), &mut Vec::new());
    merge(&mut merged, &text);
    let mut config: C4Config = merged
        .get("c4")
        .map(|g| serde_json::from_value(g.clone()).expect("c4 config"))
        .unwrap_or_default();
    let wrap = match merged.get("wrap") {
        Some(Value::Bool(b)) => Some(*b),
        _ => None,
    };
    config.root_wrap = wrap;
    (config, wrap)
}

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/c4");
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
        let (config, wrap) = config_of(&src, &config_json);
        let fixture = root().join(format!("v12/c4/{name}.json"));
        let want: Value = serde_json::from_str(
            &std::fs::read_to_string(&fixture)
                .unwrap_or_else(|_| panic!("{} (run the generator)", fixture.display())),
        )
        .expect("fixture json");

        let (model, diagnostics) = parse(&src, None, wrap);
        let failed = diagnostics
            .iter()
            .any(|d| d.severity == naiad_core::Severity::Error);
        let model = model.filter(|_| !failed);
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
                        layout_c4(m, &config, &TableMeasurer, FONT),
                        layout.get("error"),
                    ) {
                        (Err(_), Some(_)) => {}
                        (Err(d), None) => {
                            let _ = writeln!(out, "naiad layout fails: {d:?}");
                        }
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
