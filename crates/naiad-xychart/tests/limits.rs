//! naiad's own limits: Mermaid 12 has none, so these inputs have no upstream output. Each
//! must fail with a diagnostic or render, quickly.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::text::TableMeasurer;
use naiad_core::{Error, Severity};
use naiad_xychart::{NODE_LIMIT, XyChartConfig, render_svg};

const QUICK: Duration = Duration::from_secs(5);

fn render(src: &str, config: &XyChartConfig) -> Result<String, Error> {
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

fn values(n: usize) -> String {
    (0..n)
        .map(|i| (i % 97).to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn too_many_points() {
    let src = format!("xychart\nbar [{}]\n", values(NODE_LIMIT + 1));
    assert_eq!(
        error_codes(render(&src, &XyChartConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn too_many_points_over_plots() {
    let mut src = String::from("xychart\n");
    for _ in 0..=NODE_LIMIT / 100 {
        let _ = writeln!(src, "line [{}]", values(100));
    }
    assert_eq!(
        error_codes(render(&src, &XyChartConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn too_many_categories() {
    let cats: Vec<String> = (0..=NODE_LIMIT).map(|i| format!("c{i}")).collect();
    let src = format!("xychart\nx-axis [{}]\nbar [1]\n", cats.join(", "));
    assert_eq!(
        error_codes(render(&src, &XyChartConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn too_many_plots_over_categories() {
    // Each plot gets a point per category: 5,000 categories and two one-point plots are
    // 10,002 points and categories.
    let cats: Vec<String> = (0..5_000).map(|i| format!("c{i}")).collect();
    let src = format!("xychart\nx-axis [{}]\nbar [1]\nline [2]\n", cats.join(", "));
    assert_eq!(
        error_codes(render(&src, &XyChartConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn many_categories_lay_out_quickly() {
    let cats: Vec<String> = (0..NODE_LIMIT / 2 - 1).map(|i| format!("c{i}")).collect();
    let src = format!("xychart\nx-axis [{}]\nline [1]\n", cats.join(", "));
    assert!(render(&src, &XyChartConfig::default()).is_ok());
    let config = XyChartConfig {
        x_axis: naiad_xychart::AxisConfig {
            label_rotation: 45.0,
            ..Default::default()
        },
        ..XyChartConfig::default()
    };
    let cats: Vec<String> = (0..NODE_LIMIT / 2 - 1)
        .map(|i| format!("a long category label {i}"))
        .collect();
    let src = format!("xychart\nx-axis [{}]\nbar [1]\n", cats.join(", "));
    assert!(render(&src, &config).is_ok());
}

#[test]
fn the_most_points_lay_out_quickly() {
    let config = XyChartConfig {
        show_data_label: true,
        width: 100_000.0,
        height: 100_000.0,
        ..XyChartConfig::default()
    };
    let n = NODE_LIMIT / 2;
    let src = format!(
        "xychart horizontal\nbar [{}]\nline [{}]\n",
        values(n),
        values(n)
    );
    assert!(render(&src, &config).is_ok());
    let src = format!(
        "xychart\nx-axis 0 --> {big}\nbar [{}]\n",
        values(NODE_LIMIT),
        big = big()
    );
    let r = render(&src, &config);
    assert!(r.is_ok(), "{r:?}");
}

/// 10^300 (the grammar has no exponents).
fn big() -> String {
    format!("1{}", "0".repeat(300))
}

#[test]
fn extreme_ranges_and_text() {
    let long = "w".repeat(200_000);
    let b = big();
    for src in [
        format!("xychart\ny-axis -{b} --> {b}\nline [{b}, -{b}, 0]\n"),
        format!("xychart\ny-axis 0 --> 1{b}{b}\nbar [1]\n"),
        "xychart\nx-axis 5 --> 5\ny-axis 3 --> 3\nbar [3, 3]\n".to_owned(),
        "xychart\ny-axis 0.0000001 --> 0.0000002\nline [0.00000015]\n".to_owned(),
        format!("xychart\ntitle \"{long}\"\nx-axis [\"{long}\"]\nbar [1]\n"),
        format!("xychart\ntitle {long}\nbar \"{long}\" [1]\n"),
    ] {
        let r = render(&src, &XyChartConfig::default());
        assert!(r.is_ok(), "{r:?}");
    }
}
