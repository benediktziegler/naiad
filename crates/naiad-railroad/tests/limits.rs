//! naiad's own limits (Mermaid 12 has none): deep nesting and very many expressions fail with
//! diagnostics instead of overflowing the stack or drawing without bound, and big inputs
//! within the limits render quickly.

use std::time::{Duration, Instant};

use naiad_core::Error;
use naiad_core::text::TableMeasurer;
use naiad_railroad::{DEPTH_LIMIT, NODE_LIMIT, RailroadConfig, render_svg};

fn codes(src: &str) -> Vec<String> {
    match render_svg(src, &RailroadConfig::default(), &TableMeasurer, "t") {
        Err(Error::Parse { diagnostics }) => diagnostics.into_iter().map(|d| d.code).collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn deep_nesting_fails() {
    let n = 100_000;
    let rr = format!(
        "railroad-beta\nx = {}terminal(\"a\"){};",
        "optional(".repeat(n),
        ")".repeat(n)
    );
    assert_eq!(codes(&rr), ["DEPTH_LIMIT"]);
    let ebnf = format!(
        "railroad-ebnf-beta\nx = {}a{} ;",
        "{".repeat(n),
        "}".repeat(n)
    );
    assert_eq!(codes(&ebnf), ["DEPTH_LIMIT"]);
    let abnf = format!(
        "railroad-abnf-beta\nx = {}a{} ;",
        "[".repeat(n),
        "]".repeat(n)
    );
    assert_eq!(codes(&abnf), ["DEPTH_LIMIT"]);
    let peg = format!(
        "railroad-peg-beta\nx <- {}a{} ;",
        "(".repeat(n),
        ")".repeat(n)
    );
    assert_eq!(codes(&peg), ["DEPTH_LIMIT"]);
    let postfix = format!("railroad-ebnf-beta\nx = a{} ;", "*+".repeat(n));
    assert_eq!(codes(&postfix), ["DEPTH_LIMIT"]);
}

#[test]
fn nesting_up_to_the_limit_renders() {
    let src = format!(
        "railroad-ebnf-beta\nx = {}a{} ;",
        "[".repeat(DEPTH_LIMIT),
        "]".repeat(DEPTH_LIMIT)
    );
    assert!(render_svg(&src, &RailroadConfig::default(), &TableMeasurer, "t").is_ok());
}

#[test]
fn too_many_expressions_fail() {
    let src = format!("railroad-abnf-beta\nx = {} ;", "a ".repeat(NODE_LIMIT + 1));
    assert_eq!(codes(&src), ["NODE_LIMIT"]);
    let rules = format!("railroad-peg-beta\n{}", "x <- a b ;\n".repeat(NODE_LIMIT));
    assert_eq!(codes(&rules), ["NODE_LIMIT"]);
}

#[test]
fn the_largest_diagram_is_quick() {
    let src = format!(
        "railroad-ebnf-beta\n{}",
        "x = ( a | [ \"b\" ] | { c } )+ , d - e ;\n".repeat(NODE_LIMIT / 12)
    );
    let start = Instant::now();
    let svg = render_svg(&src, &RailroadConfig::default(), &TableMeasurer, "t").unwrap();
    assert!(svg.len() < 50_000_000);
    assert!(start.elapsed() < Duration::from_secs(10));
}

/// A diagram without rules is a whole `<svg>` element, not `<svg …/>` (found by fuzzing).
#[test]
fn an_empty_diagram_closes_its_root() {
    let svg = render_svg(
        "railroad-beta\n",
        &RailroadConfig::default(),
        &TableMeasurer,
        "t",
    )
    .unwrap();
    assert!(svg.ends_with("</svg>"), "{svg}");
}
