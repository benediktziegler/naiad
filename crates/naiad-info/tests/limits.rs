//! naiad's own guarantees, which Mermaid 12 does not define: long inputs render quickly and
//! never panic.

use naiad_core::text::TableMeasurer;
use naiad_info::render_svg;

#[test]
fn long_inputs_stay_fast() {
    let start = std::time::Instant::now();
    let mut src = String::from("info showInfo\n");
    for i in 0..20_000 {
        src.push_str(&format!(
            "title t{i}\naccTitle: a\naccDescr {{\n  d\n}}\n\n%% c\n"
        ));
    }
    assert!(render_svg(&src, &Default::default(), &TableMeasurer, "i").is_ok());
    let blank = format!("{}info{}", "\n".repeat(200_000), " \n".repeat(200_000));
    assert!(render_svg(&blank, &Default::default(), &TableMeasurer, "i").is_ok());
    let bad = format!("info\n{}x", "title t\n".repeat(50_000));
    assert!(render_svg(&bad, &Default::default(), &TableMeasurer, "i").is_err());
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

#[test]
fn odd_text_does_not_panic() {
    for src in [
        "",
        "info",
        "info\u{a0}",
        "info\r\n",
        "info\u{2028}",
        "info %%",
        "info\naccDescr {",
        "info\naccDescr {\n}",
        "info\ntitle",
        "info\n---\n",
        "info😀",
        "\u{feff}info",
    ] {
        let _ = render_svg(src, &Default::default(), &TableMeasurer, "i");
    }
}
