//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/venn/` is parsed,
//! laid out, and compared with what v12 produced for it
//! (`conformance/experimental/v12/venn/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`): v12's DB, and the geometry of its SVG
//! (`tools/geometry/venn.mjs`: the areas' outlines and labels, the title, the text nodes'
//! boxes), which the test builds from naiad's layout in the same shape. Numbers compare with
//! a tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error. Where v12 draws `NaN`s (a negative size), naiad fails instead.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_core::config::{merge, resolve_text, text_config};
use naiad_core::jsnum::to_string as js;
use naiad_core::preprocess::preprocess;
use naiad_core::text::TableMeasurer;
use naiad_core::theme::ThemeConfig;
use naiad_venn::{
    Outline, VennConfig, VennLayout, VennModel, layout_venn, parse, render_preprocessed, venn,
};
use serde_json::{Value, json};

fn root() -> PathBuf {
    std::env::var_os("NAIAD_EXPERIMENTAL_ROOT").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/experimental"),
        PathBuf::from,
    )
}

const TOLERANCE: f64 = 1e-6;

fn close(a: f64, b: f64) -> bool {
    // naiad's writer rounds numbers to two decimals.
    (a - b).abs() <= TOLERANCE * a.abs().max(b.abs()).max(1.0) + 0.005
}

/// An attribute value as tokens: numbers, and the other characters one by one (white space
/// dropped).
enum Tok {
    Num(f64),
    Char(char),
}

fn tokens(s: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let starts_number = c.is_ascii_digit()
            || (c == '-' || c == '.')
                && chars
                    .get(i + 1)
                    .is_some_and(|d| d.is_ascii_digit() || *d == '.');
        if starts_number {
            let mut j = i + 1;
            while j < chars.len()
                && (chars[j].is_ascii_digit()
                    || chars[j] == '.'
                    || (chars[j] == 'e'
                        && chars
                            .get(j + 1)
                            .is_some_and(|d| d.is_ascii_digit() || *d == '-' || *d == '+'))
                    || ((chars[j] == '-' || chars[j] == '+') && chars[j - 1] == 'e'))
            {
                j += 1;
            }
            let text: String = chars[i..j].iter().collect();
            match text.parse() {
                Ok(v) => out.push(Tok::Num(v)),
                Err(_) => out.extend(text.chars().map(Tok::Char)),
            }
            i = j;
        } else {
            if !c.is_whitespace() {
                out.push(Tok::Char(c));
            }
            i += 1;
        }
    }
    out
}

/// v12's `cleanUpSvgCode` writes every `<br>` of the document as `<br/>`, attributes included.
fn same_tokens(a: &str, b: &str) -> bool {
    let (a, b) = (a.replace("<br/>", "<br>"), b.replace("<br/>", "<br>"));
    let (ta, tb) = (tokens(&a), tokens(&b));
    ta.len() == tb.len()
        && ta.iter().zip(&tb).all(|(x, y)| match (x, y) {
            (Tok::Num(x), Tok::Num(y)) => close(*x, *y),
            (Tok::Char(x), Tok::Char(y)) => x == y,
            _ => false,
        })
}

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
            for k in b.keys().filter(|k| !a.contains_key(*k)) {
                let _ = writeln!(out, "{path}.{k}: not in v12");
            }
        }
        (Value::String(a), Value::String(b))
            if path.contains("layout") && !path.ends_with(".text") =>
        {
            if !same_tokens(a, b) {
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

fn model_json(m: &VennModel) -> Value {
    json!({
        "title": m.title,
        "subsets": m.subsets.iter().map(|s| json!({
            "sets": s.sets, "size": s.size, "label": s.label,
        })).collect::<Vec<_>>(),
        "textNodes": m.text_nodes.iter().map(|t| json!({
            "sets": t.sets, "id": t.id, "label": t.label,
        })).collect::<Vec<_>>(),
        "styles": m.styles.iter().map(|s| json!({
            "targets": s.targets,
            "styles": s.styles.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

/// A number as JSON: `null` for `NaN`, as `JSON.stringify` writes it.
fn num(v: f64) -> Value {
    if v.is_finite() { json!(v) } else { Value::Null }
}

/// venn.js's `arcsToPath`, unrounded.
fn path(o: &Outline) -> String {
    match o {
        Outline::Empty => "M 0 0".to_owned(),
        Outline::Circle(c) => format!(
            "M {} {} m {} 0 a {} {} 0 1 0 {} 0 a {} {} 0 1 0 {} 0",
            js(c.x),
            js(c.y),
            js(-c.radius),
            js(c.radius),
            js(c.radius),
            js(c.radius * 2.0),
            js(c.radius),
            js(c.radius),
            js(-c.radius * 2.0),
        ),
        Outline::Arcs { start, arcs } => {
            let mut d = format!("M {} {}", js(start.x), js(start.y));
            for (r, large, end) in arcs {
                d.push_str(&format!(
                    " A {} {} 0 {} 1 {} {}",
                    js(*r),
                    js(*r),
                    u8::from(*large),
                    js(end.x),
                    js(end.y)
                ));
            }
            d
        }
    }
}

fn layout_json(l: &VennLayout, c: &VennConfig) -> Value {
    let px = |v: f64| format!("{}px", js(v));
    let areas: Vec<Value> = l.areas.iter().map(|a| json!({
        "sets": a.sets.join("_"),
        "kind": if a.circle { "circle" } else { "intersection" },
        "d": path(&a.outline),
        "label": {
            "x": num(a.label_x), "y": num(a.label_y),
            "lines": [{"text": naiad_core::v12::display_entities(&a.label), "x": num(a.label_x), "y": num(a.label_y), "dy": "0.35em"}],
        },
    })).collect();
    let text_areas: Vec<Value> = l.text_areas.iter().map(|t| {
        let mut items = Vec::new();
        if l.debug {
            let d = &t.debug_circle;
            items.push(json!({"kind": "circle", "cx": num(d.x), "cy": num(d.y), "r": num(d.radius)}));
        }
        for i in &t.items {
            if l.debug {
                let [x, y, w, h] = i.cell;
                items.push(json!({"kind": "cell", "x": num(x), "y": num(y), "width": num(w), "height": num(h)}));
            }
            items.push(json!({
                "kind": "text", "x": num(i.x), "y": num(i.y), "width": num(i.width),
                "height": num(i.height), "text": naiad_core::v12::display_entities(&i.text),
            }));
        }
        json!({"fontSize": px(t.font_size), "items": items})
    }).collect();
    json!({
        "viewBox": format!("0 0 {} {}", js(l.width), js(l.height)),
        "maxWidth": if c.use_max_width { json!(js(l.width)) } else { Value::Null },
        "width": if c.use_max_width { "100%".to_owned() } else { js(l.width) },
        "height": if c.use_max_width { Value::Null } else { json!(js(l.height)) },
        "title": l.title.as_ref().map(|t| json!({
            "text": naiad_core::v12::display_entities(t),
            "size": px(32.0 * l.scale),
            "y": 32.0 * l.scale,
        })),
        "offset": format!("translate(0, {})", js(l.title_height)),
        "areas": areas,
        "textAreas": text_areas,
    })
}

/// The case's render config (its `.json`) with the source's front matter and directives
/// merged over it, as the facade merges them: the `venn` section, and the theme.
fn config(path: &Path, src: &str) -> (VennConfig, ThemeConfig) {
    let mut merged = std::fs::read_to_string(path.with_extension("json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let pre = preprocess(src);
    let text = resolve_text(&text_config(&pre, Some("venn")), &mut Vec::new());
    merge(&mut merged, &text);
    let config: VennConfig = merged
        .get("venn")
        .map(|g| serde_json::from_value(g.clone()).expect("venn config"))
        .unwrap_or_default();
    let theme = ThemeConfig {
        theme: merged
            .get("theme")
            .and_then(Value::as_str)
            .map(str::to_owned),
        variables: merged
            .get("themeVariables")
            .and_then(Value::as_object)
            .cloned(),
        ..ThemeConfig::default()
    };
    (config, theme)
}

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/venn");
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
        let want: Value = serde_json::from_str(
            &std::fs::read_to_string(root().join("v12/venn").join(format!("{name}.json")))
                .expect("fixture"),
        )
        .expect("fixture json");
        let (model, diagnostics) = parse(&src, None);
        if want["parse"].get("error").is_some() {
            if model.is_some() {
                let _ = writeln!(failures, "--- {name}: v12 fails, naiad parses");
            }
            continue;
        }
        let Some(model) = model else {
            let _ = writeln!(failures, "--- {name}: naiad fails: {diagnostics:?}");
            continue;
        };
        let mut out = String::new();
        diff("parse", &want["parse"], &model_json(&model), &mut out);
        let (config, theme) = config(path, &src);
        let rendered = render_preprocessed(
            &src,
            &preprocess(&src),
            &config,
            &theme,
            &TableMeasurer,
            "naiad",
        );
        let v12_fails = want["layout"].get("error").is_some();
        // JSON writes v12's `NaN` numbers as `null`, and its paths keep the text `NaN`.
        let v12_nan = ["areas", "textAreas"]
            .iter()
            .any(|k| has_nan(&want["layout"][k]));
        match (rendered, v12_fails || v12_nan) {
            (Ok(_), true) => {
                let _ = writeln!(out, "v12 fails (or draws NaN), naiad renders");
            }
            (Err(_), true) => {}
            (Err(e), false) => {
                let _ = writeln!(out, "render failed: {e:?}");
            }
            (Ok(_), false) => {
                let laid = layout_venn(&model, &config, &mut venn::Random::new(naiad_venn::SEED))
                    .expect("laid out");
                diff(
                    "layout",
                    &want["layout"],
                    &layout_json(&laid, &config),
                    &mut out,
                );
            }
        }
        if !out.is_empty() {
            let _ = writeln!(failures, "--- {name}\n{out}");
        }
    }
    assert!(failures.is_empty(), "{failures}");
}

/// Whether a v12 geometry value holds a `NaN` (a `null` number or `NaN` in a string).
fn has_nan(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.contains("NaN"),
        Value::Array(a) => a.iter().any(has_nan),
        Value::Object(o) => o.values().any(has_nan),
        _ => false,
    }
}
