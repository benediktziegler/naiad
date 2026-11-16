//! naiad's own bound on text output's edge routing (upstream has none): the render's
//! `maxLayoutWork` caps the search states the router expands, two per step, within a fixed cap
//! of 20,000,000. Past it, the stretches left keep their snapped route and warn `ASCII_ROUTE`.
#![cfg(feature = "flowchart")]

use std::fmt::Write as _;

use serde_json::json;

/// `bench/cases.mjs`'s generated flowchart: a tree with a quarter extra forward edges, whose
/// lines cross, so the router searches for lanes.
fn flowchart(n: usize) -> String {
    let mut s = n as u32;
    let mut r = |m: usize| {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        s as usize % m
    };
    let mut src = String::from("flowchart TD\n");
    for i in 0..n {
        let shape = [
            format!("[Node {i}]"),
            format!("(Step {i})"),
            format!("{{Check {i}}}"),
        ];
        let _ = writeln!(src, "  n{i}{}", shape[i % 3]);
    }
    for i in 1..n {
        let _ = writeln!(src, "  n{} --> n{i}", (i - 1) >> 1);
    }
    for k in 0..n >> 2 {
        let a = r(n - 1);
        let b = a + 1 + r(n - 1 - a);
        let _ = writeln!(src, "  n{a} -->|edge {k}| n{b}");
    }
    src
}

fn route_warned(src: &str, options: serde_json::Value) -> bool {
    let options = naiad::Options::from_json_value(options).unwrap();
    let r = naiad::render_ascii_with_warnings(src, &options).unwrap();
    r.warnings.iter().any(|w| w.code == "ASCII_ROUTE")
}

#[test]
fn the_work_limit_caps_the_route_search() {
    let src = flowchart(50);
    assert!(!route_warned(&src, json!({})));
    assert!(route_warned(&src, json!({"limits": {"maxLayoutWork": 5}})));
}

#[test]
fn no_limit_keeps_the_fixed_cap() {
    let src = flowchart(50);
    assert!(!route_warned(
        &src,
        json!({"limits": {"maxLayoutWork": 1e300}})
    ));
}
