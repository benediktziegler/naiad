//! naiad's own limits, which Mermaid 12 does not have: every input renders or fails quickly.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::text::TableMeasurer;
use naiad_core::{Error, Severity};
use naiad_requirement::{EDGE_LIMIT, NODE_LIMIT, RequirementConfig, render_svg};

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

#[test]
fn too_many_boxes() {
    let mut src = String::from("requirementDiagram\n");
    for i in 0..=NODE_LIMIT {
        let _ = writeln!(src, "element e{i} {{\n}}");
    }
    assert_eq!(error_codes(render(&src)), ["NODE_LIMIT"]);
}

#[test]
fn too_many_relationships() {
    let mut src = String::from("requirementDiagram\nelement a {\n}\nelement b {\n}\n");
    for _ in 0..=EDGE_LIMIT {
        src.push_str("a - traces -> b\n");
    }
    assert_eq!(error_codes(render(&src)), ["EDGE_LIMIT"]);
}

#[test]
fn large_diagrams_render_or_stop() {
    // Many boxes with every relationship kind, self loops and cycles: the relationships span
    // so many ranks that naiad stops.
    let kinds = [
        "contains",
        "copies",
        "derives",
        "satisfies",
        "verifies",
        "refines",
        "traces",
    ];
    let n = NODE_LIMIT;
    let mut src = String::from("requirementDiagram\n");
    for i in 0..n {
        let _ = writeln!(src, "requirement r{i} {{\nid: {i}\ntext: box {i}\n}}");
    }
    for i in 0..EDGE_LIMIT {
        let a = (i * 7) % n;
        let b = (i * 13 + i / n) % n;
        let _ = writeln!(src, "r{a} - {} -> r{b}", kinds[i % kinds.len()]);
    }
    assert_eq!(error_codes(render(&src)), ["NODE_LIMIT"]);
    // Wide and shallow: every box, two relationships each.
    let mut src = String::from("requirementDiagram\n");
    for i in 0..n {
        let _ = writeln!(src, "element e{i} {{\ntype: t\n}}");
    }
    for i in 0..n {
        let _ = writeln!(src, "e{} - traces -> e{}", i / 10, i);
        let _ = writeln!(src, "e{} - contains -> e{}", i, (i + 1) % n);
    }
    let r = render(&src);
    assert!(
        r.is_ok() || error_codes(r) == ["NODE_LIMIT"],
        "neither rendered nor stopped"
    );
    // A long chain renders.
    let mut src = String::from("requirementDiagram\n");
    for i in 0..n {
        let _ = writeln!(src, "element e{i} {{\n}}");
    }
    for i in 1..n {
        let _ = writeln!(src, "e{} - derives -> e{i}", i - 1);
    }
    let r = render(&src);
    assert!(r.is_ok(), "{:?}", error_codes(r));
}

#[test]
fn long_ranking_stops() {
    // Self loops on every box and hubs fanning out: network simplex runs many rounds over
    // a large graph, so naiad stops.
    let mut src = String::from("requirementDiagram\n");
    for i in 0..999 {
        let _ = writeln!(
            src,
            "requirement r{i} {{\nid: {i}\n}}\nr{i} - satisfies -> r{i}"
        );
    }
    for i in 0..1000_usize {
        let _ = writeln!(src, "r{} - traces -> r{}", (i * 31) % 60, (i * 7919) % 999);
    }
    let r = render(&src);
    assert!(
        r.is_ok() || error_codes(r) == ["NODE_LIMIT"],
        "neither rendered nor stopped"
    );
}

#[test]
fn long_class_definitions_are_linear() {
    let classes: Vec<String> = (0..20_000).map(|i| format!("c{i}")).collect();
    let defs: Vec<String> = (0..20_000).map(|i| format!("d{i}")).collect();
    let src = format!(
        "requirementDiagram\nrequirement a {{\n}}\nclass a {}\nclassDef {} fill:red\n",
        classes.join(","),
        defs.join(",")
    );
    assert!(render(&src).is_ok());
}
