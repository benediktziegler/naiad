//! Compares `naiad_marked::html` with mermaid 12's label sanitizing and a browser's reading of
//! the label span, as jsdom and DOMPurify do them: `conformance/experimental/marked/labels.json`
//! (written by `conformance/experimental/tools/labels.mjs`).

use std::path::Path;

use naiad_marked::html::{purify, to_label};
use serde_json::Value;

#[test]
fn matches_dompurify_and_jsdom() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../conformance/experimental/marked/labels.json");
    let cases: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(path).expect("labels.json")).expect("json");
    assert!(cases.len() > 1000);
    let mut failures = Vec::new();
    for c in &cases {
        let input = c["input"].as_str().expect("input");
        let purified = purify(input);
        if purified != c["purified"].as_str().expect("purified") {
            failures.push(format!(
                "purify {input:?}: want {:?}, got {purified:?}",
                c["purified"]
            ));
        }
        let label = to_label(&purify(input));
        if label != c["label"].as_str().expect("label") {
            failures.push(format!(
                "label {input:?}: want {:?}, got {label:?}",
                c["label"]
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        cases.len(),
        failures[..failures.len().min(40)].join("\n")
    );
}
