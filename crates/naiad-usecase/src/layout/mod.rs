// Ported from @mermaid-js/diagram-usecase 13.0.0-beta.5, `src/layout/prepare.ts`,
// `src/layout/layout.ts`, `src/layout/sizing.ts`, `src/layout/metrics.ts`,
// `src/ascii/sizing.ts` and `src/labels.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Measures the model into views (actors, use cases, notes, JSON tables, boundaries and
//! edges), builds the graph the layout engine gets, lays it out (twice when a note lands away
//! from its target) and, in px, moves each end on an oval use case onto the oval.

pub mod clip;
pub mod notes;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use naiad_core::layout::grid::set_placement_keys;
use naiad_core::layout::units::{PX_PROFILE, UnitProfile, from_px};
use naiad_core::layout::{
    Dir, LayoutEdge, LayoutError, LayoutGraph, LayoutGroup, LayoutModel, LayoutNode, LayoutSpacing,
    Padding, Size,
};
use naiad_core::preprocess::js_trim;
use naiad_core::shared::route::{Curve, CurveResolver, curve_routing};
use naiad_core::svg::{CheckedStyle, Value, check_style};
use naiad_core::text::{
    Font, LabelBox, LabelOptions, LabelSource, Markup, Measurer, Style, font_size_px,
    layout_label_with,
};
use naiad_core::theme::Theme;

/// The curve a relationship or note line is drawn with when neither curve key is set.
const USECASE_CURVE: Curve = Curve::Curved;
use naiad_core::{Diagnostic, Range, jsnum};

use crate::config::{ConfigFont, LayoutConfig, MAX_LENGTH, NORMAL, UsecaseConfig, font_weight};
use crate::model::{
    Actor, Boundary, JsonRow, JsonTable, LabelType, Note, Relationship, UseCase, UsecaseModel,
};

/// A styled `font-size` the layout cannot measure: the label is measured at the element's own.
pub const USECASE_STYLE_IGNORED: &str = "USECASE_STYLE_IGNORED";

/// The layout's px metrics (v12's constants).
pub mod px {
    /// The actor glyph's box.
    pub const GLYPH_WIDTH: f64 = 56.0;
    /// The actor glyph's box.
    pub const GLYPH_HEIGHT: f64 = 72.0;
    /// Between the glyph and the first label under it.
    pub const LABEL_GAP: f64 = 8.0;
    /// Between the stereotype and the name under it.
    pub const STEREOTYPE_GAP: f64 = 2.0;
    /// Round the glyph and its labels.
    pub const ACTOR_PAD: f64 = 10.0;
    /// Between an oval's label block and the oval.
    pub const ELLIPSE_INSET: f64 = 20.0;
    /// Between a business oval's stereotype and its label.
    pub const BUSINESS_GAP: f64 = 2.0;
    /// Round a note's label.
    pub const NOTE_PAD: f64 = 10.0;
    /// Inside each JSON cell, across.
    pub const CELL_PAD_X: f64 = 8.0;
    /// Inside each JSON cell, down.
    pub const CELL_PAD_Y: f64 = 4.0;
    /// A JSON table's outer border.
    pub const BORDER: f64 = 1.0;
    /// JSON cells wrap here.
    pub const CELL_WRAP: f64 = 200.0;
    /// Between a boundary's frame and its content.
    pub const BOUNDARY_PAD: f64 = 20.0;
    /// A package tab is the title plus this high.
    pub const TAB_PAD: f64 = 10.0;
    /// A package tab is the title plus this wide…
    pub const TAB_WIDTH_PAD: f64 = 20.0;
    /// … and at least this.
    pub const TAB_MIN: f64 = 80.0;
    /// Boundary titles wrap here.
    pub const TITLE_WRAP: f64 = 200.0;
    /// Edge labels are drawn this size.
    pub const EDGE_FONT_SIZE: f64 = 10.0;
}

/// The SVG's stereotype quotes.
pub const ANGLE_QUOTES: (&str, &str) = ("«", "»");
/// The `ascii` charset's.
pub const ASCII_QUOTES: (&str, &str) = ("<<", ">>");

/// The actor's lengths.
#[derive(Debug, Clone, Copy)]
pub struct ActorSizing {
    /// The glyph's width.
    pub glyph_width: f64,
    /// The glyph's height.
    pub glyph_height: f64,
    /// Between the glyph and the first label.
    pub label_gap: f64,
    /// Between the stereotype and the name.
    pub stereotype_gap: f64,
    /// Round it all.
    pub pad: f64,
}

/// A JSON table's lengths.
#[derive(Debug, Clone, Copy)]
pub struct JsonSizing {
    /// Inside each cell, across.
    pub cell_pad_x: f64,
    /// Inside each cell, down.
    pub cell_pad_y: f64,
    /// The outer border.
    pub border: f64,
    /// The rule under the title and between the columns.
    pub rule: f64,
}

/// The lengths and shape forms the views and the graph read, for one unit profile.
#[derive(Debug, Clone)]
pub struct Sizing {
    /// The unit profile.
    pub units: UnitProfile,
    /// The stereotype quotes.
    pub quotes: (&'static str, &'static str),
    /// Labels wrap here.
    pub wrap: f64,
    /// The least width of a use case, a note or a JSON table.
    pub min_width: f64,
    /// Boundary titles wrap here.
    pub title_wrap: f64,
    /// JSON cells wrap here.
    pub cell_wrap: f64,
    /// Edge labels wrap here.
    pub edge_wrap: f64,
    /// The actor.
    pub actor: ActorSizing,
    /// An oval's padding.
    pub oval_pad: (f64, f64),
    /// A rect use case's padding.
    pub rect_pad: (f64, f64),
    /// A business oval's gap over its label.
    pub business_gap: f64,
    /// The least label block height.
    pub min_block_height: f64,
    /// A note's padding.
    pub note_pad: (f64, f64),
    /// A JSON table.
    pub json: JsonSizing,
    /// Package tabs are drawn.
    pub tabs: bool,
    /// Ends on an oval keep to the middle half of its side.
    pub oval_span: bool,
    /// A frame's padding and its top when titled.
    pub frame: (f64, f64),
    /// On the grid (text output).
    pub cells: bool,
}

impl Sizing {
    /// v12's px lengths.
    pub fn px(config: &LayoutConfig) -> Self {
        let b = PX_PROFILE.builder;
        Sizing {
            units: PX_PROFILE,
            quotes: ANGLE_QUOTES,
            wrap: config.wrapping_width,
            min_width: config.min_node_width,
            title_wrap: px::TITLE_WRAP,
            cell_wrap: px::CELL_WRAP,
            edge_wrap: b.edge_wrap,
            actor: ActorSizing {
                glyph_width: px::GLYPH_WIDTH,
                glyph_height: px::GLYPH_HEIGHT,
                label_gap: px::LABEL_GAP,
                stereotype_gap: px::STEREOTYPE_GAP,
                pad: px::ACTOR_PAD,
            },
            oval_pad: (px::ELLIPSE_INSET, px::ELLIPSE_INSET),
            rect_pad: b.node_pad,
            business_gap: px::BUSINESS_GAP,
            min_block_height: 0.0,
            note_pad: (px::NOTE_PAD, px::NOTE_PAD),
            json: JsonSizing {
                cell_pad_x: px::CELL_PAD_X,
                cell_pad_y: px::CELL_PAD_Y,
                border: px::BORDER,
                rule: 0.0,
            },
            tabs: true,
            oval_span: true,
            frame: (px::BOUNDARY_PAD, px::BOUNDARY_PAD),
            cells: false,
        }
    }

    /// The text output's lengths in the cells of `units`; `<<`/`>>` quotes when `ascii`.
    pub fn cells(units: UnitProfile, ascii: bool, config: &LayoutConfig) -> Self {
        let b = units.builder;
        let side = 1.0;
        let boxed = (side + b.node_pad.0, side + b.node_pad.1);
        Sizing {
            units,
            quotes: if ascii { ASCII_QUOTES } else { ANGLE_QUOTES },
            wrap: if config.set.contains("wrappingWidth") {
                from_px(&units, config.wrapping_width, true, 1.0)
            } else {
                b.wrap_width
            },
            min_width: if config.set.contains("minNodeWidth") {
                from_px(&units, config.min_node_width, true, 0.0)
            } else {
                0.0
            },
            title_wrap: f64::INFINITY,
            cell_wrap: b.wrap_width,
            edge_wrap: b.edge_wrap,
            actor: ActorSizing {
                glyph_width: 3.0,
                glyph_height: 3.0,
                label_gap: 0.0,
                stereotype_gap: 0.0,
                pad: 0.0,
            },
            oval_pad: boxed,
            rect_pad: boxed,
            business_gap: 0.0,
            min_block_height: 1.0,
            note_pad: boxed,
            json: JsonSizing {
                cell_pad_x: b.node_pad.0,
                cell_pad_y: b.node_pad.1,
                border: side,
                rule: side,
            },
            tabs: false,
            oval_span: false,
            frame: (b.group_pad, b.title_pad),
            cells: true,
        }
    }
}

/// An end's marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    /// Nothing.
    None,
    /// A filled arrowhead.
    Point,
    /// A filled circle.
    Circle,
    /// A cross.
    Cross,
    /// A generalization's hollow triangle.
    Extension,
}

/// A relationship's markers (v12 `associationMarkers`, `relationshipVisuals`).
fn markers_of(r: &Relationship) -> (Marker, Marker) {
    use Marker::*;
    if r.kind == "generalization" {
        return (None, Extension);
    }
    if r.kind != "association" {
        return (None, Point);
    }
    match r.arrow_type.as_str() {
        "point" => (None, Point),
        "reversedPoint" => (Point, None),
        "circle" => (None, Circle),
        "cross" => (None, Cross),
        "reversedCircle" => (Circle, None),
        "reversedCross" => (Cross, None),
        _ => (None, None),
    }
}

/// A note's line, by the note's id: v12's internal edge id.
pub fn note_edge_id(id: &str) -> String {
    format!("{id}-edge")
}

/// A stereotype as drawn.
pub fn stereotype_text(s: &str, quotes: (&str, &str)) -> String {
    format!("{}{s}{}", quotes.0, quotes.1)
}

/// A relationship's label as v12 drew it: `«include»`, `«extend»`, an association's label.
pub fn relation_text(r: &Relationship, quotes: (&str, &str)) -> Option<String> {
    if r.kind == "include" || r.kind == "extend" {
        return Some(stereotype_text(&r.kind, quotes));
    }
    if r.kind == "association"
        && let Some(l) = r.label.as_ref().filter(|l| !l.is_empty())
    {
        return Some(l.clone());
    }
    None
}

/// An actor's view.
#[derive(Debug, Clone)]
pub struct ActorView<'a> {
    /// The actor.
    pub actor: &'a Actor,
    /// Its label.
    pub label: LabelBox,
    /// Its stereotype.
    pub stereotype: Option<LabelBox>,
    /// Down from the box's top to the glyph.
    pub glyph_top: f64,
    /// … to the stereotype.
    pub stereotype_top: f64,
    /// … to the label.
    pub label_top: f64,
}

/// A use case's view.
#[derive(Debug, Clone)]
pub struct UseCaseView<'a> {
    /// The use case.
    pub use_case: &'a UseCase,
    /// An oval.
    pub oval: bool,
    /// Its label.
    pub label: LabelBox,
    /// Its stereotype.
    pub stereotype: Option<LabelBox>,
    /// Between the stereotype and the label.
    pub stereotype_gap: f64,
    /// The label block.
    pub block: Size,
}

/// A note's view.
#[derive(Debug, Clone)]
pub struct NoteView<'a> {
    /// The note.
    pub note: &'a Note,
    /// Its label.
    pub label: LabelBox,
    /// The layout id of its target.
    pub target: String,
}

/// A JSON table row's view.
#[derive(Debug, Clone)]
pub struct RowView<'a> {
    /// The row.
    pub row: &'a JsonRow,
    /// The key cell.
    pub key: LabelBox,
    /// The value cell.
    pub value: LabelBox,
    /// Down from the table's top.
    pub top: f64,
    /// Its height.
    pub height: f64,
}

/// A JSON table's view.
#[derive(Debug, Clone)]
pub struct JsonView<'a> {
    /// The table.
    pub table: &'a JsonTable,
    /// The id, its title.
    pub title: LabelBox,
    /// The border's width.
    pub border: f64,
    /// The title row's height.
    pub title_height: f64,
    /// The key column's width.
    pub key_width: f64,
    /// The value column's width.
    pub value_width: f64,
    /// The rows.
    pub rows: Vec<RowView<'a>>,
}

/// What a node is.
#[derive(Debug, Clone)]
pub enum NodeKind<'a> {
    /// An actor.
    Actor(ActorView<'a>),
    /// A use case.
    UseCase(UseCaseView<'a>),
    /// A note.
    Note(NoteView<'a>),
    /// A JSON table.
    Json(JsonView<'a>),
}

/// A measured node.
#[derive(Debug, Clone)]
pub struct NodeView<'a> {
    /// Its AST id, also its layout id.
    pub id: String,
    /// What it is.
    pub kind: NodeKind<'a>,
    /// Its font.
    pub font: Font,
    /// Its checked style.
    pub style: Rc<CheckedStyle>,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// The boundary it is in, by AST id.
    pub parent: Option<String>,
}

impl NodeView<'_> {
    /// An oval use case: its ends are clipped to the oval.
    pub fn is_oval(&self) -> bool {
        matches!(&self.kind, NodeKind::UseCase(u) if u.oval)
    }
}

/// A boundary's view.
#[derive(Debug, Clone)]
pub struct BoundaryView<'a> {
    /// Its AST id.
    pub id: String,
    /// The boundary.
    pub boundary: &'a Boundary,
    /// Its title.
    pub label: LabelBox,
    /// Its checked style.
    pub style: Rc<CheckedStyle>,
    /// Its font.
    pub font: Font,
    /// A package's tab.
    pub tab: Option<Size>,
}

/// What an edge draws.
#[derive(Debug, Clone, Copy)]
pub enum EdgeKind<'a> {
    /// A relationship.
    Relation(&'a Relationship),
    /// A note's line.
    Note(&'a Note),
}

/// An edge's view.
#[derive(Debug, Clone)]
pub struct EdgeView<'a> {
    /// Its layout id.
    pub id: String,
    /// What it draws.
    pub kind: EdgeKind<'a>,
    /// The source's layout id.
    pub source: String,
    /// The target's layout id.
    pub target: String,
    /// Dotted (include, extend, a note's).
    pub dotted: bool,
    /// The start and end markers.
    pub markers: (Marker, Marker),
    /// A relationship's label.
    pub label: Option<LabelBox>,
    /// Its checked style.
    pub style: Rc<CheckedStyle>,
    /// A relationship's font.
    pub font: Option<Font>,
}

impl EdgeView<'_> {
    /// The AST id of what it draws.
    pub fn ast_id(&self) -> &str {
        match self.kind {
            EdgeKind::Relation(r) => &r.ast_id,
            EdgeKind::Note(n) => &n.ast_id,
        }
    }
}

/// The measured model and the graph the layout engine gets.
#[derive(Debug, Clone)]
pub struct Prepared<'a> {
    /// The graph.
    pub graph: LayoutGraph,
    /// Actors, use cases, notes and JSON tables, in that order.
    pub nodes: Vec<NodeView<'a>>,
    /// Model ids to layout ids.
    pub layout_ids: HashMap<String, String>,
    /// Boundaries.
    pub boundaries: Vec<BoundaryView<'a>>,
    /// Relationships whose ends exist, then the notes' lines.
    pub edges: Vec<EdgeView<'a>>,
    /// The config as read.
    pub config: LayoutConfig,
    /// The curve relationship and note lines are drawn with.
    pub curve: Curve,
    /// The front-matter title.
    pub title: Option<LabelBox>,
}

impl<'a> Prepared<'a> {
    /// The node with this layout id.
    pub fn node(&self, id: &str) -> Option<&NodeView<'a>> {
        self.nodes.iter().find(|n| n.id == id)
    }
}

/// A laid-out use case diagram.
#[derive(Debug, Clone)]
pub struct UsecaseLayout<'a> {
    /// The engine's output, ends clipped to ovals.
    pub model: LayoutModel,
    /// The measured views.
    pub prepared: Prepared<'a>,
}

/// A text drawn as written: a stereotype, an include or extend label, a JSON table's id or
/// cell, the title. `&`, `<` and `>` are escaped, which the label layout decodes back, as text.
fn as_written(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn value_text(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone(),
        Value::Num(n) => jsnum::to_string(*n),
        _ => String::new(),
    }
}

struct Measure<'m> {
    measurer: &'m dyn Measurer,
    theme: &'m Theme,
    class_defs: HashMap<&'m str, &'m [String]>,
    styles: HashMap<String, Rc<CheckedStyle>>,
    warned: HashSet<String>,
    /// v12's HTML labels kept a long word whole; in cells it is split to fit its box.
    keep_words: bool,
}

impl<'m> Measure<'m> {
    fn font(&mut self, font: &Font, style: &CheckedStyle, warnings: &mut Vec<Diagnostic>) -> Font {
        let t = &style.text;
        let weight = t
            .get("font-weight")
            .and_then(|v| font_weight(&value_text(v)))
            .unwrap_or(font.weight);
        let Some(given) = t.get("font-size") else {
            return Font {
                weight,
                ..font.clone()
            };
        };
        let text = value_text(given);
        if let Some(size) = font_size_px(&text, font.size)
            && size > 0.0
            && size < MAX_LENGTH
        {
            return Font {
                size,
                weight,
                ..font.clone()
            };
        }
        if self.warned.insert(text.clone()) {
            warnings.push(Diagnostic::warning(
                USECASE_STYLE_IGNORED,
                format!(
                    "Ignored font-size {}: the usecase layout cannot measure it; using {}px",
                    serde_json::to_string(&text).unwrap_or_default(),
                    jsnum::to_string(font.size)
                ),
                Range::default(),
            ));
        }
        Font {
            weight,
            ..font.clone()
        }
    }

    fn label(
        &self,
        text: &str,
        font: &Font,
        max: f64,
        style: &CheckedStyle,
        kind: Option<LabelType>,
    ) -> LabelBox {
        // A label is read by core's label handler, with the parser's mark for a markdown string
        // (and the render's markdown warning); any other text is drawn as written.
        let source = match kind {
            Some(kind) => self.theme.read_label(text, kind == LabelType::Markdown),
            None => LabelSource {
                text: as_written(text),
                markup: Markup::Plain,
            },
        };
        let italic = style.text.str("font-style") == Some("italic");
        layout_label_with(
            &source.text,
            font,
            max,
            self.measurer,
            LabelOptions {
                inline: Some(self.theme.inline()),
                markup: source.markup,
                style: if italic { Style::ITALIC } else { Style::NONE },
                keep_words: self.keep_words,
                ..Default::default()
            },
        )
    }

    fn style_of(
        &mut self,
        classes: &[String],
        own: &[String],
        warnings: &mut Vec<Diagnostic>,
    ) -> Rc<CheckedStyle> {
        let mut decls: Vec<String> = Vec::new();
        for name in std::iter::once("default").chain(classes.iter().map(String::as_str)) {
            if let Some(styles) = self.class_defs.get(name) {
                decls.extend(styles.iter().map(|s| js_trim(s).to_owned()));
            }
        }
        decls.extend(own.iter().map(|s| js_trim(s).to_owned()));
        let key = decls.join(";");
        if let Some(s) = self.styles.get(&key) {
            return s.clone();
        }
        // The labels measured so far warn first.
        warnings.extend(self.theme.inline().take());
        let style = Rc::new(check_style(&decls, warnings));
        self.styles.insert(key, style.clone());
        style
    }
}

struct Fonts {
    actor: Font,
    usecase: Font,
    base: Font,
    edge: Font,
}

fn font_of(font: &ConfigFont, family: &str) -> Font {
    Font {
        family: font.family.clone().unwrap_or_else(|| family.to_owned()),
        size: font.size,
        weight: font.weight,
    }
}

struct Parts<'m> {
    fonts: Fonts,
    measure: Measure<'m>,
    sizing: Sizing,
}

impl Parts<'_> {
    fn stereotype(
        &self,
        text: Option<&str>,
        font: &Font,
        style: &CheckedStyle,
    ) -> Option<LabelBox> {
        text.map(|t| {
            self.measure.label(
                &stereotype_text(t, self.sizing.quotes),
                font,
                self.sizing.wrap,
                style,
                None,
            )
        })
    }
}

fn actor_view<'a>(
    actor: &'a Actor,
    parent: Option<String>,
    parts: &mut Parts<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> NodeView<'a> {
    let a = parts.sizing.actor;
    let style = parts
        .measure
        .style_of(&actor.classes, &actor.styles, warnings);
    let font = parts.measure.font(&parts.fonts.actor, &style, warnings);
    let label = parts.measure.label(
        &actor.label,
        &font,
        parts.sizing.wrap,
        &style,
        Some(actor.label_type),
    );
    let stereotype = parts.stereotype(actor.stereotype.as_deref(), &font, &style);
    let glyph_top = a.pad;
    let stereotype_top = glyph_top + a.glyph_height + a.label_gap;
    let label_top = stereotype_top
        + stereotype
            .as_ref()
            .map_or(0.0, |s| s.height + a.stereotype_gap);
    let width = a
        .glyph_width
        .max(label.width)
        .max(stereotype.as_ref().map_or(0.0, |s| s.width))
        + 2.0 * a.pad;
    let height = label_top + label.height + a.pad;
    NodeView {
        id: actor.ast_id.clone(),
        kind: NodeKind::Actor(ActorView {
            actor,
            label,
            stereotype,
            glyph_top,
            stereotype_top,
            label_top,
        }),
        font,
        style,
        width,
        height,
        parent,
    }
}

fn use_case_view<'a>(
    u: &'a UseCase,
    parent: Option<String>,
    parts: &mut Parts<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> NodeView<'a> {
    let s = &parts.sizing;
    let style = parts.measure.style_of(&u.classes, &u.styles, warnings);
    let font = parts.measure.font(&parts.fonts.usecase, &style, warnings);
    let label = parts
        .measure
        .label(&u.label, &font, s.wrap, &style, Some(u.label_type));
    let stereotype = parts.stereotype(u.stereotype.as_deref(), &font, &style);
    let oval = u.shape == "ellipse";
    let business = oval && u.business;
    let stereotype_gap = if stereotype.is_some() && business {
        s.business_gap
    } else {
        0.0
    };
    let lines = label.height
        + stereotype
            .as_ref()
            .map_or(0.0, |st| st.height + stereotype_gap);
    let block = Size {
        width: label
            .width
            .max(stereotype.as_ref().map_or(0.0, |st| st.width))
            .max(s.min_width),
        height: lines.max(s.min_block_height),
    };
    let pad = if oval { s.oval_pad } else { s.rect_pad };
    NodeView {
        id: u.ast_id.clone(),
        width: block.width + 2.0 * pad.0,
        height: block.height + 2.0 * pad.1,
        kind: NodeKind::UseCase(UseCaseView {
            use_case: u,
            oval,
            label,
            stereotype,
            stereotype_gap,
            block,
        }),
        font,
        style,
        parent,
    }
}

fn note_view<'a>(
    note: &'a Note,
    target: String,
    parts: &mut Parts<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> NodeView<'a> {
    let s = &parts.sizing;
    let style = parts.measure.style_of(&[], &[], warnings);
    let font = parts.measure.font(&parts.fonts.base, &style, warnings);
    let label = parts
        .measure
        .label(&note.label, &font, s.wrap, &style, Some(note.label_type));
    let pad = s.note_pad;
    NodeView {
        id: note.ast_id.clone(),
        width: label.width.max(s.min_width) + 2.0 * pad.0,
        height: label.height + 2.0 * pad.1,
        kind: NodeKind::Note(NoteView {
            note,
            label,
            target,
        }),
        font,
        style,
        parent: None,
    }
}

fn json_view<'a>(
    table: &'a JsonTable,
    parts: &mut Parts<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> NodeView<'a> {
    let s = &parts.sizing;
    let j = s.json;
    let style = parts
        .measure
        .style_of(&table.classes, &table.styles, warnings);
    let font = parts.measure.font(&parts.fonts.base, &style, warnings);
    let m = &parts.measure;
    let title = m.label(&table.id, &font, f64::INFINITY, &style, None);
    let cells: Vec<(&JsonRow, LabelBox, LabelBox)> = table
        .rows
        .iter()
        .map(|row| {
            (
                row,
                m.label(&row.key, &font, s.cell_wrap, &style, None),
                m.label(&row.value, &font, s.cell_wrap, &style, None),
            )
        })
        .collect();
    let rule = if cells.is_empty() { 0.0 } else { j.rule };
    let mut keys = 0.0f64;
    let mut values = 0.0f64;
    for (_, k, v) in &cells {
        keys = keys.max(k.width);
        values = values.max(v.width);
    }
    let key_width = keys + 2.0 * j.cell_pad_x;
    let title_width = title.width.max(s.min_width) + 2.0 * j.cell_pad_x;
    let inner = title_width.max(key_width + j.rule + values + 2.0 * j.cell_pad_x);
    let title_height = title.height + 2.0 * j.cell_pad_y;
    let mut top = j.border + title_height + rule;
    let rows = cells
        .into_iter()
        .map(|(row, key, value)| {
            let height = key.height.max(value.height) + 2.0 * j.cell_pad_y;
            let v = RowView {
                row,
                key,
                value,
                top,
                height,
            };
            top += height;
            v
        })
        .collect();
    NodeView {
        id: table.ast_id.clone(),
        width: inner + 2.0 * j.border,
        height: top + j.border,
        kind: NodeKind::Json(JsonView {
            table,
            title,
            border: j.border,
            title_height,
            key_width,
            value_width: inner - key_width - j.rule,
            rows,
        }),
        font,
        style,
        parent: None,
    }
}

fn boundary_view<'a>(
    b: &'a Boundary,
    parts: &mut Parts<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> BoundaryView<'a> {
    let style = parts.measure.style_of(&b.classes, &b.styles, warnings);
    let font = parts.measure.font(&parts.fonts.base, &style, warnings);
    let label = parts.measure.label(
        &b.label,
        &font,
        parts.sizing.title_wrap,
        &style,
        Some(b.label_type),
    );
    let tab = (b.kind == "package" && parts.sizing.tabs).then(|| Size {
        width: px::TAB_MIN.max(label.width + px::TAB_WIDTH_PAD),
        height: label.height + px::TAB_PAD,
    });
    BoundaryView {
        id: b.ast_id.clone(),
        boundary: b,
        label,
        style,
        font,
        tab,
    }
}

fn relation_view<'a>(
    r: &'a Relationship,
    source: String,
    target: String,
    parts: &mut Parts<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> EdgeView<'a> {
    let text = relation_text(r, parts.sizing.quotes);
    let style = parts.measure.style_of(&r.classes, &r.styles, warnings);
    let font = parts.measure.font(&parts.fonts.edge, &style, warnings);
    // Include and extend labels are drawn as written whatever the model says.
    let kind = (r.kind == "association").then(|| r.label_type.unwrap_or(LabelType::Text));
    // A label of only whitespace draws no tag, so it takes no room either.
    let label = text
        .map(|t| {
            parts
                .measure
                .label(&t, &font, parts.sizing.edge_wrap, &style, kind)
        })
        .filter(|l| !naiad_core::shared::graph::blank(l));
    EdgeView {
        id: r.ast_id.clone(),
        kind: EdgeKind::Relation(r),
        source,
        target,
        dotted: r.kind == "include" || r.kind == "extend",
        markers: markers_of(r),
        label,
        style,
        font: Some(font),
    }
}

/// The graph direction a model's `direction` names.
pub fn dir_of(s: &str) -> Dir {
    match s {
        "BT" => Dir::BT,
        "TB" => Dir::TB,
        "RL" => Dir::RL,
        _ => Dir::LR,
    }
}

fn layout_graph(
    direction: &str,
    nodes: &[NodeView<'_>],
    boundaries: &[BoundaryView<'_>],
    edges: &[EdgeView<'_>],
    config: &LayoutConfig,
    sizing: &Sizing,
    curve: Curve,
) -> LayoutGraph {
    let b = sizing.units.builder;
    let direction = dir_of(direction);
    let across = matches!(direction, Dir::LR | Dir::RL);
    let nodes = nodes
        .iter()
        .map(|v| LayoutNode {
            id: v.id.clone(),
            width: v.width,
            height: v.height,
            parent: v.parent.clone(),
            span: (v.is_oval() && sizing.oval_span)
                .then_some(if across { v.height } else { v.width } / 2.0),
            ..LayoutNode::default()
        })
        .collect();
    let groups = boundaries
        .iter()
        .map(|g| {
            let titled = g.tab.is_some() || g.label.height > 0.0;
            let (pad, titled_top) = sizing.frame;
            LayoutGroup {
                id: g.id.clone(),
                padding: Padding {
                    top: if titled { titled_top } else { pad },
                    right: pad,
                    bottom: pad,
                    left: pad,
                },
                title: g.tab.or_else(|| {
                    titled.then_some(Size {
                        width: g.label.width,
                        height: g.label.height,
                    })
                }),
                ..LayoutGroup::default()
            }
        })
        .collect();
    let edges = edges
        .iter()
        .map(|e| {
            let relation = matches!(e.kind, EdgeKind::Relation(_));
            LayoutEdge {
                id: e.id.clone(),
                source: e.source.clone(),
                target: e.target.clone(),
                min_len: match e.kind {
                    EdgeKind::Relation(r) => r.minlen,
                    EdgeKind::Note(_) => 1.0,
                },
                label: e
                    .label
                    .as_ref()
                    .filter(|l| relation && l.width > 0.0)
                    .map(|l| Size {
                        width: l.width + b.label_patch.0,
                        height: l.height + b.label_patch.1,
                    }),
                ..LayoutEdge::default()
            }
        })
        .collect();
    let mut graph = LayoutGraph {
        align: Vec::new(),
        direction,
        nodes,
        groups,
        edges,
        spacing: LayoutSpacing {
            node: config.node_spacing,
            rank: config.rank_spacing,
            edge: b.spacing.edge,
        },
        turned_spacing: None,
        diagram_padding: Some(config.diagram_padding),
        // On the grid every edge is routed at right angles whatever it asks.
        routing: Some(if sizing.cells {
            naiad_core::layout::EdgeRouting::Stepped
        } else {
            curve_routing(curve)
        }),
        head_room: Some(b.head_room),
        available_width: None,
        metrics: Some(sizing.units.engine),
        grid: None,
    };
    if sizing.cells {
        on_grid(&sizing.units, &mut graph, config);
    }
    graph
}

/// The graph in cells: on the grid, the spacing an author set converted, the profile's
/// margin.
fn on_grid(units: &UnitProfile, graph: &mut LayoutGraph, config: &LayoutConfig) {
    let b = units.builder;
    // usecase.nodeSpacing runs across the flow, rankSpacing along it.
    let spacing_on = |rank_x: bool, node_x: bool| LayoutSpacing {
        node: if config.set.contains("nodeSpacing") {
            from_px(units, config.node_spacing, node_x, b.min_spacing.node)
        } else {
            b.spacing.node
        },
        rank: if config.set.contains("rankSpacing") {
            from_px(units, config.rank_spacing, rank_x, b.min_spacing.rank)
        } else {
            b.spacing.rank
        },
        edge: b.spacing.edge,
    };
    let along_x = matches!(graph.direction, Dir::LR | Dir::RL);
    let flow = spacing_on(along_x, !along_x);
    let down = spacing_on(false, true);
    graph.spacing = flow;
    if down.node != flow.node || down.rank != flow.rank {
        graph.turned_spacing = Some(down);
    }
    graph.diagram_padding = Some(b.diagram_padding);
    graph.grid = units.grid;
}

/// Measures the model and builds the graph the layout engine gets. `ascii` picks the
/// `<<`/`>>` quotes in cells.
pub fn prepare<'a>(
    model: &'a UsecaseModel,
    config: &UsecaseConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    cells: Option<(UnitProfile, bool)>,
    warnings: &mut Vec<Diagnostic>,
) -> Prepared<'a> {
    let own_curve = match &config.curve {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(s)) => Some(s.clone()),
        Some(_) => Some(String::new()),
    };
    let config = config.layout_config(warnings);
    let mut curves = CurveResolver::new(theme.curve(), USECASE_CURVE);
    let curve = curves.curve(&[own_curve.as_deref()]);
    warnings.append(&mut curves.reporter.warnings);
    let family = theme.value("fontFamily");
    let base = Font {
        family: family.clone(),
        size: theme.number("fontSize"),
        weight: NORMAL,
    };
    let sizing = match cells {
        Some((units, ascii)) => Sizing::cells(units, ascii, &config),
        None => Sizing::px(&config),
    };
    let mut parts = Parts {
        fonts: Fonts {
            actor: font_of(&config.actor_font, &family),
            usecase: font_of(&config.usecase_font, &family),
            edge: Font {
                size: px::EDGE_FONT_SIZE,
                ..base.clone()
            },
            base: base.clone(),
        },
        measure: Measure {
            measurer,
            theme,
            class_defs: model
                .class_defs
                .iter()
                .map(|c| (c.id.as_str(), c.styles.as_slice()))
                .collect(),
            styles: HashMap::new(),
            warned: HashSet::new(),
            keep_words: cells.is_none(),
        },
        sizing,
    };
    let boundary_of: HashMap<&str, &str> = model
        .boundaries
        .iter()
        .map(|b| (b.id.as_str(), b.ast_id.as_str()))
        .collect();
    let parent_of = |id: &Option<String>| {
        id.as_deref()
            .and_then(|id| boundary_of.get(id))
            .map(|s| (*s).to_owned())
    };
    let mut nodes = Vec::new();
    let mut layout_ids: HashMap<String, String> = HashMap::new();
    for a in &model.actors {
        let v = actor_view(a, parent_of(&a.parent_id), &mut parts, warnings);
        layout_ids.insert(a.id.clone(), v.id.clone());
        nodes.push(v);
    }
    for u in &model.use_cases {
        let v = use_case_view(u, parent_of(&u.parent_id), &mut parts, warnings);
        layout_ids.insert(u.id.clone(), v.id.clone());
        nodes.push(v);
    }
    let mut note_ids = Vec::new();
    for n in &model.notes {
        let Some(target) = layout_ids.get(&n.target).cloned() else {
            continue;
        };
        let v = note_view(n, target.clone(), &mut parts, warnings);
        note_ids.push((n, v.id.clone(), target));
        nodes.push(v);
    }
    for t in &model.json_tables {
        let v = json_view(t, &mut parts, warnings);
        layout_ids.insert(t.id.clone(), v.id.clone());
        nodes.push(v);
    }
    let boundaries: Vec<BoundaryView<'a>> = model
        .boundaries
        .iter()
        .map(|b| boundary_view(b, &mut parts, warnings))
        .collect();
    let mut edges = Vec::new();
    for r in &model.relationships {
        let (Some(source), Some(target)) = (layout_ids.get(&r.source), layout_ids.get(&r.target))
        else {
            continue;
        };
        let (source, target) = (source.clone(), target.clone());
        edges.push(relation_view(r, source, target, &mut parts, warnings));
    }
    for (n, id, target) in note_ids {
        let style = parts.measure.style_of(&[], &[], warnings);
        edges.push(EdgeView {
            id: note_edge_id(&id),
            kind: EdgeKind::Note(n),
            source: id,
            target,
            dotted: true,
            markers: (Marker::None, Marker::None),
            label: None,
            style,
            font: None,
        });
    }
    let graph = layout_graph(
        &model.direction,
        &nodes,
        &boundaries,
        &edges,
        &config,
        &parts.sizing,
        curve,
    );
    let text = model
        .title
        .as_deref()
        .map(js_trim)
        .filter(|t| !t.is_empty());
    let plain = parts.measure.style_of(&[], &[], warnings);
    let title = text.map(|t| parts.measure.label(t, &base, f64::INFINITY, &plain, None));
    Prepared {
        graph,
        nodes,
        layout_ids,
        boundaries,
        edges,
        config,
        curve,
        title,
    }
}

/// Lays `prepared` out with `engine`, puts each note beside its target and, in px, clips the
/// ends on ovals.
///
/// # Errors
///
/// When the layout engine refuses the graph.
pub fn lay_out<'a>(
    prepared: Prepared<'a>,
    engine: &mut dyn FnMut(&LayoutGraph) -> Result<LayoutModel, LayoutError>,
) -> Result<UsecaseLayout<'a>, LayoutError> {
    let (prepared, laid) = notes::place_notes(prepared, engine)?;
    if prepared.graph.grid.is_some() {
        return Ok(UsecaseLayout {
            model: laid,
            prepared,
        });
    }
    let model = clip::clip_to_ovals(laid, &prepared);
    Ok(UsecaseLayout { model, prepared })
}

/// Measures the model and lays it out with the theme's engine, in px.
///
/// # Errors
///
/// When the layout engine refuses the graph.
pub fn layout_usecase<'a>(
    model: &'a UsecaseModel,
    config: &UsecaseConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    warnings: &mut Vec<Diagnostic>,
) -> Result<UsecaseLayout<'a>, LayoutError> {
    let mut prepared = prepare(model, config, theme, measurer, None, warnings);
    let engine = theme.engine();
    // `grid.placements` names actors, use cases, tables and boundaries by the ids written.
    let authored: HashMap<&str, &str> = prepared
        .layout_ids
        .iter()
        .map(|(id, layout_id)| (layout_id.as_str(), id.as_str()))
        .chain(
            model
                .boundaries
                .iter()
                .map(|b| (b.ast_id.as_str(), b.id.as_str())),
        )
        .collect();
    set_placement_keys(&mut prepared.graph, engine, |id| {
        authored.get(id).map(|&id| id.to_owned())
    });
    warnings.extend(theme.inline().take());
    lay_out(prepared, &mut |g| {
        let mut laid = naiad_core::layout::layout_with(engine, g)?;
        laid.report(warnings);
        Ok(laid)
    })
}

/// Every text the layout measures, with the SVG's quotes (upstream's `usecaseLabels`).
pub fn usecase_labels(model: &UsecaseModel, quotes: (&str, &str)) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(t) = model.title.as_deref().filter(|t| !js_trim(t).is_empty()) {
        out.push(t.to_owned());
    }
    for (label, stereotype) in model
        .actors
        .iter()
        .map(|a| (&a.label, &a.stereotype))
        .chain(model.use_cases.iter().map(|u| (&u.label, &u.stereotype)))
    {
        out.push(label.clone());
        if let Some(s) = stereotype {
            out.push(stereotype_text(s, quotes));
        }
    }
    out.extend(model.notes.iter().map(|n| n.label.clone()));
    for t in &model.json_tables {
        out.push(t.id.clone());
        for r in &t.rows {
            out.push(r.key.clone());
            out.push(r.value.clone());
        }
    }
    out.extend(model.boundaries.iter().map(|b| b.label.clone()));
    out.extend(
        model
            .relationships
            .iter()
            .filter_map(|r| relation_text(r, quotes)),
    );
    out
}
