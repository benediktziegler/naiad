//! Checks label layout against upstream on the labels in `conformance/text/labels.json`, and
//! how labels are read on `conformance/text/sources.json` (regenerate both with
//! `node conformance/tools/text.mjs`).

use naiad_core::text::{
    Font, LabelOptions, Markup, Style, TableMeasurer, label_source, layout_label_with,
    markdown_outside,
};
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

#[test]
fn matches_upstream() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../conformance/text/labels.json"
    );
    let cases: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("json");
    let only = std::env::var("NAIAD_CASE")
        .ok()
        .and_then(|c| c.parse::<usize>().ok());
    let mut failures = Vec::new();
    for (c, case) in cases.iter().enumerate() {
        if only.is_some_and(|o| o != c) {
            continue;
        }
        let text = case["text"].as_str().unwrap();
        let font = Font {
            family: case["font"]["family"].as_str().unwrap().into(),
            size: case["font"]["size"].as_f64().unwrap(),
            weight: 400,
        };
        let max = case["max"].as_f64().unwrap_or(f64::INFINITY);
        let options = LabelOptions {
            markdown: false,
            markup: match case["markup"].as_str().unwrap() {
                "markdown" => Markup::Markdown,
                "emphasis" => Markup::Emphasis,
                _ => Markup::Plain,
            },
            style: Style(case["style"].as_u64().unwrap() as u8),
            keep_words: false,
            inline: None,
            tags_only: false,
        };
        let b = layout_label_with(text, &font, max, &TableMeasurer, options);
        let want = &case["box"];
        type Line = Vec<(String, u8, f64, Option<f64>, Option<f64>)>;
        let lines: Vec<Line> = b
            .lines
            .iter()
            .map(|l| {
                l.iter()
                    .map(|r| {
                        (
                            r.text.clone(),
                            r.style.0,
                            r.width,
                            r.attrs.font_size,
                            r.attrs.dy,
                        )
                    })
                    .collect()
            })
            .collect();
        let want_lines: Vec<Line> = want["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| {
                l.as_array()
                    .unwrap()
                    .iter()
                    .map(|r| {
                        (
                            r[0].as_str().unwrap().to_owned(),
                            r[1].as_u64().unwrap() as u8,
                            r[2].as_f64().unwrap(),
                            r[3].as_f64(),
                            r[4].as_f64(),
                        )
                    })
                    .collect()
            })
            .collect();
        let nums = |v: &Value| -> Vec<f64> {
            v.as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_f64().unwrap())
                .collect()
        };
        let same_lines = lines.len() == want_lines.len()
            && lines.iter().zip(&want_lines).all(|(a, b)| {
                a.len() == b.len()
                    && a.iter().zip(b).all(|(x, y)| {
                        let opt = |a: Option<f64>, b: Option<f64>| match (a, b) {
                            (Some(a), Some(b)) => close(a, b),
                            (a, b) => a == b,
                        };
                        x.0 == y.0
                            && x.1 == y.1
                            && close(x.2, y.2)
                            && opt(x.3, y.3)
                            && opt(x.4, y.4)
                    })
            });
        let same_nums = |a: &[f64], b: &[f64]| {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| close(*x, *y))
        };
        let ok = same_lines
            && same_nums(&b.indents, &nums(&want["indents"]))
            && same_nums(&b.widths, &nums(&want["widths"]))
            && close(b.width, want["width"].as_f64().unwrap())
            && close(b.height, want["height"].as_f64().unwrap())
            && b.left == want["left"].as_bool().unwrap();
        if !ok {
            failures.push(format!(
                "case {c} {text:?} max {max}: {lines:?} {:?} vs {want_lines:?} {}",
                b.indents, want["indents"]
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} differ:\n{}",
        failures.len(),
        cases.len(),
        failures[..failures.len().min(8)].join("\n")
    );
}

#[test]
fn reads_labels_as_upstream() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../conformance/text/sources.json"
    );
    let cases: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("json");
    let mut failures = Vec::new();
    for (c, case) in cases.iter().enumerate() {
        let label = case["label"].as_str().unwrap();
        let s = label_source(
            label,
            case["markdown"].as_bool().unwrap(),
            case["alwaysOn"].as_bool().unwrap(),
        );
        let markup = if s.markup == Markup::Markdown {
            "markdown"
        } else {
            "plain"
        };
        let outside = markdown_outside(&s);
        if s.text != case["text"].as_str().unwrap()
            || markup != case["markup"].as_str().unwrap()
            || outside != case["outside"].as_bool().unwrap()
        {
            failures.push(format!(
                "case {c} {label:?}: {:?} {markup} {outside} vs {} {} {}",
                s.text, case["text"], case["markup"], case["outside"]
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} differ:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}
