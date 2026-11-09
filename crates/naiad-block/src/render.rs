// Draws what mermaid 12.3.0's `src/diagrams/block/blockRenderer.ts` draws (through
// `renderHelpers.ts` and the shapes it calls), in Mermaid 13's SVG style (`@mermaid-js/core`
// 13.0.0-alpha.1 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out block diagram. Mermaid 13 has no block diagram
//! yet, so this output is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's.

use naiad_core::Diagnostic;
use naiad_core::svg::{
    Attrs, CheckedStyle, PathBuilder, Root, SvgWriter, Value, check_style, num, open_root,
    translate,
};
use naiad_core::theme::Theme;

use crate::config::BlockConfig;
use crate::label::FONT_SIZE;
use crate::layout::{BlockLayout, Seg};
use crate::model::BlockModel;
use crate::parser::display_id;
use crate::shapes::{Draw, cylinder_path};

fn s(v: impl Into<String>) -> Value {
    Value::Str(v.into())
}

fn n(v: f64) -> Value {
    Value::Num(v)
}

struct Heads {
    gap: f64,
    length: f64,
    width: f64,
    circle: f64,
    cross: f64,
    cross_width: f64,
}

/// An end marker of a v12 type at `(x, y)`, the line arriving along `(dx, dy)`.
fn marker(w: &mut SvgWriter, kind: &str, at: (f64, f64), dir: (f64, f64), paint: &str, h: &Heads) {
    let (x, y) = at;
    let (dx, dy) = dir;
    match kind {
        "arrow_point" => {
            let tip = (x - dx * h.gap, y - dy * h.gap);
            let base = (tip.0 - dx * h.length, tip.1 - dy * h.length);
            let across = (-dy * h.width / 2.0, dx * h.width / 2.0);
            let d = PathBuilder::new()
                .move_to(tip.0, tip.1)
                .line_to(base.0 + across.0, base.1 + across.1)
                .line_to(base.0 - across.0, base.1 - across.1)
                .close()
                .done();
            w.leaf(
                "path",
                &Attrs::new()
                    .with("class", s("marker"))
                    .with("d", s(d))
                    .with("fill", s(paint))
                    .with("stroke", s("none")),
            );
        }
        "arrow_circle" => {
            let r = h.circle / 2.0;
            w.leaf(
                "circle",
                &Attrs::new()
                    .with("class", s("marker"))
                    .with("cx", n(x - dx * r))
                    .with("cy", n(y - dy * r))
                    .with("r", n(r))
                    .with("fill", s(paint))
                    .with("stroke", s("none")),
            );
        }
        "arrow_cross" => {
            let half = h.cross / 2.0;
            let (cx, cy) = (x - dx * half, y - dy * half);
            let u = (
                (dx - dy) * half / 2f64.sqrt(),
                (dy + dx) * half / 2f64.sqrt(),
            );
            let v = (
                (dx + dy) * half / 2f64.sqrt(),
                (dy - dx) * half / 2f64.sqrt(),
            );
            let d = PathBuilder::new()
                .move_to(cx - u.0, cy - u.1)
                .line_to(cx + u.0, cy + u.1)
                .move_to(cx - v.0, cy - v.1)
                .line_to(cx + v.0, cy + v.1)
                .done();
            w.leaf(
                "path",
                &Attrs::new()
                    .with("class", s("marker"))
                    .with("d", s(d))
                    .with("stroke", s(paint))
                    .with("stroke-width", n(h.cross_width)),
            );
        }
        _ => {}
    }
}

/// The unit vector from `a` to `b`, if they differ.
fn unit(a: (f64, f64), b: (f64, f64)) -> Option<(f64, f64)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy);
    (len > 0.0 && len.is_finite()).then(|| (dx / len, dy / len))
}

/// Writes the block diagram as an SVG document. Unsupported styles are dropped with a warning
/// in `warnings`.
pub fn render_block(
    model: &BlockModel,
    layout: &BlockLayout,
    config: &BlockConfig,
    theme: &Theme,
    id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let font = theme.font();
    let fill = theme.color("mainBkg");
    let stroke = theme.outline("nodeBorder");
    let stroke_width = theme.length("strokeWidth");
    let text = theme.color("nodeTextColor");
    let composites = layout
        .nodes
        .iter()
        .any(|d| model.objects[d.object].ty == "composite");
    let cluster = composites.then(|| (theme.color("clusterBkg"), theme.outline("clusterBorder")));
    let border = theme.palette("borderColorArray");
    let bkg = theme.palette("bkgColorArray");
    let line = (!layout.edges.is_empty()).then(|| {
        (
            theme.color("lineColor"),
            theme.color("arrowheadColor"),
            Heads {
                gap: theme.number("arrowheadGap"),
                length: theme.number("arrowheadLength"),
                width: theme.number("arrowheadWidth"),
                circle: theme.number("circleArrowheadSize"),
                cross: theme.number("crossArrowheadSize"),
                cross_width: theme.number("crossArrowheadStrokeWidth"),
            },
        )
    });
    let edge_label = layout
        .edges
        .iter()
        .any(|e| e.label.is_some())
        .then(|| (theme.color("edgeLabelBackground"), theme.color("textColor")));
    let font_size = format!("{}px", num(FONT_SIZE));
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-block",
            roledescription: "block",
            view_box: layout.view_box,
            use_max_width: config.use_max_width,
            id,
            title: "",
            desc: "",
            theme,
            font_family: &font,
            font_size: Some(&font_size),
        },
    );
    w.open("g", &[("class", Some(s("block")))]);
    for d in &layout.nodes {
        let b = &model.objects[d.object];
        let composite = b.ty == "composite";
        // Class declarations first, the block's own `style` after them.
        let mut decls: Vec<String> = Vec::new();
        for c in b.classes.as_deref().unwrap_or(&[]) {
            if let Some(class) = model.class(c) {
                decls.extend(class.styles.iter().cloned());
            }
        }
        decls.extend(b.styles.iter().flatten().cloned());
        let style: CheckedStyle = if decls.is_empty() {
            CheckedStyle::default()
        } else {
            check_style(&decls, warnings)
        };
        let slot = if composite {
            b.color_index.filter(|_| !border.is_empty()).map(|i| {
                let k = i % border.len();
                (
                    format!("color-{k}"),
                    border[k].clone(),
                    (!bkg.is_empty()).then(|| bkg[i % bkg.len()].clone()),
                )
            })
        } else {
            None
        };
        w.open(
            "g",
            &Attrs::new()
                .with("class", s(d.class.clone()))
                .with("data-id", s(display_id(&b.id)))
                .with("data-color-id", slot.as_ref().map(|x| s(x.0.clone())))
                .with("transform", s(translate(d.x, d.y))),
        );
        let (f, st) = match (&cluster, composite) {
            (Some((cf, cs)), true) => (
                slot.as_ref()
                    .and_then(|x| x.2.clone())
                    .unwrap_or_else(|| cf.clone()),
                slot.as_ref().map_or_else(|| cs.clone(), |x| x.1.clone()),
            ),
            _ => (fill.clone(), stroke.clone()),
        };
        let paint = Attrs::new()
            .with("fill", s(f))
            .with("stroke", s(st))
            .with("stroke-width", s(stroke_width.clone()))
            .spread(&style.shape);
        match &d.shape.draw {
            Draw::Rect { x, y, w: rw, h, rx } => w.leaf(
                "rect",
                &Attrs::new()
                    .with("x", n(*x))
                    .with("y", n(*y))
                    .with("width", n(*rw))
                    .with("height", n(*h))
                    .with("rx", (*rx != 0.0).then(|| n(*rx)))
                    .spread(&paint),
            ),
            Draw::Polygon { points, tx, ty } => w.leaf(
                "polygon",
                &Attrs::new()
                    .with(
                        "points",
                        Value::Points(points.iter().flat_map(|p| [p.0, p.1]).collect()),
                    )
                    .with(
                        "transform",
                        (*tx != 0.0 || *ty != 0.0).then(|| s(translate(*tx, *ty))),
                    )
                    .spread(&paint),
            ),
            Draw::Circle { r } => w.leaf("circle", &Attrs::new().with("r", n(*r)).spread(&paint)),
            Draw::DoubleCircle { inner, outer } => {
                w.open("g", &[]);
                w.leaf("circle", &Attrs::new().with("r", n(*outer)).spread(&paint));
                w.leaf(
                    "circle",
                    &Attrs::new()
                        .with("r", n(*inner))
                        .spread(&paint)
                        .with("fill", s("none")),
                );
                w.close();
            }
            Draw::Cylinder {
                w: cw,
                h,
                rx,
                ry,
                tx,
                ty,
            } => w.leaf(
                "path",
                &Attrs::new()
                    .with("d", s(cylinder_path(*cw, *h, *rx, *ry)))
                    .with("transform", s(translate(*tx, *ty)))
                    .spread(&paint),
            ),
        }
        let l = &d.shape.label;
        let cx = d.shape.label_at.0 + l.width / 2.0;
        let cy = d.shape.label_at.1 + l.height / 2.0;
        let attrs = Attrs::new()
            .with("fill", s(text.clone()))
            .spread(&style.text);
        w.label(l, cx, cy, &attrs);
        w.close();
    }
    if let Some((stroke, arrow, heads)) = &line {
        for e in &layout.edges {
            let edge = &model.edges[e.edge];
            let class = format!(
                "edge {} {} flowchart-link",
                if edge.thickness == "thick" {
                    "edge-thickness-thick"
                } else {
                    "edge-thickness-normal"
                },
                if edge.pattern == "dotted" {
                    "edge-pattern-dotted"
                } else {
                    "edge-pattern-solid"
                },
            );
            w.open(
                "g",
                &Attrs::new()
                    .with("class", s(class))
                    .with("data-id", s(edge.id.clone())),
            );
            if !e.segs.is_empty() {
                let mut pb = PathBuilder::new();
                for seg in &e.segs {
                    pb = match *seg {
                        Seg::M(x, y) => pb.move_to(x, y),
                        Seg::L(x, y) => pb.line_to(x, y),
                        Seg::C(c) => pb.curve_to(c[0], c[1], c[2], c[3], c[4], c[5]),
                        Seg::Q(q) => pb.quad_to(q[0], q[1], q[2], q[3]),
                        Seg::Z => pb.close(),
                    };
                }
                w.leaf(
                    "path",
                    &Attrs::new()
                        .with("d", s(pb.done()))
                        .with("fill", s("none"))
                        .with("stroke", s(stroke.clone()))
                        .with(
                            "stroke-width",
                            if edge.thickness == "thick" {
                                n(3.5)
                            } else {
                                s(stroke_width.clone())
                            },
                        )
                        .with(
                            "stroke-dasharray",
                            (edge.pattern == "dotted").then(|| s("2")),
                        ),
                );
            }
            let pts = &e.points;
            if pts.len() >= 2 {
                let last = pts[pts.len() - 1];
                if let Some(dir) = unit(pts[pts.len() - 2], last) {
                    marker(&mut w, &edge.arrow_type_end, last, dir, arrow, heads);
                }
                if let Some(dir) = unit(pts[1], pts[0]) {
                    marker(&mut w, &edge.arrow_type_start, pts[0], dir, arrow, heads);
                }
            }
            w.close();
        }
    }
    if let Some((bg, colour)) = &edge_label {
        for e in &layout.edges {
            let Some(l) = &e.label else { continue };
            w.open(
                "g",
                &Attrs::new()
                    .with("class", s("edgeLabel"))
                    .with("data-id", s(model.edges[e.edge].id.clone())),
            );
            if l.label.width > 0.0 && l.label.height > 0.0 {
                w.leaf(
                    "rect",
                    &Attrs::new()
                        .with("x", n(l.x - l.label.width / 2.0))
                        .with("y", n(l.y - l.label.height / 2.0))
                        .with("width", n(l.label.width))
                        .with("height", n(l.label.height))
                        .with("fill", s(bg.clone())),
                );
            }
            w.label(
                &l.label,
                l.x,
                l.y,
                &Attrs::new().with("fill", s(colour.clone())),
            );
            w.close();
        }
    }
    w.close();
    w.close();
    w.finish()
}
