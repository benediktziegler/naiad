//! Checks the ZenUML parser against upstream on the sources in `conformance/parse/zenuml.json`
//! (regenerate with `node conformance/tools/parse.mjs`): the model, and every diagnostic's code,
//! severity, message and range.

use naiad_core::Severity;
use naiad_core::limits::Limits;
use naiad_core::parser_kit::Utf16;
use naiad_zenuml::{ZenumlModel, parse};
use serde_json::{Map, Value, json};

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
        "/../../conformance/parse/zenuml.json"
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
        let (m, diagnostics) = parse(src, None, &Limits::default());
        let utf = Utf16::new(src);
        let ours: Vec<Value> = diagnostics
            .iter()
            .map(|d| {
                let sev = if d.severity == Severity::Error { "error" } else { "warning" };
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
                // Ranges are widened to whole characters (one inside a surrogate pair ends after it).
                json!({"code": d["code"], "severity": d["severity"], "message": d["message"], "range": [utf.byte(s), utf.byte_ceil(e)]})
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

/// Inserts `key` into `obj` when `value` is set (upstream leaves an absent optional out).
fn put<T: Into<Value>>(obj: &mut Map<String, Value>, key: &str, value: Option<T>) {
    if let Some(v) = value {
        obj.insert(key.to_owned(), v.into());
    }
}

fn statements_json(stmts: &[naiad_zenuml::Statement]) -> Value {
    Value::Array(stmts.iter().map(statement_json).collect())
}

fn statement_json(s: &naiad_zenuml::Statement) -> Value {
    use naiad_zenuml::{CallKind, Statement};
    let mut o = Map::new();
    match s {
        Statement::Call(c) => {
            match &c.kind {
                CallKind::Sync { method } => {
                    o.insert("kind".into(), json!("sync"));
                    o.insert("method".into(), json!(method));
                }
                CallKind::Create => {
                    o.insert("kind".into(), json!("create"));
                }
            }
            o.insert("ast".into(), json!(c.ast));
            o.insert("from".into(), json!(c.from));
            o.insert("to".into(), json!(c.to));
            put(&mut o, "args", c.args.clone());
            put(&mut o, "assignee", c.assignee.clone());
            put(&mut o, "assigneeType", c.assignee_type.clone());
            put(&mut o, "comment", c.comment.clone());
            if c.targets_virtual_starter {
                o.insert("targetsVirtualStarter".into(), json!(true));
            }
            if c.has_block {
                o.insert("hasBlock".into(), json!(true));
            }
            o.insert("statements".into(), statements_json(&c.statements));
        }
        Statement::Async(a) => {
            o.insert("kind".into(), json!("async"));
            o.insert("ast".into(), json!(a.ast));
            o.insert("from".into(), json!(a.from));
            o.insert("to".into(), json!(a.to));
            o.insert("label".into(), json!(a.label));
            put(&mut o, "comment", a.comment.clone());
        }
        Statement::Return(r) => {
            o.insert("kind".into(), json!("return"));
            o.insert("ast".into(), json!(r.ast));
            o.insert("from".into(), json!(r.from));
            o.insert("to".into(), json!(r.to));
            o.insert("label".into(), json!(r.label));
            if r.explicit_arrow {
                o.insert("explicitArrow".into(), json!(true));
            }
            put(&mut o, "comment", r.comment.clone());
        }
        Statement::Fragment(f) => {
            o.insert("kind".into(), json!("fragment"));
            o.insert("ast".into(), json!(f.ast));
            o.insert("fragment".into(), json!(f.fragment));
            put(&mut o, "label", f.label.clone());
            put(&mut o, "comment", f.comment.clone());
            let sections: Vec<Value> = f
                .sections
                .iter()
                .map(|sec| {
                    let mut so = Map::new();
                    so.insert("kind".into(), json!(sec.kind));
                    put(&mut so, "label", sec.label.clone());
                    so.insert("statements".into(), statements_json(&sec.statements));
                    so.insert("ast".into(), json!(sec.ast));
                    Value::Object(so)
                })
                .collect();
            o.insert("sections".into(), Value::Array(sections));
        }
        Statement::Ref(r) => {
            o.insert("kind".into(), json!("ref"));
            o.insert("ast".into(), json!(r.ast));
            o.insert("participants".into(), json!(r.participants));
            o.insert("label".into(), json!(r.label));
            put(&mut o, "comment", r.comment.clone());
        }
        Statement::Divider(d) => {
            o.insert("kind".into(), json!("divider"));
            o.insert("ast".into(), json!(d.ast));
            o.insert("label".into(), json!(d.label));
            put(&mut o, "comment", d.comment.clone());
        }
    }
    Value::Object(o)
}

/// The model in the fixture's shape (without its warnings).
fn model_json(m: &ZenumlModel) -> Value {
    let mut o = Map::new();
    put(&mut o, "title", m.title.clone());
    put(&mut o, "starter", m.starter.clone());
    o.insert("hasImplicitStarter".into(), json!(m.has_implicit_starter));
    let participants: Vec<Value> = m
        .participants
        .iter()
        .map(|p| {
            let mut po = Map::new();
            po.insert("id".into(), json!(p.id));
            po.insert("label".into(), json!(p.label));
            // Upstream's kind is an inherited property: `constructor` is a function, which JSON
            // drops, and `__proto__` is Object.prototype, which JSON writes as an empty object.
            if p.inherited_kind {
                if p.annotator.as_deref().map(str::to_lowercase).as_deref() == Some("__proto__") {
                    po.insert("kind".into(), json!({}));
                }
            } else {
                po.insert("kind".into(), json!(p.kind));
            }
            put(&mut po, "annotator", p.annotator.clone());
            put(&mut po, "stereotype", p.stereotype.clone());
            put(&mut po, "color", p.color.clone());
            put(&mut po, "emoji", p.emoji.clone());
            put(&mut po, "width", p.width);
            put(&mut po, "groupId", p.group_id.clone());
            put(&mut po, "isStarter", p.is_starter);
            po.insert("explicit".into(), json!(p.explicit));
            put(&mut po, "createdBy", p.created_by.clone());
            po.insert("ast".into(), json!(p.ast));
            Value::Object(po)
        })
        .collect();
    o.insert("participants".into(), Value::Array(participants));
    let groups: Vec<Value> = m
        .groups
        .iter()
        .map(|g| {
            let mut go = Map::new();
            go.insert("id".into(), json!(g.id));
            put(&mut go, "label", g.label.clone());
            put(&mut go, "color", g.color.clone());
            go.insert("participants".into(), json!(g.participants));
            go.insert("ast".into(), json!(g.ast));
            Value::Object(go)
        })
        .collect();
    o.insert("groups".into(), Value::Array(groups));
    o.insert("statements".into(), statements_json(&m.statements));
    put(&mut o, "accTitle", m.acc_title.clone());
    put(&mut o, "accDescr", m.acc_descr.clone());
    Value::Object(o)
}
