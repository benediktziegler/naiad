//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/ishikawa/` is
//! parsed, rendered, and compared with what v12 produced for it
//! (`conformance/experimental/v12/ishikawa/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`): v12's DB, and the elements of its SVG
//! (`tools/geometry/ishikawa.mjs`), which the test reads back from naiad's SVG the same way:
//! every drawn element with its geometry attributes, not its colours. Numbers compare with a
//! tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_core::config::{merge, resolve_text, text_config};
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_ishikawa::{IshikawaConfig, IshikawaModel, parse, render_preprocessed};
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

/// The attributes `tools/geometry/ishikawa.mjs` keeps.
const KEEP: [&str; 13] = [
    "class",
    "x",
    "y",
    "width",
    "height",
    "x1",
    "y1",
    "x2",
    "y2",
    "d",
    "transform",
    "dy",
    "text-anchor",
];

/// What the geometry module skips.
const SKIP: [&str; 8] = [
    "style",
    "defs",
    "title",
    "desc",
    "script",
    "marker",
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
    if e.attrs.iter().any(|(n, _)| n == "marker-start") {
        out.insert("marker".into(), json!(true));
    }
    let kids: Vec<Value> = e.children.iter().filter(|c| drawn(c)).map(node).collect();
    if !kids.is_empty() {
        out.insert("children".into(), Value::Array(kids));
    } else if e.tag == "text" || e.tag == "tspan" {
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

fn model_json(m: &IshikawaModel) -> Value {
    fn tree(m: &IshikawaModel, i: usize) -> Value {
        json!({
            "text": m.nodes[i].text,
            "children": m.nodes[i].children.iter().map(|&c| tree(m, c)).collect::<Vec<_>>(),
        })
    }
    json!({ "root": if m.nodes.is_empty() { Value::Null } else { tree(m, 0) } })
}

/// The case's render config (its `.json`) with the source's front matter and directives
/// merged over it, as the facade merges them: the `ishikawa` section with the root
/// `fontSize`, and the theme.
fn config(path: &Path, src: &str) -> (IshikawaConfig, ThemeConfig) {
    let mut merged = std::fs::read_to_string(path.with_extension("json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let pre = preprocess(src);
    let text = resolve_text(&text_config(&pre, Some("ishikawa")), &mut Vec::new());
    merge(&mut merged, &text);
    let mut config: IshikawaConfig = merged
        .get("ishikawa")
        .map(|g| serde_json::from_value(g.clone()).expect("ishikawa config"))
        .unwrap_or_default();
    if let Some(size) = merged.get("fontSize").and_then(Value::as_f64) {
        config.font_size = size;
    }
    let theme = ThemeConfig {
        theme: merged
            .get("theme")
            .and_then(Value::as_str)
            .map(str::to_owned),
        variables: merged
            .get("themeVariables")
            .and_then(Value::as_object)
            .cloned(),
        ..ThemeConfig::default()
    };
    (config, theme)
}

/// v12 anchors the head label in its style sheet, over its `start` attribute; naiad writes
/// the anchor the style sheet gives it.
fn styled_anchors(v: &mut Value) {
    match v {
        Value::Object(o) => {
            if o.get("class").and_then(Value::as_str) == Some("ishikawa-head-label") {
                o.insert("text-anchor".into(), json!("middle"));
            }
            o.values_mut().for_each(styled_anchors);
        }
        Value::Array(a) => a.iter_mut().for_each(styled_anchors),
        _ => {}
    }
}

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/ishikawa");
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
            &std::fs::read_to_string(root().join("v12/ishikawa").join(format!("{name}.json")))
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
        let (config, theme) = config(path, &src);
        match render_preprocessed(
            &src,
            &preprocess(&src),
            &config,
            &theme,
            &TableMeasurer,
            "naiad",
        ) {
            Ok(r) => {
                let mut want = want["layout"].clone();
                styled_anchors(&mut want);
                let mut got = geometry(&r.svg);
                if want["viewBox"].is_null() {
                    // v12 draws nothing, and writes no viewBox, without a root.
                    got["viewBox"] = Value::Null;
                    got["maxWidth"] = Value::Null;
                }
                diff("layout", &want, &got, &mut out);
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
