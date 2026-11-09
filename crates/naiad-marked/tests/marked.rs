//! Parity with mermaid 12.3.0's `markdownToHTML` over marked 16: every case in
//! `conformance/experimental/marked/cases.json` (written by
//! `conformance/experimental/tools/marked.mjs`) gives the same HTML and the same top-level
//! tokens.

use std::fmt::Write as _;
use std::path::Path;

use naiad_marked::Marked;
use serde_json::Value;

#[test]
fn matches_mermaid_12() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../conformance/experimental/marked/cases.json");
    let cases: Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("cases")).expect("json");
    let mut m = Marked::new(u64::MAX);
    let mut failures = String::new();
    let mut n = 0;
    for case in cases.as_array().expect("cases") {
        let input = case["input"].as_str().expect("input");
        let tokens: Vec<(String, String)> = m
            .lex(input)
            .expect("lexes")
            .iter()
            .map(|t| (t.kind.name().to_owned(), t.raw.clone()))
            .collect();
        let want: Vec<(String, String)> = case["tokens"]
            .as_array()
            .expect("tokens")
            .iter()
            .map(|t| {
                (
                    t[0].as_str().expect("type").to_owned(),
                    t[1].as_str().expect("raw").to_owned(),
                )
            })
            .collect();
        let html = m.to_html(input, true);
        let mut bad = String::new();
        if tokens != want {
            let _ = writeln!(bad, "  tokens: want {want:?}\n          got  {tokens:?}");
        }
        if html.as_deref() != case["html"].as_str() {
            let _ = writeln!(
                bad,
                "  html: want {:?}\n        got  {html:?}",
                case["html"]
            );
        }
        if let Some(w) = case.get("noWrap") {
            let got = m.to_html(input, false);
            if got.as_deref() != w.as_str() {
                let _ = writeln!(bad, "  no wrap: want {w:?}\n           got  {got:?}");
            }
        }
        if !bad.is_empty() {
            n += 1;
            if n <= 30 {
                let _ = writeln!(failures, "--- {input:?}\n{bad}");
            }
        }
    }
    assert!(failures.is_empty(), "{n} cases differ\n{failures}");
}
