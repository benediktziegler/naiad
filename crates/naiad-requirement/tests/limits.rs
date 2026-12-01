//! The style-copy cap, as upstream reports it (`LAYOUT_LIMIT`, before anything is measured),
//! and large inputs that stay fast.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::text::TableMeasurer;
use naiad_core::{Error, Severity};
use naiad_requirement::{ParseOptions, RequirementConfig, parse, render_svg};

const QUICK: Duration = Duration::from_secs(10);

fn render(src: &str) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_svg(src, &RequirementConfig::default(), &TableMeasurer, "naiad");
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    r
}

fn error_codes(r: Result<String, Error>) -> Vec<String> {
    match r {
        Err(Error::Parse { diagnostics }) => diagnostics
            .into_iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| d.code)
            .collect(),
        Err(e) => vec![format!("{e:?}")],
        Ok(_) => Vec::new(),
    }
}

/// A class of `styles` styles applied `times` times to one box.
fn copies(styles: usize, times: usize) -> String {
    let mut src = String::from("requirementDiagram\nelement a {\n}\nclassDef c ");
    let list: Vec<String> = (0..styles).map(|i| format!("stroke-width:{i}px")).collect();
    src.push_str(&list.join(","));
    src.push_str("\nclass ");
    src.push_str(&vec!["a"; times].join(","));
    src.push_str(" c\n");
    src
}

#[test]
fn style_copies_stop_at_the_cap() {
    assert_eq!(error_codes(render(&copies(2000, 1000))), ["LAYOUT_LIMIT"]);
    let (model, _) = parse(
        &copies(10, 10),
        None,
        &ParseOptions {
            max_style_copies: 50,
            ..ParseOptions::default()
        },
    );
    let message = model.style_copies.expect("past the cap");
    assert!(message.contains("more than 50 styles"), "{message}");
}

#[test]
fn style_copies_under_the_cap_render() {
    assert!(render(&copies(10, 10)).is_ok());
}

#[test]
fn large_diagrams_render_quickly() {
    let kinds = [
        "contains",
        "copies",
        "derives",
        "satisfies",
        "verifies",
        "refines",
        "traces",
    ];
    let mut src = String::from("requirementDiagram\n");
    for i in 0..300 {
        let _ = writeln!(src, "requirement r{i} {{\nid: {i}\ntext: \"label {i}\"\n}}");
    }
    for i in 0..600 {
        let _ = writeln!(
            src,
            "r{} - {} -> r{}",
            i % 300,
            kinds[i % kinds.len()],
            (i * 7 + 3) % 300
        );
    }
    let r = render(&src);
    assert!(
        r.is_ok() || error_codes(r.clone()).iter().all(|c| c.ends_with("_LIMIT")),
        "{r:?}"
    );
}
