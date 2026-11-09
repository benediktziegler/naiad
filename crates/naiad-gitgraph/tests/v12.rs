//! Parity with Mermaid 12.3.0: every case in `conformance/experimental/cases/gitGraph/` is
//! parsed and laid out, and compared with what v12 produced for it
//! (`conformance/experimental/v12/gitGraph/<case>.json`, written by
//! `conformance/experimental/tools/generate.mjs`).
//!
//! The layout is compared as v12's SVG elements: the test writes naiad's layout in the shape
//! of v12's document (`tools/geometry/gitGraph.mjs`), with v12's classes, and compares the
//! attributes; numbers in them with a tolerance.
//!
//! v12 reports errors by throwing, with messages naiad does not copy, so an error matches an
//! error.
//!
//! `NAIAD_EXPERIMENTAL_ROOT=<dir>` reads `<dir>/cases` and `<dir>/v12` instead (for fuzzing).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use naiad_core::jsnum::to_string as js;
use naiad_core::text::TableMeasurer;
use naiad_gitgraph::{
    BRANCH_COLORS, COMMIT_COLORS, CommitDraw, Fonts, GitGraphConfig, GitGraphLayout, GitGraphModel,
    Part, Shape, Transform, layout_gitgraph, parse,
};
use serde_json::{Map, Value, json};

const TOLERANCE: f64 = 1e-6;
const FONT: &str = "\"Recursive Variable\", arial, sans-serif";
/// redux-color's `fontSize`.
const FONT_SIZE: f64 = 14.0;

fn root() -> PathBuf {
    std::env::var_os("NAIAD_EXPERIMENTAL_ROOT").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/experimental"),
        PathBuf::from,
    )
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOLERANCE * a.abs().max(b.abs()).max(1.0)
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

/// The parse model in the shape of `tools/models/gitGraph.mjs`.
fn model_json(m: &GitGraphModel) -> Value {
    json!({
        "title": m.title,
        "accTitle": m.acc_title,
        "accDescr": m.acc_descr,
        "direction": m.direction.name(),
        "currentBranch": m.current_branch,
        "branches": m.ordered_branches().iter().map(|b| b.name.clone()).collect::<Vec<_>>(),
        "heads": m.heads.iter().map(|(n, id)| json!([n, id])).collect::<Vec<_>>(),
        "commits": m.commits_by_seq().iter().map(|c| json!({
            "id": c.id,
            "message": c.message,
            "seq": c.seq,
            "type": c.kind.number(),
            "customType": c.custom_type.map(|t| t.number()),
            "customId": c.custom_id,
            "tags": c.tags,
            "parents": c.parents,
            "branch": c.branch,
        })).collect::<Vec<_>>(),
    })
}

/// An element: tag, attributes, then children or text.
fn el(tag: &str, attrs: &[(&str, String)], children: Vec<Value>, text: Option<&str>) -> Value {
    let mut o = Map::new();
    o.insert("tag".into(), json!(tag));
    for (k, v) in attrs {
        o.insert((*k).into(), json!(v));
    }
    if !children.is_empty() {
        o.insert("children".into(), Value::Array(children));
    } else if let Some(t) = text {
        o.insert("text".into(), json!(t));
    }
    Value::Object(o)
}

fn with_transform(
    mut attrs: Vec<(&'static str, String)>,
    t: Option<&Transform>,
) -> Vec<(&'static str, String)> {
    if let Some(t) = t {
        attrs.push(("transform", t.attr()));
    }
    attrs
}

fn bullets(c: &CommitDraw) -> Vec<Value> {
    let id = &c.id;
    let tc = c.symbol.class();
    let ci = c.color;
    c.bullets
        .iter()
        .map(|b| {
            let class = match b.part {
                Part::HighlightOuter => format!("commit {id} commit-highlight{ci} {tc}-outer"),
                Part::HighlightInner => format!("commit {id} commit{ci} {tc}-inner"),
                Part::CherryBody | Part::CherryMark => format!("commit {id} {tc}"),
                Part::Dot => format!("commit {id} commit{ci}"),
                Part::MergeDot | Part::Cross => format!("commit {tc} {id} commit{ci}"),
            };
            match &b.shape {
                Shape::Rect(r) => el(
                    "rect",
                    &[
                        ("x", js(r.x)),
                        ("y", js(r.y)),
                        ("width", js(r.width)),
                        ("height", js(r.height)),
                        ("class", class),
                    ],
                    vec![],
                    None,
                ),
                Shape::Circle(cx, cy, r) => el(
                    "circle",
                    &[
                        ("cx", js(*cx)),
                        ("cy", js(*cy)),
                        ("r", js(*r)),
                        ("class", class),
                    ],
                    vec![],
                    None,
                ),
                Shape::Line(l) => el(
                    "line",
                    &[
                        ("x1", js(l[0])),
                        ("y1", js(l[1])),
                        ("x2", js(l[2])),
                        ("y2", js(l[3])),
                        ("class", class),
                    ],
                    vec![],
                    None,
                ),
                Shape::Path(d) => el("path", &[("d", d.clone()), ("class", class)], vec![], None),
            }
        })
        .collect()
}

/// The layout in the shape of `tools/geometry/gitGraph.mjs`.
fn layout_json(l: &GitGraphLayout, title: &str, config: &GitGraphConfig) -> Value {
    let mut elements = Vec::new();
    if !l.branches.is_empty() {
        let mut kids = Vec::new();
        for b in &l.branches {
            assert!(b.color < BRANCH_COLORS);
            kids.push(el(
                "line",
                &[
                    ("class", format!("branch branch{}", b.color)),
                    ("x1", js(b.line[0])),
                    ("y1", js(b.line[1])),
                    ("x2", js(b.line[2])),
                    ("y2", js(b.line[3])),
                ],
                vec![],
                None,
            ));
            kids.push(el(
                "rect",
                &[
                    ("class", format!("branchLabelBkg label{}", b.color)),
                    ("rx", "0".into()),
                    ("ry", "0".into()),
                    ("x", js(b.bkg.x)),
                    ("y", js(b.bkg.y)),
                    ("width", js(b.bkg.width)),
                    ("height", js(b.bkg.height)),
                    ("transform", b.bkg_transform.attr()),
                ],
                vec![],
                None,
            ));
            let rows = b
                .rows
                .iter()
                .map(|r| {
                    el(
                        "tspan",
                        &[
                            ("dy", "1em".into()),
                            ("x", "0".into()),
                            ("class", "row".into()),
                        ],
                        vec![],
                        Some(r),
                    )
                })
                .collect();
            let label = el(
                "g",
                &[
                    ("class", format!("label branch-label{}", b.color)),
                    (
                        "transform",
                        format!("translate({}, {})", js(b.label_at.0), js(b.label_at.1)),
                    ),
                ],
                vec![el("text", &[], rows, None)],
                None,
            );
            kids.push(el(
                "g",
                &[("class", "branchLabel".into())],
                vec![label],
                None,
            ));
        }
        elements.push(el("g", &[], kids, None));
    }
    let arrows: Vec<Value> = l
        .arrows
        .iter()
        .map(|a| {
            assert!(a.color < COMMIT_COLORS);
            el(
                "path",
                &[
                    ("d", a.d.clone()),
                    ("class", format!("arrow arrow{}", a.color)),
                ],
                vec![],
                None,
            )
        })
        .collect();
    if !arrows.is_empty() {
        elements.push(el("g", &[("class", "commit-arrows".into())], arrows, None));
    }
    let bullet_els: Vec<Value> = l.commits.iter().flat_map(bullets).collect();
    if !bullet_els.is_empty() {
        elements.push(el(
            "g",
            &[("class", "commit-bullets".into())],
            bullet_els,
            None,
        ));
    }
    let mut labels = Vec::new();
    for c in &l.commits {
        if let Some(lb) = &c.label {
            let rect = el(
                "rect",
                &with_transform(
                    vec![
                        ("class", "commit-label-bkg".into()),
                        ("x", js(lb.bkg.x)),
                        ("y", js(lb.bkg.y)),
                        ("width", js(lb.bkg.width)),
                        ("height", js(lb.bkg.height)),
                    ],
                    lb.bkg_transform.as_ref(),
                ),
                vec![],
                None,
            );
            let text = el(
                "text",
                &with_transform(
                    vec![
                        ("x", js(lb.at.0)),
                        ("y", js(lb.at.1)),
                        ("class", "commit-label".into()),
                    ],
                    lb.text_transform.as_ref(),
                ),
                vec![],
                Some(&c.id),
            );
            labels.push(el(
                "g",
                &with_transform(vec![], lb.transform.as_ref()),
                vec![rect, text],
                None,
            ));
        }
        for t in &c.tags {
            let points = t
                .points
                .iter()
                .map(|(x, y)| format!("{},{}", js(*x), js(*y)))
                .collect::<Vec<_>>()
                .join(" ");
            labels.push(el(
                "polygon",
                &with_transform(
                    vec![("class", "tag-label-bkg".into()), ("points", points)],
                    t.transform.as_ref(),
                ),
                vec![],
                None,
            ));
            labels.push(el(
                "circle",
                &with_transform(
                    vec![
                        ("cy", js(t.hole.1)),
                        ("cx", js(t.hole.0)),
                        ("r", "1.5".into()),
                        ("class", "tag-hole".into()),
                    ],
                    t.transform.as_ref(),
                ),
                vec![],
                None,
            ));
            labels.push(el(
                "text",
                &with_transform(
                    vec![
                        ("y", js(t.at.1)),
                        ("class", "tag-label".into()),
                        ("x", js(t.at.0)),
                    ],
                    t.text_transform.as_ref(),
                ),
                vec![],
                Some(&t.text),
            ));
        }
    }
    if !labels.is_empty() {
        elements.push(el("g", &[("class", "commit-labels".into())], labels, None));
    }
    if let Some((x, y)) = l.title {
        elements.push(el(
            "text",
            &[
                ("x", js(x)),
                ("y", js(y)),
                ("class", "gitTitleText".into()),
                ("text-anchor", "middle".into()),
            ],
            vec![],
            Some(title),
        ));
    }
    let [x, y, w, h] = l.view_box;
    json!({
        "viewBox": format!("{} {} {} {}", js(x), js(y), js(w), js(h)),
        "maxWidth": config.use_max_width.then(|| js(w)),
        "elements": elements,
    })
}

#[test]
fn matches_mermaid_12() {
    let cases = root().join("cases/gitGraph");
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
        let config_json: Value = std::fs::read_to_string(path.with_extension("json"))
            .ok()
            .map(|s| serde_json::from_str(&s).expect("config json"))
            .unwrap_or(json!({}));
        let config: GitGraphConfig = config_json
            .get("gitGraph")
            .map(|g| serde_json::from_value(g.clone()).expect("gitGraph config"))
            .unwrap_or_default();
        let fixture = root().join(format!("v12/gitGraph/{name}.json"));
        let want: Value = serde_json::from_str(
            &std::fs::read_to_string(&fixture)
                .unwrap_or_else(|_| panic!("{} (run the generator)", fixture.display())),
        )
        .expect("fixture json");

        let (model, diagnostics) = parse(&src, None, &config);
        let v13_front_matter = want["parse"]["error"]
            .as_str()
            .is_some_and(|e| e.starts_with("Diagrams beginning with --- are not valid"))
            && src.starts_with("---\n---\n");
        if v13_front_matter {
            continue;
        }
        let mut out = String::new();
        match (&model, want["parse"].get("error")) {
            (None, Some(_)) => continue,
            (Some(_), Some(e)) => {
                let _ = writeln!(out, "v12 fails ({e}), naiad parses");
            }
            (None, None) => {
                let _ = writeln!(out, "naiad fails: {diagnostics:?}");
            }
            (Some(m), None) => {
                diff("parse", &want["parse"], &model_json(m), &mut out);
                if let Some(layout) = want.get("layout") {
                    let fonts = Fonts {
                        measurer: &TableMeasurer,
                        family: FONT,
                        size: FONT_SIZE,
                    };
                    match (layout_gitgraph(m, &config, &fonts), layout.get("error")) {
                        (Err(_), Some(_)) => {}
                        (Err(d), None) => {
                            let _ = writeln!(out, "naiad layout fails: {d:?}");
                        }
                        (Ok(_), Some(e)) => {
                            let _ = writeln!(out, "v12 render fails ({e}), naiad lays out");
                        }
                        (Ok(laid), None) => {
                            diff(
                                "layout",
                                layout,
                                &layout_json(&laid, &m.title, &config),
                                &mut out,
                            );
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
