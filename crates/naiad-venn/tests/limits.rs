//! naiad's own guarantees, which Mermaid 12 does not define: long inputs and extreme configs
//! render or fail quickly and never panic.

use std::time::{Duration, Instant};

use naiad_core::Error;
use naiad_core::text::TableMeasurer;
use naiad_venn::{MAX_SIZE, NAME_LIMIT, NODE_LIMIT, VennConfig, render_svg};

const QUICK: Duration = Duration::from_secs(10);

fn render(src: &str, config: &VennConfig) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_svg(src, config, &TableMeasurer, "naiad");
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    r
}

fn codes(r: Result<String, Error>) -> Vec<String> {
    match r {
        Err(Error::Parse { diagnostics }) => diagnostics
            .into_iter()
            .filter(|d| d.severity == naiad_core::Severity::Error)
            .map(|d| d.code)
            .collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn many_sets_stay_fast() {
    // As many sets as naiad reads: laid out, or refused with LAYOUT_LIMIT.
    let mut src = String::from("venn-beta\n");
    for i in 0..NODE_LIMIT {
        src.push_str(&format!("set S{i}:{}\n", i % 7 + 1));
    }
    match render(&src, &VennConfig::default()) {
        Ok(svg) => assert!(!svg.contains("NaN")),
        Err(e) => assert_eq!(codes(Err(e)), ["LAYOUT_LIMIT"]),
    }
    src.push_str("set one\n");
    assert_eq!(codes(render(&src, &VennConfig::default())), ["NODE_LIMIT"]);
}

#[test]
fn wide_unions_stay_fast() {
    // Unions of as many sets as naiad reads, each adding thousands of pairs.
    let names: Vec<String> = (0..NAME_LIMIT).map(|i| format!("S{i}")).collect();
    let mut src = String::from("venn-beta\n");
    for n in &names {
        src.push_str(&format!("set {n}\n"));
    }
    for i in 0..20 {
        src.push_str(&format!("union {}:{i}\n", names.join(",")));
    }
    for n in &names[..20] {
        src.push_str(&format!("text {} t[\"x\"]\n", names.join(",")));
        src.push_str(&format!("text {n} u\n"));
    }
    let _ = render(&src, &VennConfig::default());
    let too_many: Vec<String> = (0..=NAME_LIMIT).map(|i| format!("S{i}")).collect();
    let src = format!("venn-beta\nset S0\nunion {}\n", too_many.join(","));
    assert_eq!(codes(render(&src, &VennConfig::default())), ["NODE_LIMIT"]);
}

#[test]
fn extreme_configs_render() {
    let src = "venn-beta\ntitle T\nset A:1e300\nset B:1e-300\nunion A,B:1\ntext A x\n";
    for (w, h, p) in [
        (MAX_SIZE, MAX_SIZE, MAX_SIZE),
        (1e-9, 1e-9, 0.0),
        (1.0, MAX_SIZE, MAX_SIZE),
    ] {
        let config = VennConfig {
            width: w,
            height: h,
            padding: p,
            use_debug_layout: true,
            ..VennConfig::default()
        };
        let _ = render(src, &config);
        let _ = render(
            "venn-beta\nset A\nset B\nset C\nunion A,B\ntext A,B n\n",
            &config,
        );
    }
}
