//! Large inputs: the layout's and the text router's budgets keep big diagrams quick; a text
//! drawing over 16,000,000 cells fails with naiad's own internal error. The integrator's
//! `maxNodes`, `maxEdges` and `maxDepth` (#721) stop the largest before any of that.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_c4::{C4Config, render_ascii_preprocessed, render_preprocessed, render_svg};
use naiad_core::Error;
use naiad_core::ascii::AsciiOptions;
use naiad_core::limits::Limits;
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;

const QUICK: Duration = Duration::from_secs(20);

fn unlimited() -> ThemeConfig {
    ThemeConfig {
        limits: Limits::NONE,
        ..ThemeConfig::default()
    }
}

fn text(src: &str) -> Result<String, Error> {
    text_with(src, &ThemeConfig::default())
}

fn text_with(src: &str, theme: &ThemeConfig) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_ascii_preprocessed(
        src,
        &preprocess(src),
        &C4Config::default(),
        theme,
        &AsciiOptions::default(),
        "naiad",
    );
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    r.map(|r| r.text)
}

#[test]
fn many_elements_and_relations_render_quickly() {
    let mut src = String::from("C4Context\n");
    for i in 0..400 {
        writeln!(src, "Person(p{i}, \"P {i}\", \"d\")").unwrap();
    }
    for i in 0..400 {
        writeln!(src, "Rel(p{i}, p{}, \"uses\")", (i * 7) % 400).unwrap();
    }
    let start = Instant::now();
    let svg = render_svg(&src, &C4Config::default(), &TableMeasurer, "naiad").unwrap();
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    assert!(svg.contains("c4-relations"));
    assert!(text(&src).unwrap().contains("P 399"));
}

#[test]
fn deep_boundaries_render_but_are_too_large_as_text() {
    let mut src = String::from("C4Context\n");
    for i in 0..2000 {
        writeln!(src, "Boundary(b{i}, \"B\") {{").unwrap();
    }
    src.push_str("Person(a, \"A\")\n");
    for _ in 0..2000 {
        src.push_str("}\n");
    }
    // The default `maxDepth` (100) stops it.
    let depth = |r: Result<_, Error>| match r {
        Err(Error::Parse { diagnostics }) => diagnostics.iter().any(|d| d.code == "DEPTH_LIMIT"),
        _ => false,
    };
    assert!(depth(render_svg(
        &src,
        &C4Config::default(),
        &TableMeasurer,
        "naiad"
    )));
    assert!(depth(text(&src)));
    // Without limits it renders, and is too large as text.
    let start = Instant::now();
    let svg = render_preprocessed(
        &src,
        &preprocess(&src),
        &C4Config::default(),
        &unlimited(),
        &TableMeasurer,
        "naiad",
    )
    .unwrap()
    .svg;
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    assert!(svg.contains("c4-boundaries"));
    assert!(matches!(
        text_with(&src, &unlimited()),
        Err(Error::Internal { .. })
    ));
}
