//! Snapshots of naiad's own swimlane SVG: Mermaid 13 has no swimlane diagram to compare with, so every
//! case in `conformance/experimental/cases/swimlane/` is rendered and compared with
//! `conformance/experimental/snapshots/swimlane/<case>.svg` (or `<case>.error.json`, the error
//! diagnostic codes, when it does not render). The geometry is checked against Mermaid 12 by
//! `tests/v12.rs`; these snapshots catch unintended changes to the drawing.
//!
//! `NAIAD_BLESS=1 cargo test -p naiad-swimlane --test snapshots` rewrites the snapshots. Review
//! the diff before committing it.

use std::path::{Path, PathBuf};

use naiad_core::Severity;
use naiad_core::text::TableMeasurer;
use naiad_swimlane::{SwimlaneConfig, render_svg};
use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/experimental")
}

/// The case's `flowchart` and `swimlane` config sections.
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
    match &v["swimlane"]["lineHops"] {
        Value::Bool(false) => c.line_hops = naiad_swimlane::LineHops::Off,
        Value::String(s) if s == "gap" => c.line_hops = naiad_swimlane::LineHops::Gap,
        _ => {}
    }
    c
}

#[test]
fn snapshots_match() {
    let bless = std::env::var_os("NAIAD_BLESS").is_some();
    let cases = root().join("cases/swimlane");
    let out = root().join("snapshots/swimlane");
    if bless {
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).expect("snapshot dir");
    }
    let mut names: Vec<PathBuf> = std::fs::read_dir(&cases)
        .expect("cases")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "mmd"))
        .collect();
    names.sort();
    let mut failures = Vec::new();
    for path in &names {
        let name = path.file_stem().and_then(|s| s.to_str()).expect("name");
        let src = std::fs::read_to_string(path).expect("source");
        let config = config(path);
        let (file, got) = match render_svg(&src, &config, &TableMeasurer, "naiad") {
            Ok(svg) => (format!("{name}.svg"), format!("{svg}\n")),
            Err(naiad_core::Error::Parse { diagnostics }) => {
                let codes: Vec<&str> = diagnostics
                    .iter()
                    .filter(|d| d.severity == Severity::Error)
                    .map(|d| d.code.as_str())
                    .collect();
                (
                    format!("{name}.error.json"),
                    format!("{}\n", serde_json::to_string_pretty(&codes).expect("json")),
                )
            }
            Err(e) => panic!("{name}: {e:?}"),
        };
        let target = out.join(&file);
        if bless {
            std::fs::write(&target, &got).expect("write snapshot");
            continue;
        }
        match std::fs::read_to_string(&target) {
            Ok(want) if want == got => {}
            Ok(_) => failures.push(format!("{file} differs")),
            Err(_) => failures.push(format!("{file} is missing")),
        }
    }
    assert!(
        failures.is_empty(),
        "{} (rerun with NAIAD_BLESS=1 and review the diff)",
        failures.join("\n")
    );
}
