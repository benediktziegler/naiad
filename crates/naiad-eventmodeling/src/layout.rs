// Ported from @mermaid-js/diagram-eventmodeling 13.0.0-beta.4, `src/layout/layout.ts`,
// `src/layout/metrics.ts` and `src/layout/types.ts`; routes under a row from 13.0.0-alpha.4.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The event modeling layout, in px: boxes sized from their text and placed left to right,
//! each in its lane; lanes stacked in index order; relations between box edges.

use naiad_core::jsnum;
use naiad_core::text::{Font, Inline, LabelBox, LabelOptions, Measurer, Style, layout_label_with};
use naiad_core::theme::Theme;

use crate::convert::expand_tabs;
use crate::detour::detour_routes;
use crate::model::EventModel;
use crate::self_loop::plan_departures;
use crate::structure::{Band, event_model_structure};
use crate::under::{Sized, Under, plan_under};

/// Upstream's `EVENTMODELING_METRICS`.
pub mod metrics {
    /// A lane's least height.
    pub const LANE_MIN_HEIGHT: f64 = 70.0;
    /// Inside a lane, around its boxes.
    pub const LANE_PADDING: f64 = 15.0;
    /// Between lanes.
    pub const LANE_GAP: f64 = 10.0;
    /// Around a box's rectangle.
    pub const BOX_PADDING: f64 = 10.0;
    /// How far a box reaches back under the one before it.
    pub const BOX_OVERLAP: f64 = 90.0;
    /// A box's least width.
    pub const BOX_MIN_WIDTH: f64 = 80.0;
    /// A box's greatest width.
    pub const BOX_MAX_WIDTH: f64 = 450.0;
    /// A box's least height.
    pub const BOX_MIN_HEIGHT: f64 = 80.0;
    /// A box's greatest height.
    pub const BOX_MAX_HEIGHT: f64 = 750.0;
    /// Where the first box starts.
    pub const CONTENT_START_X: f64 = 250.0;
    /// Where box text wraps.
    pub const TEXT_WRAP: f64 = 430.0;
    /// Inside a box, around its text.
    pub const BOX_TEXT_PADDING: f64 = 10.0;
    /// A lane label's left edge.
    pub const LANE_LABEL_X: f64 = 30.0;
    /// A lane label's first baseline, below the lane's top.
    pub const LANE_LABEL_Y: f64 = 30.0;
    /// The arrowhead's length.
    pub const HEAD_LENGTH: f64 = 10.0;
    /// The arrowhead's width.
    pub const HEAD_WIDTH: f64 = 7.0;
    /// How far a self loop hangs under its box.
    pub const SELF_LOOP_DEPTH: f64 = 25.0;
    /// A self loop's width.
    pub const SELF_LOOP_WIDTH: f64 = 20.0;
    /// How far a route under a row drops below the lowest box bottom it spans.
    pub const UNDER_DROP: f64 = 25.0;
    /// Between the channels of routes under a row whose spans overlap.
    pub const UNDER_STEP: f64 = 10.0;
    /// A self loop's distance from the box's right edge.
    pub const SELF_LOOP_INSET: f64 = 10.0;
    /// How near a box a relation's segment may come before it takes a detour.
    pub const RELATION_GAP: f64 = 5.0;
    /// How far a detour's column keeps from every box and lane label.
    pub const DETOUR_CLEARANCE: f64 = 10.0;
    /// How far apart detour columns and moved ends keep.
    pub const DETOUR_STEP: f64 = 8.0;
    /// Between the runs of a gap, off its middle.
    pub const DETOUR_RUN_STEP: f64 = 3.0;
    /// How far a run keeps from the lanes on both sides of its gap.
    pub const DETOUR_RUN_MARGIN: f64 = 2.0;
    /// How far outside its two boxes a detour's column may run.
    pub const DETOUR_REACH: f64 = 100.0;
}

/// Where a cross-lane relation leaves its source and meets its target, as fractions of each
/// box's width (v12 `renderer.ts`: `(width * 2) / 3` of the source's, `width / 3` of the
/// target's), numerator and denominator, so the arithmetic is v12's. Shares, not lengths.
pub const SOURCE_ANCHOR: (f64, f64) = (2.0, 3.0);
/// Where a cross-lane relation meets its target ([`SOURCE_ANCHOR`]).
pub const TARGET_ANCHOR: (f64, f64) = (1.0, 3.0);

/// `width` times a fraction, multiplied first as v12 did.
pub fn share(width: f64, (n, d): (f64, f64)) -> f64 {
    (width * n) / d
}

/// Where the `k`-th of `n` relations that leave one side of a box leaves it (D743): the first at
/// v12's ⅔, the others `⅓ / (n + 1)` of the width apart to the right of it, so none reaches the
/// corner. Shares, not lengths.
pub fn departure(width: f64, k: usize, n: usize) -> f64 {
    if k == 0 {
        share(width, SOURCE_ANCHOR)
    } else {
        share(width, SOURCE_ANCHOR) + (share(width, TARGET_ANCHOR) * k as f64) / (n as f64 + 1.0)
    }
}

/// Where the `k`-th of `n` relations that leave the bottom of a box with a self loop leaves it
/// (D743, D659): left of the loop's left leg, so none leaves inside the loop. The last leaves at
/// v12's ⅔ when that is left of the leg, else `DETOUR_STEP` left of the leg; the others
/// `⅓ / (n + 1)` of the width apart to the left of it, so their order stays their targets'.
pub fn departure_before_loop(width: f64, k: usize, n: usize) -> f64 {
    let leg = width - m::SELF_LOOP_INSET - m::SELF_LOOP_WIDTH;
    let two_thirds = share(width, SOURCE_ANCHOR);
    let last = if two_thirds < leg {
        two_thirds
    } else {
        leg - m::DETOUR_STEP
    };
    last - (share(width, TARGET_ANCHOR) * (n - 1 - k) as f64) / (n as f64 + 1.0)
}

use metrics as m;

/// Text is measured at the theme font's normal weight.
const FONT_WEIGHT: u16 = 400;

/// A weight a theme gives a name or a lane label: `bold` is v12's bold run style in the normal
/// font, a number the font's weight (upstream's `weighted`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weighted {
    /// The style every run of the label starts with.
    pub style: Style,
    /// The CSS weight the label is measured and drawn at.
    pub weight: u16,
}

impl Weighted {
    fn of(value: &str) -> Self {
        if value == "bold" {
            return Self {
                style: Style::BOLD,
                weight: FONT_WEIGHT,
            };
        }
        let weight = value
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .map_or(FONT_WEIGHT, |n| n as u16);
        Self {
            style: Style::NONE,
            weight,
        }
    }
}

/// The theme's settings of one layout: the corner radii, the name and lane label weights, and
/// the lane label's size and letter spacing (upstream's `environment` and `look`).
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// Corner radius of boxes.
    pub radius: f64,
    /// Corner radius of lanes.
    pub lane_radius: f64,
    /// The name's weight.
    pub name: Weighted,
    /// The lane label's weight.
    pub lane: Weighted,
    /// The lane label's size in px.
    pub lane_size: f64,
    /// The lane label's letter spacing in px.
    pub lane_spacing: f64,
}

impl Look {
    /// The look the theme sets.
    pub fn of(theme: &Theme) -> Self {
        Self {
            radius: theme.number("emBoxRadius"),
            lane_radius: theme.number("emSwimlaneRadius"),
            name: Weighted::of(&theme.value("emNameFontWeight")),
            lane: Weighted::of(&theme.value("emSwimlaneLabelFontWeight")),
            lane_size: theme.number("emSwimlaneLabelFontSize"),
            lane_spacing: theme.number("emSwimlaneLabelLetterSpacing"),
        }
    }
}

/// A point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// x.
    pub x: f64,
    /// y.
    pub y: f64,
}

/// A rectangle, its top-left corner at `x`, `y`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// x.
    pub x: f64,
    /// y.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// A measured label and the box it is drawn in.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedLabel {
    /// The label's own size, at its place.
    pub rect: Rect,
    /// The label.
    pub text: LabelBox,
}

/// A lane.
#[derive(Debug, Clone, PartialEq)]
pub struct LaneLayout {
    /// Where it is.
    pub rect: Rect,
    /// v12's swimlane index.
    pub index: usize,
    /// Its band.
    pub band: Band,
    /// Its namespace.
    pub namespace: Option<String>,
    /// `lane:<index>`.
    pub id: String,
    /// The label's left edge and first baseline.
    pub label_at: Point,
    /// The label, in the lane label's weight, not wrapped.
    pub label: PlacedLabel,
}

/// A frame's box.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxLayout {
    /// Where it is.
    pub rect: Rect,
    /// The frame's index.
    pub frame: usize,
    /// `frame:<id>`.
    pub ast: String,
    /// The kind's short form.
    pub kind: &'static str,
    /// Index into the lanes.
    pub lane: usize,
    /// The name, in the name's weight.
    pub name: PlacedLabel,
    /// The data in mono, left-aligned, under the name.
    pub data: Option<PlacedLabel>,
    /// Lines were left out.
    pub clipped: bool,
}

/// How a relation runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// Down to a lower lane.
    Down,
    /// Up to a higher lane.
    Up,
    /// Along a lane.
    Along,
    /// Along a lane, under the boxes it skips (D659).
    Under,
    /// A loop under its box.
    SelfLoop,
}

/// A relation.
#[derive(Debug, Clone, PartialEq)]
pub struct RelationLayout {
    /// Frame index.
    pub source: usize,
    /// Frame index.
    pub target: usize,
    /// Inferred from the frame order.
    pub inferred: bool,
    /// The path's `data-id`.
    pub id: String,
    /// The `->>`'s AST id.
    pub ast_id: Option<String>,
    /// How it runs.
    pub route: Route,
    /// The line: two points, or four for a self loop.
    pub points: Vec<Point>,
    /// The arrowhead: base corner, tip, base corner.
    pub head: [Point; 3],
    /// It would meet another box but no detour fitted, so v12's segment stands (D743).
    pub no_detour: bool,
}

/// The laid-out event model.
#[derive(Debug, Clone, PartialEq)]
pub struct EventModelLayout {
    /// The font every text was measured in.
    pub font: Font,
    /// Corner radius of boxes.
    pub radius: f64,
    /// Corner radius of lanes.
    pub lane_radius: f64,
    /// The name's weight, when it is not the normal one the text was measured at.
    pub name_weight: Option<u16>,
    /// The lane label's size in px.
    pub lane_size: f64,
    /// The lane label's weight, when it is not the normal one the text was measured at.
    pub lane_weight: Option<u16>,
    /// The lane label's letter spacing in px.
    pub lane_spacing: f64,
    /// Top to bottom.
    pub lanes: Vec<LaneLayout>,
    /// One per frame, left to right.
    pub boxes: Vec<BoxLayout>,
    /// In v12's order.
    pub relations: Vec<RelationLayout>,
    /// The margin around the content.
    pub padding: f64,
    /// What is drawn, `padding` around it.
    pub bounds: Rect,
}

struct Env<'a> {
    font: &'a Font,
    measurer: &'a dyn Measurer,
    inline: Option<&'a Inline>,
    look: &'a Look,
    name_font: Font,
    lane_font: Font,
}

impl Env<'_> {
    fn label(&self, text: &str, wrap: f64, style: Style) -> LabelBox {
        self.label_in(self.font, text, wrap, style)
    }

    fn label_in(&self, font: &Font, text: &str, wrap: f64, style: Style) -> LabelBox {
        layout_label_with(
            text,
            font,
            wrap,
            self.measurer,
            LabelOptions {
                style,
                inline: self.inline,
                tags_only: true,
                ..LabelOptions::default()
            },
        )
    }

    /// A box's name, in the theme's name weight.
    fn name(&self, text: &str, wrap: f64) -> LabelBox {
        self.label_in(&self.name_font, text, wrap, self.look.name.style)
    }

    /// A lane label, unwrapped, in the theme's lane weight and letter spacing.
    fn lane_label(&self, text: &str) -> LabelBox {
        let label = self.label_in(&self.lane_font, text, f64::INFINITY, self.look.lane.style);
        spaced(label, self.look.lane_spacing)
    }

    fn mono_width(&self, text: &str) -> f64 {
        self.measurer.width(text, self.font, Style::MONO)
    }
}

/// A box's text: the name, the data, the gap between them and their size.
struct BoxText {
    name: LabelBox,
    data: Option<LabelBox>,
    gap: f64,
    width: f64,
    height: f64,
    clipped: bool,
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    jsnum::max(lo, jsnum::min(hi, v))
}

fn placed(text: LabelBox, x: f64, y: f64) -> PlacedLabel {
    PlacedLabel {
        rect: Rect {
            x,
            y,
            width: text.width,
            height: text.height,
        },
        text,
    }
}

/// `label` with `spacing` after each of its characters in its widths, as `letter-spacing`
/// draws it. The label itself when there is no spacing.
fn spaced(label: LabelBox, spacing: f64) -> LabelBox {
    if spacing == 0.0 {
        return label;
    }
    let widths: Vec<f64> = label
        .widths
        .iter()
        .enumerate()
        .map(|(k, w)| {
            let chars: usize = label
                .lines
                .get(k)
                .map_or(0, |runs| runs.iter().map(|r| r.text.chars().count()).sum());
            w + spacing * chars as f64
        })
        .collect();
    let width = widths.iter().fold(0.0, |m, w| jsnum::max(m, *w));
    LabelBox {
        widths,
        width,
        ..label
    }
}

/// Lays out an event model in px; `padding` is the checked `eventmodeling.padding`; `inline`
/// collects the tags labels drop; `look` is the theme's text and shape settings.
pub fn layout_event_model(
    model: &EventModel,
    family: &str,
    font_size: f64,
    padding: f64,
    measurer: &dyn Measurer,
    inline: Option<&Inline>,
    look: &Look,
) -> EventModelLayout {
    let font = Font {
        family: family.to_owned(),
        size: font_size,
        weight: FONT_WEIGHT,
    };
    let env = Env {
        font: &font,
        measurer,
        inline,
        look,
        name_font: Font {
            family: family.to_owned(),
            size: font_size,
            weight: look.name.weight,
        },
        lane_font: Font {
            family: family.to_owned(),
            size: look.lane_size,
            weight: look.lane.weight,
        },
    };
    let structure = event_model_structure(model);
    let mut lane_right: Vec<Option<f64>> = vec![None; structure.lanes.len()];
    let mut lane_tallest = vec![0.0f64; structure.lanes.len()];
    let mut sized = Vec::with_capacity(structure.boxes.len());
    let mut previous: Option<(f64, f64)> = None;
    for b in &structure.boxes {
        let frame = &model.frames[b.frame];
        let text = box_text(&env, &b.name, b.data.as_deref());
        let width = clamp(
            text.width + 2.0 * m::BOX_TEXT_PADDING,
            m::BOX_MIN_WIDTH,
            m::BOX_MAX_WIDTH,
        );
        let height = clamp(
            text.height + 2.0 * m::BOX_TEXT_PADDING,
            m::BOX_MIN_HEIGHT,
            m::BOX_MAX_HEIGHT,
        );
        let w = width + 2.0 * m::BOX_PADDING;
        let h = height + 2.0 * m::BOX_PADDING;
        let right = lane_right[b.lane];
        let mut x = m::CONTENT_START_X;
        if let Some((px, pw)) = previous {
            let stagger = px + pw + 2.0 * m::BOX_PADDING - m::BOX_OVERLAP;
            x = match right {
                None => stagger,
                Some(r) => jsnum::max(stagger, r + m::BOX_PADDING),
            };
        }
        lane_right[b.lane] = Some(x + w);
        lane_tallest[b.lane] = jsnum::max(lane_tallest[b.lane], h);
        previous = Some((x, w));
        sized.push((
            b.frame,
            frame.ast_id.clone(),
            frame.kind,
            b.lane,
            x,
            w,
            h,
            text,
        ));
    }
    let mut max_r = 0.0f64;
    for s in &sized {
        max_r = jsnum::max(max_r, s.4 + s.5 + m::BOX_PADDING);
    }
    // The routes under a row (D659), in depths below the lane top, so their lanes can grow.
    let under = plan_under(
        &structure.relations,
        &sized
            .iter()
            .map(|s| Sized {
                lane: s.3,
                x: s.4,
                width: s.5,
                height: s.6,
            })
            .collect::<Vec<_>>(),
        structure.lanes.len(),
    );
    let mut lanes = Vec::with_capacity(structure.lanes.len());
    let mut y = 0.0;
    for (k, lane) in structure.lanes.iter().enumerate() {
        let fit = jsnum::max(m::LANE_MIN_HEIGHT, lane_tallest[k]) + 2.0 * m::LANE_PADDING;
        // A lane holding a route under its row or a self loop reaches `LANE_PADDING` below it.
        let height = jsnum::max(fit, under.depth[k] + m::LANE_PADDING);
        let text = env.lane_label(&lane.label);
        let label_at = Point {
            x: m::LANE_LABEL_X,
            y: y + m::LANE_LABEL_Y,
        };
        let baseline = text.baseline;
        lanes.push(LaneLayout {
            rect: Rect {
                x: 0.0,
                y,
                width: max_r + m::LANE_PADDING,
                height,
            },
            index: lane.index,
            band: lane.band,
            namespace: lane.namespace.clone(),
            id: format!("lane:{}", lane.index),
            label_at,
            label: placed(text, label_at.x, label_at.y - baseline),
        });
        y += height + m::LANE_GAP;
    }
    let boxes: Vec<BoxLayout> = sized
        .into_iter()
        .map(|(frame, ast, kind, lane, x, width, height, text)| {
            let top = lanes.get(lane).map_or(0.0, |l| l.rect.y) + m::LANE_PADDING;
            let rect = Rect {
                x,
                y: top,
                width,
                height,
            };
            let clipped = text.clipped;
            let (name, data) = place_text(text, rect);
            BoxLayout {
                rect,
                frame,
                ast,
                kind,
                lane,
                name,
                data,
                clipped,
            }
        })
        .collect();
    let plan = plan_departures(
        &structure.relations,
        &boxes,
        &lanes,
        &under_boxes_of(&under.routes, &structure.relations),
    );
    let first: Vec<RelationLayout> = structure
        .relations
        .iter()
        .enumerate()
        .map(|(k, r)| {
            relation_of(
                r,
                &boxes,
                &lanes,
                under.routes.get(&k),
                plan.departures.get(&k).copied(),
                plan.loops.get(&r.source).copied(),
            )
        })
        .collect();
    // A relation between lanes that would meet another box takes a detour (D743).
    let lines = detour_routes(&first, &boxes, &lanes);
    let relations: Vec<RelationLayout> = first
        .into_iter()
        .zip(lines)
        .map(|(r, line)| {
            let head = head_of(&line.points);
            RelationLayout {
                points: line.points,
                head,
                no_detour: line.no_detour,
                ..r
            }
        })
        .collect();
    let bounds = inflate(union(&drawn(&lanes, &boxes, &relations)), padding);
    EventModelLayout {
        font,
        radius: look.radius,
        lane_radius: look.lane_radius,
        name_weight: (look.name.weight != FONT_WEIGHT).then_some(look.name.weight),
        lane_size: look.lane_size,
        lane_weight: (look.lane.weight != FONT_WEIGHT).then_some(look.lane.weight),
        lane_spacing: look.lane_spacing,
        lanes,
        boxes,
        relations,
        padding,
        bounds,
    }
}

/// The name (in its weight) and data (mono), each wrapped at 430, and lines past what the greatest box
/// holds left out: the data's from the end first, then the name's.
fn box_text(env: &Env<'_>, name: &str, data: Option<&str>) -> BoxText {
    let room = m::BOX_MAX_HEIGHT - 2.0 * m::BOX_TEXT_PADDING;
    let full_name = env.name(name, m::TEXT_WRAP);
    let name_label = up_to(&full_name, room);
    let gap = name_label.line_height;
    let full_data = data.filter(|d| !d.is_empty()).map(|d| data_label(env, d));
    let fit = full_data
        .as_ref()
        .map(|d| up_to(d, room - name_label.height - gap));
    let shown = fit.filter(|f| !f.lines.is_empty());
    let shown_lines = shown.as_ref().map_or(0, |s| s.lines.len());
    let clipped = name_label.lines.len() < full_name.lines.len()
        || full_data
            .as_ref()
            .is_some_and(|d| shown_lines < d.lines.len());
    let width = jsnum::max(name_label.width, shown.as_ref().map_or(0.0, |s| s.width));
    let height = if clipped {
        room
    } else {
        name_label.height + shown.as_ref().map_or(0.0, |s| gap + s.height)
    };
    BoxText {
        name: name_label,
        data: shown,
        gap,
        width,
        height,
        clipped,
    }
}

/// `text` as written, through core's label layout: `&`, `<` and `\` as character references,
/// each blank a no-break space.
fn literal(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '\\' => out.push_str("&#92;"),
            ' ' | '\t' => out.push('\u{a0}'),
            _ => out.push(c),
        }
    }
    out
}

/// The data as one left-aligned label in mono: each source line laid out on its own, wrapped
/// at 430 less its indentation.
fn data_label(env: &Env<'_>, text: &str) -> LabelBox {
    let mut lines = Vec::new();
    let mut indents = Vec::new();
    let mut widths = Vec::new();
    let mut line_height = 0.0;
    let mut baseline = 0.0;
    for written in text.split('\n') {
        let source = expand_tabs(written);
        let body = source.trim_start_matches(naiad_core::preprocess::is_space);
        let lead = &source[..source.len() - body.len()];
        let indent = if lead.is_empty() {
            0.0
        } else {
            jsnum::min(env.mono_width(lead), m::TEXT_WRAP / 2.0)
        };
        let label = env.label(&literal(body), m::TEXT_WRAP - indent, Style::MONO);
        line_height = label.line_height;
        baseline = label.baseline;
        if label.lines.is_empty() {
            lines.push(Vec::new());
            indents.push(0.0);
            widths.push(0.0);
            continue;
        }
        for (i, line) in label.lines.into_iter().enumerate() {
            lines.push(line);
            indents.push(indent + label.indents.get(i).copied().unwrap_or(0.0));
            widths.push(indent + label.widths.get(i).copied().unwrap_or(0.0));
        }
    }
    measured(lines, indents, widths, line_height, baseline, true)
}

fn measured(
    lines: Vec<Vec<naiad_core::text::Run>>,
    indents: Vec<f64>,
    widths: Vec<f64>,
    line_height: f64,
    baseline: f64,
    left: bool,
) -> LabelBox {
    let mut width = 0.0f64;
    for &w in &widths {
        width = jsnum::max(width, w);
    }
    LabelBox {
        height: lines.len() as f64 * line_height,
        lines,
        indents,
        widths,
        width,
        line_height,
        baseline,
        left,
        baselines: None,
        nested_link: None,
    }
}

/// `label` with only the lines that fit in `room`.
fn up_to(label: &LabelBox, room: f64) -> LabelBox {
    if label.height <= room {
        return label.clone();
    }
    let n = if label.line_height > 0.0 {
        jsnum::max(0.0, (room / label.line_height).floor())
    } else {
        0.0
    };
    let n = (n as usize).min(label.lines.len());
    measured(
        label.lines[..n].to_vec(),
        label.indents[..n.min(label.indents.len())].to_vec(),
        label.widths[..n.min(label.widths.len())].to_vec(),
        label.line_height,
        label.baseline,
        label.left,
    )
}

/// The text block centred in the box: the name centred, the data at the text area's left.
fn place_text(text: BoxText, r: Rect) -> (PlacedLabel, Option<PlacedLabel>) {
    let inset = m::BOX_PADDING + m::BOX_TEXT_PADDING;
    let top = r.y + (r.height - text.height) / 2.0;
    let name_height = text.name.height;
    let nx = r.x + (r.width - text.name.width) / 2.0;
    let name = placed(text.name, nx, top);
    let data = text
        .data
        .map(|d| placed(d, r.x + inset, top + name_height + text.gap));
    (name, data)
}

fn relation_of(
    r: &crate::structure::StructRelation,
    boxes: &[BoxLayout],
    lanes: &[LaneLayout],
    below: Option<&Under>,
    leaves: Option<f64>,
    legs: Option<(f64, f64)>,
) -> RelationLayout {
    let s = &boxes[r.source].rect;
    let t = &boxes[r.target].rect;
    let lane_y = |l: usize| lanes.get(l).map_or(0.0, |l| l.rect.y);
    let lane_top = lane_y(boxes[r.source].lane);
    let (route, points) = if r.source == r.target {
        let (from, end) = legs.unwrap_or_else(|| {
            let to = s.x + s.width - m::SELF_LOOP_INSET;
            (to - m::SELF_LOOP_WIDTH, to)
        });
        (
            Route::SelfLoop,
            under_row(s, s, from, end, s.y + s.height + m::SELF_LOOP_DEPTH),
        )
    } else if let Some(b) = below {
        (
            Route::Under,
            under_row(s, t, b.from, b.to, lane_top + b.depth),
        )
    } else if boxes[r.source].lane == boxes[r.target].lane {
        (
            Route::Along,
            vec![
                Point {
                    x: s.x + s.width,
                    y: s.y + s.height / 2.0,
                },
                Point {
                    x: t.x,
                    y: t.y + t.height / 2.0,
                },
            ],
        )
    } else {
        let up = lane_top > lane_y(boxes[r.target].lane);
        (
            if up { Route::Up } else { Route::Down },
            vec![
                Point {
                    x: leaves.unwrap_or_else(|| s.x + share(s.width, SOURCE_ANCHOR)),
                    y: if up { s.y } else { s.y + s.height },
                },
                Point {
                    x: t.x + share(t.width, TARGET_ANCHOR),
                    y: if up { t.y + t.height } else { t.y },
                },
            ],
        )
    };
    let head = head_of(&points);
    RelationLayout {
        no_detour: false,
        source: r.source,
        target: r.target,
        inferred: r.inferred,
        id: r.id.clone(),
        ast_id: r.ast_id.clone(),
        route,
        points,
        head,
    }
}

fn under_row(s: &Rect, t: &Rect, from: f64, to: f64, channel: f64) -> Vec<Point> {
    vec![
        Point {
            x: from,
            y: s.y + s.height,
        },
        Point {
            x: from,
            y: channel,
        },
        Point { x: to, y: channel },
        Point {
            x: to,
            y: t.y + t.height,
        },
    ]
}

/// The arrowhead with its tip at `tip`, pointing along the unit vector (`ux`, `uy`): base
/// corner, tip, base corner.
pub fn head_at(tip: Point, ux: f64, uy: f64) -> [Point; 3] {
    let bx = tip.x - ux * m::HEAD_LENGTH;
    let by = tip.y - uy * m::HEAD_LENGTH;
    let half = m::HEAD_WIDTH / 2.0;
    [
        Point {
            x: bx - uy * half,
            y: by + ux * half,
        },
        tip,
        Point {
            x: bx + uy * half,
            y: by - ux * half,
        },
    ]
}

/// v12's arrowhead (`0 0, 10 3.5, 0 7`, tip at the line's end) along the last segment.
fn head_of(points: &[Point]) -> [Point; 3] {
    let tip = points[points.len() - 1];
    let from = if points.len() >= 2 {
        points[points.len() - 2]
    } else {
        tip
    };
    let dx = tip.x - from.x;
    let dy = tip.y - from.y;
    let length = jsnum::hypot(dx, dy);
    let ux = if length > 0.0 { dx / length } else { 0.0 };
    let uy = if length > 0.0 { dy / length } else { 1.0 };
    head_at(tip, ux, uy)
}

/// The box indices that have an `under` route ending on their bottom edge.
fn under_boxes_of(
    routes: &std::collections::HashMap<usize, Under>,
    relations: &[crate::structure::StructRelation],
) -> std::collections::HashSet<usize> {
    let mut out = std::collections::HashSet::new();
    for k in routes.keys() {
        let r = &relations[*k];
        out.insert(r.source);
        out.insert(r.target);
    }
    out
}

/// Every drawn part as a rectangle.
fn drawn(lanes: &[LaneLayout], boxes: &[BoxLayout], relations: &[RelationLayout]) -> Vec<Rect> {
    let mut out = Vec::new();
    for lane in lanes {
        out.push(lane.rect);
        out.push(lane.label.rect);
    }
    for b in boxes {
        out.push(b.rect);
        out.push(b.name.rect);
        if let Some(d) = &b.data {
            out.push(d.rect);
        }
    }
    for r in relations {
        for p in r.points.iter().chain(&r.head) {
            out.push(Rect {
                x: p.x,
                y: p.y,
                width: 0.0,
                height: 0.0,
            });
        }
    }
    out
}

/// The smallest rectangle holding every one of `rects`; a zero box at the origin for none.
fn union(rects: &[Rect]) -> Rect {
    if rects.is_empty() {
        return Rect::default();
    }
    let (mut x1, mut y1) = (f64::INFINITY, f64::INFINITY);
    let (mut x2, mut y2) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for r in rects {
        x1 = jsnum::min(x1, r.x);
        y1 = jsnum::min(y1, r.y);
        x2 = jsnum::max(x2, r.x + r.width);
        y2 = jsnum::max(y2, r.y + r.height);
    }
    Rect {
        x: x1,
        y: y1,
        width: x2 - x1,
        height: y2 - y1,
    }
}

fn inflate(r: Rect, by: f64) -> Rect {
    Rect {
        x: r.x - by,
        y: r.y - by,
        width: r.width + 2.0 * by,
        height: r.height + 2.0 * by,
    }
}
