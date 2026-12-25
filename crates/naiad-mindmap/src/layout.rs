// Ported from @mermaid-js/diagram-mindmap 13.0.0-beta.5, `src/layout/prepare.ts`,
// `src/layout/metrics.ts` and `src/layout/layout.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Measures every node, builds the graph the layout engine gets and lays it out: with core's
//! two-sided `tree` engine by default, with the layered engine when `layout` asks for it.

use std::collections::HashMap;

use naiad_core::jsnum;
use naiad_core::layout::grid::set_placement_keys;
use naiad_core::layout::{
    Dir, GraphEngine, LayoutEdge, LayoutError, LayoutGraph, LayoutModel, LayoutNode, LayoutSpacing,
    Point, layout_tree, layout_with,
};
use naiad_core::preprocess::js_trim;
use naiad_core::text::{Font, LabelBox, LabelOptions, Measurer, layout_label_with};
use naiad_core::theme::Theme;

use crate::model::{MindmapModel, Shape};
use crate::outline::{Outline, bang_outline, cloud_outline, outline_box};

/// The layout engine a render uses.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Engine {
    /// Core's two-sided tree (the default, and its alias `cose-bilkent`).
    #[default]
    Tree,
    /// One of the engines any graph diagram may pick.
    Graph(GraphEngine),
}

/// One shape's metrics (v12's lengths).
struct ShapeMetrics {
    pad: Option<f64>,
    pad_scale: f64,
    grow: (f64, f64),
    themed: Option<(&'static str, &'static str)>,
    min_grow: Option<f64>,
    slant: Option<f64>,
}

const fn metrics(shape: Shape) -> ShapeMetrics {
    let m = ShapeMetrics {
        pad: None,
        pad_scale: 1.0,
        grow: (1.0, 1.0),
        themed: None,
        min_grow: None,
        slant: None,
    };
    match shape {
        Shape::Default => ShapeMetrics {
            grow: (4.0, 1.0),
            ..m
        },
        Shape::Rounded => ShapeMetrics {
            pad: Some(15.0),
            grow: (2.0, 2.0),
            ..m
        },
        Shape::Rect => ShapeMetrics {
            pad: Some(10.0),
            grow: (2.0, 2.0),
            themed: Some(("nodePaddingX", "nodePaddingY")),
            ..m
        },
        Shape::Circle => ShapeMetrics {
            grow: (0.0, 0.0),
            themed: Some(("circlePadding", "circlePadding")),
            ..m
        },
        Shape::Cloud => m,
        Shape::Bang => ShapeMetrics {
            grow: (5.0, 4.0),
            min_grow: Some(20.0),
            ..m
        },
        Shape::Hexagon => ShapeMetrics {
            pad_scale: 2.0,
            themed: Some(("hexagonPaddingX", "hexagonPaddingY")),
            slant: Some(4.0),
            ..m
        },
    }
}

/// The icon slot: its width and the least height of a node with one; the glyph square.
const ICON_SLOT: f64 = 50.0;
const ICON_MIN_HEIGHT: f64 = 60.0;
const ICON_GLYPH: f64 = 40.0;
/// Spacing between siblings (along y) and between ranks (along x).
const NODE_SPACING: f64 = 20.0;
const RANK_SPACING: f64 = 40.0;
/// The px builder's edge spacing.
const EDGE_SPACING: f64 = 20.0;
const MIN_WRAP: f64 = 1.0;
pub(crate) const FONT_WEIGHT: u16 = 400;
/// The weight of a `bold` root label (`MINDMAP_METRICS.boldFontWeight`).
const BOLD_FONT_WEIGHT: u16 = 700;
/// JavaScript `Number.MAX_SAFE_INTEGER`: wrap nowhere.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// A node's icon, shown as written.
#[derive(Debug, Clone, PartialEq)]
pub struct IconView {
    /// Its centre, from the frame's centre.
    pub at: Point,
    /// The slot it sits in.
    pub slot: f64,
    /// The glyph square.
    pub glyph: f64,
    /// The reference as written, laid out.
    pub text: LabelBox,
    /// The font size it is drawn at.
    pub size: f64,
}

/// A node's frame: the shape's box, centred `(dx, dy)` from the node's centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// Its centre's offset along x.
    pub dx: f64,
    /// Its centre's offset along y.
    pub dy: f64,
    /// Its width.
    pub width: f64,
    /// Its height.
    pub height: f64,
}

/// One measured node.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeView {
    /// The AST id: the layout's node id.
    pub id: String,
    /// The model index.
    pub index: usize,
    /// The shape drawn.
    pub shape: Shape,
    /// The label.
    pub label: LabelBox,
    /// The label's centre, from the frame's centre.
    pub label_at: Point,
    /// The icon.
    pub icon: Option<IconView>,
    /// The box the layout places.
    pub width: f64,
    /// The box the layout places.
    pub height: f64,
    /// The shape's frame.
    pub frame: Frame,
    /// A cloud's or a bang's outline.
    pub outline: Option<Outline>,
    /// A hexagon's point depth.
    pub point: Option<f64>,
}

/// One edge: parent to child.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeView {
    /// `edge:<child's AST id>`.
    pub id: String,
    /// The child's model index.
    pub child: usize,
}

/// A laid-out mindmap.
#[derive(Debug, Clone, PartialEq)]
pub struct MindmapLayout {
    /// The engine's result.
    pub laid: LayoutModel,
    /// The measured nodes, in model order.
    pub nodes: Vec<NodeView>,
    /// The edges, in child order.
    pub edges: Vec<EdgeView>,
}

struct Builder<'a> {
    theme: &'a Theme,
    measurer: &'a dyn Measurer,
    font: Font,
    /// The font the root's label is measured in: `mindmapRootFontWeight`.
    root_font: Font,
    wrap: f64,
    padding: f64,
    rounded: bool,
}

impl Builder<'_> {
    /// A shape's padding along an axis: the theme's padding variable where the shape has
    /// one, with the fixed or `mindmap.padding`-based padding it multiplies; else that.
    fn pad(&self, m: &ShapeMetrics, x: bool) -> f64 {
        let base = m.pad.unwrap_or(self.padding * m.pad_scale);
        match m.themed {
            None => base,
            Some((nx, ny)) => self.theme.padding(if x { nx } else { ny }, base),
        }
    }

    /// A hexagon's slant: the theme's `hexagonSlant` when above 0, else v12 classic's.
    fn slant(&self, m: &ShapeMetrics) -> Option<f64> {
        let s = m.slant?;
        let f = self.theme.number("hexagonSlant");
        Some(if f.is_finite() && f > 0.0 { f } else { s })
    }

    /// The `::icon()` reference as written, in the theme's font made smaller where it would
    /// not fit the glyph square.
    fn icon_text(&self, raw: &str) -> (LabelBox, f64) {
        let side = ICON_GLYPH;
        let text = js_trim(raw);
        let at = |size: f64| {
            let font = Font {
                size,
                ..self.font.clone()
            };
            layout_label_with(
                text,
                &font,
                MAX_SAFE_INTEGER,
                self.measurer,
                LabelOptions {
                    inline: Some(self.theme.inline()),
                    tags_only: true,
                    ..LabelOptions::default()
                },
            )
        };
        let full = at(self.font.size);
        let fit = jsnum::min(
            1.0,
            jsnum::min(
                side / jsnum::max(full.width, 1.0),
                side / jsnum::max(full.height, 1.0),
            ),
        );
        if fit >= 1.0 {
            return (full, self.font.size);
        }
        let size = self.font.size * fit;
        (at(size), size)
    }

    fn node_view(&self, model: &MindmapModel, index: usize) -> NodeView {
        let node = &model.nodes[index];
        // Markdown is read in a markdown string only (#1368): the parser marks one written in a
        // shape, and core's label handler finds one written as a whole node line.
        let source = self.theme.read_label(&node.label, node.markdown);
        let font = if node.section.is_none() {
            &self.root_font
        } else {
            &self.font
        };
        let label = layout_label_with(
            &source.text,
            font,
            self.wrap,
            self.measurer,
            LabelOptions {
                inline: Some(self.theme.inline()),
                keep_words: true,
                markup: source.markup,
                ..LabelOptions::default()
            },
        );
        let shape = if node.shape == Shape::Default && self.rounded {
            Shape::Rounded
        } else {
            node.shape
        };
        let m = metrics(shape);
        let icon = node.icon.as_ref().map(|i| self.icon_text(&i.text));
        let (width, height, arc_width, label_at, icon) = self.frame(shape, &m, &label, icon);
        let base = |width: f64, height: f64, frame: Frame| NodeView {
            id: node.ast.clone(),
            index,
            shape,
            label: label.clone(),
            label_at,
            icon: icon.clone(),
            width,
            height,
            frame,
            outline: None,
            point: None,
        };
        if matches!(shape, Shape::Cloud | Shape::Bang) {
            let outline = if shape == Shape::Cloud {
                cloud_outline(width, height)
            } else {
                bang_outline(width, height, arc_width)
            };
            let b = outline_box(&outline);
            let mut v = base(
                b.x1 - b.x0,
                b.y1 - b.y0,
                Frame {
                    dx: -(b.x0 + b.x1) / 2.0,
                    dy: -(b.y0 + b.y1) / 2.0,
                    width,
                    height,
                },
            );
            v.outline = Some(outline);
            return v;
        }
        let mut v = base(
            width,
            height,
            Frame {
                dx: 0.0,
                dy: 0.0,
                width,
                height,
            },
        );
        v.point = self.slant(&m).map(|s| height / s);
        v
    }

    /// The frame round a label, with the icon slot when there is one: width, height, the
    /// width a bang's arcs are sized from, the label's offset and the icon.
    fn frame(
        &self,
        shape: Shape,
        m: &ShapeMetrics,
        label: &LabelBox,
        icon: Option<(LabelBox, f64)>,
    ) -> (f64, f64, f64, Point, Option<IconView>) {
        let origin = Point { x: 0.0, y: 0.0 };
        let across = ICON_SLOT;
        let down = ICON_SLOT;
        if shape == Shape::Circle {
            let d = jsnum::hypot(label.width, label.height) + 2.0 * self.pad(m, true);
            let Some((text, size)) = icon else {
                return (d, d, d, origin, None);
            };
            // The icon row sits above the label; the two are centred together.
            return (
                d + across,
                d + down,
                d + across,
                Point {
                    x: 0.0,
                    y: down / 2.0,
                },
                Some(IconView {
                    at: Point {
                        x: 0.0,
                        y: -label.height / 2.0,
                    },
                    slot: down,
                    glyph: ICON_GLYPH,
                    text,
                    size,
                }),
            );
        }
        let mut width = label.width + m.grow.0 * self.pad(m, true);
        let mut height = label.height + m.grow.1 * self.pad(m, false);
        let unclamped = width;
        if let Some(g) = m.min_grow {
            width = jsnum::max(width, label.width + g);
            height = jsnum::max(height, label.height + g);
        }
        if let Some(s) = self.slant(m) {
            width += (2.0 * height) / s;
        }
        let Some((text, size)) = icon else {
            return (width, height, unclamped, origin, None);
        };
        // The icon sits left of the label; the two are centred together.
        (
            width + across,
            jsnum::max(height, ICON_MIN_HEIGHT),
            unclamped + across,
            Point {
                x: across / 2.0,
                y: 0.0,
            },
            Some(IconView {
                at: Point {
                    x: -label.width / 2.0,
                    y: 0.0,
                },
                slot: across,
                glyph: ICON_GLYPH,
                text,
                size,
            }),
        )
    }
}

/// The weight the root's label is measured and drawn at: the theme's `mindmapRootFontWeight`
/// (`bold` is 700), or the other labels' normal weight where the theme gives none (`rootFontWeight`).
pub fn root_font_weight(theme: &Theme) -> u16 {
    let value = theme.value("mindmapRootFontWeight");
    if value == "bold" {
        return BOLD_FONT_WEIGHT;
    }
    // A `weight` variable also takes the two keywords; JavaScript's `Number` reads the rest.
    match value.trim().parse::<f64>() {
        Ok(n) if n.is_finite() && n > 0.0 => n as u16,
        _ => FONT_WEIGHT,
    }
}

/// Measures the model, builds its graph and lays it out with `engine`.
///
/// # Errors
///
/// The engine's error, when the graph has a length it cannot use (a padding past a double).
pub fn layout_mindmap(
    model: &MindmapModel,
    padding: f64,
    max_width: f64,
    engine: &Engine,
    theme: &Theme,
    measurer: &dyn Measurer,
) -> Result<MindmapLayout, LayoutError> {
    let font = Font {
        family: theme.value("fontFamily"),
        size: theme.number("fontSize"),
        weight: FONT_WEIGHT,
    };
    let b = Builder {
        theme,
        measurer,
        root_font: Font {
            weight: root_font_weight(theme),
            ..font.clone()
        },
        font,
        wrap: jsnum::max(max_width, MIN_WRAP),
        padding,
        rounded: theme.value("mindmapRoundedNodes") == "true",
    };
    let nodes: Vec<NodeView> = (0..model.nodes.len())
        .map(|i| b.node_view(model, i))
        .collect();
    let mut edges = Vec::new();
    let mut graph_edges = Vec::new();
    for (i, n) in model.nodes.iter().enumerate() {
        let Some(p) = n.parent else { continue };
        let source = nodes[p].id.clone();
        let target = nodes[i].id.clone();
        let id = format!("edge:{target}");
        graph_edges.push(LayoutEdge {
            id: id.clone(),
            source,
            target,
            min_len: 1.0,
            ..LayoutEdge::default()
        });
        edges.push(EdgeView { id, child: i });
    }
    let mut graph = LayoutGraph {
        // v12 handed its engines `TB`; `tree` takes no direction.
        direction: Dir::TB,
        nodes: nodes
            .iter()
            .map(|v| LayoutNode {
                id: v.id.clone(),
                width: v.width,
                height: v.height,
                shape: Some(v.shape.as_str().into()),
                ..LayoutNode::default()
            })
            .collect(),
        edges: graph_edges,
        spacing: LayoutSpacing {
            node: NODE_SPACING,
            rank: RANK_SPACING,
            edge: EDGE_SPACING,
        },
        // v12's margin round the drawing is `mindmap.padding`.
        diagram_padding: Some(padding),
        ..LayoutGraph::default()
    };
    let laid = match engine {
        Engine::Tree => layout_tree(&graph)?,
        Engine::Graph(engine) => {
            // `grid.placements` names nodes as written; a repeated id takes its entries in order.
            let ids: HashMap<&str, &str> = model
                .nodes
                .iter()
                .rev()
                .map(|n| (n.ast.as_str(), n.id.as_str()))
                .collect();
            set_placement_keys(&mut graph, engine, |id| {
                ids.get(id).map(|&id| id.to_owned())
            });
            layout_with(engine, &graph)?
        }
    };
    Ok(MindmapLayout { laid, nodes, edges })
}
