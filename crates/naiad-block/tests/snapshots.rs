//! Snapshots of naiad's own block SVG: Mermaid 13 has no block to compare with, so every
//! case in `conformance/experimental/cases/block/` is rendered and compared with
//! `conformance/experimental/snapshots/block/<case>.svg` (or `<case>.error.json`, the error
//! diagnostic codes, when it does not render). The geometry is checked against Mermaid 12 by
//! `tests/v12.rs`; these snapshots catch unintended changes to the drawing.
//!
//! `NAIAD_BLESS=1 cargo test -p naiad-block --test snapshots` rewrites the snapshots. Review
//! the diff before committing it.

use std::path::{Path, PathBuf};

use naiad_block::{BlockConfig, render_svg};
use naiad_core::Severity;
use naiad_core::text::TableMeasurer;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/experimental")
}

#[test]
fn snapshots_match() {
    let bless = std::env::var_os("NAIAD_BLESS").is_some();
    let cases = root().join("cases/block");
    let out = root().join("snapshots/block");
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
        let json: serde_json::Value = std::fs::read_to_string(path.with_extension("json"))
            .ok()
            .map(|s| serde_json::from_str(&s).expect("config json"))
            .unwrap_or_default();
        let mut config: BlockConfig = json
            .get("block")
            .map(|g| serde_json::from_value(g.clone()).expect("block config"))
            .unwrap_or_default();
        config.curve = json
            .pointer("/flowchart/curve")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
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
