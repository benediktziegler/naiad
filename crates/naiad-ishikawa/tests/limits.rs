//! naiad's own guarantees, which Mermaid 12 does not define: long and deep inputs and extreme
//! configs render quickly and never panic.

use std::time::{Duration, Instant};

use naiad_core::Error;
use naiad_core::text::TableMeasurer;
use naiad_ishikawa::{DEPTH_LIMIT, IshikawaConfig, MAX_PADDING, NODE_LIMIT, render_svg};

const QUICK: Duration = Duration::from_secs(10);

fn render(src: &str, config: &IshikawaConfig) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_svg(src, config, &TableMeasurer, "naiad");
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    r
}

fn codes(r: Result<String, Error>) -> Vec<String> {
    match r {
        Err(Error::Parse { diagnostics }) => diagnostics.into_iter().map(|d| d.code).collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn long_inputs_stay_fast() {
    // As many causes as naiad reads, each with a sub-cause, spread over both sides.
    let mut src = String::from("ishikawa\nRoot\n");
    for i in 0..(NODE_LIMIT - 1) / 2 {
        src.push_str(&format!("  cause {i}\n    sub {i} %% c\n"));
    }
    let svg = render(&src, &IshikawaConfig::default()).unwrap();
    assert!(!svg.contains("NaN"));
    src.push_str("  one\n  two\n");
    assert_eq!(
        codes(render(&src, &IshikawaConfig::default())),
        ["NODE_LIMIT"]
    );
    // As deep as naiad draws.
    let mut deep = String::from("ishikawa\nRoot\n");
    for i in 0..DEPTH_LIMIT {
        deep.push_str(&format!(
            "{}x{i} long enough to wrap in two\n",
            " ".repeat(i + 1)
        ));
    }
    let svg = render(&deep, &IshikawaConfig::default()).unwrap();
    assert!(!svg.contains("NaN") && !svg.contains("Infinity"));
    deep.push_str(&format!("{}too deep\n", " ".repeat(DEPTH_LIMIT + 1)));
    assert_eq!(
        codes(render(&deep, &IshikawaConfig::default())),
        ["DEPTH_LIMIT"]
    );
    // Long labels and blank lines.
    let long = format!(
        "ishikawa\n{}\n  {}\n",
        "word ".repeat(50_000),
        "<br>".repeat(50_000)
    );
    assert!(render(&long, &IshikawaConfig::default()).is_ok());
    let blank = format!("{}ishikawa{}", "\n".repeat(200_000), " \n".repeat(200_000));
    assert!(render(&blank, &IshikawaConfig::default()).is_ok());
}

#[test]
fn extreme_configs_render() {
    let src = "ishikawa\nRoot\n  a\n    b\n      c\n  d\n";
    for (padding, font_size) in [
        (0.0, 1e-9),
        (MAX_PADDING, 1_000.0),
        (0.5, f64::NAN),
        (3.0, f64::INFINITY),
        (1.0, -4.0),
    ] {
        let config = IshikawaConfig {
            diagram_padding: padding,
            font_size,
            ..IshikawaConfig::default()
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
        "ishikawa",
        "ishikawa ",
        "ishikawa\u{a0}x",
        "ishikawa\r\n",
        "ishikawa\u{2028}x",
        "ishikawa %%",
        "ishikawa\n\u{2028}\n",
        "ishikawa\n<br",
        "ishikawa\nx<br/",
        "ishikawa\n😀\u{200b}\n \u{200b}",
        "ishikawa\n#35;#9999999999;#x;\n  &",
        "\u{feff}ishikawa\nx",
        "ishikawa\n\u{3000}\u{3000}x\n\t y\n",
    ] {
        if let Ok(svg) = render_svg(src, &IshikawaConfig::default(), &TableMeasurer, "i") {
            assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"), "{svg}");
        }
    }
}
