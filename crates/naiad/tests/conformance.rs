//! Golden-file conformance: every `conformance/corpus/<diagram>/<case>.mmd` must render to
//! exactly `conformance/golden/<diagram>/<case>.svg`, or fail with the diagnostic codes in
//! `<case>.error.json`, as the pinned upstream Mermaid does. Upstream's error `code` picks the
//! error: `SYNTAX` and `SEMANTIC` are [`naiad::Error::Parse`] with the same error codes,
//! `INTERNAL` is [`naiad::Error::Internal`], and `UNSUPPORTED_DIAGRAM` is
//! [`naiad::Error::UnsupportedDiagram`] or, when no type matched, [`naiad::Error::UnknownDiagram`]. `corpus/detect/` holds the
//! cases about detection and front matter rather than one diagram. Cases under
//! `conformance/configured/<diagram>/` carry a `<case>.json` with the render options (upstream's
//! config, such as `{"flowchart": {…}}`) and share the goldens folder. An `error.json` whose
//! `code` is `null` is upstream's `TypeError` for options it cannot use (a negative limit):
//! then naiad's options must fail to read.
//!
//! Regenerate goldens with `conformance/tools` (see its `generate.mjs`). Set `NAIAD_BLESS=1`
//! to write naiad's output next to each failing golden as `<case>.actual.svg` for diffing, and
//! `NAIAD_DIAGRAMS=<folder>,…` to check only some folders.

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
    // `NAIAD_DIAGRAMS=pie,flowchart` checks only those folders.
    let only = std::env::var("NAIAD_DIAGRAMS").ok();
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
        if !enabled(&diagram)
            || only
                .as_ref()
                .is_some_and(|o| !o.split(',').any(|d| d == diagram))
        {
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
                let read = naiad::Options::from_json(&fs::read_to_string(&options_path).unwrap());
                // Upstream throws a `TypeError` (no error code) for options it cannot use, such
                // as a negative limit: naiad's options must not read either.
                let usage_error = fs::read_to_string(golden.join(format!("{name}.error.json")))
                    .ok()
                    .and_then(|e| serde_json::from_str::<serde_json::Value>(&e).ok())
                    .is_some_and(|e| e["code"].is_null());
                if usage_error {
                    if read.is_ok() {
                        failures.push(format!(
                            "{diagram}/{name}: upstream rejects the options, naiad reads them"
                        ));
                    }
                    checked += 1;
                    continue;
                }
                let mut o = read.unwrap();
                // A configured case tests a config key, so naiad must know every key (or know
                // that v13 removed it, which warns as upstream does).
                assert!(
                    o.warnings().iter().all(|w| w.code != "OPTION_UNKNOWN"),
                    "{diagram}/{name}: naiad does not know {:?}",
                    o.unknown_keys()
                );
                o.id = options.id.clone();
                o
            } else {
                options.clone()
            };
            let rendered = naiad::render_with_warnings(&src, &options);
            if let Ok(r) = &rendered
                && let Some(failure) = check_warnings(&golden, &name, &diagram, &r.warnings)
            {
                failures.push(failure);
            }
            let result = rendered.map(|r| r.svg);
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
                    // `SEMANTIC` is upstream's class for some parser codes (`SHAPE_DATA`, …).
                    Err(naiad::Error::Parse { diagnostics })
                        if expected["code"] == "SYNTAX" || expected["code"] == "SEMANTIC" =>
                    {
                        let got: Vec<&str> = diagnostics
                            .iter()
                            .filter(|d| d.severity == naiad::Severity::Error)
                            .map(|d| d.code.as_str())
                            // A diagnostic coded as the error itself (`SYNTAX`) stands for
                            // upstream's error with no diagnostic: the registry's `---` check.
                            .filter(|c| expected["code"] != *c)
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
                        // The limit messages, where upstream gave a diagnostic for each.
                        if ok
                            && !want.is_empty()
                            && let Some(messages) = expected["messages"].as_array()
                        {
                            let got: Vec<&str> = diagnostics
                                .iter()
                                .filter(|d| d.severity == naiad::Severity::Error)
                                .map(|d| d.message.as_str())
                                .collect();
                            let want: Vec<&str> =
                                messages.iter().map(|m| m.as_str().unwrap()).collect();
                            if got != want {
                                failures.push(format!(
                                    "{label}: expected limit messages {want:?}, got {got:?}"
                                ));
                            }
                        }
                    }
                    // Mermaid 13 has no renderer for an experimental type this build draws:
                    // it renders, or fails to parse as Mermaid 12 does (its detectors are
                    // looser than its grammars).
                    Ok(_) | Err(naiad::Error::Parse { .. })
                        if expected["code"] == "UNSUPPORTED_DIAGRAM" && experimental(&src) => {}
                    // A type Mermaid 13 draws since alpha.2 but naiad has not ported from v13,
                    // in a build without its experimental (Mermaid 12) feature.
                    Err(naiad::Error::UnsupportedDiagram { .. }) if unported(&src) => {}
                    other => {
                        failures.push(format!("{label}: expected errors {want:?}, got {other:?}"))
                    }
                }
            } else {
                failures.push(format!("{label}: no golden; run conformance/tools"));
            }
            checked += 1;
            if let Some(failure) = check_ascii(&golden, &name, &label, &src, &options, bless) {
                failures.push(failure);
            }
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

/// Checks an SVG render's warnings against `<case>.warnings.json` (upstream's codes and
/// messages, in order), which upstream writes when it warned: no file means no warnings.
fn check_warnings(
    golden: &Path,
    name: &str,
    diagram: &str,
    warnings: &[naiad::Diagnostic],
) -> Option<String> {
    let path = golden.join(format!("{name}.warnings.json"));
    if !golden.join(format!("{name}.svg")).exists() {
        return None;
    }
    let want: Vec<(String, String)> = match fs::read_to_string(&path) {
        Ok(text) => {
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            v.as_array()
                .unwrap()
                .iter()
                .map(|w| {
                    (
                        w["code"].as_str().unwrap().to_owned(),
                        w["message"].as_str().unwrap().to_owned(),
                    )
                })
                .collect()
        }
        Err(_) => Vec::new(),
    };
    let got: Vec<(String, String)> = warnings
        .iter()
        .map(|w| (w.code.clone(), w.message.clone()))
        .collect();
    (got != want).then(|| {
        format!("{diagram}/{name}: warnings differ\n  upstream {want:?}\n  naiad    {got:?}")
    })
}

/// Checks the text output against `<case>.txt` and `<case>.ascii.json` (its size and
/// warnings), or `<case>.ascii-error.json`, when upstream drew the case as text.
fn check_ascii(
    golden: &Path,
    name: &str,
    label: &str,
    src: &str,
    options: &naiad::Options,
    bless: bool,
) -> Option<String> {
    let txt = golden.join(format!("{name}.txt"));
    let err = golden.join(format!("{name}.ascii-error.json"));
    let result = naiad::render_ascii_with_warnings(src, options);
    if txt.exists() {
        let expected = fs::read_to_string(&txt).unwrap();
        let expected = expected.strip_suffix('\n').unwrap_or(&expected);
        let meta: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(golden.join(format!("{name}.ascii.json"))).unwrap(),
        )
        .unwrap();
        let r = match result {
            Ok(r) => r,
            Err(e) => return Some(format!("{label}: expected text, got {e:?}")),
        };
        if r.text != expected {
            if bless {
                fs::write(golden.join(format!("{name}.actual.txt")), &r.text).unwrap();
            }
            return Some(format!(
                "{label}: text differs\n{}",
                first_difference(expected, &r.text)
            ));
        }
        let want: Vec<(String, String)> = meta["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| {
                (
                    w["code"].as_str().unwrap().to_owned(),
                    w["message"].as_str().unwrap().to_owned(),
                )
            })
            .collect();
        let got: Vec<(String, String)> = r
            .warnings
            .iter()
            .map(|w| (w.code.clone(), w.message.clone()))
            .collect();
        if got != want {
            return Some(format!(
                "{label}: text warnings differ\n  expected: {want:?}\n  actual:   {got:?}"
            ));
        }
        if (r.columns as u64, r.rows as u64)
            != (
                meta["columns"].as_u64().unwrap(),
                meta["rows"].as_u64().unwrap(),
            )
        {
            return Some(format!("{label}: text size differs"));
        }
        None
    } else if err.exists() {
        let expected: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&err).unwrap()).unwrap();
        match (expected["code"].as_str(), &result) {
            (Some("UNSUPPORTED_FORMAT"), Err(naiad::Error::UnsupportedFormat { .. }))
            | (Some("INTERNAL"), Err(naiad::Error::Internal { .. }))
            | (
                Some("UNSUPPORTED_DIAGRAM"),
                Err(naiad::Error::UnsupportedDiagram { .. } | naiad::Error::UnknownDiagram),
            ) => None,
            (Some("SYNTAX" | "SEMANTIC" | "LIMIT"), Err(naiad::Error::Parse { diagnostics })) => {
                let got: Vec<&str> = diagnostics
                    .iter()
                    .filter(|d| d.severity == naiad::Severity::Error)
                    .map(|d| d.code.as_str())
                    // A diagnostic coded as the error itself stands for upstream's error with none.
                    .filter(|c| expected["code"] != *c)
                    .collect();
                let want: Vec<&str> = expected["diagnostics"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| c.as_str().unwrap())
                    .collect();
                (got != want && !(want.is_empty() && got.len() == 1))
                    .then(|| format!("{label}: text: expected {want:?}, got {got:?}"))
            }
            _ => Some(format!(
                "{label}: text: expected {expected}, got {result:?}"
            )),
        }
    } else {
        None
    }
}

/// Whether `src` is of an experimental type (one naiad draws from Mermaid 12) this build draws.
fn experimental(src: &str) -> bool {
    naiad::detect(src).is_some_and(|id| {
        naiad::DIAGRAMS
            .iter()
            .any(|d| d.id == id && !d.in_mermaid_v13 && d.supported())
    })
}

/// Whether `src` is of a type naiad has not ported from Mermaid 13 and this build does not draw.
fn unported(src: &str) -> bool {
    naiad::detect(src).is_some_and(|id| {
        naiad::DIAGRAMS
            .iter()
            .any(|d| d.id == id && !d.in_mermaid_v13 && !d.supported())
    })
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
        "gitGraph" => cfg!(feature = "gitgraph"),
        "xychart" => cfg!(feature = "xychart"),
        "packet" => cfg!(feature = "packet"),
        "radar" => cfg!(feature = "radar"),
        "treemap" => cfg!(feature = "treemap"),
        "treeView" => cfg!(feature = "treeview"),
        "sankey" => cfg!(feature = "sankey"),
        "c4" | "c4beta" => cfg!(feature = "c4"),
        "block" => cfg!(feature = "block"),
        "architecture" => cfg!(feature = "architecture"),
        "requirement" => cfg!(feature = "requirement"),
        "kanban" => cfg!(feature = "kanban"),
        "info" => cfg!(feature = "info"),
        "mindmap" => cfg!(feature = "mindmap"),
        "cynefin" => cfg!(feature = "cynefin"),
        "ishikawa" => cfg!(feature = "ishikawa"),
        "venn" => cfg!(feature = "venn"),
        "wardley" => cfg!(feature = "wardley"),
        "railroad" | "railroadEbnf" | "railroadAbnf" | "railroadPeg" => cfg!(feature = "railroad"),
        "usecase" => cfg!(feature = "usecase"),
        "swimlane" => cfg!(feature = "flowchart"),
        "agentflow" => cfg!(feature = "agentflow"),
        "eventmodeling" => cfg!(feature = "eventmodeling"),
        "json" => cfg!(feature = "json"),
        "zenuml" => cfg!(feature = "zenuml"),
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
