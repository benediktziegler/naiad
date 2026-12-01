//! Behaviour upstream does not define: large inputs render quickly, and no config value
//! panics.

use std::time::{Duration, Instant};

use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_radar::{RadarConfig, render_preprocessed};
use serde_json::{Value, json};

/// No integrator limits: these inputs test naiad's own speed and caps.
fn unlimited() -> ThemeConfig {
    ThemeConfig {
        limits: naiad_core::limits::Limits::NONE,
        ..ThemeConfig::default()
    }
}

fn render(src: &str, config: &RadarConfig) -> Result<String, naiad_core::Error> {
    let pre = preprocess(src);
    render_preprocessed(src, &pre, config, &unlimited(), &TableMeasurer, "limits").map(|r| r.svg)
}

#[test]
fn large_charts_render_quickly() {
    let n = 2_000;
    let mut src = String::from("radar-beta\n  axis ");
    src.push_str(
        &(0..n)
            .map(|i| format!("a{i}"))
            .collect::<Vec<_>>()
            .join(", "),
    );
    src.push('\n');
    for c in 0..20 {
        // Named entries, in reverse, so that each is looked up by axis.
        let entries: Vec<String> = (0..n)
            .rev()
            .map(|i| format!("a{i}: {}", (i + c) % 7))
            .collect();
        src.push_str(&format!("  curve c{c}{{{}}}\n", entries.join(", ")));
    }
    src.push_str("  ticks 32\n");
    let start = Instant::now();
    let svg = render(&src, &RadarConfig::default()).unwrap();
    assert!(svg.contains("radarCurve-7"));
    assert!(
        start.elapsed() < Duration::from_secs(20),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn many_curves_of_named_values_stay_linear() {
    // Every curve misses all but one of 20,000 axes: an error each, found without walking
    // the axes once per curve.
    let n = 20_000;
    let mut src = String::from("radar-beta\n  axis ");
    src.push_str(
        &(0..n)
            .map(|i| format!("a{i}"))
            .collect::<Vec<_>>()
            .join(", "),
    );
    src.push('\n');
    for c in 0..n {
        src.push_str(&format!("  curve c{c}{{a{}: 1}}\n", c % 7));
    }
    let start = Instant::now();
    let (_, diagnostics) =
        naiad_radar::parse_with_limits(&src, None, &naiad_core::limits::Limits::NONE);
    assert_eq!(diagnostics.len(), n);
    assert!(
        diagnostics[0]
            .message
            .starts_with("Missing entry for axis a")
    );
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn no_config_value_panics() {
    let src = "radar-beta\n  title T\n  axis a, b, c\n  curve x{1, 2, 3}\n  curve y{3, 1, 2}\n";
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
        json!(" "),
        json!("1e400"),
        json!([]),
        json!({}),
    ];
    let keys = [
        "useMaxWidth",
        "width",
        "height",
        "marginTop",
        "marginRight",
        "marginBottom",
        "marginLeft",
        "axisScaleFactor",
        "axisLabelFactor",
        "curveTension",
    ];
    for key in keys {
        for v in &values {
            let mut section = serde_json::Map::new();
            section.insert(key.to_owned(), v.clone());
            let config: RadarConfig = serde_json::from_value(Value::Object(section)).unwrap();
            match render(src, &config) {
                Ok(svg) => assert!(!svg.contains("NaN"), "{key} = {v}: {svg}"),
                // A canvas past a double: upstream's `Cannot write the number Infinity`.
                Err(naiad_core::Error::Internal { message }) => {
                    assert!(
                        message.starts_with("Cannot write"),
                        "{key} = {v}: {message}"
                    );
                }
                Err(e) => panic!("{key} = {v}: {e:?}"),
            }
        }
    }
}
