//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/wardley/` is
//! parsed, rendered, and compared with what v12 produced for it
//! (`conformance/experimental/v12/wardley/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`): v12's DB, and the elements of its SVG
//! (`tools/geometry/wardley.mjs`), which the test reads back from naiad's SVG the same way:
//! every drawn element with its geometry attributes, not its colours. Numbers compare with a
//! tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_core::text::TableMeasurer;
use naiad_wardley::{Placed, WardleyConfig, WardleyModel, parse, render_svg};
use serde_json::{Map, Value, json};

fn root() -> PathBuf {
    std::env::var_os("NAIAD_EXPERIMENTAL_ROOT").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/experimental"),
        PathBuf::from,
    )
}

const TOLERANCE: f64 = 1e-6;

fn close(a: f64, b: f64) -> bool {
    // naiad's writer rounds numbers to two decimals.
    (a - b).abs() <= TOLERANCE * a.abs().max(b.abs()).max(1.0) + 0.005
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

/// The attributes `tools/geometry/wardley.mjs` keeps.
const KEEP: [&str; 31] = [
    "class",
    "x",
    "y",
    "x1",
    "y1",
    "x2",
    "y2",
    "cx",
    "cy",
    "r",
    "width",
    "height",
    "rx",
    "ry",
    "d",
    "transform",
    "text-anchor",
    "dominant-baseline",
    "font-size",
    "font-weight",
    "stroke-width",
    "stroke-dasharray",
    "opacity",
    "marker-start",
    "marker-end",
    "viewBox",
    "refX",
    "refY",
    "markerWidth",
    "markerHeight",
    "orient",
];

/// What the geometry module skips.
const SKIP: [&str; 6] = [
    "style",
    "title",
    "desc",
    "script",
    "filter",
    "linearGradient",
];

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// An element of naiad's SVG: tag, attributes, children and text.
struct El {
    tag: String,
    attrs: Vec<(String, String)>,
    children: Vec<El>,
    text: String,
}

/// Reads the SVG naiad's writer produces (no comments, no CDATA, attributes in double quotes).
fn read(svg: &str) -> El {
    let mut stack = vec![El {
        tag: String::new(),
        attrs: Vec::new(),
        children: Vec::new(),
        text: String::new(),
    }];
    let mut rest = svg;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("</") {
            let end = after.find('>').expect("close");
            rest = &after[end + 1..];
            let el = stack.pop().expect("open element");
            stack.last_mut().expect("parent").children.push(el);
        } else if let Some(after) = rest.strip_prefix('<') {
            let end = after.find('>').expect("tag end");
            let inner = &after[..end];
            rest = &after[end + 1..];
            let selfclosing = inner.ends_with('/');
            let inner = inner.trim_end_matches('/');
            let (tag, mut a) = inner.split_once(' ').unwrap_or((inner, ""));
            let mut attrs = Vec::new();
            while let Some(eq) = a.find("=\"") {
                let name = a[..eq].trim().to_owned();
                let close = eq + 2 + a[eq + 2..].find('"').expect("quote");
                attrs.push((name, unescape(&a[eq + 2..close])));
                a = &a[close + 1..];
            }
            let el = El {
                tag: tag.to_owned(),
                attrs,
                children: Vec::new(),
                text: String::new(),
            };
            if selfclosing {
                stack.last_mut().expect("parent").children.push(el);
            } else {
                stack.push(el);
            }
        } else {
            let end = rest.find('<').unwrap_or(rest.len());
            stack
                .last_mut()
                .expect("element")
                .text
                .push_str(&unescape(&rest[..end]));
            rest = &rest[end..];
        }
    }
    stack.pop().expect("document").children.pop().expect("svg")
}

fn drawn(e: &El) -> bool {
    !SKIP.contains(&e.tag.as_str()) && !(e.tag == "g" && e.children.is_empty())
}

fn node(e: &El) -> Value {
    let mut out = Map::new();
    out.insert("tag".into(), json!(e.tag));
    for k in KEEP {
        if let Some((_, v)) = e.attrs.iter().find(|(n, _)| n == k) {
            out.insert(k.into(), json!(v));
        }
    }
    let kids: Vec<Value> = e.children.iter().filter(|c| drawn(c)).map(node).collect();
    if !kids.is_empty() {
        out.insert("children".into(), Value::Array(kids));
    } else if e.tag == "text" {
        out.insert("text".into(), json!(e.text));
    }
    Value::Object(out)
}

fn geometry(svg: &str) -> Value {
    let root = read(svg);
    let attr = |k: &str| {
        root.attrs
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
    };
    let max_width = attr("style").and_then(|s| {
        s.split(';')
            .find_map(|p| p.trim().strip_prefix("max-width:"))
            .and_then(|v| v.trim().strip_suffix("px"))
            .map(str::to_owned)
    });
    json!({
        "viewBox": attr("viewBox"),
        "maxWidth": max_width,
        "width": attr("width"),
        "height": attr("height"),
        "elements": root.children.iter().filter(|c| drawn(c)).map(node).collect::<Vec<_>>(),
    })
}

fn opt_num(v: Option<f64>) -> Value {
    v.map_or(Value::Null, |x| json!(x))
}

fn placed(list: &[Placed]) -> Vec<Value> {
    list.iter()
        .map(|p| json!({"text": p.text, "x": p.x, "y": p.y}))
        .collect()
}

fn model_json(m: &WardleyModel) -> Value {
    let mut accelerators = placed(&m.accelerators);
    let mut deaccelerators = placed(&m.deaccelerators);
    // v12 names them `name`.
    for v in accelerators.iter_mut().chain(&mut deaccelerators) {
        let o = v.as_object_mut().expect("object");
        let t = o.shift_remove("text").expect("text");
        let (x, y) = (o.shift_remove("x"), o.shift_remove("y"));
        o.insert("name".into(), t);
        o.insert("x".into(), x.expect("x"));
        o.insert("y".into(), y.expect("y"));
    }
    json!({
        "title": m.title,
        "accTitle": m.acc_title,
        "accDescr": m.acc_descr,
        "nodes": m.nodes.iter().map(|n| json!({
            "id": n.id,
            "label": n.label,
            "x": n.x,
            "y": n.y,
            "className": n.class_name,
            "labelOffsetX": opt_num(n.label_offset_x),
            "labelOffsetY": opt_num(n.label_offset_y),
            "inPipeline": n.in_pipeline,
            "isPipelineParent": n.is_pipeline_parent,
            "inertia": n.inertia,
            "sourceStrategy": n.source_strategy.map(|s| s.as_str()),
        })).collect::<Vec<_>>(),
        "links": m.links.iter().map(|l| json!({
            "source": l.source,
            "target": l.target,
            "dashed": l.dashed,
            "label": l.label,
            "flow": l.flow.map(|f| f.as_str()),
        })).collect::<Vec<_>>(),
        "trends": m.trends.iter().map(|t| json!({
            "nodeId": t.node_id,
            "targetX": t.target_x,
            "targetY": t.target_y,
        })).collect::<Vec<_>>(),
        "pipelines": m.pipelines.iter().map(|p| json!({
            "nodeId": p.node_id,
            "componentIds": p.component_ids,
        })).collect::<Vec<_>>(),
        "annotations": m.annotations.iter().map(|a| json!({
            "number": a.number,
            "coordinates": a.coordinates.iter().map(|(x, y)| json!({"x": x, "y": y})).collect::<Vec<_>>(),
            "text": a.text,
        })).collect::<Vec<_>>(),
        "notes": placed(&m.notes),
        "accelerators": accelerators,
        "deaccelerators": deaccelerators,
        "annotationsBox": m.annotations_box.map(|(x, y)| json!({"x": x, "y": y})),
        "stages": m.stages,
        "stageBoundaries": m.stage_boundaries,
        "size": m.size.map(|(w, h)| json!({"width": w, "height": h})),
    })
}

/// Where naiad's SVG differs from v12's on purpose: v12 writes `NaN` coordinates for a link
/// between two nodes at the same place (naiad draws nothing), and its style sheet dashes links
/// `4 4` over the `6 6` its renderer writes (naiad writes what the style sheet shows).
fn expected_layout(v: &mut Value) {
    match v {
        Value::Object(o) => {
            if o.get("class")
                .and_then(Value::as_str)
                .is_some_and(|c| c.contains("wardley-link--dashed"))
            {
                o.insert("stroke-dasharray".into(), json!("4 4"));
            }
            for v in o.values_mut() {
                expected_layout(v);
            }
            if let Some(Value::Array(kids)) = o.get_mut("children") {
                kids.retain(|k| {
                    let Some(k) = k.as_object() else { return true };
                    let nan = k.values().any(|v| v.as_str() == Some("NaN"));
                    let empty_g = k.get("tag").and_then(Value::as_str) == Some("g")
                        && k.get("children")
                            .and_then(Value::as_array)
                            .is_some_and(Vec::is_empty);
                    !nan && !empty_g
                });
            }
        }
        Value::Array(a) => a.iter_mut().for_each(expected_layout),
        _ => {}
    }
}

/// The case's render config (its `.json`). v12 drops front matter and directive config for
/// wardley maps (its config schema has no `wardley-beta` section, so `sanitizeDirective`
/// deletes it), so the source's config is not merged here; naiad's facade applies it, as
/// v13's schema has the section.
fn config(path: &Path) -> WardleyConfig {
    std::fs::read_to_string(path.with_extension("json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("wardley-beta").cloned())
        .map(|g| serde_json::from_value(g).expect("wardley config"))
        .unwrap_or_default()
}

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/wardley");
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
        let want: Value = serde_json::from_str(
            &std::fs::read_to_string(root().join("v12/wardley").join(format!("{name}.json")))
                .expect("fixture"),
        )
        .expect("fixture json");
        let (model, diagnostics) = parse(&src, None);
        if want["parse"].get("error").is_some() {
            if model.is_some() {
                let _ = writeln!(failures, "--- {name}: v12 fails, naiad parses");
            }
            continue;
        }
        let Some(model) = model else {
            let _ = writeln!(failures, "--- {name}: naiad fails: {diagnostics:?}");
            continue;
        };
        let mut out = String::new();
        diff("parse", &want["parse"], &model_json(&model), &mut out);
        let config = config(path);
        match render_svg(&src, &config, &TableMeasurer, "naiad") {
            Ok(svg) => {
                let mut layout = want["layout"].clone();
                expected_layout(&mut layout);
                diff("layout", &layout, &geometry(&svg), &mut out);
            }
            Err(e) => {
                let _ = writeln!(out, "render failed: {e:?}");
            }
        }
        if !out.is_empty() {
            let _ = write!(failures, "--- {name}\n{out}");
        }
    }
    assert!(failures.is_empty(), "{failures}");
}
