// Ported from @mermaid-js/diagram-agentflow 13.0.0-beta.4, `src/layout/prepare.ts`, a copy of
// @mermaid-js/diagram-flowchart's builder, which upstream bases on Pele
// (https://github.com/obsidianmd/pele) @ 3a2f075.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).

//! Measures the model and builds the graph the layout engine gets.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use naiad_core::Diagnostic;
use naiad_core::layout::grid::LayoutPlacement;
use naiad_core::layout::units::{UnitProfile, from_px};
use naiad_core::layout::{
    Dir, EdgeRouting, LayoutEdge, LayoutGraph, LayoutGroup, LayoutNode, LayoutSpacing, Padding,
    Size as LSize, TitlePosition,
};
use naiad_core::shared::pin::pinned_centre;
use naiad_core::svg::{CheckedStyle, check_style};
use naiad_core::text::{
    Font, Inline, LabelBox, LabelOptions, Measurer, Style, font_size_px, layout_label_with,
    read_label,
};
use naiad_core::theme::Theme;

use super::shapes::{Pads, Xy, shape_size, shape_span};

/// Where a frame's title sits, read as `groupTitlePosition` of the agentflow section.
const AGENTFLOW_TITLES: Rule = Rule {
    ty: "agentflow",
    bottom: false,
    own: false,
};
use crate::config::{AgentflowConfig, Lengths, defaults};
use crate::model::{AgentflowModel, Edge, Flow, LabelType, Vertex};
use naiad_core::shared::config::group_title_position::{GroupTitles, Rule};
use naiad_core::shared::route::{Curve, CurveReporter, CurveResolver, curve_routing};

/// The curve an agentflow edge is drawn with when no `linkStyle`, `agentflow.curve` or `curve`
/// sets one.
const AGENTFLOW_CURVE: Curve = Curve::Rounded;

/// The smallest `hexagonSlant` drawn.
const MIN_SLANT: f64 = 1.0;

/// One drawn vertex, or a collapsed flow's card, measured.
#[allow(missing_docs)]
pub struct View<'a> {
    pub id: String,
    pub ast: String,
    pub shape: String,
    pub label: LabelBox,
    pub w: f64,
    pub h: f64,
    pub dy: f64,
    pub style: Rc<CheckedStyle>,
    pub classes: Vec<String>,
    pub parent: Option<String>,
    pub vertex: Option<&'a Vertex>,
    pub flow: Option<&'a Flow>,
}

/// One expanded flow: a frame.
#[allow(missing_docs)]
pub struct GroupView<'a> {
    pub id: String,
    pub ast: String,
    pub flow: &'a Flow,
    pub label: LabelBox,
    pub style: Rc<CheckedStyle>,
    pub classes: Vec<String>,
    pub depth: usize,
    pub parent: Option<String>,
}

/// One drawn edge.
#[allow(missing_docs)]
pub struct EdgeView<'a> {
    pub edge: &'a Edge,
    pub id: String,
    pub source: String,
    pub target: String,
    pub label: LabelBox,
    pub style: Rc<CheckedStyle>,
    pub start: &'static str,
    pub end: &'static str,
    pub curve: Curve,
}

/// The measured model and the graph for the layout engine.
pub struct Prepared<'a> {
    /// The graph handed to the layout engine.
    pub graph: LayoutGraph,
    /// Frames, outermost first.
    pub groups: Vec<GroupView<'a>>,
    /// Vertices and collapsed flows.
    pub nodes: Vec<View<'a>>,
    /// Edges, in model order.
    pub edges: Vec<EdgeView<'a>>,
    /// The theme's paddings, in px.
    pub pads: Pads,
    /// `flowchart.subGraphTitleMargin`'s top and bottom.
    pub title_margin: (f64, f64),
    /// `agentflow.titleTopMargin`.
    pub title_top_margin: f64,
}

impl Prepared<'_> {
    /// The node view of `id`.
    pub fn view(&self, id: &str) -> Option<&View<'_>> {
        self.nodes.iter().find(|v| v.id == id)
    }
}

/// The direction a model direction is drawn in: `TD` is `TB`; anything else is none.
pub fn layout_dir(d: Option<&str>) -> Option<Dir> {
    Some(match d? {
        "TB" | "TD" => Dir::TB,
        "BT" => Dir::BT,
        "LR" => Dir::LR,
        "RL" => Dir::RL,
        _ => return None,
    })
}

fn sideways(d: Dir) -> bool {
    matches!(d, Dir::LR | Dir::RL)
}

/// v12 `destructEdgeType`: an open link has no head; a cross or point head at the end.
fn arrows(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "arrow_open" => ("none", "none"),
        "arrow_cross" => ("none", "arrow_cross"),
        _ => ("none", "arrow_point"),
    }
}

/// The bold and italic bits a checked style's text declarations ask for.
pub fn emphasis_bits(style: &CheckedStyle) -> Style {
    let t = &style.text;
    let weight = t.str("font-weight");
    let bold = matches!(weight, Some("bold" | "bolder"))
        || weight.is_some_and(|w| naiad_core::jsnum::parse_number(w) >= 600.0);
    let mut bits = 0u8;
    if bold {
        bits |= Style::BOLD.0;
    }
    if t.str("font-style") == Some("italic") {
        bits |= Style::ITALIC.0;
    }
    Style(bits)
}

fn text_style(style: &CheckedStyle, font: &Font) -> (Font, Style) {
    let bits = emphasis_bits(style);
    let size = style
        .text
        .str("font-size")
        .and_then(|s| font_size_px(s, font.size));
    let f = match size {
        Some(s) if s > 0.0 && s < 1000.0 => Font {
            size: s,
            ..font.clone()
        },
        _ => font.clone(),
    };
    (f, bits)
}

struct Measure<'m> {
    font: Font,
    pads: Pads,
    wrap: f64,
    min_width: f64,
    edge_wrap: f64,
    /// Laying out in character cells (text output).
    cells: bool,
    units: UnitProfile,
    measurer: &'m dyn Measurer,
    inline: &'m Inline,
    /// The resolved `markdownAlwaysOn`, for the label rule.
    markdown_always_on: bool,
    styles: HashMap<String, Rc<CheckedStyle>>,
    class_defs: HashMap<String, Vec<String>>,
}

impl Measure<'_> {
    /// Read by core's label handler (#1368, #1396), which gives the render its one warning for
    /// markdown outside a markdown string. v12's HTML labels kept a long word whole (#649); in
    /// cells it is split to fit.
    fn label(&self, text: &str, markdown: bool, f: &Font, max: f64, bits: Style) -> LabelBox {
        let source = read_label(text, markdown, self.markdown_always_on, self.inline);
        layout_label_with(
            &source.text,
            f,
            max,
            self.measurer,
            LabelOptions {
                inline: Some(self.inline),
                markup: source.markup,
                style: bits,
                keep_words: !self.cells,
                ..Default::default()
            },
        )
    }

    /// The checked style of class names plus own declarations, one per distinct list.
    fn style_of(
        &mut self,
        classes: &[String],
        own: &[String],
        warnings: &mut Vec<Diagnostic>,
    ) -> Rc<CheckedStyle> {
        let mut decls: Vec<String> = Vec::new();
        for name in classes {
            if let Some(list) = self.class_defs.get(name) {
                for s in list {
                    decls.push(naiad_core::preprocess::js_trim(s).to_owned());
                }
            }
        }
        for s in own {
            decls.push(naiad_core::preprocess::js_trim(s).to_owned());
        }
        let key = decls.join(";");
        if let Some(s) = self.styles.get(&key) {
            return s.clone();
        }
        let mut found = Vec::new();
        // The labels measured so far warn first.
        warnings.extend(self.inline.take());
        let style = Rc::new(check_style(&decls, &mut found));
        warnings.append(&mut found);
        self.styles.insert(key, style.clone());
        style
    }
}

fn pads_of(theme: &Theme, pad: f64) -> Pads {
    let pad_of = |name: &str| theme.padding(name, pad);
    let xy = |shape: &str| Xy {
        x: pad_of(&format!("{shape}PaddingX")),
        y: pad_of(&format!("{shape}PaddingY")),
    };
    Pads {
        node: xy("node"),
        r: theme.number("radius"),
        pad,
        diamond_r: theme.number("diamondRadius"),
        hexagon: xy("hexagon"),
        hexagon_slant: naiad_core::jsnum::max(theme.number("hexagonSlant"), MIN_SLANT),
        subroutine: xy("subroutine"),
        lean: xy("lean"),
    }
}

/// The config's lengths, read once each.
struct Readers {
    agentflow: Lengths,
    margin: Lengths,
}

/// Measures the model and builds the layout graph, in the lengths of the unit profile.
pub fn prepare<'a>(
    model: &'a AgentflowModel,
    config: &AgentflowConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    units: &UnitProfile,
    warnings: &mut Vec<Diagnostic>,
) -> Prepared<'a> {
    let units = *units;
    let section = &config.section;
    let mut r = Readers {
        agentflow: Lengths::new("agentflow"),
        margin: Lengths::new("flowchart.subGraphTitleMargin"),
    };
    let mut flowchart = Lengths::new("flowchart");
    let font = Font {
        family: theme.value("fontFamily"),
        size: theme.number("fontSize"),
        weight: 400,
    };
    let pad = flowchart.get(
        "padding",
        config.padding.as_ref(),
        defaults::PADDING,
        warnings,
    );
    let wrapping = r.agentflow.get(
        "wrappingWidth",
        section.wrapping_width.as_ref(),
        defaults::WRAPPING_WIDTH,
        warnings,
    );
    let wrap = match from_px(&units, wrapping, true, 0.0) {
        w if w == 0.0 || w.is_nan() => units.builder.wrap_width,
        w => w,
    };
    let min_node = r.agentflow.get(
        "minNodeWidth",
        section.min_node_width.as_ref(),
        defaults::MIN_NODE_WIDTH,
        warnings,
    );
    // A class's declarations as written: its text styles are drawn from the same ones.
    let class_defs: HashMap<String, Vec<String>> = model
        .classes
        .iter()
        .map(|c| (c.id.clone(), c.styles.clone()))
        .collect();
    let mut m = Measure {
        font,
        pads: pads_of(theme, pad),
        wrap,
        min_width: from_px(&units, min_node, true, 0.0),
        edge_wrap: units.builder.edge_wrap,
        // This is the only place the builder looks at which profile it has.
        cells: units.grid.is_some(),
        units,
        measurer,
        inline: theme.inline(),
        markdown_always_on: theme.markdown_always_on(),
        styles: HashMap::new(),
        class_defs,
    };
    // `linkStyle default interpolate`, then `agentflow.curve`, then the root `curve`: not
    // `flowchart.curve`.
    let mut curves = CurveResolver::new(theme.curve(), AGENTFLOW_CURVE);
    let curve = curves.curve(&[model.default_interpolate.as_deref(), config.curve_name()]);
    let mut reporter = std::mem::take(&mut curves.reporter);
    warnings.append(&mut reporter.warnings);
    let mut curves = reporter;
    let root_dir = layout_dir(Some(&model.direction)).unwrap_or(Dir::TB);
    let (groups, nodes, flow_dir) = node_views(model, root_dir, &mut m, warnings);
    let edges = edge_views(
        model,
        &groups,
        &nodes,
        &mut m,
        (curve, &mut curves),
        warnings,
    );
    // The labels' inline spans warn before the title margins are read.
    warnings.extend(m.inline.take());
    let top = r.margin.get(
        "top",
        config.title_margin_side("top").as_ref(),
        0.0,
        warnings,
    );
    let bottom = r.margin.get(
        "bottom",
        config.title_margin_side("bottom").as_ref(),
        0.0,
        warnings,
    );
    let graph = layout_graph(
        root_dir,
        &groups,
        &nodes,
        &edges,
        &flow_dir,
        (top, bottom),
        curve,
        &m,
        config,
        &mut r,
        warnings,
    );
    // Read only for a title, so an unused bad value raises no warning.
    let title_top_margin = if model
        .title
        .as_deref()
        .is_some_and(|t| !naiad_core::preprocess::js_trim(t).is_empty())
    {
        r.agentflow.get(
            "titleTopMargin",
            section.title_top_margin.as_ref(),
            defaults::TITLE_TOP_MARGIN,
            warnings,
        )
    } else {
        defaults::TITLE_TOP_MARGIN
    };
    Prepared {
        graph,
        groups,
        nodes,
        edges,
        pads: m.pads,
        title_margin: (top, bottom),
        title_top_margin,
    }
}

/// Each frame's direction, its own or its parent's (the root's above the top).
struct FlowDirs {
    dirs: HashMap<String, Dir>,
    root: Dir,
}

impl FlowDirs {
    fn of(&self, id: Option<&str>) -> Dir {
        id.and_then(|id| self.dirs.get(id))
            .copied()
            .unwrap_or(self.root)
    }
}

type NodeViews<'a> = (Vec<GroupView<'a>>, Vec<View<'a>>, FlowDirs);

fn node_views<'a>(
    model: &'a AgentflowModel,
    root_dir: Dir,
    m: &mut Measure<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> NodeViews<'a> {
    let empty = m.label("", false, &m.font.clone(), 0.0, Style::NONE);
    let mut nodes: Vec<View<'a>> = Vec::new();
    let mut groups: Vec<GroupView<'a>> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut group_at: HashMap<&str, usize> = HashMap::new();
    // v12 drew a hidden flow nowhere; a collapsed one as a card, the rest as frames.
    for flow in &model.flows {
        if flow.collapsed_into.is_some() {
            continue;
        }
        let style = m.style_of(&flow.classes, &flow.styles, warnings);
        if flow.collapsed {
            seen.insert(&flow.id);
            nodes.push(View {
                id: flow.id.clone(),
                ast: flow.ast.clone(),
                shape: "collapsedGroup".into(),
                label: empty.clone(),
                w: 0.0,
                h: 0.0,
                dy: 0.0,
                style,
                classes: flow.classes.clone(),
                parent: None,
                vertex: None,
                flow: Some(flow),
            });
        } else {
            let view = GroupView {
                id: flow.id.clone(),
                ast: flow.ast.clone(),
                flow,
                label: empty.clone(),
                style,
                classes: flow.classes.clone(),
                depth: 0,
                parent: None,
            };
            match group_at.get(flow.id.as_str()) {
                Some(&i) => groups[i] = view,
                None => {
                    group_at.insert(&flow.id, groups.len());
                    groups.push(view);
                }
            }
        }
    }
    for v in &model.vertices {
        if v.collapsed_into.is_some()
            || seen.contains(v.id.as_str())
            || group_at.contains_key(v.id.as_str())
        {
            continue;
        }
        let mut classes = vec!["default".to_owned(), "node".to_owned()];
        classes.extend(v.classes.iter().cloned());
        let style = m.style_of(&classes, &v.styles, warnings);
        seen.insert(&v.id);
        nodes.push(View {
            id: v.id.clone(),
            ast: v.ast.clone(),
            shape: v.shape.clone(),
            label: empty.clone(),
            w: 0.0,
            h: 0.0,
            dy: 0.0,
            style,
            classes: v.classes.clone(),
            parent: None,
            vertex: Some(v),
            flow: None,
        });
    }
    // A parent is a frame; the model's nesting has no cycle, so the walks end.
    let parent_of = |p: Option<&String>| p.filter(|p| group_at.contains_key(p.as_str())).cloned();
    for view in &mut nodes {
        let p = view
            .flow
            .and_then(|f| f.parent.as_ref())
            .or_else(|| view.vertex.and_then(|v| v.parent.as_ref()));
        view.parent = parent_of(p);
    }
    for g in &mut groups {
        g.parent = parent_of(g.flow.parent.as_ref());
    }
    // Each frame's direction and depth: its own, else from its parent's; memoised, and without
    // recursion. A chain longer than the frames (none after the containment cut) stops.
    let mut dirs: HashMap<String, Dir> = HashMap::new();
    let mut depths: HashMap<String, usize> = HashMap::new();
    for i in 0..groups.len() {
        let mut chain: Vec<usize> = Vec::new();
        let mut above = (root_dir, 0usize);
        let mut at = Some(groups[i].id.clone());
        while let Some(id) = at {
            if let (Some(&d), Some(&n)) = (dirs.get(&id), depths.get(&id)) {
                above = (d, n);
                break;
            }
            let Some(&gi) = group_at.get(id.as_str()) else {
                break;
            };
            if chain.len() > groups.len() {
                break;
            }
            chain.push(gi);
            at = groups[gi].parent.clone();
        }
        for &gi in chain.iter().rev() {
            let g = &groups[gi];
            above = (
                layout_dir(g.flow.dir.as_deref()).unwrap_or(above.0),
                above.1 + 1,
            );
            dirs.insert(g.id.clone(), above.0);
            depths.insert(g.id.clone(), above.1);
        }
    }
    for view in &mut nodes {
        measure_node(view, m);
    }
    for g in &mut groups {
        g.depth = depths.get(&g.id).copied().unwrap_or(1).saturating_sub(1);
        let (f, bits) = text_style(&g.style, &m.font);
        g.label = m.label(
            &g.flow.title,
            g.flow.label_type == LabelType::Markdown,
            &f,
            f64::INFINITY,
            bits,
        );
    }
    // Stable, as JavaScript's sort.
    groups.sort_by_key(|g| g.depth);
    (
        groups,
        nodes,
        FlowDirs {
            dirs,
            root: root_dir,
        },
    )
}

fn measure_node(view: &mut View<'_>, m: &Measure<'_>) {
    let (f, bits) = text_style(&view.style, &m.font);
    let (text, label_type) = match (view.vertex, view.flow) {
        (Some(v), _) => (v.text.as_str(), v.label_type),
        (None, Some(fl)) => (fl.title.as_str(), fl.label_type),
        _ => ("", LabelType::String),
    };
    view.label = m.label(text, label_type == LabelType::Markdown, &f, m.wrap, bits);
    let lw = view.label.width;
    if m.cells {
        // A text-form box: the label, the profile's padding and a border cell on each side;
        // no least width. An empty label keeps its row.
        let pad = m.units.builder.node_pad;
        view.w = lw + 2.0 * (pad.0 + 1.0);
        view.h = view.label.lines.len().max(1) as f64 + 2.0 * (pad.1 + 1.0);
        view.dy = 0.0;
        return;
    }
    // v12 widens a vertex label to `agentflow.minNodeWidth`; a collapsed card keeps its own.
    let keep = view.shape == "collapsedGroup";
    let tw = if lw > 0.0 && !keep {
        naiad_core::jsnum::max(lw, m.min_width)
    } else {
        lw
    };
    let s = shape_size(&view.shape, tw, view.label.height, &m.pads);
    view.w = s.w;
    view.h = s.h;
    view.dy = s.dy;
}

/// One view per drawn edge: an end hidden in a collapsed flow is redirected to it; an edge
/// whose two distinct ends fold into one card is dropped, an authored `x --> x` is kept; an
/// edge with an end drawn nowhere (the reserved `connectors` id) is left out.
fn edge_views<'a>(
    model: &'a AgentflowModel,
    groups: &[GroupView<'a>],
    nodes: &[View<'a>],
    m: &mut Measure<'_>,
    (curve, curves): (Curve, &mut CurveReporter),
    warnings: &mut Vec<Diagnostic>,
) -> Vec<EdgeView<'a>> {
    let mut into: HashMap<&str, &str> = HashMap::new();
    for v in &model.vertices {
        if let Some(c) = &v.collapsed_into {
            into.insert(&v.id, c);
        }
    }
    for f in &model.flows {
        if let Some(c) = &f.collapsed_into {
            into.insert(&f.id, c);
        }
    }
    let drawn: HashSet<&str> = nodes
        .iter()
        .map(|v| v.id.as_str())
        .chain(groups.iter().map(|g| g.id.as_str()))
        .collect();
    let mut out = Vec::new();
    let mut ids: HashSet<String> = HashSet::new();
    for e in &model.edges {
        let source = into.get(e.start.as_str()).copied().unwrap_or(&e.start);
        let target = into.get(e.end.as_str()).copied().unwrap_or(&e.end);
        if !drawn.contains(source) || !drawn.contains(target) {
            continue;
        }
        if source == target && e.start != e.end {
            continue;
        }
        let mut id = e.id.clone();
        let mut n = 2;
        while ids.contains(&id) {
            id = format!("{}#{n}", e.id);
            n += 1;
        }
        ids.insert(id.clone());
        let (start, end) = arrows(&e.arrow);
        let mut own = model.default_style.clone().unwrap_or_default();
        own.extend(e.style.clone().unwrap_or_default());
        let style = m.style_of(&e.classes, &own, warnings);
        let (f, bits) = text_style(&style, &m.font);
        let label = m.label(
            &e.text,
            e.label_type == LabelType::Markdown,
            &f,
            m.edge_wrap,
            bits,
        );
        out.push(EdgeView {
            edge: e,
            id,
            source: source.to_owned(),
            target: target.to_owned(),
            label,
            style,
            start,
            end,
            curve: match &e.interpolate {
                Some(i) => {
                    let kind = curves.curve(Some(i));
                    warnings.append(&mut curves.warnings);
                    kind
                }
                None => curve,
            },
        });
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn layout_graph(
    root_dir: Dir,
    groups: &[GroupView<'_>],
    nodes: &[View<'_>],
    edges: &[EdgeView<'_>],
    flow_dir: &FlowDirs,
    title_margin: (f64, f64),
    curve: Curve,
    m: &Measure<'_>,
    config: &AgentflowConfig,
    r: &mut Readers,
    warnings: &mut Vec<Diagnostic>,
) -> LayoutGraph {
    let units = &m.units;
    let b = &units.builder;
    let section = &config.section;
    let node_spacing = r.agentflow.get(
        "nodeSpacing",
        section.node_spacing.as_ref(),
        defaults::NODE_SPACING,
        warnings,
    );
    let rank_spacing = r.agentflow.get(
        "rankSpacing",
        section.rank_spacing.as_ref(),
        defaults::RANK_SPACING,
        warnings,
    );
    // Node spacing runs across the flow and rank spacing along it.
    let spacing_on = |rank_x: bool, node_x: bool| LayoutSpacing {
        node: from_px(units, node_spacing, node_x, b.min_spacing.node),
        rank: from_px(units, rank_spacing, rank_x, b.min_spacing.rank),
        edge: b.spacing.edge,
    };
    let along_x = sideways(root_dir);
    let spacing = spacing_on(along_x, !along_x);
    // An LR/RL drawing the engine turns to TB for `availableWidth` runs its ranks down.
    let down = spacing_on(false, true);
    let turned = down.node != spacing.node || down.rank != spacing.rank;
    // Text output keeps the title on the top border, so it reads no position and warns of none.
    let titles = (!m.cells).then(|| {
        GroupTitles::new(
            section.group_title_position.as_ref(),
            AGENTFLOW_TITLES,
            warnings,
        )
    });
    // In cells a flow's title sits on its top border.
    let title_room = if m.cells {
        0.0
    } else {
        from_px(units, title_margin.0 + title_margin.1, false, 0.0)
    };
    let diagram_padding = if m.cells {
        b.diagram_padding
    } else {
        let px = r.agentflow.get(
            "diagramPadding",
            section.diagram_padding.as_ref(),
            defaults::DIAGRAM_PADDING,
            warnings,
        );
        from_px(units, px, true, 0.0)
    };
    LayoutGraph {
        align: Vec::new(),
        direction: root_dir,
        nodes: nodes
            .iter()
            .map(|n| LayoutNode {
                shape: Some(n.shape.clone()),
                id: n.id.clone(),
                width: n.w,
                height: n.h,
                parent: n.parent.clone(),
                // A text-form box leaves the span to the engine's `corner` metric.
                span: (!m.cells).then(|| {
                    shape_span(
                        &n.shape,
                        n.w,
                        n.h,
                        sideways(flow_dir.of(n.parent.as_deref())),
                    )
                }),
                pin: n
                    .vertex
                    .and_then(|v| v.pin)
                    .filter(|_| units.grid.is_none())
                    .map(|at| {
                        pinned_centre(
                            at,
                            LSize {
                                width: n.w,
                                height: n.h,
                            },
                        )
                    }),
                placement: n
                    .vertex
                    .and_then(|v| v.metadata.as_ref())
                    .and_then(LayoutPlacement::from_shape_data),
                ..LayoutNode::default()
            })
            .collect(),
        groups: groups
            .iter()
            .map(|g| {
                let titled = g.label.height > 0.0;
                let at = titles
                    .as_ref()
                    .filter(|_| titled)
                    .and_then(|t| t.of(None, &g.id, warnings));
                LayoutGroup {
                    title_position: at.and_then(TitlePosition::parse),
                    id: g.id.clone(),
                    parent: g.parent.clone(),
                    direction: layout_dir(g.flow.dir.as_deref()),
                    padding: Padding {
                        top: if titled {
                            b.title_pad + title_room
                        } else {
                            b.group_pad
                        },
                        right: b.group_pad,
                        bottom: b.group_pad,
                        left: b.group_pad,
                    },
                    title: titled.then_some(LSize {
                        width: g.label.width,
                        height: g.label.height,
                    }),
                    placement: g
                        .flow
                        .metadata
                        .as_ref()
                        .and_then(LayoutPlacement::from_shape_data),
                    order: None,
                }
            })
            .collect(),
        edges: edges
            .iter()
            .map(|e| LayoutEdge {
                id: e.id.clone(),
                source: e.source.clone(),
                target: e.target.clone(),
                min_len: e.edge.length.unwrap_or(1.0),
                label: (e.label.width > 0.0).then_some(LSize {
                    width: e.label.width + b.label_patch.0,
                    height: e.label.height + b.label_patch.1,
                }),
                ..LayoutEdge::default()
            })
            .collect(),
        spacing,
        turned_spacing: turned.then_some(down),
        diagram_padding: Some(diagram_padding),
        routing: Some(if units.grid.is_none() {
            curve_routing(curve)
        } else {
            EdgeRouting::Stepped
        }),
        head_room: Some(b.head_room),
        available_width: None,
        metrics: Some(units.engine),
        grid: units.grid,
    }
}
