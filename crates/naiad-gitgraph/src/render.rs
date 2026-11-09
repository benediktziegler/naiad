// Draws what mermaid 12.3.0's `src/diagrams/git/gitGraphRenderer.ts` draws, with the colours
// of `src/diagrams/git/styles.js` under the `redux-color` theme, in Mermaid 13's SVG style
// (`@mermaid-js/core` 13.0.0-alpha.1 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out git graph. Mermaid 13 has no git graph yet, so
//! this output is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's.

use naiad_core::svg::{Attr, Root, SvgWriter, Value, open_root};
use naiad_core::theme::Theme;

use crate::config::GitGraphConfig;
use crate::layout::{
    BRANCH_COLORS, Bullet, GitGraphLayout, LABEL_SIZE, Part, Shape, TITLE_SIZE, Transform,
};
use crate::model::GitGraphModel;

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn t(v: Option<&Transform>) -> Option<Value> {
    v.map(|t| Value::Str(t.attr()))
}

/// Every colour the drawing uses, read before the root is written so that it declares the
/// theme aliases they refer to. Each is `var(--mermaid-<name>,<fallback>)`, so a page can
/// restyle the graph.
struct Paint {
    /// `git0`…`git11`: a branch's colour (its line's dots, arrows and label background).
    git: Vec<String>,
    branch_label: String,
    commit_label: String,
    tag_label: String,
    tag_bkg: String,
    tag_border: String,
    line: String,
    /// The inside of merge, reverse and highlight marks, and the cherries.
    inner: String,
    hole: String,
    title: String,
    stroke_width: String,
    font: String,
    font_size: String,
}

impl Paint {
    fn new(theme: &Theme) -> Self {
        let border = theme.color("nodeBorder");
        let palette = theme.palette("borderColorArray");
        let var = |name: &str, fallback: &str| format!("var(--mermaid-{name},{fallback})");
        let git = (0..BRANCH_COLORS)
            .map(|i| {
                let fallback = if i == 0 || palette.is_empty() {
                    border.clone()
                } else {
                    palette[i % palette.len()].clone()
                };
                var(&format!("git{i}"), &fallback)
            })
            .collect();
        let main = theme.color("mainBkg");
        let text = theme.color("textColor");
        Self {
            git,
            branch_label: var("gitBranchLabel", &border),
            commit_label: var("commitLabelColor", &border),
            tag_label: var("tagLabelColor", &text),
            tag_bkg: var("tagLabelBackground", &main),
            tag_border: var("tagLabelBorder", &border),
            line: var("commitLineColor", &theme.color("lineColor")),
            inner: main,
            hole: text,
            title: theme.color("titleColor"),
            stroke_width: theme.length("strokeWidth"),
            font: theme.font(),
            font_size: theme.length("fontSize"),
        }
    }
}

/// Writes the graph as an SVG document.
pub fn render_gitgraph(
    model: &GitGraphModel,
    layout: &GitGraphLayout,
    config: &GitGraphConfig,
    theme: &Theme,
    id: &str,
) -> String {
    let p = Paint::new(theme);
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-gitGraph",
            roledescription: "gitGraph",
            view_box: layout.view_box,
            use_max_width: config.use_max_width,
            id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
            theme,
            font_family: &p.font,
            font_size: Some(&p.font_size),
        },
    );
    draw_branches(layout, &p, &mut w);
    draw_arrows(layout, &p, &mut w);
    draw_bullets(layout, &p, &mut w);
    draw_labels(layout, &p, &mut w);
    if let Some((x, y)) = layout.title {
        w.open(
            "text",
            &[
                ("class", s("gitTitleText")),
                ("x", n(x)),
                ("y", n(y)),
                ("text-anchor", s("middle")),
                ("fill", s(&p.title)),
                ("font-size", n(TITLE_SIZE)),
            ],
        );
        w.text(&model.title);
        w.close();
    }
    w.close();
    w.finish()
}

fn draw_branches(layout: &GitGraphLayout, p: &Paint, w: &mut SvgWriter) {
    if layout.branches.is_empty() {
        return;
    }
    w.open("g", &[("class", s("branches"))]);
    for b in &layout.branches {
        let c = &p.git[b.color];
        w.leaf(
            "line",
            &[
                ("class", s(format!("branch branch{}", b.color))),
                ("x1", n(b.line[0])),
                ("y1", n(b.line[1])),
                ("x2", n(b.line[2])),
                ("y2", n(b.line[3])),
                ("stroke", s(&p.line)),
                ("stroke-width", s(&p.stroke_width)),
                ("stroke-dasharray", s("4 2")),
            ],
        );
        // v12 fills the first branch's label with the background, the others with their colour.
        let fill = if b.color == 0 { &p.inner } else { c };
        w.leaf(
            "rect",
            &[
                ("class", s(format!("branchLabelBkg label{}", b.color))),
                ("x", n(b.bkg.x)),
                ("y", n(b.bkg.y)),
                ("width", n(b.bkg.width)),
                ("height", n(b.bkg.height)),
                ("transform", t(Some(&b.bkg_transform))),
                ("fill", s(fill)),
                ("stroke", s(c)),
                ("stroke-width", s(&p.stroke_width)),
            ],
        );
        w.open(
            "g",
            &[
                ("class", s(format!("branchLabel branch-label{}", b.color))),
                (
                    "transform",
                    s(Transform {
                        translate: Some(b.label_at),
                        rotate: None,
                    }
                    .attr()),
                ),
            ],
        );
        w.open("text", &[("fill", s(&p.branch_label))]);
        for row in &b.rows {
            w.open("tspan", &[("x", n(0.0)), ("dy", s("1em"))]);
            w.text(row);
            w.close();
        }
        w.close();
        w.close();
    }
    w.close();
}

fn draw_arrows(layout: &GitGraphLayout, p: &Paint, w: &mut SvgWriter) {
    if layout.arrows.is_empty() {
        return;
    }
    w.open("g", &[("class", s("commit-arrows"))]);
    for a in &layout.arrows {
        w.leaf(
            "path",
            &[
                ("class", s(format!("arrow arrow{}", a.color))),
                ("d", s(&a.d)),
                ("stroke", s(&p.git[a.color])),
                ("stroke-width", s(&p.stroke_width)),
                ("stroke-linecap", s("round")),
                ("fill", s("none")),
            ],
        );
    }
    w.close();
}

fn shape(w: &mut SvgWriter, b: &Bullet, class: String, paint: Vec<Attr>) {
    let mut attrs: Vec<Attr> = vec![("class", s(class))];
    let tag = match &b.shape {
        Shape::Rect(r) => {
            attrs.extend([
                ("x", n(r.x)),
                ("y", n(r.y)),
                ("width", n(r.width)),
                ("height", n(r.height)),
            ]);
            "rect"
        }
        Shape::Circle(cx, cy, r) => {
            attrs.extend([("cx", n(*cx)), ("cy", n(*cy)), ("r", n(*r))]);
            "circle"
        }
        Shape::Line(l) => {
            attrs.extend([
                ("x1", n(l[0])),
                ("y1", n(l[1])),
                ("x2", n(l[2])),
                ("y2", n(l[3])),
            ]);
            "line"
        }
        Shape::Path(d) => {
            attrs.push(("d", s(d)));
            "path"
        }
    };
    attrs.extend(paint);
    w.leaf(tag, &attrs);
}

fn draw_bullets(layout: &GitGraphLayout, p: &Paint, w: &mut SvgWriter) {
    if layout.commits.is_empty() {
        return;
    }
    w.open("g", &[("class", s("commit-bullets"))]);
    for c in &layout.commits {
        let color = &p.git[c.color];
        let tc = c.symbol.class();
        w.open(
            "g",
            &[("class", s(format!("commit {tc}"))), ("data-id", s(&c.id))],
        );
        for b in &c.bullets {
            let (class, paint): (String, Vec<Attr>) = match b.part {
                Part::Dot => (
                    format!("commit-dot commit{}", c.color),
                    vec![("fill", s(color)), ("stroke", s(color))],
                ),
                Part::MergeDot => (
                    "commit-merge-dot".into(),
                    vec![("fill", s(&p.inner)), ("stroke", s(&p.inner))],
                ),
                Part::Cross => (
                    "commit-cross".into(),
                    vec![
                        ("fill", s(&p.inner)),
                        ("stroke", s(&p.inner)),
                        ("stroke-width", s(&p.stroke_width)),
                    ],
                ),
                Part::HighlightOuter => (
                    format!("commit-highlight{} {tc}-outer", c.color),
                    vec![
                        ("fill", s(if c.color == 0 { &p.inner } else { color })),
                        ("stroke", s(color)),
                    ],
                ),
                Part::HighlightInner => (
                    format!("{tc}-inner"),
                    vec![("fill", s(&p.inner)), ("stroke", s(&p.inner))],
                ),
                Part::CherryBody => ("commit-body".into(), vec![("fill", s(&p.git[0]))]),
                Part::CherryMark => (
                    "commit-cherry".into(),
                    vec![("fill", s(&p.inner)), ("stroke", s(&p.inner))],
                ),
            };
            shape(w, b, class, paint);
        }
        w.close();
    }
    w.close();
}

fn draw_labels(layout: &GitGraphLayout, p: &Paint, w: &mut SvgWriter) {
    if layout
        .commits
        .iter()
        .all(|c| c.label.is_none() && c.tags.is_empty())
    {
        return;
    }
    w.open("g", &[("class", s("commit-labels"))]);
    for c in &layout.commits {
        if let Some(l) = &c.label {
            w.open(
                "g",
                &[
                    ("class", s("commit-label")),
                    ("data-id", s(&c.id)),
                    ("transform", t(l.transform.as_ref())),
                ],
            );
            w.leaf(
                "rect",
                &[
                    ("class", s("commit-label-bkg")),
                    ("x", n(l.bkg.x)),
                    ("y", n(l.bkg.y)),
                    ("width", n(l.bkg.width)),
                    ("height", n(l.bkg.height)),
                    ("transform", t(l.bkg_transform.as_ref())),
                    ("fill", s("transparent")),
                ],
            );
            w.open(
                "text",
                &[
                    ("x", n(l.at.0)),
                    ("y", n(l.at.1)),
                    ("transform", t(l.text_transform.as_ref())),
                    ("fill", s(&p.commit_label)),
                    ("font-size", n(LABEL_SIZE)),
                ],
            );
            w.text(&c.id);
            w.close();
            w.close();
        }
        for tag in &c.tags {
            w.open("g", &[("class", s("tag")), ("data-id", s(&c.id))]);
            let mut points = Vec::with_capacity(12);
            for (x, y) in tag.points {
                points.extend([x, y]);
            }
            w.leaf(
                "polygon",
                &[
                    ("class", s("tag-label-bkg")),
                    ("points", Some(Value::Points(points))),
                    ("transform", t(tag.transform.as_ref())),
                    ("fill", s(&p.tag_bkg)),
                    ("stroke", s(&p.tag_border)),
                ],
            );
            w.leaf(
                "circle",
                &[
                    ("class", s("tag-hole")),
                    ("cx", n(tag.hole.0)),
                    ("cy", n(tag.hole.1)),
                    ("r", n(1.5)),
                    ("transform", t(tag.transform.as_ref())),
                    ("fill", s(&p.hole)),
                ],
            );
            w.open(
                "text",
                &[
                    ("class", s("tag-label")),
                    ("x", n(tag.at.0)),
                    ("y", n(tag.at.1)),
                    ("transform", t(tag.text_transform.as_ref())),
                    ("fill", s(&p.tag_label)),
                    ("font-size", n(LABEL_SIZE)),
                ],
            );
            w.text(&tag.text);
            w.close();
            w.close();
        }
    }
    w.close();
}
