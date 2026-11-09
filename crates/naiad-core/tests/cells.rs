//! Checks the cell measurer and glyph junctions against upstream's `core/ascii` on
//! `conformance/text/cells.json` (regenerate with `node conformance/tools/ascii.mjs`).

use naiad_core::ascii::{graphemes, junction};
use serde_json::Value;

fn fixture() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../conformance/text/cells.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("json")
}

#[test]
fn graphemes_match_upstream() {
    let mut failures = Vec::new();
    for case in fixture()["cells"].as_array().unwrap() {
        let text = case["text"].as_str().unwrap();
        let want: Vec<(String, usize)> = case["graphemes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| {
                (
                    g[0].as_str().unwrap().to_owned(),
                    g[1].as_u64().unwrap() as usize,
                )
            })
            .collect();
        let got: Vec<(String, usize)> = graphemes(text)
            .into_iter()
            .map(|g| (g.text.to_owned(), g.width))
            .collect();
        if got != want {
            failures.push(format!("{text:?}: got {got:?}, want {want:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn junctions_match_upstream() {
    let mut failures = Vec::new();
    for j in fixture()["junctions"].as_array().unwrap() {
        let (a, b, want) = (
            j[0].as_str().unwrap(),
            j[1].as_str().unwrap(),
            j[2].as_str().unwrap(),
        );
        let got = junction(a, b);
        if got != want {
            failures.push(format!("{a} + {b}: got {got}, want {want}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
