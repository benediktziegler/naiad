//! Behaviour upstream does not define: large inputs render quickly, sizes that would shrink
//! for ever stop, and no config value panics.

use std::time::{Duration, Instant};

use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_treemap::{TreemapConfig, render_preprocessed};
use serde_json::{Value, json};

/// No integrator limits: these inputs test naiad's own speed and caps.
fn unlimited() -> ThemeConfig {
    ThemeConfig {
        limits: naiad_core::limits::Limits::NONE,
        ..ThemeConfig::default()
    }
}

fn render(src: &str, config: &TreemapConfig) -> Result<String, naiad_core::Error> {
    let pre = preprocess(src);
    render_preprocessed(src, &pre, config, &unlimited(), &TableMeasurer, "limits").map(|r| r.svg)
}

fn quick(src: &str, config: &TreemapConfig) -> Result<String, naiad_core::Error> {
    let start = Instant::now();
    let r = render(src, config);
    assert!(
        start.elapsed() < Duration::from_secs(20),
        "{:?}",
        start.elapsed()
    );
    r
}

#[test]
fn many_rows_render_quickly() {
    let mut src = String::from("treemap\n");
    for s in 0..200 {
        src.push_str(&format!("\"S{s}\"\n"));
        for l in 0..100 {
            src.push_str(&format!("  \"L{s} {l} a longer name\": {}\n", l % 9 + 1));
        }
    }
    let svg = quick(&src, &TreemapConfig::default()).unwrap();
    assert!(svg.contains("leaf19999"));
}

#[test]
fn deep_trees_render_quickly() {
    // An indent per level: the source grows with the square of the depth (1 MB here), and so do the name paths.
    let mut src = String::from("treemap\n");
    for d in 0..1_500 {
        src.push_str(&" ".repeat(d));
        src.push_str("\"x\"\n");
    }
    src.push_str(&" ".repeat(1_500));
    src.push_str("\"leaf\": 1\n");
    let svg = quick(&src, &TreemapConfig::default()).unwrap();
    assert!(svg.starts_with("<svg"));
}

#[test]
fn huge_class_font_sizes_stop_shrinking() {
    for size in [
        "100000000px",
        "1e9px",
        "999999999999999999999999px",
        &format!("{}px", "9".repeat(400)),
        "1000000000000em",
    ] {
        let src = format!("treemap\n\"A\": 1:::big\n\"B\": 2:::big\nclassDef big font-size:{size}");
        let svg = quick(&src, &TreemapConfig::default()).unwrap();
        assert!(svg.starts_with("<svg"), "{size}");
    }
}

#[test]
fn long_names_truncate_quickly() {
    let name = "word ".repeat(20_000);
    let src = format!("treemap\n\"{name}\"\n  \"{name}\": 1\n  \"b\": 2");
    let svg = quick(&src, &TreemapConfig::default()).unwrap();
    assert!(svg.contains("..."));
}

#[test]
fn no_config_value_panics() {
    let values = [
        json!(null),
        json!(true),
        json!(false),
        json!(0),
        json!(-1),
        json!(1e308),
        json!(1e-308),
        json!(f64::MAX),
        json!("12"),
        json!(" "),
        json!("Infinity"),
        json!("x"),
        json!([]),
        json!({}),
        json!(""),
        json!("$,.2f"),
        json!("~s"),
        json!(".1000f"),
    ];
    let src = "treemap\ntitle T\n\"A\"\n  \"B\": 1\n  \"C\": 2.5\n\"D\": 1000000";
    for key in [
        "useMaxWidth",
        "padding",
        "diagramPadding",
        "showValues",
        "nodeWidth",
        "nodeHeight",
        "borderWidth",
        "valueFontSize",
        "labelFontSize",
        "valueFormat",
    ] {
        for v in &values {
            let mut o = serde_json::Map::new();
            o.insert(key.into(), v.clone());
            let config: TreemapConfig = serde_json::from_value(Value::Object(o)).unwrap();
            match quick(src, &config) {
                Ok(svg) => assert!(svg.starts_with("<svg"), "{key} {v}"),
                // A canvas past the largest double cannot be written.
                Err(naiad_core::Error::Internal { message }) => {
                    assert!(message.contains("Cannot write"), "{key} {v}: {message}")
                }
                Err(e) => panic!("{key} {v}: {e:?}"),
            }
        }
    }
}

#[test]
fn long_name_paths_are_a_limit() {
    // Every id repeats its ancestors' names: 1,000 levels of 2,000-byte names would write
    // gigabytes.
    let name = "n".repeat(2_000);
    let mut src = String::from("treemap\n");
    for d in 0..1_000 {
        src.push_str(&format!("{}\"{name}\"\n", " ".repeat(d)));
    }
    src.push_str(&format!("{}\"leaf\": 1\n", " ".repeat(1_000)));
    match quick(&src, &TreemapConfig::default()) {
        Err(naiad_core::Error::Parse { diagnostics }) => {
            assert!(diagnostics.iter().any(|d| d.code == "NODE_LIMIT"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn many_classes_are_looked_up_quickly() {
    let n = 50_000;
    let mut src = String::from("treemap\n");
    for i in 0..n {
        src.push_str(&format!("\"a{i}\": 1:::c{i}\n"));
    }
    for i in 0..n {
        src.push_str(&format!("classDef c{i} fill:red\n"));
    }
    let svg = quick(&src, &TreemapConfig::default()).unwrap();
    assert!(svg.contains("c49999"));
}
