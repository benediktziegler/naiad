//! Checks the kanban parser against upstream on the sources in
//! `conformance/parse/kanban.json` (regenerate with `node conformance/tools/parse.mjs`): every
//! item and column, and every diagnostic's code, severity, message and range.

use naiad_core::parser_kit::Utf16;
use naiad_kanban::{KanbanModel, ParseOptions, parse_with};
use serde_json::{Value, json};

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

/// The model as the fixture writes it.
fn model_json(m: &KanbanModel) -> Value {
    json!({
        "items": m.items.iter().map(|i| json!({
            "ast": i.ast,
            "id": i.id,
            "label": i.label,
            "level": i.level,
            "isColumn": i.is_column,
            "column": i.column,
            "classes": i.classes,
            "icon": i.icon,
            "assigned": i.assigned,
            "ticket": i.ticket,
            "priority": i.priority,
            "priorityKind": i.priority_kind,
            "parentId": i.parent_id,
        })).collect::<Vec<_>>(),
        "columns": m.columns,
    })
}

#[test]
fn matches_upstream() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../conformance/parse/kanban.json"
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
        let options = match case["maxNodes"].as_u64() {
            Some(n) => ParseOptions {
                max_nodes: n as usize,
            },
            None => ParseOptions::default(),
        };
        let (m, diagnostics) = parse_with(src, None, &options);
        let utf = Utf16::new(src);
        let ours: Vec<Value> = diagnostics
            .iter()
            .map(|d| {
                let sev = if d.severity == naiad_core::Severity::Error {
                    "error"
                } else {
                    "warning"
                };
                json!({"code": d.code, "severity": sev, "message": d.message, "range": [d.range.start, d.range.end]})
            })
            .collect();
        let theirs: Vec<Value> = case["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| {
                let r = &d["range"];
                let (s, e) = (r[0].as_u64().unwrap() as usize, r[1].as_u64().unwrap() as usize);
                json!({"code": d["code"], "severity": d["severity"], "message": d["message"], "range": [utf.byte(s), utf.byte(e)]})
            })
            .collect();
        let mine = model_json(&m);
        if !same(&mine, &case["model"]) {
            failures.push(format!(
                "case {c} {src:?}: model {}",
                first_diff(&mine, &case["model"], "")
            ));
        } else if ours != theirs {
            failures.push(format!(
                "case {c} {src:?}: diagnostics {}",
                first_diff(&Value::Array(ours), &Value::Array(theirs), "")
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        cases.len(),
        failures[..failures.len().min(15)].join("\n")
    );
}
