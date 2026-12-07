// Ported from @mermaid-js/diagram-railroad 13.0.0-beta.5, `src/layout/layout.ts`,
// `src/layout/geometry.ts`, `src/layout/metrics.ts` and `src/layout/cells.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The railroad layout: v12's `RailroadRenderer` with the drawing taken out, one measured box
//! per expression, in px or (for the text output) in cells, the same algorithm on the cell
//! tables.

use std::collections::HashMap;

use naiad_core::text::{
    Font, LabelBox, LabelOptions, Markup, Measurer, RunAttrs, Style, VerticalMetrics,
    layout_label_with,
};
use naiad_core::theme::Theme;

use crate::config::{Checked, Lengths};
use crate::model::{Node, RailroadModel, Rule};

/// The CSS weight of every text but rule names.
pub const NORMAL_WEIGHT: u16 = 400;
/// Rule names are drawn bold and measured so.
pub const BOLD_WEIGHT: u16 = 700;

/// The fixed lengths of a layout (`RAILROAD_METRICS`, `RAILROAD_CELL_METRICS`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// A terminal's corner radius.
    pub terminal_corner_radius: f64,
    /// A special's dash pattern.
    pub special_dash: [f64; 2],
    /// From the rule name to the start marker.
    pub name_gap: f64,
    /// From the start marker to the definition.
    pub definition_gap: f64,
    /// From the definition to the end marker.
    pub end_gap: f64,
    /// The least baseline of a rule.
    pub min_baseline: f64,
    /// The least height of a rule.
    pub min_rule_height: f64,
    /// An empty diagram's width.
    pub empty_width: f64,
    /// An empty diagram's height.
    pub empty_height: f64,
}

/// The fixed lengths in px.
pub const PX_METRICS: Metrics = Metrics {
    terminal_corner_radius: 10.0,
    special_dash: [5.0, 3.0],
    name_gap: 20.0,
    definition_gap: 20.0,
    end_gap: 10.0,
    min_baseline: 20.0,
    min_rule_height: 40.0,
    empty_width: 200.0,
    empty_height: 100.0,
};

/// The fixed lengths in cells.
pub const CELL_METRICS: Metrics = Metrics {
    terminal_corner_radius: 1.0,
    special_dash: [1.0, 1.0],
    name_gap: 1.0,
    definition_gap: 2.0,
    end_gap: 2.0,
    min_baseline: 0.0,
    min_rule_height: 0.0,
    empty_width: 0.0,
    empty_height: 0.0,
};

/// The text output's lengths in cells, by `ascii.padding` (`RAILROAD_CELL_LENGTHS`).
pub fn cell_lengths(roomy: bool) -> Lengths {
    Lengths {
        padding: if roomy { 2.0 } else { 1.0 },
        vertical_separation: 1.0,
        horizontal_separation: 2.0,
        arc_radius: 1.0,
        marker_radius: 0.0,
        stroke_width: 0.0,
    }
}

/// What the text output adds to a box's text width.
const CELL_TEXT_ROOM: f64 = 1.0;
/// In cells, the rows from a choice's main line to the nearest extent of a branch off it.
const CELL_MAIN_CLEARANCE: f64 = 2.0;
/// In cells, a rule takes the rows its definition covers.
const CELL_RULE_ROOM: f64 = 1.0;
/// How far a branch's track may be from a choice's main line and count as on it.
const ON_LINE: f64 = 1e-6;

/// A point.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// A rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// One piece of track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    /// A straight line to (x, y).
    Line(Point),
    /// A quarter circle to (x, y), clockwise when `sweep`.
    Arc {
        /// The radius.
        radius: f64,
        /// The sweep flag.
        sweep: bool,
        /// The end.
        to: Point,
    },
}

impl Segment {
    /// The end point.
    pub fn end(&self) -> Point {
        match *self {
            Segment::Line(p) | Segment::Arc { to: p, .. } => p,
        }
    }
}

/// A path of track (`TrackPath`).
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    /// Where it starts.
    pub start: Point,
    /// Its pieces.
    pub segments: Vec<Segment>,
}

impl Track {
    fn from(x: f64, y: f64) -> Self {
        Self {
            start: Point { x, y },
            segments: Vec::new(),
        }
    }

    fn line_to(mut self, x: f64, y: f64) -> Self {
        self.segments.push(Segment::Line(Point { x, y }));
        self
    }

    fn arc_to(mut self, radius: f64, sweep: bool, x: f64, y: f64) -> Self {
        self.segments.push(Segment::Arc {
            radius,
            sweep,
            to: Point { x, y },
        });
        self
    }

    /// The box around the path's points.
    pub fn bounds(&self) -> Rect {
        let mut b = Bounds::new();
        b.add(rect(self.start.x, self.start.y, 0.0, 0.0));
        for s in &self.segments {
            let p = s.end();
            b.add(rect(p.x, p.y, 0.0, 0.0));
        }
        b.rect()
    }
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

/// The union of rectangles (`Box`).
#[derive(Debug, Clone, Copy)]
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Bounds {
    fn new() -> Self {
        Self {
            x0: f64::INFINITY,
            y0: f64::INFINITY,
            x1: f64::NEG_INFINITY,
            y1: f64::NEG_INFINITY,
        }
    }

    fn add(&mut self, r: Rect) {
        self.x0 = self.x0.min(r.x);
        self.y0 = self.y0.min(r.y);
        self.x1 = self.x1.max(r.x + r.width);
        self.y1 = self.y1.max(r.y + r.height);
    }

    fn rect(&self) -> Rect {
        rect(self.x0, self.y0, self.x1 - self.x0, self.y1 - self.y0)
    }
}

/// `r` moved by (`dx`, `dy`) and grown by `grow` on every side.
fn shifted(r: Rect, dx: f64, dy: f64, grow: f64) -> Rect {
    rect(
        r.x + dx - grow,
        r.y + dy - grow,
        r.width + 2.0 * grow,
        r.height + 2.0 * grow,
    )
}

/// A box drawn around a leaf's text.
#[derive(Debug, Clone, PartialEq)]
pub struct LeafBox {
    /// The rectangle, in the expression's coordinates.
    pub rect: Rect,
    /// The corner radius (0: square).
    pub corner_radius: f64,
    /// The dash pattern of a special.
    pub dash: Option<[f64; 2]>,
}

/// A text on its anchor.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    /// The text.
    pub text: String,
    /// The anchor.
    pub x: f64,
    /// The anchor.
    pub y: f64,
    /// Centred both ways (a box's), else on its baseline from the start (a rule name).
    pub centred: bool,
    /// The box it covers.
    pub rect: Rect,
    /// A special that draws formatting (D710): its laid-out lines, centred on the anchor.
    pub label: Option<LabelBox>,
}

/// A laid-out expression, at (x, y) in its parent.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// `terminal`, `nonterminal`, `special`, `sequence`, `choice`, `optional`, `repetition`.
    pub kind: &'static str,
    /// The AST id.
    pub ast: String,
    /// Where it is in its parent.
    pub x: f64,
    /// Where it is in its parent.
    pub y: f64,
    /// Its width.
    pub width: f64,
    /// From its top to its track.
    pub up: f64,
    /// From its track to its bottom.
    pub down: f64,
    /// Its children.
    pub children: Vec<Placed>,
    /// Its track.
    pub paths: Vec<Track>,
    /// How many paths follow each child, in drawing order.
    pub paths_after: Vec<usize>,
    /// A leaf's box.
    pub leaf: Option<LeafBox>,
    /// A leaf's text.
    pub text: Option<Text>,
}

impl Placed {
    fn at(mut self, x: f64, y: f64) -> Self {
        self.x = x;
        self.y = y;
        self
    }

    fn height(&self) -> f64 {
        self.up + self.down
    }
}

/// A start or end marker.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Marker {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
}

/// A laid-out rule, in its own coordinates from `origin`.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleLayout {
    /// The rule's AST id.
    pub ast: String,
    /// Where the rule is in the diagram.
    pub origin: Point,
    /// The name, `name =`.
    pub label: Text,
    /// The start marker.
    pub start: Marker,
    /// The end marker.
    pub end: Marker,
    /// The definition.
    pub definition: Placed,
    /// The track from the start marker to the definition.
    pub lead_in: Track,
    /// The track from the definition to the end marker.
    pub lead_out: Track,
    /// Its width.
    pub width: f64,
    /// Its height.
    pub height: f64,
}

/// A laid-out railroad diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct RailroadLayout {
    /// The canvas width.
    pub width: f64,
    /// The canvas height.
    pub height: f64,
    /// The config as read (in cells, the cell lengths).
    pub config: Checked,
    /// The rules.
    pub rules: Vec<RuleLayout>,
    /// The box around everything drawn.
    pub bounds: Rect,
}

impl RailroadLayout {
    /// The first number that is not finite, for the SVG's `Cannot write the number` error.
    pub fn first_non_finite(&self) -> Option<f64> {
        let b = self.bounds;
        [b.x, b.y, b.width, b.height]
            .into_iter()
            .find(|v| !v.is_finite())
    }
}

/// How a choice places its main line (px's D514 guard, or the cell guard).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Guard {
    Px,
    Cell,
}

fn on_side(d: f64) -> i8 {
    if d.abs() <= ON_LINE {
        0
    } else if d > 0.0 {
        1
    } else {
        -1
    }
}

fn px_guard(items: &[Placed], tops: &mut [f64], side: &[i8], centre: f64, r: f64) -> f64 {
    let mut near_above = f64::INFINITY;
    let mut near_below = f64::INFINITY;
    for (i, it) in items.iter().enumerate() {
        let d = (tops[i] + it.up - centre).abs();
        if side[i] < 0 {
            near_above = near_above.min(d);
        } else if side[i] > 0 {
            near_below = near_below.min(d);
        }
    }
    let raise = if near_above < 2.0 * r {
        2.0 * r - near_above
    } else {
        0.0
    };
    let lower = if near_below < 2.0 * r {
        2.0 * r - near_below
    } else {
        0.0
    };
    let main = centre + raise;
    for (i, it) in items.iter().enumerate() {
        if side[i] == 0 {
            tops[i] = main - it.up;
        } else if side[i] > 0 {
            tops[i] = tops[i] + raise + lower;
        }
    }
    main
}

fn js_round(v: f64) -> f64 {
    naiad_core::jsnum::round(v)
}

fn cell_guard(items: &[Placed], tops: &mut [f64], side: &[i8], centre: f64) -> f64 {
    let mut main = if side.contains(&0) {
        js_round(centre)
    } else {
        centre.ceil()
    };
    let mut above = f64::NEG_INFINITY;
    for (i, it) in items.iter().enumerate() {
        if side[i] < 0 {
            above = above.max(tops[i] + it.up + it.down);
        }
    }
    let raise = (above + CELL_MAIN_CLEARANCE - main).max(0.0);
    main += raise;
    let mut below = f64::INFINITY;
    for (i, it) in items.iter().enumerate() {
        if side[i] == 0 {
            tops[i] = main - it.up;
        } else if side[i] > 0 {
            tops[i] += raise;
            below = below.min(tops[i]);
        }
    }
    let lower = (main + CELL_MAIN_CLEARANCE - below).max(0.0);
    for (i, _) in items.iter().enumerate() {
        if side[i] > 0 {
            tops[i] += lower;
        }
    }
    main
}

/// A text as one row of cells: a control character is a space.
pub fn cell_text(text: &str) -> String {
    text.chars()
        .map(|c| {
            if matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .collect()
}

/// The cell measurer as the cell layout reads it.
struct CellBoxMeasurer<'a>(&'a dyn Measurer);

impl Measurer for CellBoxMeasurer<'_> {
    fn id(&self) -> &str {
        "cell+railroad"
    }

    fn width(&self, text: &str, font: &Font, style: Style) -> f64 {
        self.0.width(&cell_text(text), font, style)
            + if font.weight >= BOLD_WEIGHT {
                0.0
            } else {
                CELL_TEXT_ROOM
            }
    }

    fn metrics(&self, _font: &Font) -> VerticalMetrics {
        VerticalMetrics {
            ascent: 0.0,
            descent: 0.0,
            line_height: 0.0,
        }
    }
}

/// The fonts a layout measures with.
#[derive(Debug, Clone, PartialEq)]
pub struct Fonts {
    /// Every text but rule names.
    pub text: Font,
    /// Rule names (bold).
    pub rule_name: Font,
}

/// Lays out `model` in px with `measurer`, or in cells (`cells`: whether `ascii.padding` is
/// `roomy`) with the cell measurer.
pub fn layout_railroad(
    model: &RailroadModel,
    checked: &Checked,
    fonts: &Fonts,
    measurer: &dyn Measurer,
    cells: Option<bool>,
    theme: &Theme,
) -> RailroadLayout {
    let mut config = checked.clone();
    if let Some(roomy) = cells {
        config.lengths = cell_lengths(roomy);
    }
    let o = config.lengths;
    let m = if cells.is_some() {
        CELL_METRICS
    } else {
        PX_METRICS
    };
    let wrapped = CellBoxMeasurer(measurer);
    let measurer: &dyn Measurer = if cells.is_some() { &wrapped } else { measurer };
    if model.rules.is_empty() {
        let canvas = rect(0.0, 0.0, m.empty_width, m.empty_height);
        return RailroadLayout {
            width: canvas.width,
            height: canvas.height,
            config,
            rules: Vec::new(),
            bounds: canvas,
        };
    }
    let mut place = Placer {
        o,
        m,
        measurer,
        font: &fonts.text,
        rule_font: &fonts.rule_name,
        guard: if cells.is_some() {
            Guard::Cell
        } else {
            Guard::Px
        },
        rule_room: cells.map(|_| CELL_RULE_ROOM),
        widths: HashMap::new(),
        line_height: measurer.metrics(&fonts.text).line_height,
        theme,
    };
    let mut rules = Vec::with_capacity(model.rules.len());
    let mut y = o.padding;
    let mut widest: f64 = 0.0;
    for rule in &model.rules {
        let r = place.rule(rule, y);
        y += r.height + o.vertical_separation;
        widest = widest.max(r.width);
        rules.push(r);
    }
    let width = widest + 2.0 * o.padding;
    let height = y + o.padding;
    let mut b = Bounds::new();
    b.add(rect(0.0, 0.0, width, height));
    let half = o.stroke_width / 2.0;
    for r in &rules {
        visit_rule(r, &mut |rect, stroked| {
            b.add(if stroked {
                shifted(rect, 0.0, 0.0, half)
            } else {
                rect
            });
        });
    }
    RailroadLayout {
        width,
        height,
        config,
        rules,
        bounds: b.rect(),
    }
}

/// Each drawn part of a rule in diagram coordinates, and whether it is stroked.
fn visit_rule(rule: &RuleLayout, f: &mut dyn FnMut(Rect, bool)) {
    let Point { x: ox, y: oy } = rule.origin;
    f(shifted(rule.label.rect, ox, oy, 0.0), false);
    for m in [rule.start, rule.end] {
        let r = rect(m.cx - m.r, m.cy - m.r, 2.0 * m.r, 2.0 * m.r);
        f(shifted(r, ox, oy, 0.0), false);
    }
    for p in [&rule.lead_in, &rule.lead_out] {
        f(shifted(p.bounds(), ox, oy, 0.0), true);
    }
    let d = &rule.definition;
    let mut stack = vec![(d, ox + d.x, oy + d.y)];
    while let Some((e, dx, dy)) = stack.pop() {
        for p in &e.paths {
            f(shifted(p.bounds(), dx, dy, 0.0), true);
        }
        if let Some(b) = &e.leaf {
            f(shifted(b.rect, dx, dy, 0.0), true);
        }
        if let Some(t) = &e.text {
            f(shifted(t.rect, dx, dy, 0.0), false);
        }
        for c in e.children.iter().rev() {
            stack.push((c, dx + c.x, dy + c.y));
        }
    }
}

/// A terminal's text as the SVG draws it with its spaces kept (`xml:space="preserve"`, #774):
/// a space for each tab and line break.
fn drawn_text(text: &str) -> String {
    text.replace(['\t', '\n', '\r'], " ")
}

/// `text` on one line: each tab and line break a space, as the SVG draws a special's text.
fn one_line(text: &str) -> String {
    text.replace(['\t', '\n', '\r'], " ")
}

/// Whether a laid-out label draws formatting (D710): more than one line, or a run with a style
/// (bold, italic, underline, strike, sub- or superscript) or attributes of its own.
fn is_formatted(label: &LabelBox) -> bool {
    match label.lines.as_slice() {
        [line] => line
            .iter()
            .any(|r| r.style != Style::NONE || r.attrs != RunAttrs::default()),
        _ => true,
    }
}

/// A laid-out label's text with its markup gone, its lines joined by a space (the text
/// output).
fn plain_text(label: &LabelBox) -> String {
    label
        .lines
        .iter()
        .map(|runs| runs.iter().map(|r| r.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether a terminal's text draws nothing: only spaces, tabs and line breaks (#774).
pub fn is_blank_text(text: &str) -> bool {
    text.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
}

/// Whether the SVG must keep `text`'s spaces (`xml:space="preserve"`) to draw it as measured:
/// a space at either end, two in a row, or a tab or line break.
pub fn keeps_spaces(text: &str) -> bool {
    !is_blank_text(text)
        && (text.starts_with(' ')
            || text.ends_with(' ')
            || text.contains("  ")
            || text.contains(['\t', '\n', '\r']))
}

struct Placer<'a> {
    o: Lengths,
    m: Metrics,
    measurer: &'a dyn Measurer,
    font: &'a Font,
    rule_font: &'a Font,
    guard: Guard,
    rule_room: Option<f64>,
    widths: HashMap<String, f64>,
    line_height: f64,
    /// What core's label handler reads, and the render's inline spans.
    theme: &'a Theme,
}

impl Placer<'_> {
    fn width(&mut self, text: &str) -> f64 {
        if let Some(&w) = self.widths.get(text) {
            return w;
        }
        let w = self.measurer.width(text, self.font, Style::NONE);
        self.widths.insert(text.to_owned(), w);
        w
    }

    fn rule(&mut self, rule: &Rule, y: f64) -> RuleLayout {
        let padding = self.o.padding;
        let mr = self.o.marker_radius;
        let name = format!("{} =", rule.name);
        let name_width = self.measurer.width(&name, self.rule_font, Style::NONE);
        let marker_x = name_width + self.m.name_gap;
        let def_x = marker_x + self.m.definition_gap;
        let def = self.expression(&rule.definition);
        let baseline = self.m.min_baseline.max(def.up);
        let def_y = baseline - def.up;
        let def_end = def_x + def.width;
        let end_x = def_end + self.m.end_gap;
        let VerticalMetrics {
            ascent, descent, ..
        } = self.measurer.metrics(self.rule_font);
        let height = self
            .m
            .min_rule_height
            .max(def_y + def.height() + self.rule_room.unwrap_or(2.0 * padding));
        RuleLayout {
            ast: rule.ast_id.clone(),
            origin: Point { x: 0.0, y },
            label: Text {
                text: name,
                x: 0.0,
                y: baseline,
                centred: false,
                rect: rect(0.0, baseline - ascent, name_width, ascent + descent),
                label: None,
            },
            start: Marker {
                cx: marker_x,
                cy: baseline,
                r: mr,
            },
            end: Marker {
                cx: end_x,
                cy: baseline,
                r: mr,
            },
            definition: def.at(def_x, def_y),
            lead_in: Track::from(marker_x + mr, baseline).line_to(def_x, baseline),
            lead_out: Track::from(def_end, baseline).line_to(end_x - mr, baseline),
            width: end_x + mr,
            height,
        }
    }

    fn expression(&mut self, node: &Node) -> Placed {
        match node {
            Node::Terminal { ast_id, value } => {
                let r = self.m.terminal_corner_radius;
                self.leaf("terminal", ast_id, value.clone(), r, None, None)
            }
            Node::Nonterminal { ast_id, name } => {
                self.leaf("nonterminal", ast_id, name.clone(), 0.0, None, None)
            }
            Node::Special {
                ast_id,
                text,
                literal,
            } => self.special(ast_id, text, *literal),
            Node::Sequence { ast_id, elements } => {
                let items = elements.iter().map(|e| self.expression(e)).collect();
                self.sequence(ast_id, items)
            }
            Node::Choice {
                ast_id,
                alternatives,
            } => {
                let items = alternatives.iter().map(|e| self.expression(e)).collect();
                self.choice(ast_id, items)
            }
            Node::Optional { ast_id, element } => {
                let inner = self.expression(element);
                self.optional(ast_id, inner)
            }
            Node::Repetition {
                ast_id,
                element,
                min,
                ..
            } => {
                let inner = self.expression(element);
                self.repetition(ast_id, inner, *min == 0.0)
            }
        }
    }

    /// A special, `? text ?` in a dashed box (L473-499). Its text is read by core's label
    /// handler (#1368): `<br>`, a written `\n`, the drawn tags and character references, and
    /// Markdown only in a quoted markdown string or with `markdownAlwaysOn`; any other tag is
    /// drawn as written (#1440). A text that draws formatting is laid out in lines and its box
    /// sized from them (in px; the text output draws its plain text). Any other is drawn as one
    /// string, the label's text. A plain text with no `<`, which holds no tag, is drawn as
    /// before: as written, its entities decoded. The SVG draws a special on one line, so a
    /// line break or tab written in it is a space. A special made from tokens (PEG's `&X`,
    /// `!X` and `.`, `literal`) is drawn as written, as a token is.
    fn special(&mut self, ast: &str, text: &str, literal: bool) -> Placed {
        let dash = Some(self.m.special_dash);
        if literal {
            let written = format!("? {} ?", one_line(text));
            return self.leaf("special", ast, written, 0.0, dash, None);
        }
        let source = self.theme.read_label(text, false);
        let written = format!("? {} ?", source.text);
        let label = layout_label_with(
            &one_line(&written),
            self.font,
            f64::INFINITY,
            self.measurer,
            LabelOptions {
                inline: Some(self.theme.inline()),
                tags_only: true,
                markup: source.markup,
                ..LabelOptions::default()
            },
        );
        let formatted = is_formatted(&label);
        let as_written = !formatted && source.markup == Markup::Plain && !source.text.contains('<');
        let drawn = if as_written {
            naiad_core::text::decode_entities(&written)
        } else {
            plain_text(&label)
        };
        let label = (formatted && self.rule_room.is_none()).then_some(label);
        self.leaf("special", ast, drawn, 0.0, dash, label)
    }

    /// A terminal, nonterminal or special: its text padded on every side (L98-162, L473-499).
    /// A token is drawn as written (D710, amending D563): the parser has already turned each
    /// `#name;` code into its character, and a tag, an `&name;` or Markdown the author typed
    /// is text. A special's text is laid out by the label rule, `label` when it draws
    /// formatting.
    fn leaf(
        &mut self,
        kind: &'static str,
        ast: &str,
        text: String,
        corner_radius: f64,
        dash: Option<[f64; 2]>,
        label: Option<LabelBox>,
    ) -> Placed {
        let padding = self.o.padding;
        let (tw, th) = match &label {
            Some(l) => (l.width, l.height),
            None => self.text_size(kind, &text),
        };
        let width = tw + 2.0 * padding;
        let h = th + 2.0 * padding;
        Placed {
            kind,
            ast: ast.to_owned(),
            x: 0.0,
            y: 0.0,
            width,
            up: h / 2.0,
            down: h / 2.0,
            children: Vec::new(),
            paths: Vec::new(),
            paths_after: Vec::new(),
            leaf: Some(LeafBox {
                rect: rect(0.0, 0.0, width, h),
                corner_radius,
                dash,
            }),
            text: Some(Text {
                text,
                x: width / 2.0,
                y: h / 2.0,
                centred: true,
                rect: rect(width / 2.0 - tw / 2.0, h / 2.0 - th / 2.0, tw, th),
                label,
            }),
        }
    }

    /// A one-line text's width and height. A terminal in px is measured as the SVG draws it
    /// (#774): a blank one as nothing, so its box is the padding alone (v12's empty bbox). The
    /// text output keeps its cell of room.
    fn text_size(&mut self, kind: &str, text: &str) -> (f64, f64) {
        let literal = kind == "terminal" && self.rule_room.is_none();
        if literal && is_blank_text(text) {
            return (0.0, 0.0);
        }
        let w = if literal {
            self.width(&drawn_text(text))
        } else {
            self.width(text)
        };
        (w, self.line_height)
    }

    fn node(kind: &'static str, ast: &str, width: f64, up: f64, down: f64) -> Placed {
        Placed {
            kind,
            ast: ast.to_owned(),
            x: 0.0,
            y: 0.0,
            width,
            up,
            down,
            children: Vec::new(),
            paths: Vec::new(),
            paths_after: Vec::new(),
            leaf: None,
            text: None,
        }
    }

    fn sequence(&mut self, ast: &str, items: Vec<Placed>) -> Placed {
        let hs = self.o.horizontal_separation;
        let mut up: f64 = 0.0;
        let mut down: f64 = 0.0;
        let mut width = items.len().saturating_sub(1) as f64 * hs;
        for r in &items {
            width += r.width;
            up = up.max(r.up);
            down = down.max(r.down);
        }
        let n = items.len();
        let mut out = Self::node("sequence", ast, width, up, down);
        let mut x = 0.0;
        for (i, r) in items.into_iter().enumerate() {
            let rw = r.width;
            let ry = up - r.up;
            out.children.push(r.at(x, ry));
            if i + 1 < n {
                out.paths
                    .push(Track::from(x + rw, up).line_to(x + rw + hs, up));
            }
            x += rw + hs;
        }
        out.paths_after = (0..n).map(|i| usize::from(i + 1 < n)).collect();
        out
    }

    fn choice(&mut self, ast: &str, items: Vec<Placed>) -> Placed {
        let vs = self.o.vertical_separation;
        let r = self.o.arc_radius;
        let mut max_width: f64 = 0.0;
        let mut total = items.len().saturating_sub(1) as f64 * vs;
        for it in &items {
            max_width = max_width.max(it.width);
            total += it.height();
        }
        let width = max_width + 4.0 * r;
        let mut centre = total / 2.0;
        let mut tops = Vec::with_capacity(items.len());
        let mut y = 0.0;
        for it in &items {
            tops.push(y);
            y += it.height() + vs;
        }
        let side: Vec<i8> = items
            .iter()
            .enumerate()
            .map(|(i, it)| on_side(tops[i] + it.up - centre))
            .collect();
        centre = match self.guard {
            Guard::Px => px_guard(&items, &mut tops, &side, centre, r),
            Guard::Cell => cell_guard(&items, &mut tops, &side, centre),
        };
        let mut bottom: f64 = 0.0;
        for (i, it) in items.iter().enumerate() {
            bottom = bottom.max(tops[i] + it.height());
        }
        let n = items.len();
        let mut out = Self::node("choice", ast, width, centre, bottom - centre);
        for (i, it) in items.into_iter().enumerate() {
            let top = tops[i];
            let ty = top + it.up;
            let x = 2.0 * r + (max_width - it.width) / 2.0;
            let exit = x + it.width;
            out.children.push(it.at(x, top));
            if side[i] == 0 {
                out.paths.push(Track::from(0.0, centre).line_to(x, ty));
                out.paths.push(Track::from(exit, ty).line_to(width, centre));
                continue;
            }
            let below = side[i] > 0;
            let toward = if below { r } else { -r };
            out.paths.push(
                Track::from(0.0, centre)
                    .arc_to(r, below, r, centre + toward)
                    .line_to(r, ty - toward)
                    .arc_to(r, !below, 2.0 * r, ty)
                    .line_to(x, ty),
            );
            out.paths.push(
                Track::from(exit, ty)
                    .line_to(width - 2.0 * r, ty)
                    .arc_to(r, !below, width - r, ty - toward)
                    .line_to(width - r, centre + toward)
                    .arc_to(r, below, width, centre),
            );
        }
        // Each branch's left and right paths.
        out.paths_after = vec![2; n];
        out
    }

    fn gap(&self) -> f64 {
        (2.0 * self.o.arc_radius).max(self.o.vertical_separation)
    }

    fn bypass(&self, width: f64, track: f64) -> Track {
        let r = self.o.arc_radius;
        Track::from(0.0, track)
            .arc_to(r, false, r, track - r)
            .line_to(r, r)
            .arc_to(r, true, 2.0 * r, 0.0)
            .line_to(width - 2.0 * r, 0.0)
            .arc_to(r, true, width - r, r)
            .line_to(width - r, track - r)
            .arc_to(r, false, width, track)
    }

    fn stubs(&self, width: f64, inner_width: f64, track: f64) -> [Track; 2] {
        let ex = 2.0 * self.o.arc_radius;
        [
            Track::from(0.0, track).line_to(ex, track),
            Track::from(ex + inner_width, track).line_to(width, track),
        ]
    }

    fn optional(&mut self, ast: &str, inner: Placed) -> Placed {
        let r = self.o.arc_radius;
        let width = inner.width + 4.0 * r;
        let top = self.gap();
        let track = top + inner.up;
        let mut out = Self::node("optional", ast, width, track, inner.down);
        out.paths.extend(self.stubs(width, inner.width, track));
        out.paths.push(self.bypass(width, track));
        out.paths_after = vec![0];
        out.children.push(inner.at(2.0 * r, top));
        out
    }

    fn repetition(&mut self, ast: &str, inner: Placed, skippable: bool) -> Placed {
        let r = self.o.arc_radius;
        let width = inner.width + 4.0 * r;
        let top = if skippable { self.gap() } else { 0.0 };
        let track = top + inner.up;
        let ex = 2.0 * r;
        let exit = ex + inner.width;
        let lp = top + inner.height() + self.gap() - r;
        let back = Track::from(exit, track)
            .arc_to(r, true, exit + r, track + r)
            .line_to(exit + r, lp)
            .arc_to(r, true, exit, lp + r)
            .line_to(ex, lp + r)
            .arc_to(r, true, r, lp)
            .line_to(r, track + r)
            .arc_to(r, true, ex, track);
        let mut out = Self::node("repetition", ast, width, track, lp + r - track);
        out.paths.extend(self.stubs(width, inner.width, track));
        out.paths.push(back);
        if skippable {
            out.paths.push(self.bypass(width, track));
        }
        out.paths_after = vec![0];
        out.children.push(inner.at(ex, top));
        out
    }
}
