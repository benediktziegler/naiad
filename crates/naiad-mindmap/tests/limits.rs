//! Behaviour upstream does not define: large inputs parse and render quickly, the node and
//! depth limits fire once, and no config value panics.

use std::time::{Duration, Instant};

use naiad_core::layout::GraphEngine;
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_mindmap::{Engine, MindmapConfig, parse, render_svg, render_with_engine};
use serde_json::{Value, json};

fn render(src: &str, config: &MindmapConfig) -> Result<String, naiad_core::Error> {
    render_svg(src, config, &TableMeasurer, "limits")
}

fn quick(start: Instant, limit: u64) {
    assert!(
        start.elapsed() < Duration::from_secs(limit),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn wide_and_deep_mindmaps_render_quickly() {
    // 3,000 nodes: 30 branches of 10 chains of 10.
    let mut src = String::from("mindmap\n  root((Root))\n");
    for b in 0..30 {
        src.push_str(&format!("    b{b}[Branch {b}]\n"));
        for c in 0..10 {
            for d in 0..10 {
                src.push_str(&format!("{}n{b}-{c}-{d}\n", "  ".repeat(3 + d)));
            }
        }
    }
    for engine in [Engine::Tree, Engine::Graph(GraphEngine::Layered)] {
        let start = Instant::now();
        let r = render_with_engine(
            &src,
            &preprocess(&src),
            &MindmapConfig::default(),
            &ThemeConfig::default(),
            &TableMeasurer,
            "limits",
            engine,
        )
        .unwrap();
        assert!(r.svg.contains("edge-depth-11"));
        quick(start, 20);
    }
}

#[test]
fn many_siblings_render_quickly() {
    let mut src = String::from("mindmap\n  root\n");
    for i in 0..5_000 {
        src.push_str(&format!("    n{i}\n    ::icon(fa fa-{i})\n    :::c{i} d\n"));
    }
    let start = Instant::now();
    let svg = render(&src, &MindmapConfig::default()).unwrap();
    assert!(svg.contains("n4999"));
    quick(start, 20);
}

#[test]
fn the_node_and_depth_limits_fire_once() {
    let src: String = std::iter::once("mindmap\n  root\n".to_owned())
        .chain((0..10_001).map(|i| format!("    n{i}\n")))
        .collect();
    let (_, diagnostics) = parse(&src, None);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].code, "NODE_LIMIT");
    let deep: String = std::iter::once("mindmap\n".to_owned())
        .chain((0..300).map(|i| format!("{}n{i}\n", " ".repeat(i + 1))))
        .collect();
    let (m, diagnostics) = parse(&deep, None);
    assert_eq!(m.nodes.len(), 300);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].code, "DEPTH_LIMIT");
    assert!(render(&deep, &MindmapConfig::default()).is_err());
}

#[test]
fn long_lines_and_open_shapes_lex_linearly() {
    let long = "x".repeat(200_000);
    let start = Instant::now();
    for src in [
        format!("mindmap\n  root[{long}"),
        format!("mindmap\n  root\n    ::icon({long}"),
        format!("mindmap\n  root[\"{long}"),
        format!("mindmap\n  root[\"`{long}"),
        format!("mindmap\n  root\n    :::{long}"),
        format!("mindmap\n  {}", "{".repeat(50_000)),
        format!("mindmap\n{}", " \n".repeat(50_000)),
        format!("mindmap\n{}", "  %% c\n".repeat(50_000)),
    ] {
        let _ = parse(&src, None);
    }
    quick(start, 10);
}

#[test]
fn no_config_value_panics() {
    let src =
        "mindmap\n  root((Root))\n    a[A]\n    ::icon(x)\n    b))B((\n      c)C(\n    d{{D}}\n";
    let values = [
        json!(null),
        json!(true),
        json!(0),
        json!(-1),
        json!(0.5),
        json!(1e15),
        json!(1e154),
        json!(1e300),
        json!(f64::MAX),
        json!(-f64::MAX),
        json!("12"),
        json!(" "),
        json!("1e400"),
        json!("depth"),
        json!([]),
        json!({}),
    ];
    for key in [
        "useMaxWidth",
        "padding",
        "maxNodeWidth",
        "colorBy",
        "layoutAlgorithm",
    ] {
        for v in &values {
            let mut section = serde_json::Map::new();
            section.insert(key.to_owned(), v.clone());
            let config: MindmapConfig = serde_json::from_value(Value::Object(section)).unwrap();
            match render(src, &config) {
                Ok(svg) => assert!(!svg.contains("NaN"), "{key} = {v}: {svg}"),
                // A length past a double: upstream's `Cannot write the number Infinity`, or
                // the engine's refusal of a size that overflowed.
                Err(naiad_core::Error::Internal { message }) => {
                    assert!(
                        message.starts_with("Cannot write") || message.starts_with("layout: "),
                        "{key} = {v}: {message}"
                    );
                }
                Err(e) => panic!("{key} = {v}: {e:?}"),
            }
        }
    }
}
