// Ported from mermaid 12.3.0: `src/diagrams/mindmap/mindmapDb.ts` (`assignSections`,
// `flattenNodes`, `generateEdges`), `src/diagrams/mindmap/mindmapRenderer.ts` (the shape
// adjustments and `setupViewPortForSVG`), the node shapes it uses from
// `src/rendering-util/rendering-elements/shapes/` (`drawRect` through `roundedRect` and
// `squareRect`, `circle` through `mindmapCircle`, `hexagon`, `cloud`, `bang`,
// `defaultMindmapNode`) with `labelHelper`, `src/rendering-util/layout-algorithms/cose-bilkent/`
// (`render.ts`, `cytoscape-setup.ts`) and `insertEdge` (`edges.js`) with d3-shape's
// `curveBasis` and d3-path's rounding to 3 decimals.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// d3: Copyright 2010-2023 Mike Bostock. ISC License (see THIRD_PARTY_NOTICES).

//! The mindmap layout: node shapes sized around their labels, placed by CoSE, and edges
//! between them.

use naiad_core::jsnum::{round, to_string as js};
use naiad_core::text::Measurer;
use naiad_core::v12::decode_entities;

use crate::parser::purify;

use crate::config::{ColorBy, MindmapConfig};
use crate::cose;
use crate::geometry::{BBox, path_box, union};
use crate::label::{TextBlock, markdown_to_lines, set_text};
use crate::model::{MindmapModel, NodeType};

/// v12's `MAX_SECTIONS`: sections cycle through `MAX_SECTIONS - 1` colours.
pub const MAX_SECTIONS: usize = 12;

/// `flowchart.wrappingWidth` (120 in v12), where labels of shapes without a width wrap.
const WRAPPING_WIDTH: f64 = 120.0;

/// What the layout takes from the theme.
#[derive(Clone)]
pub struct Fonts<'a> {
    /// Measures labels.
    pub measurer: &'a dyn Measurer,
    /// The font family.
    pub family: &'a str,
    /// The font size in px.
    pub size: f64,
    /// The theme's `radius` (rounded rectangles' corners).
    pub radius: f64,
    /// Whether the theme is one of the redux themes: v12 draws plain nodes as rounded
    /// rectangles there, and with a line under them elsewhere.
    pub redux: bool,
}

/// A node's drawn shape, in the node's own coordinates (its center at 0, 0).
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// A rectangle (`rx` 0 for square corners).
    Rect {
        /// Left.
        x: f64,
        /// Top.
        y: f64,
        /// Width.
        width: f64,
        /// Height.
        height: f64,
        /// Corner radius.
        rx: f64,
    },
    /// A circle around the center.
    Circle {
        /// Radius.
        r: f64,
    },
    /// Path data moved by `translate(tx, ty)` (clouds and bangs).
    Path {
        /// The path data.
        d: String,
        /// Horizontal move.
        tx: f64,
        /// Vertical move.
        ty: f64,
    },
    /// A hexagon's points moved by `translate(tx, ty)`.
    Polygon {
        /// The corners.
        points: Vec<(f64, f64)>,
        /// Horizontal move.
        tx: f64,
        /// Vertical move.
        ty: f64,
    },
    /// v12's `defaultMindmapNode`: a rounded rectangle path and a line along its bottom.
    Underlined {
        /// The path data.
        d: String,
        /// The line's left end.
        x1: f64,
        /// The line's right end.
        x2: f64,
        /// The line's height.
        y: f64,
    },
}

/// A placed node.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeLayout {
    /// The node's id (its index in the model).
    pub id: usize,
    /// Center.
    pub x: f64,
    /// Center.
    pub y: f64,
    /// The box of everything drawn for the node, around its center (its size is what the
    /// layout spaces).
    pub bbox: BBox,
    /// Its shape.
    pub shape: Shape,
    /// Its label.
    pub label: TextBlock,
    /// The label's `translate`.
    pub label_at: (f64, f64),
    /// The box behind the label when the node has an icon (in the label's coordinates).
    pub background: Option<BBox>,
    /// The colour section (`None` for the root).
    pub section: Option<usize>,
    /// v12's classes: `mindmap-node`, the section's and the node's own.
    pub classes: String,
}

/// An edge from a parent to a child.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeLayout {
    /// The parent's id.
    pub source: usize,
    /// The child's id.
    pub target: usize,
    /// cytoscape's start, middle and end (NaN ones left out).
    pub points: Vec<(f64, f64)>,
    /// The path data (d3's basis curve, rounded to 3 decimals).
    pub d: String,
    /// The child's section.
    pub section: Option<usize>,
    /// v12's `edge-depth-N`: the parent's level plus one.
    pub depth: i64,
}

/// A laid out mindmap.
#[derive(Debug, Clone, PartialEq)]
pub struct MindmapLayout {
    /// Nodes in v12's order (depth first from the root).
    pub nodes: Vec<NodeLayout>,
    /// Edges in v12's order.
    pub edges: Vec<EdgeLayout>,
    /// The viewBox: x, y, width, height.
    pub view_box: (f64, f64, f64, f64),
}

/// The nodes in `flattenNodes` order, each node's section, and the (parent, child) edges in
/// `generateEdges` order.
type Order = (Vec<usize>, Vec<Option<usize>>, Vec<(usize, usize)>);

/// `assignSections`, and the nodes and edges in `flattenNodes` and `generateEdges` order.
fn order(model: &MindmapModel, color_by: ColorBy) -> Order {
    let n = model.nodes.len();
    let mut sections = vec![None; n];
    let mut nodes = Vec::with_capacity(n);
    let mut edges = Vec::with_capacity(n.saturating_sub(1));
    if n == 0 {
        return (nodes, sections, edges);
    }
    // (node, section number handed down, depth)
    let mut stack = vec![(0usize, None::<usize>, 0usize)];
    while let Some((id, number, depth)) = stack.pop() {
        let node = &model.nodes[id];
        sections[id] = if node.level == 0 {
            None
        } else if color_by == ColorBy::Depth {
            Some((depth - 1) % (MAX_SECTIONS - 1))
        } else {
            number
        };
        nodes.push(id);
        for (index, &child) in node.children.iter().enumerate().rev() {
            let child_number = if node.level == 0 {
                Some(index % (MAX_SECTIONS - 1))
            } else {
                number
            };
            stack.push((child, child_number, depth + 1));
        }
    }
    // `generateEdges`: depth first, each child's edge before the child's own.
    let mut stack = vec![(0usize, None::<usize>)];
    while let Some((id, parent)) = stack.pop() {
        if let Some(p) = parent {
            edges.push((p, id));
        }
        for &c in model.nodes[id].children.iter().rev() {
            stack.push((c, Some(id)));
        }
    }
    (nodes, sections, edges)
}

/// A JavaScript number in path data.
fn n(v: f64) -> String {
    js(v)
}

/// d3-path's rounding of path coordinates to 3 decimals.
fn r3(v: f64) -> String {
    js(round(v * 1000.0) / 1000.0)
}

/// d3-shape's `curveBasis` through `points`, as d3-path writes it.
pub fn basis(points: &[(f64, f64)]) -> String {
    let mut d = String::new();
    let p = |x: f64, y: f64| format!("{},{}", r3(x), r3(y));
    let (mut x0, mut y0, mut x1, mut y1) = (f64::NAN, f64::NAN, f64::NAN, f64::NAN);
    let mut state = 0;
    let bezier = |d: &mut String, x0: f64, y0: f64, x1: f64, y1: f64, x: f64, y: f64| {
        d.push('C');
        d.push_str(&p((2.0 * x0 + x1) / 3.0, (2.0 * y0 + y1) / 3.0));
        d.push(',');
        d.push_str(&p((x0 + 2.0 * x1) / 3.0, (y0 + 2.0 * y1) / 3.0));
        d.push(',');
        d.push_str(&p((x0 + 4.0 * x1 + x) / 6.0, (y0 + 4.0 * y1 + y) / 6.0));
    };
    for &(x, y) in points {
        match state {
            0 => {
                state = 1;
                d.push('M');
                d.push_str(&p(x, y));
            }
            1 => state = 2,
            2 => {
                state = 3;
                d.push('L');
                d.push_str(&p((5.0 * x0 + x1) / 6.0, (5.0 * y0 + y1) / 6.0));
                bezier(&mut d, x0, y0, x1, y1, x, y);
            }
            _ => bezier(&mut d, x0, y0, x1, y1, x, y),
        }
        (x0, x1, y0, y1) = (x1, x, y1, y);
    }
    if state == 3 {
        bezier(&mut d, x0, y0, x1, y1, x1, y1);
    }
    if state >= 2 {
        d.push('L');
        d.push_str(&p(x1, y1));
    }
    d
}

/// A node's shape around its label (`text`'s box `label`), and the box of the shape.
fn shape_of(
    kind: NodeType,
    label: Option<BBox>,
    padding: f64,
    fonts: &Fonts,
) -> (Shape, Option<BBox>) {
    let (bw, bh) = label.map_or((0.0, 0.0), |b| (b.width(), b.height()));
    let half = padding / 2.0;
    let rect = |px: f64, py: f64, rx: f64| {
        let w = (bw + px * 2.0).max(0.0);
        let h = (bh + py * 2.0).max(0.0);
        let (x, y) = (-w / 2.0, -h / 2.0);
        (
            Shape::Rect {
                x,
                y,
                width: w,
                height: h,
                rx,
            },
            Some(BBox::rect(x, y, w, h)),
        )
    };
    match kind {
        // `rounded`: v12's renderer gives it a padding of 15.
        NodeType::RoundedRect => rect(15.0, 15.0, fonts.radius),
        NodeType::Default if fonts.redux => rect(15.0, 15.0, fonts.radius),
        // `squareRect` with the renderer's padding of 10.
        NodeType::Rect => rect(20.0, 10.0, 0.0),
        NodeType::Circle => {
            let r = (bw * bw + bh * bh).sqrt() / 2.0 + padding;
            (
                Shape::Circle { r },
                Some(BBox::rect(-r, -r, r * 2.0, r * 2.0)),
            )
        }
        NodeType::Hexagon => {
            let h = bh + padding;
            let m = h / 4.0;
            let w = bw + 2.0 * m + padding;
            let points = vec![
                (m, 0.0),
                (w - m, 0.0),
                (w, -h / 2.0),
                (w - m, -h),
                (m, -h),
                (0.0, -h / 2.0),
            ];
            let (tx, ty) = (-w / 2.0, h / 2.0);
            let mut b = None;
            for &(x, y) in &points {
                b = union(b, Some(BBox::point(x, y)));
            }
            (
                Shape::Polygon { points, tx, ty },
                b.map(|b| b.translate(tx, ty)),
            )
        }
        NodeType::Cloud => {
            let w = bw + 2.0 * half;
            let h = bh + 2.0 * half;
            let (r1, r2, r3, r4) = (0.15 * w, 0.25 * w, 0.35 * w, 0.2 * w);
            let d = format!(
                "M0 0 a{r1},{r1} 0 0,1 {},{} a{r3},{r3} 1 0,1 {},{} a{r2},{r2} 1 0,1 {},{} \
                 a{r1},{r1} 1 0,1 {},{} a{r4},{r4} 1 0,1 {},{} \
                 a{r2},{r1} 1 0,1 {},{} a{r3},{r3} 1 0,1 {},0 a{r1},{r1} 1 0,1 {},{} \
                 a{r1},{r1} 1 0,1 {},{} a{r4},{r4} 1 0,1 {},{} H0 V0 Z",
                n(w * 0.25),
                n(-w * 0.1),
                n(w * 0.4),
                n(-w * 0.1),
                n(w * 0.35),
                n(w * 0.2),
                n(w * 0.15),
                n(h * 0.35),
                n(-w * 0.15),
                n(h * 0.65),
                n(-w * 0.25),
                n(w * 0.15),
                n(-w * 0.5),
                n(-w * 0.25),
                n(-w * 0.15),
                n(-w * 0.1),
                n(-h * 0.35),
                n(w * 0.1),
                n(-h * 0.65),
                r1 = n(r1),
                r2 = n(r2),
                r3 = n(r3),
                r4 = n(r4),
            );
            let (tx, ty) = (-w / 2.0, -h / 2.0);
            let b = path_box(&d).map(|b| b.translate(tx, ty));
            (Shape::Path { d, tx, ty }, b)
        }
        NodeType::Bang => {
            let w = bw + 10.0 * half;
            let h = bh + 8.0 * half;
            let r = 0.15 * w;
            let ew = w.max(bw + 20.0);
            let eh = h.max(bh + 20.0);
            let r8 = n(r * 0.8);
            let r = n(r);
            let d = format!(
                "M0 0 a{r},{r} 1 0,0 {q},{} a{r},{r} 1 0,0 {q},0 a{r},{r} 1 0,0 {q},0 \
                 a{r},{r} 1 0,0 {q},{} a{r},{r} 1 0,0 {},{} a{r8},{r8} 1 0,0 0,{} \
                 a{r},{r} 1 0,0 {},{} a{r},{r} 1 0,0 {mq},{} a{r},{r} 1 0,0 {mq},0 \
                 a{r},{r} 1 0,0 {mq},0 a{r},{r} 1 0,0 {mq},{} a{r},{r} 1 0,0 {},{} \
                 a{r8},{r8} 1 0,0 0,{} a{r},{r} 1 0,0 {},{} H0 V0 Z",
                n(-eh * 0.1),
                n(eh * 0.1),
                n(ew * 0.15),
                n(eh * 0.33),
                n(eh * 0.34),
                n(-ew * 0.15),
                n(eh * 0.33),
                n(eh * 0.15),
                n(-eh * 0.15),
                n(-ew * 0.1),
                n(-eh * 0.33),
                n(-eh * 0.34),
                n(ew * 0.1),
                n(-eh * 0.33),
                q = n(ew * 0.25),
                mq = n(-ew * 0.25),
            );
            let (tx, ty) = (-ew / 2.0, -eh / 2.0);
            let b = path_box(&d).map(|b| b.translate(tx, ty));
            (Shape::Path { d, tx, ty }, b)
        }
        NodeType::Default => {
            let w = bw + 8.0 * half;
            let h = bh + 2.0 * half;
            let rd = 5.0;
            let d = format!(
                "M{} {} v{} q0,-{rd} {rd},-{rd} h{} q{rd},0 {rd},{rd} v{} q0,{rd} {},{rd} h{} q{},0 {},{} Z",
                n(-w / 2.0),
                n(h / 2.0 - rd),
                n(-h + 2.0 * rd),
                n(w - 2.0 * rd),
                n(h - 2.0 * rd),
                n(-rd),
                n(-(w - 2.0 * rd)),
                n(-rd),
                n(-rd),
                n(-rd),
            );
            let line = BBox::point(-w / 2.0, h / 2.0).union(BBox::point(w / 2.0, h / 2.0));
            let b = union(path_box(&d), Some(line));
            (
                Shape::Underlined {
                    d,
                    x1: -w / 2.0,
                    x2: w / 2.0,
                    y: h / 2.0,
                },
                b,
            )
        }
    }
}

/// Lays out a mindmap.
pub fn layout_mindmap(
    model: &MindmapModel,
    config: &MindmapConfig,
    fonts: &Fonts,
) -> MindmapLayout {
    let (order, sections, edge_pairs) = order(model, config.color_by);
    let mut nodes = Vec::with_capacity(order.len());
    for &id in &order {
        let node = &model.nodes[id];
        // v12's `addNode` doubles the padding of rectangles and hexagons; the renderer then
        // sets its own for rounded and square rectangles.
        let padding = match node.kind {
            NodeType::RoundedRect | NodeType::Rect | NodeType::Hexagon => config.padding * 2.0,
            _ => config.padding,
        };
        // The label wraps at the node's width: none for the shapes v12's renderer zeroes.
        let rounded =
            node.kind == NodeType::RoundedRect || node.kind == NodeType::Default && fonts.redux;
        let zeroed = rounded || matches!(node.kind, NodeType::Rect | NodeType::Hexagon);
        let wrap = if zeroed || config.max_node_width == 0.0 {
            WRAPPING_WIDTH
        } else {
            config.max_node_width
        };
        let text = decode_entities(&purify(&decode_entities(&node.descr)));
        let text = br_to_slash(&text);
        let label = set_text(
            &markdown_to_lines(&text),
            wrap,
            fonts.measurer,
            fonts.family,
            fonts.size,
        );
        // With an icon the text gets a box 2px around it.
        let background = (node.icon.is_some() && !node.descr.is_empty())
            .then(|| label.bbox.unwrap_or(BBox::point(0.0, 0.0)))
            .map(|b| BBox {
                x0: b.x0 - 2.0,
                y0: b.y0 - 2.0,
                x1: b.x1 + 2.0,
                y1: b.y1 + 2.0,
            });
        let text_box = union(background, label.bbox);
        let (bw, bh) = text_box.map_or((0.0, 0.0), |b| (b.width(), b.height()));
        let label_at = (-bw / 2.0, -bh / 2.0);
        let (shape, shape_box) = shape_of(node.kind, text_box, padding, fonts);
        let label_box = text_box.map(|b| b.translate(label_at.0, label_at.1));
        let all = union(shape_box, label_box).unwrap_or(BBox::point(0.0, 0.0));
        let mut classes = String::from("mindmap-node");
        match sections[id] {
            _ if id == 0 => classes.push_str(" section-root section--1"),
            Some(s) => classes.push_str(&format!(" section-{s}")),
            None => {}
        }
        if let Some(c) = &node.class {
            classes.push(' ');
            classes.push_str(c);
        }
        nodes.push(NodeLayout {
            id,
            x: 0.0,
            y: 0.0,
            bbox: all,
            shape,
            label,
            label_at,
            background,
            section: sections[id],
            classes,
        });
    }
    // cytoscape knows nodes by position in `order`.
    let mut at = vec![0usize; model.nodes.len()];
    for (i, &id) in order.iter().enumerate() {
        at[id] = i;
    }
    let sizes: Vec<(f64, f64)> = nodes
        .iter()
        .map(|n| (n.bbox.width(), n.bbox.height()))
        .collect();
    let pairs: Vec<(usize, usize)> = edge_pairs.iter().map(|&(s, t)| (at[s], at[t])).collect();
    let centers = cose::layout(&sizes, &pairs);
    for (node, &(x, y)) in nodes.iter_mut().zip(&centers) {
        node.x = x;
        node.y = y;
    }
    let edges: Vec<EdgeLayout> = edge_pairs
        .iter()
        .map(|&(s, t)| {
            let (start, end) = cose::edge_endpoints(centers[at[s]], centers[at[t]]);
            let mid = (
                (start.0 + end.0 + start.0 + end.0) / 4.0,
                (start.1 + end.1 + start.1 + end.1) / 4.0,
            );
            let points: Vec<(f64, f64)> = [start, mid, end]
                .into_iter()
                .filter(|p| !p.1.is_nan())
                .collect();
            let d = basis(&points);
            EdgeLayout {
                source: s,
                target: t,
                points,
                d,
                section: sections[t],
                depth: model.nodes[s].level + 1,
            }
        })
        .collect();
    // `setupViewPortForSVG`: the drawing's box and the padding around it.
    let mut b: Option<BBox> = None;
    for e in &edges {
        b = union(b, path_box(&e.d));
    }
    for node in &nodes {
        b = union(b, Some(node.bbox.translate(node.x, node.y)));
    }
    let b = b.unwrap_or(BBox::point(0.0, 0.0));
    let p = config.padding;
    let view_box = (
        b.x0 - p,
        b.y0 - p,
        b.width() + p * 2.0,
        b.height() + p * 2.0,
    );
    MindmapLayout {
        nodes,
        edges,
        view_box,
    }
}

/// `createText`'s `<br>` forms written as `<br/>`.
fn br_to_slash(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("<br") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 3..];
        let blanks = after.len()
            - after
                .trim_start_matches(naiad_core::preprocess::is_space)
                .len();
        let tail = &after[blanks..];
        let tail = tail.strip_prefix('/').unwrap_or(tail);
        if let Some(t) = tail.strip_prefix('>') {
            out.push_str("<br/>");
            rest = t;
        } else {
            out.push_str("<br");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}
