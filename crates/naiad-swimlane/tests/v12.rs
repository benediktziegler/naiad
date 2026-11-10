//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/swimlane/` is
//! parsed and compared with what v12 produced for it
//! (`conformance/experimental/v12/swimlane/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`): the data v12's flowchart DB hands its
//! renderer (`tools/models/swimlane.mjs`). Numbers compare with a tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_core::preprocess::preprocess;
use naiad_swimlane::{SwimlaneConfig, parse};
use serde_json::Value;

fn root() -> PathBuf {
    std::env::var_os("NAIAD_EXPERIMENTAL_ROOT").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/experimental"),
        PathBuf::from,
    )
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

/// The case's `flowchart` config section.
fn config(case: &Path) -> SwimlaneConfig {
    let mut c = SwimlaneConfig::default();
    let Ok(text) = std::fs::read_to_string(case.with_extension("json")) else {
        return c;
    };
    let v: Value = serde_json::from_str(&text).expect("config");
    let f = &v["flowchart"];
    if let Some(n) = f["padding"].as_f64() {
        c.padding = n;
    }
    if let Some(n) = f["minNodeWidth"].as_f64() {
        c.min_node_width = n;
    }
    if let Some(s) = f["curve"].as_str() {
        c.curve = s.to_owned();
    }
    if let Some(b) = f["inheritDir"].as_bool() {
        c.inherit_dir = b;
    }
    if let Some(n) = f["stepDuration"].as_f64() {
        c.step_duration = n;
    }
    if let Some(b) = f["stepNumbers"].as_bool() {
        c.step_numbers = b;
    }
    c
}

fn cases() -> Vec<PathBuf> {
    let dir = root().join("cases/swimlane");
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
    for case in cases() {
        let name = case.file_stem().unwrap().to_string_lossy().into_owned();
        let src = std::fs::read_to_string(&case).unwrap();
        let fixture: Value = serde_json::from_str(
            &std::fs::read_to_string(root().join(format!("v12/swimlane/{name}.json"))).unwrap(),
        )
        .unwrap();
        let pre = preprocess(&src);
        let (model, diagnostics) = parse(&src, Some(&pre), &config(&case));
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
    eprintln!("{count} cases");
    assert!(failures.is_empty(), "{failures}");
}
