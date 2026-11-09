//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/info/` is parsed,
//! and compared with what v12 produced for it (`conformance/experimental/v12/info/<case>.json`,
//! written by `conformance/experimental/tools/generate.mjs`): the version v12's DB holds and
//! the elements of its SVG (`tools/geometry/info.mjs`), which naiad's renderer must place the
//! same way: the test reads them back from naiad's SVG.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_core::theme::{Theme, ThemeConfig};
use naiad_info::{parse, render_info};
use serde_json::{Map, Value, json};

/// The attributes of the first `<tag …>` in `svg`, and the text up to the next `<`.
fn element(svg: &str, tag: &str) -> (Map<String, Value>, String) {
    let start = svg.find(&format!("<{tag} ")).expect("element") + tag.len() + 2;
    let end = start + svg[start..].find('>').expect("tag end");
    let mut attrs = Map::new();
    let mut rest = &svg[start..end];
    while let Some(eq) = rest.find("=\"") {
        let name = rest[..eq].trim().to_string();
        let close = eq + 2 + rest[eq + 2..].find('"').expect("quote");
        attrs.insert(name, Value::String(rest[eq + 2..close].to_string()));
        rest = &rest[close + 1..];
    }
    let text = svg[end + 1..].split('<').next().unwrap_or("").to_string();
    (attrs, text)
}

fn root() -> PathBuf {
    std::env::var_os("NAIAD_EXPERIMENTAL_ROOT").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/experimental"),
        PathBuf::from,
    )
}

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/info");
    let mut names: Vec<PathBuf> = std::fs::read_dir(&cases)
        .expect("cases")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "mmd"))
        .collect();
    names.sort();
    assert!(!names.is_empty());
    let mut failures = String::new();
    for path in &names {
        let name = path.file_stem().and_then(|s| s.to_str()).expect("name");
        let src = std::fs::read_to_string(path).expect("source");
        let want: Value = serde_json::from_str(
            &std::fs::read_to_string(root().join("v12/info").join(format!("{name}.json")))
                .expect("fixture"),
        )
        .expect("fixture json");
        let (model, diagnostics) = parse(&src, None);
        if want["parse"].get("error").is_some() {
            if model.is_some() {
                let _ = writeln!(failures, "--- {name}: v12 fails, naiad parses");
            }
            continue;
        }
        let Some(model) = model else {
            let _ = writeln!(failures, "--- {name}: naiad fails: {diagnostics:?}");
            continue;
        };
        let got_parse = json!({ "version": model.version() });
        if got_parse != want["parse"] {
            let _ = writeln!(
                failures,
                "--- {name}: parse {got_parse} != {}",
                want["parse"]
            );
        }
        let mut diagnostics = Vec::new();
        let theme = Theme::new(&ThemeConfig::default(), "naiad", &mut diagnostics);
        let svg = render_info(&model, &theme, "naiad");
        let (root, _) = element(&svg, "svg");
        let max_width = root["style"]
            .as_str()
            .and_then(|s| s.strip_prefix("max-width:"))
            .and_then(|s| s.split("px").next())
            .map(str::to_string);
        let (text, content) = element(&svg, "text");
        let got_layout = json!({
            "viewBox": null,
            "maxWidth": max_width,
            "width": root["width"],
            "height": null,
            "elements": [{
                "tag": "g",
                "children": [{
                    "tag": "text",
                    "class": text["class"],
                    "x": text["x"],
                    "y": text["y"],
                    "font-size": text["font-size"],
                    "text-anchor": text["text-anchor"],
                    "text": content,
                }],
            }],
        });
        if got_layout != want["layout"] {
            let _ = writeln!(
                failures,
                "--- {name}: layout\n{got_layout:#}\n!=\n{:#}",
                want["layout"]
            );
        }
    }
    assert!(failures.is_empty(), "{failures}");
}
