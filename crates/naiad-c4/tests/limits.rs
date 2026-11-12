//! Large inputs: C4 has no node or edge limit upstream, so the layout's and the text router's
//! budgets keep big diagrams quick; a text drawing over 16,000,000 cells fails with naiad's
//! own internal error.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_c4::{C4Config, render_ascii_preprocessed, render_svg};
use naiad_core::Error;
use naiad_core::ascii::AsciiOptions;
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;

const QUICK: Duration = Duration::from_secs(20);

fn text(src: &str) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_ascii_preprocessed(
        src,
        &preprocess(src),
        &C4Config::default(),
        &ThemeConfig::default(),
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
    let start = Instant::now();
    let svg = render_svg(&src, &C4Config::default(), &TableMeasurer, "naiad").unwrap();
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    assert!(svg.contains("c4-boundaries"));
    assert!(matches!(text(&src), Err(Error::Internal { .. })));
}
