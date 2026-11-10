//! naiad's own guarantees, which Mermaid 12 does not define: long inputs and extreme configs
//! render quickly and never panic, and nothing draws `NaN` or `Infinity`.

use std::time::{Duration, Instant};

use naiad_core::Error;
use naiad_core::text::TableMeasurer;
use naiad_wardley::{MAX_SIZE, WardleyConfig, render_svg};

const QUICK: Duration = Duration::from_secs(10);

fn render(src: &str, config: &WardleyConfig) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_svg(src, config, &TableMeasurer, "naiad");
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    r
}

fn finite(svg: &str) {
    assert!(!svg.contains("NaN"), "{svg}");
    assert!(!svg.contains("Infinity"), "{svg}");
}

#[test]
fn long_inputs_stay_fast() {
    // Many nodes, links resolved by label, pipelines and trends.
    let mut src = String::from("wardley-beta\n");
    for i in 0..5_000 {
        src.push_str(&format!(
            "component C{i} [0.{}, 0.{}]\nC{i} -> C{} ; l\nevolve C{i} 0.9\n",
            i % 10,
            (i / 10) % 10,
            i / 2
        ));
    }
    for i in 0..2_000 {
        src.push_str(&format!(
            "pipeline C{i} {{\n  component p{i} [0.5]\n  component q [0.25]\n}}\nannotation {i}, [0.5, 0.5] \"a{i}\"\n"
        ));
    }
    src.push_str("annotations [0.1, 0.1]\nq -> C1\n");
    finite(&render(&src, &WardleyConfig::default()).unwrap());
    let blank = format!(
        "{}wardley-beta{}",
        "\n".repeat(200_000),
        " \n".repeat(200_000)
    );
    assert!(render(&blank, &WardleyConfig::default()).is_ok());
    let bad = format!("wardley-beta\n{}x .", "A -> B\n".repeat(50_000));
    assert!(render(&bad, &WardleyConfig::default()).is_err());
}

#[test]
fn extreme_values_render() {
    let src = "wardley-beta\nsize [99999999999999999999999999999, 0]\n\
               component A [0.5, 0.5] label [-99999999999999999999999999999, 99999999999999999999999]\n\
               component B [0.5, 0.5] (market) inertia\nA -> B ; same place\nA +'x'<> B\n\
               evolve A 0.5\nannotation 99999999999999999999999999, [1, 0] \"far\"\n\
               annotations [100, 100]\n";
    finite(&render(src, &WardleyConfig::default()).unwrap());
    for (w, p, r, f) in [
        (0.0, 0.0, 0.0, 0.0),
        (MAX_SIZE, MAX_SIZE, MAX_SIZE, MAX_SIZE),
        (1.0, MAX_SIZE, 0.5, 1e-9),
    ] {
        let config = WardleyConfig {
            width: w,
            height: w,
            padding: p,
            node_radius: r,
            node_label_offset: r,
            axis_font_size: f,
            label_font_size: f,
            show_grid: true,
            ..WardleyConfig::default()
        };
        let src = "wardley-beta\ncomponent A [0.2, 0.3]\ncomponent B [0.9, 0.7]\nA -> B ; l\n\
                   pipeline B {\n  component b [0.5]\n}\nevolve A 0.8\n\
                   annotation 1, [0.5, 0.5] \"x\"\nannotations [0.0, 0.0]\n";
        finite(&render(src, &config).unwrap());
    }
}

#[test]
fn odd_text_does_not_panic() {
    for src in [
        "",
        "wardley-beta",
        "WARDLEY-BETA",
        "wardley-beta\u{a0}",
        "wardley-beta\r\n",
        "wardley-beta\r",
        "wardley-beta\u{2028}",
        "wardley-beta %%",
        "wardley-beta\naccDescr {",
        "wardley-beta\ntitle",
        "wardley-beta\n---\n",
        "wardley-beta\nnote \"",
        "wardley-beta\nnote \"\\",
        "wardley-beta\nA +'",
        "wardley-beta\nA +'x",
        "wardley-beta\nA ;",
        "wardley-beta\ncomponent \"😀\u{200b}\" [0.5, 0.5]",
        "wardley-beta\nnote \"#35;#9999999999;#x;\" [0.5, 0.5]",
        "wardley-beta\npipeline A {\n}",
        "wardley-beta\nevolution A -> B @ 99999999999999999999.5",
        "\u{feff}wardley-beta",
    ] {
        let _ = render_svg(src, &WardleyConfig::default(), &TableMeasurer, "i");
    }
}
