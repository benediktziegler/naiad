//! naiad's own limit on routing YAML alias edges: upstream routes them without one (minutes for
//! a few dozen aliases), so these inputs have no upstream output. Each must render or fail with
//! `LAYOUT_LIMIT`, quickly, as SVG and as text.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::Error;
use naiad_core::ascii::AsciiOptions;
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_json::{JsonConfig, render_ascii_preprocessed, render_preprocessed};

const QUICK: Duration = Duration::from_secs(10);

/// `n` anchored boxes and `n` rows aliasing them.
fn aliases(n: usize) -> String {
    let mut src = String::from("yaml\n");
    for i in 0..n {
        let _ = writeln!(src, "k{i}: &a{i} {{v: {i}}}");
    }
    for i in 0..n {
        let _ = writeln!(src, "r{i}: {{x: *a{}}}", (i * 7) % n);
    }
    src
}

fn limited(r: Result<impl Sized, Error>) -> bool {
    match r {
        Ok(_) => false,
        Err(Error::Parse { diagnostics: d }) => {
            assert!(d.iter().any(|d| d.code == "LAYOUT_LIMIT"), "{d:?}");
            true
        }
        Err(e) => panic!("{e:?}"),
    }
}

fn theme(max_layout_work: f64) -> ThemeConfig {
    let mut t = ThemeConfig::default();
    t.limits.max_layout_work = max_layout_work;
    t
}

/// Renders `n` aliases as SVG and text under `max_layout_work`; whether the limit fired.
fn check(n: usize, max_layout_work: f64) -> bool {
    let src = aliases(n);
    let pre = preprocess(&src);
    let theme = theme(max_layout_work);
    let start = Instant::now();
    let svg = render_preprocessed(
        &src,
        &pre,
        &JsonConfig::default(),
        &theme,
        &TableMeasurer,
        "naiad",
    );
    assert!(
        start.elapsed() < QUICK,
        "{n}: SVG took {:?}",
        start.elapsed()
    );
    let start = Instant::now();
    let text = render_ascii_preprocessed(
        &src,
        &pre,
        &JsonConfig::default(),
        &theme,
        &AsciiOptions::default(),
        "layered",
        "naiad",
    );
    assert!(
        start.elapsed() < QUICK,
        "{n}: text took {:?}",
        start.elapsed()
    );
    let limit = limited(svg);
    assert_eq!(limited(text), limit, "{n}");
    limit
}

#[test]
fn few_aliases_route() {
    assert!(!check(3, naiad_core::limits::MAX_STEPS));
}

/// A lower budget stands in for the default one, which forty aliases exceed (about 2 s in a
/// release build, against 15 s without a limit).
#[test]
fn many_aliases_stop_at_the_layout_limit() {
    assert!(check(10, 10_000.0));
    assert!(check(200, 10_000.0));
}
