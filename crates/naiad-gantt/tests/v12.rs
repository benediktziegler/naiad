//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/gantt/` is parsed
//! and laid out, and compared with what v12 produced for it
//! (`conformance/experimental/v12/gantt/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`).
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error. A chart whose tasks v12 left unresolved is an error in naiad.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_core::text::TableMeasurer;
use naiad_gantt::{GanttConfig, GanttLayout, GanttModel, layout_gantt, parse};
use serde_json::{Value, json};

const TOLERANCE: f64 = 1e-6;
const FONT: &str = "\"Recursive Variable\", arial, sans-serif";

/// `conformance/experimental`, or `NAIAD_EXPERIMENTAL_ROOT` (as the generator reads it).
fn root() -> PathBuf {
    std::env::var_os("NAIAD_EXPERIMENTAL_ROOT").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/experimental"),
        PathBuf::from,
    )
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOLERANCE * a.abs().max(b.abs()).max(1.0)
}

/// Compares two JSON values; numbers with a tolerance, class lists as token lists.
fn diff(path: &str, want: &Value, got: &Value, out: &mut String) {
    match (want, got) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (
                a.as_f64().unwrap_or(f64::NAN),
                b.as_f64().unwrap_or(f64::NAN),
            );
            if !close(a, b) {
                let _ = writeln!(out, "{path}: want {a}, got {b}");
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                let _ = writeln!(out, "{path}: want {} items, got {}", a.len(), b.len());
            }
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                diff(&format!("{path}[{i}]"), x, y, out);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            for (k, x) in a {
                match b.get(k) {
                    Some(y) => diff(&format!("{path}.{k}"), x, y, out),
                    None => {
                        let _ = writeln!(out, "{path}.{k}: missing");
                    }
                }
            }
        }
        (Value::String(a), Value::String(b)) if path.ends_with(".class") => {
            let tokens = |s: &str| -> Vec<String> {
                s.split_whitespace().map(str::to_owned).collect::<Vec<_>>()
            };
            let (ta, tb) = (tokens(a), tokens(b));
            let width = |t: &[String]| -> Vec<f64> {
                t.iter()
                    .filter_map(|s| s.strip_prefix("width-"))
                    .map(|n| n.parse().unwrap_or(f64::NAN))
                    .collect()
            };
            let plain = |t: &[String]| -> Vec<String> {
                t.iter()
                    .filter(|s| !s.starts_with("width-"))
                    .cloned()
                    .collect()
            };
            let (wa, wb) = (width(&ta), width(&tb));
            if plain(&ta) != plain(&tb)
                || wa.len() != wb.len()
                || wa.iter().zip(&wb).any(|(x, y)| !close(*x, *y))
            {
                let _ = writeln!(out, "{path}: want {a:?}, got {b:?}");
            }
        }
        _ => {
            if want != got {
                let _ = writeln!(out, "{path}: want {want}, got {got}");
            }
        }
    }
}

fn time(t: f64) -> Value {
    if t.is_nan() {
        json!("invalid")
    } else {
        json!(t)
    }
}

/// The parse model in the shape of `tools/models/gantt.mjs`.
fn model_json(m: &GanttModel, config: &GanttConfig, top_axis: bool) -> Value {
    let links: serde_json::Map<String, Value> =
        m.links.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    json!({
        "title": m.title,
        "accTitle": m.acc_title,
        "accDescr": m.acc_descr,
        "dateFormat": m.date_format,
        "axisFormat": m.axis_format,
        "tickInterval": m.tick_interval,
        "todayMarker": m.today_marker,
        "includes": m.includes,
        "excludes": m.excludes,
        "inclusiveEndDates": m.inclusive_end_dates,
        "topAxis": top_axis,
        "weekday": m.weekday.name(),
        // The mode the chart is drawn in, as the generator reports it.
        "displayMode": if m.display_mode.is_empty() { &config.display_mode } else { &m.display_mode },
        "sections": m.sections,
        "links": links,
        "tasks": m.tasks.iter().map(|t| json!({
            "id": t.id,
            "section": t.section,
            "task": t.task,
            "startTime": time(t.start_time),
            "endTime": time(t.end_time),
            "renderEndTime": t.render_end_time.map(time),
            "manualEndTime": t.manual_end_time,
            "processed": true,
            "classes": t.classes,
            "active": t.active,
            "done": t.done,
            "crit": t.crit,
            "milestone": t.milestone,
            "vert": t.vert,
            "order": t.order,
        })).collect::<Vec<_>>(),
    })
}

/// The layout in the shape of `tools/geometry/gantt.mjs`.
fn layout_json(l: &GanttLayout, title: &str) -> Value {
    let rect = |id: Option<String>, r: &naiad_gantt::Rect, class: &str| json!({"id": id, "x": r.x, "y": r.y, "width": r.width, "height": r.height, "class": class});
    json!({
        "width": l.width,
        "height": l.height,
        "title": json!({"x": l.title.0, "y": l.title.1, "text": title}),
        "rows": l.rows.iter().map(|r| rect(None, &r.rect, &r.class)).collect::<Vec<_>>(),
        "excludes": l.excludes.iter().map(|e| {
            rect(Some(format!("naiad-exclude-{}", e.day)), &e.rect, "exclude-range")
        }).collect::<Vec<_>>(),
        "tasks": l.bars.iter().map(|b| rect(Some(format!("naiad-{}", b.id)), &b.rect, &b.class)).collect::<Vec<_>>(),
        "labels": l.labels.iter().map(|t| json!({
            "id": format!("naiad-{}-text", t.id),
            "x": t.x,
            "y": t.y,
            "class": t.class,
            "text": t.text,
        })).collect::<Vec<_>>(),
        "sections": l.sections.iter().map(|s| json!({
            "x": s.x,
            "y": s.y,
            "dy": format!("{}em", naiad_core::jsnum::to_string(s.dy)),
            "class": s.class,
            "rows": s.rows,
        })).collect::<Vec<_>>(),
        "axes": l.axes.iter().map(|a| json!({
            "at": [a.at.0, a.at.1],
            "ticks": a.ticks.iter().map(|t| json!({"x": t.x, "y2": a.y2, "label": t.label})).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/gantt");
    let mut names: Vec<PathBuf> = std::fs::read_dir(&cases)
        .expect("cases")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "mmd"))
        .collect();
    names.sort();
    assert!(!names.is_empty());
    let mut failures = String::new();
    for path in &names {
        let name = path.file_stem().and_then(|s| s.to_str()).expect("name");
        let src = std::fs::read_to_string(path).expect("source");
        let config_path = path.with_extension("json");
        let config_json: Value = std::fs::read_to_string(&config_path)
            .ok()
            .map(|s| serde_json::from_str(&s).expect("config json"))
            .unwrap_or(json!({}));
        let config: GanttConfig = config_json
            .get("gantt")
            .map(|g| serde_json::from_value(g.clone()).expect("gantt config"))
            .unwrap_or_default();
        let fixture = root().join(format!("v12/gantt/{name}.json"));
        let want: Value = serde_json::from_str(
            &std::fs::read_to_string(&fixture)
                .unwrap_or_else(|_| panic!("{} (run the generator)", fixture.display())),
        )
        .expect("fixture json");

        let (model, diagnostics) = parse(&src, None);
        // naiad reads front matter as Mermaid 13 does, which allows an empty block (`---` on
        // two lines); Mermaid 12 does not.
        let v13_front_matter = want["parse"]["error"]
            .as_str()
            .is_some_and(|e| e.starts_with("Diagrams beginning with --- are not valid"))
            && src.starts_with("---\n---\n");
        if v13_front_matter {
            continue;
        }
        let v12_error = want["parse"].get("error").is_some()
            || want["parse"]["tasks"]
                .as_array()
                .is_some_and(|ts| ts.iter().any(|t| t["processed"] == json!(false)));
        let mut out = String::new();
        match (&model, v12_error) {
            (None, true) => continue,
            (Some(_), true) => {
                let _ = writeln!(out, "v12 fails, naiad parses");
            }
            (None, false) => {
                let _ = writeln!(out, "naiad fails: {diagnostics:?}");
            }
            (Some(m), false) => {
                let top_axis = want["parse"]["topAxis"].as_bool().unwrap_or(false);
                diff(
                    "parse",
                    &want["parse"],
                    &model_json(m, &config, top_axis),
                    &mut out,
                );
                if let Some(layout) = want.get("layout") {
                    let mut warnings = Vec::new();
                    let laid = layout_gantt(m, &config, FONT, &TableMeasurer, &mut warnings);
                    match (laid, layout.get("error")) {
                        (Err(_), Some(_)) => {}
                        (Err(d), None) => {
                            let _ = writeln!(out, "naiad layout fails: {d:?}");
                        }
                        (Ok(_), Some(e)) => {
                            let _ = writeln!(out, "v12 render fails ({e}), naiad lays out");
                        }
                        (Ok(laid), None) => {
                            let title = layout["title"]["text"].as_str().unwrap_or_default();
                            let mut got = layout_json(&laid, title);
                            if layout["title"].is_null() {
                                got["title"] = Value::Null;
                            }
                            diff("layout", layout, &got, &mut out);
                        }
                    }
                }
            }
        }
        if !out.is_empty() {
            let _ = writeln!(failures, "--- {name}\n{out}");
        }
    }
    assert!(failures.is_empty(), "{failures}");
}
