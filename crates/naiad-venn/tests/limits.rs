//! naiad's own robustness checks: upstream has no limits, so these inputs have no upstream
//! output. Each must render or fail with an error (`LAYOUT_LIMIT` when the solve would take
//! too long), quickly, and no config value panics.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::Error;
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_venn::{VennConfig, render_preprocessed, render_svg};
use serde_json::{Value, json};

const QUICK: Duration = Duration::from_secs(10);

fn render(src: &str, config: &VennConfig) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_svg(src, config, &TableMeasurer, "naiad");
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    r
}

fn config(v: Value) -> VennConfig {
    serde_json::from_value(v).unwrap()
}

/// Renders, or fails with `LAYOUT_LIMIT`.
fn renders_or_limit(src: &str, config: &VennConfig) {
    match render(src, config) {
        Ok(_) => {}
        Err(Error::Parse { diagnostics: d }) => {
            assert!(d.iter().any(|d| d.code == "LAYOUT_LIMIT"), "{d:?}");
        }
        Err(e) => panic!("{e:?}"),
    }
}

#[test]
fn many_sets_finish_quickly() {
    for n in [8, 30, 200, 2_000] {
        let mut src = String::from("venn-beta\n");
        for i in 0..n {
            let _ = writeln!(src, "  set S{i}:{}", 1 + i % 7);
        }
        for i in 1..n {
            let _ = writeln!(src, "  union S{},S{i}:1", i - 1);
            let _ = writeln!(src, "    text t{i}");
        }
        renders_or_limit(&src, &VennConfig::default());
    }
}

#[test]
fn many_overlaps_finish_quickly() {
    let n = 40;
    let mut src = String::from("venn-beta\n");
    for i in 0..n {
        let _ = writeln!(src, "  set S{i}:10");
    }
    for i in 0..n {
        for j in i + 1..n {
            let _ = writeln!(src, "  union S{i},S{j}:{}", 1 + (i * j) % 5);
        }
    }
    let _ = writeln!(src, "  union S0,S1,S2:1");
    renders_or_limit(&src, &VennConfig::default());
}

#[test]
fn many_text_nodes_and_long_labels() {
    let mut src = String::from("venn-beta\n  set A\n  set B\n  union A,B\n");
    for i in 0..5_000 {
        let _ = writeln!(src, "    text t{i}[\"{}\"]", "word ".repeat(i % 40));
    }
    let _ = writeln!(src, "  set C[\"{}\"]", "long ".repeat(20_000));
    renders_or_limit(&src, &VennConfig::default());
}

#[test]
fn extreme_sizes_do_not_panic() {
    for (a, b, u) in [
        ("1e308", "1e308", "1e308"),
        ("1e-300", "1e300", "1e-300"),
        ("0.000001", "1", "1"),
        ("5", "5", "5"),
        ("1", "1", "100"),
    ] {
        let src = format!("venn-beta\n  set A:{a}\n  set B:{b}\n  union A,B:{u}\n");
        let _ = render(&src, &VennConfig::default());
    }
}

#[test]
fn any_config_value_renders() {
    let src = "venn-beta\n  title T\n  set A:3\n  set B:2\n  union A,B:1\n    text t\n";
    let values = [
        json!(null),
        json!(0),
        json!(-1),
        json!(1e-300),
        json!(1e308),
        json!(f64::MAX),
        json!("1e400"),
        json!("NaN"),
        json!("Infinity"),
        json!("-Infinity"),
        json!(" 12 "),
        json!("0x10"),
        json!(true),
        json!([1]),
        json!({"a": 1}),
    ];
    for key in [
        "width",
        "height",
        "padding",
        "useDebugLayout",
        "useMaxWidth",
        "theme",
    ] {
        for v in &values {
            let c = config(json!({ key: v, "useDebugLayout": true }));
            let _ = render(src, &c);
        }
    }
    let c = config(json!({"width": 1e308, "height": 1, "padding": 1e308}));
    let _ = render(src, &c);
}

#[test]
fn renders_with_every_theme() {
    let src = "venn-beta\n  set A\n  set B\n  union A,B\n  style A fill:#123456\n";
    for theme in ["dark", "neutral", "forest", "base", "auto", "nope"] {
        let pre = preprocess(src);
        let theme = ThemeConfig {
            theme: Some(theme.to_owned()),
            ..ThemeConfig::default()
        };
        render_preprocessed(
            src,
            &pre,
            &VennConfig::default(),
            &theme,
            &TableMeasurer,
            "naiad",
        )
        .unwrap();
    }
}

#[test]
fn wide_unions_stop_at_the_budget() {
    for n in [2_000, 6_000] {
        let mut src = String::from("venn-beta\n");
        for i in 0..n {
            let _ = writeln!(src, "  set S{i}");
        }
        let ids: Vec<String> = (0..n).map(|i| format!("S{i}")).collect();
        let _ = writeln!(src, "  union {}", ids.join(","));
        renders_or_limit(&src, &VennConfig::default());
    }
}

#[test]
fn many_breaks_in_a_label_are_quick() {
    for piece in ["<br", "<br>", "\\N", "<br \u{a0}"] {
        let src = format!(
            "venn-beta\n  set A[\"{}\"]\n  set B\n  union A,B[\"{}\"]\n",
            piece.repeat(20_000),
            piece.repeat(1_000)
        );
        renders_or_limit(&src, &VennConfig::default());
    }
}
