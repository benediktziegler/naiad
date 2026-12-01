//! Deep nesting fails fast with `DEPTH_LIMIT` instead of slowing down with the depth, and a
//! text drawing too large to hold fails instead of filling memory.

use std::time::{Duration, Instant};

use naiad_sequence::{ParseOptions, parse};

fn nested(depth: usize) -> String {
    let mut src = String::from("sequenceDiagram\n");
    for _ in 0..depth {
        src.push_str("alt x\nA->>B: hi\nelse y\n");
    }
    for _ in 0..depth {
        src.push_str("end\n");
    }
    src
}

#[test]
fn deep_nesting_fails_in_linear_time() {
    let src = nested(20_000);
    let started = Instant::now();
    let options = ParseOptions {
        max_edges: f64::INFINITY,
        ..ParseOptions::default()
    };
    let (_, diagnostics) = parse(&src, None, &options);
    let took = started.elapsed();
    let codes: Vec<&str> = diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(codes, ["DEPTH_LIMIT"]);
    // Quadratic, this took seconds even in release builds.
    assert!(took < Duration::from_secs(5), "took {took:?}");
}

#[test]
fn too_many_participants_or_messages_fail() {
    let options = ParseOptions {
        max_nodes: 2.0,
        max_edges: 1.0,
        ..ParseOptions::default()
    };
    let (_, diagnostics) = parse(
        "sequenceDiagram\nA->>B: x\nB->>C: y\nC->>A: z\n",
        None,
        &options,
    );
    let codes: Vec<&str> = diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(codes, ["NODE_LIMIT", "EDGE_LIMIT"]);
}

#[test]
fn nesting_at_the_limit_still_renders() {
    let (_, diagnostics) = parse(&nested(100), None, &ParseOptions::default());
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

fn render_text(src: &str) -> Result<naiad_core::ascii::TextRendered, naiad_core::Error> {
    naiad_sequence::render_ascii_preprocessed(
        src,
        &naiad_core::preprocess::preprocess(src),
        &naiad_sequence::SequenceConfig::default(),
        &naiad_core::theme::ThemeConfig::default(),
        &naiad_core::ascii::AsciiOptions::default(),
        "naiad",
    )
}

#[test]
fn huge_text_drawings_fail_fast() {
    // 2,000 participants and 2,000 messages across all of them: about 80 million cells.
    let mut src = String::from("sequenceDiagram\n");
    for i in 0..2000 {
        src.push_str(&format!("participant P{i}\n"));
    }
    for _ in 0..2000 {
        src.push_str("P0->>P1999: m\n");
    }
    let started = Instant::now();
    let result = render_text(&src);
    let took = started.elapsed();
    assert!(
        matches!(result, Err(naiad_core::Error::Internal { .. })),
        "{result:?}"
    );
    assert!(took < Duration::from_secs(5), "took {took:?}");
}

#[test]
fn crowded_boxes_lay_out_fast() {
    // Labels that find no clear place between hundreds of box borders.
    let mut src = String::from("sequenceDiagram\n");
    for i in 0..300 {
        src.push_str(&format!("box B{i}\nparticipant P{i}\nend\n"));
    }
    for _ in 0..100 {
        src.push_str(&format!("P0->>P299: {}\n", "word ".repeat(30)));
    }
    let started = Instant::now();
    let _ = render_text(&src);
    let took = started.elapsed();
    assert!(took < Duration::from_secs(10), "took {took:?}");
}

#[test]
fn unclosed_activations_lay_out_in_linear_time() {
    // Every message opens one more activation of B, and none is closed. Each activation and
    // each message used to scan all open activations.
    let n = 20_000;
    let mut src = String::from("sequenceDiagram\n");
    for _ in 0..n {
        src.push_str("A->>+B: x\n");
    }
    let started = Instant::now();
    let theme = naiad_core::theme::ThemeConfig {
        limits: naiad_core::limits::Limits {
            max_edges: f64::INFINITY,
            ..naiad_core::limits::DEFAULT_LIMITS
        },
        ..naiad_core::theme::ThemeConfig::default()
    };
    let svg = naiad_sequence::render_preprocessed(
        &src,
        &naiad_core::preprocess::preprocess(&src),
        &naiad_sequence::SequenceConfig::default(),
        &theme,
        &naiad_core::text::TableMeasurer,
        "naiad",
    )
    .unwrap()
    .svg;
    let took = started.elapsed();
    assert!(svg.starts_with("<svg"));
    assert!(took < Duration::from_secs(8), "took {took:?}");
}
