// Draws what mermaid 12.3.0's `src/diagrams/c4/c4Renderer.ts` and `svgDraw.ts` draw, with the
// look of `src/diagrams/c4/styles.js` and the shapes of
// `src/rendering-util/rendering-elements/shapes/`, in Mermaid 13's SVG style
// (`@mermaid-js/core` 13.0.0-alpha.1 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out C4 diagram. Mermaid 13 has no C4 diagram yet,
//! so this output is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's.
//! Elements keep the C4 colours of the config (`<type>_bg_color`, …) as Mermaid 12 does;
//! lines, markers and their texts, grey in Mermaid 12, take the theme's `lineColor` and
//! `textColor` unless the diagram sets their colours.

use naiad_core::svg::{Root, SvgWriter, Value, check_color, num, open_root, style_scope};
use naiad_core::theme::Theme;
use naiad_core::v12::display_entities;

use crate::config::C4Config;
use crate::layout::{BoundaryDraw, C4Layout, Item, Outline, RADIUS, RelDraw, ShapeDraw, TextLine};
use crate::model::C4Model;

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn translate(x: f64, y: f64) -> Option<Value> {
    s(format!("translate({},{})", num(x), num(y)))
}

fn color(value: &str, fallback: &str) -> String {
    check_color(value).unwrap_or_else(|| fallback.to_owned())
}

/// v12's grey for lines and their texts, which naiad draws in the theme's colour instead.
const V12_GREY: &str = "#444444";

/// A line or text colour: the theme's `fallback` for v12's grey or an invalid colour.
fn neutral(value: &str, fallback: &str) -> String {
    if value.eq_ignore_ascii_case(V12_GREY) {
        fallback.to_owned()
    } else {
        color(value, fallback)
    }
}

struct Paint {
    font: String,
    fill: String,
    stroke: String,
    title: String,
    line: String,
    text: String,
    scope: String,
}

/// Writes the C4 diagram as an SVG document.
pub fn render_c4(
    model: &C4Model,
    layout: &C4Layout,
    config: &C4Config,
    theme: &Theme,
    id: &str,
) -> String {
    let p = Paint {
        font: theme.font(),
        fill: theme.color("mainBkg"),
        stroke: theme.color("nodeBorder"),
        title: theme.color("titleColor"),
        line: theme.color("lineColor"),
        text: theme.color("textColor"),
        scope: style_scope(id),
    };
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-c4",
            roledescription: "c4",
            view_box: layout.view_box,
            use_max_width: config.use_max_width,
            id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
            theme,
            font_family: &p.font,
            font_size: None,
        },
    );
    markers(&mut w, &p);
    for item in &layout.items {
        match item {
            Item::Shape(d) => shape(&mut w, d, &p, id),
            Item::Boundary(b) => boundary(&mut w, b, &p),
        }
    }
    rels(&mut w, &layout.rels, &p);
    if let Some((x, y, text)) = &layout.title {
        w.open(
            "text",
            &[
                ("class", s("c4-title")),
                ("x", n(*x)),
                ("y", n(*y)),
                ("fill", s(&p.title)),
            ],
        );
        w.text(&display_entities(text));
        w.close();
    }
    w.close();
    w.finish()
}

fn markers(w: &mut SvgWriter, p: &Paint) {
    let scope = &p.scope;
    w.open("defs", &[]);
    for (name, ref_x, d) in [
        ("arrowhead", 9.0, "M 0 0 L 10 5 L 0 10 z"),
        ("arrowend", 1.0, "M 10 0 L 0 5 L 10 10 z"),
    ] {
        w.open(
            "marker",
            &[
                ("id", s(format!("{scope}-{name}"))),
                ("refX", n(ref_x)),
                ("refY", n(5.0)),
                ("markerUnits", s("userSpaceOnUse")),
                ("markerWidth", n(12.0)),
                ("markerHeight", n(12.0)),
                ("orient", s("auto")),
            ],
        );
        w.leaf("path", &[("d", s(d)), ("fill", s(&p.line))]);
        w.close();
    }
    w.close();
}

fn shape(w: &mut SvgWriter, d: &ShapeDraw, p: &Paint, id: &str) {
    let fill = d
        .fill
        .as_deref()
        .and_then(check_color)
        .unwrap_or_else(|| p.fill.clone());
    let stroke = d
        .stroke
        .as_deref()
        .and_then(check_color)
        .unwrap_or_else(|| p.stroke.clone());
    let ink = color(&d.font_color, "#FFFFFF");
    let mut class = format!("node c4-shape c4-{}", d.ty);
    if d.ty.starts_with("external_") {
        class.push_str(" c4-external");
    }
    w.open("g", &[("transform", translate(d.center.0, d.center.1))]);
    w.open(
        "g",
        &[("class", s(class)), ("id", s(format!("{id}-{}", d.alias)))],
    );
    let paint = [
        ("fill", s(&fill)),
        ("stroke", s(&stroke)),
        ("stroke-width", n(2.0)),
    ];
    match &d.outline {
        Outline::Person {
            x,
            y,
            width,
            height,
            r,
            cy,
            head,
        } => {
            w.open("g", &[("class", s("basic label-container"))]);
            let mut a = vec![
                ("x", n(*x)),
                ("y", n(*y)),
                ("width", n(*width)),
                ("height", n(*height)),
                ("rx", n(*r)),
                ("ry", n(*r)),
            ];
            a.extend(paint.clone());
            w.leaf("rect", &a);
            let mut a = vec![("cx", n(0.0)), ("cy", n(*cy)), ("r", n(*head))];
            a.extend(paint.clone());
            w.leaf("circle", &a);
            w.close();
        }
        Outline::Rect {
            x,
            y,
            width,
            height,
        } => {
            let mut a = vec![
                ("class", s("basic label-container")),
                ("rx", n(RADIUS)),
                ("ry", n(RADIUS)),
                ("x", n(*x)),
                ("y", n(*y)),
                ("width", n(*width)),
                ("height", n(*height)),
            ];
            a.extend(paint.clone());
            w.leaf("rect", &a);
        }
        o @ (Outline::Cylinder { .. } | Outline::HCyl { .. }) => {
            let (tx, ty) = o.at();
            let mut a = vec![
                ("class", s("basic label-container outer-path")),
                ("d", s(o.path(&num).unwrap_or_default())),
                ("transform", translate(tx, ty)),
            ];
            a.extend(paint.clone());
            w.leaf("path", &a);
        }
        o @ Outline::Frame { .. } => {
            let (tx, ty) = o.at();
            let points: Vec<f64> = o
                .points()
                .unwrap_or_default()
                .into_iter()
                .flat_map(|(x, y)| [x, y])
                .collect();
            let mut a = vec![
                ("class", s("label-container")),
                ("points", Some(Value::Points(points))),
                ("transform", translate(tx, ty)),
            ];
            a.extend(paint.clone());
            w.leaf("polygon", &a);
        }
    }
    w.open(
        "g",
        &[
            ("class", s("label")),
            ("transform", translate(d.label_at.0, d.label_at.1)),
            ("fill", s(&ink)),
            ("font-size", n(d.font_size)),
        ],
    );
    for section in &d.sections {
        w.open(
            "g",
            &[
                ("class", s(section.class)),
                ("transform", translate(section.at.0, section.at.1)),
            ],
        );
        w.open(
            "text",
            &[
                ("font-size", n(section.size)),
                (
                    "font-weight",
                    section.bold.then(|| Value::Str("bold".into())),
                ),
                ("text-anchor", s("middle")),
            ],
        );
        for (i, line) in section.lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            w.open(
                "tspan",
                &[
                    ("x", n(0.0)),
                    ("y", n((i as f64 * 1.1 - 0.1 + 1.1) * section.size)),
                ],
            );
            w.text(&line.join(" "));
            w.close();
        }
        w.close();
        w.close();
    }
    w.close();
    w.close();
    w.close();
}

fn text_line(w: &mut SvgWriter, t: &TextLine, p: &Paint) {
    w.open(
        "text",
        &[
            ("x", n(t.x)),
            ("y", n(t.y + t.dy)),
            ("text-anchor", s("middle")),
            ("dominant-baseline", s("middle")),
            ("font-size", n(t.size)),
            ("font-weight", t.bold.then(|| Value::Str("bold".into()))),
            ("font-style", t.italic.then(|| Value::Str("italic".into()))),
            ("fill", s(neutral(&t.fill, &p.text))),
        ],
    );
    w.text(&display_entities(&t.text));
    w.close();
}

fn boundary(w: &mut SvgWriter, b: &BoundaryDraw, p: &Paint) {
    w.open("g", &[("class", s("c4-boundary"))]);
    w.leaf(
        "rect",
        &[
            ("x", n(b.x)),
            ("y", n(b.y)),
            ("width", n(b.width)),
            ("height", n(b.height)),
            ("rx", n(2.5)),
            ("ry", n(2.5)),
            ("fill", s(color(&b.fill, "none"))),
            ("stroke", s(neutral(&b.stroke, &p.line))),
            ("stroke-width", n(1.0)),
            (
                "stroke-dasharray",
                b.dashed.then(|| Value::Str("7.0,7.0".into())),
            ),
        ],
    );
    for t in &b.texts {
        text_line(w, t, p);
    }
    w.close();
}

fn rels(w: &mut SvgWriter, rels: &[RelDraw], p: &Paint) {
    let scope = &p.scope;
    if rels.is_empty() {
        return;
    }
    w.open("g", &[("class", s("c4-rels"))]);
    for r in rels {
        let stroke = neutral(&r.stroke, &p.line);
        let start = r
            .arrow_start
            .then(|| Value::Str(format!("url(#{scope}-arrowend)")));
        let end = r
            .arrow_end
            .then(|| Value::Str(format!("url(#{scope}-arrowhead)")));
        if r.straight {
            w.leaf(
                "line",
                &[
                    ("x1", n(r.start.0)),
                    ("y1", n(r.start.1)),
                    ("x2", n(r.end.0)),
                    ("y2", n(r.end.1)),
                    ("stroke-width", n(1.0)),
                    ("stroke", s(&stroke)),
                    ("fill", s("none")),
                    ("marker-end", end),
                    ("marker-start", start),
                ],
            );
        } else {
            let c = r.control();
            w.leaf(
                "path",
                &[
                    ("fill", s("none")),
                    ("stroke-width", n(1.0)),
                    ("stroke", s(&stroke)),
                    (
                        "d",
                        s(format!(
                            "M{},{} Q{},{} {},{}",
                            num(r.start.0),
                            num(r.start.1),
                            num(c.0),
                            num(c.1),
                            num(r.end.0),
                            num(r.end.1)
                        )),
                    ),
                    ("marker-end", end),
                    ("marker-start", start),
                ],
            );
        }
        for t in &r.texts {
            text_line(w, t, p);
        }
    }
    w.close();
}
