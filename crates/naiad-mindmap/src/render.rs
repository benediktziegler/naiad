// Draws what mermaid 12.3.0's `src/diagrams/mindmap/mindmapRenderer.ts` draws (the shapes of
// `src/rendering-util/rendering-elements/shapes/`, `createFormattedText` of
// `src/rendering-util/createText.ts` and `insertEdge`), with the colours of
// `src/diagrams/mindmap/styles.ts`, in Mermaid 13's SVG style (`@mermaid-js/core`
// 13.0.0-alpha.2 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid out mindmap. Mermaid 13 has no mindmap yet, so this
//! output is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's. The colours
//! are v12's stylesheet written onto the elements: a section's `cScale` colour fills its nodes
//! and strokes its edges, `cScaleLabel` colours its text, `cScaleInv` the line under plain
//! nodes, and the root takes `git0` and `gitBranchLabel0`.

use naiad_core::jsnum::to_string as js;
use naiad_core::svg::{Root, SvgWriter, Value, open_root};
use naiad_core::theme::Theme;

use crate::config::MindmapConfig;
use crate::label::{LINE_HEIGHT, TextBlock};
use crate::layout::{MindmapLayout, NodeLayout, Shape};
use crate::model::MindmapModel;

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn translate(x: f64, y: f64) -> Option<Value> {
    s(naiad_core::svg::translate(x, y))
}

/// v12's path data with its line breaks and indentation folded into single spaces.
fn path_data(d: &str) -> Option<Value> {
    s(d.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The stroke width of `.edge-depth-<depth>` (v12: `17 - 3 * (depth + 1)` for the theme's
/// colour slots; the invalid negative widths fall back to `.edge`'s 3).
fn edge_width(depth: i64) -> f64 {
    if (-1..=10).contains(&depth) {
        let w = 17 - 3 * (depth + 1);
        if w > 0 {
            return w as f64;
        }
    }
    3.0
}

/// Every colour the drawing uses, read before the root is written so that it declares the
/// theme aliases they refer to.
struct Paint {
    /// `cScale0`…: slot `k + 1` fills section `k`, slot 0 nothing (the root has its own).
    fill: Vec<String>,
    text: Vec<String>,
    line: Vec<String>,
    root_fill: String,
    root_text: String,
    root_line: String,
    font: String,
    font_size: String,
}

impl Paint {
    fn new(theme: &Theme) -> Self {
        let border = theme.color("nodeBorder");
        let main = theme.color("mainBkg");
        let or = |list: Vec<String>, fallback: &str| {
            if list.is_empty() {
                vec![fallback.to_owned()]
            } else {
                list
            }
        };
        let fill = or(theme.palette("cScale"), &main);
        let text = or(theme.palette("cScaleLabel"), &border);
        let line = or(theme.palette("cScaleInv"), &border);
        let root_line = line[0].clone();
        Self {
            fill,
            text,
            line,
            // v13 has no git colours; a page can still set them.
            root_fill: format!("var(--mermaid-git0,{border})"),
            root_text: format!("var(--mermaid-gitBranchLabel0,{main})"),
            root_line,
            font: theme.font(),
            font_size: theme.length("fontSize"),
        }
    }

    fn slot(list: &[String], section: usize) -> &str {
        &list[(section + 1) % list.len()]
    }

    /// Fill, text and line colours of a node.
    fn node(&self, node: &NodeLayout) -> (&str, &str, &str) {
        match node.section {
            Some(k) if node.id != 0 => (
                Self::slot(&self.fill, k),
                Self::slot(&self.text, k),
                Self::slot(&self.line, k),
            ),
            _ => (&self.root_fill, &self.root_text, &self.root_line),
        }
    }
}

/// Writes the mindmap as an SVG document.
pub fn render_mindmap(
    _model: &MindmapModel,
    layout: &MindmapLayout,
    config: &MindmapConfig,
    theme: &Theme,
    id: &str,
) -> String {
    let p = Paint::new(theme);
    let (x, y, w, h) = layout.view_box;
    let mut out = SvgWriter::new();
    open_root(
        &mut out,
        &Root {
            class: "mermaid-mindmap",
            roledescription: "mindmap",
            view_box: [x, y, w, h],
            use_max_width: config.use_max_width,
            id,
            title: "",
            desc: "",
            theme,
            font_family: &p.font,
            font_size: Some(&p.font_size),
        },
    );
    if !layout.edges.is_empty() {
        out.open("g", &[("class", s("edges"))]);
        for e in &layout.edges {
            let stroke = match e.section {
                Some(k) => Paint::slot(&p.fill, k),
                None => &p.root_fill,
            };
            let section = e.section.map_or(-1, |k| k as i64);
            out.leaf(
                "path",
                &[
                    (
                        "class",
                        s(format!(
                            "edge section-edge-{section} edge-depth-{}",
                            e.depth
                        )),
                    ),
                    ("d", s(&e.d)),
                    ("fill", s("none")),
                    ("stroke", s(stroke)),
                    ("stroke-width", n(edge_width(e.depth))),
                ],
            );
        }
        out.close();
    }
    // Always written, so that an empty mindmap is still an `<svg>…</svg>` document.
    out.open("g", &[("class", s("nodes"))]);
    for node in &layout.nodes {
        draw_node(node, &p, &mut out);
    }
    out.close();
    out.close();
    out.finish()
}

fn draw_node(node: &NodeLayout, p: &Paint, w: &mut SvgWriter) {
    let (fill, text, line) = p.node(node);
    w.open(
        "g",
        &[
            ("class", s(&node.classes)),
            ("transform", translate(node.x, node.y)),
        ],
    );
    match &node.shape {
        Shape::Rect {
            x,
            y,
            width,
            height,
            rx,
        } => {
            let r = (*rx > 0.0).then_some(Value::Num(*rx));
            w.leaf(
                "rect",
                &[
                    ("x", n(*x)),
                    ("y", n(*y)),
                    ("width", n(*width)),
                    ("height", n(*height)),
                    ("rx", r.clone()),
                    ("ry", r),
                    ("fill", s(fill)),
                ],
            );
        }
        Shape::Circle { r } => {
            w.leaf("circle", &[("r", n(*r)), ("fill", s(fill))]);
        }
        Shape::Path { d, tx, ty } => {
            w.leaf(
                "path",
                &[
                    ("d", path_data(d)),
                    ("transform", translate(*tx, *ty)),
                    ("fill", s(fill)),
                ],
            );
        }
        Shape::Polygon { points, tx, ty } => {
            let pts = points.iter().flat_map(|&(x, y)| [x, y]).collect();
            w.leaf(
                "polygon",
                &[
                    ("points", Some(Value::Points(pts))),
                    ("transform", translate(*tx, *ty)),
                    ("fill", s(fill)),
                ],
            );
        }
        Shape::Underlined { d, x1, x2, y } => {
            w.leaf("path", &[("d", path_data(d)), ("fill", s(fill))]);
            w.leaf(
                "line",
                &[
                    ("x1", n(*x1)),
                    ("y1", n(*y)),
                    ("x2", n(*x2)),
                    ("y2", n(*y)),
                    ("stroke", s(line)),
                    ("stroke-width", n(3.0)),
                ],
            );
        }
    }
    draw_label(node, fill, text, w);
    w.close();
}

fn draw_label(node: &NodeLayout, fill: &str, colour: &str, w: &mut SvgWriter) {
    let TextBlock { rows, bbox } = &node.label;
    if bbox.is_none() && node.background.is_none() {
        return;
    }
    w.open(
        "g",
        &[
            ("class", s("label")),
            ("transform", translate(node.label_at.0, node.label_at.1)),
        ],
    );
    if let Some(b) = node.background {
        w.leaf(
            "rect",
            &[
                ("class", s("background")),
                ("x", n(b.x0)),
                ("y", n(b.y0)),
                ("width", n(b.width())),
                ("height", n(b.height())),
                ("fill", s(fill)),
            ],
        );
    }
    w.open("text", &[("fill", s(colour))]);
    for (i, row) in rows.iter().enumerate() {
        w.open(
            "tspan",
            &[
                ("x", n(0.0)),
                ("y", s(format!("{}em", js(i as f64 * LINE_HEIGHT - 0.1)))),
                ("dy", s(format!("{}em", js(LINE_HEIGHT)))),
            ],
        );
        for run in row {
            let weight = run.bold.then(|| Value::Str("bold".into()));
            let style = run.italic.then(|| Value::Str("italic".into()));
            if weight.is_none() && style.is_none() {
                w.text(&run.text);
            } else {
                w.open("tspan", &[("font-weight", weight), ("font-style", style)]);
                w.text(&run.text);
                w.close();
            }
        }
        w.close();
    }
    w.close();
    w.close();
}

#[cfg(test)]
mod tests {
    use super::edge_width;

    #[test]
    fn an_empty_mindmap_is_a_document() {
        let svg = crate::render_svg(
            "mindmap\n",
            &crate::MindmapConfig::default(),
            &naiad_core::text::TableMeasurer,
            "naiad",
        )
        .unwrap();
        assert!(svg.ends_with("</svg>"), "{svg}");
    }

    #[test]
    fn edge_widths_follow_v12() {
        assert_eq!(edge_width(1), 11.0);
        assert_eq!(edge_width(4), 2.0);
        assert_eq!(edge_width(5), 3.0);
        assert_eq!(edge_width(40), 3.0);
    }
}
