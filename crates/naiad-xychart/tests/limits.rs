//! naiad's own robustness checks: upstream has no limits, so these inputs have no upstream
//! output. Each must render or fail with an error, quickly, and no config value panics.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::Error;
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_xychart::{XyChartConfig, render_preprocessed};
use serde_json::{Value, json};

const QUICK: Duration = Duration::from_secs(10);

/// No integrator limits: these inputs test naiad's own speed and caps.
fn unlimited() -> ThemeConfig {
    ThemeConfig {
        limits: naiad_core::limits::Limits::NONE,
        ..ThemeConfig::default()
    }
}

fn render(src: &str, config: &XyChartConfig) -> Result<String, Error> {
    let start = Instant::now();
    let pre = preprocess(src);
    let r = render_preprocessed(src, &pre, config, &unlimited(), &TableMeasurer, "naiad")
        .map(|r| r.svg);
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    r
}

fn values(n: usize) -> String {
    (0..n)
        .map(|i| (i % 97).to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn config(v: Value) -> XyChartConfig {
    serde_json::from_value(v).unwrap()
}

/// 10^300 written out.
fn big() -> String {
    format!("1{}", "0".repeat(300))
}

#[test]
fn many_points_lay_out_quickly() {
    let cats: Vec<String> = (0..20_000).map(|i| format!("category {i}")).collect();
    let src = format!(
        "xychart\nx-axis [{}]\nbar [{}]\nline [{}]\n",
        cats.join(", "),
        values(20_000),
        values(20_000)
    );
    render(&src, &config(json!({"showDataLabel": true}))).unwrap();
    render(
        &src,
        &config(json!({"xAxis": {"labelRotation": 45}, "chartOrientation": "horizontal"})),
    )
    .unwrap();
    let mut src = String::from("xychart\n");
    for i in 0..2_000 {
        let _ = writeln!(src, "bar \"plot {i}\" [{}]", values(10));
    }
    render(
        &src,
        &config(json!({"showDataLabel": true, "width": 100000})),
    )
    .unwrap();
}

#[test]
fn data_labels_fit_quickly_on_any_bar() {
    let src = format!("xychart\nbar [{}]\n", values(5_000));
    for (w, h) in [(1e300, 1e300), (1e15, 10.0), (10.0, 1e15), (1e6, 1e6)] {
        for o in ["vertical", "horizontal"] {
            let c = config(
                json!({"showDataLabel": true, "width": w, "height": h, "chartOrientation": o}),
            );
            let _ = render(&src, &c);
        }
    }
}

#[test]
fn extreme_ranges_and_text() {
    let long = "w".repeat(200_000);
    let b = big();
    for src in [
        format!("xychart\ny-axis -{b} --> {b}\nline [{b}, -{b}, 0]\n"),
        format!("xychart\ny-axis 0 --> 1{b}{b}\nbar [1]\n"),
        format!("xychart\nx-axis -{b} --> {b}\nbar [1, 2]\n"),
        "xychart\nx-axis 5 --> 5\ny-axis 3 --> 3\nbar [3, 3]\n".to_owned(),
        "xychart\ny-axis 0.0000001 --> 0.0000002\nline [0.00000015]\n".to_owned(),
        format!("xychart\ntitle \"{long}\"\nx-axis [\"{long}\"]\nbar [1]\n"),
        format!("xychart\ntitle {long}\nbar \"{long}\" [1]\n"),
        format!("xychart\nline [{}]\n", "1 \"x\", ".repeat(5_000) + "1"),
    ] {
        let _ = render(&src, &XyChartConfig::default());
    }
}

#[test]
fn no_config_value_panics() {
    let src = "---\ntitle: T\n---\nxychart\n  x-axis \"X\" [a, b, c]\n  y-axis \"Y\" 0 --> 10\n  bar \"B\" [1, 5, 9]\n  line \"L\" [2 \"p\", 4, 8]\n";
    let values = [
        json!(null),
        json!(true),
        json!(false),
        json!(0),
        json!(-1),
        json!(1e300),
        json!(-1e300),
        json!(f64::MAX),
        json!("x"),
        json!("12"),
        json!("-1e308"),
        json!([1]),
        json!({"a": 1}),
    ];
    let keys = [
        "useMaxWidth",
        "width",
        "height",
        "titleFontSize",
        "titlePadding",
        "showDataLabel",
        "showDataLabelOutsideBar",
        "showTitle",
        "showLegend",
        "legendFontSize",
        "legendPadding",
        "chartOrientation",
        "plotReservedSpacePercent",
        "xAxis",
        "yAxis",
    ];
    let axis_keys = [
        "showLabel",
        "labelFontSize",
        "labelPadding",
        "showTitle",
        "titleFontSize",
        "titlePadding",
        "showTick",
        "tickLength",
        "tickWidth",
        "showAxisLine",
        "axisLineWidth",
        "labelRotation",
    ];
    for v in &values {
        for key in keys {
            let _ = render(src, &config(json!({ key: v, "showDataLabel": true })));
        }
        for key in axis_keys {
            for axis in ["xAxis", "yAxis"] {
                let _ = render(src, &config(json!({ axis: { key: v } })));
            }
        }
    }
    let themes = [
        json!({"fontSize": "1e308px", "fontFamily": ""}),
        json!({"xyChartPlotColorPalette": [], "plotColorArray": "x"}),
        json!({"xyChart": {"plotColorPalette": 5}, "fontWeight": "1e9"}),
    ];
    for t in themes {
        let theme = ThemeConfig {
            variables: t.as_object().cloned(),
            ..ThemeConfig::default()
        };
        let _ = render_preprocessed(
            src,
            &preprocess(src),
            &XyChartConfig::default(),
            &theme,
            &TableMeasurer,
            "naiad",
        );
    }
}
