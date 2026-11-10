//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/agentflow/` is
//! parsed and compared with what v12 produced for it
//! (`conformance/experimental/v12/agentflow/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`): the data v12's agentflow DB hands its
//! renderer, the direction, the accessibility texts and the diagnostics the DB recorded
//! (`tools/models/agentflow.mjs`), and the geometry of the SVG v12 draws from it
//! (`tools/geometry/agentflow.mjs`). Numbers compare with a tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_agentflow::{AgentflowConfig, layout, parse};
use naiad_core::config::{merge, resolve_text, text_config};
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use serde_json::{Map, Value};

fn root() -> PathBuf {
    std::env::var_os("NAIAD_EXPERIMENTAL_ROOT").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/experimental"),
        PathBuf::from,
    )
}

/// The font family of the default theme, which the generator measures with.
const FAMILY: &str = "\"Recursive Variable\", arial, sans-serif";

/// The geometry with the view box and width as numbers.
fn numeric(v: &Value) -> Value {
    let mut v = v.clone();
    for key in ["viewBox", "maxWidth"] {
        if let Some(Value::String(s)) = v.get(key).cloned() {
            let nums: Vec<Value> = s
                .split_ascii_whitespace()
                .map(|t| serde_json::json!(t.parse::<f64>().unwrap_or(f64::NAN)))
                .collect();
            v[key] = Value::Array(nums);
        }
    }
    v
}

const TOLERANCE: f64 = 1e-6;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOLERANCE * a.abs().max(b.abs()).max(1.0)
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
        _ => {
            if want != got {
                let _ = writeln!(out, "{path}: want {want}, got {got}");
            }
        }
    }
}

/// The case's render config (its `.json`) with the source's front matter and directives
/// merged over it, as the facade merges them.
fn config(path: &Path, src: &str) -> AgentflowConfig {
    let mut merged: Map<String, Value> = std::fs::read_to_string(path.with_extension("json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let pre = preprocess(src);
    let text = resolve_text(&text_config(&pre, Some("agentflow")), &mut Vec::new());
    merge(&mut merged, &text);
    let section = |k: &str| merged.get(k).cloned().unwrap_or(Value::Null);
    AgentflowConfig::from_json(&section("flowchart"), &section("agentflow"))
}

fn cases() -> Vec<PathBuf> {
    let dir = root().join("cases/agentflow");
    let mut v: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("cases")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "mmd"))
        .collect();
    v.sort();
    v
}

#[test]
fn matches_mermaid_12() {
    let mut failures = String::new();
    let mut count = 0;
    let mut laid = 0;
    for case in cases() {
        let name = case.file_stem().unwrap().to_string_lossy().into_owned();
        let src = std::fs::read_to_string(&case).unwrap();
        let fixture: Value = serde_json::from_str(
            &std::fs::read_to_string(root().join(format!("v12/agentflow/{name}.json"))).unwrap(),
        )
        .unwrap();
        let pre = preprocess(&src);
        let cfg = config(&case, &src);
        let (model, diagnostics) = parse(&src, Some(&pre), &cfg);
        let errors: Vec<_> = diagnostics
            .iter()
            .filter(|d| d.severity == naiad_core::Severity::Error)
            .collect();
        let want_error = fixture["parse"].get("error");
        let mut out = String::new();
        match (want_error, model) {
            (Some(e), Some(_)) if errors.is_empty() => {
                let _ = writeln!(out, "v12 fails ({e}), naiad parses");
            }
            (Some(_), _) => {}
            (None, Some(m)) if errors.is_empty() => {
                let mut got = serde_json::to_value(&m).unwrap();
                // The title is read from the render, which v12 may fail.
                if fixture["parse"].get("title").is_none() {
                    got.as_object_mut().unwrap().remove("title");
                }
                diff("parse", &fixture["parse"], &got, &mut out);
                let want = &fixture["layout"];
                match (
                    want.get("error"),
                    layout(&m, &cfg, &TableMeasurer, FAMILY, "neo", "naiad"),
                ) {
                    (Some(_), Err(_)) => {}
                    (Some(e), Ok(_)) => {
                        let _ = writeln!(out, "v12 cannot draw it ({e}), naiad does");
                    }
                    (None, Err(e)) => {
                        let _ = writeln!(out, "naiad cannot draw it: {e:?}");
                    }
                    (None, Ok(l)) => {
                        laid += 1;
                        diff("layout", &numeric(want), &numeric(&l.geometry()), &mut out);
                    }
                }
            }
            (None, _) => {
                let _ = writeln!(out, "naiad fails: {diagnostics:?}");
            }
        }
        count += 1;
        if !out.is_empty() {
            let _ = writeln!(failures, "--- {name}\n{out}");
        }
    }
    assert!(count > 0);
    eprintln!("{count} cases, {laid} laid out");
    assert!(failures.is_empty(), "{failures}");
}
