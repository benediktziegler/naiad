//! naiad's own limits: deep nesting stops quickly with `DEPTH_LIMIT`, as does the parent cycle
//! that overflows upstream's stack.

use naiad_core::Error;
use naiad_core::text::TableMeasurer;
use naiad_state::{ParseOptions, StateConfig, parse, render_svg};

fn codes(src: &str) -> Vec<String> {
    let (_, diagnostics) = parse(src, None, &ParseOptions::default());
    diagnostics.into_iter().map(|d| d.code).collect()
}

fn render_codes(src: &str) -> Vec<String> {
    match render_svg(src, &StateConfig::default(), &TableMeasurer, "naiad") {
        Ok(_) => Vec::new(),
        Err(Error::Parse { diagnostics }) => diagnostics.into_iter().map(|d| d.code).collect(),
        Err(e) => panic!("{e:?}"),
    }
}

#[test]
fn deep_composites_stop_at_the_limit() {
    let src = format!("stateDiagram-v2\n{}A\n", "state S {\n".repeat(5000));
    let start = std::time::Instant::now();
    let codes = codes(&src);
    assert!(codes.contains(&"DEPTH_LIMIT".to_owned()), "{codes:?}");
    assert!(start.elapsed().as_secs() < 5);
}

#[test]
fn nesting_at_the_limit_renders() {
    let open: String = (0..100).map(|i| format!("state S{i} {{\n")).collect();
    let src = format!("stateDiagram-v2\n{open}A --> B\n{}", "}\n".repeat(100));
    assert!(render_codes(&src).is_empty());
}

#[test]
fn a_state_never_becomes_its_own_parent() {
    // v12 filed `C` under itself here; upstream keeps the parents a tree (#688), so it draws.
    let src = "stateDiagram-v2\n  C --> D\n  state C {\n    state C {\n      A\n    }\n  }\n";
    assert!(render_codes(src).is_empty());
    let uncrossed = "stateDiagram-v2\n  state C {\n    state C {\n      A\n    }\n  }\n";
    assert!(render_codes(uncrossed).is_empty());
}

#[test]
fn ranges_are_bytes() {
    let src = "stateDiagram-v2\n  Ä --> B\n  Ä --> --> B\n";
    let (_, diagnostics) = parse(src, None, &ParseOptions::default());
    let r = diagnostics[0].range;
    assert!(src.is_char_boundary(r.start) && src.is_char_boundary(r.end));
    assert_eq!(&src[r.start..r.end], "-->");
}
