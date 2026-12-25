//! Drawings of the layouts only naiad has: `conformance/own/<case>.mmd` must render to
//! `<case>.svg`, naiad's own output (Mermaid has none). `NAIAD_BLESS=1` rewrites them.

#![cfg(all(feature = "flowchart", feature = "agentflow"))]

use std::fs;
use std::path::Path;

/// The switch for naiad's own layout.
const BLOCK: &str = "---\nnaiad:\n  layout: pinned\n---\n";

fn codes(src: &str) -> Vec<String> {
    let rendered = naiad::render_with_warnings(src, &naiad::Options::default()).unwrap();
    rendered
        .warnings
        .iter()
        .map(|w| w.code.to_string())
        .collect()
}

#[test]
fn own_layouts_match_their_snapshots() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/own");
    let bless = std::env::var_os("NAIAD_BLESS").is_some();
    let mut cases: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let name = p.to_string_lossy();
            name.ends_with(".mmd") && !name.ends_with(".plain.mmd")
        })
        .collect();
    cases.sort();
    assert!(!cases.is_empty());
    let mut failures = Vec::new();
    for case in cases {
        let src = fs::read_to_string(&case).unwrap();
        let svg = naiad::render(&src, &naiad::Options::default()).unwrap() + "\n";
        let golden = case.with_extension("svg");
        if bless {
            fs::write(&golden, &svg).unwrap();
        } else if fs::read_to_string(&golden).ok().as_deref() != Some(svg.as_str()) {
            failures.push(case.display().to_string());
        }
    }
    assert!(failures.is_empty(), "differs: {failures:#?}");
}

/// Mermaid draws `<case>.mmd` as `<case>.plain.mmd` (`conformance/tools/generate.mjs` checks
/// that), so naiad must draw both the same without its own block.
#[test]
fn the_keys_change_nothing_without_the_block() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/own");
    let options = naiad::Options::default();
    let mut cases = 0;
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let Some(case) = path.to_str().and_then(|p| p.strip_suffix(".plain.mmd")) else {
            continue;
        };
        let source = fs::read_to_string(format!("{case}.mmd")).unwrap();
        let keys = source
            .strip_prefix(BLOCK)
            .expect("a case starts with the block");
        let plain = fs::read_to_string(&path).unwrap();
        assert_eq!(
            naiad::render(keys, &options).unwrap(),
            naiad::render(&plain, &options).unwrap(),
            "{case}"
        );
        cases += 1;
    }
    assert!(cases > 5);
}

#[test]
fn pins_change_nothing_without_the_layout() {
    let plain = "flowchart TB\n  A --> B\n";
    let pinned = "flowchart TB\n  A --> B\n  A@{ x: 300, y: 5 }\n";
    let options = naiad::Options::default();
    assert_eq!(
        naiad::render(plain, &options).unwrap(),
        naiad::render(pinned, &options).unwrap()
    );
    assert_eq!(codes(pinned), ["LAYOUT_PIN_IGNORED"]);
}

#[test]
fn a_diagram_without_pins_is_drawn_as_by_default() {
    let options = naiad::Options::default();
    let src = "flowchart LR\n  A --> B & C\n  B --> C\n";
    let r = naiad::render_with_warnings(&format!("{BLOCK}{src}"), &options).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert_eq!(r.svg, naiad::render(src, &options).unwrap());
}

#[test]
fn a_block_that_asks_for_something_else_is_reported_and_ignored() {
    let options = naiad::Options::default();
    for src in [
        "classDiagram\n  A <|-- B",
        "mindmap\n  A\n    B",
        "swimlane-beta\n  subgraph S\n    A --> B\n  end",
        "pie\n  \"A\": 1",
    ] {
        let with = format!("{BLOCK}{src}");
        assert_eq!(codes(&with), ["NAIAD_LAYOUT"], "{src}");
        assert_eq!(
            naiad::render(src, &options).unwrap(),
            naiad::render(&with, &options).unwrap()
        );
    }
    let flow = "flowchart TB\n  A --> B";
    for (front, code) in [
        ("naiad:\n  layout: nope", "NAIAD_LAYOUT"),
        ("naiad: pinned", "NAIAD_BLOCK"),
    ] {
        assert_eq!(codes(&format!("---\n{front}\n---\n{flow}")), [code]);
    }
    assert!(codes(&format!("---\nnaiad:\n---\n{flow}")).is_empty());
}

/// Mermaid reads `config.layout`, so naiad's own layout has no name there.
#[test]
fn the_layout_key_does_not_switch_it_on() {
    let src = "flowchart TB\n  A --> B\n";
    let named = format!("---\nconfig:\n  layout: pinned\n---\n{src}");
    assert_eq!(codes(&named), ["LAYOUT_UNKNOWN"]);
}

#[test]
fn path_controls_are_silent_without_the_layout() {
    let options = naiad::Options::default();
    let plain = "flowchart TB\n  A e1@--> B\n";
    let steered = format!("{plain}  e1@{{ from: left, to: nowhere, via: [[400, 90]] }}\n");
    assert_eq!(
        naiad::render(plain, &options).unwrap(),
        naiad::render(&steered, &options).unwrap()
    );
    assert!(codes(&steered).is_empty());
    let pinned = format!("{BLOCK}{steered}");
    assert_eq!(codes(&pinned), ["EDGE_PATH_INVALID"]);
}

#[test]
fn a_point_in_a_box_is_reported() {
    let src = "---\nnaiad:\n  layout: pinned\n---\nflowchart TB\n  A e1@--> B\n  C\n  \
               A@{ x: 0, y: 0 }\n  B@{ x: 600, y: 0 }\n  C@{ x: 300, y: 0 }\n  \
               e1@{ via: [[320, 10]] }\n";
    assert_eq!(codes(src), ["PINNED_PATH_IGNORED"]);
}
