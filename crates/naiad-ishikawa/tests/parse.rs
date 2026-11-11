//! Checks the ishikawa parser against upstream on the sources in
//! `conformance/parse/ishikawa.json` (regenerate with `node conformance/tools/parse.mjs`): the
//! effect, every cause, and every diagnostic's code, severity, message and range.

use naiad_core::parser_kit::Utf16;
use naiad_ishikawa::{IshikawaModel, parse};
use serde_json::{Value, json};

/// The model as the fixture writes it: the causes in pre-order with their depths.
fn model_json(m: &IshikawaModel) -> Value {
    let mut causes = Vec::new();
    m.each_cause(&m.roots, |c, depth, last| {
        causes.push(json!({
            "ast": c.ast,
            "text": c.text,
            "level": c.level,
            "depth": depth,
            "last": last,
        }));
    });
    json!({
        "effect": m.effect.as_ref().map(|e| json!({"ast": e.ast, "text": e.text})),
        "causes": causes,
        "title": m.title,
    })
}

#[test]
fn matches_upstream() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../conformance/parse/ishikawa.json"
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
        let (m, diagnostics) = parse(src, None);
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
        if mine != case["model"] {
            failures.push(format!(
                "case {c} {src:?}: model {mine} vs {}",
                case["model"]
            ));
        } else if ours != theirs {
            failures.push(format!(
                "case {c} {src:?}: diagnostics {}\n  vs {}",
                Value::Array(ours),
                Value::Array(theirs)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        cases.len(),
        failures[..failures.len().min(10)].join("\n")
    );
}
