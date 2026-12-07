// Ported from @mermaid-js/diagram-timeline 13.0.0-beta.5, `src/layout/layout.ts`,
// `src/layout/metrics.ts`, `src/layout/env.ts`, `src/layout/lr.ts`, `src/layout/td.ts` and
// `src/layout/finish.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The timeline layout, left to right (v12 `timelineRenderer`) or top down (v12
//! `timelineRendererVertical`). Labels are measured first; every length comes from the
//! metrics below.

use std::collections::HashMap;

use naiad_core::text::{Font, LabelBox, LabelOptions, Measurer, font_size_px, layout_label_with};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range, jsnum};

use crate::config::{Length, TimelineConfig};
use crate::model::{Direction, TimelineModel};

// ---- metrics ---------------------------------------------------------------------------------

const ORIGIN_X: f64 = 50.0;
const ORIGIN_Y: f64 = 50.0;
const HEIGHT_EM: f64 = 1.1 * 0.5;
/// The root `fontSize` config key's default, which the box heights scale with.
const FORMULA_FONT_SIZE: f64 = 16.0;
const TITLE_BASELINE: f64 = 20.0;
/// The title's size, relative to the theme's font size.
pub const TITLE_FONT_SIZE: &str = "4ex";
/// The title's weight.
pub const TITLE_FONT_WEIGHT: u16 = 700;
const TITLE_REFERENCE_FONT_SIZE: f64 = 16.0;
const MIN_WRAP: f64 = 1.0;
const AXIS_WIDTH: f64 = 4.0;
const CONNECTOR_WIDTH: f64 = 2.0;
const RULE_WIDTH: f64 = 3.0;
const GRADIENT_WIDTH: f64 = 2.0;
const ARROW_BACK: f64 = 5.0;
const ARROW_AHEAD: f64 = 1.0;
const ARROW_HALF: f64 = 2.0;
const LEFT_MARGIN: f64 = 150.0;
const PADDING: f64 = 50.0;

mod lr {
    pub const WRAP: f64 = 150.0;
    pub const PADDING: f64 = 20.0;
    pub const FLOOR_EXTRA: f64 = 20.0;
    pub const PITCH: f64 = 200.0;
    pub const SECTION_TRIM: f64 = 50.0;
    pub const SECTION_GAP: f64 = 50.0;
    pub const AXIS_GAP: f64 = 50.0;
    pub const EVENT_LEAD: f64 = 200.0;
    pub const EVENT_AXIS_GAP: f64 = 50.0;
    pub const EVENT_MIN_HEIGHT: f64 = 50.0;
    pub const EVENT_GAP: f64 = 10.0;
    pub const AXIS_END_MARGINS: f64 = 3.0;
}

mod td {
    pub const PERIOD_WRAP: f64 = 200.0;
    pub const EVENT_WRAP: f64 = 300.0;
    pub const PADDING: f64 = 5.0;
    pub const TASK_AXIS_GAP: f64 = 20.0;
    pub const EVENT_AXIS_GAP: f64 = 50.0;
    pub const EVENT_GAP: f64 = 10.0;
    pub const SECTION_TASK_GAP: f64 = 20.0;
    pub const ROW_GAP: f64 = 30.0;
    pub const SECTION_MIN_WRAP: f64 = 50.0;
    pub const AXIS_TOP_EM: f64 = 2.0;
    pub const AXIS_BOTTOM_EM: f64 = 0.5;
    pub const AXIS_BOTTOM_PAD: f64 = 20.0;
}

// ---- types -----------------------------------------------------------------------------------

/// A rectangle, its top-left corner at `x`, `y`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[allow(missing_docs)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A point.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[allow(missing_docs)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// A section, period or event box.
#[derive(Debug, Clone)]
pub struct NodeBox {
    /// Its AST id.
    pub ast: String,
    /// The colour slot (unbounded; the renderer wraps it).
    pub slot: usize,
    /// The label, measured and wrapped.
    pub label: LabelBox,
    /// The box's padding: LR 20, TD 5.
    pub padding: f64,
    /// Where it is drawn.
    pub rect: Rect,
}

/// A section box.
#[derive(Debug, Clone)]
pub struct SectionBox {
    /// The box.
    pub node: NodeBox,
    /// Index into the model's sections.
    pub section: usize,
    /// What the section takes: its box, its periods, their events and connectors.
    pub band: Rect,
}

/// A period box and its events.
#[derive(Debug, Clone)]
pub struct PeriodBox {
    /// The box.
    pub node: NodeBox,
    /// Index into the model's periods.
    pub period: usize,
    /// Its section; `None` before the first.
    pub section: Option<usize>,
    /// Its events, in source order.
    pub events: Vec<NodeBox>,
}

/// A filled triangle at the end of a line.
#[derive(Debug, Clone, Copy)]
#[allow(missing_docs)]
pub struct Arrowhead {
    pub tip: Point,
    pub left: Point,
    pub right: Point,
}

/// A straight line with an arrowhead at its end.
#[derive(Debug, Clone, Copy)]
#[allow(missing_docs)]
pub struct Line {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    /// The stroke width the arrowhead is sized for.
    pub width: f64,
    pub arrow: Arrowhead,
}

/// A dashed connector: LR one per period, TD one per event.
#[derive(Debug, Clone, Copy)]
pub struct Connector {
    /// The line.
    pub line: Line,
    /// Index into the periods.
    pub period: usize,
    /// Index into that period's events (TD only).
    pub event: Option<usize>,
    /// The colour slot.
    pub slot: usize,
}

/// The title, left-aligned at `rect.x`.
#[derive(Debug, Clone)]
pub struct Title {
    /// Where it is drawn.
    pub rect: Rect,
    /// The measured text.
    pub text: LabelBox,
}

/// A laid-out timeline.
#[derive(Debug, Clone)]
pub struct TimelineLayout {
    /// The direction.
    pub direction: Direction,
    /// One per model section.
    pub sections: Vec<SectionBox>,
    /// One per model period.
    pub periods: Vec<PeriodBox>,
    /// LR in period order; TD in period, then event order.
    pub connectors: Vec<Connector>,
    /// The axis.
    pub axis: Line,
    /// The title.
    pub title: Option<Title>,
    /// The drawing's box with the padding: the `viewBox`.
    pub bounds: Rect,
}

// ---- env -------------------------------------------------------------------------------------

/// The strokes a box gets: its outline and the rule under it.
#[derive(Debug, Clone, Copy)]
pub struct Strokes {
    /// The outline's width.
    pub outline: f64,
    /// The rule's width (0: none).
    pub rule: f64,
}

/// Whether boxes take the `cScale` palettes (`timelineScaleColors`).
pub fn scale_colors(theme: &Theme) -> bool {
    theme.value("timelineScaleColors") == "true"
}

/// The strokes `timelineScaleColors` and the gradient give a box.
pub fn box_strokes(theme: &Theme) -> Strokes {
    if !scale_colors(theme) {
        return Strokes {
            outline: theme.number("strokeWidth"),
            rule: 0.0,
        };
    }
    if theme.gradient() {
        Strokes {
            outline: GRADIENT_WIDTH,
            rule: GRADIENT_WIDTH,
        }
    } else {
        Strokes {
            outline: 0.0,
            rule: RULE_WIDTH,
        }
    }
}

/// CSS `font-weight` as a number: `bold` and `bolder` 700, a positive number itself, else 400.
pub fn weight_of(value: &str) -> u16 {
    if value == "bold" || value == "bolder" {
        return 700;
    }
    let n = jsnum::parse_number(value);
    if n.is_finite() && n > 0.0 {
        n.min(f64::from(u16::MAX)) as u16
    } else {
        400
    }
}

struct Env<'a> {
    font_size: f64,
    left_margin: f64,
    padding: f64,
    multicolor: bool,
    axis_width: f64,
    connector_width: f64,
    strokes: Strokes,
    font: Font,
    title_font: Font,
    title_reference_font: Font,
    measurer: &'a dyn Measurer,
    theme: &'a Theme,
}

fn length_of(l: &Length, fallback: f64, path: &str, warnings: &mut Vec<Diagnostic>) -> f64 {
    match l {
        Length::Px(x) => *x,
        Length::Unset => fallback,
        Length::Refused(_) => {
            warnings.push(Diagnostic::warning(
                "TIMELINE_CONFIG_IGNORED",
                format!(
                    "Ignored {path}: it is not a number of at least 0; using {}",
                    jsnum::to_string(fallback)
                ),
                Range::default(),
            ));
            fallback
        }
    }
}

impl<'a> Env<'a> {
    fn new(
        config: &TimelineConfig,
        theme: &'a Theme,
        measurer: &'a dyn Measurer,
        warnings: &mut Vec<Diagnostic>,
    ) -> Self {
        let font_size = theme.number("fontSize");
        let formula_size = length_of(&config.font_size, FORMULA_FONT_SIZE, "fontSize", warnings);
        let family = theme.value("fontFamily");
        let font = Font {
            family: family.clone(),
            size: font_size,
            weight: weight_of(&theme.value("fontWeight")),
        };
        let title_size = font_size_px(TITLE_FONT_SIZE, font_size).unwrap_or(font_size);
        let ref_size = font_size_px(TITLE_FONT_SIZE, TITLE_REFERENCE_FONT_SIZE)
            .unwrap_or(TITLE_REFERENCE_FONT_SIZE);
        let stroke = (!scale_colors(theme)).then(|| theme.number("strokeWidth"));
        let left_margin = length_of(
            &config.left_margin,
            LEFT_MARGIN,
            "timeline.leftMargin",
            warnings,
        );
        let padding = length_of(&config.padding, PADDING, "timeline.padding", warnings);
        Self {
            font_size: formula_size,
            left_margin,
            padding,
            multicolor: !config.disable_multicolor,
            axis_width: stroke.unwrap_or(AXIS_WIDTH),
            connector_width: stroke.unwrap_or(CONNECTOR_WIDTH),
            strokes: box_strokes(theme),
            font,
            title_font: Font {
                family: family.clone(),
                size: title_size,
                weight: TITLE_FONT_WEIGHT,
            },
            title_reference_font: Font {
                family,
                size: ref_size,
                weight: TITLE_FONT_WEIGHT,
            },
            measurer,
            theme,
        }
    }

    /// A label read by the label rule (#1368) and laid out in `font`, wrapped at `wrap`.
    fn measure_in(&self, text: &str, wrap: f64, font: &Font) -> LabelBox {
        let source = self.theme.read_label(text, false);
        layout_label_with(
            &source.text,
            font,
            wrap.max(MIN_WRAP),
            self.measurer,
            LabelOptions {
                inline: Some(self.theme.inline()),
                markup: source.markup,
                keep_words: true,
                ..LabelOptions::default()
            },
        )
    }

    fn measure(&self, text: &str, wrap: f64) -> LabelBox {
        self.measure_in(text, wrap, &self.font)
    }

    fn box_height(&self, label: &LabelBox, padding: f64) -> f64 {
        label.height + self.font_size * HEIGHT_EM + padding
    }
}

/// Periods grouped by section: those before the first section first, then one group per
/// section in order, empty ones included.
struct Group {
    section: Option<usize>,
    periods: Vec<usize>,
}

fn groups_of(model: &TimelineModel) -> Vec<Group> {
    let mut lead = Vec::new();
    let mut by: Vec<Vec<usize>> = vec![Vec::new(); model.sections.len()];
    for (i, p) in model.periods.iter().enumerate() {
        match p.section {
            Some(s) if s < by.len() => by[s].push(i),
            _ => lead.push(i),
        }
    }
    let mut out = Vec::new();
    if !lead.is_empty() {
        out.push(Group {
            section: None,
            periods: lead,
        });
    }
    for (s, periods) in by.into_iter().enumerate() {
        out.push(Group {
            section: Some(s),
            periods,
        });
    }
    out
}

/// A period's colour slot: its section's ordinal, 0 before the first; with no sections its own
/// index, or 0 under `disableMulticolor`.
fn slot_of(env: &Env<'_>, model: &TimelineModel, section: Option<usize>, index: usize) -> usize {
    if !model.sections.is_empty() {
        return section.unwrap_or(0);
    }
    if env.multicolor { index } else { 0 }
}

/// v12's marker at the end of (x1, y1) → (x2, y2), sized for a stroke of `width`.
/// How far `label` is wider than `wrap`: what a word kept whole adds to its box (D558).
fn overflow(label: &LabelBox, wrap: f64) -> f64 {
    (label.width - wrap).max(0.0)
}

fn line(x1: f64, y1: f64, x2: f64, y2: f64, width: f64) -> Line {
    let len = jsnum::hypot(x2 - x1, y2 - y1);
    let (dx, dy) = if len > 0.0 {
        ((x2 - x1) / len, (y2 - y1) / len)
    } else {
        (1.0, 0.0)
    };
    let at = |along: f64, across: f64| Point {
        x: x2 + dx * along * width - dy * across * width,
        y: y2 + dy * along * width + dx * across * width,
    };
    Line {
        x1,
        y1,
        x2,
        y2,
        width,
        arrow: Arrowhead {
            tip: at(ARROW_AHEAD, 0.0),
            left: at(-ARROW_BACK, -ARROW_HALF),
            right: at(-ARROW_BACK, ARROW_HALF),
        },
    }
}

/// A growing bounding box.
#[derive(Clone, Copy)]
struct Bounds {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

impl Bounds {
    fn new() -> Self {
        Self {
            x1: f64::INFINITY,
            y1: f64::INFINITY,
            x2: f64::NEG_INFINITY,
            y2: f64::NEG_INFINITY,
        }
    }

    fn point(&mut self, x: f64, y: f64) -> &mut Self {
        self.x1 = self.x1.min(x);
        self.y1 = self.y1.min(y);
        self.x2 = self.x2.max(x);
        self.y2 = self.y2.max(y);
        self
    }

    fn rect(&mut self, r: &Rect) -> &mut Self {
        self.point(r.x, r.y).point(r.x + r.width, r.y + r.height)
    }

    /// The line's ends only, as v12's `getBBox` measured it.
    fn segment(&mut self, l: &Line) -> &mut Self {
        self.point(l.x1, l.y1).point(l.x2, l.y2)
    }

    /// The line as drawn: its stroke and its arrowhead.
    fn stroke(&mut self, l: &Line) -> &mut Self {
        let half = l.width / 2.0;
        for (x, y) in [(l.x1, l.y1), (l.x2, l.y2)] {
            self.point(x - half, y - half).point(x + half, y + half);
        }
        for p in [l.arrow.tip, l.arrow.left, l.arrow.right] {
            self.point(p.x, p.y);
        }
        self
    }

    /// The box; a point at `origin` when nothing was added.
    fn rect_or(&self, x: f64, y: f64) -> Rect {
        if self.x1 > self.x2 {
            return Rect {
                x,
                y,
                width: 0.0,
                height: 0.0,
            };
        }
        Rect {
            x: self.x1,
            y: self.y1,
            width: self.x2 - self.x1,
            height: self.y2 - self.y1,
        }
    }
}

struct Heading {
    label: Option<LabelBox>,
    shift: f64,
}

fn title_block(env: &Env<'_>, title: Option<&str>) -> Heading {
    let Some(title) = title.filter(|t| !naiad_core::preprocess::js_trim(t).is_empty()) else {
        return Heading {
            label: None,
            shift: 0.0,
        };
    };
    let label = env.measure_in(title, f64::INFINITY, &env.title_font);
    // One line of the reference font: only its baseline and line height are read.
    let reference = env.measure_in(title, f64::INFINITY, &env.title_reference_font);
    let ref_bottom = -reference.baseline + reference.line_height;
    let bottom = -label.baseline + label.height;
    Heading {
        shift: (bottom - ref_bottom).max(0.0),
        label: Some(label),
    }
}

/// The title, left-aligned at `x` with its first baseline at v12's `y = 20`.
fn title_at(heading: Heading, x: f64) -> Option<Title> {
    let text = heading.label?;
    Some(Title {
        rect: Rect {
            x,
            y: TITLE_BASELINE - text.baseline,
            width: text.width,
            height: text.height,
        },
        text,
    })
}

/// Everything placed: sections, periods with their events, then connectors.
fn content(sections: &[SectionBox], periods: &[PeriodBox], connectors: &[Connector]) -> Bounds {
    let mut b = Bounds::new();
    for s in sections {
        b.rect(&s.node.rect);
    }
    for p in periods {
        b.rect(&p.node.rect);
        for e in &p.events {
            b.rect(&e.rect);
        }
    }
    for c in connectors {
        b.segment(&c.line);
    }
    b
}

// ---- LR --------------------------------------------------------------------------------------

/// A section's box along the columns.
struct SectionColumns<'g> {
    section: usize,
    x: f64,
    span: f64,
    periods: &'g [usize],
    label: LabelBox,
}

/// Where each column starts and what it adds to its boxes' width.
struct Columns<'g> {
    extra: Vec<f64>,
    column_x: Vec<f64>,
    section_boxes: Vec<SectionColumns<'g>>,
}

/// Where each column starts and what it adds to `pitch` and to its boxes' width (D558): as much
/// as a word kept whole in its period or an event passes the wrap width, plus an even share of
/// what its section's word passes the section's. A section with no periods still takes one
/// column. Without long words every column is `pitch` apart, as in v12.
fn columns_of<'g>(
    env: &Env<'_>,
    model: &TimelineModel,
    groups: &'g [Group],
    period_labels: &[LabelBox],
    event_labels: &[Vec<LabelBox>],
    left: f64,
) -> Columns<'g> {
    let mut extra: Vec<f64> = (0..model.periods.len())
        .map(|i| {
            let mut w = overflow(&period_labels[i], lr::WRAP);
            for label in &event_labels[i] {
                w = w.max(overflow(label, lr::WRAP));
            }
            w
        })
        .collect();
    let mut empty_extra: HashMap<usize, f64> = HashMap::new();
    // Each group's section label.
    let mut section_text: Vec<Option<LabelBox>> = vec![None; groups.len()];
    for (gi, g) in groups.iter().enumerate() {
        let Some(s) = g.section else { continue };
        let columns = g.periods.len().max(1) as f64;
        let mut wrap = lr::PITCH * columns - lr::SECTION_TRIM;
        for &i in &g.periods {
            wrap += extra[i];
        }
        let label = env.measure(&model.sections[s].text, wrap);
        let share = overflow(&label, wrap) / columns;
        section_text[gi] = Some(label);
        if share == 0.0 {
            continue;
        }
        if g.periods.is_empty() {
            empty_extra.insert(s, share);
        }
        for &i in &g.periods {
            extra[i] += share;
        }
    }
    let mut section_boxes = Vec::new();
    let mut column_x = vec![0.0; model.periods.len()];
    let mut x = left;
    for (g, label) in groups.iter().zip(section_text) {
        let start = x;
        if g.periods.is_empty() {
            x += lr::PITCH
                + g.section
                    .and_then(|s| empty_extra.get(&s))
                    .copied()
                    .unwrap_or(0.0);
        }
        for &i in &g.periods {
            column_x[i] = x;
            x += lr::PITCH + extra[i];
        }
        if let (Some(s), Some(label)) = (g.section, label) {
            section_boxes.push(SectionColumns {
                section: s,
                x: start,
                span: x - start,
                periods: &g.periods,
                label,
            });
        }
    }
    Columns {
        extra,
        column_x,
        section_boxes,
    }
}

fn layout_lr(env: &Env<'_>, model: &TimelineModel) -> TimelineLayout {
    let box_width = lr::WRAP + 2.0 * lr::PADDING;
    let left = ORIGIN_X + env.left_margin;
    let heading = title_block(env, model.title.as_deref());
    let top = ORIGIN_Y + heading.shift;
    let groups = groups_of(model);
    let period_labels: Vec<LabelBox> = model
        .periods
        .iter()
        .map(|p| env.measure(&p.text, lr::WRAP))
        .collect();
    let event_labels: Vec<Vec<LabelBox>> = model
        .periods
        .iter()
        .map(|p| {
            p.events
                .iter()
                .map(|e| env.measure(&e.text, lr::WRAP))
                .collect()
        })
        .collect();
    let mut task_height = 0.0f64;
    for label in &period_labels {
        task_height = task_height.max(env.box_height(label, lr::PADDING) + lr::FLOOR_EXTRA);
    }
    let mut section_floor = 0.0f64;
    for s in &model.sections {
        let label = env.measure(&s.text, lr::WRAP);
        section_floor = section_floor.max(env.box_height(&label, lr::PADDING) + lr::FLOOR_EXTRA);
    }
    let mut stack_length = 0.0f64;
    for labels in &event_labels {
        let mut sum = 0.0;
        for label in labels {
            sum += env.box_height(label, lr::PADDING);
        }
        if !labels.is_empty() {
            sum += (labels.len() - 1) as f64 * lr::EVENT_GAP;
        }
        stack_length = stack_length.max(sum);
    }
    let Columns {
        extra,
        column_x,
        section_boxes,
    } = columns_of(env, model, &groups, &period_labels, &event_labels, left);
    let section_labels: Vec<LabelBox> = section_boxes.iter().map(|b| b.label.clone()).collect();
    let mut section_row = 0.0f64;
    let section_heights: Vec<f64> = section_labels
        .iter()
        .map(|label| {
            let h = env.box_height(label, lr::PADDING).max(section_floor);
            section_row = section_row.max(h);
            h
        })
        .collect();
    let period_top = if model.sections.is_empty() {
        top
    } else {
        top + section_row + lr::SECTION_GAP
    };
    let period_bottom = period_top + task_height;
    let axis_y = period_bottom + lr::AXIS_GAP;
    let events_top = (period_top + lr::EVENT_LEAD).max(axis_y + lr::EVENT_AXIS_GAP);
    let connector_end = period_bottom + (events_top - period_top) + stack_length;
    let mut periods = Vec::with_capacity(model.periods.len());
    let mut connectors = Vec::with_capacity(model.periods.len());
    for (i, p) in model.periods.iter().enumerate() {
        let px = column_x[i];
        let box_width = box_width + extra[i];
        let slot = slot_of(env, model, p.section, i);
        let mut y = events_top;
        let events = p
            .events
            .iter()
            .enumerate()
            .map(|(k, e)| {
                let label = event_labels[i][k].clone();
                let height = env
                    .box_height(&label, lr::PADDING)
                    .max(lr::EVENT_MIN_HEIGHT);
                let b = NodeBox {
                    ast: e.ast.clone(),
                    slot,
                    label,
                    padding: lr::PADDING,
                    rect: Rect {
                        x: px,
                        y,
                        width: box_width,
                        height,
                    },
                };
                y += height + lr::EVENT_GAP;
                b
            })
            .collect();
        periods.push(PeriodBox {
            node: NodeBox {
                ast: p.ast.clone(),
                slot,
                label: period_labels[i].clone(),
                padding: lr::PADDING,
                rect: Rect {
                    x: px,
                    y: period_top,
                    width: box_width,
                    height: task_height,
                },
            },
            period: i,
            section: p.section,
            events,
        });
        let cx = px + box_width / 2.0;
        connectors.push(Connector {
            line: line(cx, period_bottom, cx, connector_end, env.connector_width),
            period: i,
            event: None,
            slot,
        });
    }
    let sections: Vec<SectionBox> = section_boxes
        .iter()
        .zip(section_labels)
        .zip(section_heights)
        .map(|((b, label), height)| {
            let s = b.section;
            let rect = Rect {
                x: b.x,
                y: top,
                width: b.span - lr::SECTION_TRIM + 2.0 * lr::PADDING,
                height,
            };
            let mut band = Bounds::new();
            band.rect(&rect);
            for &i in b.periods {
                let p = &periods[i];
                band.rect(&p.node.rect);
                for e in &p.events {
                    band.rect(&e.rect);
                }
                band.segment(&connectors[i].line);
            }
            SectionBox {
                node: NodeBox {
                    ast: model.sections[s].ast.clone(),
                    slot: s,
                    label,
                    padding: lr::PADDING,
                    rect,
                },
                section: s,
                band: band.rect_or(rect.x, rect.y),
            }
        })
        .collect();
    let b = content(&sections, &periods, &connectors).rect_or(left, top);
    let title = title_at(heading, b.width / 2.0 - env.left_margin);
    let axis_end = (b.width + lr::AXIS_END_MARGINS * env.left_margin).max(b.x + b.width);
    let axis = line(env.left_margin, axis_y, axis_end, axis_y, env.axis_width);
    finish(
        env,
        TimelineLayout {
            direction: Direction::LR,
            sections,
            periods,
            connectors,
            axis,
            title,
            bounds: Rect::default(),
        },
    )
}

// ---- TD --------------------------------------------------------------------------------------

fn layout_td(env: &Env<'_>, model: &TimelineModel) -> TimelineLayout {
    let pad2 = 2.0 * td::PADDING;
    let period_width = td::PERIOD_WRAP + pad2;
    let event_width = td::EVENT_WRAP + pad2;
    let left = ORIGIN_X + env.left_margin;
    let heading = title_block(env, model.title.as_deref());
    let top = ORIGIN_Y + heading.shift;
    let left_width = period_width + td::TASK_AXIS_GAP;
    let right_width = event_width + td::EVENT_AXIS_GAP;
    let axis_x = left + left_width;
    let event_x = axis_x + td::EVENT_AXIS_GAP;
    let section_wrap = td::SECTION_MIN_WRAP.max(left_width + right_width - pad2);
    let period_labels: Vec<LabelBox> = model
        .periods
        .iter()
        .map(|p| env.measure(&p.text, td::PERIOD_WRAP))
        .collect();
    let event_labels: Vec<Vec<LabelBox>> = model
        .periods
        .iter()
        .map(|p| {
            p.events
                .iter()
                .map(|e| env.measure(&e.text, td::EVENT_WRAP))
                .collect()
        })
        .collect();
    let section_labels: Vec<LabelBox> = model
        .sections
        .iter()
        .map(|s| env.measure(&s.text, section_wrap))
        .collect();
    let mut task_height = 0.0f64;
    for label in &period_labels {
        task_height = task_height.max(env.box_height(label, td::PADDING));
    }
    let mut section_height = 0.0f64;
    for label in &section_labels {
        section_height = section_height.max(env.box_height(label, td::PADDING));
    }
    let mut stack_height = 0.0f64;
    for labels in &event_labels {
        let mut sum = 0.0;
        for label in labels {
            sum += env.box_height(label, td::PADDING);
        }
        if !labels.is_empty() {
            sum += (labels.len() - 1) as f64 * td::EVENT_GAP;
        }
        stack_height = stack_height.max(sum);
    }
    let pitch = task_height.max(stack_height) + td::ROW_GAP;
    let mut periods: Vec<Option<PeriodBox>> = vec![None; model.periods.len()];
    let mut connectors = Vec::new();
    let mut sections = Vec::new();
    let mut y = top;
    for g in groups_of(model) {
        let mut band = Bounds::new();
        let mut rows_top = y;
        let mut header = None;
        if let Some(s) = g.section {
            let height = env
                .box_height(&section_labels[s], td::PADDING)
                .max(section_height);
            let r = Rect {
                x: axis_x - left_width,
                y,
                width: section_wrap + overflow(&section_labels[s], section_wrap) + pad2,
                height,
            };
            band.rect(&r);
            rows_top = y + height + td::SECTION_TASK_GAP;
            header = Some(r);
        }
        for (j, &i) in g.periods.iter().enumerate() {
            let p = &model.periods[i];
            let row_top = rows_top + j as f64 * pitch;
            let slot = slot_of(env, model, p.section, i);
            let mut ey = row_top;
            let mut events = Vec::with_capacity(p.events.len());
            for (k, e) in p.events.iter().enumerate() {
                let label = event_labels[i][k].clone();
                let height = env.box_height(&label, td::PADDING);
                let rect = Rect {
                    x: event_x,
                    y: ey,
                    width: event_width + overflow(&label, td::EVENT_WRAP),
                    height,
                };
                let cy = ey + height / 2.0;
                connectors.push(Connector {
                    line: line(axis_x, cy, event_x, cy, env.connector_width),
                    period: i,
                    event: Some(k),
                    slot,
                });
                band.rect(&rect);
                ey += height + td::EVENT_GAP;
                events.push(NodeBox {
                    ast: e.ast.clone(),
                    slot,
                    label,
                    padding: td::PADDING,
                    rect,
                });
            }
            let width = period_width + overflow(&period_labels[i], td::PERIOD_WRAP);
            let rect = Rect {
                x: axis_x - td::TASK_AXIS_GAP - width,
                y: row_top,
                width,
                height: task_height,
            };
            band.rect(&rect);
            if let Some(h) = &mut header {
                // The section spans a period or an event widened past it (D558).
                let x1 = h.x.min(rect.x);
                let mut x2 = h.x + h.width;
                for e in &events {
                    x2 = x2.max(e.rect.x + e.rect.width);
                }
                h.x = x1;
                h.width = x2 - x1;
            }
            periods[i] = Some(PeriodBox {
                node: NodeBox {
                    ast: p.ast.clone(),
                    slot,
                    label: period_labels[i].clone(),
                    padding: td::PADDING,
                    rect,
                },
                period: i,
                section: p.section,
                events,
            });
        }
        let n = g.periods.len();
        // v12's advance, then no higher than `rowGap` below what the group holds.
        let v12_next =
            rows_top + pitch * n.max(1) as f64 - if n > 0 { 2.0 * td::ROW_GAP } else { 0.0 };
        let held = band.rect_or(left, y);
        y = v12_next.max(held.y + held.height + td::ROW_GAP);
        if let (Some(r), Some(s)) = (header, g.section) {
            sections.push(SectionBox {
                node: NodeBox {
                    ast: model.sections[s].ast.clone(),
                    slot: s,
                    label: section_labels[s].clone(),
                    padding: td::PADDING,
                    rect: r,
                },
                section: s,
                band: band.rect_or(r.x, r.y),
            });
        }
    }
    let periods: Vec<PeriodBox> = periods.into_iter().flatten().collect();
    let mut all = content(&sections, &periods, &connectors);
    let b = all.rect_or(left, top);
    let title = title_at(heading, b.width / 2.0 - env.left_margin);
    if let Some(t) = &title {
        all.rect(&t.rect);
    }
    let all = all.rect_or(left, top);
    // v12 starts the axis 2 font sizes above the content; below a title that crosses it.
    let mut axis_top = top - td::AXIS_TOP_EM * env.font_size;
    if let Some(t) = &title
        && t.rect.x < axis_x
        && t.rect.x + t.rect.width > axis_x
    {
        axis_top = axis_top.max(t.rect.y + t.rect.height);
    }
    let axis = line(
        axis_x,
        axis_top,
        axis_x,
        all.y + all.height + td::AXIS_BOTTOM_EM * env.font_size + td::AXIS_BOTTOM_PAD,
        env.axis_width,
    );
    finish(
        env,
        TimelineLayout {
            direction: Direction::TD,
            sections,
            periods,
            connectors,
            axis,
            title,
            bounds: Rect::default(),
        },
    )
}

// ---- finish ----------------------------------------------------------------------------------

/// The layout with its bounds: v12's `getBBox` with the padding around it, grown wherever a
/// stroke or an arrowhead reaches past it.
fn finish(env: &Env<'_>, mut layout: TimelineLayout) -> TimelineLayout {
    let mut v12 = Bounds::new();
    let mut drawn = Bounds::new();
    let Strokes { outline, rule } = env.strokes;
    let mut add = |r: &Rect| {
        v12.rect(r);
        let o = outline / 2.0;
        drawn.rect(&Rect {
            x: r.x - o,
            y: r.y - o,
            width: r.width + outline,
            height: r.height + outline,
        });
        drawn.point(r.x, r.y + r.height + rule / 2.0);
    };
    for s in &layout.sections {
        add(&s.node.rect);
    }
    for p in &layout.periods {
        add(&p.node.rect);
        for e in &p.events {
            add(&e.rect);
        }
    }
    for c in layout
        .connectors
        .iter()
        .map(|c| &c.line)
        .chain(std::iter::once(&layout.axis))
    {
        v12.segment(c);
        drawn.stroke(c);
    }
    if let Some(t) = &layout.title {
        v12.rect(&t.rect);
    }
    let inner = v12.rect_or(0.0, 0.0);
    let pad = env.padding;
    drawn.rect(&Rect {
        x: inner.x - pad,
        y: inner.y - pad,
        width: inner.width + 2.0 * pad,
        height: inner.height + 2.0 * pad,
    });
    layout.bounds = drawn.rect_or(0.0, 0.0);
    layout
}

/// Lays out a timeline in its direction; refused config lengths warn into `warnings`.
pub fn layout_timeline(
    model: &TimelineModel,
    config: &TimelineConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    warnings: &mut Vec<Diagnostic>,
) -> TimelineLayout {
    let env = Env::new(config, theme, measurer, warnings);
    match model.direction {
        Direction::TD => layout_td(&env, model),
        Direction::LR => layout_lr(&env, model),
    }
}
