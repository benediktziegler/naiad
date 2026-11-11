//! Snapshots of naiad's own event model SVG: Mermaid 13 has no event model to compare with, so every
//! case in `conformance/experimental/cases/eventmodeling/` is rendered and compared with
//! `conformance/experimental/snapshots/eventmodeling/<case>.svg` (or `<case>.error.json`, the error
//! diagnostic codes, when it does not render). The geometry is checked against Mermaid 12 by
//! `tests/v12.rs`; these snapshots catch unintended changes to the drawing.
//!
//! `NAIAD_BLESS=1 cargo test -p naiad-eventmodeling --test snapshots` rewrites the snapshots. Review
//! the diff before committing it.

use std::path::{Path, PathBuf};

use naiad_core::Severity;
use naiad_core::text::TableMeasurer;
use naiad_eventmodeling::{EventModelingConfig, render_svg};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/experimental")
}

#[test]
fn snapshots_match() {
    let bless = std::env::var_os("NAIAD_BLESS").is_some();
    let cases = root().join("cases/eventmodeling");
    let out = root().join("snapshots/eventmodeling");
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
        let config: EventModelingConfig = std::fs::read_to_string(path.with_extension("json"))
            .ok()
            .and_then(|s| {
                let v: serde_json::Value = serde_json::from_str(&s).expect("config json");
                v.get("eventmodeling").cloned()
            })
            .map(|g| serde_json::from_value(g).expect("eventmodeling config"))
            .unwrap_or_default();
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
