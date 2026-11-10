//! Behaviour upstream does not define: large inputs parse and render quickly, the node limit
//! fires once, and no config value panics, as SVG or as text.

use std::time::{Duration, Instant};

use naiad_core::ascii::AsciiOptions;
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_kanban::{KanbanConfig, parse, render_ascii_preprocessed, render_svg};
use serde_json::{Value, json};

fn render(src: &str, config: &KanbanConfig) -> Result<String, naiad_core::Error> {
    render_svg(src, config, &TableMeasurer, "limits")
}

fn text(src: &str, config: &KanbanConfig) -> Result<String, naiad_core::Error> {
    render_ascii_preprocessed(
        src,
        &preprocess(src),
        config,
        &ThemeConfig::default(),
        &AsciiOptions::default(),
        "limits",
    )
    .map(|r| r.text)
}

fn quick(start: Instant, limit: u64) {
    assert!(
        start.elapsed() < Duration::from_secs(limit),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn large_boards_render_quickly() {
    // 50 columns of 100 cards, each with shape data.
    let mut src = String::from("kanban\n");
    for c in 0..50 {
        src.push_str(&format!("  c{c}[Column {c}]\n"));
        for i in 0..100 {
            src.push_str(&format!(
                "    t{c}-{i}[Card {i} with a longer title that wraps]@{{ ticket: T-{i}, assigned: a{i}, priority: High }}\n"
            ));
        }
    }
    let start = Instant::now();
    let svg = render(&src, &KanbanConfig::default()).unwrap();
    assert!(svg.contains("t49-99"));
    quick(start, 20);
    let start = Instant::now();
    let _ = text(&src, &KanbanConfig::default());
    quick(start, 20);
}

#[test]
fn the_node_limit_fires_once() {
    let src: String = std::iter::once("kanban\n  todo\n".to_owned())
        .chain((0..10_001).map(|i| format!("    n{i}\n")))
        .collect();
    let (_, diagnostics) = parse(&src, None);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].code, "NODE_LIMIT");
}

#[test]
fn long_lines_and_open_shapes_lex_linearly() {
    let long = "x".repeat(200_000);
    let start = Instant::now();
    for src in [
        format!("kanban\n  todo[{long}"),
        format!("kanban\n  todo\n    ::icon({long}"),
        format!("kanban\n  todo[\"{long}"),
        format!("kanban\n  todo[\"`{long}"),
        format!("kanban\n  todo\n    :::{long}"),
        format!("kanban\n  todo\n    t@{{ label: \"{long}"),
        format!("kanban\n  todo\n    t@{{ {long}"),
        format!("kanban\n  {}", "@{".repeat(50_000)),
        format!("kanban\n  {}", "{".repeat(50_000)),
        format!("kanban\n{}", " \n".repeat(50_000)),
        format!("kanban\n{}", "  %% c\n".repeat(50_000)),
    ] {
        let _ = parse(&src, None);
    }
    quick(start, 10);
}

#[test]
fn deep_shape_data_does_not_overflow() {
    let deep = format!(
        "kanban\n  todo\n    t@{{ label: {}x{} }}\n",
        "[".repeat(10_000),
        "]".repeat(10_000)
    );
    let _ = parse(&deep, None);
    let _ = render(&deep, &KanbanConfig::default());
}

#[test]
fn no_config_value_panics() {
    let src = "kanban\n  todo[Todo]\n    a[Write **docs**]@{ ticket: 1, assigned: x, priority: High }\n    b[B]@{ priority: Very Low }\n  done[Done]\n    c[C]\n";
    let values = [
        json!(null),
        json!(true),
        json!(false),
        json!(0),
        json!(-1),
        json!(0.5),
        json!(25),
        json!(1e15),
        json!(1e154),
        json!(1e300),
        json!(f64::MAX),
        json!(-f64::MAX),
        json!("12"),
        json!(" "),
        json!("1e400"),
        json!("https://x.test/#TICKET#"),
        json!("javascript:alert(1)#TICKET#"),
        json!([]),
        json!({}),
    ];
    for key in ["useMaxWidth", "padding", "sectionWidth", "ticketBaseUrl"] {
        for v in &values {
            let mut section = serde_json::Map::new();
            section.insert(key.to_owned(), v.clone());
            let config: KanbanConfig = serde_json::from_value(Value::Object(section)).unwrap();
            match render(src, &config) {
                Ok(svg) => assert!(!svg.contains("NaN"), "{key} = {v}: {svg}"),
                Err(naiad_core::Error::Internal { message }) => {
                    assert!(
                        message.starts_with("Cannot write"),
                        "{key} = {v}: {message}"
                    );
                }
                Err(e) => panic!("{key} = {v}: {e:?}"),
            }
            match text(src, &config) {
                Ok(_) => {}
                Err(naiad_core::Error::Internal { message }) => {
                    assert!(message.contains("too large"), "{key} = {v}: {message}");
                }
                Err(e) => panic!("{key} = {v}: {e:?}"),
            }
        }
    }
}
