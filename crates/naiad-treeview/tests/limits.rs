//! Behaviour upstream does not define: very deep and very wide trees render without
//! recursion or quadratic work (upstream has no limits for treeView), and lengths that
//! overflow are an error rather than a non-finite SVG.

use naiad_core::ascii::AsciiOptions;
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_treeview::{
    TreeViewConfig, parse_with_limits, render_ascii_preprocessed, render_preprocessed,
};
use std::time::Instant;

/// No integrator limits: these inputs test naiad's own speed and caps.
fn unlimited() -> ThemeConfig {
    ThemeConfig {
        limits: naiad_core::limits::Limits::NONE,
        ..ThemeConfig::default()
    }
}

fn render_with(src: &str, config: &TreeViewConfig) -> (String, String) {
    let pre = preprocess(src);
    let theme = unlimited();
    let svg = render_preprocessed(src, &pre, config, &theme, &TableMeasurer, "x")
        .unwrap()
        .svg;
    let text = render_ascii_preprocessed(src, &pre, config, &theme, &AsciiOptions::default(), "x")
        .unwrap()
        .text;
    (svg, text)
}

fn render(src: &str) -> (String, String) {
    render_with(src, &TreeViewConfig::default())
}

#[test]
fn deep_trees_do_not_recurse() {
    // Each line one deeper than the last: a chain of 3,000 directories.
    let mut src = String::from("treeView-beta\n");
    for i in 0..3_000 {
        src.push_str(&" ".repeat(i + 1));
        src.push_str("d/\n");
    }
    let started = Instant::now();
    let (model, diagnostics) = parse_with_limits(&src, None, &naiad_core::limits::Limits::NONE);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(model.nodes.len(), 3_000);
    let (svg, text) = render(&src);
    assert!(svg.ends_with("</svg>"));
    assert_eq!(text.lines().count(), 3_000);
    drop(model);
    assert!(started.elapsed().as_secs() < 30);
}

#[test]
fn deep_box_drawing_trees_render() {
    let mut src = String::from("treeView-beta\nroot/\n");
    for i in 0..2_000 {
        src.push_str(&"    ".repeat(i));
        src.push_str("└── d/\n");
    }
    let started = Instant::now();
    let (model, diagnostics) = parse_with_limits(&src, None, &naiad_core::limits::Limits::NONE);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(model.nodes.len(), 2_001);
    let (svg, _) = render(&src);
    assert!(svg.ends_with("</svg>"));
    assert!(started.elapsed().as_secs() < 30);
}

#[test]
fn wide_trees_render() {
    let mut src = String::from("treeView-beta\n  root/\n");
    for i in 0..5_000 {
        src.push_str(&format!("    dir{i}/\n      file{i}.rs\n"));
    }
    let started = Instant::now();
    let (svg, text) = render(&src);
    assert!(svg.contains("file4999.rs"));
    assert!(text.trim_end().ends_with("file4999.rs"));
    assert!(started.elapsed().as_secs() < 30);
}

#[test]
fn repeated_names_get_ids_in_linear_time() {
    let mut src = String::from("treeView-beta\n");
    for _ in 0..10_000 {
        src.push_str("  same\n");
    }
    let started = Instant::now();
    let (model, diagnostics) = parse_with_limits(&src, None, &naiad_core::limits::Limits::NONE);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(model.nodes.len(), 10_000);
    let (svg, _) = render(&src);
    assert!(svg.ends_with("</svg>"));
    assert!(started.elapsed().as_secs() < 30);
}

#[test]
fn huge_lengths_are_an_error() {
    let src = "treeView-beta\n  a/\n    b\n";
    for key in ["rowIndent", "paddingX", "paddingY", "lineThickness"] {
        let config: TreeViewConfig =
            serde_json::from_value(serde_json::json!({ key: 1e308 })).unwrap();
        let r = render_preprocessed(
            src,
            &preprocess(src),
            &config,
            &ThemeConfig::default(),
            &TableMeasurer,
            "x",
        );
        match r {
            Ok(rendered) => assert!(!rendered.svg.contains("inf"), "{key}"),
            Err(e) => assert!(
                matches!(e, naiad_core::Error::Internal { .. }),
                "{key}: {e:?}"
            ),
        }
    }
}

#[test]
fn any_number_reads_without_panicking() {
    let src = "treeView-beta\n  a/\n    b.rs\n";
    for value in [
        serde_json::json!(-1e308),
        serde_json::json!(0),
        serde_json::json!(-0.5),
        serde_json::json!(1e-308),
        serde_json::json!("NaN"),
        serde_json::json!("Infinity"),
        serde_json::json!(null),
        serde_json::json!([1]),
    ] {
        for key in [
            "rowIndent",
            "paddingX",
            "paddingY",
            "lineThickness",
            "showIcons",
        ] {
            let config: TreeViewConfig =
                serde_json::from_value(serde_json::json!({ key: value.clone() })).unwrap();
            let _ = render_preprocessed(
                src,
                &preprocess(src),
                &config,
                &ThemeConfig::default(),
                &TableMeasurer,
                "x",
            );
            let _ = render_ascii_preprocessed(
                src,
                &preprocess(src),
                &config,
                &ThemeConfig::default(),
                &AsciiOptions::default(),
                "x",
            );
        }
    }
}
