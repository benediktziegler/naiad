//! naiad's own guarantees, which upstream does not define: long inputs and any config value
//! render quickly and never panic, and nothing draws `NaN` or `Infinity`.

use std::time::{Duration, Instant};

use naiad_core::Error;
use naiad_core::text::TableMeasurer;
use naiad_wardley::{WardleyConfig, render_svg};
use serde_json::{Value, json};

const QUICK: Duration = Duration::from_secs(10);

fn render(src: &str, config: &WardleyConfig) -> Result<String, Error> {
    let start = Instant::now();
    let r = render_svg(src, config, &TableMeasurer, "naiad");
    assert!(start.elapsed() < QUICK, "took {:?}", start.elapsed());
    if let Ok(svg) = &r {
        assert!(!svg.contains("NaN"), "{svg}");
        assert!(!svg.contains("Infinity"), "{svg}");
    }
    r
}

const MAP: &str = "wardley-beta\ntitle T\ncomponent A [0.2, 0.3] label [5, -5]\n\
                   component B [0.9, 0.7] (build) inertia\nA -> B ; l\nA +<> B\n\
                   pipeline B {\n  component b [0.5]\n}\nevolve A 0.8\nnote \"n\" [0.4, 0.4]\n\
                   annotation 1, [0.5, 0.5] \"x\"\nannotations [0.1, 0.1]\n\
                   accelerator Go [0.3, 0.3]\ndeaccelerator Stop [0.6, 0.6]\n";

#[test]
fn long_inputs_stay_fast() {
    let mut src = String::from("wardley-beta\n");
    for i in 0..3_000 {
        src.push_str(&format!(
            "component C{i} [0.{}, 0.{}]\nC{i} -> C{} ; l\nevolve C{i} 0.9\n",
            i % 10,
            (i / 10) % 10,
            i / 2
        ));
    }
    for i in 0..1_000 {
        src.push_str(&format!(
            "pipeline C{i} {{\n  component p{i} [0.5]\n}}\nannotation {i}, [0.5, 0.5] \"a{i}\"\n"
        ));
    }
    src.push_str("annotations [0.1, 0.1]\n");
    render(&src, &WardleyConfig::default()).unwrap();
    let blank = format!("wardley-beta{}", " \n".repeat(200_000));
    render(&blank, &WardleyConfig::default()).unwrap();
    let bad = format!("wardley-beta\n{}x .", "A -> B\n".repeat(50_000));
    assert!(render(&bad, &WardleyConfig::default()).is_err());
}

#[test]
fn any_config_value_renders() {
    let values = [
        Value::Null,
        json!(0),
        json!(-1),
        json!(1e308),
        json!(-1e308),
        json!(0.5),
        json!("12"),
        json!("1e999"),
        json!(" "),
        json!(true),
        json!([1]),
        json!({"a": 1}),
    ];
    for value in values {
        let v = Some(value.clone());
        let config = WardleyConfig {
            use_max_width: v.clone(),
            theme: v.clone(),
            width: v.clone(),
            height: v.clone(),
            padding: v.clone(),
            node_radius: v.clone(),
            node_label_offset: v.clone(),
            axis_font_size: v.clone(),
            label_font_size: v.clone(),
            show_grid: v,
        };
        match render(MAP, &config) {
            Ok(_) | Err(Error::Internal { .. }) => {}
            Err(e) => panic!("{value}: {e:?}"),
        }
    }
}

#[test]
fn huge_sizes_fail_cleanly() {
    for size in [
        "99999999999999999999999999999, 1",
        "0, 0",
        "1, 99999999999999999999999",
    ] {
        let src = format!("{MAP}size [{size}]\n");
        match render(&src, &WardleyConfig::default()) {
            Ok(_) | Err(Error::Internal { .. }) => {}
            Err(e) => panic!("{size}: {e:?}"),
        }
    }
}
