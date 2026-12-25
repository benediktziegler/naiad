// Ported from @mermaid-js/diagram-architecture 13.0.0-beta.5, `src/layout/metrics.ts`,
// `src/layout/prepare.ts` and `src/layout/layout.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! ArchitectureModel → LayoutGraph: measures every label first in the font it is drawn in,
//! sizes services, junctions and groups as v12 drew them, and hands the engine (`compass`
//! unless `layout` names another) the sides, `{group}` flags and `align` hints.
//!
//! - A service is its `iconSize` icon with its label beneath, wrapped at `iconSize × 1.5`: as
//!   wide as the wider of the two, `iconSize` + the label's height high, and its `left`/`right`
//!   ends meet the icon's centre line (`anchorY`).
//! - A junction is v12's invisible `iconSize` square, with no label.
//! - A group has `padding` on every side and a title band: its icon, then 4 px and its label.
//! - An edge names both its sides, its `{group}` ends (`border`) and its label's size; the
//!   label is measured unwrapped, since v12 wrapped it to the drawn edge (the renderer places
//!   it).
//! - Every `align` statement is one `align` hint, in source order.

use naiad_core::layout::units::PX_PROFILE;
use naiad_core::layout::{
    AlignAxis, AlignHint, Dir, EdgeBorder, EdgeSides, GraphEngine, LayoutEdge, LayoutError,
    LayoutGraph, LayoutGroup, LayoutModel, LayoutNode, LayoutSpacing, Padding, Side as LSide, Size,
};
use naiad_core::preprocess::js_trim;
use naiad_core::text::{
    Font, LabelBox, LabelOptions, LabelSource, Measurer, layout_label_with, read_label,
};
use naiad_core::theme::Theme;

use crate::model::{AlignDirection, ArchitectureModel, Side};

/// v12's constants: the ratios and offsets `svgDraw.ts` applies to `iconSize` and `padding`.
pub struct Metrics {
    /// An arrowhead is `iconSize / arrow_divisor`.
    pub arrow_divisor: f64,
    /// A service label wraps at `iconSize × label_width_ratio`.
    pub label_width_ratio: f64,
    /// A group's icon is `padding × group_icon_ratio` square.
    pub group_icon_ratio: f64,
    /// A group's label starts this far after its icon, or after its corner.
    pub group_label_gap: f64,
    /// A group border's `stroke-dasharray`.
    pub group_dash: f64,
    /// The weight labels are measured and drawn at.
    pub font_weight: u16,
    /// How far an arrowhead's tip runs past the edge's end, into the node.
    pub arrow_tip: f64,
    /// The corner radius of a service drawn with neither icon nor text.
    pub service_corner: f64,
    /// A text icon's margin inside its square.
    pub icon_text_margin: f64,
    /// A label beside a vertical edge wraps at the edge's length over this.
    pub vertical_label_wrap: f64,
    /// A label beside a vertical edge is turned this many degrees.
    pub vertical_label_turn: f64,
    /// A label in a bend is turned this many degrees, signed by the bend.
    pub bend_label_turn: f64,
}

/// The architecture metrics table.
pub const METRICS: Metrics = Metrics {
    arrow_divisor: 6.0,
    label_width_ratio: 1.5,
    group_icon_ratio: 0.75,
    group_label_gap: 4.0,
    group_dash: 8.0,
    font_weight: 400,
    arrow_tip: 2.0,
    service_corner: 5.0,
    icon_text_margin: 1.0,
    vertical_label_wrap: 1.5,
    vertical_label_turn: -90.0,
    bend_label_turn: 45.0,
};

/// The lengths v12 drew with for an `iconSize` and a `padding` (px).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sizes {
    /// A service's icon and a junction's box.
    pub icon_size: f64,
    /// Room inside a group's border and round the drawing.
    pub padding: f64,
    /// An arrowhead's size.
    pub arrow: f64,
    /// The width a service label wraps at.
    pub label_width: f64,
    /// Where a service's side ends meet it, down from its top.
    pub anchor_y: f64,
    /// The gap between a service's icon and its label (v12 hung the label from the theme's
    /// font, D762).
    pub label_gap: f64,
    /// Where a service's label hangs from, in the service's frame.
    pub label_at: (f64, f64),
    /// A group's icon size.
    pub group_icon: f64,
    /// The gap between a group's icon and its label.
    pub group_label_gap: f64,
    /// A group border's dash.
    pub group_dash: f64,
    /// How far an arrowhead's tip runs into the node.
    pub arrow_tip: f64,
    /// The corner radius of a service with neither icon nor text.
    pub service_corner: f64,
    /// A text icon's margin.
    pub icon_text_margin: f64,
}

/// `architectureSizes`: the lengths v12 drew with for labels of `font_size` px whose lines are
/// `line_height` px, an `iconSize` and a `padding` (px).
pub fn sizes(font_size: f64, line_height: f64, icon_size: f64, padding: f64) -> Sizes {
    let m = &METRICS;
    let label_gap = font_size - line_height / 2.0;
    Sizes {
        label_gap,
        icon_size,
        padding,
        arrow: icon_size / m.arrow_divisor,
        label_width: icon_size * m.label_width_ratio,
        anchor_y: icon_size / 2.0,
        label_at: (icon_size / 2.0, icon_size + label_gap),
        group_icon: padding * m.group_icon_ratio,
        group_label_gap: m.group_label_gap,
        group_dash: m.group_dash,
        arrow_tip: m.arrow_tip,
        service_corner: naiad_core::jsnum::min(m.service_corner, icon_size / 2.0),
        icon_text_margin: m.icon_text_margin,
    }
}

/// A label or text icon as the model holds it, read by core's label handler (#1368,
/// `label.ts`). The model holds a markdown string as v12's DB held it, in its backticks
/// without the quotes, and the parser marks it: the backticks are taken off here. Bare
/// backticks are not marked, so they are drawn as written.
pub fn read_architecture_label(text: &str, markdown: bool, theme: &Theme) -> LabelSource {
    let text = if markdown {
        text.get(1..text.len().saturating_sub(1)).unwrap_or("")
    } else {
        text
    };
    read_label(text, markdown, theme.markdown_always_on(), theme.inline())
}

/// Whether a node is a service or a junction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// A service.
    Service,
    /// A junction.
    Junction,
}

/// A service or junction as measured.
#[derive(Debug, Clone)]
pub struct NodeView {
    /// Its id.
    pub id: String,
    /// Service or junction.
    pub kind: NodeKind,
    /// Its index in the model's services or junctions.
    pub index: usize,
    /// A service's label.
    pub label: Option<LabelBox>,
}

/// A group as measured.
#[derive(Debug, Clone)]
pub struct GroupView {
    /// Its id.
    pub id: String,
    /// Its index in the model's groups.
    pub index: usize,
    /// Its label.
    pub label: Option<LabelBox>,
    /// Its title band, when it has an icon or a label.
    pub title: Option<Size>,
}

/// An edge as measured.
#[derive(Debug, Clone)]
pub struct EdgeView {
    /// Its id (the AST id).
    pub id: String,
    /// Its index in the model's edges.
    pub index: usize,
    /// Its label, unwrapped.
    pub label: Option<LabelBox>,
}

/// A laid-out architecture diagram.
#[derive(Debug, Clone)]
pub struct ArchitectureLayout {
    /// The engine's output.
    pub laid: LayoutModel,
    /// The lengths it was drawn with.
    pub sizes: Sizes,
    /// The labels' font.
    pub font: Font,
    /// Services, then junctions.
    pub nodes: Vec<NodeView>,
    /// Groups.
    pub groups: Vec<GroupView>,
    /// Edges.
    pub edges: Vec<EdgeView>,
}

fn side(s: Side) -> LSide {
    match s {
        Side::Left => LSide::Left,
        Side::Right => LSide::Right,
        Side::Top => LSide::Top,
        Side::Bottom => LSide::Bottom,
    }
}

/// A group's title band: its icon, then the label `group_label_gap` past the icon or past the
/// corner, as high as the taller; absent with neither.
fn title_of(icon: bool, label: Option<&LabelBox>, sizes: &Sizes) -> Option<Size> {
    if !icon && label.is_none() {
        return None;
    }
    let w = if icon { sizes.group_icon } else { 0.0 };
    Some(Size {
        width: w + label.map_or(0.0, |l| sizes.group_label_gap + l.width),
        height: naiad_core::jsnum::max(w, label.map_or(0.0, |l| l.height)),
    })
}

/// An edge between a right and a left side, with a label.
fn level(e: &LayoutEdge) -> bool {
    e.label.is_some()
        && matches!(
            (e.sides.source, e.sides.target),
            (Some(LSide::Right), Some(LSide::Left)) | (Some(LSide::Left), Some(LSide::Right))
        )
}

/// The graph laid out. Outside a flow engine, a level edge's label first takes no room: where
/// every such edge then runs straight the labels sit on them; else only those that ran straight
/// leave their room out.
fn laid_out(engine: &GraphEngine, graph: LayoutGraph) -> Result<LayoutModel, LayoutError> {
    // `layered` and `grid` read no side: the lines are drawn again from theirs on its model (D503, D718).
    if matches!(engine, GraphEngine::Layered | GraphEngine::Grid(_)) {
        let model = naiad_core::layout::layout_with(engine, &graph)?;
        return Ok(naiad_core::layout::sides::honour_sides(&graph, model));
    }
    if !graph.edges.iter().any(level) {
        return naiad_core::layout::layout_with(engine, &graph);
    }
    let mut bare = graph.clone();
    for e in &mut bare.edges {
        if level(e) {
            e.label = None;
        }
    }
    let trial = naiad_core::layout::layout_with(engine, &bare)?;
    let by_id: std::collections::HashMap<&str, &_> = trial
        .edges
        .iter()
        .rev()
        .map(|t| (t.id.as_str(), t))
        .collect();
    let straight = |k: usize| {
        by_id
            .get(graph.edges[k].id.as_str())
            .is_some_and(|t| t.points.len() == 2 && (t.points[0].y - t.points[1].y).abs() < 0.5)
    };
    if (0..graph.edges.len()).all(|k| !level(&graph.edges[k]) || straight(k)) {
        return Ok(trial);
    }
    let mut some = graph.clone();
    for (k, e) in some.edges.iter_mut().enumerate() {
        if level(&graph.edges[k]) && straight(k) {
            e.label = None;
        }
    }
    naiad_core::layout::layout_with(engine, &some)
}

/// Measures `model` and lays it out with `engine`.
///
/// # Errors
///
/// The engine's error, when the graph has a length it cannot use.
pub fn layout_architecture(
    model: &ArchitectureModel,
    icon_size: f64,
    padding: f64,
    engine: &GraphEngine,
    theme: &Theme,
    measurer: &dyn Measurer,
) -> Result<ArchitectureLayout, LayoutError> {
    // v12 drew every label in the global font (`architecture.fontSize` is ignored).
    let font = Font {
        family: theme.value("fontFamily"),
        size: theme.number("fontSize"),
        weight: METRICS.font_weight,
    };
    let sizes = sizes(
        font.size,
        measurer.metrics(&font).line_height,
        icon_size,
        padding,
    );
    // Read by core's label handler (#1368): a markdown string as markdown, any other label
    // plain unless `markdownAlwaysOn` is set (a break with v12, whose `createText` read markdown
    // in every label).
    let measure = |text: Option<&String>, markdown: bool, max_width: f64| -> Option<LabelBox> {
        let text = text?;
        if js_trim(text).is_empty() {
            return None;
        }
        let source = read_architecture_label(text, markdown, theme);
        Some(layout_label_with(
            &source.text,
            &font,
            max_width,
            measurer,
            LabelOptions {
                inline: Some(theme.inline()),
                markup: source.markup,
                ..LabelOptions::default()
            },
        ))
    };
    let mut nodes = Vec::new();
    let mut layout_nodes = Vec::new();
    for (index, s) in model.services.iter().enumerate() {
        let label = measure(s.title.as_ref(), s.title_markdown, sizes.label_width);
        let width = naiad_core::jsnum::max(icon_size, label.as_ref().map_or(0.0, |l| l.width));
        let height = icon_size + label.as_ref().map_or(0.0, |l| sizes.label_gap + l.height);
        nodes.push(NodeView {
            id: s.id.clone(),
            kind: NodeKind::Service,
            index,
            label,
        });
        layout_nodes.push(LayoutNode {
            id: s.id.clone(),
            width,
            height,
            anchor_y: Some(sizes.anchor_y),
            parent: s.parent.clone(),
            ..LayoutNode::default()
        });
    }
    for (index, j) in model.junctions.iter().enumerate() {
        nodes.push(NodeView {
            id: j.id.clone(),
            kind: NodeKind::Junction,
            index,
            label: None,
        });
        layout_nodes.push(LayoutNode {
            id: j.id.clone(),
            width: icon_size,
            height: icon_size,
            anchor_y: Some(sizes.anchor_y),
            parent: j.parent.clone(),
            ..LayoutNode::default()
        });
    }
    let mut groups = Vec::new();
    let mut layout_groups = Vec::new();
    for (index, g) in model.groups.iter().enumerate() {
        let label = measure(g.title.as_ref(), g.title_markdown, f64::INFINITY);
        let title = title_of(g.icon.is_some(), label.as_ref(), &sizes);
        groups.push(GroupView {
            id: g.id.clone(),
            index,
            label,
            title,
        });
        layout_groups.push(LayoutGroup {
            id: g.id.clone(),
            parent: g.parent.clone(),
            padding: Padding {
                top: padding,
                right: padding,
                bottom: padding,
                left: padding,
            },
            title,
            ..LayoutGroup::default()
        });
    }
    let mut edges = Vec::new();
    let mut layout_edges = Vec::new();
    for (index, e) in model.edges.iter().enumerate() {
        let label = measure(e.title.as_ref(), e.title_markdown, f64::INFINITY);
        layout_edges.push(LayoutEdge {
            id: e.ast_id.clone(),
            source: e.lhs_id.clone(),
            target: e.rhs_id.clone(),
            min_len: 1.0,
            sides: EdgeSides {
                source: Some(side(e.lhs_dir)),
                target: Some(side(e.rhs_dir)),
            },
            // `lhs_group`/`rhs_group` are already false on an end in no group.
            border: EdgeBorder {
                source: e.lhs_group,
                target: e.rhs_group,
            },
            label: label.as_ref().map(|l| Size {
                width: l.width,
                height: l.height,
            }),
            ..LayoutEdge::default()
        });
        edges.push(EdgeView {
            id: e.ast_id.clone(),
            index,
            label,
        });
    }
    let align = model
        .alignments
        .iter()
        .map(|a| AlignHint {
            axis: match a.direction {
                AlignDirection::Row => AlignAxis::Row,
                AlignDirection::Column => AlignAxis::Column,
            },
            members: a.members.clone(),
        })
        .collect();
    let spacing = PX_PROFILE.builder.spacing;
    let graph = LayoutGraph {
        // Every edge names both sides, so `direction` decides nothing.
        direction: Dir::TB,
        nodes: layout_nodes,
        edges: layout_edges,
        groups: layout_groups,
        // `compass` reads no spacing; other engines get core's defaults.
        spacing: LayoutSpacing {
            node: spacing.node,
            rank: spacing.rank,
            edge: spacing.edge,
        },
        // v12's margin round the drawing is `padding`.
        diagram_padding: Some(padding),
        align,
        ..LayoutGraph::default()
    };
    let laid = laid_out(engine, graph)?;
    Ok(ArchitectureLayout {
        laid,
        sizes,
        font,
        nodes,
        groups,
        edges,
    })
}
