//! Limits: nesting deeper than upstream's `maxDepth` fails with `DEPTH_LIMIT` instead of
//! overflowing the stack, nesting up to it renders, and big inputs render quickly.

use std::time::{Duration, Instant};

use naiad_core::Error;
use naiad_core::text::TableMeasurer;
use naiad_railroad::{MAX_DEPTH, RailroadConfig, render_svg};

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
        "[".repeat(MAX_DEPTH - 1),
        "]".repeat(MAX_DEPTH - 1)
    );
    assert!(render_svg(&src, &RailroadConfig::default(), &TableMeasurer, "t").is_ok());
}

#[test]
fn the_largest_diagram_is_quick() {
    let src = format!(
        "railroad-ebnf-beta\n{}",
        "x = ( a | [ \"b\" ] | { c } )+ , d - e ;\n".repeat(4_000)
    );
    let start = Instant::now();
    let svg = render_svg(&src, &RailroadConfig::default(), &TableMeasurer, "t").unwrap();
    assert!(svg.len() < 50_000_000);
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_cut_off_header_before_multibyte_text_does_not_panic() {
    // Found by the fuzzer: the header check sliced inside a multi-byte character.
    let src = "railroa:-ebn\u{fffd}\u{fffd}f-beta\nx)- a   b ;";
    assert!(codes(src).iter().any(|c| c == "UNEXPECTED"));
    assert!(codes("railroa\u{e9}").iter().any(|c| c == "UNEXPECTED"));
}
