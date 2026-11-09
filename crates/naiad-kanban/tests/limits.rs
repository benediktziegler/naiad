//! naiad's own limits, which Mermaid 12 does not have: every input renders or fails quickly.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::text::TableMeasurer;
use naiad_core::{Error, Severity};
use naiad_kanban::{DRAW_LIMIT, KanbanConfig, NODE_LIMIT, TEXT_LIMIT, render_svg};

const QUICK: Duration = Duration::from_secs(5);

fn render(src: &str) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_svg(src, &KanbanConfig::default(), &TableMeasurer, "naiad");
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
fn too_many_nodes() {
    let mut src = String::from("kanban\n  s[S]\n");
    for i in 0..NODE_LIMIT {
        let _ = writeln!(src, "    n{i}[Item {i}]");
    }
    assert_eq!(error_codes(render(&src)), ["NODE_LIMIT"]);
}

#[test]
fn many_nodes_render() {
    let mut src = String::from("kanban\n");
    for s in 0..20 {
        let _ = writeln!(src, "  s{s}[Section **{s}**]");
        for i in 0..100 {
            let _ = writeln!(
                src,
                "    n{s}_{i}[\"`Item *{i}* with a longer title that wraps`\"]@{{ ticket: T-{i}, assigned: x, priority: High }}"
            );
        }
    }
    let r = render(&src);
    assert!(r.is_ok(), "{:?}", error_codes(r));
}

#[test]
fn shared_section_ids_stop() {
    // Every section named `s` lists the items of all of them, in the DB and again when drawn
    // (as in Mermaid 12): cubic, so naiad stops.
    let mut src = String::from("kanban\n");
    for _ in 0..1_000 {
        src.push_str("  s[S]\n    i[Item]\n");
    }
    assert_eq!(error_codes(render(&src)), ["NODE_LIMIT"]);
    // Fewer render, each item measured once.
    let mut src = String::from("kanban\n");
    for _ in 0..15 {
        src.push_str("  s[S]\n    i[Item]\n");
    }
    let r = render(&src);
    assert!(r.is_ok(), "{:?}", error_codes(r));
}

#[test]
fn too_much_text() {
    let label = "a".repeat(TEXT_LIMIT / 4);
    let mut src = String::from("kanban\n  s[S]\n");
    for i in 0..5 {
        let _ = writeln!(src, "    n{i}[{label}]");
    }
    assert_eq!(error_codes(render(&src)), ["NODE_LIMIT"]);
}

#[test]
fn repeated_long_labels_stop_quickly() {
    // Sections that share an id list every item once per such section, in the model and
    // again when drawn: 8 sections with one 112 KB label each draw 512 items.
    let label = "a".repeat(112_000);
    let mut src = String::from("kanban\n");
    for i in 0..8 {
        let _ = writeln!(src, "  s[S]\n    i{i}[{label}]");
    }
    let start = std::time::Instant::now();
    assert_eq!(error_codes(render(&src)), ["NODE_LIMIT"]);
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    // 70 sections with one 14 KB label each list 4,900 items, past `DRAW_LIMIT`.
    let label = "a".repeat(14_000);
    let mut src = String::from("kanban\n");
    for i in 0..70 {
        let _ = writeln!(src, "  s[S]\n    i{i}[{label}]");
    }
    const { assert!(70 * 70 * 14_000 > DRAW_LIMIT) };
    let start = std::time::Instant::now();
    assert_eq!(error_codes(render(&src)), ["NODE_LIMIT"]);
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}

#[test]
fn long_markdown_labels_render() {
    // Past marked's limits a label is drawn as plain text.
    let nested = format!("{}x{}", "*".repeat(5_000), "*".repeat(5_000));
    let long = "**a** ".repeat(5_000);
    let src = format!("kanban\n  s[S]\n    a[\"`{nested}`\"]\n    b[\"`{long}`\"]\n");
    let r = render(&src);
    assert!(r.is_ok(), "{:?}", error_codes(r));
}
