// Ported from @mermaid-js/diagram-sankey 13.0.0-beta.5, `src/layout/layout.ts` and
// `src/layout/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Lays out a sankey diagram in px: d3-sankey's layout, then v12's labels and colours.

use std::cmp::Ordering;

use naiad_core::jsnum;
use naiad_core::text::{Font, LabelBox, LabelOptions, Measurer, Style, layout_label_with};
use naiad_core::theme::Theme;

use crate::config::{LabelStyle, LinkColor, SankeyOptions};
use crate::d3_sankey::{Options, d3_sankey};
use crate::model::SankeyModel;

/// Extra gap between nodes when values are shown.
pub const VALUE_PADDING: f64 = 15.0;
/// The gap between a node and its label.
pub const LABEL_GAP: f64 = 6.0;
/// The labels' font size.
pub const FONT_SIZE: f64 = 14.0;
/// How far a label moves down when no values are shown, in em.
pub const LABEL_SHIFT_EM: f64 = 0.35;
/// The outlined labels' halo width.
pub const OUTLINE_WIDTH: f64 = 4.0;
/// A link's narrowest stroke.
pub const MIN_LINK_WIDTH: f64 = 1.0;
/// The links' stroke opacity.
pub const LINK_OPACITY: f64 = 0.5;
/// The CSS weight sankey text is measured and drawn at: v12 sets none, so normal.
pub const NORMAL_WEIGHT: u16 = 400;

/// d3 `schemeTableau10`: each node not named in `nodeColors` takes the next, mod 10.
pub const TABLEAU10: [&str; 10] = [
    "#4e79a7", "#f28e2c", "#e15759", "#76b7b2", "#59a14f", "#edc949", "#af7aa1", "#ff9da7",
    "#9c755f", "#bab0ab",
];

/// A box in px.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// A node's label.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    /// Its text: the name, and the value when shown, laid out.
    pub text: LabelBox,
    /// The text of a label that is one line of one unstyled run, drawn as v12 drew it.
    pub line: Option<String>,
    /// Its anchor.
    pub x: f64,
    /// The node's centre.
    pub y: f64,
    /// The shift below `y`.
    pub dy: f64,
    /// Whether it ends at `x` (else starts there).
    pub end: bool,
    /// The box it fills.
    pub bbox: Rect,
}

/// A laid-out node.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeLayout {
    /// Its AST id.
    pub ast: String,
    /// Left.
    pub x0: f64,
    /// Right.
    pub x1: f64,
    /// Top.
    pub y0: f64,
    /// Bottom.
    pub y1: f64,
    /// Its fill.
    pub fill: String,
    /// Its label.
    pub label: Label,
}

/// A point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// x.
    pub x: f64,
    /// y.
    pub y: f64,
}

/// A laid-out link: a cubic curve from its source to its target.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkLayout {
    /// Its AST id.
    pub ast: String,
    /// Its stroke width.
    pub stroke_width: f64,
    /// The curve: start, two control points, end.
    pub path: [Point; 4],
    /// The source's fill.
    pub source_fill: String,
    /// The target's fill.
    pub target_fill: String,
}

/// A laid-out sankey diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct SankeyLayout {
    /// The nodes.
    pub nodes: Vec<NodeLayout>,
    /// The links.
    pub links: Vec<LinkLayout>,
    /// How labels are drawn.
    pub label_style: LabelStyle,
    /// How links are painted.
    pub link_color: LinkColor,
    /// Whether the SVG scales to its container.
    pub use_max_width: bool,
    /// The labels' font.
    pub font: Font,
    /// The union of everything drawn.
    pub bounds: Rect,
}

/// v12's `getText` after the name, on its last line: plain text.
fn value_text(value: f64, o: &SankeyOptions) -> String {
    if !o.show_values {
        return String::new();
    }
    format!(
        " {}{}{}",
        o.prefix,
        jsnum::to_string(jsnum::round(value * 100.0) / 100.0),
        o.suffix
    )
}

/// `text` with what a label's source may read as more than text in any mode (tags, entities,
/// markdown, math) written as character references, so the value stays plain text.
fn as_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '&' | '<' | '*' | '_' | '`' | '\\' | '~' | '$') {
            out.push_str(&format!("&#{};", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

/// A node's label by the label rule (#1368): the name read by core's handler, then the value
/// as plain text, laid out on unbounded lines as v12 drew them.
fn node_label(
    node: &crate::model::Node,
    value: &str,
    font: &Font,
    theme: &Theme,
    measurer: &dyn Measurer,
) -> LabelBox {
    let written = if node.markdown {
        &node.id[1..node.id.len() - 1]
    } else {
        node.id.as_str()
    };
    let source = theme.read_label(written, node.markdown);
    layout_label_with(
        &(source.text + &as_text(value)),
        font,
        f64::INFINITY,
        measurer,
        LabelOptions {
            inline: Some(theme.inline()),
            markup: source.markup,
            ..LabelOptions::default()
        },
    )
}

/// The text of a label that is one line of one unstyled run.
fn one_line(label: &LabelBox) -> Option<String> {
    let [line] = label.lines.as_slice() else {
        return None;
    };
    let [run] = line.as_slice() else {
        return None;
    };
    (run.inline.is_none() && run.style == Style::NONE && run.attrs == Default::default())
        .then(|| run.text.clone())
}

/// The smallest box holding every one of `boxes`; all 0 when there is none.
fn union(boxes: &[Rect]) -> Rect {
    if boxes.is_empty() {
        return Rect::default();
    }
    let (mut left, mut top) = (f64::INFINITY, f64::INFINITY);
    let (mut right, mut bottom) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for b in boxes {
        left = jsnum::min(left, b.x);
        top = jsnum::min(top, b.y);
        right = jsnum::max(right, b.x + b.width);
        bottom = jsnum::max(bottom, b.y + b.height);
    }
    Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }
}

/// Lays out a sankey diagram in px.
pub fn layout_sankey(
    model: &SankeyModel,
    o: &SankeyOptions,
    family: &str,
    measurer: &dyn Measurer,
    theme: &Theme,
) -> SankeyLayout {
    let font = Font {
        family: family.to_owned(),
        size: FONT_SIZE,
        weight: NORMAL_WEIGHT,
    };
    let links: Vec<(usize, usize, f64)> =
        model.links.iter().map(|l| (l.from, l.to, l.flow)).collect();
    let padding = o.node_padding + if o.show_values { VALUE_PADDING } else { 0.0 };
    let graph = d3_sankey(
        model.nodes.len(),
        &links,
        &Options {
            node_width: o.node_width,
            node_padding: padding,
            align: o.alignment,
            x0: 0.0,
            y0: 0.0,
            x1: o.width,
            y1: o.height,
        },
    );
    // Measure every label first: positions do not depend on it, the bounds do.
    let texts: Vec<LabelBox> = graph
        .nodes
        .iter()
        .zip(&model.nodes)
        .map(|(node, m)| {
            node_label(
                m,
                &value_text(node.value / graph.scale, o),
                &font,
                theme,
                measurer,
            )
        })
        .collect();
    let metrics = measurer.metrics(&font);
    let (ascent, descent) = (metrics.ascent, metrics.descent);
    // The layer of the first node with the strictly largest value, else 0.
    let mut top = 0.0;
    let mut central = 0;
    for node in &graph.nodes {
        if node.value > top {
            top = node.value;
            central = node.layer;
        }
    }
    let dy = if o.show_values {
        0.0
    } else {
        LABEL_SHIFT_EM * FONT_SIZE
    };
    let mut slots = 0;
    let nodes: Vec<NodeLayout> = graph
        .nodes
        .iter()
        .zip(&model.nodes)
        .zip(texts)
        .map(|((node, source), text)| {
            // v12's `nodeColors[id] ?? scale(id)`: a node with a colour takes no slot.
            let fill = match o.node_colors.get(&source.id) {
                Some(c) => c.clone(),
                None => {
                    let c = TABLEAU10[slots % TABLEAU10.len()].to_owned();
                    slots += 1;
                    c
                }
            };
            let left = match o.label_style {
                LabelStyle::Outlined => node.layer < central,
                // Not left of the middle (NaN included).
                LabelStyle::Legacy => node.x0.partial_cmp(&(o.width / 2.0)) != Some(Ordering::Less),
            };
            let x = if left {
                node.x0 - LABEL_GAP
            } else {
                node.x1 + LABEL_GAP
            };
            let y = (node.y1 + node.y0) / 2.0;
            let width = text.width;
            // One line keeps v12's baseline, `dy` below the centre; more lines are centred as
            // a block.
            let (box_y, box_height) = if text.lines.len() > 1 {
                (y - text.height / 2.0, text.height)
            } else {
                (y + dy - ascent, ascent + descent)
            };
            let line = one_line(&text);
            NodeLayout {
                ast: source.ast.clone(),
                x0: node.x0,
                x1: node.x1,
                y0: node.y0,
                y1: node.y1,
                fill,
                label: Label {
                    text,
                    line,
                    x,
                    y,
                    dy,
                    end: left,
                    bbox: Rect {
                        x: if left { x - width } else { x },
                        y: box_y,
                        width,
                        height: box_height,
                    },
                },
            }
        })
        .collect();
    let out: Vec<LinkLayout> = graph
        .links
        .iter()
        .zip(&model.links)
        .map(|(link, m)| {
            let x0 = graph.nodes[link.source].x1;
            let x1 = graph.nodes[link.target].x0;
            let mx = (x0 + x1) / 2.0;
            LinkLayout {
                ast: m.ast.clone(),
                stroke_width: jsnum::max(MIN_LINK_WIDTH, link.width),
                path: [
                    Point { x: x0, y: link.y0 },
                    Point { x: mx, y: link.y0 },
                    Point { x: mx, y: link.y1 },
                    Point { x: x1, y: link.y1 },
                ],
                source_fill: nodes[link.source].fill.clone(),
                target_fill: nodes[link.target].fill.clone(),
            }
        })
        .collect();
    // What is drawn: nodes, labels (with the outline's halo), and link strokes.
    let halo = if o.label_style == LabelStyle::Outlined {
        OUTLINE_WIDTH / 2.0
    } else {
        0.0
    };
    let mut boxes = Vec::with_capacity(2 * nodes.len() + out.len());
    for n in &nodes {
        boxes.push(Rect {
            x: n.x0,
            y: n.y0,
            width: n.x1 - n.x0,
            height: n.y1 - n.y0,
        });
        let b = n.label.bbox;
        boxes.push(Rect {
            x: b.x - halo,
            y: b.y - halo,
            width: b.width + 2.0 * halo,
            height: b.height + 2.0 * halo,
        });
    }
    for l in &out {
        let [from, _, _, to] = l.path;
        let half = l.stroke_width / 2.0;
        let top = jsnum::min(from.y, to.y) - half;
        boxes.push(Rect {
            x: jsnum::min(from.x, to.x),
            y: top,
            width: (to.x - from.x).abs(),
            height: jsnum::max(from.y, to.y) + half - top,
        });
    }
    SankeyLayout {
        nodes,
        links: out,
        label_style: o.label_style,
        link_color: o.link_color.clone(),
        use_max_width: o.use_max_width,
        font,
        bounds: union(&boxes),
    }
}

impl SankeyLayout {
    /// The first number the SVG would write that is a NaN or an infinity, on which upstream
    /// throws.
    pub fn first_non_finite(&self) -> Option<f64> {
        let b = self.bounds;
        [b.x, b.y, b.width, b.height]
            .into_iter()
            .chain(self.nodes.iter().flat_map(|n| {
                [
                    n.x0,
                    n.y0,
                    n.x1 - n.x0,
                    n.y1 - n.y0,
                    n.label.x,
                    n.label.y,
                    n.label.dy,
                ]
            }))
            .chain(self.links.iter().flat_map(|l| {
                let [a, b, c, d] = l.path;
                [a.x, a.y, b.x, b.y, c.x, c.y, d.x, d.y, l.stroke_width]
            }))
            .find(|v| !v.is_finite())
    }
}
