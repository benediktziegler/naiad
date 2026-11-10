//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/treeView/` is
//! parsed and laid out, and compared with what v12 produced for it
//! (`conformance/experimental/v12/treeView/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`): the DB's tree (`tools/models/treeView.mjs`)
//! and the rows and lines of v12's SVG (`tools/geometry/treeView.mjs`), numbers with a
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
use naiad_core::v12::display_entities;
use naiad_treeview::{TreeViewConfig, TreeViewLayout, TreeViewModel, layout_tree, parse};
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

fn node_json(m: &TreeViewModel, i: usize) -> Value {
    let n = &m.nodes[i];
    json!({
        "level": n.level,
        "name": n.name,
        "nodeType": if n.directory { "directory" } else { "file" },
        "cssClass": n.css_class,
        "icon": n.icon,
        "description": n.description,
        "children": n.children.iter().map(|&c| node_json(m, c)).collect::<Vec<_>>(),
    })
}

fn model_json(m: &TreeViewModel) -> Value {
    json!({
        "title": m.title,
        "accTitle": m.acc_title,
        "accDescr": m.acc_descr,
        "root": node_json(m, 0),
    })
}

fn layout_json(l: &TreeViewLayout, m: &TreeViewModel, config: &TreeViewConfig) -> Value {
    let rows: Vec<Value> = l
        .rows
        .iter()
        .map(|r| {
            let n = &m.nodes[r.node];
            json!({
                "label": {
                    "text": display_entities(&n.name),
                    "class": r.class,
                    "x": r.x,
                    "y": r.y,
                },
                "icon": r.icon.as_ref().map(|(_, x, y)| format!("translate({x}, {y})")),
                "highlight": r.highlight.map(|h| json!([h[0], h[1], h[2], h[3], 3])),
                "description": r.description_x.map(|x| json!({
                    "text": n.description.as_deref().map(display_entities),
                    "x": x,
                    "y": r.y,
                })),
            })
        })
        .collect();
    let lt = config.line_thickness;
    let lines: Vec<Value> = l
        .lines
        .iter()
        .map(|s| json!([s.x1, s.y1, s.x2, s.y2, lt]))
        .collect();
    json!({
        "viewBox": format!("-{} 0 {} {}", lt / 2.0, l.width, l.height),
        "rows": rows,
        "lines": lines,
    })
}

/// The case's render config (its `.json`) with the source's front matter and directives
/// merged over it, as the facade merges them.
fn config(path: &Path, src: &str) -> Map<String, Value> {
    let mut merged = std::fs::read_to_string(path.with_extension("json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let pre = preprocess(src);
    let text = resolve_text(&text_config(&pre, Some("treeView")), &mut Vec::new());
    merge(&mut merged, &text);
    merged
}

const FONT: &str = "\"Recursive Variable\", arial, sans-serif";

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/treeView");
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
        let config: TreeViewConfig = config(path, &src)
            .get("treeView")
            .map(|g| serde_json::from_value(g.clone()).expect("treeView config"))
            .unwrap_or_default();
        let fixture = root().join(format!("v12/treeView/{name}.json"));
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
                        let laid = layout_tree(m, &config, &TableMeasurer, FONT);
                        diff("layout", layout, &layout_json(&laid, m, &config), &mut out);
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
