//! Golden-file conformance: every `conformance/corpus/<diagram>/<case>.mmd` must render to
//! exactly `conformance/golden/<diagram>/<case>.svg`, or fail with the diagnostic codes in
//! `<case>.error.json`, as the pinned upstream Mermaid does. Upstream's error `code` picks the
//! error: `SYNTAX` is [`naiad::Error::Parse`] with the same error codes, `INTERNAL` is
//! [`naiad::Error::Internal`], and `UNSUPPORTED_DIAGRAM` is [`naiad::Error::UnsupportedDiagram`]
//! or, when no type matched, [`naiad::Error::UnknownDiagram`]. `corpus/detect/` holds the
//! cases about detection and front matter rather than one diagram. Cases under
//! `conformance/configured/<diagram>/` carry a `<case>.json` with the render options (upstream's
//! config, such as `{"flowchart": {…}}`) and share the goldens folder.
//!
//! Regenerate goldens with `conformance/tools` (see its `generate.mjs`). Set `NAIAD_BLESS=1`
//! to write naiad's output next to each failing golden as `<case>.actual.svg` for diffing.

#![cfg(any(feature = "pie", feature = "flowchart", feature = "sequence"))]

use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance")
}

#[test]
fn upstream_version_is_pinned_once() {
    let pinned = fs::read_to_string(root().join("UPSTREAM_VERSION")).unwrap();
    assert_eq!(pinned.trim(), naiad::UPSTREAM_MERMAID_VERSION);
}

#[test]
fn corpus_matches_goldens() {
    let options = naiad::Options::default();
    assert_eq!(
        options.id, "naiad",
        "upstream renders the goldens with the id `naiad`"
    );
    let bless = std::env::var_os("NAIAD_BLESS").is_some();
    let mut checked = 0;
    let mut failures = Vec::new();
    let mut diagrams: Vec<_> = ["corpus", "configured"]
        .iter()
        .flat_map(|d| fs::read_dir(root().join(d)).unwrap())
        .map(|e| e.unwrap().path())
        .collect();
    diagrams.sort();
    for dir in diagrams {
        let diagram = dir.file_name().unwrap().to_str().unwrap().to_owned();
        if !enabled(&diagram) {
            continue;
        }
        let mut cases: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "mmd"))
            .collect();
        cases.sort();
        for case in cases {
            let name = case.file_stem().unwrap().to_str().unwrap().to_owned();
            let golden = root().join("golden").join(&diagram);
            let src = fs::read_to_string(&case).unwrap();
            let options_path = case.with_extension("json");
            let options: naiad::Options = if options_path.exists() {
                let mut o =
                    naiad::Options::from_json(&fs::read_to_string(&options_path).unwrap()).unwrap();
                // A configured case tests a config key, so naiad must know every key.
                assert!(
                    o.unknown_keys().is_empty(),
                    "{diagram}/{name}: naiad does not know {:?}",
                    o.unknown_keys()
                );
                o.id = options.id.clone();
                o
            } else {
                options.clone()
            };
            let result = naiad::render(&src, &options);
            let svg_path = golden.join(format!("{name}.svg"));
            let err_path = golden.join(format!("{name}.error.json"));
            let label = format!("{diagram}/{name}");
            if svg_path.exists() {
                let expected = fs::read_to_string(&svg_path).unwrap();
                match result {
                    Ok(svg) if svg == expected.trim_end_matches('\n') => {}
                    Ok(svg) => {
                        if bless {
                            fs::write(golden.join(format!("{name}.actual.svg")), &svg).unwrap();
                        }
                        failures.push(format!(
                            "{label}: SVG differs\n{}",
                            first_difference(&expected, &svg)
                        ));
                    }
                    Err(e) => failures.push(format!("{label}: expected an SVG, got {e:?}")),
                }
            } else if err_path.exists() {
                let expected: serde_json::Value =
                    serde_json::from_str(&fs::read_to_string(&err_path).unwrap()).unwrap();
                let want: Vec<&str> = expected["diagnostics"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| c.as_str().unwrap())
                    .collect();
                match result {
                    Err(naiad::Error::Internal { .. }) if expected["code"] == "INTERNAL" => {}
                    Err(naiad::Error::UnsupportedDiagram { .. } | naiad::Error::UnknownDiagram)
                        if expected["code"] == "UNSUPPORTED_DIAGRAM" => {}
                    Err(naiad::Error::Parse { diagnostics }) if expected["code"] == "SYNTAX" => {
                        let got: Vec<&str> = diagnostics
                            .iter()
                            .filter(|d| d.severity == naiad::Severity::Error)
                            .map(|d| d.code.as_str())
                            .collect();
                        if got != want {
                            failures.push(format!("{label}: expected {want:?}, got {got:?}"));
                        }
                    }
                    // Upstream's `LIMIT` errors are naiad's `*_LIMIT` diagnostics. A stack
                    // overflow upstream has no diagnostic: then any one limit code will do.
                    Err(naiad::Error::Parse { diagnostics }) if expected["code"] == "LIMIT" => {
                        let got: Vec<&str> = diagnostics
                            .iter()
                            .filter(|d| d.severity == naiad::Severity::Error)
                            .map(|d| d.code.as_str())
                            .collect();
                        let ok = if want.is_empty() {
                            got.len() == 1 && got[0].ends_with("_LIMIT")
                        } else {
                            got == want
                        };
                        if !ok {
                            failures.push(format!("{label}: expected limit {want:?}, got {got:?}"));
                        }
                    }
                    other => {
                        failures.push(format!("{label}: expected errors {want:?}, got {other:?}"))
                    }
                }
            } else {
                failures.push(format!("{label}: no golden; run conformance/tools"));
            }
            checked += 1;
        }
    }
    assert!(checked > 0, "the corpus is empty");
    assert!(
        failures.is_empty(),
        "{} of {checked} cases differ from upstream:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// Whether this build renders `diagram`; a build without a diagram's feature skips its cases.
fn enabled(diagram: &str) -> bool {
    match diagram {
        "pie" => cfg!(feature = "pie"),
        "flowchart" => cfg!(feature = "flowchart"),
        "sequence" => cfg!(feature = "sequence"),
        "class" => cfg!(feature = "class"),
        "state" => cfg!(feature = "state"),
        "er" => cfg!(feature = "er"),
        "journey" => cfg!(feature = "journey"),
        "timeline" => cfg!(feature = "timeline"),
        "quadrant" => cfg!(feature = "quadrant"),
        "gantt" => cfg!(feature = "gantt"),
        _ => true,
    }
}

/// The first differing position, with some context from both sides.
fn first_difference(expected: &str, actual: &str) -> String {
    let expected = expected.trim_end_matches('\n');
    let at = expected
        .char_indices()
        .zip(actual.chars())
        .find(|((_, a), b)| a != b)
        .map_or(expected.len().min(actual.len()), |((i, _), _)| i);
    let from = expected[..at]
        .char_indices()
        .rev()
        .nth(60)
        .map_or(0, |(i, _)| i);
    let ctx = |s: &str| {
        s.get(from..)
            .unwrap_or("")
            .chars()
            .take(160)
            .collect::<String>()
    };
    format!(
        "  expected: …{}\n  actual:   …{}",
        ctx(expected),
        ctx(actual)
    )
}
