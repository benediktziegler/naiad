//! Checks the YAML reader against upstream on the documents in `conformance/parse/yaml.json`
//! (regenerate with `node conformance/tools/parse.mjs`): values, and diagnostic codes and
//! ranges (upstream's are UTF-16 offsets).

use naiad_core::parser_kit::Utf16;
use naiad_core::yaml::{YamlValue, parse_yaml};
use serde_json::{Value, json};

fn value(v: &YamlValue) -> Value {
    match v {
        YamlValue::Null => Value::Null,
        YamlValue::Bool(b) => json!(b),
        YamlValue::Number(n) if n.is_nan() => json!("NaN"),
        YamlValue::Number(n) if n.is_infinite() => {
            json!(if *n > 0.0 { "Infinity" } else { "-Infinity" })
        }
        YamlValue::Number(n) => json!(n),
        YamlValue::String(s) => json!(s),
        YamlValue::Seq(items) => Value::Array(items.iter().map(value).collect()),
        YamlValue::Map(m) => Value::Object(m.iter().map(|(k, v)| (k.clone(), value(v))).collect()),
    }
}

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

#[test]
fn matches_upstream() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../conformance/parse/yaml.json"
    );
    let cases: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("json");
    let mut failures = Vec::new();
    for (c, case) in cases.iter().enumerate() {
        let src = case["src"].as_str().unwrap();
        let r = parse_yaml(src);
        let theirs: Value = serde_json::from_str(case["value"].as_str().unwrap_or("null")).unwrap();
        let ours = value(&r.value);
        let utf = Utf16::new(src);
        let codes: Vec<Value> = r
            .diagnostics
            .iter()
            .map(|d| {
                json!({
                    "code": d.code,
                    "severity": if d.severity == naiad_core::Severity::Error { "error" } else { "warning" },
                    "start": d.range.start,
                    "end": d.range.end,
                })
            })
            .collect();
        let expected: Vec<Value> = case["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| {
                let range = utf.range(
                    d["start"].as_u64().unwrap() as usize,
                    d["end"].as_u64().unwrap() as usize,
                );
                json!({
                    "code": d["code"],
                    "severity": d["severity"],
                    "start": range.start,
                    "end": range.end,
                })
            })
            .collect();
        if !same(&ours, &theirs) || codes != expected {
            failures.push(format!(
                "case {c} {src:?}: {ours} {codes:?} vs {theirs} {expected:?}"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} differ:\n{}",
        failures.len(),
        cases.len(),
        failures[..failures.len().min(15)].join("\n")
    );
}

/// A mapping with many keys is read in linear time (the duplicate-key check used to scan the
/// keys read so far).
#[test]
fn many_keys_in_one_mapping_are_read_in_linear_time() {
    let n = 60_000;
    let mut src = String::new();
    for i in 0..n {
        src.push_str(&format!("k{i}: {i}\n"));
    }
    let started = std::time::Instant::now();
    let r = parse_yaml(&src);
    let took = started.elapsed();
    assert!(took < std::time::Duration::from_secs(5), "took {took:?}");
    let YamlValue::Map(m) = r.value else {
        panic!("not a map")
    };
    assert_eq!(m.len(), n);

    src.push_str("k7: again\n");
    assert!(!parse_yaml(&src).diagnostics.is_empty());
}
