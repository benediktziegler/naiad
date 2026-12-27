// Ported from @mermaid-js/diagram-flowchart 13.0.0, `src/render/render.ts` and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Lays out a flowchart and writes its `<svg>` document.

mod assets;
mod edges;
mod lanes;
mod nesting;
mod prepare;
mod shapes;
mod step;

use std::collections::HashMap;
use std::rc::Rc;

use naiad_core::Diagnostic;
use naiad_core::config::ConfigLength;
use naiad_core::layout::units::{PX_PROFILE, UnitProfile};
use naiad_core::layout::{LayoutError, LayoutModel, LayoutModelEdge, LayoutModelNode, RoutePoint};
use naiad_core::shared::path_controls::apply_path_controls;
use naiad_core::svg::{
    Attrs, CheckedStyle, SecurityLevel, SvgWriter, Value, check_link_target, check_url, translate,
};
use naiad_core::text::{LabelBox, Measurer};
use naiad_core::theme::Theme;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::model::{FlowModel, Vertex};
use edges::{End, Heads, arrowheads, edge_path_through, marker, marker_trim};
use naiad_core::shared::route::RoutePath;
use prepare::prepare;
pub use prepare::{EdgeView, Prepared};
use shapes::{
    Pads, draw_shape, is_solid, is_symbol, shape_filled, shape_inset, shape_outline, shape_size,
    uses_plain,
};
use step::StepMarks;

/// The `flowchart` config section, read as upstream reads it. Lengths are numbers or numeric
/// strings (`"12"`) from 0 up to 10000; any other length draws with the default and warns
/// (`FLOWCHART_CONFIG_IGNORED`, [`ConfigLength`]). A curve that is not a string is
/// drawn curved, `useMaxWidth` is off only when `false`, and `inheritDir` is on when truthy.
///
/// A JSON `null` reads as a missing key, so the default applies, as in upstream's config merge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct FlowchartConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The margin around the drawing, in px.
    pub diagram_padding: ConfigLength,
    /// Space between nodes across the flow, in px.
    pub node_spacing: ConfigLength,
    /// Space between ranks along the flow, in px.
    pub rank_spacing: ConfigLength,
    /// The default edge curve (`rounded`, `linear`, `basis`, `step`, …).
    pub curve: Option<String>,
    /// A `swimlane-beta` diagram's `swimlane.curve`, which beats `curve` there (D761); the
    /// caller sets it from the `swimlane` section.
    #[serde(skip)]
    pub swimlane_curve: Option<String>,
    /// Node padding the theme's paddings are multiples of, in px.
    pub padding: ConfigLength,
    /// Where node labels wrap, in px.
    pub wrapping_width: ConfigLength,
    /// The least width of a node label box, in px.
    pub min_node_width: ConfigLength,
    /// Subgraphs inherit their parent's direction.
    pub inherit_dir: bool,
    /// `titleTopMargin`, as written: in upstream's schema, and read by no flowchart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_top_margin: Option<Json>,
    /// `stepNumbers`, as written: in upstream's schema, and read by no flowchart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_numbers: Option<Json>,
    /// `stepDuration`, as written: in upstream's schema, and read by no flowchart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_duration: Option<Json>,
    /// `subGraphTitleMargin` (`top` and `bottom`), as written. Flowcharts do not read it;
    /// agentflows do.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub_graph_title_margin: Option<Json>,
    /// `groupTitlePosition`, as written: where every subgraph's title sits (`top-left` …
    /// `bottom-right`, or `auto`); any other value warns and is ignored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_title_position: Option<Json>,
}

/// [`FlowchartConfig`] as written: every key optional, `null` the same as missing.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Json>,
    diagram_padding: Option<Json>,
    node_spacing: Option<Json>,
    rank_spacing: Option<Json>,
    curve: Option<Json>,
    padding: Option<Json>,
    wrapping_width: Option<Json>,
    min_node_width: Option<Json>,
    inherit_dir: Option<Json>,
    title_top_margin: Option<Json>,
    step_numbers: Option<Json>,
    step_duration: Option<Json>,
    sub_graph_title_margin: Option<Json>,
    group_title_position: Option<Json>,
}

/// JavaScript truthiness.
/// Whether a config value is set and truthy (`flowchart.stepNumbers` and the like).
pub(super) fn truthy_config(v: Option<&Json>) -> bool {
    v.is_some_and(truthy)
}

fn truthy(v: &Json) -> bool {
    match v {
        Json::Null => false,
        Json::Bool(b) => *b,
        Json::Number(n) => n.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Json::String(s) => !s.is_empty(),
        Json::Array(_) | Json::Object(_) => true,
    }
}

/// Upstream's `configDefaults` for the `flowchart` section's lengths.
pub(crate) mod defaults {
    pub const DIAGRAM_PADDING: f64 = 8.0;
    pub const NODE_SPACING: f64 = 50.0;
    pub const RANK_SPACING: f64 = 50.0;
    pub const PADDING: f64 = 15.0;
    pub const WRAPPING_WIDTH: f64 = 120.0;
    pub const MIN_NODE_WIDTH: f64 = 120.0;
}

impl From<RawConfig> for FlowchartConfig {
    fn from(raw: RawConfig) -> Self {
        let d = Self::default();
        Self {
            use_max_width: !matches!(raw.use_max_width, Some(Json::Bool(false))),
            diagram_padding: ConfigLength::from_value(raw.diagram_padding),
            node_spacing: ConfigLength::from_value(raw.node_spacing),
            rank_spacing: ConfigLength::from_value(raw.rank_spacing),
            curve: match raw.curve {
                None | Some(Json::Null) => d.curve,
                Some(Json::String(s)) => Some(s),
                // Any other value draws curved, as an unknown name does.
                Some(_) => Some(String::new()),
            },
            swimlane_curve: None,
            padding: ConfigLength::from_value(raw.padding),
            wrapping_width: ConfigLength::from_value(raw.wrapping_width),
            min_node_width: ConfigLength::from_value(raw.min_node_width),
            inherit_dir: raw.inherit_dir.as_ref().is_some_and(truthy),
            title_top_margin: raw.title_top_margin.filter(|v| !v.is_null()),
            step_numbers: raw.step_numbers.filter(|v| !v.is_null()),
            step_duration: raw.step_duration.filter(|v| !v.is_null()),
            sub_graph_title_margin: raw.sub_graph_title_margin.filter(|v| !v.is_null()),
            group_title_position: raw.group_title_position.filter(|v| !v.is_null()),
        }
    }
}

impl Default for FlowchartConfig {
    fn default() -> Self {
        Self {
            use_max_width: true,
            diagram_padding: ConfigLength::Unset,
            node_spacing: ConfigLength::Unset,
            rank_spacing: ConfigLength::Unset,
            // No schema default: unset, the root `curve` and then `rounded` apply (D733).
            curve: None,
            swimlane_curve: None,
            padding: ConfigLength::Unset,
            wrapping_width: ConfigLength::Unset,
            min_node_width: ConfigLength::Unset,
            inherit_dir: false,
            title_top_margin: None,
            step_numbers: None,
            step_duration: None,
            sub_graph_title_margin: None,
            group_title_position: None,
        }
    }
}

/// The curve a flowchart edge is drawn with when no edge, section or global key sets one.
pub const FLOWCHART_CURVE: naiad_core::shared::route::Curve =
    naiad_core::shared::route::Curve::Rounded;

/// The curve the diagram's own config key sets, `None` when none does (D761). A `swimlane-beta`
/// diagram's `swimlane.curve` wins whenever it is set; only when it is unset does
/// `flowchart.curve` apply. A flowchart drawn with `layout: swimlane` reads only
/// `flowchart.curve`.
pub fn config_curve<'c>(model: &FlowModel, config: &'c FlowchartConfig) -> Option<&'c str> {
    model
        .swimlane
        .then_some(config.swimlane_curve.as_deref())
        .flatten()
        .or(config.curve.as_deref())
}

// From the node's box to the outline drawn in it; an icon's frame is not in the table.
fn outline_inset(view: &View, drawn: &Drawn, side: u8, t: f64, pads: &Pads) -> f64 {
    if view.vertex.is_some_and(|v| v.icon.is_some()) {
        assets::icon_inset(view, side, t, pads.pad)
    } else {
        shape_inset(
            &view.shape,
            drawn.w,
            drawn.h,
            side,
            t,
            &pads.framed(drawn.frame),
        )
    }
}

/// The size and frame a node's shape is drawn at in its layout box (`drawnView`).
#[derive(Debug, Clone, Copy)]
struct Drawn {
    w: f64,
    h: f64,
    frame: Option<shapes::Frame>,
}

/// The frame of a framed shape (the cloud) whose drawing covers `w` × `h`: the cloud bulges
/// out of its frame by amounts that follow the frame's width, so a frame scaled with the box
/// would leave the drawing short of the box. A few steps of the shape's own size bring it
/// there.
fn grown_frame(view: &View<'_>, w: f64, h: f64, pads: &Pads) -> Option<shapes::Frame> {
    let frame = view.frame?;
    let mut tw = frame.w - pads.pad;
    let mut th = frame.h - pads.pad;
    let mut size = shape_size(&view.shape, tw, th, pads);
    let mut i = 0;
    while i < 8 && ((size.w - w).abs() > 0.01 || (size.h - h).abs() > 0.01) {
        tw *= w / size.w;
        th = naiad_core::jsnum::max(0.0, th + (h - size.h));
        size = shape_size(&view.shape, tw, th, pads);
        i += 1;
    }
    Some(size.frame.unwrap_or(frame))
}

/// The node as it is drawn in its layout box: at the box's size where the layout grew the box
/// past the measured size (TALA grows a node whose sides are too short for its ports, and ends
/// the routes on the box it grew, D785), else as measured. An image, an icon and a block keep
/// their measured picture, and so does a fixed-size symbol; a cloud's frame grows to fill its
/// box.
fn drawn_view(view: &View<'_>, b: Option<&LayoutModelNode>, pads: &Pads) -> Drawn {
    let measured = Drawn {
        w: view.w,
        h: view.h,
        frame: view.frame,
    };
    let Some(b) = b else { return measured };
    if view.group
        || view
            .vertex
            .is_some_and(|v| v.img.is_some() || v.icon.is_some())
    {
        return measured;
    }
    // A fixed-size symbol (a junction dot, a fork bar) keeps its size, centred in the box.
    if (b.width <= view.w && b.height <= view.h) || is_symbol(&view.shape) {
        return measured;
    }
    let w = naiad_core::jsnum::max(view.w, b.width);
    let h = naiad_core::jsnum::max(view.h, b.height);
    Drawn {
        w,
        h,
        frame: grown_frame(view, w, h, pads),
    }
}

/// An end at a fixed-size symbol in a box the layout grew (D785): the side of the box can be
/// far from the symbol, so the end goes straight from there to the symbol's outline.
fn symbol_end(p: RoutePoint, view: &View<'_>, b: &LayoutModelNode, pads: &Pads) -> RoutePoint {
    let polygons =
        shape_outline(&view.shape, view.w, view.h, &pads.framed(view.frame)).unwrap_or_default();
    let local = (p.x - b.x, p.y - b.y);
    let s = naiad_core::shared::shapes::kit::toward_centre(local, &polygons);
    RoutePoint {
        x: p.x - s * local.0,
        y: p.y - s * local.1,
        ..p
    }
}

/// One drawn node or subgraph, measured.
#[allow(missing_docs)]
pub struct View<'a> {
    pub id: String,
    pub ast: String,
    pub group: bool,
    pub shape: String,
    pub label: LabelBox,
    pub w: f64,
    pub h: f64,
    pub dy: f64,
    pub dx: f64,
    pub frame: Option<shapes::Frame>,
    pub style: Rc<CheckedStyle>,
    pub classes: Vec<String>,
    pub parent: Option<String>,
    pub depth: usize,
    pub order: Option<usize>,
    pub vertex: Option<&'a Vertex>,
}

/// A laid-out flowchart.
pub struct FlowLayout<'a> {
    /// The engine's output.
    pub model: LayoutModel,
    /// The measured views the engine laid out.
    pub flow: Prepared<'a>,
    /// The lanes, when the `swimlane` engine laid it out.
    pub lanes: Option<Vec<String>>,
}

/// Measures the model and lays it out with the layered engine.
///
/// # Errors
///
/// When the layout engine refuses the graph.
pub fn layout_flowchart<'a>(
    model: &'a FlowModel,
    config: &FlowchartConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    warnings: &mut Vec<Diagnostic>,
) -> Result<FlowLayout<'a>, LayoutError> {
    layout_flowchart_in(model, config, theme, measurer, &PX_PROFILE, None, warnings)
}

/// [`layout_flowchart`] in the lengths of a unit profile (the cell profile lays out in
/// character cells for text output), fitting `available_width` when given.
///
/// # Errors
///
/// When the layout engine refuses the graph.
pub fn layout_flowchart_in<'a>(
    model: &'a FlowModel,
    config: &FlowchartConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    units: &UnitProfile,
    available_width: Option<f64>,
    warnings: &mut Vec<Diagnostic>,
) -> Result<FlowLayout<'a>, LayoutError> {
    let mut flow = prepare(model, config, theme, measurer, units, warnings);
    warnings.extend(theme.inline().take());
    flow.graph.available_width = available_width;
    let engine = theme.engine();
    let paths = model.edges.iter().map(|e| (e.id.as_str(), &e.path));
    apply_path_controls(&mut flow.graph, engine, paths, warnings);
    let mut laid = naiad_core::layout::layout_with(engine, &flow.graph)?;
    laid.report(warnings);
    // Its warnings at layout, once per layout.
    let lanes = matches!(engine, naiad_core::layout::GraphEngine::Swimlane(_)).then(|| {
        let lanes = lanes::lanes_of(&laid, &flow);
        lanes::lane_warnings(model, &flow, &lanes, warnings);
        lanes
    });
    Ok(FlowLayout {
        model: laid,
        flow,
        lanes,
    })
}

const THICK: f64 = 3.5;
const DOTTED: &str = "2";

fn cls(names: &[String]) -> String {
    let mut out = String::new();
    for n in names {
        let c: String = n
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if !c.is_empty() {
            out.push(' ');
            out.push_str(&c);
        }
    }
    out
}

fn s(v: impl Into<String>) -> Value {
    Value::Str(v.into())
}

fn n(v: f64) -> Value {
    Value::Num(v)
}

fn node_box<'b>(sc: &Scene<'_, 'b>, id: &str) -> Option<&'b LayoutModelNode> {
    sc.boxes.get(id).copied()
}

/// Moves a route end from the node's box onto the outline of the shape drawn in it.
fn inset(
    p: RoutePoint,
    view: Option<&View<'_>>,
    b: Option<&LayoutModelNode>,
    pads: &Pads,
) -> RoutePoint {
    let (Some(view), Some(b)) = (view, b) else {
        return p;
    };
    if view.group {
        return p;
    }
    if (b.width > view.w + 1.0 || b.height > view.h + 1.0) && is_symbol(&view.shape) {
        return symbol_end(p, view, b, pads);
    }
    let drawn = drawn_view(view, Some(b), pads);
    let dx = p.x - b.x;
    let dy = p.y - b.y;
    if (dy.abs() - b.height / 2.0).abs() < 0.5 {
        let side = if dy < 0.0 { 0 } else { 2 };
        let a = outline_inset(view, &drawn, side, dx, pads) + (b.height - drawn.h) / 2.0;
        return RoutePoint {
            y: p.y + if side == 0 { a } else { -a },
            ..p
        };
    }
    if (dx.abs() - b.width / 2.0).abs() < 0.5 {
        let side = if dx < 0.0 { 3 } else { 1 };
        let a = outline_inset(view, &drawn, side, dy, pads) + (b.width - drawn.w) / 2.0;
        return RoutePoint {
            x: p.x + if side == 3 { a } else { -a },
            ..p
        };
    }
    p
}

struct Slot {
    id: String,
    stroke: String,
    fill: Option<String>,
}

struct NodePaint {
    font: String,
    font_size: String,
    fill: String,
    stroke: String,
    plain_stroke: Option<String>,
    text: String,
    stroke_width: String,
    line: String,
    arrow: String,
    shadow: Option<String>,
}

struct ClusterPaint {
    fill: String,
    stroke: String,
    stroke_width: String,
    text: String,
}

struct Paint {
    heads: Heads,
    node: NodePaint,
    /// The solid symbols' ink (`flowchartSymbolColor`), set only where the theme paints them.
    symbol: Option<String>,
    cluster: Option<ClusterPaint>,
    collapsed_line: Option<String>,
    lane_stroke: Option<String>,
    border: Vec<String>,
    bkg: Vec<String>,
    edge_label: Option<(String, String)>,
}

impl Paint {
    fn slot_of(&self, view: &View<'_>) -> Option<Slot> {
        self.slot_at(view.order?)
    }

    fn slot_at(&self, order: usize) -> Option<Slot> {
        if self.border.is_empty() {
            return None;
        }
        let slot = order % self.border.len();
        Some(Slot {
            id: format!("color-{slot}"),
            stroke: self.border[slot].to_owned(),
            fill: (!self.bkg.is_empty()).then(|| self.bkg[order % self.bkg.len()].to_owned()),
        })
    }
}

/// Every theme variable the body uses, looked up before the root is written.
fn paints(theme: &Theme, flow: &Prepared<'_>, lanes: bool) -> Paint {
    let heads = arrowheads(theme);
    let node = NodePaint {
        font: theme.font(),
        font_size: theme.length("fontSize"),
        fill: theme.color("mainBkg"),
        stroke: theme.outline("nodeBorder"),
        plain_stroke: (theme.gradient() && flow.nodes.iter().any(|v| uses_plain(&v.shape)))
            .then(|| theme.color("nodeBorder")),
        text: theme.color("nodeTextColor"),
        stroke_width: theme.length("strokeWidth"),
        line: theme.color("lineColor"),
        arrow: theme.color("arrowheadColor"),
        shadow: (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow")),
    };
    // Under the swimlane engine loose nodes sit in a lane, which flowchart's model does not have.
    let cluster = (!flow.groups.is_empty() || lanes).then(|| ClusterPaint {
        fill: theme.color("clusterBkg"),
        stroke: theme.outline("clusterBorder"),
        stroke_width: theme.length("clusterStrokeWidth"),
        text: theme.color("titleColor"),
    });
    let collapsed_line = flow
        .nodes
        .iter()
        .any(|v| v.shape == "collapsedGroup")
        .then(|| theme.color("clusterBorder"));
    let lane_stroke = lanes.then(|| theme.color("clusterBorder"));
    let border = theme.palette("borderColorArray");
    let bkg = theme.palette("bkgColorArray");
    let edge_label = flow.edges.iter().any(|e| e.label.width > 0.0).then(|| {
        (
            theme.color("flowchartEdgeLabelBackground"),
            theme.color("flowchartEdgeLabelColor"),
        )
    });
    // Read last, after the edge label's colours, as upstream's `paints` reads it (D909).
    // The solid symbols (filled and framed circles, fork bars) take the edges' colour where the
    // theme sets `flowchartSymbolColor` (D909): `currentColor` is unset.
    let symbol = (flow.nodes.iter().any(|v| is_solid(&v.shape))
        && theme.value("flowchartSymbolColor") != "currentColor")
        .then(|| theme.color("flowchartSymbolColor"));
    Paint {
        heads,
        node,
        symbol,
        cluster,
        collapsed_line,
        lane_stroke,
        border,
        bkg,
        edge_label,
    }
}

/// How a render runs.
pub struct RenderContext<'a> {
    /// The theme the styles come from.
    pub theme: &'a Theme,
    /// The `flowchart` config section.
    pub config: &'a FlowchartConfig,
    /// The SVG element's id, which scopes the styles.
    pub id: &'a str,
    /// How links and images are checked.
    pub security_level: SecurityLevel,
    /// Extra URL schemes allowed in links.
    pub link_schemes: Option<&'a [String]>,
    /// Measures the front-matter title.
    pub measurer: &'a dyn Measurer,
}

struct Scene<'a, 'b> {
    w: SvgWriter,
    layout: &'b LayoutModel,
    flow: &'b Prepared<'a>,
    ctx: &'b RenderContext<'b>,
    paint: Paint,
    warnings: &'b mut Vec<Diagnostic>,
    lanes: Option<&'b [String]>,
    subgraph_count: usize,
    /// The laid-out box of each node id (the first, as a scan would find it).
    boxes: HashMap<&'b str, &'b LayoutModelNode>,
    /// The route of each edge id (the first, as a scan would find it).
    routes: HashMap<&'b str, &'b LayoutModelEdge>,
    /// The highest `@{ step }` of the diagram; 0 when no edge is stepped.
    step_count: u64,
    /// `flowchart.stepDuration` in seconds.
    step_duration: f64,
    /// The `data-p` scope of the stepped edges' reduced-motion rules.
    step_scope: String,
    /// The drawn routes of every edge, when the step badges need them before drawing.
    edge_geoms: Option<HashMap<String, EdgeGeom>>,
}

/// An edge's drawn route: its path and the points it runs through, both after the nodes' insets.
pub(super) struct EdgeGeom {
    path: RoutePath,
    points: Vec<RoutePoint>,
}

/// The first item of each id: what `items.iter().find()` returns, without a scan per lookup
/// (a scan per node and edge made drawing quadratic in the graph's size).
fn first_by_id<T>(items: &[T], id: impl Fn(&T) -> &str) -> HashMap<&str, &T> {
    let mut map = HashMap::with_capacity(items.len());
    for it in items {
        map.entry(id(it)).or_insert(it);
    }
    map
}

/// Writes the whole `<svg>` document for a laid-out flowchart.
pub fn render_flowchart(
    model: &FlowModel,
    laid: &FlowLayout<'_>,
    ctx: &RenderContext<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let flow = &laid.flow;
    let paint = paints(ctx.theme, flow, laid.lanes.is_some());
    let mut scene = Scene {
        w: SvgWriter::with_line_hops(ctx.theme.line_hops()),
        layout: &laid.model,
        flow,
        ctx,
        paint,
        warnings,
        lanes: laid.lanes.as_deref(),
        subgraph_count: model.subgraphs.len(),
        boxes: first_by_id(&laid.model.nodes, |b| &b.id),
        routes: first_by_id(&laid.model.edges, |r| &r.id),
        step_count: 0,
        step_duration: 1.0,
        step_scope: String::new(),
        edge_geoms: None,
    };
    let steps = step::step_count(model);
    scene.step_count = steps;
    scene.step_duration = step::step_duration(ctx.config.step_duration.as_ref());
    if steps > 0 {
        scene.step_scope = naiad_core::svg::style_scope(ctx.id);
    }
    // v12's `flowchartTitleText`: 18 px in `textColor`, `titleTopMargin` above the drawing (D652).
    let top_margin = length_or(ctx.config.title_top_margin.as_ref(), 25.0);
    let title = naiad_core::shared::document::place_title(
        model.title.as_deref(),
        laid.model.width,
        top_margin,
        ctx.theme,
        18.0,
        ctx.measurer,
    );
    // The title's markdown warning (#1406).
    scene.warnings.extend(ctx.theme.inline().take());
    let ink = title.as_ref().map(|_| ctx.theme.color("textColor"));
    let pad = match &ctx.config.diagram_padding {
        naiad_core::config::ConfigLength::Px(v) => *v,
        naiad_core::config::ConfigLength::Refused(v) => length_or(Some(v), 8.0),
        naiad_core::config::ConfigLength::Unset => 8.0,
    };
    let view_box = naiad_core::shared::document::titled_view_box(
        laid.model.width,
        laid.model.height,
        title.as_ref(),
        pad,
    );
    // The step badges and the edge geometry they are placed by, drawn with the edges below.
    let badges = if steps > 0 && truthy_config(ctx.config.step_numbers.as_ref()) {
        let geoms = edge_geoms(&scene);
        let badges = step::place_badges(
            flow,
            &scene.boxes,
            &scene.routes,
            &geoms,
            &scene.paint.node.line,
            ctx.theme,
            PX_PROFILE.builder.label_patch,
        );
        scene.edge_geoms = Some(geoms);
        badges
    } else {
        Vec::new()
    };
    let view_box = step::expand_view_box(view_box, &badges);
    open_root(&mut scene, model, view_box);
    if scene.paint.cluster.is_some() {
        draw_clusters(&mut scene);
    }
    let edge_paths = Attrs::new()
        .with("class", s("edgePaths"))
        .with("fill", s("none"))
        .with("stroke", s(scene.paint.node.line.clone()))
        .with("stroke-width", s(scene.paint.node.stroke_width.clone()))
        .with("stroke-linecap", s("round"));
    scene.w.open("g", &edge_paths);
    for e in &flow.edges {
        draw_edge(&mut scene, e);
    }
    scene.w.close();
    scene.w.open("g", &[("class", Some(s("edgeLabels")))]);
    if scene.paint.edge_label.is_some() {
        for e in &flow.edges {
            draw_edge_label(&mut scene, e);
        }
    }
    scene.w.close();
    let mut tips: HashMap<&str, &str> = HashMap::new();
    for (id, tip) in &model.tooltips {
        tips.insert(id, tip);
    }
    scene.w.open(
        "g",
        &[
            ("class", Some(s("nodes"))),
            ("fill", Some(s(scene.paint.node.text.clone()))),
        ],
    );
    for view in &flow.nodes {
        draw_node(&mut scene, view, tips.get(view.id.as_str()).copied());
    }
    scene.w.close();
    step::draw_badges(&mut scene.w, &badges);
    if let (Some(title), Some(ink)) = (title, ink) {
        let attrs = Attrs::new()
            .with("class", s("flowchartTitleText"))
            .with("fill", s(ink))
            .with("font-size", n(18.0));
        scene.w.label(&title.label, title.x, title.y, &attrs);
    }
    scene.w.close();
    scene.w.finish()
}

/// A config number as JavaScript arithmetic reads it: a number, or a numeric string's number;
/// `fallback` for a missing one.
fn length_or(v: Option<&Json>, fallback: f64) -> f64 {
    match v {
        None | Some(Json::Null) => fallback,
        Some(Json::Number(n)) => n.as_f64().unwrap_or(fallback),
        Some(Json::String(s)) => naiad_core::config::length::numeric(s).unwrap_or(f64::NAN),
        Some(Json::Bool(b)) => f64::from(u8::from(*b)),
        Some(_) => f64::NAN,
    }
}

/// Every drawn edge's route, with the insets its ends take (`precomputeEdgePaths`).
fn edge_geoms(sc: &Scene<'_, '_>) -> HashMap<String, EdgeGeom> {
    let mut out = HashMap::new();
    for e in &sc.flow.edges {
        if let Some(geom) = edge_geom(sc, e) {
            out.insert(e.id.clone(), geom);
        }
    }
    out
}

/// The route of one drawn edge, or `None` for an edge with no route or an invisible one.
fn edge_geom(sc: &Scene<'_, '_>, e: &EdgeView<'_>) -> Option<EdgeGeom> {
    let route = sc.routes.get(e.id.as_str()).copied()?;
    if route.points.len() <= 1 || e.edge.stroke == "invisible" {
        return None;
    }
    let mut points = route.points.clone();
    let last = points.len() - 1;
    let pads = &sc.flow.pads;
    points[0] = inset(
        points[0],
        sc.flow.view(&e.source),
        node_box(sc, &e.source),
        pads,
    );
    points[last] = inset(
        points[last],
        sc.flow.view(&e.target),
        node_box(sc, &e.target),
        pads,
    );
    let curve = if e.source == e.target {
        edges::Curve::Rounded
    } else {
        e.curve
    };
    let path = edge_path_through(
        route,
        points.clone(),
        curve,
        marker_trim(e.start, &sc.paint.heads),
        marker_trim(e.end, &sc.paint.heads),
    );
    Some(EdgeGeom { path, points })
}

fn open_root(sc: &mut Scene<'_, '_>, model: &FlowModel, view_box: [f64; 4]) {
    let font = sc.paint.node.font.clone();
    let font_size = sc.paint.node.font_size.clone();
    naiad_core::svg::open_root_full(
        &mut sc.w,
        &naiad_core::svg::Root {
            class: "mermaid-flowchart",
            roledescription: "flowchart",
            view_box,
            use_max_width: sc.ctx.config.use_max_width,
            id: sc.ctx.id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
            theme: sc.ctx.theme,
            font_family: &font,
            font_size: Some(&font_size),
        },
        &[],
        sc.step_count > 0,
    );
}

fn text_element(w: &mut SvgWriter, tag: &'static str, text: &str, id: Option<String>) {
    w.open(tag, &[("id", id.map(Value::Str))]);
    w.text(text);
    w.close();
}

fn draw_clusters(sc: &mut Scene<'_, '_>) {
    sc.w.open("g", &[("class", Some(s("clusters")))]);
    if let Some(lanes) = sc.lanes {
        // Lanes the engine made (the default lane for loose nodes) have no subgraph. v12 gives
        // the default lane the slot after every subgraph's, so it never takes the first one.
        let mut made = sc.subgraph_count;
        for id in lanes {
            if sc.flow.view(id).is_some() {
                continue;
            }
            if let Some(b) = sc.layout.groups.iter().find(|b| b.id == *id) {
                draw_lane(sc, id, b, None, Some(made));
                made += 1;
            }
        }
        for g in &sc.flow.groups {
            let Some(b) = sc.layout.groups.iter().find(|b| b.id == g.id) else {
                continue;
            };
            if lanes.contains(&g.id) {
                draw_lane(sc, &g.id, b, Some(g), g.order);
            } else {
                draw_plain_cluster(sc, g, b);
            }
        }
    } else {
        for g in &sc.flow.groups {
            if let Some(b) = sc.layout.groups.iter().find(|b| b.id == g.id) {
                draw_plain_cluster(sc, g, b);
            }
        }
    }
    sc.w.close();
}

/// A lane as v12's swimlane cluster: `rect.swimlane-body` and `rect.swimlane-title`, both
/// filled `clusterBkg` (D768) and stroked `clusterBorder`, then the label, centred in the band and
/// turned −90° when the band is on the left. `view` is `None` for a lane the engine made.
fn draw_lane(
    sc: &mut Scene<'_, '_>,
    id: &str,
    b: &naiad_core::layout::LayoutModelGroup,
    view: Option<&View<'_>>,
    order: Option<usize>,
) {
    let cluster = sc.paint.cluster.as_ref().expect("checked");
    let slot = order.and_then(|o| sc.paint.slot_at(o));
    let parts = lanes::lane_box(b, sc.layout.direction);
    let head = Attrs::new()
        .with(
            "class",
            s(format!(
                "cluster swimlane{}",
                cls(view.map_or(&[][..], |v| &v.classes[..]))
            )),
        )
        .with("data-id", s(id))
        .with("data-ast", view.map(|v| s(v.ast.clone())))
        .with("data-color-id", slot.as_ref().map(|x| s(x.id.clone())));
    sc.w.open("g", &head);
    let paint_of = |rect: [f64; 4], class: &str, fill: String| {
        let mut a = Attrs::new()
            .with("class", s(class))
            .with("x", n(rect[0]))
            .with("y", n(rect[1]))
            .with("width", n(rect[2]))
            .with("height", n(rect[3]))
            .with(
                "fill",
                s(slot.as_ref().and_then(|x| x.fill.clone()).unwrap_or(fill)),
            )
            .with(
                "stroke",
                slot.as_ref()
                    .map(|x| x.stroke.clone())
                    .or_else(|| sc.paint.lane_stroke.clone())
                    .map(Value::Str),
            )
            .with("stroke-width", s(cluster.stroke_width.clone()));
        if let Some(v) = view {
            a = a.spread(&v.style.shape);
        }
        a
    };
    let body = paint_of(parts.body, "swimlane-body", cluster.fill.clone());
    let title = paint_of(parts.title, "swimlane-title", cluster.fill.clone());
    sc.w.outline("group", "rect", &body);
    sc.w.outline("group", "rect", &title);
    if let Some(v) = view {
        let (x, y) = (b.title.x, b.title.y);
        let fill = v.style.shape.str("fill");
        let ink = fill.and_then(|f| sc.ctx.theme.ink(f));
        let label = Attrs::new()
            .with("class", s("cluster-label swimlane-label"))
            .with(
                "transform",
                parts
                    .turned
                    .then(|| s(naiad_core::svg::rotate(-90.0, Some((x, y))))),
            )
            .with(
                "fill",
                s(ink.map_or_else(|| cluster.text.clone(), str::to_owned)),
            )
            .spread(&v.style.text);
        sc.w.label(&v.label, x, y, &label);
    }
    sc.w.close();
}

fn draw_plain_cluster(
    sc: &mut Scene<'_, '_>,
    g: &View<'_>,
    b: &naiad_core::layout::LayoutModelGroup,
) {
    let cluster = sc.paint.cluster.as_ref().expect("checked");
    let fill = g.style.shape.str("fill");
    let slot = sc.paint.slot_of(g);
    let head = Attrs::new()
        .with("class", s(format!("cluster{}", cls(&g.classes))))
        .with("data-id", s(g.id.clone()))
        .with("data-ast", s(g.ast.clone()))
        .with("data-color-id", slot.as_ref().map(|x| s(x.id.clone())));
    sc.w.open("g", &head);
    let rect = Attrs::new()
        .with("x", n(b.x - b.width / 2.0))
        .with("y", n(b.y - b.height / 2.0))
        .with("width", n(b.width))
        .with("height", n(b.height))
        .with(
            "fill",
            s(slot
                .as_ref()
                .and_then(|x| x.fill.clone())
                .unwrap_or_else(|| cluster.fill.clone())),
        )
        .with(
            "stroke",
            s(slot
                .as_ref()
                .map_or_else(|| cluster.stroke.clone(), |x| x.stroke.clone())),
        )
        .with("stroke-width", s(cluster.stroke_width.clone()))
        .with("filter", sc.paint.node.shadow.clone().map(Value::Str))
        .spread(&g.style.shape);
    sc.w.outline("group", "rect", &rect);
    let ink = fill.and_then(|f| sc.ctx.theme.ink(f));
    let label = Attrs::new()
        .with("class", s("cluster-label"))
        .with(
            "fill",
            s(ink.map_or_else(|| cluster.text.clone(), str::to_owned)),
        )
        .spread(&g.style.text);
    sc.w.label(&g.label, b.title.x, b.title.y, &label);
    sc.w.close();
}

fn edge_class(e: &crate::model::Edge) -> String {
    let look = if e.stroke == "invisible" {
        " edge-thickness-invisible".to_owned()
    } else {
        format!(
            " edge-thickness-{} edge-pattern-{}",
            if e.stroke == "thick" {
                "thick"
            } else {
                "normal"
            },
            if e.stroke == "dotted" {
                "dotted"
            } else {
                "solid"
            }
        )
    };
    let animated = e.animate == Some(true) || e.animation.as_deref().is_some_and(|a| !a.is_empty());
    let animation = if animated {
        format!(
            " edge-animation-{}",
            e.animation.as_deref().unwrap_or("fast")
        )
    } else {
        String::new()
    };
    format!("edge flowchart-link{look}{animation}{}", cls(&e.classes))
}

fn draw_edge(sc: &mut Scene<'_, '_>, e: &EdgeView<'_>) {
    let edge = e.edge;
    let head = Attrs::new()
        .with("class", s(edge_class(edge)))
        .with("data-id", s(edge.id.clone()))
        .with("data-ast", s(edge.ast.clone()));
    sc.w.open("g", &head);
    let geom = match &sc.edge_geoms {
        Some(geoms) => geoms.get(e.id.as_str()).map(|g| &g.path).cloned(),
        None => edge_geom(sc, e).map(|g| g.path),
    };
    if let Some(path) = geom {
        let animated = naiad_core::shared::document::animate_edge(
            &mut sc.w,
            edge.animate == Some(true),
            edge.animation.as_deref(),
        );
        let mut attrs = Attrs::new()
            .with("d", s(path.d.clone()))
            .with("stroke-width", (edge.stroke == "thick").then_some(n(THICK)))
            .with(
                "stroke-dasharray",
                (edge.stroke == "dotted").then(|| s(DOTTED)),
            )
            .with(
                "stroke-linecap",
                (edge.stroke == "dotted" && !animated).then(|| s("butt")),
            )
            .spread(&e.style.shape);
        if animated {
            // The moving dashes replace the edge's own pattern and any `linkStyle` one, as in v12.
            attrs = attrs
                .with(
                    "stroke-dasharray",
                    s(naiad_core::shared::document::ANIMATED_DASH),
                )
                .with("stroke-dashoffset", None);
        }
        let attrs = attrs.with("fill", s("none"));
        sc.w.outline("edge", "path", &attrs);
        let head_paint = Attrs::new()
            .with(
                "fill",
                s(e.style
                    .shape
                    .str("stroke")
                    .map_or_else(|| sc.paint.node.arrow.clone(), str::to_owned)),
            )
            .with("opacity", e.style.shape.get("opacity").cloned())
            .with("fill-opacity", e.style.shape.get("stroke-opacity").cloned());
        let heads = sc.paint.heads;
        marker(
            &mut sc.w,
            e.start,
            &End {
                x: path.sx,
                y: path.sy,
                dx: path.sdx,
                dy: path.sdy,
            },
            &head_paint,
            &heads,
            false,
        );
        marker(
            &mut sc.w,
            e.end,
            &End {
                x: path.ex,
                y: path.ey,
                dx: path.edx,
                dy: path.edy,
            },
            &head_paint,
            &heads,
            false,
        );
        if sc.step_count > 0
            && let Some(step) = step::safe_step(edge.step)
        {
            let color = e
                .style
                .shape
                .str("stroke")
                .unwrap_or(&sc.paint.node.line)
                .to_owned();
            step::draw_step_marks(
                &mut sc.w,
                &StepMarks {
                    step,
                    count: sc.step_count,
                    step_duration: sc.step_duration,
                    d: &path.d,
                    color: &color,
                    scope: &sc.step_scope,
                    opacity: e.style.shape.str("opacity"),
                    stroke_opacity: e.style.shape.str("stroke-opacity"),
                },
            );
        }
    }
    sc.w.close();
}

/// An edge's label as a tag, bordered in the edge's own stroke (D626, D627).
fn draw_edge_label(sc: &mut Scene<'_, '_>, e: &EdgeView<'_>) {
    let Some(at) = sc.routes.get(e.id.as_str()).and_then(|r| r.label) else {
        return;
    };
    if e.label.width == 0.0 {
        return;
    }
    let (fill, text) = sc.paint.edge_label.clone().expect("checked");
    let own = Attrs::new().with("fill", s(text)).spread(&e.style.text);
    let stroke = e
        .style
        .shape
        .get("stroke")
        .cloned()
        .unwrap_or_else(|| s(sc.paint.node.line.clone()));
    naiad_core::shared::graph::edge_label(
        &mut sc.w,
        &e.label,
        (at.x, at.y),
        &e.edge.id,
        &naiad_core::shared::graph::TagPaint {
            fill: Some(s(fill)),
            stroke: Some(stroke),
            text: &own,
            patch: PX_PROFILE.builder.label_patch,
        },
    );
}

fn draw_node(sc: &mut Scene<'_, '_>, view: &View<'_>, tip: Option<&str>) {
    let Some(b) = node_box(sc, &view.id) else {
        return;
    };
    let v = view.vertex;
    let slot = sc.paint.slot_of(view);
    let class = if view.shape == "collapsedGroup" {
        "node cluster collapsed"
    } else {
        "node default"
    };
    let head = Attrs::new()
        .with("class", s(format!("{class}{}", cls(&view.classes))))
        .with("data-id", s(view.id.clone()))
        .with("data-ast", s(view.ast.clone()))
        .with("data-color-id", slot.as_ref().map(|x| s(x.id.clone())))
        .with("transform", s(translate(b.x, b.y)))
        // The pointer cursor of a clickable node (#355, D605).
        .with(
            "cursor",
            view.classes
                .iter()
                .any(|c| c == "clickable")
                .then(|| s("pointer")),
        );
    sc.w.open("g", &head);
    if let Some(tip) = tip {
        text_element(&mut sc.w, "title", tip, None);
    }
    let href = v
        .and_then(|v| v.link.as_deref())
        .and_then(|l| check_url(l, sc.ctx.security_level, sc.ctx.link_schemes, sc.warnings));
    if let Some(href) = &href {
        let target = check_link_target(v.and_then(|v| v.link_target.as_deref()), sc.warnings);
        sc.w.open(
            "a",
            &[
                ("href", Some(s(href.clone()))),
                ("target", target.map(Value::Str)),
            ],
        );
    }
    // A solid symbol's outline is the theme's symbol ink, unless a slot or the author's style
    // paints the node (upstream's `themeOwn`).
    let own = sc.paint.symbol.as_deref().filter(|_| is_solid(&view.shape));
    let bare = slot.is_none() && view.style.shape.is_empty();
    let shape_attrs = Attrs::new()
        .with(
            "fill",
            s(slot
                .as_ref()
                .and_then(|x| x.fill.clone())
                .unwrap_or_else(|| sc.paint.node.fill.clone())),
        )
        .with(
            "stroke",
            s(slot
                .as_ref()
                .map(|x| x.stroke.clone())
                .or_else(|| own.map(str::to_owned))
                .unwrap_or_else(|| sc.paint.node.stroke.clone())),
        )
        .with("stroke-width", s(sc.paint.node.stroke_width.clone()))
        .with("filter", sc.paint.node.shadow.clone().map(Value::Str))
        .spread(&view.style.shape);
    let mut line_attrs = Attrs::new()
        .with("stroke", shape_attrs.get("stroke").cloned())
        .with("stroke-width", shape_attrs.get("stroke-width").cloned());
    if let Some(ink) = own
        && bare
    {
        // A solid symbol's inner lines are ink too (upstream's `nodeAttrs`, which returns here).
        line_attrs = Attrs::new()
            .with("stroke", s(ink))
            .with("stroke-width", s(sc.paint.node.stroke_width.clone()));
    } else {
        if let Some(cl) = &sc.paint.collapsed_line
            && view.shape == "collapsedGroup"
        {
            line_attrs = match &slot {
                Some(x) => Attrs::new().with("stroke", s(x.stroke.clone())),
                None => Attrs::new().with("stroke", s(cl.clone())),
            };
        }
        if let Some(plain) = &sc.paint.node.plain_stroke
            && line_attrs.str("stroke") == Some(sc.paint.node.stroke.as_str())
            && uses_plain(&view.shape)
        {
            line_attrs.set("stroke", s(plain.clone()));
        }
    }
    let img = v.and_then(|v| v.img.as_deref());
    let icon = v.and_then(|v| v.icon.as_deref());
    if let Some(url) = img {
        assets::draw_image(&mut sc.w, view, url, sc.ctx.security_level, sc.warnings);
    } else if icon.is_some() {
        // The glyph takes the author's stroke, else nodeBorder (`node.stroke`, the gradient
        // under neo).
        let paint = view
            .style
            .shape
            .str("stroke")
            .unwrap_or(&sc.paint.node.stroke)
            .to_owned();
        assets::draw_icon(
            &mut sc.w,
            view,
            &shape_attrs,
            &paint,
            sc.ctx.theme,
            sc.flow.pads.pad,
        );
        sc.warnings.extend(sc.ctx.theme.inline().take());
    } else {
        let drawn = drawn_view(view, Some(b), &sc.flow.pads);
        draw_shape(
            &view.shape,
            &mut sc.w,
            drawn.w,
            drawn.h,
            &shape_attrs,
            &line_attrs,
            &sc.flow.pads.framed(drawn.frame),
        );
    }
    let fill = view.style.shape.str("fill");
    let ink = match fill {
        Some(f) if shape_filled(&view.shape) && img.is_none() && icon.is_none() => {
            sc.ctx.theme.ink(f).map(s)
        }
        _ => None,
    };
    let label = Attrs::new().with("fill", ink).spread(&view.style.text);
    sc.w.label(&view.label, view.dx, view.dy, &label);
    if href.is_some() {
        sc.w.close();
    }
    sc.w.close();
}
