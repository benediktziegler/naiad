//! naiad's own limits: deep nesting stops the parse quickly with `DEPTH_LIMIT`.

use naiad_class::{ParseOptions, parse};

fn codes(src: &str) -> Vec<String> {
    let (_, diagnostics) = parse(src, None, &ParseOptions::default());
    diagnostics.into_iter().map(|d| d.code).collect()
}

#[test]
fn deep_braces_stop_at_the_limit() {
    let src = format!("classDiagram\n{}class A\n", "namespace N {\n".repeat(5000));
    let start = std::time::Instant::now();
    let codes = codes(&src);
    assert!(codes.contains(&"DEPTH_LIMIT".to_owned()), "{codes:?}");
    assert!(start.elapsed().as_secs() < 5);
}

#[test]
fn deep_braces_stop_under_a_fractional_limit() {
    // Upstream's `===` check never fires for 100.5; naiad stops at 1,000 levels instead.
    let src = format!("classDiagram\n{}class A\n", "namespace N {\n".repeat(3000));
    let options = ParseOptions {
        max_depth: 100.5,
        ..ParseOptions::default()
    };
    let start = std::time::Instant::now();
    let (_, diagnostics) = parse(&src, None, &options);
    let codes: Vec<_> = diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&"DEPTH_LIMIT"), "{codes:?}");
    // About 4 s in a debug build (1,000 namespaces are made); without the cap, minutes.
    assert!(start.elapsed().as_secs() < 20);
}

#[test]
fn dotted_segments_count_as_depth() {
    let name = vec!["a"; 20_000].join(".");
    let src = format!("classDiagram\n  namespace {name} {{\n    class X\n  }}\n");
    assert_eq!(codes(&src), ["DEPTH_LIMIT"]);
    let ok = format!(
        "classDiagram\n  namespace {} {{\n    class X\n  }}\n",
        vec!["a"; 100].join(".")
    );
    assert!(codes(&ok).is_empty());
}

#[test]
fn callback_ranges_are_bytes() {
    let src = "classDiagram\n  class Ä\n  callback Ä \"f\"\n";
    let (model, _) = parse(src, None, &ParseOptions::default());
    let (a, b) = model.callbacks[0].range;
    assert_eq!(&src[a..b], "callback Ä \"f\"");
}

#[test]
fn many_notes_render_in_near_linear_time() {
    // Looking up each node and edge of the layout by id used to scan all of them.
    let mut src = String::from("classDiagram\nclass C\n");
    for _ in 0..20_000 {
        src.push_str("note \"x\"\nnote for C \"x\"\n");
    }
    let started = std::time::Instant::now();
    let svg = naiad_class::render_svg(
        &src,
        &naiad_class::ClassConfig::default(),
        &naiad_core::text::TableMeasurer,
        "naiad",
    )
    .unwrap();
    let took = started.elapsed();
    assert!(svg.starts_with("<svg"));
    assert!(took < std::time::Duration::from_secs(10), "took {took:?}");
}
