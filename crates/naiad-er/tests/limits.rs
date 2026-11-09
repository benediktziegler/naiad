//! naiad's limits, as upstream's parser reports them: one `DEPTH_LIMIT` per subgraph opened
//! past the limit, and one `EDGE_LIMIT` when relationships run over; large inputs stay fast.

use naiad_er::{ParseOptions, parse};

fn nested(depth: usize) -> String {
    let open: String = (0..depth).map(|i| format!("subgraph S{i}\n")).collect();
    format!(
        "erDiagram\n{open}A ||--o{{ B : x\n{}",
        "end\n".repeat(depth)
    )
}

fn chain(n: usize) -> String {
    let rels: String = (0..n)
        .map(|i| format!("E{i} ||--o{{ E{} : x\n", i + 1))
        .collect();
    format!("erDiagram\n{rels}")
}

fn codes(src: &str) -> Vec<String> {
    let (_, diagnostics) = parse(src, None, &ParseOptions::default());
    diagnostics.into_iter().map(|d| d.code).collect()
}

#[test]
fn nesting_past_the_limit_reports_each_level() {
    assert!(codes(&nested(100)).is_empty());
    assert_eq!(codes(&nested(103)), ["DEPTH_LIMIT"; 3]);
    let start = std::time::Instant::now();
    let deep = codes(&nested(5000));
    assert_eq!(deep.len(), 4900);
    assert!(deep.iter().all(|c| c == "DEPTH_LIMIT"));
    assert!(start.elapsed().as_secs() < 5);
}

#[test]
fn relationships_stop_at_the_limit() {
    let src = chain(10_001);
    let start = std::time::Instant::now();
    let (model, diagnostics) = parse(&src, None, &ParseOptions::default());
    assert_eq!(
        diagnostics
            .iter()
            .map(|d| d.code.as_str())
            .collect::<Vec<_>>(),
        ["EDGE_LIMIT"]
    );
    assert_eq!(model.relationships.len(), 5000);
    assert_eq!(model.entities.len(), 10_000);
    assert!(start.elapsed().as_secs() < 5);
}

#[test]
fn ranges_are_bytes() {
    let src = "erDiagram\n  Ä ||--o{ B : x\n  Ä ||-- B : x\n";
    let (_, diagnostics) = parse(src, None, &ParseOptions::default());
    let r = diagnostics[0].range;
    assert!(src.is_char_boundary(r.start) && src.is_char_boundary(r.end));
}
