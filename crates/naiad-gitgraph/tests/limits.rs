//! naiad's own limits: Mermaid 12 has none, so these inputs have no upstream output. Each
//! must fail with a diagnostic or render, quickly.

use std::time::{Duration, Instant};

use naiad_core::text::TableMeasurer;
use naiad_core::{Error, Severity};
use naiad_gitgraph::{GitGraphConfig, render_svg};

const QUICK: Duration = Duration::from_secs(5);

fn render(src: &str, config: &GitGraphConfig) -> Result<String, Error> {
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
        other => panic!("expected a parse error, got {other:?}"),
    }
}

#[test]
fn too_many_commits() {
    let mut src = String::from("gitGraph\n");
    for _ in 0..=naiad_gitgraph::NODE_LIMIT {
        src.push_str("commit\n");
    }
    assert_eq!(
        error_codes(render(&src, &GitGraphConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn too_many_branches() {
    let mut src = String::from("gitGraph\n");
    for i in 0..naiad_gitgraph::NODE_LIMIT {
        src.push_str(&format!("branch b{i}\n"));
    }
    assert_eq!(
        error_codes(render(&src, &GitGraphConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn the_most_commits_lay_out_quickly() {
    // Two branches merged back and forth: every arrow is rerouted around the commits between
    // its ends, the quadratic case of v12's layout.
    let mut src = String::from("gitGraph\ncommit\nbranch b\n");
    let mut n = 1;
    while n + 4 < naiad_gitgraph::NODE_LIMIT {
        src.push_str("checkout b\ncommit\ncommit\ncheckout main\ncommit\nmerge b\n");
        n += 4;
    }
    for parallel in [false, true] {
        let config = GitGraphConfig {
            parallel_commits: parallel,
            ..GitGraphConfig::default()
        };
        assert!(render(&src, &config).is_ok());
    }
}

#[test]
fn many_branches_and_tags() {
    let mut src = String::from("gitGraph TB:\ncommit\n");
    for i in 0..2_400 {
        src.push_str(&format!("branch b{i}\ncommit tag: \"t{i}\" tag: \"u\"\n"));
    }
    assert!(render(&src, &GitGraphConfig::default()).is_ok());
}
