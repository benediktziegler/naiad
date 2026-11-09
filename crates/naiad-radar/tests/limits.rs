//! naiad's own limits: Mermaid 12 has none, so these inputs have no upstream output. Each
//! must fail with a diagnostic or render, quickly.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::text::TableMeasurer;
use naiad_core::{Error, Severity};
use naiad_radar::{NODE_LIMIT, RadarConfig, render_svg};

const QUICK: Duration = Duration::from_secs(5);

fn render(src: &str, config: &RadarConfig) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_svg(src, config, &TableMeasurer, "naiad");
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    r
}

fn error_codes(r: Result<String, Error>) -> Vec<String> {
    match r {
        Err(Error::Parse { diagnostics }) => diagnostics
            .into_iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| d.code)
            .collect(),
        other => panic!("expected a parse error, got {other:?}"),
    }
}

fn axes(n: usize) -> String {
    (0..n)
        .map(|i| format!("a{i}"))
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn too_many_axes() {
    let src = format!("radar-beta\naxis {}\n", axes(NODE_LIMIT + 1));
    assert_eq!(
        error_codes(render(&src, &RadarConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn too_many_values() {
    let n = 1_000;
    let mut src = format!("radar-beta\naxis {}\n", axes(n));
    let values = vec!["1"; n].join(", ");
    for i in 0..NODE_LIMIT / n {
        let _ = writeln!(src, "curve c{i}{{{values}}}");
    }
    assert_eq!(
        error_codes(render(&src, &RadarConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn named_values_count_once_per_axis() {
    // Few values written, but each curve gets one per (repeated) axis.
    let n = 1_000;
    let mut src = format!("radar-beta\naxis {}\n", vec!["a"; n].join(", "));
    for i in 0..60 {
        let _ = writeln!(src, "curve c{i}{{a 1}}");
    }
    assert_eq!(
        error_codes(render(&src, &RadarConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn polygon_corners_count() {
    let n = 2_000;
    let src = format!(
        "radar-beta\naxis {}\ngraticule polygon\nticks 32\n",
        axes(n)
    );
    assert_eq!(
        error_codes(render(&src, &RadarConfig::default())),
        ["NODE_LIMIT"]
    );
    let src = format!("radar-beta\naxis {}\nticks 32\n", axes(n));
    render(&src, &RadarConfig::default()).expect("circles render");
}

#[test]
fn named_values_are_found_quickly() {
    // Each curve names every axis, in reverse order.
    let n = 1_400;
    let mut src = format!("radar-beta\naxis {}\ncurve c{{", axes(n));
    src.push_str(
        &(0..n)
            .rev()
            .map(|i| format!("a{i}: {i}"))
            .collect::<Vec<_>>()
            .join(", "),
    );
    src.push_str("}\ngraticule polygon\nticks 32\n");
    render(&src, &RadarConfig::default()).expect("renders");
}

#[test]
fn extreme_numbers() {
    for src in [
        format!(
            "radar-beta\naxis a, b, c\ncurve x{{{}, 1, 2}}\n",
            "9".repeat(400)
        ),
        "radar-beta\naxis a, b, c\ncurve x{0, 0, 0}\n".to_owned(),
        format!(
            "radar-beta\naxis a, b, c\ncurve x{{1, 2, 3}}\nmax {}\n",
            "9".repeat(400)
        ),
        "radar-beta\naxis a, b, c\ncurve x{1, 2, 3}\nmin 5\nmax 2\nticks 999999\n".to_owned(),
    ] {
        let svg = render(&src, &RadarConfig::default()).expect("renders");
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{svg}");
    }
}

#[test]
fn extreme_config() {
    let src = "radar-beta\naxis a, b, c\ncurve x{1, 2, 3}\n";
    for c in [
        serde_json::json!({"width": 1e300, "height": -1, "curveTension": 1e9}),
        serde_json::json!({"width": 0, "height": 0, "marginTop": 0, "axisScaleFactor": -100}),
        serde_json::json!({"width": 10000, "height": 10000, "axisLabelFactor": 100}),
    ] {
        let config: RadarConfig = serde_json::from_value(c).unwrap();
        render(src, &config).expect("renders");
    }
}
