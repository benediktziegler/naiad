//! Checks the flowchart parser against upstream on the sources in
//! `conformance/parse/flowchart.json` (regenerate with `node conformance/tools/parse.mjs`):
//! the model and every diagnostic's code, severity and range.

use naiad_core::parser_kit::Utf16;
use naiad_core::yaml::YamlValue;
use naiad_flowchart::{FlowModel, LabelType, ParseOptions, parse};
use serde_json::{Map, Value, json};

fn label(t: LabelType) -> Value {
    json!(match t {
        LabelType::Text => "text",
        LabelType::String => "string",
        LabelType::Markdown => "markdown",
    })
}

fn yaml(v: &YamlValue) -> Value {
    match v {
        YamlValue::Null => Value::Null,
        YamlValue::Bool(b) => json!(b),
        YamlValue::Number(n) if n.is_finite() => json!(n),
        YamlValue::Number(_) => Value::Null,
        YamlValue::String(s) => json!(s),
        YamlValue::Seq(items) => Value::Array(items.iter().map(yaml).collect()),
        YamlValue::Map(m) => Value::Object(m.iter().map(|(k, v)| (k.clone(), yaml(v))).collect()),
    }
}

fn opt<T: serde::Serialize>(o: &mut Map<String, Value>, key: &str, v: &Option<T>) {
    if let Some(v) = v {
        o.insert(key.into(), json!(v));
    }
}

fn model(m: &FlowModel) -> Value {
    let vertices: Vec<Value> = m
        .vertices
        .iter()
        .map(|v| {
            let mut o = Map::new();
            o.insert("id".into(), json!(v.id));
            o.insert("ast".into(), json!(v.ast));
            o.insert("text".into(), json!(v.text));
            o.insert("labelType".into(), label(v.label_type()));
            o.insert("styles".into(), json!(v.styles));
            o.insert("classes".into(), json!(v.classes));
            o.insert("props".into(), json!(v.props));
            opt(&mut o, "type", &v.shape);
            opt(&mut o, "link", &v.link);
            opt(&mut o, "linkTarget", &v.link_target);
            opt(&mut o, "icon", &v.icon);
            opt(&mut o, "form", &v.form);
            opt(&mut o, "pos", &v.pos);
            opt(&mut o, "img", &v.img);
            opt(&mut o, "constraint", &v.constraint);
            opt(&mut o, "assetWidth", &v.asset_width);
            opt(&mut o, "assetHeight", &v.asset_height);
            if let Some(meta) = &v.metadata {
                o.insert("metadata".into(), yaml(&YamlValue::Map(meta.clone())));
            }
            Value::Object(o)
        })
        .collect();
    let edges: Vec<Value> = m
        .edges
        .iter()
        .map(|e| {
            let mut o = Map::new();
            o.insert("id".into(), json!(e.id));
            o.insert("ast".into(), json!(e.ast));
            o.insert("isUserDefinedId".into(), json!(e.is_user_defined_id));
            o.insert("start".into(), json!(e.start));
            o.insert("end".into(), json!(e.end));
            o.insert("type".into(), json!(e.arrow));
            o.insert("stroke".into(), json!(e.stroke));
            o.insert("text".into(), json!(e.text));
            o.insert("labelType".into(), label(e.label_type));
            o.insert("classes".into(), json!(e.classes));
            opt(&mut o, "length", &e.length);
            opt(&mut o, "interpolate", &e.interpolate);
            opt(&mut o, "style", &e.style);
            opt(&mut o, "animate", &e.animate);
            opt(&mut o, "animation", &e.animation);
            opt(&mut o, "step", &e.step);
            Value::Object(o)
        })
        .collect();
    let subgraphs: Vec<Value> = m
        .subgraphs
        .iter()
        .map(|s| {
            let mut o = Map::new();
            o.insert("id".into(), json!(s.id));
            o.insert("ast".into(), json!(s.ast));
            o.insert("title".into(), json!(s.title));
            o.insert("labelType".into(), label(s.label_type));
            o.insert("nodes".into(), json!(s.nodes));
            o.insert("classes".into(), json!(s.classes));
            opt(&mut o, "dir", &s.dir);
            if let Some(meta) = &s.metadata {
                o.insert("metadata".into(), yaml(&YamlValue::Map(meta.clone())));
            }
            Value::Object(o)
        })
        .collect();
    let mut o = Map::new();
    o.insert("direction".into(), json!(m.direction));
    o.insert("vertices".into(), Value::Array(vertices));
    o.insert("edges".into(), Value::Array(edges));
    o.insert(
        "classes".into(),
        Value::Array(
            m.classes
                .iter()
                .map(|c| json!({"id": c.id, "styles": c.styles, "textStyles": c.text_styles}))
                .collect(),
        ),
    );
    o.insert("subgraphs".into(), Value::Array(subgraphs));
    o.insert("tooltips".into(), json!(m.tooltips));
    o.insert(
        "links".into(),
        Value::Array(
            m.links
                .iter()
                .map(|l| {
                    let mut x = Map::new();
                    x.insert("id".into(), json!(l.id));
                    x.insert("url".into(), json!(l.url));
                    opt(&mut x, "target", &l.target);
                    Value::Object(x)
                })
                .collect(),
        ),
    );
    o.insert(
        "callbacks".into(),
        Value::Array(
            m.callbacks
                .iter()
                .map(|c| {
                    let mut x = Map::new();
                    x.insert("id".into(), json!(c.id));
                    x.insert("name".into(), json!(c.name));
                    opt(&mut x, "args", &c.args);
                    Value::Object(x)
                })
                .collect(),
        ),
    );
    o.insert("accTitle".into(), json!(m.acc_title));
    o.insert("accDescr".into(), json!(m.acc_descr));
    opt(&mut o, "defaultInterpolate", &m.default_interpolate);
    opt(&mut o, "defaultStyle", &m.default_style);
    Value::Object(o)
}

/// JSON equality with numbers compared as f64 (1 and 1.0 are equal).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

fn first_diff(a: &Value, b: &Value, path: &str) -> String {
    match (a, b) {
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                if !same(p, q) {
                    return first_diff(p, q, &format!("{path}[{i}]"));
                }
            }
            String::new()
        }
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys()) {
                let (p, q) = (
                    x.get(k).unwrap_or(&Value::Null),
                    y.get(k).unwrap_or(&Value::Null),
                );
                if !same(p, q) || x.contains_key(k) != y.contains_key(k) {
                    return first_diff(p, q, &format!("{path}.{k}"));
                }
            }
            String::new()
        }
        _ => format!("{path}: ours {a} vs {b}"),
    }
}

#[test]
fn matches_upstream() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../conformance/parse/flowchart.json"
    );
    let cases: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("json");
    let only: Option<usize> = std::env::var("NAIAD_CASE")
        .ok()
        .and_then(|s| s.parse().ok());
    let mut failures = Vec::new();
    for (c, case) in cases.iter().enumerate() {
        if only.is_some_and(|o| o != c) {
            continue;
        }
        let src = case["src"].as_str().unwrap();
        let (m, diagnostics) = parse(src, None, &ParseOptions::default());
        let utf = Utf16::new(src);
        let ours: Vec<Value> = diagnostics
            .iter()
            .map(|d| {
                let sev = if d.severity == naiad_core::Severity::Error {
                    "error"
                } else {
                    "warning"
                };
                json!({"code": d.code, "severity": sev, "range": [d.range.start, d.range.end]})
            })
            .collect();
        let theirs: Vec<Value> = case["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| {
                let r = &d["range"];
                let (s, e) = (r[0].as_u64().unwrap() as usize, r[1].as_u64().unwrap() as usize);
                json!({"code": d["code"], "severity": d["severity"], "range": [utf.byte(s), utf.byte(e)]})
            })
            .collect();
        let mine = model(&m);
        if !same(&mine, &case["model"]) {
            failures.push(format!(
                "case {c}: model {}",
                first_diff(&mine, &case["model"], "")
            ));
        } else if ours != theirs {
            failures.push(format!(
                "case {c}: diagnostics {}",
                first_diff(&Value::Array(ours), &Value::Array(theirs), "")
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        cases.len(),
        failures[..failures.len().min(if only.is_some() { 1 } else { 200 })].join("\n")
    );
}

#[test]
fn serializes_subgraph_metadata() {
    let src = "flowchart TD\n  subgraph S\n    a\n  end\n  S@{ view: collapsed, n: 2 }";
    let (model, _) = naiad_flowchart::parse(src, None, &naiad_flowchart::ParseOptions::default());
    let json = serde_json::to_value(&model).unwrap();
    assert_eq!(
        json["subgraphs"][0]["metadata"],
        serde_json::json!({"view": "collapsed", "n": 2.0})
    );
}
