// Ported from @mermaid-js/diagram-class 13.0.0-beta.6, `src/layout/box.ts`,
// `src/layout/prepare.ts` and `src/layout/index.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Measures every class box, note and interface, and lays the graph out with core's layered
//! engine.

use std::collections::HashMap;

use naiad_core::Diagnostic;
use naiad_core::layout::grid::set_placement_keys;
use naiad_core::layout::units::{PX_PROFILE, UnitProfile, from_px};
use naiad_core::layout::{
    Dir, EdgeHeads, EdgeRouting, EndMarker, LayoutEdge, LayoutError, LayoutGraph, LayoutGroup,
    LayoutModel, LayoutNode, Padding, Size,
};
use naiad_core::text::{
    Font, Inline, LabelBox, LabelOptions, LabelSource, Measurer, Style, layout_label_with,
    read_label,
};
use naiad_core::theme::Theme;

use crate::config::{ClassConfig, Lengths};
use crate::member::{ClassMember, member_label};
use crate::model::{
    ClassModel, ClassNode, Interface, Note, Relation, namespace_groups, parent_group,
};
use crate::render::markers::MARKER_ACROSS;
use naiad_core::shared::graph::graph_spacing;
use naiad_core::shared::route::{Curve, CurveResolver, curve_routing};

/// The curve a class edge is drawn with when neither `class.curve` nor `curve` sets one.
pub const CLASS_CURVE: Curve = Curve::Rounded;

/// `class.padding ?? 12`: room around each part of a class box.
const BOX_PAD: f64 = 12.0;
/// shapeUtil's TEXT_PADDING for SVG labels: room between two member rows.
const ROW_GAP: f64 = 3.0;
/// `class.padding ?? 6`: room around a note's text.
const NOTE_PAD: f64 = 6.0;
/// `class.padding ?? 16`: room between a namespace's border and its content, every side.
const GROUP_PAD: f64 = 16.0;

/// One line of text in a class box, placed from the box's top-left corner.
#[derive(Debug, Clone)]
pub struct Row {
    /// The text as written.
    pub text: String,
    /// The measured label.
    pub label: LabelBox,
    /// Where it is anchored across.
    pub x: f64,
    /// Its top.
    pub y: f64,
    /// Centred (`middle`) rather than left-aligned.
    pub centred: bool,
    /// Its style flags.
    pub style: Style,
    /// The member's AST id.
    pub ast: Option<String>,
}

/// The attributes or methods part of a class box.
#[derive(Debug, Clone)]
pub struct Compartment {
    /// `methods` rather than `attributes`.
    pub methods: bool,
    /// Its top.
    pub top: f64,
    /// Its height.
    pub height: f64,
    /// Its rows.
    pub rows: Vec<Row>,
}

/// A measured class box.
#[derive(Debug, Clone)]
pub struct BoxView<'a> {
    /// `c:<id>`.
    pub layout_id: String,
    /// The class.
    pub node: &'a ClassNode,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// The first annotation's row.
    pub annotation: Option<Row>,
    /// The name row.
    pub name: Row,
    /// The member compartments.
    pub compartments: Vec<Compartment>,
    /// Where the dividers run.
    pub dividers: Vec<f64>,
    /// The group it is in.
    pub parent: Option<String>,
}

/// A measured note.
#[derive(Debug, Clone)]
pub struct NoteView<'a> {
    /// `t:<id>`.
    pub layout_id: String,
    /// The note.
    pub note: &'a Note,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// Its text.
    pub label: LabelBox,
    /// The group it is in.
    pub parent: Option<String>,
}

/// A measured lollipop interface.
#[derive(Debug, Clone)]
pub struct InterfaceView<'a> {
    /// `i:<id>`.
    pub layout_id: String,
    /// The interface.
    pub iface: &'a Interface,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// Its name.
    pub label: LabelBox,
    /// The group it is in.
    pub parent: Option<String>,
}

/// A namespace group.
#[derive(Debug, Clone)]
pub struct GroupView {
    /// `s:<id>`.
    pub layout_id: String,
    /// The namespace id.
    pub id: String,
    /// Its AST id.
    pub ast: Option<String>,
    /// Its title.
    pub label: LabelBox,
    /// The group it is in.
    pub parent: Option<String>,
    /// How deep it is nested.
    pub depth: usize,
}

/// What an edge is drawn for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    /// A note to its class.
    Note,
    /// A relationship.
    Relation,
    /// A relationship with a lollipop end.
    Lollipop,
}

/// An edge to draw.
#[derive(Debug, Clone)]
pub struct EdgeView<'a> {
    /// Its layout id.
    pub layout_id: String,
    /// What it is drawn for.
    pub kind: EdgeKind,
    /// The relationship, and its 1-based position among the model's relationships.
    pub relation: Option<(usize, &'a Relation)>,
    /// The note.
    pub note: Option<&'a Note>,
    /// Source layout id.
    pub source: String,
    /// Target layout id.
    pub target: String,
    /// Dashed rather than solid.
    pub dashed: bool,
    /// The marker at the source.
    pub start_marker: &'static str,
    /// The marker at the target.
    pub end_marker: &'static str,
    /// The middle label.
    pub label: Option<LabelBox>,
    /// The source multiplicity.
    pub start_label: Option<LabelBox>,
    /// The target multiplicity.
    pub end_label: Option<LabelBox>,
}

/// The measured model and the graph the layout engine gets.
pub struct Prepared<'a> {
    /// The graph handed to the engine.
    pub graph: LayoutGraph,
    /// Class boxes, in model order.
    pub boxes: Vec<BoxView<'a>>,
    /// Notes, in model order.
    pub notes: Vec<NoteView<'a>>,
    /// Interfaces, in model order.
    pub interfaces: Vec<InterfaceView<'a>>,
    /// Namespace groups, outermost first.
    pub groups: Vec<GroupView>,
    /// Note edges, then relationships.
    pub edges: Vec<EdgeView<'a>>,
    /// The edge curve.
    pub curve: Curve,
}

/// A laid-out class diagram.
pub struct ClassLayout<'a> {
    /// The engine's output.
    pub model: LayoutModel,
    /// The measured views the engine laid out.
    pub class: Prepared<'a>,
}

/// The name row's text as the label layout reads it: the label, then `&lt;type&gt;` for a
/// generic class, so `B~U~` draws `B<U>`, not `B` underlined.
pub fn class_title(node: &ClassNode) -> String {
    if node.kind.is_empty() {
        node.label.clone()
    } else {
        format!("{}&lt;{}&gt;", node.label, node.kind)
    }
}

fn classifier_style(m: &ClassMember) -> Style {
    match m.classifier.as_str() {
        "*" => Style::ITALIC,
        "$" => Style::UNDERLINE,
        _ => Style::NONE,
    }
}

struct Metrics {
    pad: (f64, f64),
    row_gap: f64,
    hide_empty: bool,
}

struct Measure<'m> {
    font: Font,
    terminal: Font,
    measurer: &'m dyn Measurer,
    inline: &'m Inline,
    markdown_always_on: bool,
}

impl Measure<'_> {
    /// Core's label handler (#1368): tags and a written `\n` everywhere, markdown in a
    /// markdown string and with `markdownAlwaysOn`.
    fn read(&self, text: &str, markdown: bool) -> LabelSource {
        read_label(text, markdown, self.markdown_always_on, self.inline)
    }

    fn lay(&self, source: &LabelSource, font: &Font, max: f64, style: Style) -> LabelBox {
        layout_label_with(
            &source.text,
            font,
            max,
            self.measurer,
            LabelOptions {
                inline: Some(self.inline),
                markup: source.markup,
                style,
                ..Default::default()
            },
        )
    }

    /// A label as read, `markdown` when the parser marked it (given without its backticks).
    fn label(&self, text: &str, max: f64, markdown: bool) -> LabelBox {
        self.lay(&self.read(text, markdown), &self.font, max, Style::NONE)
    }

    /// A label marked as a markdown string, still in its backticks, or a plain one.
    fn marked(&self, text: &str, markdown: bool) -> LabelBox {
        if markdown {
            self.label(unquote(text), f64::INFINITY, true)
        } else {
            self.label(text, f64::INFINITY, false)
        }
    }
}

/// `text.slice(1, -1)`: a marked label without its backticks.
fn unquote(text: &str) -> &str {
    text.get(1..text.len().saturating_sub(1)).unwrap_or("")
}

/// A member row as read. A member written wholly as a markdown string after its visibility
/// (`+"`name **b**`"`, `/^([+\-#~]?)("`[^`]*`")$/`) is markdown, with its visibility in front
/// as written (a markdown escape, so `-` or `+` never starts a list). Any other member is read
/// as a whole, so a markdown string beside other text is drawn as written.
fn read_member(text: &str, m: &Measure<'_>) -> LabelSource {
    let (vis, rest) = match text.chars().next() {
        Some(c @ ('+' | '-' | '#' | '~')) => (Some(c), &text[1..]),
        _ => (None, text),
    };
    let quoted = rest
        .strip_prefix("\"`")
        .and_then(|t| t.strip_suffix("`\""))
        .is_some_and(|t| !t.contains('`'));
    if !quoted {
        return m.read(text, false);
    }
    let source = m.read(rest, false);
    match vis {
        Some(c) => LabelSource {
            text: format!("\\{c}{}", source.text),
            ..source
        },
        None => source,
    }
}

/// Measures one class box (v12 `classBox` heights; see upstream `measureBox`).
fn measure_box(
    node: &ClassNode,
    m: &Measure<'_>,
    metrics: &Metrics,
) -> (f64, f64, Option<Row>, Row, Vec<Compartment>, Vec<f64>) {
    let line_height = m.measurer.metrics(&m.font).line_height;
    let tall = |l: &LabelBox| l.height.max(line_height);
    let p = metrics.pad.1;
    let mut y = p;
    let mut widest = f64::NEG_INFINITY;
    let row = |text: String, label: LabelBox, style: Style, y: f64| Row {
        text,
        label,
        x: 0.0,
        y,
        centred: true,
        style,
        ast: None,
    };
    let annotation = node.annotations.first().map(|first| {
        let text = format!("«{first}»");
        let label = m.lay(&m.read(&text, false), &m.font, f64::INFINITY, Style::NONE);
        let r = row(text, label, Style::NONE, y);
        y += tall(&r.label);
        r
    });
    if let Some(a) = &annotation {
        widest = widest.max(a.label.width);
    }
    let title = class_title(node);
    // A label marked as a markdown string is read without its backticks.
    let source = if node.markdown {
        let unmarked = ClassNode {
            label: unquote(&node.label).to_owned(),
            ..node.clone()
        };
        m.read(&class_title(&unmarked), true)
    } else {
        m.read(&title, false)
    };
    let label = m.lay(&source, &m.font, f64::INFINITY, Style::BOLD);
    let name = row(title, label, Style::BOLD, y);
    y += tall(&name.label) + p;
    widest = widest.max(name.label.width);
    let none = node.attributes.is_empty() && node.methods.is_empty();
    let mut compartments = Vec::new();
    let mut dividers = Vec::new();
    for (methods, list) in [(false, &node.attributes), (true, &node.methods)] {
        // `hideEmptyMembersBox`: every empty compartment (attributes, methods, or both) is omitted.
        if metrics.hide_empty && list.is_empty() {
            continue;
        }
        dividers.push(y);
        let top = y;
        let mut rows: Vec<Row> = Vec::new();
        // D822: P above the rows and below them, under an empty attributes one too.
        let mut at = top + p;
        for member in list {
            let text = member_label(member);
            let style = classifier_style(member);
            let label = m.lay(&read_member(&text, m), &m.font, f64::INFINITY, style);
            if !rows.is_empty() {
                at += metrics.row_gap;
            }
            let h = tall(&label);
            widest = widest.max(label.width);
            rows.push(Row {
                text,
                label,
                x: metrics.pad.0,
                y: at,
                centred: false,
                style,
                ast: Some(member.ast.clone()),
            });
            at += h;
        }
        let empty = if none { 1.5 * p } else { 2.0 * p };
        let height = if rows.is_empty() { empty } else { at + p - top };
        compartments.push(Compartment {
            methods,
            top,
            height,
            rows,
        });
        y = top + height;
    }
    let width = widest + 2.0 * metrics.pad.0;
    let centre = |mut r: Row| {
        r.x = width / 2.0;
        r
    };
    (
        width,
        y,
        annotation.map(centre),
        centre(name),
        compartments,
        dividers,
    )
}

/// The room each end marker takes out from the box, px (upstream `MARKER_ROOM`).
fn marker_room(kind: &str) -> f64 {
    match kind {
        "aggregation" | "composition" => 20.0,
        "extension" => 19.0,
        "dependency" => 13.0,
        "lollipop" => 14.0,
        _ => 0.0,
    }
}

/// The multiplicities' font size: the theme's `classTerminalFontSize`, else the diagram's.
fn terminal_size(theme: &Theme, fallback: f64) -> f64 {
    let n = theme.number("classTerminalFontSize");
    if n.is_finite() && n > 0.0 && n < 1000.0 {
        n
    } else {
        fallback
    }
}

/// Measures the model and builds the graph the layout engine gets.
pub fn prepare<'a>(
    model: &'a ClassModel,
    config: &ClassConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    warnings: &mut Vec<Diagnostic>,
) -> Prepared<'a> {
    let mut later = Vec::new();
    let lengths = config.lengths(warnings, &mut later);
    let units = PX_PROFILE;
    let font = Font {
        family: theme.value("fontFamily"),
        size: theme.number("fontSize"),
        weight: 400,
    };
    let terminal = Font {
        size: terminal_size(theme, font.size),
        ..font.clone()
    };
    let m = Measure {
        font,
        terminal,
        measurer,
        inline: theme.inline(),
        markdown_always_on: theme.markdown_always_on(),
    };
    let hierarchical = config.hierarchical_namespaces;
    let group_of =
        |ns: Option<&str>| parent_group(model, hierarchical, ns).map(|g| format!("s:{g}"));
    let box_pad = lengths.padding.unwrap_or(BOX_PAD);
    let metrics = Metrics {
        pad: (
            from_px(&units, box_pad, true, 0.0),
            from_px(&units, box_pad, false, 0.0),
        ),
        row_gap: from_px(&units, ROW_GAP, false, 0.0),
        hide_empty: config.hide_empty_members_box,
    };

    // Groups, outermost first (a stable sort on depth).
    let mut depth_of: HashMap<String, usize> = HashMap::new();
    let mut groups = Vec::new();
    for g in namespace_groups(model, hierarchical) {
        let depth = g
            .parent
            .as_ref()
            .map_or(0, |p| depth_of.get(p).copied().unwrap_or(0) + 1);
        depth_of.insert(g.id.clone(), depth);
        groups.push(GroupView {
            layout_id: format!("s:{}", g.id),
            label: m.marked(&g.label, g.markdown),
            id: g.id,
            ast: g.ast,
            parent: g.parent.map(|p| format!("s:{p}")),
            depth,
        });
    }
    groups.sort_by_key(|g| g.depth);

    let mut class_ids: HashMap<&str, usize> = HashMap::new();
    let mut boxes = Vec::new();
    for node in &model.classes {
        let (width, height, annotation, name, compartments, dividers) =
            measure_box(node, &m, &metrics);
        class_ids.insert(node.id.as_str(), boxes.len());
        boxes.push(BoxView {
            layout_id: format!("c:{}", node.id),
            node,
            width,
            height,
            annotation,
            name,
            compartments,
            dividers,
            parent: group_of(node.parent.as_deref()),
        });
    }

    let note_pad = lengths.padding.unwrap_or(NOTE_PAD);
    let mut edges = Vec::new();
    let mut notes = Vec::new();
    for note in &model.notes {
        let text = m.marked(&note.text, note.markdown);
        let view = NoteView {
            layout_id: format!("t:{}", note.id),
            note,
            width: text.width + 2.0 * from_px(&units, note_pad, true, 0.0),
            height: text.height + 2.0 * from_px(&units, note_pad, false, 0.0),
            label: text,
            parent: group_of(note.parent.as_deref()),
        };
        // v12 looked the class up by the name as written, so `note for A~T~` gets no edge.
        if let Some(&target) = note.class.as_deref().and_then(|c| class_ids.get(c)) {
            edges.push(EdgeView {
                layout_id: format!("note>:{}", note.id),
                kind: EdgeKind::Note,
                relation: None,
                note: Some(note),
                source: view.layout_id.clone(),
                target: boxes[target].layout_id.clone(),
                dashed: true,
                start_marker: "none",
                end_marker: "none",
                label: None,
                start_label: None,
                end_label: None,
            });
        }
        notes.push(view);
    }

    let patch = units.builder.label_patch;
    let mut interface_ids: HashMap<&str, usize> = HashMap::new();
    let mut interfaces = Vec::new();
    for iface in &model.interfaces {
        let text = m.label(&iface.label, f64::INFINITY, false);
        let parent = class_ids
            .get(iface.class_id.as_str())
            .and_then(|&i| boxes[i].parent.clone());
        interface_ids.insert(iface.id.as_str(), interfaces.len());
        interfaces.push(InterfaceView {
            layout_id: format!("i:{}", iface.id),
            iface,
            width: text.width + patch.0,
            height: text.height + patch.1,
            label: text,
            parent,
        });
    }

    let edge_wrap = units.builder.edge_wrap;
    let end_of = |id: &str, kind: &str| -> Option<String> {
        (kind == "lollipop")
            .then(|| {
                interface_ids
                    .get(id)
                    .map(|&i| interfaces[i].layout_id.clone())
            })
            .flatten()
            .or_else(|| class_ids.get(id).map(|&i| boxes[i].layout_id.clone()))
    };
    // A written `"none"` multiplicity drew nothing in v12.
    let multiplicity = |text: Option<&str>| match text {
        None | Some("" | "none") => None,
        Some(t) => Some(m.lay(&m.read(t, false), &m.terminal, f64::INFINITY, Style::NONE)),
    };
    for (index, rel) in model.relations.iter().enumerate() {
        let (Some(source), Some(target)) = (
            end_of(&rel.start.id, rel.start.kind),
            end_of(&rel.end.id, rel.end.kind),
        ) else {
            continue;
        };
        let middle = rel
            .label
            .as_deref()
            .filter(|l| !l.is_empty())
            .map(|l| m.label(l, edge_wrap, false));
        let lollipop = rel.start.kind == "lollipop" || rel.end.kind == "lollipop";
        edges.push(EdgeView {
            layout_id: rel.ast.clone(),
            kind: if lollipop {
                EdgeKind::Lollipop
            } else {
                EdgeKind::Relation
            },
            relation: Some((index + 1, rel)),
            note: None,
            source,
            target,
            dashed: rel.line == "dotted",
            start_marker: rel.start.kind,
            end_marker: rel.end.kind,
            label: middle.filter(|l| l.width > 0.0),
            start_label: multiplicity(rel.start.multiplicity.as_deref()),
            end_label: multiplicity(rel.end.multiplicity.as_deref()),
        });
    }

    // The labels are measured: their inline span warnings, the curve's, then the later lengths'.
    warnings.extend(theme.inline().take());
    let mut curves = CurveResolver::new(theme.curve(), CLASS_CURVE);
    let curve = curves.curve(&[config.curve.as_deref()]);
    warnings.append(&mut curves.reporter.warnings);
    warnings.append(&mut later);
    let graph = layout_graph(
        model,
        &lengths,
        &units,
        curve,
        &boxes,
        &notes,
        &interfaces,
        &groups,
        &edges,
    );
    Prepared {
        graph,
        boxes,
        notes,
        interfaces,
        groups,
        edges,
        curve,
    }
}

#[allow(clippy::too_many_arguments)]
fn layout_graph(
    model: &ClassModel,
    lengths: &Lengths,
    units: &UnitProfile,
    curve: Curve,
    boxes: &[BoxView<'_>],
    notes: &[NoteView<'_>],
    interfaces: &[InterfaceView<'_>],
    groups: &[GroupView],
    edges: &[EdgeView<'_>],
) -> LayoutGraph {
    let b = &units.builder;
    let direction = match model.direction.as_str() {
        "BT" => Dir::BT,
        "LR" => Dir::LR,
        "RL" => Dir::RL,
        _ => Dir::TB,
    };
    let from_config = |value: Option<f64>, fallback: f64, horizontal: bool, min: f64| match value {
        Some(v) => from_px(units, v, horizontal, min),
        None => fallback,
    };
    // `class.nodeSpacing` runs across the flow and `class.rankSpacing` along it.
    let (spacing, turned) = graph_spacing(
        units,
        direction,
        lengths.node_spacing,
        lengths.rank_spacing,
        0.0,
    );
    let group_px = lengths.padding.unwrap_or(GROUP_PAD);
    let group_pad = (
        from_px(units, group_px, true, 0.0),
        from_px(units, group_px, false, 0.0),
    );
    let size = |l: &LabelBox| Size {
        width: l.width,
        height: l.height,
    };
    let marker = |kind: &str| {
        let length = marker_room(kind);
        (units.grid.is_none() && length > 0.0).then_some(EndMarker {
            length,
            width: MARKER_ACROSS,
        })
    };
    let node = |id: &str, width: f64, height: f64, parent: &Option<String>| LayoutNode {
        id: id.to_owned(),
        width,
        height,
        parent: parent.clone(),
        ..LayoutNode::default()
    };
    let mut nodes: Vec<LayoutNode> = boxes
        .iter()
        .map(|v| node(&v.layout_id, v.width, v.height, &v.parent))
        .collect();
    nodes.extend(
        notes
            .iter()
            .map(|v| node(&v.layout_id, v.width, v.height, &v.parent)),
    );
    nodes.extend(
        interfaces
            .iter()
            .map(|v| node(&v.layout_id, v.width, v.height, &v.parent)),
    );
    LayoutGraph {
        align: Vec::new(),
        direction,
        nodes,
        groups: groups
            .iter()
            .map(|g| {
                let titled = g.label.height > 0.0;
                LayoutGroup {
                    id: g.layout_id.clone(),
                    parent: g.parent.clone(),
                    padding: Padding {
                        top: group_pad.1,
                        right: group_pad.0,
                        bottom: group_pad.1,
                        left: group_pad.0,
                    },
                    title: titled.then(|| size(&g.label)),
                    ..LayoutGroup::default()
                }
            })
            .collect(),
        edges: edges
            .iter()
            .map(|e| LayoutEdge {
                ports: Default::default(),
                // The engine takes a marker at the target alone as given; others say where
                // theirs are (D682): a label sits midway along the line the markers leave.
                heads: (e.start_marker != "none" || e.end_marker == "none").then_some(EdgeHeads {
                    source: e.start_marker != "none",
                    target: e.end_marker != "none",
                }),
                sides: Default::default(),
                border: Default::default(),
                id: e.layout_id.clone(),
                source: e.source.clone(),
                target: e.target.clone(),
                min_len: 1.0,
                label: e.label.as_ref().map(|l| Size {
                    width: l.width + b.label_patch.0,
                    height: l.height + b.label_patch.1,
                }),
                start_label: e.start_label.as_ref().map(size),
                end_label: e.end_label.as_ref().map(size),
                start_marker: marker(e.start_marker),
                end_marker: marker(e.end_marker),
                via: Vec::new(),
            })
            .collect(),
        spacing,
        turned_spacing: turned,
        diagram_padding: Some(if units.grid.is_none() {
            from_config(lengths.diagram_padding, b.diagram_padding, true, 0.0)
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

/// Measures the model and lays it out with the layered engine.
///
/// # Errors
///
/// When the layout engine refuses the graph.
pub fn layout_class<'a>(
    model: &'a ClassModel,
    config: &ClassConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    warnings: &mut Vec<Diagnostic>,
) -> Result<ClassLayout<'a>, LayoutError> {
    let mut class = prepare(model, config, theme, measurer, warnings);
    // `c:`, `s:`, `t:` and `i:` (class, namespace, note, interface) before the id as written.
    set_placement_keys(&mut class.graph, theme.engine(), |id| {
        id.split_once(':').map(|(_, id)| id.to_owned())
    });
    warnings.extend(theme.inline().take());
    let mut laid = naiad_core::layout::layout_with(theme.engine(), &class.graph)?;
    laid.report(warnings);
    Ok(ClassLayout { model: laid, class })
}
