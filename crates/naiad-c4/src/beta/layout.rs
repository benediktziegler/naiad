// Ported from @mermaid-js/diagram-c4 13.0.0-beta.5, `src/beta/layout.ts`, `src/beta/prepare.ts`,
// `src/beta/cells.ts`, `src/beta/scene.ts`, `src/beta/headers.ts`, `src/beta/legend.ts` and
// `src/beta/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The c4-beta layout: the model measured, laid out by core's `layered` engine, and turned into
//! the scene legacy C4's painters draw. Text output lays out in cells on the engine's grid and
//! leaves the legend out.

use std::collections::HashMap;

use naiad_core::jsnum::{self, hypot};
use naiad_core::layout::graph::{V12_SPACING, layout as layered};
use naiad_core::layout::types::{
    EdgeHeads, EdgeRouting, LayoutEdge, LayoutGraph, LayoutGroup, LayoutModel, LayoutModelEdge,
    LayoutNode, LayoutSpacing, Padding, RoutePoint, Size,
};
use naiad_core::layout::units::{BuilderMetrics, PX_BUILDER, UnitProfile};
use naiad_core::shared::graph::{graph_spacing, group_padding};
use naiad_core::text::{Measurer, Style};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Error, Range};

use super::model::{BetaElement, BetaRelation, C4BetaModel};
use super::paint::style_colour;
use crate::config::{C4BetaConfig, C4Config, C4Font, Fonts, LayoutConfig};
use crate::label_text::{FieldText, Part, Text, field_text_in, fixed_text, join_texts};
use crate::layout::{
    BoundaryOut, C4Layout, CellPx, CellUnits, ElementOut, Measured, Placed, Rect, RelationOut,
    cell_config, cell_room, measure_text, placed, shape_room,
};
use crate::shapes::{End, Form, Point, Room, js_max, js_min, m, shape_size};

/// The prototype's spacing: between elements in one rank, and between ranks.
const NODE_SPACING: f64 = 80.0;
const RANK_SPACING: f64 = 60.0;
/// Between relations that run side by side: v12's.
const EDGE_SPACING: f64 = V12_SPACING.2;
/// Room kept past an arrowhead's length before a label may start.
const ARROW_GAP: f64 = 2.0;
/// Room between a boundary's header and what it holds.
const HEAD_GAP: f64 = 16.0;
/// Room kept between a boundary's header and a relation that passes along it.
const HEAD_CLEAR: f64 = 4.0;
/// The legend: the gap below the drawing, a swatch's side, its gap to the text, between rows.
const LEGEND_GAP: f64 = 24.0;
const LEGEND_SWATCH: f64 = 12.0;
const LEGEND_SWATCH_GAP: f64 = 6.0;
const LEGEND_ROW_GAP: f64 = 6.0;
/// Text output, in cells: the rows above the drawing that hold the title.
const CELL_TITLE_ROWS: f64 = 3.0;

/// The heading of the legend.
const LEGEND_TITLE: &str = "Legend";

/// The tag that marks an element as outside the system.
const EXTERNAL_TAG: &str = "external";

/// The name an element kind goes by in the diagram: its type line's, `Software System`.
pub(crate) fn kind_name(kind: &str) -> &'static str {
    match kind {
        "person" => "Person",
        "softwareSystem" => "Software System",
        "container" => "Container",
        "component" => "Component",
        "infrastructureNode" => "Infrastructure Node",
        "group" => "Group",
        _ => "Deployment Node",
    }
}

fn base_kind(kind: &str) -> &'static str {
    match kind {
        "person" => "person",
        "softwareSystem" => "system",
        "component" => "component",
        _ => "container",
    }
}

/// The legacy element kind whose font and colours an element takes.
pub(crate) fn legacy_kind(element: &BetaElement) -> String {
    let base = base_kind(element.kind);
    if element.tags.iter().any(|t| t == EXTERNAL_TAG) {
        format!("external_{base}")
    } else {
        base.to_owned()
    }
}

/// `[Container: techn]`, `[Person]`: the type line of a leaf; without the stereotype the
/// technology alone, `[techn]`, or nothing.
pub(crate) fn stereotype_of(element: &BetaElement, shown: bool) -> Text {
    let techn = technology_of(&element.markdown, &element.technology);
    if !shown {
        return match techn {
            Some(t) => bracketed(t),
            None => fixed_text(""),
        };
    }
    let name = kind_name(element.kind);
    match techn {
        Some(t) => join_texts(vec![
            Part::Fixed(format!("[{name}: ")),
            Part::Field(t),
            Part::Fixed("]".into()),
        ]),
        None => fixed_text(&format!("[{name}]")),
    }
}

/// `[t]`.
fn bracketed(t: FieldText) -> Text {
    join_texts(vec![
        Part::Fixed("[".into()),
        Part::Field(t),
        Part::Fixed("]".into()),
    ])
}

/// An element's or a relation's technology as drawn; none when it is empty.
fn technology_of(markdown: &[String], technology: &str) -> Option<FieldText> {
    field_text_in(markdown, Some(technology), "technology").filter(|t| !t.text.is_empty())
}

/// An element's field `field`, as drawn.
pub(crate) fn element_text(
    element: &BetaElement,
    field: &str,
    value: Option<&str>,
) -> Option<Text> {
    field_text_in(&element.markdown, value, field).map(Text::One)
}

/// The header's type line: `[technology]` and `xN`, as written.
fn header_type(element: &BetaElement) -> Option<Text> {
    let techn = technology_of(&element.markdown, &element.technology);
    let instances = field_text_in(&element.markdown, element.instances.as_deref(), "instances");
    let mut parts = Vec::new();
    let has_techn = techn.is_some();
    if let Some(t) = techn {
        parts.extend([
            Part::Fixed("[".into()),
            Part::Field(t),
            Part::Fixed("]".into()),
        ]);
    }
    if let Some(n) = instances.filter(|n| !n.text.is_empty()) {
        parts.push(Part::Fixed(if has_techn { " x" } else { "x" }.into()));
        parts.push(Part::Field(n));
    }
    (!parts.is_empty()).then(|| join_texts(parts))
}

/// A relation's label as drawn: `N. ` and the description.
pub(crate) fn edge_label_text(relation: &BetaRelation) -> Text {
    let description = field_text_in(
        &relation.markdown,
        Some(&relation.description),
        "description",
    )
    .unwrap_or(FieldText {
        text: String::new(),
        markdown: false,
    });
    match relation.step {
        None => Text::One(description),
        Some(step) => join_texts(vec![
            Part::Fixed(format!("{}. ", jsnum::to_string(step))),
            Part::Field(description),
        ]),
    }
}

/// A relation's `[technology]`, when it has one.
pub(crate) fn edge_techn_text(relation: &BetaRelation) -> Option<Text> {
    technology_of(&relation.markdown, &relation.technology).map(bracketed)
}

/// The shape an element is drawn in: `style <kind or tag> shape:cylinder` wins, else its kind's.
fn shape_of_beta(model: &C4BetaModel, element: &BetaElement) -> Form {
    let mut form = if element.kind == "person" {
        Form::Person
    } else {
        Form::Rounded
    };
    for style in &model.styles {
        if style.target != element.kind && !element.tags.contains(&style.target) {
            continue;
        }
        for (key, value) in &style.entries {
            if key == "shape" && value == "cylinder" {
                form = Form::Cyl;
            }
        }
    }
    form
}

/// A leaf: its shape and its three sections, measured.
struct Leaf {
    form: Form,
    sections: [Option<Measured>; 3],
    text_h: f64,
    dx: f64,
    dy: f64,
    w: f64,
    h: f64,
}

/// A boundary's header, and its height from the frame's top.
struct Frame {
    header: [Option<Measured>; 3],
    head: f64,
}

/// A relation's label (`N.` and the description, bold) and `[technology]` (italic), measured.
struct Edge {
    index: usize,
    id: String,
    label: Option<Measured>,
    techn: Option<Measured>,
}

/// What measures a render.
struct Measuring<'a> {
    config: LayoutConfig,
    fonts: Fonts,
    measurer: &'a dyn Measurer,
    theme: &'a Theme,
    room: Room,
    beta: &'a C4BetaConfig,
}

impl Measuring<'_> {
    fn measure(
        &self,
        text: Option<&Text>,
        font: &C4Font,
        max_width: f64,
        style: Style,
    ) -> Option<Measured> {
        measure_text(self.measurer, self.theme, text, font, max_width, style)
    }
}

fn sized(font: &C4Font, scale: f64) -> C4Font {
    C4Font {
        size: font.size * scale,
        ..font.clone()
    }
}

fn measure_leaf(model: &C4BetaModel, element: &BetaElement, ms: &Measuring<'_>) -> Leaf {
    let config = &ms.config;
    let font = ms.fonts.element(&legacy_kind(element));
    let wrap_width = if element.kind == "person" {
        ms.beta.person_wrapping_width()
    } else {
        None
    };
    let wrap_w = if config.wrap {
        js_max(
            wrap_width.unwrap_or(config.width - 2.0 * config.c4_shape_padding),
            m::MIN_WRAP_WIDTH,
        )
    } else {
        f64::INFINITY
    };
    let type_text = stereotype_of(element, ms.beta.stereotype_shown(element.kind));
    let sections = [
        ms.measure(
            element_text(element, "name", Some(&element.name)).as_ref(),
            font,
            wrap_w,
            Style::BOLD,
        ),
        ms.measure(
            Some(&type_text),
            &sized(font, m::TYPE_SCALE),
            wrap_w,
            Style::NONE,
        ),
        ms.measure(
            element_text(element, "description", Some(&element.description)).as_ref(),
            &sized(font, m::DESCR_SCALE),
            wrap_w,
            Style::NONE,
        ),
    ];
    let mut tw: f64 = 0.0;
    let mut text_h = 0.0;
    let mut count = 0usize;
    for s in sections.iter().flatten() {
        tw = js_max(tw, s.text.width);
        text_h += s.text.height;
        count += 1;
    }
    text_h += js_max(0.0, count as f64 - 1.0) * m::SECTION_GAP;
    let form = shape_of_beta(model, element);
    let size = shape_size(form, tw, text_h, &ms.room);
    Leaf {
        form,
        sections,
        text_h,
        dx: size.dx,
        dy: size.dy,
        w: size.w,
        h: size.h,
    }
}

fn measure_frame(element: &BetaElement, ms: &Measuring<'_>) -> Frame {
    let f = &ms.fonts.boundary;
    let wrap_w = if ms.config.wrap_all {
        ms.config.width
    } else {
        f64::INFINITY
    };
    let label = ms.measure(
        element_text(element, "name", Some(&element.name)).as_ref(),
        &C4Font {
            size: f.size + m::BOUNDARY_LABEL_GROW,
            ..f.clone()
        },
        wrap_w,
        Style::BOLD,
    );
    let type_text = header_type(element);
    let type_ = ms.measure(type_text.as_ref(), f, wrap_w, Style::NONE);
    let descr = ms.measure(
        element_text(element, "description", Some(&element.description)).as_ref(),
        &C4Font {
            size: js_max(m::MIN_FONT_SIZE, f.size - m::BOUNDARY_DESCR_SHRINK),
            ..f.clone()
        },
        wrap_w,
        Style::NONE,
    );
    let mut height = label.as_ref().map_or(0.0, |l| l.text.height);
    if let Some(t) = &type_ {
        height += m::BOUNDARY_TYPE_GAP + t.text.height;
    }
    if let Some(d) = &descr {
        height += m::BOUNDARY_DESCR_GAP + d.text.height;
    }
    Frame {
        header: [label, type_, descr],
        head: m::BOUNDARY_LABEL_TOP + height + HEAD_GAP,
    }
}

fn measure_edge(relation: &BetaRelation, index: usize, ms: &Measuring<'_>) -> Edge {
    let wrap_w = if ms.config.wrap_all {
        m::WIDE
    } else {
        f64::INFINITY
    };
    let label = ms.measure(
        Some(&edge_label_text(relation)),
        &ms.fonts.message,
        wrap_w,
        Style::BOLD,
    );
    let techn = ms.measure(
        edge_techn_text(relation).as_ref(),
        &ms.fonts.message,
        wrap_w,
        Style::ITALIC,
    );
    Edge {
        index,
        id: format!("rel:{index}"),
        label,
        techn,
    }
}

/// The size of a relation's label block: the two texts stacked, with `room` round them.
fn label_block(edge: &Edge, room: (f64, f64)) -> Option<(f64, f64)> {
    if edge.label.is_none() && edge.techn.is_none() {
        return None;
    }
    let w = |m: &Option<Measured>| m.as_ref().map_or(0.0, |m| m.text.width);
    let h = |m: &Option<Measured>| m.as_ref().map_or(0.0, |m| m.text.height);
    Some((
        js_max(w(&edge.label), w(&edge.techn)) + room.0,
        h(&edge.label) + h(&edge.techn) + room.1,
    ))
}

/// An edge of the graph; a label (one with any width) takes its size and the builder's patch.
fn labelled_edge(
    b: &BuilderMetrics,
    id: &str,
    source: &str,
    target: &str,
    label: Option<(f64, f64)>,
) -> LayoutEdge {
    LayoutEdge {
        id: id.to_owned(),
        source: source.to_owned(),
        target: target.to_owned(),
        min_len: 1.0,
        label: label.filter(|l| l.0 > 0.0).map(|l| Size {
            width: l.0 + b.label_patch.0,
            height: l.1 + b.label_patch.1,
        }),
        ..LayoutEdge::default()
    }
}

/// Every leaf, boundary header and relation label, measured.
struct Measured3 {
    leaves: HashMap<String, Leaf>,
    frames: HashMap<String, Frame>,
    edges: Vec<Edge>,
}

fn measure_model(model: &C4BetaModel, ms: &Measuring<'_>) -> Measured3 {
    let mut leaves = HashMap::new();
    let mut frames = HashMap::new();
    for element in &model.elements {
        if element.boundary {
            frames.insert(element.id.clone(), measure_frame(element, ms));
        } else {
            leaves.insert(element.id.clone(), measure_leaf(model, element, ms));
        }
    }
    let known = |id: &str| model.elements.iter().any(|e| e.id == id);
    let edges = model
        .relations
        .iter()
        .enumerate()
        .filter(|(_, r)| known(&r.from) && known(&r.to))
        .map(|(i, r)| measure_edge(r, i, ms))
        .collect();
    Measured3 {
        leaves,
        frames,
        edges,
    }
}

fn header_width(frame: &Frame) -> f64 {
    frame.header.iter().fold(0.0, |w, m| {
        js_max(w, m.as_ref().map_or(0.0, |m| m.text.width))
    })
}

/// The graph in px: a leaf and a boundary at their measured size, spacing from the metrics.
fn px_graph(
    model: &C4BetaModel,
    measured: &Measured3,
    config: &LayoutConfig,
    padding: f64,
) -> LayoutGraph {
    let pad = config.c4_shape_margin;
    let mut nodes = Vec::new();
    let mut groups = Vec::new();
    for element in &model.elements {
        if let Some(frame) = measured.frames.get(&element.id) {
            groups.push(LayoutGroup {
                id: element.id.clone(),
                parent: element.parent.clone(),
                direction: None,
                padding: Padding {
                    top: m::BOUNDARY_LABEL_TOP,
                    right: pad,
                    bottom: pad,
                    left: pad,
                },
                title: Some(Size {
                    width: header_width(frame),
                    height: frame.head - m::BOUNDARY_LABEL_TOP,
                }),
                title_position: None,
            });
        } else if let Some(leaf) = measured.leaves.get(&element.id) {
            nodes.push(LayoutNode {
                id: element.id.clone(),
                width: leaf.w,
                height: leaf.h,
                parent: element.parent.clone(),
                span: None,
                anchor_y: None,
                shape: None,
            });
        }
    }
    let edges = measured
        .edges
        .iter()
        .map(|e| {
            let r = &model.relations[e.index];
            let mut edge = labelled_edge(
                &PX_BUILDER,
                &e.id,
                &r.from,
                &r.to,
                label_block(e, (0.0, 0.0)),
            );
            // A back relation has its head at the source, a two-way one at both ends.
            if r.start || !r.end {
                edge.heads = Some(EdgeHeads {
                    source: r.start,
                    target: r.end,
                });
            }
            edge
        })
        .collect();
    LayoutGraph {
        direction: model.direction,
        nodes,
        edges,
        groups,
        spacing: LayoutSpacing {
            node: NODE_SPACING,
            rank: RANK_SPACING,
            edge: EDGE_SPACING,
        },
        diagram_padding: Some(padding),
        routing: Some(EdgeRouting::Stepped),
        head_room: Some(m::ARROW + ARROW_GAP),
        available_width: None,
        turned_spacing: None,
        metrics: None,
        grid: None,
        align: Vec::new(),
    }
}

/// The cell graph: a boundary's label sits on its top border, so its group's title is one row,
/// and the `[type]` and description rows under it are padding above its content.
fn cell_graph(
    model: &C4BetaModel,
    measured: &Measured3,
    units: &UnitProfile,
    available: Option<f64>,
) -> LayoutGraph {
    let (sx, sy) = units.px_per_unit;
    let b = &units.builder;
    let mut nodes = Vec::new();
    let mut groups = Vec::new();
    for element in &model.elements {
        if let Some(leaf) = measured.leaves.get(&element.id) {
            nodes.push(LayoutNode {
                id: element.id.clone(),
                width: jsnum::round(leaf.w / sx),
                height: jsnum::round(leaf.h / sy),
                parent: element.parent.clone(),
                span: None,
                anchor_y: None,
                shape: None,
            });
        } else if let Some(frame) = measured.frames.get(&element.id) {
            let rows: usize = frame.header[1..]
                .iter()
                .map(|m| m.as_ref().map_or(0, |m| m.text.lines.len()))
                .sum();
            groups.push(LayoutGroup {
                id: element.id.clone(),
                parent: element.parent.clone(),
                direction: None,
                padding: group_padding(units, true, rows as f64),
                title: Some(Size {
                    width: jsnum::round(header_width(frame) / sx),
                    height: if frame.header[0].is_some() { 1.0 } else { 0.0 },
                }),
                title_position: None,
            });
        }
    }
    let edges = measured
        .edges
        .iter()
        .map(|e| {
            let r = &model.relations[e.index];
            let size = label_block(e, (0.0, 0.0))
                .map(|(w, h)| (jsnum::round(w / sx), jsnum::round(h / sy)));
            labelled_edge(b, &e.id, &r.from, &r.to, size)
        })
        .collect();
    let (spacing, turned) = graph_spacing(
        units,
        model.direction,
        Some(NODE_SPACING),
        Some(RANK_SPACING),
        0.0,
    );
    LayoutGraph {
        direction: model.direction,
        nodes,
        edges,
        groups,
        spacing,
        turned_spacing: turned,
        diagram_padding: Some(b.diagram_padding),
        routing: Some(EdgeRouting::Stepped),
        head_room: Some(b.head_room),
        available_width: available.filter(|a| a.is_finite() && *a > 0.0),
        metrics: Some(units.engine),
        grid: units.grid,
        align: Vec::new(),
    }
}

/// The engine's answer in cells, read in px at `size` a cell: boxes from their first cell's
/// edge, route points at the corner of their cell.
fn laid_in_px(laid: &mut LayoutModel, (sx, sy): (f64, f64)) {
    laid.width *= sx;
    laid.height *= sy;
    for n in &mut laid.nodes {
        n.x = (n.x + 0.5) * sx;
        n.y = (n.y + 0.5) * sy;
        n.width *= sx;
        n.height *= sy;
    }
    for g in &mut laid.groups {
        g.x = (g.x + 0.5) * sx;
        g.y = (g.y + 0.5) * sy;
        g.width *= sx;
        g.height *= sy;
        g.title.x = (g.title.x + 0.5) * sx;
        g.title.y = (g.title.y + 0.5) * sy;
    }
    for e in &mut laid.edges {
        for q in &mut e.points {
            q.x *= sx;
            q.y *= sy;
        }
        if let Some(l) = &mut e.label {
            l.x = (l.x + 0.5) * sx;
            l.y = (l.y + 0.5) * sy;
        }
    }
}

/// One legend row before it is placed: a kind's, or a tag style's.
struct LegendEntry {
    label: String,
    /// The legacy kind a kind row draws with, and the element kind it stands for.
    kind: Option<(String, &'static str)>,
    tag: Option<LegendTag>,
}

/// A tag row's style: its name, the statement it came from, and the colours it gives that the
/// colour check allows.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct LegendTag {
    pub name: String,
    pub ast: String,
    pub fill: Option<String>,
    pub stroke: Option<String>,
}

/// A placed legend row.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct LegendRow {
    pub swatch: Rect,
    pub label: Placed,
    /// The legacy kind of a kind row (`external_system`).
    pub kind: Option<String>,
    /// The element kind of a kind row (`softwareSystem`).
    pub of: Option<&'static str>,
    pub tag: Option<LegendTag>,
}

/// c4-beta's legend, placed.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct LegendOut {
    pub r#box: Rect,
    pub title: Placed,
    pub rows: Vec<LegendRow>,
}

fn kind_entries(model: &C4BetaModel) -> Vec<LegendEntry> {
    let mut rows: Vec<LegendEntry> = Vec::new();
    for element in &model.elements {
        if element.boundary {
            continue;
        }
        let kind = legacy_kind(element);
        let name = kind_name(element.kind);
        let label = if kind.starts_with("external_") {
            format!("External {name}")
        } else {
            name.to_owned()
        };
        if !rows.iter().any(|r| r.label == label) {
            rows.push(LegendEntry {
                label,
                kind: Some((kind, element.kind)),
                tag: None,
            });
        }
    }
    rows
}

fn tag_entries(model: &C4BetaModel) -> Vec<LegendEntry> {
    let used = |t: &str| {
        model.elements.iter().any(|e| e.tags.iter().any(|x| x == t))
            || model
                .relations
                .iter()
                .any(|r| r.tags.iter().any(|x| x == t))
    };
    let mut merged: Vec<LegendTag> = Vec::new();
    for style in &model.styles {
        if !used(&style.target) {
            continue;
        }
        let i = match merged.iter().position(|t| t.name == style.target) {
            Some(i) => i,
            None => {
                merged.push(LegendTag {
                    name: style.target.clone(),
                    ast: style.ast.clone(),
                    fill: None,
                    stroke: None,
                });
                merged.len() - 1
            }
        };
        for (key, value) in &style.entries {
            match key.as_str() {
                "fill" => merged[i].fill = Some(value.clone()),
                "stroke" => merged[i].stroke = Some(value.clone()),
                _ => {}
            }
        }
    }
    merged
        .into_iter()
        .map(|mut tag| {
            tag.fill = tag.fill.filter(|v| style_colour(v).is_some());
            tag.stroke = tag.stroke.filter(|v| style_colour(v).is_some());
            tag
        })
        .filter(|t| t.fill.is_some() || t.stroke.is_some())
        .map(|tag| LegendEntry {
            label: tag.name.clone(),
            kind: None,
            tag: Some(tag),
        })
        .collect()
}

fn legend_entries(model: &C4BetaModel) -> Vec<LegendEntry> {
    if !model.legend {
        return Vec::new();
    }
    let mut out = kind_entries(model);
    out.extend(tag_entries(model));
    out
}

/// A measured legend.
struct Legend {
    title: Measured,
    rows: Vec<(LegendEntry, Measured)>,
    width: f64,
    height: f64,
}

fn left_aligned(m: Option<Measured>) -> Option<Measured> {
    m.map(|mut m| {
        m.text.left = true;
        m
    })
}

fn row_height(label: &Measured) -> f64 {
    js_max(LEGEND_SWATCH, label.text.height)
}

fn measure_legend(entries: Vec<LegendEntry>, ms: &Measuring<'_>) -> Option<Legend> {
    let title = left_aligned(ms.measure(
        Some(&fixed_text(LEGEND_TITLE)),
        &ms.fonts.boundary,
        f64::INFINITY,
        Style::BOLD,
    ));
    let rows: Vec<(LegendEntry, Measured)> = entries
        .into_iter()
        .filter_map(|entry| {
            let label = left_aligned(ms.measure(
                Some(&fixed_text(&entry.label)),
                &ms.fonts.message,
                f64::INFINITY,
                Style::NONE,
            ))?;
            Some((entry, label))
        })
        .collect();
    let title = title?;
    if rows.is_empty() {
        return None;
    }
    let label_width = rows
        .iter()
        .fold(f64::NEG_INFINITY, |w, (_, l)| js_max(w, l.text.width));
    let height = rows.iter().fold(title.text.height, |sum, (_, l)| {
        sum + LEGEND_ROW_GAP + row_height(l)
    });
    Some(Legend {
        width: js_max(
            title.text.width,
            LEGEND_SWATCH + LEGEND_SWATCH_GAP + label_width,
        ),
        height,
        title,
        rows,
    })
}

fn place_legend(legend: Legend, x: f64, y: f64) -> LegendOut {
    let mut top = y + legend.title.text.height;
    let rows = legend
        .rows
        .into_iter()
        .map(|(entry, label)| {
            top += LEGEND_ROW_GAP;
            let h = row_height(&label);
            let (kind, of) = match entry.kind {
                Some((k, o)) => (Some(k), Some(o)),
                None => (None, None),
            };
            let row = LegendRow {
                swatch: Rect {
                    x,
                    y: top + (h - LEGEND_SWATCH) / 2.0,
                    width: LEGEND_SWATCH,
                    height: LEGEND_SWATCH,
                },
                label: placed(
                    &label,
                    x + LEGEND_SWATCH + LEGEND_SWATCH_GAP,
                    top + (h - label.text.height) / 2.0,
                ),
                kind,
                of,
                tag: entry.tag,
            };
            top += h;
            row
        })
        .collect();
    LegendOut {
        r#box: Rect {
            x,
            y,
            width: legend.width,
            height: legend.height,
        },
        title: placed(&legend.title, x, y),
        rows,
    }
}

/// Everything [`place`] needs.
struct Prepared<'a> {
    model: &'a C4BetaModel,
    measured: Measured3,
    title: Option<Measured>,
    legend: Option<Legend>,
    diagram_padding: f64,
    config: LayoutConfig,
    label_room: (f64, f64),
    cell: Option<(f64, f64)>,
    legend_dropped: bool,
}

/// The engines c4-beta answers to silently: the one it uses, and v12's name for it.
fn warn_layout_ignored(layout: Option<&str>, warnings: &mut Vec<Diagnostic>) {
    if let Some(name) = layout
        && name != "layered"
        && name != "dagre"
    {
        warnings.push(Diagnostic::warning(
            "C4BETA_LAYOUT_IGNORED",
            format!("c4-beta is laid out with \"layered\"; layout \"{name}\" is ignored."),
            Range::default(),
        ));
    }
}

/// How a c4-beta layout runs: the `c4` and `c4beta` sections, the root `wrap` and `layout`.
pub struct BetaSetup<'a> {
    /// The `c4` section (lengths, fonts, wrapping).
    pub c4: &'a C4Config,
    /// The `c4beta` section.
    pub beta: &'a C4BetaConfig,
    /// The root `layout`, when one is set.
    pub layout: Option<&'a str>,
    /// The width to fit, in the layout's units (text output: `ascii.maxWidth` in cells).
    pub available_width: Option<f64>,
}

/// Lays out a c4-beta diagram; on the cell profile (`units`) for text output.
///
/// # Errors
///
/// [`Error::Internal`] when the engine cannot lay the graph out.
pub fn layout_c4_beta(
    model: &C4BetaModel,
    setup: &BetaSetup<'_>,
    theme: &Theme,
    measurer: &dyn Measurer,
    units: Option<&UnitProfile>,
    warnings: &mut Vec<Diagnostic>,
) -> Result<C4Layout, Error> {
    warn_layout_ignored(setup.layout, warnings);
    let base = setup.c4.layout(setup.c4.root_wrap);
    let config = match units {
        Some(u) => cell_config(
            base,
            CellUnits {
                size: u.px_per_unit,
                node_pad_y: u.builder.node_pad.1,
            },
            warnings,
        ),
        None => base,
    };
    let family = theme.value("fontFamily");
    let fonts = setup.c4.fonts(&family, warnings);
    let room = match units {
        Some(u) => cell_room(shape_room(&config, theme), u.px_per_unit),
        None => shape_room(&config, theme),
    };
    let cells;
    let measurer: &dyn Measurer = match units {
        Some(u) => {
            cells = CellPx {
                cells: measurer,
                size: u.px_per_unit,
            };
            &cells
        }
        None => measurer,
    };
    let ms = Measuring {
        config,
        fonts,
        measurer,
        theme,
        room,
        beta: setup.beta,
    };
    let measured = measure_model(model, &ms);
    let graph = match units {
        None => px_graph(model, &measured, &config, setup.beta.diagram_padding()),
        Some(u) => cell_graph(model, &measured, u, setup.available_width),
    };
    let title = ms.measure(
        model.title.as_deref().map(Text::plain).as_ref(),
        &C4Font {
            family: family.clone(),
            size: m::TITLE_FONT_SIZE,
            weight: 400.0,
        },
        f64::INFINITY,
        Style::NONE,
    );
    let entries = legend_entries(model);
    let legend_dropped = units.is_some() && !entries.is_empty();
    let legend = match units {
        Some(_) => None,
        None => measure_legend(entries, &ms),
    };
    let mut laid = layered(&graph).map_err(|e| Error::Internal {
        message: e.to_string(),
    })?;
    if let Some(u) = units {
        laid_in_px(&mut laid, u.px_per_unit);
    }
    let prepared = Prepared {
        model,
        measured,
        title,
        legend,
        diagram_padding: graph.diagram_padding.unwrap_or(0.0),
        config,
        label_room: match units {
            Some(u) => (
                u.builder.label_patch.0 * u.px_per_unit.0,
                u.builder.label_patch.1 * u.px_per_unit.1,
            ),
            None => PX_BUILDER.label_patch,
        },
        cell: units.map(|u| u.px_per_unit),
        legend_dropped,
    };
    Ok(place(prepared, &laid))
}

/// A box from the engine's centre and size.
fn rect_of(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x: x - width / 2.0,
        y: y - height / 2.0,
        width,
        height,
    }
}

fn moved(r: Rect, (ox, oy): (f64, f64)) -> Rect {
    Rect {
        x: r.x + ox,
        y: r.y + oy,
        ..r
    }
}

/// Everything drawn in the engine's frame, as x0, y0, x1, y1 (zeros when nothing is).
fn extent(
    p: &Prepared<'_>,
    laid: &LayoutModel,
    edges: &HashMap<&str, &LayoutModelEdge>,
) -> [f64; 4] {
    let mut boxes: Vec<Rect> = laid
        .groups
        .iter()
        .map(|g| rect_of(g.x, g.y, g.width, g.height))
        .chain(
            laid.nodes
                .iter()
                .map(|n| rect_of(n.x, n.y, n.width, n.height)),
        )
        .collect();
    let mut points: Vec<&RoutePoint> = Vec::new();
    for edge in &p.measured.edges {
        let Some(e) = edges.get(edge.id.as_str()) else {
            continue;
        };
        points.extend(e.points.iter());
        if let (Some(l), Some((w, h))) = (e.label, label_block(edge, p.label_room)) {
            boxes.push(rect_of(l.x, l.y, w, h));
        }
    }
    if boxes.is_empty() && points.is_empty() {
        return [0.0; 4];
    }
    let mut x0 = f64::INFINITY;
    let mut y0 = f64::INFINITY;
    let mut x1 = f64::NEG_INFINITY;
    let mut y1 = f64::NEG_INFINITY;
    for b in &boxes {
        x0 = js_min(js_min(x0, b.x), b.x + b.width);
        x1 = js_max(js_max(x1, b.x), b.x + b.width);
        y0 = js_min(js_min(y0, b.y), b.y + b.height);
        y1 = js_max(js_max(y1, b.y), b.y + b.height);
    }
    for q in points {
        x0 = js_min(x0, q.x);
        x1 = js_max(x1, q.x);
        y0 = js_min(y0, q.y);
        y1 = js_max(y1, q.y);
    }
    [x0, y0, x1, y1]
}

/// The sections placed one under another, centred on `centre_x`, the first at `top`.
fn stack_sections(
    sections: &[Option<Measured>; 3],
    centre_x: f64,
    top: f64,
) -> [Option<Placed>; 3] {
    let mut y = top;
    let mut out: [Option<Placed>; 3] = [None, None, None];
    for (k, s) in sections.iter().enumerate() {
        if let Some(s) = s {
            out[k] = Some(placed(s, centre_x - s.text.width / 2.0, y));
            y += s.text.height + m::SECTION_GAP;
        }
    }
    out
}

fn leaf_out(p: &Prepared<'_>, laid: &LayoutModel, s: (f64, f64)) -> Vec<ElementOut> {
    let nodes: HashMap<&str, _> = laid.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    p.model
        .elements
        .iter()
        .enumerate()
        .filter_map(|(index, element)| {
            let leaf = p.measured.leaves.get(&element.id)?;
            let node = nodes.get(element.id.as_str())?;
            let r#box = moved(rect_of(node.x, node.y, node.width, node.height), s);
            let centre_x = r#box.x + r#box.width / 2.0 + leaf.dx;
            let top = r#box.y + r#box.height / 2.0 + leaf.dy - leaf.text_h / 2.0;
            let [name, type_, descr] = stack_sections(&leaf.sections, centre_x, top);
            Some(ElementOut {
                index,
                alias: element.id.clone(),
                ast: element.ast.clone(),
                kind: legacy_kind(element),
                shape: leaf.form,
                r#box,
                name,
                type_,
                descr,
            })
        })
        .collect()
}

/// The stretch of x where the segment p-q lies within the band `y0`..`y1`; none if it never
/// does.
fn segment_span(p: Point, q: Point, y0: f64, y1: f64) -> Option<(f64, f64)> {
    if p.y == q.y {
        return (p.y >= y0 && p.y <= y1).then(|| (js_min(p.x, q.x), js_max(p.x, q.x)));
    }
    let ta = (y0 - p.y) / (q.y - p.y);
    let tb = (y1 - p.y) / (q.y - p.y);
    let lo = js_max(0.0, js_min(ta, tb));
    let hi = js_min(1.0, js_max(ta, tb));
    if lo > hi {
        return None;
    }
    let xa = p.x + (q.x - p.x) * lo;
    let xb = p.x + (q.x - p.x) * hi;
    Some((js_min(xa, xb), js_max(xa, xb)))
}

/// What a header in the band `y0`..`y1` must keep clear of: x stretches, cleared by
/// `HEAD_CLEAR`.
fn blocked_stretches(lines: &[&[Point]], boxes: &[Rect], (y0, y1): (f64, f64)) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for line in lines {
        for i in 1..line.len() {
            if let Some(span) = segment_span(line[i - 1], line[i], y0, y1) {
                out.push(span);
            }
        }
    }
    for b in boxes {
        if b.y < y1 && b.y + b.height > y0 {
            out.push((b.x, b.x + b.width));
        }
    }
    out.into_iter()
        .map(|(a, b)| (a - HEAD_CLEAR, b + HEAD_CLEAR))
        .collect()
}

/// The centre for a header `width` wide inside `lo`..`hi`: `preferred` when it is clear, else
/// the clear centre nearest it; `preferred` again when no stretch is wide enough.
fn header_centre(
    (lo, hi): (f64, f64),
    width: f64,
    mut blocked: Vec<(f64, f64)>,
    preferred: f64,
) -> f64 {
    blocked.sort_by(|a, b| jsnum::cmp(a.0 - b.0));
    let mut gaps = Vec::new();
    let mut from = lo;
    for (a, b) in blocked {
        if a > from {
            gaps.push((from, js_min(a, hi)));
        }
        from = js_max(from, b);
    }
    if from < hi {
        gaps.push((from, hi));
    }
    let mut best: Option<f64> = None;
    for (a, b) in gaps {
        if b - a < width {
            continue;
        }
        let centre = js_min(js_max(preferred, a + width / 2.0), b - width / 2.0);
        if best.is_none_or(|best| (centre - preferred).abs() < (best - preferred).abs()) {
            best = Some(centre);
        }
    }
    best.unwrap_or(preferred)
}

fn boundary_out(
    p: &Prepared<'_>,
    laid: &LayoutModel,
    s: (f64, f64),
    relations: &[RelationOut],
) -> Vec<BoundaryOut> {
    let groups: HashMap<&str, _> = laid.groups.iter().map(|g| (g.id.as_str(), g)).collect();
    let lines: Vec<&[Point]> = relations.iter().map(|r| r.points.as_slice()).collect();
    let labels: Vec<Rect> = relations.iter().filter_map(|r| r.label_box).collect();
    let order: Vec<&BetaElement> = p.model.elements.iter().filter(|e| e.boundary).collect();
    let mut depth: HashMap<&str, i64> = HashMap::new();
    let mut out = Vec::new();
    for (i, element) in order.iter().enumerate() {
        let (Some(frame), Some(group)) = (
            p.measured.frames.get(&element.id),
            groups.get(element.id.as_str()),
        ) else {
            continue;
        };
        let parent = element
            .parent
            .as_ref()
            .and_then(|id| order.iter().position(|e| &e.id == id));
        let level = match parent {
            None => 0,
            Some(k) => depth.get(order[k].id.as_str()).copied().unwrap_or(0) + 1,
        };
        depth.insert(element.id.as_str(), level);
        let r#box = moved(rect_of(group.x, group.y, group.width, group.height), s);
        let top = r#box.y + m::BOUNDARY_LABEL_TOP;
        let width = header_width(frame);
        let centre = header_centre(
            (
                r#box.x + m::BOUNDARY_HEAD_PAD_X,
                r#box.x + r#box.width - m::BOUNDARY_HEAD_PAD_X,
            ),
            width,
            blocked_stretches(&lines, &labels, (top, r#box.y + frame.head - HEAD_GAP)),
            r#box.x + r#box.width / 2.0,
        );
        let mut y = top;
        let gaps = [0.0, m::BOUNDARY_TYPE_GAP, m::BOUNDARY_DESCR_GAP];
        let mut header: [Option<Placed>; 3] = [None, None, None];
        for (k, mm) in frame.header.iter().enumerate() {
            if let Some(mm) = mm {
                y += gaps[k];
                header[k] = Some(placed(mm, centre - mm.text.width / 2.0, y));
                y += mm.text.height;
            }
        }
        let [label, type_, descr] = header;
        out.push(BoundaryOut {
            index: i,
            alias: element.id.clone(),
            ast: element.ast.clone(),
            node_kind: false,
            depth: level,
            r#box,
            label,
            type_,
            descr,
            head: frame.head,
        });
    }
    out
}

/// The route's corners: points that lie on the line between their neighbours are dropped.
fn corners(points: &[Point]) -> Vec<Point> {
    (0..points.len())
        .filter(|&i| {
            if i == 0 || i + 1 >= points.len() {
                return true;
            }
            let (a, q, b) = (points[i - 1], points[i], points[i + 1]);
            (q.x - a.x) * (b.y - q.y) - (q.y - a.y) * (b.x - q.x) != 0.0
        })
        .map(|i| points[i])
        .collect()
}

/// An arrowhead at `at` points the way `from` leads to it.
fn end_at(at: Point, from: Point) -> End {
    let d = hypot(at.x - from.x, at.y - from.y);
    let (dx, dy) = if d == 0.0 {
        (0.0, 0.0)
    } else {
        ((at.x - from.x) / d, (at.y - from.y) / d)
    };
    End {
        x: at.x,
        y: at.y,
        dx,
        dy,
    }
}

/// v12's kind for the heads a relation has: `birel` both ends, `rel_b` the start, else `rel`.
fn relation_kind(start: bool, end: bool) -> &'static str {
    match (start, end) {
        (false, _) => "rel",
        (true, true) => "birel",
        (true, false) => "rel_b",
    }
}

fn relation_out(
    p: &Prepared<'_>,
    edge: &Edge,
    e: &LayoutModelEdge,
    s: (f64, f64),
) -> Option<RelationOut> {
    if e.points.len() < 2 {
        return None;
    }
    let raw: Vec<Point> = e
        .points
        .iter()
        .map(|q| Point {
            x: q.x + s.0,
            y: q.y + s.1,
        })
        .collect();
    let pts = corners(&raw);
    let n = pts.len();
    let relation = &p.model.relations[edge.index];
    let room = p.label_room;
    let mut label = None;
    let mut techn = None;
    let mut label_box = None;
    if let (Some(at), Some((w, h))) = (e.label, label_block(edge, room)) {
        let b = moved(rect_of(at.x, at.y, w, h), s);
        let top = b.y + room.1 / 2.0;
        let place = |m: &Measured, y: f64| placed(m, b.x + (b.width - m.text.width) / 2.0, y);
        label = edge.label.as_ref().map(|m| place(m, top));
        techn = edge
            .techn
            .as_ref()
            .map(|m| place(m, top + edge.label.as_ref().map_or(0.0, |l| l.text.height)));
        label_box = Some(b);
    }
    Some(RelationOut {
        index: edge.index,
        ast: relation.ast.clone(),
        kind: relation_kind(relation.start, relation.end).to_owned(),
        from: relation.from.clone(),
        to: relation.to.clone(),
        route: if n == 2 { "line" } else { "bent" },
        start: end_at(pts[0], pts[1]),
        end: end_at(pts[n - 1], pts[n - 2]),
        points: pts,
        controls: None,
        start_arrow: relation.start,
        end_arrow: relation.end,
        label,
        techn,
        label_box,
        crowded: false,
    })
}

/// The scene of `laid`, the engine's answer.
fn place(p: Prepared<'_>, laid: &LayoutModel) -> C4Layout {
    let edges: HashMap<&str, &LayoutModelEdge> =
        laid.edges.iter().map(|e| (e.id.as_str(), e)).collect();
    let [x0, y0, x1, y1] = extent(&p, laid, &edges);
    let margin = p.diagram_padding;
    let content_w = js_max(
        js_max(x1 - x0, p.title.as_ref().map_or(0.0, |t| t.text.width)),
        p.legend.as_ref().map_or(0.0, |l| l.width),
    );
    let title_row = match (&p.title, p.cell) {
        (None, _) => 0.0,
        (Some(_), Some(cell)) => CELL_TITLE_ROWS * cell.1,
        (Some(_), None) => m::TITLE_ROW,
    };
    let shift = (
        margin - x0 + (content_w - (x1 - x0)) / 2.0,
        margin + title_row - y0,
    );
    let title = p.title.as_ref().map(|t| {
        placed(
            t,
            margin + (content_w - t.text.width) / 2.0,
            margin + (title_row - t.text.height) / 2.0,
        )
    });
    let content = Rect {
        x: margin,
        y: margin + title_row,
        width: content_w,
        height: y1 - y0,
    };
    let relations: Vec<RelationOut> = p
        .measured
        .edges
        .iter()
        .filter_map(|edge| relation_out(&p, edge, edges.get(edge.id.as_str())?, shift))
        .collect();
    let boundaries = boundary_out(&p, laid, shift, &relations);
    let elements = leaf_out(&p, laid, shift);
    let Prepared {
        legend,
        config,
        cell,
        legend_dropped,
        ..
    } = p;
    let legend = legend.map(|l| place_legend(l, margin, content.y + content.height + LEGEND_GAP));
    let legend_row = legend.as_ref().map_or(0.0, |l| LEGEND_GAP + l.r#box.height);
    let mut drawn = vec![content];
    if let Some(t) = &title {
        drawn.push(Rect {
            x: t.x,
            y: t.y,
            width: t.width,
            height: t.height,
        });
    }
    if let Some(l) = &legend {
        drawn.push(l.r#box);
    }
    let (mut bx0, mut by0, mut bx1, mut by1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for r in &drawn {
        bx0 = js_min(bx0, r.x);
        by0 = js_min(by0, r.y);
        bx1 = js_max(bx1, r.x + r.width);
        by1 = js_max(by1, r.y + r.height);
    }
    C4Layout {
        width: content_w + 2.0 * margin,
        height: title_row + (y1 - y0) + legend_row + 2.0 * margin,
        title,
        boundaries,
        elements,
        relations,
        bounds: Rect {
            x: bx0,
            y: by0,
            width: bx1 - bx0,
            height: by1 - by0,
        },
        careful: true,
        labels_wrap: config.wrap_all,
        cell,
        legend,
        legend_dropped,
    }
}
