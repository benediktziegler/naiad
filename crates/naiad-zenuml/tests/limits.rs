//! naiad's limits on ZenUML input: each one must stop rendering with its own diagnostic code,
//! quickly, rather than panic or run unbounded.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::Error;
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_zenuml::{ZenumlConfig, render_preprocessed};

const QUICK: Duration = Duration::from_secs(10);

/// Renders `src` under `theme`, returning the diagnostic codes of a refusal (empty on success).
fn codes(src: &str, theme: &ThemeConfig) -> Vec<String> {
    let pre = preprocess(src);
    let start = Instant::now();
    let result = render_preprocessed(
        src,
        &pre,
        &ZenumlConfig::default(),
        theme,
        &TableMeasurer,
        "naiad",
    );
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    match result {
        Ok(_) => Vec::new(),
        Err(Error::Parse { diagnostics }) => {
            diagnostics.into_iter().map(|d| d.code.to_owned()).collect()
        }
        Err(e) => panic!("{e:?}"),
    }
}

fn with_limits(edit: impl FnOnce(&mut ThemeConfig)) -> ThemeConfig {
    let mut t = ThemeConfig::default();
    edit(&mut t);
    t
}

/// `n` messages between two participants.
fn messages(n: usize) -> String {
    let mut src = String::from("zenuml\n");
    for i in 0..n {
        let _ = writeln!(src, "A->B: m{i}");
    }
    src
}

/// `n` participants, each calling the next.
fn chain(n: usize) -> String {
    let mut src = String::from("zenuml\n");
    for i in 0..n {
        let _ = writeln!(src, "P{i}->P{}.call()", i + 1);
    }
    src
}

/// `n` nested call blocks.
fn nested(n: usize) -> String {
    let mut src = String::from("zenuml\n");
    for i in 0..n {
        let _ = writeln!(src, "A{i}->B{i}.call() {{");
    }
    for _ in 0..n {
        src.push_str("}\n");
    }
    src
}

#[test]
fn small_diagrams_render_under_default_limits() {
    assert!(codes(&messages(3), &ThemeConfig::default()).is_empty());
    assert!(codes(&chain(3), &ThemeConfig::default()).is_empty());
}

#[test]
fn too_many_messages_hit_the_edge_limit() {
    let theme = with_limits(|t| t.limits.max_edges = 5.0);
    let found = codes(&messages(20), &theme);
    assert!(found.iter().any(|c| c == "EDGE_LIMIT"), "{found:?}");
}

#[test]
fn too_many_participants_hit_the_node_limit() {
    let theme = with_limits(|t| t.limits.max_nodes = 5.0);
    let found = codes(&chain(20), &theme);
    assert!(found.iter().any(|c| c == "NODE_LIMIT"), "{found:?}");
}

#[test]
fn too_deep_nesting_hits_the_depth_limit() {
    let theme = with_limits(|t| t.limits.max_depth = 3.0);
    let found = codes(&nested(20), &theme);
    assert!(found.iter().any(|c| c == "DEPTH_LIMIT"), "{found:?}");
}

#[test]
fn large_inputs_finish_without_panicking() {
    let theme = ThemeConfig::default();
    let _ = codes(&messages(2_000), &theme);
    let _ = codes(&chain(2_000), &theme);
    let _ = codes(&nested(500), &theme);
}

#[test]
fn lifted_depth_limit_stops_at_the_hard_cap() {
    // Without limits, deep nesting stops at the parser's hard cap instead of the stack.
    let theme = with_limits(|t| t.limits = naiad_core::limits::Limits::NONE);
    let codes = codes(&nested(5000), &theme);
    assert!(codes.iter().any(|c| c == "DEPTH_LIMIT"), "{codes:?}");
}
