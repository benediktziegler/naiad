//! Deep nesting fails fast with `DEPTH_LIMIT` instead of slowing down with the depth.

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
    let (_, diagnostics) = parse(&src, None, &ParseOptions::default());
    let took = started.elapsed();
    let codes: Vec<&str> = diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(codes, ["DEPTH_LIMIT"]);
    // Quadratic, this took seconds even in release builds.
    assert!(took < Duration::from_secs(5), "took {took:?}");
}

#[test]
fn nesting_at_the_limit_still_renders() {
    let (_, diagnostics) = parse(&nested(100), None, &ParseOptions::default());
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}
