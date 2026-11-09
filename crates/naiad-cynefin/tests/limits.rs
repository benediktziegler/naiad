//! naiad's own guarantees, which Mermaid 12 does not define: long inputs and extreme configs
//! render quickly and never panic.

use std::time::{Duration, Instant};

use naiad_core::Error;
use naiad_core::text::TableMeasurer;
use naiad_cynefin::{CynefinConfig, MAX_SIZE, render_svg};

const QUICK: Duration = Duration::from_secs(10);

fn render(src: &str, config: &CynefinConfig) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_svg(src, config, &TableMeasurer, "naiad");
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    r
}

#[test]
fn long_inputs_stay_fast() {
    let mut src = String::from("cynefin-beta\n");
    for i in 0..20_000 {
        src.push_str(&format!(
            "complex \"item {i}\"\nchaotic --> clear : \"t{i}\"\ntitle t{i}\n\n%% c\n"
        ));
    }
    assert!(render(&src, &CynefinConfig::default()).is_ok());
    let items = format!("cynefin-beta\nconfusion\n{}", "\"x\"\n".repeat(100_000));
    let svg = render(&items, &CynefinConfig::default()).unwrap();
    assert!(svg.contains("+99997 more"));
    let blank = format!(
        "{}cynefin-beta{}",
        "\n".repeat(200_000),
        " \n".repeat(200_000)
    );
    assert!(render(&blank, &CynefinConfig::default()).is_ok());
    let bad = format!("cynefin-beta\n{}x", "clear \"a\"\n".repeat(50_000));
    assert!(render(&bad, &CynefinConfig::default()).is_err());
}

#[test]
fn extreme_configs_render() {
    let src = "cynefin-beta\ncomplex \"a\"\ncomplex --> clear : \"b\"\nconfusion --> chaotic\n";
    for (w, h, p, a, seed) in [
        (1.0, 1.0, 0.0, 0.0, f64::MAX),
        (MAX_SIZE, MAX_SIZE, MAX_SIZE, MAX_SIZE, f64::MIN),
        (1.0, MAX_SIZE, 0.5, 1e-9, -0.5),
        (MAX_SIZE, 1.0, 0.0, MAX_SIZE, 4_294_967_296.0 * 3.0 + 1.0),
    ] {
        let config = CynefinConfig {
            width: w,
            height: h,
            padding: p,
            boundary_amplitude: a,
            seed,
            ..CynefinConfig::default()
        };
        let svg = render(src, &config).unwrap();
        assert!(!svg.contains("NaN"), "{svg}");
        assert!(!svg.contains("Infinity"), "{svg}");
    }
}

#[test]
fn odd_text_does_not_panic() {
    for src in [
        "",
        "cynefin-beta",
        "cynefin-beta:",
        "cynefin-beta\u{a0}",
        "cynefin-beta\r\n",
        "cynefin-beta\u{2028}",
        "cynefin-beta %%",
        "cynefin-beta\naccDescr {",
        "cynefin-beta\naccDescr {\n}",
        "cynefin-beta\ntitle",
        "cynefin-beta\n---\n",
        "cynefin-beta\ncomplex \"",
        "cynefin-beta\ncomplex \"\\",
        "cynefin-beta\ncomplex --> clear :",
        "cynefin-beta\nclear \"😀\u{200b}\"",
        "cynefin-beta\nclear \"\u{200b}\"",
        "cynefin-beta\nclear \"#35;#9999999999;#x;\"",
        "\u{feff}cynefin-beta",
    ] {
        let _ = render_svg(src, &CynefinConfig::default(), &TableMeasurer, "i");
    }
}
