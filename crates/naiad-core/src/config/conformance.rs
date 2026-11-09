//! `conformance/config/resolve.json`: what upstream's preprocessor reads from generated
//! front matter and directives, and the config `resolveConfig` merges from them.

use super::*;
use crate::parser_kit::Utf16;
use crate::preprocess::preprocess;

/// Equal as JavaScript values once written as JSON: numbers by value, objects whatever their
/// key order. `null` in `want` also matches a missing key: JSON writes `Infinity` as `null`,
/// and naiad, holding JSON, reads it as `null` and skips it.
fn same(want: &Value, got: Option<&Value>) -> bool {
    match (want, got) {
        (Value::Null, None | Some(Value::Null)) => true,
        (_, None) => false,
        (Value::Number(a), Some(Value::Number(b))) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Some(Value::Array(b))) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same(x, Some(y)))
        }
        (Value::Object(a), Some(Value::Object(b))) => {
            a.iter().all(|(k, v)| same(v, b.get(k)))
                && b.iter().all(|(k, v)| a.contains_key(k) || v.is_null())
        }
        (a, Some(b)) => a == b,
    }
}

#[test]
fn resolves_config_as_upstream() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../conformance/config/resolve.json"
    );
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let Value::Object(base) = &fixture["base"] else {
        panic!("no base")
    };
    let cases = fixture["cases"].as_array().unwrap();
    assert!(cases.len() > 400);
    for (n, case) in cases.iter().enumerate() {
        let src = case["src"].as_str().unwrap();
        let section = case["section"].as_str().unwrap();
        let ctx = format!("case {n}: {src:?}");
        let pre = preprocess(src);
        let utf = Utf16::new(src);

        let want = case["directives"].as_array().unwrap();
        assert_eq!(pre.directives.len(), want.len(), "{ctx}: directives");
        for (d, w) in pre.directives.iter().zip(want) {
            assert_eq!(d.name, w["name"].as_str().unwrap(), "{ctx}");
            assert_eq!(
                utf.unit(d.range.start),
                w["start"].as_u64().unwrap() as usize,
                "{ctx}"
            );
            assert_eq!(
                utf.unit(d.range.end),
                w["end"].as_u64().unwrap() as usize,
                "{ctx}"
            );
            match w.get("args") {
                None => assert_eq!(d.args, None, "{ctx}: args of {}", d.name),
                Some(args) => assert!(same(args, d.args.as_ref()), "{ctx}: args {:?}", d.args),
            }
        }
        let got: Vec<Value> = pre
            .diagnostics
            .iter()
            .map(|d| {
                serde_json::json!([
                    d.code,
                    if d.severity == crate::Severity::Error {
                        "error"
                    } else {
                        "warning"
                    },
                    utf.unit(d.range.start),
                    utf.unit(d.range.end)
                ])
            })
            .collect();
        assert_eq!(
            &Value::Array(got),
            &case["diagnostics"],
            "{ctx}: diagnostics"
        );

        let sources = text_config(&pre, Some(section));
        let front = sources.iter().find(|s| s.source == Source::FrontMatter);
        assert!(
            same(
                &case["frontMatter"],
                front.map(|f| Value::Object(f.value.clone())).as_ref()
            ),
            "{ctx}: front matter {front:?}"
        );
        let directives: Vec<Value> = sources
            .iter()
            .filter(|s| s.source == Source::Directive)
            .map(|s| Value::Object(s.value.clone()))
            .collect();
        assert!(
            same(&case["text"], Some(&Value::Array(directives.clone()))),
            "{ctx}: directive config {directives:?}"
        );

        let mut warnings = Vec::new();
        let text = resolve_text(&sources, &mut warnings);
        let mut config = base.clone();
        merge(&mut config, &text);
        let empty = Object::new();
        resolve_appearance(&mut config, Some(section), &[&text, &empty, &empty, base]);
        let config = Value::Object(config);
        assert!(
            same(&case["config"], Some(&config)),
            "{ctx}: config {config}"
        );
        let got: Vec<Value> = warnings
            .iter()
            .map(|w| serde_json::json!([w.code, w.message]))
            .collect();
        assert_eq!(&Value::Array(got), &case["warnings"], "{ctx}: warnings");
    }
}
