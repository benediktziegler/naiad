//! Behaviour upstream does not define: large inputs render quickly, and no config value
//! panics or writes a non-finite number.

use std::time::{Duration, Instant};

use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_cynefin::{CynefinConfig, render_preprocessed};
use serde_json::{Value, json};

/// No integrator limits: these inputs test naiad's own speed and caps.
fn unlimited() -> ThemeConfig {
    ThemeConfig {
        limits: naiad_core::limits::Limits::NONE,
        ..ThemeConfig::default()
    }
}

fn render(src: &str, config: &CynefinConfig) -> Result<String, naiad_core::Error> {
    let pre = preprocess(src);
    render_preprocessed(src, &pre, config, &unlimited(), &TableMeasurer, "limits").map(|r| r.svg)
}

#[test]
fn large_diagrams_render_quickly() {
    let mut src = String::from("cynefin-beta\n");
    for d in ["complex", "complicated", "clear", "chaotic", "confusion"] {
        src.push_str(&format!("  {d}\n"));
        for i in 0..4_000 {
            src.push_str(&format!("    \"item {i}\"\n"));
        }
    }
    for i in 0..4_000 {
        src.push_str(&format!("  complex --> clear : \"step {i}\"\n"));
    }
    let start = Instant::now();
    let svg = render(&src, &CynefinConfig::default()).unwrap();
    assert!(svg.contains("+3997 more"));
    assert!(
        start.elapsed() < Duration::from_secs(20),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn no_config_value_panics() {
    let src = "cynefin-beta\n  title T\n  complex\n    \"a\"\n  confusion\n    \"b\"\n  complex --> clear : \"x\"\n";
    let values = [
        json!(null),
        json!(true),
        json!(false),
        json!(0),
        json!(-1),
        json!(0.5),
        json!(1),
        json!(50),
        json!(1e15),
        json!(1e154),
        json!(1e300),
        json!(f64::MAX),
        json!(-f64::MAX),
        json!("12"),
        json!([]),
        json!({}),
    ];
    let keys = [
        "useMaxWidth",
        "width",
        "height",
        "padding",
        "showDomainDescriptions",
        "boundaryAmplitude",
        "seed",
    ];
    for key in keys {
        for v in &values {
            let mut section = serde_json::Map::new();
            section.insert(key.to_owned(), v.clone());
            let config: CynefinConfig = serde_json::from_value(Value::Object(section)).unwrap();
            let svg = render(src, &config).unwrap_or_else(|e| panic!("{key} = {v}: {e:?}"));
            assert!(
                !svg.contains("NaN") && !svg.contains("Infinity"),
                "{key} = {v}: {svg}"
            );
        }
    }
    // Sizes that pass the check but overflow when written with two decimals are written as
    // `Infinity`, as upstream writes them (`configured/cynefin/config-huge`).
    let config: CynefinConfig =
        serde_json::from_value(json!({"width": 1e307, "height": 1e307, "padding": 1e306})).unwrap();
    assert!(
        render(src, &config)
            .unwrap()
            .contains("viewBox=\"0 0 Infinity Infinity\"")
    );
}
