//! naiad's own limits: Mermaid 12 has none, so these inputs have no upstream output. Each
//! must fail with a diagnostic or render, quickly.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::text::TableMeasurer;
use naiad_core::{Error, Severity};
use naiad_eventmodeling::{EventModelingConfig, render_svg};

const QUICK: Duration = Duration::from_secs(5);

fn render(src: &str) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_svg(
        src,
        &EventModelingConfig::default(),
        &TableMeasurer,
        "naiad",
    );
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    r
}

#[test]
fn every_frame_id_renders() {
    // Ids have at most three digits: 1,110 distinct ones, `0` to `999`, `00` to `99` and
    // `000` to `099`… `1`, `01` and `001` all differ.
    let mut src = String::from("eventmodeling\n");
    let mut n = 0;
    for width in 1..=3 {
        for i in 0..10usize.pow(width) {
            let kind = ["ui", "cmd", "evt", "rmo"][i % 4];
            let _ = writeln!(
                src,
                "  tf {i:0width$} {kind} n{i}.F{i}",
                width = width as usize
            );
            n += 1;
        }
    }
    assert_eq!(n, 1_110);
    assert!(render(&src).is_ok());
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
fn data_is_limited() {
    let word = "W".repeat(200_000);
    let data = format!("data D {{\n{word} {}\n}}\n", "a b ".repeat(20_000));
    let mut src = format!("eventmodeling\n{data}");
    for i in 0..3 {
        let _ = writeln!(src, "  tf {i} ui F [[D]]");
    }
    assert!(render(&src).is_ok());
    for i in 3..1_000 {
        let _ = writeln!(src, "  tf {i} ui F [[D]]");
    }
    assert_eq!(error_codes(render(&src)), ["TEXT_LIMIT"]);
}

#[test]
fn many_sources_are_quick() {
    let mut src = String::from("eventmodeling\n");
    for i in 0..1_000 {
        let _ = write!(src, "  tf {i} evt F");
        for j in 0..300 {
            let _ = write!(src, " ->> {j}");
        }
        src.push('\n');
    }
    assert!(render(&src).is_ok());
}
