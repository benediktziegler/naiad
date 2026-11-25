//! Flat SVG output (`render_flat_svg`), naiad's own: the SVG `render_image` draws, for
//! integrators that draw SVG with usvg or resvg. Every corpus and configured case must render
//! flat exactly when it renders, with the same warnings, no `var()` left, a fixed size, and
//! an SVG usvg reads.

#![cfg(all(feature = "flowchart", feature = "pie"))]

use std::fs;
use std::path::{Path, PathBuf};

use naiad::Options;
use resvg::usvg;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance")
}

/// The value of attribute `name` on the root `<svg>`.
fn root_attr<'a>(svg: &'a str, name: &str) -> Option<&'a str> {
    let tag = &svg[..svg.find('>')?];
    let at = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    Some(&tag[at..at + tag[at..].find('"')?])
}

/// The kind and diagnostic codes of an error.
fn codes(e: &naiad::Error) -> String {
    match e {
        naiad::Error::Parse { diagnostics } => diagnostics
            .iter()
            .map(|d| d.code.as_str())
            .collect::<Vec<_>>()
            .join(","),
        e => format!("{e:?}"),
    }
}

#[test]
fn every_case_renders_flat_as_it_renders() {
    let mut checked = 0;
    let mut failures = Vec::new();
    for dir in ["corpus", "configured"] {
        let mut cases: Vec<_> = fs::read_dir(root().join(dir))
            .unwrap()
            .flat_map(|d| fs::read_dir(d.unwrap().path()).unwrap())
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "mmd"))
            .collect();
        cases.sort();
        for case in cases {
            let src = fs::read_to_string(&case).unwrap();
            let json = case.with_extension("json");
            let o = if json.exists() {
                match Options::from_json(&fs::read_to_string(json).unwrap()) {
                    Ok(o) => o,
                    Err(_) => continue,
                }
            } else {
                Options::default()
            };
            let label = case.display().to_string();
            match (
                naiad::render_with_warnings(&src, &o),
                naiad::render_flat_svg_with_warnings(&src, &o),
            ) {
                (Ok(svg), Ok(flat)) => {
                    checked += 1;
                    if flat.warnings != svg.warnings {
                        failures.push(format!("{label}: warnings differ"));
                    }
                    if flat.svg.contains("var(") {
                        failures.push(format!("{label}: var() left"));
                    }
                    let view_box = root_attr(&svg.svg, "viewBox").unwrap();
                    let size: Vec<&str> = view_box.split(' ').skip(2).collect();
                    if root_attr(&flat.svg, "width") != Some(size[0])
                        || root_attr(&flat.svg, "height") != Some(size[1])
                    {
                        failures.push(format!("{label}: root not sized to {view_box}"));
                    }
                    if let Err(e) = usvg::Tree::from_str(&flat.svg, &usvg::Options::default()) {
                        failures.push(format!("{label}: usvg cannot read it: {e}"));
                    }
                }
                // An infinite or overflowing viewBox renders as SVG but cannot be drawn.
                (Ok(svg), Err(naiad::Error::Internal { message }))
                    if message.starts_with("the diagram is too large") =>
                {
                    let view_box = root_attr(&svg.svg, "viewBox").unwrap_or_default();
                    let huge = view_box
                        .split(' ')
                        .filter_map(|n| n.parse::<f64>().ok())
                        .any(|n| !n.is_finite() || n.abs() > f64::from(f32::MAX));
                    if !huge && view_box.split(' ').count() == 4 {
                        failures.push(format!("{label}: too large at viewBox {view_box}"));
                    }
                }
                // The literal SVG has another length, so an output limit names another size.
                (Err(a), Err(b)) => {
                    if codes(&a) != codes(&b) {
                        failures.push(format!("{label}: different errors: {a:?} / {b:?}"));
                    }
                }
                (a, b) => failures.push(format!(
                    "{label}: render {:?} but flat {:?}",
                    a.err(),
                    b.err()
                )),
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(checked > 1000, "only {checked} cases");
}

#[test]
fn colours_are_literal() {
    let o = Options::from_json(r##"{"themeVariables":{"mainBkg":"#123456"}}"##).unwrap();
    let flat = naiad::render_flat_svg("flowchart LR\n  A --> B", &o).unwrap();
    assert!(flat.contains("#123456"), "{flat}");
    assert!(!flat.contains("var("));
}
