// Ported from @mermaid-js/diagram-flowchart 13.0.0-beta.5, `src/render/prepare.ts`, which upstream bases on
// Pele (https://github.com/obsidianmd/pele) @ 3a2f075.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).

//! Measures the model and builds the graph the layout engine gets.

use std::collections::HashMap;
use std::rc::Rc;

use naiad_core::config::ConfigLengths;
use naiad_core::layout::units::{UnitProfile, from_px};
use naiad_core::layout::{
    Dir, EdgeHeads, EdgeRouting, LayoutEdge, LayoutGraph, LayoutGroup, LayoutNode, LayoutSpacing,
    Padding, Size as LSize, TitlePosition,
};
use naiad_core::svg::{CheckedStyle, check_style};
use naiad_core::text::{
    Font, LabelBox, LabelOptions, Measurer, Style, font_size_px, layout_label_with,
};
use naiad_core::theme::Theme;
use naiad_core::yaml::{YamlValue, get};
use naiad_core::{Diagnostic, Range};
use serde_json::Value as Json;

use super::assets::asset_size;
use super::nesting::{Nesting, dir_of, nesting};
use super::shapes::{Pads, canonical_shape, shape_has_label, shape_size, shape_span};
use super::{FlowchartConfig, View, defaults};
use crate::model::{Edge, FlowModel, LabelType, Vertex};
use naiad_core::shared::route::{Curve, CurveResolver, curve_routing};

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
    /// Group views, outermost first.
    pub groups: Vec<View<'a>>,
    /// Node views (vertices and collapsed subgraphs).
    pub nodes: Vec<View<'a>>,
    /// Edge views, in model order.
    pub edges: Vec<EdgeView<'a>>,
    /// The theme paddings, in px.
    pub pads: Pads,
    /// The first node view, else the first group view, of each id: index into `nodes`, or
    /// `nodes.len()` + index into `groups`.
    by_id: std::collections::HashMap<String, usize>,
}

impl Prepared<'_> {
    /// The view drawn for `id`, a node or a group.
    pub fn view(&self, id: &str) -> Option<&View<'_>> {
        let &i = self.by_id.get(id)?;
        self.nodes
            .get(i)
            .or_else(|| self.groups.get(i - self.nodes.len()))
    }
}

fn vertex_shape(v: &Vertex) -> String {
    if v.img.is_some() {
        return "img".into();
    }
    if v.icon.is_some() {
        return "icon".into();
    }
    canonical_shape(v.shape.as_deref())
}

fn sideways(d: Dir) -> bool {
    matches!(d, Dir::LR | Dir::RL)
}

fn arrows(kind: &str, stroke: &str) -> (&'static str, &'static str) {
    if stroke == "invisible" || kind == "arrow_open" {
        return ("none", "none");
    }
    if let Some(single) = kind.strip_prefix("double_") {
        let s = known_head(single);
        return (s, s);
    }
    (
        "none",
        match kind {
            "arrow_circle" => "arrow_circle",
            "arrow_cross" => "arrow_cross",
            _ => "arrow_point",
        },
    )
}

fn known_head(s: &str) -> &'static str {
    match s {
        "arrow_point" => "arrow_point",
        "arrow_circle" => "arrow_circle",
        "arrow_cross" => "arrow_cross",
        "arrow_open" => "arrow_open",
        _ => "none",
    }
}

fn text_style(style: &CheckedStyle, font: &Font) -> (Font, Style) {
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
    let size = t.str("font-size").and_then(|s| font_size_px(s, font.size));
    let f = match size {
        Some(s) if s > 0.0 && s < 1000.0 => Font {
            size: s,
            ..font.clone()
        },
        _ => font.clone(),
    };
    (f, Style(bits))
}

struct Measure<'m> {
    font: Font,
    pads: Pads,
    wrap: f64,
    min_width: f64,
    /// Laying out in character cells (text output).
    cells: bool,
    units: UnitProfile,
    measurer: &'m dyn Measurer,
    theme: &'m Theme,
    inline: &'m naiad_core::text::Inline,
    styles: HashMap<String, Rc<CheckedStyle>>,
    class_defs: HashMap<String, Vec<String>>,
    /// The render's curve resolver: unknown names are reported once.
    curves: CurveResolver,
}

impl Measure<'_> {
    /// The curve kind for the first curve name set in `own`, else the root `curve`, else
    /// `rounded`, warning once for each unknown name.
    fn curve_of(&mut self, own: &[Option<&str>], warnings: &mut Vec<Diagnostic>) -> Curve {
        let kind = self.curves.curve(own);
        warnings.append(&mut self.curves.reporter.warnings);
        kind
    }

    /// A label read by core's label handler (#1368), which also warns of markdown outside a
    /// markdown string. v12's HTML labels kept a long word whole (D852, #1547); in cells it is
    /// split to fit its box.
    fn label(&self, text: &str, markdown: bool, f: &Font, max: f64, bits: Style) -> LabelBox {
        let source = self.theme.read_label(text, markdown);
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
    naiad_core::shared::shapes::kit::theme_pads(theme, pad)
}

/// Measures the model and builds the layout graph. Every length comes from the unit profile:
/// px config values are divided by `px_per_unit`, and the builder's own lengths are
/// `units.builder`. With the px profile the graph is the SVG one.
pub fn prepare<'a>(
    model: &'a FlowModel,
    config: &FlowchartConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    units: &UnitProfile,
    warnings: &mut Vec<Diagnostic>,
) -> Prepared<'a> {
    let units = *units;
    let font = Font {
        family: theme.value("fontFamily"),
        size: theme.number("fontSize"),
        weight: 400,
    };
    let mut length = ConfigLengths::new("flowchart", "FLOWCHART_CONFIG_IGNORED");
    let pad = length
        .get(
            "padding",
            &config.padding,
            Some(defaults::PADDING),
            warnings,
        )
        .unwrap_or(defaults::PADDING);
    let wrapping = length.get(
        "wrappingWidth",
        &config.wrapping_width,
        Some(defaults::WRAPPING_WIDTH),
        warnings,
    );
    let wrap = match from_px(&units, wrapping.unwrap_or(0.0), true, 0.0) {
        w if w == 0.0 || w.is_nan() => units.builder.wrap_width,
        w => w,
    };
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
        min_width: length
            .get(
                "minNodeWidth",
                &config.min_node_width,
                Some(defaults::MIN_NODE_WIDTH),
                warnings,
            )
            .unwrap_or(0.0),
        // This is the only place the builder looks at which profile it has.
        cells: units.grid.is_some(),
        units,
        measurer,
        theme,
        inline: theme.inline(),
        styles: HashMap::new(),
        class_defs,
        curves: CurveResolver::new(theme.curve(), super::FLOWCHART_CURVE),
    };
    let root_dir = dir_of(Some(&model.direction)).unwrap_or(Dir::TB);
    let nest = nesting(model, root_dir);
    let (groups, nodes) = node_views(model, &nest, &mut m, warnings);
    let edges = edge_views(model, &nest, &groups, &nodes, &mut m, config, warnings);
    let graph = layout_graph(
        model,
        root_dir,
        &nest,
        &groups,
        &nodes,
        &edges,
        &units,
        config,
        &mut length,
        &mut m.curves,
        warnings,
    );
    let mut by_id = std::collections::HashMap::with_capacity(nodes.len() + groups.len());
    for (i, v) in nodes.iter().chain(&groups).enumerate() {
        by_id.entry(v.id.clone()).or_insert(i);
    }
    Prepared {
        graph,
        groups,
        nodes,
        edges,
        pads: m.pads,
        by_id,
    }
}

fn node_views<'a>(
    model: &'a FlowModel,
    nest: &Nesting<'a>,
    m: &mut Measure<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> (Vec<View<'a>>, Vec<View<'a>>) {
    let empty = m.label("", false, &m.font.clone(), 0.0, Style::NONE);
    let blank_style = m.style_of(&[], &[], warnings);
    let blank = |id: &str, ast: &str, group: bool, shape: String| View {
        id: id.to_owned(),
        ast: ast.to_owned(),
        group,
        shape,
        label: empty.clone(),
        w: 0.0,
        h: 0.0,
        dy: 0.0,
        dx: 0.0,
        frame: None,
        style: blank_style.clone(),
        classes: Vec::new(),
        parent: nest.parent_of.get(id).cloned(),
        depth: nest.depth_of(id),
        order: None,
        vertex: None,
    };
    let mut groups: Vec<View<'a>> = Vec::new();
    let mut nodes: Vec<View<'a>> = Vec::new();
    // Where each view is: (is a node, index).
    let mut at: HashMap<String, (bool, usize)> = HashMap::new();
    for sg in &model.subgraphs {
        if nest.collapsed_into.contains_key(&sg.id) {
            continue;
        }
        let collapsed = nest.is_collapsed(&sg.id);
        let shape = if collapsed { "collapsedGroup" } else { "rect" };
        let mut view = blank(&sg.id, &sg.ast, !collapsed, shape.to_owned());
        view.classes = sg.classes.clone();
        view.style = m.style_of(&sg.classes, &[], warnings);
        view.order = nest.order.get(&sg.id).copied();
        if collapsed {
            at.insert(sg.id.clone(), (true, nodes.len()));
            nodes.push(view);
        } else {
            at.insert(sg.id.clone(), (false, groups.len()));
            groups.push(view);
        }
    }
    for v in &model.vertices {
        if nest.collapsed_into.contains_key(&v.id) {
            continue;
        }
        if let Some(&(node, i)) = at.get(&v.id) {
            // A vertex named like a subgraph styles the subgraph (v12).
            let style = m.style_of(&v.classes, &v.styles, warnings);
            let existing = if node { &mut nodes[i] } else { &mut groups[i] };
            existing.classes = v.classes.clone();
            existing.style = style;
            continue;
        }
        let mut view = blank(&v.id, &v.ast, false, vertex_shape(v));
        view.vertex = Some(v);
        view.classes = v.classes.clone();
        let mut classes = vec!["default".to_owned(), "node".to_owned()];
        classes.extend(v.classes.iter().cloned());
        view.style = m.style_of(&classes, &v.styles, warnings);
        at.insert(v.id.clone(), (true, nodes.len()));
        nodes.push(view);
    }
    for view in &mut nodes {
        if let Some(sg) = nest.subgraphs.get(view.id.as_str()) {
            measure_node(
                view,
                &sg.title,
                sg.label_type == LabelType::Markdown,
                m,
                None,
            );
        } else if let Some(v) = view.vertex {
            measure_node(
                view,
                &v.text,
                v.label_type() == LabelType::Markdown,
                m,
                Some(v),
            );
            // A fork or join bar lies across the flow: 10 × 70 where it runs sideways (D604).
            if view.shape == "fork" && !m.cells && sideways(nest.flow_dir(&view.id)) {
                std::mem::swap(&mut view.w, &mut view.h);
            }
        }
    }
    for view in &mut groups {
        let (f, bits) = text_style(&view.style, &m.font);
        let sg = nest.subgraphs[view.id.as_str()];
        view.label = m.label(
            &sg.title,
            sg.label_type == LabelType::Markdown,
            &f,
            f64::INFINITY,
            bits,
        );
    }
    // Stable, as JavaScript's sort.
    groups.sort_by_key(|g| g.depth);
    (groups, nodes)
}

fn measure_node(
    view: &mut View<'_>,
    text: &str,
    markdown: bool,
    m: &Measure<'_>,
    v: Option<&Vertex>,
) {
    let (f, bits) = text_style(&view.style, &m.font);
    let has = shape_has_label(&view.shape);
    let asset = v.is_some_and(|v| v.img.is_some() || v.icon.is_some());
    let shown = if has || asset { text } else { "" };
    view.label = m.label(shown, markdown, &f, m.wrap, bits);
    let lw = view.label.width;
    let lh = view.label.height;
    if m.cells {
        // A text-form box: the label, its padding and a border cell on each side.
        let pad = m.units.builder.node_pad;
        view.w = lw + 2.0 * (pad.0 + 1.0);
        view.h = view.label.lines.len() as f64 + 2.0 * (pad.1 + 1.0);
        view.dy = 0.0;
        return;
    }
    let keep_width = matches!(
        view.shape.as_str(),
        "circle" | "dbl-circ" | "collapsedGroup"
    );
    let s = match v {
        Some(v) if asset => asset_size(v, lw, lh, m.pads.pad),
        _ => shape_size(
            &view.shape,
            if lw > 0.0 && has && !keep_width {
                lw.max(m.min_width)
            } else {
                lw
            },
            lh,
            &m.pads,
        ),
    };
    view.w = s.w;
    view.h = s.h;
    view.dy = s.dy;
    view.dx = s.dx;
    view.frame = s.frame;
}

fn edge_views<'a>(
    model: &'a FlowModel,
    nest: &Nesting<'a>,
    groups: &[View<'a>],
    nodes: &[View<'a>],
    m: &mut Measure<'_>,
    config: &FlowchartConfig,
    warnings: &mut Vec<Diagnostic>,
) -> Vec<EdgeView<'a>> {
    let edge_wrap = m.units.builder.edge_wrap;
    let viewed: std::collections::HashSet<&str> =
        nodes.iter().chain(groups).map(|v| v.id.as_str()).collect();
    let has_view = |id: &str| viewed.contains(id);
    let mut out = Vec::new();
    let mut ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    for e in &model.edges {
        let source = nest
            .collapsed_into
            .get(&e.start)
            .cloned()
            .unwrap_or_else(|| e.start.clone());
        let target = nest
            .collapsed_into
            .get(&e.end)
            .cloned()
            .unwrap_or_else(|| e.end.clone());
        if !has_view(&source) || !has_view(&target) {
            continue;
        }
        if source == target
            && (nest.collapsed_into.contains_key(&e.start)
                || nest.collapsed_into.contains_key(&e.end))
        {
            continue;
        }
        let mut id = e.id.clone();
        let mut n = 2;
        while ids.contains(&id) {
            id = format!("{}#{n}", e.id);
            n += 1;
        }
        ids.insert(id.clone());
        let (start, end) = arrows(&e.arrow, &e.stroke);
        let mut own = model.default_style.clone().unwrap_or_default();
        own.extend(e.style.clone().unwrap_or_default());
        let style = m.style_of(&e.classes, &own, warnings);
        let (f, bits) = text_style(&style, &m.font);
        let label = m.label(
            &e.text,
            e.label_type == LabelType::Markdown,
            &f,
            edge_wrap,
            bits,
        );
        // The edge's own curve, then the diagram's: a swimlane-beta's `swimlane.curve`, then
        // `flowchart.curve` (D761), then the global `curve`.
        let curve = m.curve_of(
            &[
                e.interpolate.as_deref(),
                model.default_interpolate.as_deref(),
                super::config_curve(model, config),
            ],
            warnings,
        );
        out.push(EdgeView {
            edge: e,
            id,
            source,
            target,
            label,
            style,
            start,
            end,
            curve,
        });
    }
    out
}

// Where a subgraph's title sits (mermaid-js/mermaid#2977): `flowchart.subGraphTitlePosition`
// for every subgraph, `id@{ titlePosition: … }` for one.
const TITLE_POSITIONS: [&str; 6] = [
    "top-left",
    "top-center",
    "top-right",
    "bottom-left",
    "bottom-center",
    "bottom-right",
];

fn title_position(v: &str) -> Option<&'static str> {
    TITLE_POSITIONS.iter().find(|&&p| p == v).copied()
}

/// The config's title position, warning (once) for a value that is not one.
fn config_title_position(
    config: Option<&Json>,
    warnings: &mut Vec<Diagnostic>,
) -> Option<&'static str> {
    let config = config?;
    let fallback = config.as_str().and_then(title_position);
    if fallback.is_none() {
        let path = "flowchart.subGraphTitlePosition";
        warnings.push(Diagnostic::warning(
            "FLOWCHART_CONFIG_IGNORED",
            format!(
                "Ignored {path}: it is not one of {}; using the default",
                TITLE_POSITIONS.join(", ")
            ),
            Range::default(),
        ));
    }
    fallback
}

/// A subgraph's own title position, else the config's; a value that is not one warns.
fn own_title_position(
    own: Option<&YamlValue>,
    id: &str,
    fallback: Option<&'static str>,
    warnings: &mut Vec<Diagnostic>,
) -> Option<&'static str> {
    let Some(own) = own else {
        return fallback;
    };
    if let YamlValue::String(s) = own
        && let Some(at) = title_position(s)
    {
        return Some(at);
    }
    let instead = fallback.unwrap_or("the default");
    warnings.push(Diagnostic::warning(
        "FLOWCHART_TITLE_POSITION",
        format!(
            "Ignored titlePosition of subgraph \"{id}\": it is not one of {}; using {instead}",
            TITLE_POSITIONS.join(", ")
        ),
        Range::default(),
    ));
    fallback
}

#[allow(clippy::too_many_arguments)]
fn layout_graph(
    model: &FlowModel,
    root_dir: Dir,
    nest: &Nesting<'_>,
    groups: &[View<'_>],
    nodes: &[View<'_>],
    edges: &[EdgeView<'_>],
    units: &UnitProfile,
    config: &FlowchartConfig,
    length: &mut ConfigLengths,
    curves: &mut CurveResolver,
    warnings: &mut Vec<Diagnostic>,
) -> LayoutGraph {
    let b = &units.builder;
    let from_config = |px: Option<f64>, fallback: f64, horizontal: bool, min: f64| match px {
        Some(px) => from_px(units, px, horizontal, min),
        None => fallback,
    };
    let node_spacing = length.get(
        "nodeSpacing",
        &config.node_spacing,
        Some(defaults::NODE_SPACING),
        warnings,
    );
    let rank_spacing = length.get(
        "rankSpacing",
        &config.rank_spacing,
        Some(defaults::RANK_SPACING),
        warnings,
    );
    let diagram_padding = if units.grid.is_none() {
        length.get(
            "diagramPadding",
            &config.diagram_padding,
            Some(defaults::DIAGRAM_PADDING),
            warnings,
        )
    } else {
        None
    };
    let along_x = sideways(root_dir);
    let spacing_on = |rank_x: bool, node_x: bool| LayoutSpacing {
        node: from_config(node_spacing, b.spacing.node, node_x, b.min_spacing.node),
        rank: from_config(rank_spacing, b.spacing.rank, rank_x, b.min_spacing.rank),
        edge: b.spacing.edge,
    };
    let spacing = spacing_on(along_x, !along_x);
    let down = spacing_on(false, true);
    let turned = down.node != spacing.node || down.rank != spacing.rank;
    let curve = curves.curve(&[
        model.default_interpolate.as_deref(),
        super::config_curve(model, config),
    ]);
    warnings.append(&mut curves.reporter.warnings);
    let fallback = if units.grid.is_none() {
        config_title_position(config.sub_graph_title_position.as_ref(), warnings)
    } else {
        None
    };
    let title_at = |g: &View<'_>, titled: bool, warnings: &mut Vec<Diagnostic>| {
        // Text output keeps the title on the top border (D82).
        (titled && units.grid.is_none())
            .then(|| {
                let own = nest
                    .subgraphs
                    .get(g.id.as_str())
                    .and_then(|s| s.metadata.as_ref())
                    .and_then(|m| get(m, "titlePosition"));
                own_title_position(own, &g.id, fallback, warnings)
            })
            .flatten()
    };
    let positions: Vec<Option<&'static str>> = groups
        .iter()
        .map(|g| title_at(g, g.label.height > 0.0, warnings))
        .collect();
    LayoutGraph {
        align: Vec::new(),
        direction: root_dir,
        nodes: nodes
            .iter()
            .map(|n| LayoutNode {
                anchor_y: None,
                shape: Some(n.shape.clone()),
                id: n.id.clone(),
                width: n.w,
                height: n.h,
                parent: n.parent.clone(),
                // A text-form box leaves the span to the engine's `corner` metric.
                span: (units.grid.is_none() && n.shape != "img" && n.shape != "icon")
                    .then(|| shape_span(&n.shape, n.w, n.h, sideways(nest.flow_dir(&n.id)))),
            })
            .collect(),
        groups: groups
            .iter()
            .zip(&positions)
            .map(|(g, &at)| {
                let titled = g.label.height > 0.0;
                // The title's room goes with it: a title at the bottom has it below the content.
                let low = at.is_some_and(|at| at.starts_with("bottom"));
                let (top, bottom) = if titled {
                    (b.title_pad, b.group_pad)
                } else {
                    (b.group_pad, b.group_pad)
                };
                let (top, bottom) = if low { (bottom, top) } else { (top, bottom) };
                LayoutGroup {
                    title_position: at.and_then(TitlePosition::parse),
                    id: g.id.clone(),
                    parent: g.parent.clone(),
                    direction: dir_of(
                        nest.subgraphs
                            .get(g.id.as_str())
                            .and_then(|s| s.dir.as_deref()),
                    ),
                    padding: Padding {
                        top,
                        right: b.group_pad,
                        bottom,
                        left: b.group_pad,
                    },
                    title: titled.then_some(LSize {
                        width: g.label.width,
                        height: g.label.height,
                    }),
                }
            })
            .collect(),
        edges: edges
            .iter()
            .map(|e| LayoutEdge {
                sides: Default::default(),
                border: Default::default(),
                id: e.id.clone(),
                source: e.source.clone(),
                target: e.target.clone(),
                min_len: e.edge.length.unwrap_or(1.0),
                // The engine takes a head at the target alone as given; others say where theirs
                // are (D682).
                heads: (e.start != "none" || e.end == "none").then_some(EdgeHeads {
                    source: e.start != "none",
                    target: e.end != "none",
                }),
                label: (e.label.width > 0.0).then_some(LSize {
                    width: e.label.width + b.label_patch.0,
                    height: e.label.height + b.label_patch.1,
                }),
                ..LayoutEdge::default()
            })
            .collect(),
        spacing,
        turned_spacing: turned.then_some(down),
        diagram_padding: Some(if units.grid.is_none() {
            from_config(diagram_padding, b.diagram_padding, true, 0.0)
        } else {
            b.diagram_padding
        }),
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
