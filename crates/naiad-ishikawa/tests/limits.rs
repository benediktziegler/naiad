//! Behaviour upstream does not define: very deep and very wide diagrams render without
//! recursion or quadratic work (upstream has no limits for ishikawa).

use naiad_core::ascii::AsciiOptions;
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_ishikawa::{
    IshikawaConfig, parse_with_limits, render_ascii_preprocessed, render_preprocessed,
};
use std::time::Instant;

/// No integrator limits: these inputs test naiad's own speed and caps.
fn unlimited() -> ThemeConfig {
    ThemeConfig {
        limits: naiad_core::limits::Limits::NONE,
        ..ThemeConfig::default()
    }
}

fn render(src: &str) -> (String, String) {
    let pre = preprocess(src);
    let theme = unlimited();
    let svg = render_preprocessed(
        src,
        &pre,
        &IshikawaConfig::default(),
        &theme,
        &TableMeasurer,
        "x",
    )
    .unwrap()
    .svg;
    let text = render_ascii_preprocessed(src, &pre, &theme, &AsciiOptions::default(), "x")
        .unwrap()
        .text;
    (svg, text)
}

#[test]
fn deep_chains_do_not_recurse() {
    // Each line one deeper than the last: a chain 3,000 causes deep.
    let mut src = String::from("ishikawa\nEffect\n");
    for i in 0..3_000 {
        src.push_str(&" ".repeat(i + 1));
        src.push_str("c\n");
    }
    let started = Instant::now();
    let (model, diagnostics) = parse_with_limits(&src, None, &naiad_core::limits::Limits::NONE);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(model.causes.len(), 3_000);
    assert_eq!(model.causes[2_999].level, 3_000);
    let (svg, text) = render(&src);
    assert!(svg.ends_with("</svg>"));
    assert_eq!(text.lines().count(), 3 + 3_000);
    // Dropping the model must not recurse either.
    drop(model);
    assert!(started.elapsed().as_secs() < 30);
}

#[test]
fn wide_diagrams_render() {
    let mut src = String::from("ishikawa\nEffect\n");
    for i in 0..5_000 {
        src.push_str(&format!("  cause {i}\n    sub {i}\n"));
    }
    let started = Instant::now();
    let (svg, text) = render(&src);
    assert!(svg.contains("sub 4999"));
    assert!(text.ends_with("sub 4999"));
    assert!(started.elapsed().as_secs() < 30);
}

#[test]
fn padding_overflow_is_an_error() {
    let src = "ishikawa\nEffect\n  a\n";
    let config: IshikawaConfig =
        serde_json::from_value(serde_json::json!({"diagramPadding": 1e308})).unwrap();
    let r = render_preprocessed(
        src,
        &preprocess(src),
        &config,
        &ThemeConfig::default(),
        &TableMeasurer,
        "x",
    );
    assert!(
        matches!(r, Err(naiad_core::Error::Internal { .. })),
        "{r:?}"
    );
}
