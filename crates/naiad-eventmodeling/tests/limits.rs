//! Large and odd inputs: the parser and layout stay linear and never panic.

use std::time::{Duration, Instant};

use naiad_core::Error;
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_eventmodeling::{EventModelingConfig, parse, render_preprocessed};

/// No integrator limits: these inputs test naiad's own speed and caps.
fn unlimited() -> ThemeConfig {
    ThemeConfig {
        limits: naiad_core::limits::Limits::NONE,
        ..ThemeConfig::default()
    }
}

fn quick(src: &str) -> Result<String, Error> {
    let start = Instant::now();
    let pre = preprocess(src);
    let r = render_preprocessed(
        src,
        &pre,
        &EventModelingConfig::default(),
        &unlimited(),
        &TableMeasurer,
        "em",
    )
    .map(|r| r.svg);
    assert!(start.elapsed() < Duration::from_secs(20), "slow");
    r
}

#[test]
fn many_frames() {
    let mut src = String::from("eventmodeling\n");
    for k in 0..3000 {
        let kind = ["ui", "cmd", "evt", "rmo", "pcr"][k % 5];
        src.push_str(&format!(
            "  tf {:03} {kind} N{k} ->> {:03}\n",
            k % 1000,
            (k + 7) % 1000
        ));
    }
    // Ids repeat after 999: duplicates are errors, reported once each.
    let (_, diagnostics) = parse(&src, None);
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == "EVENTMODELING_DUPLICATE_FRAME")
    );
    let mut ok = String::from("eventmodeling\n");
    for k in 0..999 {
        ok.push_str(&format!("  tf {k:03} evt N{k}\n"));
    }
    assert!(quick(&ok).unwrap().contains("data-id=\"frame:998\""));
}

#[test]
fn many_sources_in_one_frame() {
    let mut src = String::from("eventmodeling\n  tf 01 cmd A\n  tf 02 evt B");
    for _ in 0..20_000 {
        src.push_str(" ->> 01 ->> 02 ->> 03");
    }
    let svg = quick(&src).unwrap();
    assert!(svg.contains("relation:01-&gt;02"));
}

#[test]
fn long_and_unclosed_text() {
    let data = "word ".repeat(20_000);
    quick(&format!("eventmodeling\n  tf 01 ui A {{ {data} }}")).unwrap();
    let lines: String = (0..20_000).map(|k| format!("line {k}\n")).collect();
    quick(&format!(
        "eventmodeling\n  tf 01 ui A [[D]]\n  data D {{\n{lines}}}"
    ))
    .unwrap();
    for open in ["{", "\"", "'", "/*", "accDescr {", "%%{", "---\n"] {
        let src = format!(
            "eventmodeling\n{}",
            format!("  tf 01 ui A {open}\n").repeat(5_000)
        );
        let _ = quick(&src);
    }
}

#[test]
fn padding_at_the_edge_stays_finite() {
    let config: EventModelingConfig =
        serde_json::from_value(serde_json::json!({"padding": 1e307})).unwrap();
    let src = "eventmodeling\n  tf 01 ui A\n  tf 02 cmd B";
    let r = render_preprocessed(
        src,
        &preprocess(src),
        &config,
        &ThemeConfig::default(),
        &TableMeasurer,
        "em",
    );
    assert!(r.is_ok(), "{r:?}");
}
