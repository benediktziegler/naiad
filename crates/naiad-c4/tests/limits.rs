//! naiad's own limits, which Mermaid 12 does not have: every input renders or fails quickly.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_c4::{C4Config, DEPTH_LIMIT, EDGE_LIMIT, NODE_LIMIT, TEXT_LIMIT, render_svg};
use naiad_core::text::TableMeasurer;
use naiad_core::{Error, Severity};

const QUICK: Duration = Duration::from_secs(5);

fn render(src: &str, config: &C4Config) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_svg(src, config, &TableMeasurer, "naiad");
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
fn too_many_elements() {
    let mut src = String::from("C4Context\n");
    for i in 0..=NODE_LIMIT {
        let _ = writeln!(src, "System(s{i}, \"S {i}\")");
    }
    assert_eq!(
        error_codes(render(&src, &C4Config::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn too_many_relations() {
    let mut src = String::from("C4Context\nSystem(a, \"A\")\n");
    for i in 0..=EDGE_LIMIT {
        let _ = writeln!(src, "Rel(a, b{i}, \"r\")");
    }
    assert_eq!(
        error_codes(render(&src, &C4Config::default())),
        ["EDGE_LIMIT"]
    );
}

#[test]
fn too_long_texts() {
    let long = "word ".repeat(TEXT_LIMIT / 5 + 1);
    let src = format!("C4Context\nSystem(a, \"{long}\")\n");
    assert_eq!(
        error_codes(render(&src, &C4Config::default())),
        ["TEXT_LIMIT"]
    );
    // Just under the limit, wrapped everywhere it can be.
    let long = "word ".repeat(TEXT_LIMIT / 5 - 1);
    let src = format!(
        "%%{{wrap}}%%\nC4Context\nSystem_Boundary(b, \"{long}\") {{\nSystem(a, \"{long}\", \"{long}\")\n}}\nRel(a, a, \"{long}\", \"{long}\")\n"
    );
    let config = C4Config {
        root_wrap: Some(true),
        ..C4Config::default()
    };
    let r = render(&src, &config);
    assert!(r.is_ok(), "{:?}", error_codes(r));
    let word = "x".repeat(TEXT_LIMIT - 10);
    let src = format!(
        "C4Context\nSystem_Boundary(b, \"{word}\") {{\nSystem(a, \"{word}\")\n}}\nRel(a, a, \"{word}\")\n"
    );
    let r = render(&src, &config);
    assert!(r.is_ok(), "{:?}", error_codes(r));
}

#[test]
fn many_elements_render() {
    let mut src = String::from("C4Context\n");
    for b in 0..50 {
        let _ = writeln!(src, "Boundary(b{b}, \"B\") {{");
        for i in 0..90 {
            let _ = writeln!(src, "System(s{b}_{i}, \"System {i}\", \"described\")");
        }
        src.push_str("}\n");
    }
    for i in 0..EDGE_LIMIT - 1 {
        let _ = writeln!(
            src,
            "Rel(s{}_{}, s{}_{}, \"r\")",
            i % 50,
            i % 90,
            (i + 7) % 50,
            i % 89
        );
    }
    let r = render(&src, &C4Config::default());
    assert!(r.is_ok(), "{:?}", error_codes(r));
}

#[test]
fn deep_nesting_stops() {
    let mut src = String::from("C4Context\n");
    for i in 0..=DEPTH_LIMIT + 1 {
        let _ = writeln!(src, "Boundary(b{i}, \"B\") {{");
    }
    src.push_str("Person(p, \"P\")\n");
    for _ in 0..=DEPTH_LIMIT + 1 {
        src.push_str("}\n");
    }
    assert_eq!(
        error_codes(render(&src, &C4Config::default())),
        ["DEPTH_LIMIT"]
    );
}

#[test]
fn boundary_cycles_stop() {
    // A boundary with the alias "" holds the global boundary, which holds it: Mermaid 12
    // recurses until it runs out of memory.
    let src = "C4Context\nBoundary(\"\", \"Empty alias\") {\nPerson(a, \"A\")\n}\n";
    assert_eq!(
        error_codes(render(src, &C4Config::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn repeated_aliases_stop() {
    // `b` takes the alias `a` and `c` the alias `global`, inside `a`: global holds a and b,
    // both hold c, which holds a and b again, so the drawing doubles every two levels.
    let src = "C4Context\nBoundary(a, \"A\") {\nPerson(p, \"P\")\n}\nBoundary(b, \"B\") {\nPerson(q, \"Q\")\n}\nBoundary(c, \"C\") {\nPerson(r, \"R\")\n}\nUpdateElementStyle(b, $alias=\"a\")\nUpdateElementStyle(c, $parentBoundary=\"a\", $alias=\"global\")\n";
    let started = std::time::Instant::now();
    let r = render(src, &C4Config::default());
    assert!(
        started.elapsed().as_secs() < 2,
        "took {:?}",
        started.elapsed()
    );
    assert_eq!(error_codes(r), ["NODE_LIMIT"]);
}

#[test]
fn extreme_config() {
    let src = "C4Container\nPerson(a, \"A\", \"d\")\nSystemQueue(q, \"Q\")\nContainerDb(d, \"D\")\nComponent(c, \"C\", $shape=\"component\")\nBoundary(b, \"B\") {\nSystem(s, \"S\")\n}\nRel(a, q, \"r\", \"t\")\nRel(q, b, \"r\")\n";
    for json in [
        r#"{"width": 0, "c4ShapePadding": 0, "c4ShapeMargin": 0, "diagramMarginX": 0, "diagramMarginY": 0}"#,
        r#"{"width": 10000, "c4ShapePadding": 10000, "c4ShapeMargin": 10000, "nextLinePaddingX": 10000}"#,
        r#"{"width": 1e300, "c4ShapePadding": -5, "personFontSize": 1e300, "messageFontSize": 0}"#,
        r#"{"personFontSize": 1000, "boundaryFontSize": 1000, "messageFontSize": 1000}"#,
        r#"{"person_bg_color": "<script>", "system_border_color": "\"x", "wrap": false}"#,
    ] {
        let config: C4Config = serde_json::from_str(json).unwrap();
        let r = render(src, &config);
        match r {
            Ok(svg) => assert!(!svg.contains("<script>") && !svg.contains("\"x"), "{svg}"),
            Err(e) => panic!("{json}: {e:?}"),
        }
    }
}

#[test]
fn hostile_styles_are_dropped() {
    let src = "C4Context\nPerson(a, \"A\")\nSystem(b, \"B\")\nBoundary(c, \"C\") {\nSystem(d, \"D\")\n}\nRel(a, b, \"r\")\nUpdateElementStyle(a, $bgColor=\"red;background:url(x)\", $fontColor=\"</text><script>\")\nUpdateElementStyle(c, $bgColor=\"url(javascript:x)\")\nUpdateRelStyle(a, b, $lineColor=\"expression(x)\", $textColor=\"red' x='1\")\n";
    let svg = render(src, &C4Config::default()).unwrap();
    for bad in ["<script>", "url(x)", "javascript", "expression", "x='1"] {
        assert!(!svg.contains(bad), "{bad}: {svg}");
    }
}

#[test]
fn long_direction_lines_lex_quickly() {
    let src = format!(
        "C4Context\n{}\nPerson(a, \"A\")\n",
        "direction TB ".repeat(80_000)
    );
    let started = std::time::Instant::now();
    let _ = render(&src, &C4Config::default());
    assert!(
        started.elapsed().as_secs() < 2,
        "took {:?}",
        started.elapsed()
    );
}
