// Draws what mermaid 12.3.0's `src/diagrams/ishikawa/ishikawaRenderer.ts` draws (its classic
// look), with the presentation of `src/diagrams/ishikawa/ishikawaStyles.ts`, in Mermaid 13's
// SVG style (`@mermaid-js/core` 13.0.0-alpha.1 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for an ishikawa diagram. Mermaid 13 has no ishikawa diagram
//! yet, so this output is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's.

use naiad_core::svg::{Root, SvgWriter, Value, open_root};
use naiad_core::theme::Theme;
use naiad_core::v12::display_entities;

use crate::config::IshikawaConfig;
use crate::layout::{Baseline, IshikawaLayout, Item, LineDraw, TextDraw};

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// The theme's paints, as v12's styles use them.
struct Paint {
    line: String,
    fill: String,
    text: String,
}

fn line(w: &mut SvgWriter, l: &LineDraw, p: &Paint, marker: Option<&str>) {
    w.leaf(
        "line",
        &[
            ("class", s(l.class)),
            ("x1", n(l.x1)),
            ("y1", n(l.y1)),
            ("x2", n(l.x2)),
            ("y2", n(l.y2)),
            (
                "marker-start",
                marker.map(|m| Value::Str(format!("url(#{m})"))),
            ),
            ("fill", s("none")),
            ("stroke", s(&p.line)),
            (
                "stroke-width",
                n(if l.class == "ishikawa-sub-branch" {
                    1.0
                } else {
                    2.0
                }),
            ),
        ],
    );
}

fn text(w: &mut SvgWriter, t: &TextDraw, p: &Paint) {
    w.open(
        "text",
        &[
            ("class", s(t.class)),
            ("text-anchor", s(t.anchor)),
            (
                "dominant-baseline",
                match t.baseline {
                    Baseline::Middle => s("middle"),
                    Baseline::Hanging => s("hanging"),
                    Baseline::Alphabetic => None,
                },
            ),
            ("x", n(t.x)),
            ("y", n(t.y)),
            (
                "transform",
                t.translate.map(|(x, y)| {
                    Value::Str(format!(
                        "translate({},{})",
                        naiad_core::jsnum::to_string(x),
                        naiad_core::jsnum::to_string(y)
                    ))
                }),
            ),
            ("font-size", n(t.size)),
            (
                "font-weight",
                (t.weight != 400).then(|| Value::Num(f64::from(t.weight))),
            ),
            ("fill", s(&p.text)),
        ],
    );
    for (i, l) in t.lines.iter().enumerate() {
        w.open(
            "tspan",
            &[
                ("x", n(t.x)),
                ("dy", n(if i == 0 { 0.0 } else { t.line_height })),
            ],
        );
        w.text(&display_entities(l));
        w.close();
    }
    w.close();
}

/// Writes the ishikawa diagram as an SVG document.
pub fn render_ishikawa(
    layout: &IshikawaLayout,
    config: &IshikawaConfig,
    theme: &Theme,
    id: &str,
) -> String {
    // Every theme variable is referenced before the root writes their declarations.
    let p = Paint {
        line: theme.color("lineColor"),
        fill: theme.color("mainBkg"),
        text: theme.color("textColor"),
    };
    let font = theme.font();
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-ishikawa",
            roledescription: "ishikawa",
            view_box: layout.view_box.unwrap_or([0.0; 4]),
            use_max_width: config.use_max_width,
            id,
            title: "",
            desc: "",
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    let (Some(spine), Some(head)) = (&layout.spine, &layout.head) else {
        // Nothing to draw, as in v12: an empty group keeps the root an open and closed tag.
        w.open("g", &[("class", s("ishikawa"))]);
        w.close();
        w.close();
        return w.finish();
    };
    let marker = format!("ishikawa-arrow-{id}");
    w.open("g", &[("class", s("ishikawa"))]);
    w.open("defs", &[]);
    w.open(
        "marker",
        &[
            ("id", s(&marker)),
            ("viewBox", s("0 0 10 10")),
            ("refX", n(0.0)),
            ("refY", n(5.0)),
            ("markerWidth", n(6.0)),
            ("markerHeight", n(6.0)),
            ("orient", s("auto")),
        ],
    );
    w.leaf(
        "path",
        &[
            ("d", s("M 10 0 L 0 5 L 10 10 Z")),
            ("class", s("ishikawa-arrow")),
            ("fill", s(&p.line)),
        ],
    );
    w.close();
    w.close();
    line(&mut w, spine, &p, None);
    w.open(
        "g",
        &[
            ("class", s("ishikawa-head-group")),
            (
                "transform",
                s(format!(
                    "translate(0,{})",
                    naiad_core::jsnum::to_string(head.y)
                )),
            ),
        ],
    );
    w.leaf(
        "path",
        &[
            ("class", s("ishikawa-head")),
            ("d", s(&head.d)),
            ("fill", s(&p.fill)),
            ("stroke", s(&p.line)),
            ("stroke-width", n(2.0)),
        ],
    );
    text(&mut w, &head.label, &p);
    w.close();
    for pair in &layout.pairs {
        w.open("g", &[("class", s("ishikawa-pair"))]);
        for item in pair {
            match item {
                Item::Branch(l) => line(&mut w, l, &p, Some(&marker)),
                Item::Cause { rect, text: t } => {
                    w.open("g", &[("class", s("ishikawa-label-group"))]);
                    w.leaf(
                        "rect",
                        &[
                            ("class", s("ishikawa-label-box")),
                            ("x", n(rect[0])),
                            ("y", n(rect[1])),
                            ("width", n(rect[2])),
                            ("height", n(rect[3])),
                            ("fill", s(&p.fill)),
                            ("stroke", s(&p.line)),
                            ("stroke-width", n(2.0)),
                        ],
                    );
                    text(&mut w, t, &p);
                    w.close();
                }
                Item::Sub { line: l, text: t } => {
                    w.open("g", &[("class", s("ishikawa-sub-group"))]);
                    line(&mut w, l, &p, Some(&marker));
                    text(&mut w, t, &p);
                    w.close();
                }
            }
        }
        w.close();
    }
    w.close();
    w.close();
    w.finish()
}
