//! naiad's own robustness checks: inputs upstream renders slowly or not at all. Each must
//! render or fail with an error, quickly, and no config value panics.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::Error;
use naiad_core::text::TableMeasurer;
use naiad_gantt::{GanttConfig, render_svg};
use serde_json::{Value, json};

const QUICK: Duration = Duration::from_secs(10);

fn render(src: &str, config: &GanttConfig) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_svg(src, config, &TableMeasurer, "naiad");
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    r
}

fn config(v: Value) -> GanttConfig {
    serde_json::from_value(v).unwrap()
}

fn codes(e: &Error) -> Vec<String> {
    match e {
        Error::Parse { diagnostics } => diagnostics
            .iter()
            .filter(|d| d.severity == naiad_core::Severity::Error)
            .map(|d| d.code.clone())
            .collect(),
        other => vec![format!("{other:?}")],
    }
}

#[test]
fn excluded_days_stop_at_the_work_limit() {
    let mut src = String::from("gantt\n  dateFormat YYYY-MM-DD\n  excludes weekends\n");
    for i in 0..400 {
        let _ = writeln!(src, "  T{i} :t{i}, 2000-01-01, 9000d");
    }
    let e = render(&src, &GanttConfig::default()).unwrap_err();
    assert_eq!(codes(&e), ["LAYOUT_LIMIT"]);
}

#[test]
fn many_tasks_lay_out_quickly() {
    let mut src = String::from("gantt\n  dateFormat YYYY-MM-DD\n");
    for i in 0..5_000 {
        if i % 50 == 0 {
            let _ = writeln!(src, "  section S{i}");
        }
        let _ = writeln!(
            src,
            "  Task {i} :t{i}, after t{}, 1d",
            (i as usize).saturating_sub(1)
        );
    }
    render(&src, &GanttConfig::default()).unwrap();
    let compact = config(json!({"displayMode": "compact"}));
    let mut src = String::from("gantt\n  dateFormat YYYY-MM-DD\n");
    for i in 0..3_000 {
        let _ = writeln!(src, "  Task {i} :t{i}, 2024-01-01, {}d", 1 + i % 7);
    }
    render(&src, &compact).unwrap();
}

#[test]
fn long_spans_and_fine_ticks_stay_bounded() {
    for (format, span) in [
        ("YYYY-MM-DD", "2000-01-01, 275000-01-01"),
        ("x", "0, 8640000000000000"),
        ("x", "-8640000000000000, 8640000000000000"),
        ("YYYY-MM-DD", "2000-01-01, 100000000d"),
    ] {
        let src = format!("gantt\n  dateFormat {format}\n  excludes weekends\n  A :a, {span}");
        let _ = render(&src, &GanttConfig::default());
        let _ = render(&src, &config(json!({"tickInterval": "1millisecond"})));
        let src = format!("gantt\n  dateFormat {format}\n  tickInterval 1second\n  A :a, {span}");
        let _ = render(&src, &GanttConfig::default());
    }
}

#[test]
fn no_config_value_panics() {
    let src = "gantt\n  title T\n  dateFormat YYYY-MM-DD\n  section S\n  A :a, 2024-01-01, 3d\n  M :milestone, m, after a, 0d\n  V :vert, v, 2024-01-02, 0d";
    let keys = [
        "useMaxWidth",
        "useWidth",
        "titleTopMargin",
        "barHeight",
        "barGap",
        "topPadding",
        "rightPadding",
        "leftPadding",
        "gridLineStartPadding",
        "fontSize",
        "sectionFontSize",
        "numberSectionStyles",
        "axisFormat",
        "tickInterval",
        "topAxis",
        "displayMode",
        "weekday",
        "theme",
    ];
    let values = [
        json!(null),
        json!(0),
        json!(-1),
        json!(1e308),
        json!(-1e308),
        json!(5e-324),
        json!(f64::MAX),
        json!("1e999"),
        json!("NaN"),
        json!("-Infinity"),
        json!("12px"),
        json!(""),
        json!(true),
        json!([1]),
        json!({"a": 1}),
    ];
    for key in keys {
        for v in &values {
            let c = config(json!({ key: v }));
            match render(src, &c) {
                Ok(svg) => assert!(svg.starts_with("<svg"), "{key}={v}"),
                Err(Error::Internal { message }) => {
                    assert!(message.starts_with("Cannot write the number"), "{message}")
                }
                Err(e) => panic!("{key}={v}: {e:?}"),
            }
        }
    }
}

#[test]
fn dated_excludes_reach_the_work_limit_quickly() {
    // Found by fuzzing: an exclude that is no day word formats every day walked.
    for (format, start, days) in [
        ("YYYY-MM-DD", "2000-01-01", 1_600_000),
        ("DD-MM-YYYY", "01-01-2000", 400_000),
    ] {
        let src = format!(
            "gantt\n  dateFormat {format}\n  excludes weekendsJ  section S\n  A :a, {start}, {days}d\n"
        );
        let _ = render(&src, &GanttConfig::default());
    }
}
