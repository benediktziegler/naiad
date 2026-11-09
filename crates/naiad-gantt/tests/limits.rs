//! naiad's own limits: Mermaid 12 has none, so these inputs have no upstream output. Each
//! must fail with a diagnostic or render, quickly.

use std::time::{Duration, Instant};

use naiad_core::text::TableMeasurer;
use naiad_core::{Error, Severity};
use naiad_gantt::{GanttConfig, render_svg};

const QUICK: Duration = Duration::from_secs(5);

fn render(src: &str) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_svg(src, &GanttConfig::default(), &TableMeasurer, "naiad");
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

#[test]
fn too_many_tasks() {
    let mut src = String::from("gantt\n");
    for _ in 0..=naiad_gantt::NODE_LIMIT {
        src.push_str("T :2024-01-01, 1d\n");
    }
    assert_eq!(error_codes(render(&src)), ["NODE_LIMIT"]);
}

#[test]
fn excludes_are_checked_within_a_budget_for_the_whole_chart() {
    let mut src = String::from("gantt\n  excludes 2099-01-01\n");
    for _ in 0..100 {
        src.push_str("T :2000-01-01, 540y\n");
    }
    src.push_str("b :b, after c, 1d\nc :c, after b, 1d\n");
    assert_eq!(error_codes(render(&src)), ["GANTT_LIMIT"]);
}

#[test]
fn excludes_with_a_long_date_format_are_checked_within_a_budget() {
    // Found by fuzzing: every checked day formats the date with `dateFormat`.
    let k = "K".repeat(12_000);
    let src = format!(
        "gantt\n  dateFormat YYYY-MM-DD{k}\n  excludes weekends, xyz\n  A :a, 2024-01-01{k}, 9000d\n  B :b, 2024-01-01{k}, 9000d\n"
    );
    assert_eq!(error_codes(render(&src)), ["GANTT_LIMIT"]);
}

#[test]
fn long_excludes_lists_are_checked_within_a_budget() {
    // Every checked day is compared with every `excludes` entry.
    let excludes: Vec<String> = (0..3_000).map(|i| format!("a{i}")).collect();
    let mut src = format!("gantt\n  excludes {}\n", excludes.join(","));
    for _ in 0..20 {
        src.push_str("T :2000-01-01, 27y\n");
    }
    assert_eq!(error_codes(render(&src)), ["GANTT_LIMIT"]);
}

#[test]
fn unclosed_tags_are_linear() {
    let src = format!(
        "gantt\n  title {}\n  T :2024-01-01, 1d\n",
        "<a".repeat(100_000)
    );
    assert!(render(&src).is_ok());
    let src = format!(
        "gantt\n  title <a {}>\n  T :2024-01-01, 1d\n",
        "=\"".repeat(100_000)
    );
    assert!(render(&src).is_ok());
}

#[test]
fn week_ticks_over_a_long_chart_fall_back() {
    let src = "gantt\n  tickInterval 2800week\n  A :a, 2000-01-01, 270000y\n";
    let pre = naiad_core::preprocess::preprocess(src);
    let start = Instant::now();
    let r = naiad_gantt::render_preprocessed(
        src,
        &pre,
        &GanttConfig::default(),
        &naiad_core::theme::ThemeConfig::default(),
        &TableMeasurer,
        "naiad",
    )
    .expect("renders");
    assert!(start.elapsed() < QUICK);
    assert!(
        r.warnings
            .iter()
            .any(|w| w.code == "GANTT_TICK_INTERVAL_IGNORED")
    );
}
