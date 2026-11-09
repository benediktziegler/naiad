//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/block/` is
//! parsed and laid out, and compared with what v12 produced for it
//! (`conformance/experimental/v12/block/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`).
//!
//! The layout is compared as v12's SVG elements: the test writes naiad's layout in the shape
//! of v12's document (`tools/geometry/block.mjs`) and compares the attributes; numbers in
//! them with a tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_block::{BlockConfig, BlockLayout, BlockModel, Draw, layout_block, parse};
use naiad_core::jsnum::to_string as js;
use naiad_core::text::TableMeasurer;
use serde_json::{Map, Value, json};

const UNDEFINED: &str = "\u{0}undefined";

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

/// A number as `tools/models/block.mjs` writes it: finite ones as numbers, others as text.
fn num(v: f64) -> Value {
    if v.is_finite() {
        json!(v)
    } else {
        json!(js(v))
    }
}

const FONT: &str = "\"Recursive Variable\", arial, sans-serif";

/// An id as the readers write it: v12's `undefined` as `null`.
fn id(s: &str) -> Value {
    if s == UNDEFINED {
        Value::Null
    } else {
        json!(s)
    }
}

fn opt(v: Option<f64>) -> Value {
    v.map_or(Value::Null, num)
}

/// The parse model in the shape of `tools/models/block.mjs`.
fn model_json(m: &BlockModel) -> Value {
    fn tree(m: &BlockModel, o: usize) -> Value {
        let b = &m.objects[o];
        json!({
            "id": id(&b.id),
            "children": b.children.iter().map(|&c| tree(m, c)).collect::<Vec<_>>(),
        })
    }
    let blocks: Vec<Value> =
        m.db.iter()
            .map(|&(_, o)| &m.objects[o])
            .filter(|b| b.id != "root")
            .map(|b| {
                let mut o = Map::new();
                o.insert("id".into(), id(&b.id));
                if !b.ty.is_empty() {
                    o.insert("type".into(), json!(b.ty));
                }
                o.insert(
                    "label".into(),
                    b.label.as_deref().map_or(Value::Null, |l| json!(l)),
                );
                o.insert("widthInColumns".into(), opt(b.width_in_columns));
                o.insert("width".into(), opt(b.width));
                o.insert("columns".into(), opt(b.columns));
                o.insert("directions".into(), json!(b.directions));
                o.insert("styles".into(), json!(b.styles));
                o.insert("classes".into(), json!(b.classes));
                o.insert("colorIndex".into(), json!(b.color_index));
                Value::Object(o)
            })
            .collect();
    json!({
        "columns": opt(m.get("root").and_then(|r| m.objects[r].columns)),
        "tree": m.objects[BlockModel::ROOT].children.iter().map(|&c| tree(m, c)).collect::<Vec<_>>(),
        "blocks": blocks,
        "edges": m.edges.iter().map(|e| json!({
            "id": e.id,
            "start": id(&e.start),
            "end": id(&e.end),
            "label": e.label,
            "arrowTypeStart": e.arrow_type_start,
            "arrowTypeEnd": e.arrow_type_end,
            "thickness": e.thickness,
            "pattern": e.pattern,
        })).collect::<Vec<_>>(),
        "classes": m.classes.iter().map(|c| json!({
            "id": c.id,
            "styles": c.styles,
            "textStyles": c.text_styles,
        })).collect::<Vec<_>>(),
    })
}

fn translate(x: f64, y: f64) -> Value {
    json!(format!("translate({}, {})", js(x), js(y)))
}

fn label_json(at: (f64, f64), w: f64, h: f64) -> Value {
    json!({ "transform": translate(at.0, at.1), "width": num(w), "height": num(h) })
}

fn marker(kind: &str, end: &str) -> Value {
    let name = match kind {
        "arrow_point" => "point",
        "arrow_circle" => "circle",
        "arrow_cross" => "cross",
        _ => return Value::Null,
    };
    json!(format!("url(#naiad_block-{name}{end})"))
}

/// The layout in the shape of `tools/geometry/block.mjs`.
fn layout_json(m: &BlockModel, l: &BlockLayout, config: &BlockConfig) -> Value {
    let nodes: Vec<Value> = l
        .nodes
        .iter()
        .map(|n| {
            let b = &m.objects[n.object];
            let composite = b.ty == "composite";
            let class = if composite {
                let rest = n.class.trim_start_matches("node ");
                format!("node {rest} {rest}")
            } else {
                n.class.clone()
            };
            let rough = matches!(b.ty.as_str(), "stadium" | "odd" | "rect_left_inv_arrow");
            let tag = if rough { "g" } else { match n.shape.draw {
                Draw::Rect { .. } => "rect",
                Draw::Polygon { .. } => "polygon",
                Draw::Circle { .. } => "circle",
                Draw::DoubleCircle { .. } => "g",
                Draw::Cylinder { .. } => "path",
            } };
            let bx = n.shape.shape_box().unwrap_or([0.0; 4]);
            json!({
                "id": if b.id == UNDEFINED { "undefined" } else { b.id.as_str() },
                "class": class,
                "colorId": if composite { b.color_index.map_or(Value::Null, |c| json!(format!("color-{c}"))) } else { Value::Null },
                "transform": translate(n.x, n.y),
                "shape": tag,
                "box": bx.iter().map(|&v| num(v)).collect::<Vec<_>>(),
                "label": label_json(n.shape.label_at, n.shape.label.width, n.shape.label.height),
            })
        })
        .collect();
    let edges: Vec<Value> = l
        .edges
        .iter()
        .map(|e| {
            let edge = &m.edges[e.edge];
            let thick = if edge.thickness == "thick" { "edge-thickness-thick" } else { "edge-thickness-normal" };
            let pattern = if edge.pattern == "dotted" { "edge-pattern-dotted" } else { "edge-pattern-solid" };
            let d = &e.d;
            json!({
                "id": edge.id,
                "class": format!("{thick} {pattern} {thick} {pattern} flowchart-link LS-a1 LE-b1"),
                "commands": d.chars().filter(|c| c.is_ascii_alphabetic()).collect::<String>(),
                "d": d.replace("NaN", ",#,").split(|c: char| c.is_ascii_alphabetic() || c == ',').filter(|s| !s.is_empty()).map(|s| if s == "#" { Value::Null } else { num(s.parse().unwrap_or(f64::NAN)) }).collect::<Vec<_>>(),
                "markerStart": marker(&edge.arrow_type_start, "Start"),
                "markerEnd": marker(&edge.arrow_type_end, "End"),
            })
        })
        .collect();
    let labels: Vec<Value> = l
        .edges
        .iter()
        .filter_map(|e| e.label.as_ref())
        .map(|lb| {
            json!({
                "transform": translate(lb.x, lb.y),
                "label": label_json((-lb.label.width / 2.0, -lb.label.height / 2.0), lb.label.width, lb.label.height),
            })
        })
        .collect();
    let vb = l.view_box;
    json!({
        "viewBox": format!("{} {} {} {}", js(vb[0]), js(vb[1]), js(vb[2]), js(vb[3])),
        "maxWidth": if config.use_max_width { json!(js(l.svg_width)) } else { Value::Null },
        "width": if config.use_max_width { json!("100%") } else { json!(js(l.svg_width)) },
        "height": if config.use_max_width { Value::Null } else { json!(js(l.svg_height)) },
        "nodes": nodes,
        "edges": edges,
        "edgeLabels": labels,
    })
}

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/block");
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
        let mut config: BlockConfig = config_json
            .get("block")
            .map(|g| serde_json::from_value(g.clone()).expect("block config"))
            .unwrap_or_default();
        config.curve = config_json
            .pointer("/flowchart/curve")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let fixture = root().join(format!("v12/block/{name}.json"));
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
                    let laid = layout_block(m, &config, &TableMeasurer, FONT, 5.0);
                    let v12_nan = layout.to_string().contains("NaN");
                    match (laid, layout.get("error")) {
                        (Err(d), Some(_)) if d.code != "BLOCK_LIMIT" => {}
                        (Err(d), None) if d.code == "BLOCK_LAYOUT" && v12_nan => {}
                        (Err(d), _) => {
                            let _ = writeln!(out, "naiad layout fails: {d:?}");
                        }
                        (Ok(_), _) if !config.refused.is_empty() => {}
                        (Ok(_), Some(e)) => {
                            let _ = writeln!(out, "v12 render fails ({e}), naiad lays out");
                        }
                        (Ok(laid), None) => {
                            diff("layout", layout, &layout_json(m, &laid, &config), &mut out);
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
