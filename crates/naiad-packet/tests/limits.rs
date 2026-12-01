//! Inputs past what upstream's fixtures cover: the row cap, naiad's own text limit, and
//! numbers and options at their extremes. Each must fail with a diagnostic or render, quickly.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use naiad_core::ascii::{AsciiConfig, ascii_options};
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_core::{Error, Severity};
use naiad_packet::{
    MAX_PACKET_ROWS, PacketConfig, TEXT_LIMIT, render_ascii_preprocessed, render_preprocessed,
};

const QUICK: Duration = Duration::from_secs(10);

fn config(json: serde_json::Value) -> PacketConfig {
    serde_json::from_value(json).unwrap()
}

/// No integrator limits: these inputs test naiad's own speed and caps.
fn unlimited() -> ThemeConfig {
    ThemeConfig {
        limits: naiad_core::limits::Limits::NONE,
        ..ThemeConfig::default()
    }
}

fn render(src: &str, config: &PacketConfig) -> Result<naiad_core::Rendered, Error> {
    let start = Instant::now();
    let pre = preprocess(src);
    let r = render_preprocessed(src, &pre, config, &unlimited(), &TableMeasurer, "naiad");
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    r
}

fn ascii(src: &str, config: &PacketConfig) -> Result<String, Error> {
    let start = Instant::now();
    let pre = preprocess(src);
    let options = ascii_options(&AsciiConfig::default(), &AsciiConfig::default());
    let r = render_ascii_preprocessed(src, &pre, config, &unlimited(), &options, "naiad");
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    r.map(|t| t.text)
}

fn error_codes(r: Result<naiad_core::Rendered, Error>) -> Vec<String> {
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
fn rows_are_capped() {
    let src = format!(
        "packet\n0-{}: \"long\"\n+5: \"after\"\n",
        MAX_PACKET_ROWS * 40
    );
    let r = render(&src, &PacketConfig::default()).expect("renders");
    assert_eq!(
        r.svg.matches("class=\"packetBlock\"").count(),
        MAX_PACKET_ROWS
    );
    assert!(!r.svg.contains("after"));
    let codes: Vec<_> = r.warnings.iter().map(|w| w.code.as_str()).collect();
    assert_eq!(codes, ["PACKET_TRUNCATED"]);
    ascii(&src, &PacketConfig::default()).expect("draws");
}

#[test]
fn long_labels_over_many_rows_hit_the_text_limit() {
    // Twice the limit, spread over every row.
    let label = "x".repeat(TEXT_LIMIT / MAX_PACKET_ROWS * 2);
    let src = format!("packet\n0-{}: \"{label}\"\n", MAX_PACKET_ROWS * 32);
    assert_eq!(
        error_codes(render(&src, &PacketConfig::default())),
        ["NODE_LIMIT"]
    );
}

#[test]
fn many_fields() {
    let mut src = String::from("packet\n");
    for _ in 0..60_000 {
        src.push_str("+1: \"b\"\n");
    }
    render(&src, &PacketConfig::default()).expect("renders");
    ascii(&src, &PacketConfig::default()).expect("draws");
}

#[test]
fn huge_numbers() {
    for src in [
        "packet\n0-99999999999999999999999999: \"x\"\n",
        "packet\n+99999999999999999999999999999999999999: \"x\"\n",
        &format!("packet\n0-{}: \"x\"\n+1: \"y\"\n", "9".repeat(400)),
        &format!("packet\n+{}: \"x\"\n", "9".repeat(400)),
        "packet\nx\n99999999999999999999-99999999999999999999: \"restart\"\n",
    ] {
        let _ = render(src, &PacketConfig::default());
        let _ = ascii(src, &PacketConfig::default());
    }
}

#[test]
fn extreme_config() {
    let mut src = String::from("packet\n");
    let mut at = 0;
    for i in 0..200 {
        let _ = writeln!(src, "{at}-{}: \"f{i}\"", at + 40);
        at += 41;
    }
    src.push_str("title A title\n");
    for c in [
        serde_json::json!({"bitsPerRow": 1e300, "bitWidth": 1e300, "rowHeight": -1}),
        serde_json::json!({"bitsPerRow": 1e9, "bitOrder": "descending"}),
        serde_json::json!({"bitsPerRow": 0.5, "paddingX": "x", "paddingY": "1e400"}),
        serde_json::json!({"bitsPerRow": 4096, "bitWidth": 10000, "rowHeight": 10000}),
        serde_json::json!({"bitsPerRow": 1, "showBits": false}),
    ] {
        // A size that overflows to infinity fails as upstream does (INTERNAL); the rest draw.
        match render(&src, &config(c.clone())) {
            Ok(_) | Err(Error::Internal { .. }) => {}
            Err(e) => panic!("{e:?}"),
        }
        // Text output either draws or refuses a drawing too large for it.
        match ascii(&src, &config(c)) {
            Ok(_) | Err(Error::Internal { .. }) => {}
            Err(e) => panic!("{e:?}"),
        }
    }
}

#[test]
fn overflowing_sizes_fail_as_upstream() {
    let c = config(serde_json::json!({"bitsPerRow": 1e300, "bitWidth": 1e300}));
    match render("packet\n0-15: \"a\"\n", &c) {
        Err(Error::Internal { message }) => {
            assert_eq!(message, "Cannot write the number Infinity into SVG");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn wide_text_is_refused() {
    let c = config(serde_json::json!({"bitsPerRow": 1e12, "bitOrder": "descending"}));
    assert!(matches!(
        ascii("packet\n0-15: \"a\"\n", &c),
        Err(Error::Internal { .. })
    ));
}

#[test]
fn long_label() {
    let src = format!("packet\n0-31: \"{}\"\n", "x".repeat(100_000));
    render(&src, &PacketConfig::default()).expect("renders");
    ascii(&src, &PacketConfig::default()).expect("draws");
}
