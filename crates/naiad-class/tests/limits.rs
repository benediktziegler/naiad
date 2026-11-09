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
