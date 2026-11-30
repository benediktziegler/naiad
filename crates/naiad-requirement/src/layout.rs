// Ported from @mermaid-js/diagram-requirement 13.0.0-alpha.1, `src/layout/prepare.ts`,
// `src/layout/metrics.ts`, `src/layout/layout.ts` and `src/labels.ts`, in px and in text cells.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Measures the model into boxes and relation labels, builds the graph the layout engine gets,
//! and lays it out with the theme's engine.

use std::collections::HashMap;
use std::rc::Rc;

use naiad_core::Diagnostic;
use naiad_core::layout::units::{EngineMetrics, PX_PROFILE, UnitProfile};
use naiad_core::layout::{
    Dir, EdgeHeads, EdgeRouting, EndMarker, LayoutEdge, LayoutError, LayoutGraph, LayoutModel, LayoutNode,
    LayoutSpacing, Size,
};
use naiad_core::preprocess::js_trim;
use naiad_core::svg::{CheckedStyle, check_style};
use naiad_core::text::{
    Font, Inline, LabelBox, LabelOptions, Measurer, Style, font_size_px, layout_label,
    layout_label_with,
};
use naiad_core::theme::Theme;

use crate::model::{BoxFields, Relation, ReqBox, RequirementModel};
use crate::render::route::Curve;

/// The requirement diagram's px metrics (upstream `REQUIREMENT_METRICS`).
pub mod metrics {
    /// Added to the widest line for the box's width, and to the text's height.
    pub const PADDING: f64 = 20.0;
    /// Between the name and the first body line; the divider sits in it.
    pub const GAP: f64 = 20.0;
    /// Body lines start this far in from the box's left side.
    pub const BODY_INSET: f64 = 10.0;
    /// How far the divider's right end is lifted under the gradient.
    pub const DIVIDER_LIFT: f64 = 0.01;
    /// The dash of every relation but `contains`.
    pub const DASH: &str = "10,7";
    /// The open chevron at the target: length back and width across.
    pub const CHEVRON: (f64, f64) = (20.0, 20.0);
    /// The `contains` circle at the source: its centre out from the outline, its radius.
    pub const CIRCLE: (f64, f64) = (10.0, 9.0);
    /// The classic marker strokes' width.
    pub const MARKER_STROKE: f64 = 1.0;
    /// The most a theme's marker stroke is taken at.
    pub const MAX_MARKER_STROKE: f64 = 8.0;
    /// The most a theme's chevron scale is taken at.
    pub const MAX_ARROW_SCALE: f64 = 2.0;
    /// Between boxes in a rank, and between ranks.
    pub const SPACING: f64 = 50.0;
    /// Above the front-matter title.
    pub const TITLE_MARGIN: f64 = 25.0;
    /// Around the drawing.
    pub const VIEW_BOX_PADDING: f64 = 8.0;
    /// Room left and right of a relation label on its chip.
    pub const LABEL_PAD: f64 = 4.0;
    /// A font size a style sets is taken below this, in px.
    pub const MAX_FONT_SIZE: f64 = 1000.0;
    /// A body line's value is cut to this many cells in text output.
    pub const CELL_VALUE: f64 = 40.0;
    /// Cells the `contains` mark takes across a vertical line.
    pub const CELL_CONTAINS_WIDTH: f64 = 3.0;
    /// The least rank gap in cells.
    pub const CELL_RANK: f64 = 6.0;
}

use metrics as m;

/// The marker geometry a theme gives: the strokes' width and the chevron's scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarkerGeometry {
    /// The marker strokes' width.
    pub stroke: f64,
    /// The chevron's scale.
    pub arrow_scale: f64,
}

fn within(v: f64, max: f64, fallback: f64) -> f64 {
    if v.is_finite() && v >= 0.0 {
        v.min(max)
    } else {
        fallback
    }
}

/// The marker geometry a theme gives (`relationStrokeWidth`, `relationArrowScale`), each taken
/// at no more than its cap; a chevron scale of 0 draws v12's.
pub fn marker_geometry(theme: &Theme) -> MarkerGeometry {
    let scale = theme.number("relationArrowScale");
    MarkerGeometry {
        stroke: within(
            theme.number("relationStrokeWidth"),
            m::MAX_MARKER_STROKE,
            m::MARKER_STROKE,
        ),
        arrow_scale: if scale > 0.0 {
            within(scale, m::MAX_ARROW_SCALE, 1.0)
        } else {
            1.0
        },
    }
}

/// The drawn extent of a marker, stroke included: (length, width).
fn marker_extent(contains: bool, g: MarkerGeometry) -> (f64, f64) {
    if contains {
        let r = m::CIRCLE.1 + g.stroke / 2.0;
        return (m::CIRCLE.0 + r, 2.0 * r);
    }
    let k = g.arrow_scale;
    let length = m::CHEVRON.0 * k;
    let width = m::CHEVRON.1 * k;
    let stroke = g.stroke * k;
    let leg = length.hypot(width / 2.0);
    (
        length + (stroke / 2.0) * (width / 2.0) / leg,
        width + stroke * length / leg,
    )
}

/// The room a marker takes out from its box along the line, and across it.
fn marker_room(g: MarkerGeometry) -> EndMarker {
    let a = marker_extent(false, g);
    let c = marker_extent(true, g);
    let up = |v: f64| ((v * 1e9).round() / 1e9).ceil();
    EndMarker {
        length: up(a.0.max(c.0)),
        width: up(a.1.max(c.1)),
    }
}

/// v12's curve names; any other name is an S-curve.
pub fn requirement_curve(curve: &str) -> Curve {
    match curve {
        "linear" => Curve::Linear,
        "step" => Curve::Step,
        "stepBefore" => Curve::StepBefore,
        "stepAfter" => Curve::StepAfter,
        "rounded" => Curve::Rounded,
        _ => Curve::Curved,
    }
}

/// `<<text>>`, as v12 wrote it (entities, decoded by the label layout).
pub fn angled(text: &str) -> String {
    format!("&lt;&lt;{text}&gt;&gt;")
}

/// Which part of a box a line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// `<<Kind>>`.
    Kind,
    /// The name.
    Name,
    /// `ID: …`.
    Id,
    /// `Text: …`.
    Text,
    /// `Risk: …`.
    Risk,
    /// `Verification: …`.
    Verification,
    /// `Type: …`.
    Type,
    /// `Doc Ref: …`.
    DocRef,
}

impl Part {
    /// The line's class.
    pub fn class(self) -> &'static str {
        match self {
            Part::Kind => "kind",
            Part::Name => "name",
            Part::Id => "id",
            Part::Text => "text",
            Part::Risk => "risk",
            Part::Verification => "verification",
            Part::Type => "type",
            Part::DocRef => "docRef",
        }
    }
}

/// v12's head and body lines, in order: an empty field draws nothing.
pub fn lines_of(b: &ReqBox) -> (String, Vec<(Part, String)>) {
    let (kind, fields): (&str, Vec<(Part, &str, &str)>) = match &b.fields {
        BoxFields::Requirement {
            kind,
            requirement_id,
            text,
            risk,
            verify_method,
        } => (
            kind,
            vec![
                (Part::Id, "ID", requirement_id),
                (Part::Text, "Text", text),
                (Part::Risk, "Risk", risk),
                (Part::Verification, "Verification", verify_method),
            ],
        ),
        BoxFields::Element { ty, doc_ref } => (
            "Element",
            vec![(Part::Type, "Type", ty), (Part::DocRef, "Doc Ref", doc_ref)],
        ),
    };
    let body = fields
        .into_iter()
        .filter(|(_, _, v)| !v.is_empty())
        .map(|(part, key, v)| (part, format!("{key}: {v}")))
        .collect();
    (angled(kind), body)
}

/// One line of a box.
#[derive(Debug, Clone)]
pub struct Line {
    /// Which part it is.
    pub part: Part,
    /// Its label.
    pub label: LabelBox,
    /// From the box's left side.
    pub x: f64,
    /// From the box's top.
    pub y: f64,
    /// Centred (the head) or from the left (the body).
    pub centred: bool,
    /// In text output, the cells each label line is cut to.
    pub cuts: Option<Vec<f64>>,
}

/// A measured box.
#[derive(Debug, Clone)]
pub struct BoxView<'a> {
    /// Its AST id, also its layout id.
    pub id: String,
    /// The box.
    pub item: &'a ReqBox,
    /// Its checked style.
    pub style: Rc<CheckedStyle>,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// Its lines.
    pub lines: Vec<Line>,
    /// Where the divider runs down from the top, with a body.
    pub divider: Option<f64>,
}

/// A drawn relation.
#[derive(Debug, Clone)]
pub struct RelationView<'a> {
    /// Its AST id, also its layout id.
    pub id: String,
    /// v12's `data-id`: `<src>-<dst>-<index>`.
    pub data_id: String,
    /// The relation.
    pub relation: &'a Relation,
    /// Source layout id.
    pub source: String,
    /// Target layout id.
    pub target: String,
    /// `<<kind>>`.
    pub label: LabelBox,
    /// A `contains` relation: the circle at the source, solid; else the chevron at the
    /// target, dashed.
    pub contains: bool,
}

/// The measured model and the graph the layout engine gets.
pub struct Prepared<'a> {
    /// The graph handed to the engine.
    pub graph: LayoutGraph,
    /// Requirements, then elements.
    pub boxes: Vec<BoxView<'a>>,
    /// Relations whose ends exist.
    pub relations: Vec<RelationView<'a>>,
    /// The curve lines are drawn with.
    pub curve: Curve,
    /// The px marker geometry (none in text output).
    pub markers: Option<MarkerGeometry>,
    /// The front-matter title.
    pub title: Option<LabelBox>,
}

/// A laid-out requirement diagram.
pub struct RequirementLayout<'a> {
    /// The engine's output.
    pub model: LayoutModel,
    /// The measured views.
    pub prepared: Prepared<'a>,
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
        Some(s) if s > 0.0 && s < m::MAX_FONT_SIZE => Font {
            size: s,
            ..font.clone()
        },
        _ => font.clone(),
    };
    (f, Style(bits))
}

struct Env<'m> {
    font: Font,
    measurer: &'m dyn Measurer,
    inline: &'m Inline,
    styles: HashMap<String, Rc<CheckedStyle>>,
}

impl Env<'_> {
    fn measure(&self, text: &str, font: &Font, bits: Style) -> LabelBox {
        layout_label_with(
            text,
            font,
            f64::INFINITY,
            self.measurer,
            LabelOptions {
                inline: Some(self.inline),
                markdown: true,
                style: bits,
                keep_words: false,
                ..Default::default()
            },
        )
    }

    fn style_of(&mut self, decls: &[String], warnings: &mut Vec<Diagnostic>) -> Rc<CheckedStyle> {
        let key = decls.join(";");
        if let Some(s) = self.styles.get(&key) {
            return s.clone();
        }
        // The labels measured so far warn first.
        warnings.extend(self.inline.take());
        let style = Rc::new(check_style(decls, warnings));
        self.styles.insert(key, style.clone());
        style
    }
}

/// v12's `requirementBox` in px.
fn box_view<'a>(b: &'a ReqBox, env: &mut Env<'_>, warnings: &mut Vec<Diagnostic>) -> BoxView<'a> {
    let style = env.style_of(&b.styles, warnings);
    let (f, bits) = text_style(&style, &env.font);
    let (kind, body) = lines_of(b);
    let head = [
        (Part::Kind, env.measure(&kind, &f, bits)),
        (
            Part::Name,
            env.measure(&b.name, &f, Style(bits.0 | Style::BOLD.0)),
        ),
    ];
    let body: Vec<(Part, LabelBox)> = body
        .iter()
        .map(|(part, text)| (*part, env.measure(text, &f, bits)))
        .collect();
    let widest = head
        .iter()
        .chain(&body)
        .fold(0.0f64, |w, (_, l)| w.max(l.width));
    let width = widest + m::PADDING;
    let top = (m::PADDING - head[0].1.height / 2.0).max(0.0);
    let mut lines = Vec::new();
    let mut y = top;
    for (part, label) in head {
        let h = label.height;
        lines.push(Line {
            part,
            x: (width - label.width) / 2.0,
            y,
            label,
            centred: true,
            cuts: None,
        });
        y += h;
    }
    let name_bottom = y;
    if !body.is_empty() {
        y += m::GAP;
    }
    let has_body = !body.is_empty();
    for (part, label) in body {
        let h = label.height;
        lines.push(Line {
            part,
            x: m::BODY_INSET,
            y,
            label,
            centred: false,
            cuts: None,
        });
        y += h;
    }
    BoxView {
        id: b.ast.clone(),
        item: b,
        style,
        width,
        height: y - top + m::PADDING,
        lines,
        divider: has_body.then_some(name_bottom + m::GAP - top),
    }
}

/// The text form of a box: the kind and the name centred, the divider row, then the body
/// lines `node_pad.x` in, each value cut to `CELL_VALUE` cells. `x` and `y` count cells from
/// the box's top left, its border included.
fn cell_box_view<'a>(
    b: &'a ReqBox,
    env: &mut Env<'_>,
    units: &UnitProfile,
    warnings: &mut Vec<Diagnostic>,
) -> BoxView<'a> {
    let pad = units.builder.node_pad;
    let style = env.style_of(&b.styles, warnings);
    let font = env.font.clone();
    let (kind, body) = lines_of(b);
    let head = [
        (Part::Kind, env.measure(&kind, &font, Style(0))),
        (Part::Name, env.measure(&b.name, &font, Style(0))),
    ];
    let body: Vec<(Part, LabelBox, Vec<f64>)> = body
        .iter()
        .map(|(part, text)| {
            let label = env.measure(text, &font, Style(0));
            let key = text
                .find(": ")
                .map_or(1.0, |k| (text[..k].encode_utf16().count() + 2) as f64);
            let cuts = (0..label.lines.len())
                .map(|i| if i == 0 { key } else { 0.0 } + m::CELL_VALUE)
                .collect();
            (*part, label, cuts)
        })
        .collect();
    let mut widest = head.iter().fold(0.0f64, |w, (_, l)| w.max(l.width));
    for (_, l, cuts) in &body {
        for (i, c) in cuts.iter().enumerate() {
            widest = widest.max(l.widths.get(i).copied().unwrap_or(0.0).min(*c));
        }
    }
    let border = 1.0;
    let width = widest + 2.0 * (pad.0 + border);
    let mut lines = Vec::new();
    let mut y = border + pad.1;
    for (part, label) in head {
        let x = border + pad.0 + ((widest - label.width) / 2.0).floor();
        let n = label.lines.len() as f64;
        lines.push(Line {
            part,
            label,
            x,
            y,
            centred: true,
            cuts: None,
        });
        y += n;
    }
    y += pad.1;
    let divider = y;
    let has_body = !body.is_empty();
    if has_body {
        y += border + pad.1;
    }
    for (part, label, cuts) in body {
        let n = label.lines.len() as f64;
        lines.push(Line {
            part,
            label,
            x: border + pad.0,
            y,
            centred: false,
            cuts: Some(cuts),
        });
        y += n;
    }
    if has_body {
        y += pad.1;
    }
    BoxView {
        id: b.ast.clone(),
        item: b,
        style,
        width,
        height: y + border,
        lines,
        divider: has_body.then_some(divider),
    }
}

fn dir_of(s: &str) -> Dir {
    match s {
        "BT" => Dir::BT,
        "LR" => Dir::LR,
        "RL" => Dir::RL,
        _ => Dir::TB,
    }
}

/// Measures the model and builds the graph the layout engine gets, in `units` (px for SVG,
/// the cell profile for text). `curve` is the `flowchart.curve` the config sets.
pub fn prepare<'a>(
    model: &'a RequirementModel,
    theme: &Theme,
    measurer: &dyn Measurer,
    units: &UnitProfile,
    curve: Option<&str>,
    warnings: &mut Vec<Diagnostic>,
) -> Prepared<'a> {
    let cells = units.grid.is_some();
    let mut env = Env {
        font: Font {
            family: theme.value("fontFamily"),
            size: theme.number("fontSize"),
            weight: 400,
        },
        measurer,
        inline: theme.inline(),
        styles: HashMap::new(),
    };
    let boxes: Vec<BoxView<'a>> = model
        .requirements
        .iter()
        .chain(&model.elements)
        .map(|b| {
            if cells {
                cell_box_view(b, &mut env, units, warnings)
            } else {
                box_view(b, &mut env, warnings)
            }
        })
        .collect();
    let mut relations = Vec::new();
    for (n, r) in model.relations.iter().enumerate() {
        let (Some(source), Some(target)) = (&r.from, &r.to) else {
            continue;
        };
        relations.push(RelationView {
            id: r.ast.clone(),
            data_id: format!("{}-{}-{n}", r.src, r.dst),
            relation: r,
            source: source.clone(),
            target: target.clone(),
            label: env.measure(&angled(&r.kind), &env.font, Style(0)),
            contains: r.kind == "contains",
        });
    }
    let curve = requirement_curve(curve.unwrap_or("rounded"));
    let (graph, markers) = if cells {
        (cell_graph(model, &boxes, &relations, units), None)
    } else {
        let g = marker_geometry(theme);
        (
            px_graph(model, &boxes, &relations, curve, marker_room(g)),
            Some(g),
        )
    };
    let title = model
        .title
        .as_deref()
        .map(js_trim)
        .filter(|t| !t.is_empty())
        .map(|t| layout_label(t, &env.font, f64::INFINITY, measurer));
    Prepared {
        graph,
        boxes,
        relations,
        curve,
        markers,
        title,
    }
}

fn nodes_and_edges(
    boxes: &[BoxView<'_>],
    relations: &[RelationView<'_>],
    patch: (f64, f64),
    room: Option<EndMarker>,
) -> (Vec<LayoutNode>, Vec<LayoutEdge>) {
    let nodes = boxes
        .iter()
        .map(|v| LayoutNode {
            shape: None,
            anchor_y: None,
            id: v.id.clone(),
            width: v.width,
            height: v.height,
            parent: None,
            span: None,
        })
        .collect();
    let edges = relations
        .iter()
        .map(|e| LayoutEdge {
            id: e.id.clone(),
            source: e.source.clone(),
            target: e.target.clone(),
            min_len: 1.0,
            label: Some(Size {
                width: e.label.width + patch.0,
                height: e.label.height + patch.1,
            }),
            start_marker: room.filter(|_| e.contains),
            end_marker: room.filter(|_| !e.contains),
            // A `contains` marker sits at the source; the label moves away from it (D682).
            heads: e.contains.then_some(EdgeHeads {
                source: true,
                target: false,
            }),
            ..LayoutEdge::default()
        })
        .collect();
    (nodes, edges)
}

/// The graph in px: v12's spacing and padding, the curve's routing, room for the markers.
fn px_graph(
    model: &RequirementModel,
    boxes: &[BoxView<'_>],
    relations: &[RelationView<'_>],
    curve: Curve,
    room: EndMarker,
) -> LayoutGraph {
    let b = &PX_PROFILE.builder;
    let e = PX_PROFILE.engine;
    let (nodes, edges) = nodes_and_edges(boxes, relations, b.label_patch, Some(room));
    LayoutGraph {
        align: Vec::new(),
        direction: dir_of(&model.direction),
        nodes,
        groups: Vec::new(),
        edges,
        spacing: LayoutSpacing {
            node: m::SPACING,
            rank: m::SPACING,
            edge: b.spacing.edge,
        },
        turned_spacing: None,
        diagram_padding: Some(m::VIEW_BOX_PADDING),
        routing: Some(match curve {
            Curve::Linear => EdgeRouting::Straight,
            Curve::Curved => EdgeRouting::Curved,
            _ => EdgeRouting::Stepped,
        }),
        head_room: Some(room.length),
        available_width: None,
        metrics: Some(EngineMetrics {
            loop_: e.loop_.max(room.length + e.loop_gap),
            port_pitch: e.port_pitch.max(room.width + e.min_pitch),
            ..e
        }),
        grid: None,
    }
}

/// The graph in cells: the cell profile's spacing with a rank gap that holds both ends'
/// marks, ends far enough apart for the `contains` mark, stepped routes on the grid.
fn cell_graph(
    model: &RequirementModel,
    boxes: &[BoxView<'_>],
    relations: &[RelationView<'_>],
    units: &UnitProfile,
) -> LayoutGraph {
    let b = &units.builder;
    let e = units.engine;
    let direction = dir_of(&model.direction);
    let across = matches!(direction, Dir::LR | Dir::RL);
    let (nodes, edges) = nodes_and_edges(boxes, relations, b.label_patch, None);
    LayoutGraph {
        align: Vec::new(),
        direction,
        nodes,
        groups: Vec::new(),
        edges,
        spacing: LayoutSpacing {
            node: b.spacing.node,
            rank: b.spacing.rank.max(m::CELL_RANK),
            edge: b.spacing.edge,
        },
        turned_spacing: None,
        diagram_padding: Some(b.diagram_padding),
        routing: Some(EdgeRouting::Stepped),
        head_room: Some(b.head_room),
        available_width: None,
        metrics: Some(EngineMetrics {
            loop_: e.loop_.max(m::CELL_CONTAINS_WIDTH + e.loop_gap),
            port_pitch: if across {
                e.port_pitch
            } else {
                e.port_pitch.max(m::CELL_CONTAINS_WIDTH + e.min_pitch)
            },
            ..e
        }),
        grid: units.grid,
    }
}

/// Measures the model and lays it out with the theme's engine, in px.
///
/// # Errors
///
/// When the layout engine refuses the graph.
pub fn layout_requirement<'a>(
    model: &'a RequirementModel,
    theme: &Theme,
    measurer: &dyn Measurer,
    curve: Option<&str>,
    warnings: &mut Vec<Diagnostic>,
) -> Result<RequirementLayout<'a>, LayoutError> {
    let prepared = prepare(model, theme, measurer, &PX_PROFILE, curve, warnings);
    warnings.extend(theme.inline().take());
    let laid = naiad_core::layout::layout_with(theme.engine(), &prepared.graph)?;
    Ok(RequirementLayout {
        model: laid,
        prepared,
    })
}
