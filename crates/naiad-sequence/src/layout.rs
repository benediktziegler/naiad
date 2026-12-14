// Ported from @mermaid-js/diagram-sequence 13.0.0-beta.6, `src/layout/layout.ts`,
// `src/layout/env.ts`, `src/layout/metrics.ts`, `src/layout/columns.ts`,
// `src/layout/geometry.ts`, `src/layout/rows.ts` and `src/layout/bounds.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The sequence layout: columns left to right, then rows top to bottom as v12's `bounds`
//! model grew them. The same code lays out in px for SVG and in text cells for the text
//! renderer (`sequence_metrics` with the cell profile).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use naiad_core::layout::units::{UnitProfile, from_px};
use naiad_core::svg::check_style;
use naiad_core::text::{
    Font, Inline, LabelBox, LabelOptions, Measurer, font_size_px, layout_label_with, read_label,
};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range, jsnum};

use crate::config::SequenceConfig;
use crate::model::{MessageStmt, NoteStmt, Participant, SeqBox, SequenceModel, Statement};

// ---- metrics -----------------------------------------------------------------------------

/// An x and a y length.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Xy {
    /// Across.
    pub x: f64,
    /// Down.
    pub y: f64,
}

/// The lengths of one layout (upstream's px table, the config and the theme).
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct Metrics {
    pub actor_margin: f64,
    pub width: f64,
    pub height: f64,
    pub box_margin: Xy,
    pub box_text_margin: Xy,
    pub note_margin: Xy,
    pub activation_width: f64,
    pub wrap_padding: f64,
    pub label_box_width: f64,
    pub label_box_height: f64,
    pub diagram_margin_x: f64,
    pub diagram_margin_y: f64,
    pub bottom_margin_adj: f64,
    pub message_lead: f64,
    pub message_lead_lines: f64,
    pub message_rise: f64,
    pub self_loop_reach: f64,
    pub self_loop_drop: f64,
    pub self_loop_square_drop: f64,
    pub self_loop_advance: f64,
    pub self_loop_reserve: f64,
    pub self_loop_rise: f64,
    pub lifeline_half: f64,
    pub arrow_gap: f64,
    pub central_offset: f64,
    pub central_bidi_offset: f64,
    pub activation_lead: f64,
    pub activation_min: f64,
    pub activation_short_lead: f64,
    pub activation_short_tail: f64,
    pub activation_rise: f64,
    pub create_gap: f64,
    pub symbol_width: f64,
    pub database_text_margins: f64,
    pub figure_label_height: f64,
    pub number_radius: f64,
    pub number_baseline: f64,
    pub number_font_sizes: [f64; 3],
    /// The room a message label keeps above its sequence number's circle (#1337, D723).
    pub number_label_gap: f64,
    pub number_shift: f64,
    pub number_self_shift: f64,
    pub number_central_shift: f64,
    pub number_central_from_shift: f64,
    pub number_central_reverse_shift: f64,
    pub central_radius: f64,
    pub central_number_offset: f64,
    pub actor_pad_y: f64,
    pub title_band: f64,
    pub box_label_margins: f64,
    pub frame_label_slack: f64,
    pub frame_margin_x: f64,
    pub stack_offset: f64,
    pub figure_radius: f64,
    pub glyph_label_gap: f64,
    pub label_lifeline_gap: f64,
    pub glyph_band: f64,
    pub message_end_gap: f64,
    pub label_box_extra: f64,
    pub footer_padding: f64,
    pub wrap_width: f64,
    /// Whether the lengths are text cells rather than px.
    pub cells: bool,
}

impl Metrics {
    /// Half a length: exact in px, rounded down in cells.
    pub fn half(&self, v: f64) -> f64 {
        if self.cells {
            (v / 2.0).floor()
        } else {
            v / 2.0
        }
    }

    /// The lifeline's start below the top of a symbol, by kind (v12 classic rows; none in
    /// cells, where every symbol is a box).
    pub fn glyph_lifeline(&self, kind: &str) -> f64 {
        if self.cells {
            return 0.0;
        }
        match kind {
            "actor" | "boundary" => 80.0,
            "control" | "entity" => 75.0,
            _ => 0.0,
        }
    }

    /// The label row below a symbol's top, by kind (v12 classic rows; none in cells).
    pub fn symbol_label_top(&self, kind: &str) -> f64 {
        if self.cells {
            return 0.0;
        }
        match kind {
            "database" | "actor" => 35.0,
            "control" => 34.0,
            "entity" | "boundary" => 36.0,
            _ => 0.0,
        }
    }
}

const MAX_CONFIG: f64 = 1e4;

fn theme_length(theme: &Theme, name: &str) -> f64 {
    let v = theme.number(name);
    if v.is_finite() && v > 0.0 {
        v.min(MAX_CONFIG)
    } else {
        0.0
    }
}

/// The metrics for a unit profile, the `sequence` config and the theme's geometry variables
/// (none in cells: text draws every symbol as a box, without a glyph band or neo extras).
pub fn sequence_metrics(units: &UnitProfile, cfg: &SequenceConfig, theme: &Theme) -> Metrics {
    if units.grid.is_none() {
        return sequence_metrics_px(cfg, theme);
    }
    // A text-form box is its label plus a border and a space on each side: `wrapPadding` 2
    // across, `actorPadY` 1 down. Symbols are drawn as boxes in text, so they need no extra room.
    let len = |v: Option<f64>, d: f64, min: f64, horizontal: bool| {
        v.map_or(d, |v| from_px(units, v, horizontal, min))
    };
    let xy = |v: Option<f64>, d: Xy| Xy {
        x: len(v, d.x, d.x, true),
        y: len(v, d.y, d.y, false),
    };
    // A box fits its label (mermaid-ascii's look); v12's 150 px would be 19 cells.
    let width = len(cfg.width, 5.0, 5.0, true);
    Metrics {
        actor_margin: len(cfg.actor_margin, 6.0, 2.0, true),
        width,
        height: len(cfg.height, 3.0, 3.0, false),
        box_margin: xy(cfg.box_margin, Xy { x: 1.0, y: 1.0 }),
        box_text_margin: xy(cfg.box_text_margin, Xy { x: 1.0, y: 0.0 }),
        note_margin: xy(cfg.note_margin, Xy { x: 2.0, y: 1.0 }),
        activation_width: len(cfg.activation_width, 2.0, 2.0, true),
        wrap_padding: len(cfg.wrap_padding, 2.0, 2.0, true),
        label_box_width: len(cfg.label_box_width, 6.0, 4.0, true),
        label_box_height: len(cfg.label_box_height, 1.0, 1.0, false),
        diagram_margin_x: len(cfg.diagram_margin_x, 0.0, 0.0, true),
        diagram_margin_y: len(cfg.diagram_margin_y, 0.0, 0.0, false),
        bottom_margin_adj: len(cfg.bottom_margin_adj, 0.0, 0.0, false),
        message_lead: 1.0,
        message_lead_lines: 0.0,
        message_rise: 1.0,
        self_loop_reach: 3.0,
        self_loop_drop: 1.0,
        self_loop_square_drop: 1.0,
        self_loop_advance: 2.0,
        self_loop_reserve: 0.0,
        self_loop_rise: 1.0,
        lifeline_half: 1.0,
        arrow_gap: 0.0,
        central_offset: 1.0,
        central_bidi_offset: 1.0,
        activation_lead: 0.0,
        activation_min: 1.0,
        activation_short_lead: 0.0,
        activation_short_tail: 1.0,
        activation_rise: 1.0,
        create_gap: 0.0,
        symbol_width: 0.0,
        database_text_margins: 0.0,
        figure_label_height: 0.0,
        number_radius: 0.0,
        number_baseline: 0.0,
        number_font_sizes: [1.0, 1.0, 1.0],
        number_label_gap: 0.0,
        number_shift: 0.0,
        number_self_shift: 0.0,
        number_central_shift: 0.0,
        number_central_from_shift: 0.0,
        number_central_reverse_shift: 0.0,
        central_radius: 0.0,
        central_number_offset: 0.0,
        actor_pad_y: 1.0,
        title_band: 2.0,
        box_label_margins: 2.0,
        frame_label_slack: 4.0,
        frame_margin_x: 2.0,
        stack_offset: 0.0,
        figure_radius: 0.0,
        glyph_label_gap: 0.0,
        label_lifeline_gap: 0.0,
        glyph_band: 0.0,
        message_end_gap: 0.0,
        label_box_extra: 0.0,
        footer_padding: 0.0,
        wrap_width: width.max(19.0),
        cells: true,
    }
}

/// The px metrics (SVG output).
fn sequence_metrics_px(cfg: &SequenceConfig, theme: &Theme) -> Metrics {
    let len = |v: Option<f64>, d: f64, min: f64| v.map_or(d, |v| v.max(min));
    let xy = |v: Option<f64>, d: f64| Xy {
        x: len(v, d, 0.0),
        y: len(v, d, 0.0),
    };
    let width = len(cfg.width, 150.0, 0.0);
    Metrics {
        actor_margin: len(cfg.actor_margin, 50.0, 0.0),
        width,
        height: len(cfg.height, 65.0, 0.0),
        box_margin: xy(cfg.box_margin, 10.0),
        box_text_margin: xy(cfg.box_text_margin, 5.0),
        note_margin: xy(cfg.note_margin, 10.0),
        activation_width: len(cfg.activation_width, 10.0, 1.0),
        wrap_padding: len(cfg.wrap_padding, 10.0, 0.0),
        label_box_width: len(cfg.label_box_width, 50.0, 0.0),
        label_box_height: len(cfg.label_box_height, 20.0, 0.0),
        diagram_margin_x: len(cfg.diagram_margin_x, 50.0, 0.0),
        diagram_margin_y: len(cfg.diagram_margin_y, 10.0, 0.0),
        bottom_margin_adj: len(cfg.bottom_margin_adj, 1.0, 0.0),
        message_lead: 10.0,
        message_lead_lines: 1.0,
        message_rise: 10.0,
        self_loop_reach: 60.0,
        self_loop_drop: 20.0,
        self_loop_square_drop: 25.0,
        self_loop_advance: 30.0,
        self_loop_reserve: 30.0,
        self_loop_rise: 10.0,
        lifeline_half: 1.0,
        arrow_gap: 3.0,
        central_offset: 4.0,
        central_bidi_offset: 6.0,
        activation_lead: 2.0,
        activation_min: 18.0,
        activation_short_lead: 6.0,
        activation_short_tail: 12.0,
        activation_rise: 10.0,
        create_gap: 3.0,
        symbol_width: 36.0,
        database_text_margins: 2.0,
        figure_label_height: 65.0,
        number_radius: 12.0,
        number_baseline: 4.0,
        number_font_sizes: [12.0, 9.0, 7.0],
        number_label_gap: 2.0,
        number_shift: 6.0,
        number_self_shift: 10.0,
        number_central_shift: 5.0,
        number_central_from_shift: 7.5,
        number_central_reverse_shift: 15.0,
        central_radius: 5.0,
        central_number_offset: 16.5,
        actor_pad_y: 0.0,
        title_band: 40.0,
        box_label_margins: 8.0,
        frame_label_slack: 0.0,
        frame_margin_x: 0.0,
        stack_offset: 6.0,
        figure_radius: 22.0,
        glyph_label_gap: 6.0,
        label_lifeline_gap: 6.0,
        glyph_band: theme_length(theme, "actorGlyphBand"),
        message_end_gap: theme_length(theme, "messageEndGap"),
        label_box_extra: theme_length(theme, "labelBoxExtraHeight"),
        footer_padding: theme_length(theme, "actorFooterPadding"),
        wrap_width: width,
        cells: false,
    }
}

// ---- arrows ------------------------------------------------------------------------------

/// The heads each arrow draws: (start, end). A start head is turned back along the line.
pub fn arrow_heads(arrow: &str) -> (Option<&'static str>, Option<&'static str>) {
    match arrow {
        "solid" | "dotted" => (None, Some("arrow")),
        "solid_cross" | "dotted_cross" => (None, Some("cross")),
        "solid_point" | "dotted_point" => (None, Some("open")),
        "bidirectional_solid" | "bidirectional_dotted" => (Some("arrow"), Some("arrow")),
        "solid_top" | "solid_top_dotted" => (None, Some("solidTop")),
        "solid_bottom" | "solid_bottom_dotted" => (None, Some("solidBottom")),
        "stick_top" | "stick_top_dotted" => (None, Some("stickTop")),
        "stick_bottom" | "stick_bottom_dotted" => (None, Some("stickBottom")),
        "solid_arrow_top_reverse" | "solid_arrow_top_reverse_dotted" => (Some("solidBottom"), None),
        "solid_arrow_bottom_reverse" | "solid_arrow_bottom_reverse_dotted" => {
            (Some("solidTop"), None)
        }
        "stick_arrow_top_reverse" | "stick_arrow_top_reverse_dotted" => (Some("stickBottom"), None),
        "stick_arrow_bottom_reverse" | "stick_arrow_bottom_reverse_dotted" => {
            (Some("stickTop"), None)
        }
        _ => (None, None),
    }
}

fn is_stick(h: &str) -> bool {
    h == "stickTop" || h == "stickBottom"
}

/// The end needs no room for a head: no end head, or a stick one.
fn no_head_gap(arrow: &str) -> bool {
    arrow_heads(arrow).1.is_none_or(is_stick)
}

/// A head at the start as well, other than a stick one.
fn start_gap(arrow: &str) -> bool {
    arrow_heads(arrow).0.is_some_and(|h| !is_stick(h))
}

fn bidirectional(arrow: &str) -> bool {
    let (s, e) = arrow_heads(arrow);
    s.is_some() && e.is_some()
}

/// Arrows whose head is drawn at the start (`…_reverse…`).
pub fn reverse_arrow(arrow: &str) -> bool {
    let (s, e) = arrow_heads(arrow);
    s.is_some() && e.is_none()
}

// ---- env ---------------------------------------------------------------------------------

/// The fonts labels are measured and drawn in.
#[derive(Debug, Clone, PartialEq)]
pub struct Fonts {
    /// Participant labels.
    pub actor: Font,
    /// Messages, fragments and boxes.
    pub message: Font,
    /// Notes.
    pub note: Font,
    /// The title.
    pub title: Font,
}

/// A configured font weight as upstream keeps it: `bold` and `bolder` are 700, a positive
/// number is itself, anything else is normal (400).
pub fn weight_of(value: Option<&str>) -> f64 {
    match value {
        Some("bold" | "bolder") => 700.0,
        Some(v) => {
            let n = jsnum::parse_number(v);
            if n.is_finite() && n > 0.0 { n } else { 400.0 }
        }
        None => 400.0,
    }
}

/// The fonts of each label kind; a family the style check refuses falls back to the theme's,
/// with a warning when `warnings` is given.
pub fn fonts_of(
    cfg: &SequenceConfig,
    theme: &Theme,
    mut warnings: Option<&mut Vec<Diagnostic>>,
) -> Fonts {
    let family = theme.value("fontFamily");
    let size = theme.number("fontSize");
    // A set root `fontSize` comes before the theme's for actor, message and note text, as
    // v12's `setConf` copied it; the title keeps the theme's (D620).
    let text = cfg
        .root_font_size
        .as_deref()
        .and_then(|v| font_size_px(v, size))
        .filter(|&p| p > 0.0)
        .unwrap_or(size);
    let mut font = |key: &str, f: &Option<String>, s: &Option<String>, w: &Option<String>| {
        let mut safe = None;
        if let Some(f) = f
            && !naiad_core::preprocess::js_trim(f).is_empty()
        {
            let checked = check_style(&[format!("font-family:{f}")], &mut Vec::new());
            safe = checked.text.str("font-family").map(str::to_owned);
            if safe.is_none()
                && let Some(ws) = warnings.as_deref_mut()
            {
                ws.push(Diagnostic::warning(
                    "STYLE_VALUE_DROPPED",
                    format!(
                        "Dropped sequence.{key} {}: it is not a font family Mermaid allows",
                        jsnum::json_string(f)
                    ),
                    Range::default(),
                ));
            }
        }
        let px = s.as_deref().and_then(|s| font_size_px(s, size));
        Font {
            family: safe.unwrap_or_else(|| family.clone()),
            size: px.filter(|&p| p > 0.0).unwrap_or(text),
            // The measurer only asks whether the weight is bold (600 or more).
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            weight: weight_of(w.as_deref()).min(f64::from(u16::MAX)) as u16,
        }
    };
    let actor = font(
        "actorFontFamily",
        &cfg.actor_font_family,
        &cfg.actor_font_size,
        &cfg.actor_font_weight,
    );
    let message = font(
        "messageFontFamily",
        &cfg.message_font_family,
        &cfg.message_font_size,
        &cfg.message_font_weight,
    );
    let note = font(
        "noteFontFamily",
        &cfg.note_font_family,
        &cfg.note_font_size,
        &cfg.note_font_weight,
    );
    Fonts {
        actor,
        message,
        note,
        title: Font {
            family,
            size,
            weight: 400,
        },
    }
}

fn or_keep(v: Option<f64>, current: f64) -> f64 {
    match v {
        Some(v) if v != 0.0 && !v.is_nan() => v,
        _ => current,
    }
}

/// Each statement, depth first, in source order.
pub fn walk<'a>(statements: &'a [Statement], visit: &mut impl FnMut(&'a Statement)) {
    for s in statements {
        visit(s);
        match s {
            Statement::Fragment { sections, .. } => {
                for section in sections {
                    walk(&section.statements, visit);
                }
            }
            Statement::Rect { statements, .. } => walk(statements, visit),
            _ => {}
        }
    }
}

/// v12's message numbers, by message AST id.
fn sequence_numbers(statements: &[Statement], cfg: &SequenceConfig) -> HashMap<String, f64> {
    let mut out = HashMap::new();
    let mut index = 1.0;
    let mut step = 1.0;
    let mut shown = cfg.show_sequence_numbers;
    walk(statements, &mut |s| match s {
        Statement::Autonumber {
            start,
            step: st,
            visible,
            ..
        } => {
            index = or_keep(*start, index);
            step = or_keep(st.or(start.map(|_| 1.0)), step);
            shown = *visible || cfg.show_sequence_numbers;
        }
        Statement::Message(m) => {
            if shown {
                out.insert(m.ast.clone(), index);
            }
            index = jsnum::round((index + step) * 100.0) / 100.0;
        }
        _ => {}
    });
    out
}

struct Column<'a> {
    p: &'a Participant,
    label: LabelBox,
    width: f64,
    height: f64,
    margin: f64,
    x: f64,
    top: f64,
    visible: bool,
    stopy: Option<f64>,
}

struct Env<'a> {
    /// Shared, so each row step can hold it while it changes the rest of the layout.
    m: Rc<Metrics>,
    fonts: Fonts,
    cfg: &'a SequenceConfig,
    auto_wrap: bool,
    mirror: bool,
    right_angles: bool,
    numbers: HashMap<String, f64>,
    order: Vec<&'a str>,
    index: HashMap<&'a str, usize>,
    measurer: &'a dyn Measurer,
    inline: &'a Inline,
    /// The render's `markdownAlwaysOn`.
    markdown_always_on: bool,
    /// `SEQUENCE_MATH` was given in this round.
    math_shown: Cell<bool>,
    columns: Vec<Column<'a>>,
    /// The round's warnings, the labels' inline span warnings among them as given.
    warnings: RefCell<Vec<Diagnostic>>,
}

impl<'a> Env<'a> {
    fn measure(&self, text: &str, font: &Font, max: f64) -> LabelBox {
        self.measure_with(text, font, max, false, None)
    }

    /// The label handler (#1368): markdown only in a quoted markdown string, or in every label
    /// with `markdownAlwaysOn`; a written `\n` breaks the line, as `<br>` does. A plain label
    /// with an emphasis pair gives the render its one `MARKDOWN_NOT_READ`. `frame` puts the
    /// read text in its frame (a sequence number, a fragment title's brackets).
    fn measure_with(
        &self,
        text: &str,
        font: &Font,
        max: f64,
        keep_words: bool,
        frame: Option<&dyn Fn(&str) -> String>,
    ) -> LabelBox {
        let source = read_label(text, false, self.markdown_always_on, self.inline);
        let framed;
        let read = match frame {
            Some(f) => {
                framed = f(&source.text);
                framed.as_str()
            }
            None => source.text.as_str(),
        };
        let label = layout_label_with(
            read,
            font,
            if max > 0.0 { max } else { 1.0 },
            self.measurer,
            LabelOptions {
                inline: Some(self.inline),
                markup: source.markup,
                keep_words,
                ..LabelOptions::default()
            },
        );
        let mut warnings = self.warnings.borrow_mut();
        warnings.extend(self.inline.take());
        if !self.math_shown.get() && shows_math(&label) && self.inline.not_rendered("math") {
            self.math_shown.set(true);
            warnings.push(Diagnostic::warning(
                SEQUENCE_MATH,
                "SEQUENCE_MATH is deprecated and goes in the next alpha: read MATH_NOT_RENDERED (or ASCII_DROPPED in text output). Math ($$…$$) is shown as written.",
                    Range::default(),
            ));
        }
        drop(warnings);
        label
    }

    /// A message's sequence number, which in cells goes in front of its read text, as
    /// `1. text` (upstream's `messageFrame`).
    fn message_number(&self, s: &MessageStmt) -> Option<f64> {
        if self.m.cells {
            self.numbers.get(&s.ast).copied()
        } else {
            None
        }
    }

    /// A message's label measured with its number in front, as [`Env::message_number`].
    fn measure_message(&self, s: &MessageStmt, font: &Font, max: f64, keep: bool) -> LabelBox {
        match self.message_number(s) {
            None => self.measure_with(&s.text, font, max, keep, None),
            Some(n) => {
                let frame = |text: &str| {
                    if text.is_empty() {
                        format!("{}.", jsnum::to_string(n))
                    } else {
                        format!("{}. {text}", jsnum::to_string(n))
                    }
                };
                self.measure_with(&s.text, font, max, keep, Some(&frame))
            }
        }
    }

    fn col(&self, id: &str) -> Option<usize> {
        self.index.get(id).copied()
    }

    fn neighbour(&self, id: &str, step: isize) -> Option<&'a str> {
        let i = *self.index.get(id)? as isize + step;
        if i < 0 {
            return None;
        }
        self.order.get(i as usize).copied()
    }

    fn prev_of(&self, id: &str) -> Option<&'a str> {
        self.neighbour(id, -1)
    }

    fn next_of(&self, id: &str) -> Option<&'a str> {
        self.neighbour(id, 1)
    }

    fn center(&self, c: usize) -> f64 {
        let c = &self.columns[c];
        c.x + self.m.half(c.width)
    }

    fn align_x(&self, align: Option<&str>, span: (f64, f64), w: f64, pad: f64) -> f64 {
        let (lo, hi) = span;
        match align {
            Some("left") => lo + pad,
            Some("right") => hi - pad - w,
            _ => lo + self.m.half(hi - lo - w),
        }
    }
}

// ---- results -----------------------------------------------------------------------------

/// A laid-out label.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct Placed {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub text: LabelBox,
}

fn placed(text: &LabelBox, x: f64, y: f64) -> Placed {
    Placed {
        x,
        y,
        width: text.width,
        height: text.height,
        text: text.clone(),
    }
}

/// A rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[allow(missing_docs)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The glyph band a symbol stands on.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Band {
    pub height: f64,
    pub top: f64,
    pub bottom: f64,
}

/// A participant's lifeline.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Lifeline {
    pub x: f64,
    pub y1: f64,
    pub y2: f64,
}

/// A laid-out participant.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct ParticipantLayout {
    pub id: String,
    pub ast: String,
    pub kind: String,
    pub label: LabelBox,
    pub x: f64,
    pub width: f64,
    pub height: f64,
    pub label_y: f64,
    pub bottom_label_y: Option<f64>,
    pub band: Option<Band>,
    pub stack_inset: Option<f64>,
    pub top: f64,
    pub bottom: Option<f64>,
    pub lifeline: Lifeline,
    pub created: bool,
    pub destroyed: bool,
}

/// A laid-out `box`.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct BoxLayout {
    pub ast: String,
    pub color: Option<String>,
    pub participants: Vec<String>,
    pub rect: Rect,
    pub label: Option<Placed>,
}

/// A self message's loop.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct SelfLoop {
    pub right: f64,
    pub bottom: f64,
}

/// A laid-out message.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct MessageLayout {
    pub ast: String,
    pub from: String,
    pub to: String,
    pub arrow: &'static str,
    pub y: f64,
    pub start_x: f64,
    pub stop_x: f64,
    pub label: Option<Placed>,
    pub self_loop: Option<SelfLoop>,
    /// The sequence number and its x.
    pub number: Option<(f64, f64)>,
    pub central: Option<&'static str>,
}

/// An activation bar.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct ActivationLayout {
    pub participant: String,
    pub ast: Option<String>,
    pub message: Option<String>,
    pub rect: Rect,
    pub depth: usize,
}

/// A laid-out note.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct NoteLayout {
    pub ast: String,
    pub placement: &'static str,
    pub participants: Vec<String>,
    pub rect: Rect,
    pub label: Placed,
}

/// A fragment's keyword tab.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct Tab {
    pub rect: Rect,
    pub text: LabelBox,
}

/// A divider between a fragment's sections.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct SectionLayout {
    pub ast: Option<String>,
    pub y: f64,
    pub label: Option<Placed>,
}

/// A laid-out fragment.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct FragmentLayout {
    pub ast: String,
    pub kind: &'static str,
    pub depth: usize,
    pub rect: Rect,
    pub tab: Tab,
    pub title: Option<Placed>,
    pub sections: Vec<SectionLayout>,
}

/// A laid-out `rect`.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct RectLayout {
    pub ast: String,
    pub color: String,
    pub depth: usize,
    pub rect: Rect,
}

/// A laid-out sequence diagram.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct SequenceLayout {
    pub participants: Vec<ParticipantLayout>,
    pub boxes: Vec<BoxLayout>,
    pub messages: Vec<MessageLayout>,
    pub activations: Vec<ActivationLayout>,
    pub notes: Vec<NoteLayout>,
    pub fragments: Vec<FragmentLayout>,
    pub rects: Vec<RectLayout>,
    pub title: Option<Placed>,
    pub bounds: Rect,
}

// ---- bounds ------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default)]
struct Extent {
    startx: Option<f64>,
    starty: Option<f64>,
    stopx: Option<f64>,
    stopy: Option<f64>,
}

fn lower(a: Option<f64>, b: f64) -> Option<f64> {
    Some(a.map_or(b, |a| a.min(b)))
}

fn upper(a: Option<f64>, b: f64) -> Option<f64> {
    Some(a.map_or(b, |a| a.max(b)))
}

impl Extent {
    fn grow(&mut self, sx: f64, sy: f64, ex: f64, ey: f64) {
        self.startx = lower(self.startx, sx);
        self.starty = lower(self.starty, sy);
        self.stopx = upper(self.stopx, ex);
        self.stopy = upper(self.stopy, ey);
    }
}

struct Bounds {
    margin: Xy,
    data: Extent,
    frames: Vec<Extent>,
    y: f64,
}

impl Bounds {
    fn insert(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) {
        let (sx, ex) = (x1.min(x2), x1.max(x2));
        let (sy, ey) = (y1.min(y2), y1.max(y2));
        self.data.grow(sx, sy, ex, ey);
        let count = self.frames.len();
        for (i, frame) in self.frames.iter_mut().enumerate() {
            let nx = (count - i) as f64 * self.margin.x;
            let ny = (count - i) as f64 * self.margin.y;
            frame.grow(sx - nx, sy - ny, ex + nx, ey + ny);
            self.data.grow(sx - nx, sy - ny, ex + nx, ey + ny);
        }
    }

    fn bump(&mut self, dy: f64) {
        self.y += dy;
        self.data.stopy = upper(self.data.stopy, self.y);
    }

    fn open(&mut self) {
        self.frames.push(Extent {
            starty: Some(self.y),
            ..Extent::default()
        });
    }

    fn close(&mut self) -> Extent {
        self.frames.pop().unwrap_or_default()
    }
}

// ---- columns -----------------------------------------------------------------------------

fn measure_columns<'a>(model: &'a SequenceModel, env: &mut Env<'a>) {
    let m = &env.m;
    let mut row_height = m.height;
    let mut columns = Vec::new();
    for p in &model.participants {
        let wrap = p.wrap.unwrap_or(env.auto_wrap);
        let max = if wrap {
            m.wrap_width - 2.0 * m.wrap_padding
        } else {
            f64::INFINITY
        };
        let label = env.measure(&p.label, &env.fonts.actor, max);
        let width = m.width.max(label.width + 2.0 * m.wrap_padding);
        let stack = if m.glyph_band > 0.0 {
            m.glyph_band + m.glyph_label_gap + label.height + m.label_lifeline_gap
        } else {
            0.0
        };
        let height = m.height.max(label.height + 2.0 * m.actor_pad_y).max(stack);
        row_height = row_height.max(height);
        columns.push(Column {
            p,
            label,
            width,
            height,
            margin: m.actor_margin,
            x: 0.0,
            top: 0.0,
            visible: true,
            stopy: None,
        });
    }
    for c in &mut columns {
        c.height = row_height;
    }
    if env.cfg.hide_unused_participants {
        let mut used: HashSet<&str> = HashSet::new();
        walk(&model.statements, &mut |s| match s {
            Statement::Message(m) => {
                used.insert(&m.from);
                used.insert(&m.to);
            }
            Statement::Note(n) => used.extend(n.participants.iter().map(String::as_str)),
            Statement::Activation { participant, .. } => {
                used.insert(participant);
            }
            _ => {}
        });
        for c in &mut columns {
            c.visible = used.contains(c.p.id.as_str());
        }
    }
    env.columns = columns;
}

/// The gaps a note widens, `w` being its text and padding.
fn note_gaps<'a>(env: &Env<'a>, note: &NoteStmt, w: f64) -> Vec<(Option<&'a str>, f64)> {
    let from = note.participants[0].as_str();
    let to = note.participants.get(1).map_or(from, String::as_str);
    let prev = env.prev_of(to);
    let next = env.next_of(to);
    let own = env.order.iter().copied().find(|o| *o == from);
    match note.placement {
        "right" => {
            if next.is_none() {
                vec![]
            } else {
                vec![(own, w)]
            }
        }
        "left" => {
            if prev.is_none() {
                vec![]
            } else {
                vec![(prev, w)]
            }
        }
        _ if env.m.cells && from != to => {
            // In cells a note over two neighbours fits its text between their lifelines and an
            // actorMargin past each (the geometry grows one over more columns about its middle).
            let (left, right) = if env.index.get(from).copied().unwrap_or(0)
                <= env.index.get(to).copied().unwrap_or(0)
            {
                (from, to)
            } else {
                (to, from)
            };
            if env.next_of(left) == Some(right) {
                vec![(
                    env.order.iter().copied().find(|o| *o == left),
                    w - 2.0 * env.m.actor_margin,
                )]
            } else {
                vec![]
            }
        }
        _ => {
            if next.is_none() {
                vec![(prev, env.m.half(w))]
            } else {
                vec![(prev, env.m.half(w)), (own, env.m.half(w))]
            }
        }
    }
}

fn gaps_widened<'a>(env: &Env<'a>, s: &Statement) -> Vec<(Option<&'a str>, f64)> {
    let (from, to, wrap) = match s {
        Statement::Message(m) => (m.from.as_str(), m.to.as_str(), m.wrap),
        Statement::Note(n) => {
            let from = n.participants[0].as_str();
            (
                from,
                n.participants.get(1).map_or(from, String::as_str),
                n.wrap,
            )
        }
        _ => return vec![],
    };
    if env.col(from).is_none() || env.col(to).is_none() {
        return vec![];
    }
    let m = &env.m;
    let wrap = wrap.unwrap_or(env.auto_wrap);
    let max = if wrap {
        m.wrap_width - 2.0 * m.wrap_padding
    } else {
        f64::INFINITY
    };
    let w = match s {
        Statement::Message(msg) => env.measure_message(msg, &env.fonts.message, max, false),
        Statement::Note(n) => env.measure(&n.text, &env.fonts.note, max),
        _ => return vec![],
    }
    .width
        + 2.0 * m.wrap_padding;
    if let Statement::Note(n) = s {
        return note_gaps(env, n, w);
    }
    let own = |id: &str| env.order.iter().copied().find(|o| *o == id);
    if env.next_of(to) == Some(from) {
        return vec![(own(to), w)];
    }
    if env.prev_of(to) == Some(from) {
        return vec![(own(from), w)];
    }
    if from == to {
        // Half of it in px, where the label is centred on the lifeline; all of it in cells,
        // where it starts right of the lifeline so as not to cut it.
        return vec![(own(from), if m.cells { w } else { m.half(w) })];
    }
    vec![]
}

fn actor_margins(model: &SequenceModel, env: &mut Env<'_>) {
    let mut widths: HashMap<&str, f64> = HashMap::new();
    let e = &*env;
    walk(&model.statements, &mut |s| {
        for (id, w) in gaps_widened(e, s) {
            let Some(id) = id else { continue };
            let entry = widths.entry(id).or_insert(w);
            *entry = entry.max(w);
        }
    });
    let widths: Vec<(String, f64)> = widths.into_iter().map(|(i, w)| (i.to_owned(), w)).collect();
    for (id, w) in widths {
        let Some(c) = env.col(&id) else { continue };
        let next = env.next_of(&id).and_then(|n| env.col(n));
        let m = &env.m;
        let need = w + m.actor_margin
            - m.half(env.columns[c].width)
            - next.map_or(0.0, |n| m.half(env.columns[n].width));
        env.columns[c].margin = need.max(m.actor_margin);
    }
}

fn shown_boxes<'b>(model: &'b SequenceModel, env: &Env<'_>) -> Vec<(usize, &'b SeqBox)> {
    model
        .boxes
        .iter()
        .enumerate()
        .filter(|(_, b)| {
            b.participants
                .iter()
                .any(|id| env.col(id).is_some_and(|c| env.columns[c].visible))
        })
        .collect()
}

struct BoxSizes {
    labels: HashMap<usize, LabelBox>,
    margins: HashMap<usize, f64>,
    label_height: f64,
}

fn box_sizes(model: &SequenceModel, env: &Env<'_>) -> BoxSizes {
    let m = &env.m;
    let mut labels = HashMap::new();
    let mut margins = HashMap::new();
    let mut label_height: f64 = 0.0;
    for (i, b) in shown_boxes(model, env) {
        let mut total = 0.0;
        for id in &b.participants {
            if let Some(c) = env.col(id) {
                total += env.columns[c].width + env.columns[c].margin;
            }
        }
        total += m.box_label_margins * m.box_margin.x - 2.0 * m.box_text_margin.x;
        let wrap = b.wrap.unwrap_or(env.auto_wrap);
        let max = if wrap {
            total - 2.0 * m.wrap_padding
        } else {
            f64::INFINITY
        };
        let text = env.measure(&b.label, &env.fonts.message, max);
        label_height = label_height.max(text.height);
        let min = total.max(text.width + 2.0 * m.wrap_padding + m.frame_label_slack);
        margins.insert(i, m.box_text_margin.x + 0.0f64.max(m.half(min - total)));
        labels.insert(i, text);
    }
    BoxSizes {
        labels,
        margins,
        label_height,
    }
}

struct PlacedBox {
    index: usize,
    x: f64,
    width: f64,
}

/// Places the visible columns left to right, boxes around their members, at the current row.
/// `grow` widens boxes (by model index) on the left and right (cells only).
fn place_columns(
    env: &mut Env<'_>,
    sizes: &BoxSizes,
    b: &mut Bounds,
    grow: &HashMap<usize, (f64, f64)>,
) -> Vec<PlacedBox> {
    let mut out: Vec<PlacedBox> = Vec::new();
    let margin = |i: usize| sizes.margins.get(&i).copied().unwrap_or(0.0);
    let left_of = |i: usize| margin(i) + grow.get(&i).map_or(0.0, |g| g.0);
    let right_of = |i: usize| margin(i) + grow.get(&i).map_or(0.0, |g| g.1);
    let mut prev_width = 0.0;
    let mut prev_margin = 0.0;
    let mut prev_box: Option<usize> = None;
    for ci in 0..env.columns.len() {
        if !env.columns[ci].visible {
            continue;
        }
        let index = env.columns[ci].p.r#box;
        let g = index.and_then(|i| out.iter().position(|g| g.index == i));
        if let Some(pb) = prev_box
            && Some(pb) != g
        {
            prev_margin += env.m.box_margin.x + right_of(out[pb].index);
        }
        let g = match (index, g) {
            (Some(i), None) => {
                out.push(PlacedBox {
                    index: i,
                    x: prev_width + prev_margin,
                    width: 0.0,
                });
                prev_margin += left_of(i);
                Some(out.len() - 1)
            }
            (_, Some(g)) => {
                if Some(g) != prev_box {
                    prev_margin += left_of(out[g].index);
                }
                Some(g)
            }
            (None, None) => None,
        };
        let c = &mut env.columns[ci];
        if c.p.created_by.is_some() {
            prev_margin += env.m.half(c.width);
        }
        c.x = prev_width + prev_margin;
        c.top = b.y;
        let (x, w, h) = (c.x, c.width, c.height);
        b.insert(x, 0.0, x + w, h);
        prev_width += w + prev_margin;
        if let Some(g) = g {
            out[g].width = prev_width + right_of(out[g].index) - out[g].x;
        }
        prev_margin = env.columns[ci].margin;
        prev_box = g;
    }
    out
}

fn column_span(env: &Env<'_>) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for c in &env.columns {
        if !c.visible {
            continue;
        }
        lo = lo.min(c.x);
        hi = hi.max(c.x + c.width);
    }
    if lo == f64::INFINITY {
        (0.0, env.m.label_box_width)
    } else {
        (lo, hi)
    }
}

// ---- geometry (the first pass) -------------------------------------------------------------

#[derive(Debug, Clone)]
struct MessageGeom {
    startx: f64,
    stopx: f64,
    width: f64,
    from_bounds: f64,
    to_bounds: f64,
    label: LabelBox,
    /// A px label wrapped inside its span whose whole words may reach past it (D724).
    inside: bool,
}

#[derive(Debug, Clone)]
struct NoteGeom {
    startx: f64,
    width: f64,
    label: LabelBox,
}

#[derive(Debug, Clone, Copy)]
struct Reach {
    from: f64,
    to: f64,
    width: f64,
}

struct Bar {
    /// Smallest `startx` and largest `stopx` of this bar and the ones below it.
    lo: f64,
    hi: f64,
}

#[derive(Default)]
struct Geometry {
    messages: HashMap<String, MessageGeom>,
    notes: HashMap<String, NoteGeom>,
    reach: HashMap<String, Reach>,
}

fn bar_x(env: &Env<'_>, c: usize, depth: usize) -> f64 {
    env.center(c) + env.m.half((depth as f64 - 1.0) * env.m.activation_width)
}

/// The widest border-free label width inside `[lo, hi]` clear of every box border in
/// `between` (cells only, #1427): each border and end lifeline keeps a cell clear on both
/// sides.
fn clear_room(lo: f64, hi: f64, startx: f64, stopx: f64, between: &[f64]) -> f64 {
    let left = (lo + 2.0).max(startx.min(stopx));
    let right = (hi - 1.0).min(startx.max(stopx));
    let mut cur = left;
    let mut room: f64 = 0.0;
    for &b in between {
        room = room.max((b - 1.0).min(right) - cur);
        cur = left.max(b + 2.0);
    }
    room.max(right - cur)
}

struct XPass<'e, 'a> {
    env: &'e Env<'a>,
    /// Box border columns (cells only), which wrapped message labels keep clear of (#1427).
    borders: &'e [f64],
    g: Geometry,
    open: HashMap<String, Vec<Bar>>,
    stack: Vec<String>,
}

impl XPass<'_, '_> {
    fn visit(&mut self, list: &[Statement]) {
        for s in list {
            match s {
                Statement::Fragment { ast, sections, .. } => {
                    self.g.reach.insert(
                        ast.clone(),
                        Reach {
                            from: f64::INFINITY,
                            to: f64::NEG_INFINITY,
                            width: 0.0,
                        },
                    );
                    self.stack.push(ast.clone());
                    for section in sections {
                        self.visit(&section.statements);
                    }
                    self.stack.pop();
                }
                Statement::Rect { statements, .. } => self.visit(statements),
                Statement::Activation {
                    participant,
                    active,
                    ..
                } => {
                    if *active {
                        self.activate(participant);
                    } else {
                        self.deactivate(participant);
                    }
                }
                Statement::Note(n) => self.note(n),
                Statement::Message(m) => self.message(m),
                Statement::Autonumber { .. } => {}
            }
        }
    }

    fn activate(&mut self, actor: &str) {
        let Some(c) = self.env.col(actor) else { return };
        let depth = self.open.get(actor).map_or(0, Vec::len);
        let x = bar_x(self.env, c, depth);
        let stopx = x + self.env.m.activation_width;
        let (lo, hi) = self
            .open
            .get(actor)
            .and_then(|v| v.last())
            .map_or((x, stopx), |b| (b.lo.min(x), b.hi.max(stopx)));
        self.open
            .entry(actor.into())
            .or_default()
            .push(Bar { lo, hi });
    }

    fn deactivate(&mut self, actor: &str) {
        if let Some(v) = self.open.get_mut(actor) {
            v.pop();
        }
    }

    fn bar_bounds(&self, c: usize) -> (f64, f64) {
        let center = self.env.center(c);
        let mut left = center - self.env.m.lifeline_half;
        let mut right = center + self.env.m.lifeline_half;
        let id = &self.env.columns[c].p.id;
        if let Some(a) = self.open.get(id).and_then(|v| v.last()) {
            left = left.min(a.lo);
            right = right.max(a.hi);
        }
        (left, right)
    }

    fn message(&mut self, s: &MessageStmt) {
        let env = self.env;
        let (Some(from), Some(to)) = (env.col(&s.from), env.col(&s.to)) else {
            return;
        };
        let g = self.message_x(s, from, to);
        let m = &env.m;
        let (fx, fw, tx) = (
            env.columns[from].x,
            env.columns[from].width,
            env.columns[to].x,
        );
        for ast in &self.stack {
            let r = self.g.reach.get_mut(ast).expect("open fragment");
            if g.startx == g.stopx {
                r.from = (fx - m.half(g.width)).min(fx - m.half(fw)).min(r.from);
                r.to = (tx + m.half(g.width)).max(tx + m.half(fw)).max(r.to);
                r.width = r.width.max((r.to - r.from).abs()) - m.label_box_width;
            } else {
                r.from = g.startx.min(r.from);
                r.to = g.stopx.max(r.to);
                r.width = r.width.max(g.width) - m.label_box_width;
            }
        }
        self.g.messages.insert(s.ast.clone(), g);
        match s.activation {
            Some("activate") => self.activate(&s.to),
            Some(_) => self.deactivate(&s.from),
            None => {}
        }
    }

    fn message_x(&self, s: &MessageStmt, from: usize, to: usize) -> MessageGeom {
        let env = self.env;
        let m = &env.m;
        let (from_left, from_right) = self.bar_bounds(from);
        let (to_left, to_right) = self.bar_bounds(to);
        let right = from_left <= to_left;
        let mut startx = if right { from_right } else { from_left };
        let mut stopx = if right { to_left } else { to_right };
        let toward = |v: f64| if right { -v } else { v };
        if s.arrow != "solid_open" {
            stopx += toward(m.message_end_gap);
        }
        if bidirectional(s.arrow) {
            startx -= toward(m.message_end_gap);
        }
        if matches!(s.central, Some("from" | "both")) {
            startx += m.central_offset;
            if bidirectional(s.arrow) && !right {
                startx -= m.central_bidi_offset;
            }
        }
        if s.from == s.to {
            stopx = startx;
        } else {
            let to_bar = (to_left - to_right).abs() > 2.0 * m.lifeline_half;
            let activates =
                s.activation == Some("activate") || matches!(s.central, Some("to" | "both"));
            if activates && !to_bar {
                stopx += toward(m.half(m.activation_width) - m.lifeline_half);
            }
            if !no_head_gap(s.arrow) {
                stopx += toward(m.arrow_gap);
            }
            if start_gap(s.arrow) {
                startx -= toward(m.arrow_gap);
            }
        }
        let span = (startx - stopx).abs();
        let wrap = s.wrap.unwrap_or(env.auto_wrap) && !s.text.is_empty();
        // A wrapped label between neighbouring columns stays inside the span, `wrapPadding`
        // clear of each lifeline (#1239, D724: v12 wraps at `span + 2·wrapPadding` and runs over
        // both). In cells every wrapped label does: written over a lifeline it would erase it. A
        // self message's label sits right of its lifeline; one across several columns keeps v12's
        // rule. In px a word wider than that room stays whole, so activation bars that eat the
        // span cannot break the label into a glyph per line; it then reaches past the room (D724).
        let inside = s.from != s.to && (m.cells || self.neighbours(from, to));
        let (max, keep) = self.message_wrap(from, to, (startx, stopx), wrap, inside);
        let label = env.measure_message(s, &env.fonts.message, max, keep);
        let all = [from_left, from_right, to_left, to_right];
        let own = if wrap {
            0.0
        } else {
            label.width + 2.0 * m.wrap_padding
        };
        MessageGeom {
            startx,
            stopx,
            width: own.max(span + 2.0 * m.wrap_padding).max(m.width),
            from_bounds: all.iter().copied().fold(f64::INFINITY, f64::min),
            to_bounds: all.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            label,
            inside: keep && !m.cells,
        }
    }

    /// Whether no shown column stands between columns `a` and `b`.
    fn neighbours(&self, a: usize, b: usize) -> bool {
        let env = self.env;
        let (i, j) = (a.min(b), a.max(b));
        !(i + 1..j).any(|k| env.columns.get(k).is_some_and(|c| c.visible))
    }

    /// Wrap width and whole-word mode for a message label, respecting box borders in cells
    /// (#1427).
    fn message_wrap(
        &self,
        from: usize,
        to: usize,
        (startx, stopx): (f64, f64),
        wrap: bool,
        inside: bool,
    ) -> (f64, bool) {
        let env = self.env;
        let m = &env.m;
        if !wrap {
            return (f64::INFINITY, false);
        }
        if m.cells && inside && !self.borders.is_empty() {
            let (a, b) = (env.center(from), env.center(to));
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            let mut between: Vec<f64> = self
                .borders
                .iter()
                .copied()
                .filter(|&c| c > lo && c < hi)
                .collect();
            between.sort_by(f64::total_cmp);
            if !between.is_empty() {
                return (clear_room(lo, hi, startx, stopx, &between).max(1.0), true);
            }
        }
        let span = (startx - stopx).abs();
        let max = if inside {
            (span - 2.0 * m.wrap_padding).max(1.0)
        } else {
            (span + 2.0 * m.wrap_padding).max(m.wrap_width)
        };
        (max, inside && !m.cells)
    }

    fn note(&mut self, s: &NoteStmt) {
        let env = self.env;
        let from = env.col(&s.participants[0]);
        let to = env.col(s.participants.get(1).unwrap_or(&s.participants[0]));
        let (Some(from), Some(to)) = (from, to) else {
            return;
        };
        let g = self.note_x(s, from, to);
        for ast in &self.stack {
            let r = self.g.reach.get_mut(ast).expect("open fragment");
            r.from = r.from.min(g.startx);
            r.to = r.to.max(g.startx + g.width);
            r.width = r.width.max((r.from - r.to).abs()) - env.m.label_box_width;
        }
        self.g.notes.insert(s.ast.clone(), g);
    }

    fn note_x(&self, s: &NoteStmt, from: usize, to: usize) -> NoteGeom {
        let env = self.env;
        let m = &env.m;
        let wrap = s.wrap.unwrap_or(env.auto_wrap) && !s.text.is_empty();
        let font = &env.fonts.note;
        let mut text = env.measure(
            &s.text,
            font,
            if wrap { m.wrap_width } else { f64::INFINITY },
        );
        let pad = 2.0 * m.note_margin.x;
        let (fc, tc) = (&env.columns[from], &env.columns[to]);
        let halves = m.half(fc.width) + m.half(tc.width);
        let (mut width, mut startx);
        if s.placement == "right" {
            width = if wrap {
                m.wrap_width.max(text.width)
            } else {
                halves.max(text.width + pad)
            };
            startx = fc.x + m.half(fc.width + m.actor_margin);
        } else if s.placement == "left" {
            width = if wrap {
                m.wrap_width.max(text.width + pad)
            } else {
                halves.max(text.width + pad)
            };
            startx = fc.x - width + m.half(fc.width - m.actor_margin);
        } else if from == to {
            let wide = (if wrap { m.wrap_width } else { m.width }).max(fc.width);
            text = env.measure(&s.text, font, if wrap { wide } else { f64::INFINITY });
            width = if wrap {
                wide
            } else {
                wide.max(text.width + pad)
            };
            startx = fc.x + m.half(fc.width - width);
        } else {
            let a = env.center(from);
            let z = env.center(to);
            width = (a - z).abs() + m.actor_margin;
            startx = a.min(z) - m.half(m.actor_margin);
            // In cells the text would run over the sides: the note grows to it, about its middle.
            if m.cells && text.width + pad > width {
                startx -= m.half(text.width + pad - width);
                width = text.width + pad;
            }
        }
        if wrap {
            text = env.measure(&s.text, font, width - 2.0 * m.wrap_padding);
        }
        NoteGeom {
            startx,
            width,
            label: text,
        }
    }
}

// ---- rows (the second pass) ------------------------------------------------------------------

/// Where the lifeline starts below the top of a column's symbol.
fn lifeline_offset(m: &Metrics, c: &Column<'_>) -> f64 {
    if m.glyph_band > 0.0 {
        return c.height;
    }
    if c.p.kind == "database" {
        return c.height + m.database_text_margins * m.box_text_margin.y;
    }
    c.height.max(m.glyph_lifeline(&c.p.kind))
}

const SYMBOL_KINDS: [&str; 4] = ["actor", "control", "entity", "database"];

fn tab_word(fragment: &str) -> &'static str {
    match fragment {
        "loop" => "loop",
        "alt" => "alt",
        "opt" => "opt",
        "par" | "par_over" => "par",
        "critical" => "critical",
        _ => "break",
    }
}

struct OpenBar {
    actor: String,
    startx: f64,
    stopx: f64,
    y: f64,
    depth: usize,
    ast: Option<String>,
    message: Option<String>,
    seq: usize,
}

struct Rows<'e, 'a> {
    env: &'e mut Env<'a>,
    geometry: Geometry,
    b: &'e mut Bounds,
    messages: Vec<MessageLayout>,
    notes: Vec<NoteLayout>,
    activations: Vec<ActivationLayout>,
    bar_starts: Vec<usize>,
    started: usize,
    fragments: Vec<Option<FragmentLayout>>,
    rects: Vec<Option<RectLayout>>,
    open: HashMap<String, Vec<OpenBar>>,
    created_by: HashMap<String, usize>,
    destroyed_by: HashMap<String, usize>,
    /// Box border columns (cells only): message labels are placed clear of them.
    borders: Vec<f64>,
}

/// `x`, or the nearest place to it where a `w` wide label keeps a cell clear of every border
/// column and of the `keep` columns (the message's own lifelines): inside the message's `span`
/// when one is free there, else past it, else inside the span over a border but clear of the
/// lifelines. Without borders (px, or cells with no boxes) it is `x`.
fn clear_of(borders: &[f64], x: f64, w: f64, span: (f64, f64), keep: &[f64]) -> f64 {
    let off = |at: f64| keep.iter().all(|&c| c < at - 1.0 || c > at + w);
    let clear = |at: f64| off(at) && borders.iter().all(|&c| c < at - 1.0 || c > at + w);
    if borders.is_empty() || clear(x) {
        return x;
    }
    let blocked = borders.iter().chain(keep).copied();
    let lo = blocked.clone().fold(f64::INFINITY, f64::min);
    let hi = blocked.fold(f64::NEG_INFINITY, f64::max);
    let reach = (span.1 - x)
        .max(x - span.0)
        .max(x - (lo - w - 1.0))
        .max(hi + 2.0 - x);
    let sorted = |cols: &mut dyn Iterator<Item = f64>| {
        let mut v: Vec<f64> = cols.filter(|c| !c.is_nan()).collect();
        v.sort_by(f64::total_cmp);
        v
    };
    let all = sorted(&mut borders.iter().chain(keep).copied());
    let lifelines = sorted(&mut keep.iter().copied());
    let tries: [(bool, &[f64], Test); 3] = [
        (true, &all, &clear),
        (false, &all, &clear),
        (true, &lifelines, &off),
    ];
    for (inside, cols, ok) in tries {
        let left = nearest_clear(cols, ok, x, w, span, inside, reach, false);
        let right = nearest_clear(cols, ok, x, w, span, inside, reach, true);
        // Upstream steps outwards one cell at a time, trying `x - d` before `x + d`.
        match (left, right) {
            (Some(l), Some(r)) => return if l <= r { x - l } else { x + r },
            (Some(l), None) => return x - l,
            (None, Some(r)) => return x + r,
            (None, None) => {}
        }
    }
    x
}

/// A test a label position must pass.
type Test<'a> = &'a dyn Fn(f64) -> bool;

/// The least whole `d` in `1..=reach` for which `x - d` (or `x + d` when `right`) passes `ok`
/// (and lies within `span` when `inside`). The same answer as trying every `d` in turn, found
/// by jumping past each column that blocks a label `w` wide (`cols` sorted), so a crowded row
/// costs one step per blocking column rather than one per cell.
#[allow(clippy::too_many_arguments)]
fn nearest_clear(
    cols: &[f64],
    ok: Test,
    x: f64,
    w: f64,
    span: (f64, f64),
    inside: bool,
    reach: f64,
    right: bool,
) -> Option<f64> {
    let mut d = 1.0;
    while d <= reach {
        let at = if right { x + d } else { x - d };
        // A whole step at least, and a jump never past a place that could pass: `floor` of
        // the distance to the first place that can.
        let next = |to: f64| f64::max(d + 1.0, to.floor());
        if inside && !(at >= span.0 && at + w <= span.1) {
            if right {
                if at + w > span.1 {
                    return None;
                }
                d = next(span.0 - x);
            } else {
                if at < span.0 {
                    return None;
                }
                d = next(x + w - span.1);
            }
            continue;
        }
        // The columns that block a label at `at`: `at - 1 <= c <= at + w`.
        let first = cols.partition_point(|&c| c < at - 1.0);
        let last = cols.partition_point(|&c| c <= at + w);
        if first >= last {
            if ok(at) {
                return Some(d);
            }
            d += 1.0;
            continue;
        }
        d = if right {
            // Past the furthest blocking column: `at > c + 1`.
            next(cols[last - 1] + 1.0 - x)
        } else {
            // Before the nearest blocking column: `at < c - w`.
            next(x - (cols[first] - w))
        };
    }
    None
}

impl Rows<'_, '_> {
    /// The lifeline columns a message's label keeps off (cells only): its two ends, and every
    /// lifeline outside its span so a label moved clear of a box border never lands on one
    /// (#1427).
    fn lifelines_of(&self, s: &MessageStmt) -> Vec<f64> {
        if !self.env.m.cells {
            return Vec::new();
        }
        let (Some(a), Some(b)) = (self.env.col(&s.from), self.env.col(&s.to)) else {
            return Vec::new();
        };
        let (ax, bx) = (self.env.center(a), self.env.center(b));
        let (lo, hi) = if ax <= bx { (ax, bx) } else { (bx, ax) };
        (0..self.env.columns.len())
            .filter(|&c| self.env.columns[c].visible)
            .map(|c| self.env.center(c))
            .filter(|&x| x <= lo || x >= hi)
            .collect()
    }

    /// v12's room between a message's text rows and its line: none for a square self message.
    fn line_gap(&self, is_self: bool) -> f64 {
        if !is_self || !self.env.right_angles {
            self.env.m.box_margin.y
        } else {
            0.0
        }
    }

    /// The top of a message label (#1237, D723). v12 drew the text's middle 1 em plus half the
    /// wrap padding below `starty + messageLead`, over a line placed from rows it measured in
    /// Arial: its last baseline sits 1 em of the message font plus `lineGap`, less the lead and
    /// half the wrap padding, above the line, whatever the font and the number of lines. The
    /// label never reaches below its line, which would strike it through. In cells the label
    /// keeps the rows right above its line.
    fn message_label_y(&self, label: &LabelBox, is_self: bool, starty: f64, line_y: f64) -> f64 {
        let m = &self.env.m;
        if m.cells {
            return starty + m.message_lead;
        }
        let n = label.lines.len();
        let last = label
            .baselines
            .as_ref()
            .and_then(|b| b.get(n.wrapping_sub(1)).copied())
            .unwrap_or((n as f64 - 1.0) * label.line_height + label.baseline);
        let rise = self.env.fonts.message.size + self.line_gap(is_self)
            - m.message_lead
            - m.half(m.wrap_padding);
        (line_y - rise - last).min(line_y - label.height)
    }

    /// A message's label, placed across its span and above its line.
    fn message_label(
        &self,
        s: &MessageStmt,
        g: &MessageGeom,
        starty: f64,
        line_y: f64,
        number_x: Option<f64>,
    ) -> Placed {
        let m = &self.env.m;
        let label = &g.label;
        let is_self = s.from == s.to;
        let span = (g.startx.min(g.stopx), g.startx.max(g.stopx));
        // In cells a label centred on the lifeline would cut it: it starts right of it.
        let x = if is_self && m.cells {
            g.startx + m.lifeline_half
        } else {
            clear_of(
                &self.borders,
                self.label_x(g, span),
                label.width,
                span,
                &self.lifelines_of(s),
            )
        };
        let y = self.message_label_y(label, is_self, starty, line_y);
        let y = match number_x {
            None => y,
            Some(cx) => self.clear_of_number(label, x, y, cx, line_y),
        };
        placed(label, x, y)
    }

    /// A message label's x at `messageAlign`. A label wrapped inside its span (D724) that a
    /// whole word makes wider than the room inside the padding keeps on its line where the line
    /// holds it, and is centred on the line where it does not.
    fn label_x(&self, g: &MessageGeom, span: (f64, f64)) -> f64 {
        let m = &self.env.m;
        let w = g.label.width;
        let x = self.env.align_x(
            self.env.cfg.message_align.as_deref(),
            span,
            w,
            m.wrap_padding,
        );
        if !g.inside {
            return x;
        }
        let (lo, hi) = span;
        if w > hi - lo {
            lo + m.half(hi - lo - w)
        } else {
            x.max(lo).min(hi - w)
        }
    }

    /// The label's y, moved up to `numberLabelGap` above the message's sequence number, a circle
    /// on its line (#1337, D723). Only a label over the circle moves: a self message's, centred
    /// on its lifeline, and one that a narrow span brings to the line's numbered end.
    fn clear_of_number(&self, label: &LabelBox, x: f64, y: f64, cx: f64, line_y: f64) -> f64 {
        let m = &self.env.m;
        let r = m.number_radius + m.number_label_gap;
        let dx = (x - cx).max(cx - (x + label.width)).max(0.0);
        if dx >= r {
            return y;
        }
        y.min(line_y - (r * r - dx * dx).sqrt() - label.height)
    }

    /// In cells a box side inside a note is drawn through it, so the note's text keeps a cell
    /// clear of it: the label moves within the note to the nearest place clear of every such
    /// side, and when there is none the note grows right to hold it past the last one.
    fn note_clear_of_borders(&self, left: f64, width: f64, x: f64, w: f64) -> (f64, f64) {
        let right = left + width - 1.0;
        let inside: Vec<f64> = self
            .borders
            .iter()
            .copied()
            .filter(|&c| c > left && c < right)
            .collect();
        if inside.is_empty() {
            return (x, width);
        }
        let pad = self.env.m.note_margin.x;
        let clear = |at: f64| inside.iter().all(|&c| c < at - 1.0 || c > at + w);
        let mut d = 0.0;
        while d <= width {
            for at in [x - d, x + d] {
                if at >= left + pad && at + w <= right - pad + 1.0 && clear(at) {
                    return (at, width);
                }
            }
            d += 1.0;
        }
        let at = inside.iter().copied().fold(f64::NEG_INFINITY, f64::max) + 2.0;
        (at, width.max(at + w + pad - left))
    }

    /// A frame label's x, moved clear of the box borders inside the frame (cells only).
    fn in_frame(&self, r: Rect, x: f64, w: f64) -> f64 {
        clear_of(&self.borders, x, w, (r.x + 1.0, r.x + r.width), &[])
    }

    fn statements(&mut self, list: &[Statement]) {
        for s in list {
            match s {
                Statement::Message(m) => self.message(m),
                Statement::Note(n) => self.note(n),
                Statement::Activation {
                    participant,
                    active,
                    ast,
                } => {
                    if *active {
                        self.activate(participant, Some(ast.clone()), None);
                    } else {
                        self.deactivate(participant);
                    }
                }
                Statement::Fragment {
                    ast,
                    fragment,
                    sections,
                } => self.fragment(ast, fragment, sections),
                Statement::Rect {
                    ast,
                    color,
                    statements,
                } => self.rect(ast, color, statements),
                Statement::Autonumber { .. } => {}
            }
        }
    }

    fn activate(&mut self, actor: &str, ast: Option<String>, message: Option<String>) {
        let Some(c) = self.env.col(actor) else { return };
        let depth = self.open.get(actor).map_or(0, Vec::len);
        let x = bar_x(self.env, c, depth);
        let seq = self.started;
        self.started += 1;
        let y = self.b.y + self.env.m.activation_lead;
        self.open.entry(actor.into()).or_default().push(OpenBar {
            actor: actor.into(),
            startx: x,
            stopx: x + self.env.m.activation_width,
            y,
            depth,
            ast,
            message,
            seq,
        });
    }

    fn deactivate(&mut self, actor: &str) {
        let Some(mut a) = self.open.get_mut(actor).and_then(Vec::pop) else {
            return;
        };
        let m = &self.env.m;
        let mut end = self.b.y;
        if a.y + m.activation_min > end {
            a.y = end - m.activation_short_lead;
            end += m.activation_short_tail;
        }
        let mut at = self.bar_starts.len();
        while at > 0 && self.bar_starts[at - 1] > a.seq {
            at -= 1;
        }
        self.bar_starts.insert(at, a.seq);
        let rise = m.activation_rise;
        self.activations.insert(
            at,
            ActivationLayout {
                participant: a.actor,
                ast: a.ast,
                message: a.message,
                rect: Rect {
                    x: a.startx,
                    y: a.y,
                    width: a.stopx - a.startx,
                    height: end - a.y,
                },
                depth: a.depth,
            },
        );
        self.b.insert(a.startx, end - rise, a.stopx, end);
    }

    fn self_loop(&self, g: &MessageGeom, line_y: f64) -> SelfLoop {
        let m = &self.env.m;
        if self.env.right_angles {
            return SelfLoop {
                right: g.startx + m.half(m.width).max(m.half(g.label.width)),
                bottom: line_y + m.self_loop_square_drop,
            };
        }
        SelfLoop {
            right: g.startx + m.self_loop_reach,
            bottom: line_y + m.self_loop_drop,
        }
    }

    /// v12 `boundMessage`: the top of the row and the y of the line.
    fn bound_message(&mut self, g: &MessageGeom, is_self: bool, reserve: f64) -> (f64, f64) {
        let m = self.env.m.clone();
        let text_h = g.label.height;
        let first = if g.label.lines.is_empty() {
            0.0
        } else {
            g.label.line_height
        };
        let above = m.message_lead_lines * first + text_h + self.line_gap(is_self);
        if above < reserve {
            self.b.bump(reserve - above);
        }
        let starty = self.b.y;
        self.b.bump(m.message_lead);
        self.b.bump(m.message_lead_lines * first);
        let mut total = text_h - m.message_lead;
        let line_y;
        if is_self {
            if !self.env.right_angles {
                total += m.box_margin.y;
            }
            line_y = self.b.y + total;
            total += m.self_loop_advance;
            let dx = m.half(g.label.width).max(m.half(m.width));
            let top = self.b.y - m.self_loop_rise + total;
            let right = (g.stopx + dx).max(self.self_loop(g, line_y).right);
            let bottom = self.b.y + m.self_loop_reserve + total;
            self.b.insert(g.startx - dx, top, right, bottom);
        } else {
            total += m.box_margin.y;
            line_y = self.b.y + total;
            self.b
                .insert(g.startx, line_y - m.message_rise, g.stopx, line_y);
        }
        self.b.bump(total);
        let y = self.b.y;
        self.b.insert(g.from_bounds, starty, g.to_bounds, y);
        (starty, line_y)
    }

    /// The column a message creates, or destroys with a bottom box drawn at its row.
    fn box_at(&self, s: &MessageStmt) -> Option<usize> {
        if let Some(&c) = self.created_by.get(&s.ast)
            && self.env.columns[c].p.id == s.to
        {
            return Some(c);
        }
        if let Some(&c) = self.destroyed_by.get(&s.ast) {
            let id = &self.env.columns[c].p.id;
            if self.env.mirror && (*id == s.from || *id == s.to) {
                return Some(c);
            }
        }
        None
    }

    /// v12 `adjustCreatedDestroyedData`: a creating or destroying message ends at the symbol.
    fn lifecycle(&mut self, s: &MessageStmt, g: &mut MessageGeom, starty: f64, line_y: f64) {
        let m = self.env.m.clone();
        let (Some(from), Some(to)) = (self.env.col(&s.from), self.env.col(&s.to)) else {
            return;
        };
        let from_x = self.env.columns[from].x;
        let to_x = self.env.columns[to].x;
        let stopy = self.b.y;
        let half_symbol = |c: &Column<'_>| {
            if m.symbol_width > 0.0 && SYMBOL_KINDS.contains(&c.p.kind.as_str()) {
                m.half(m.symbol_width)
            } else {
                m.half(c.width)
            }
        };
        let created = self
            .created_by
            .get(&s.ast)
            .copied()
            .filter(|&c| self.env.columns[c].p.id == s.to);
        let destroyed = self.destroyed_by.get(&s.ast).copied().filter(|&c| {
            let id = &self.env.columns[c].p.id;
            *id == s.from || *id == s.to
        });
        if let Some(c) = created {
            let col = &self.env.columns[c];
            let reach = stopy + m.half(col.height) + m.note_margin.y;
            let adjust = half_symbol(col) + m.create_gap;
            let left = col.x < from_x;
            let (h, off) = (col.height, lifeline_offset(&m, col));
            self.receiver(g, left, adjust, starty, reach);
            self.env.columns[c].top = line_y - m.half(h);
            self.b.bump(off - m.half(h));
        } else if let Some(c) = destroyed {
            let col = &self.env.columns[c];
            let reach = stopy + m.half(col.height) + m.note_margin.y;
            let h = col.height;
            if self.env.mirror {
                let adjust = half_symbol(col);
                if col.p.id == s.from {
                    let left = col.x < to_x;
                    self.sender(g, left, adjust, starty, reach);
                } else {
                    let left = col.x < from_x;
                    self.receiver(g, left, adjust + m.create_gap, starty, reach);
                }
            }
            self.env.columns[c].stopy = Some(line_y - m.half(h));
            self.b.bump(m.half(h));
        }
    }

    fn receiver(&mut self, g: &mut MessageGeom, left: bool, adjust: f64, starty: f64, reach: f64) {
        if left {
            self.b.insert(g.stopx - adjust, starty, g.startx, reach);
        } else {
            self.b.insert(g.startx, starty, g.stopx + adjust, reach);
        }
        g.stopx += if left { adjust } else { -adjust };
    }

    fn sender(&mut self, g: &mut MessageGeom, left: bool, adjust: f64, starty: f64, reach: f64) {
        if left {
            self.b.insert(g.startx - adjust, starty, g.stopx, reach);
        } else {
            self.b.insert(g.stopx, starty, g.startx + adjust, reach);
        }
        g.startx += if left { adjust } else { -adjust };
    }

    fn unknown(&mut self, ids: &[&str]) {
        let missing: Vec<&str> = ids
            .iter()
            .copied()
            .filter(|id| self.env.col(id).is_none())
            .collect();
        self.env.warnings.borrow_mut().push(Diagnostic::warning(
            "SEQUENCE_UNKNOWN_PARTICIPANT",
            format!(
                "Left out a statement that names an undeclared participant: {}",
                missing.join(", ")
            ),
            Range::default(),
        ));
    }

    fn message(&mut self, s: &MessageStmt) {
        let Some(mut g) = self.geometry.messages.get(&s.ast).cloned() else {
            self.unknown(&[&s.from, &s.to]);
            return;
        };
        let m = self.env.m.clone();
        let number = self.env.numbers.get(&s.ast).copied();
        let is_self = s.from == s.to;
        let box_half = self
            .box_at(s)
            .map_or(0.0, |c| m.half(self.env.columns[c].height));
        let badge = number.map(|n| (n, self.number_x(s, &g)));
        // A label lifted clear of the number stays inside its row (only a small font needs more).
        let lifted = if badge.is_some() && !g.label.lines.is_empty() {
            m.number_radius + m.number_label_gap + g.label.height
        } else {
            0.0
        };
        let (starty, line_y) = self.bound_message(&g, is_self, box_half.max(lifted));
        self.lifecycle(s, &mut g, starty, line_y);
        let label = (!g.label.lines.is_empty())
            .then(|| self.message_label(s, &g, starty, line_y, badge.map(|b| b.1)));
        let layout = MessageLayout {
            ast: s.ast.clone(),
            from: s.from.clone(),
            to: s.to.clone(),
            arrow: s.arrow,
            y: line_y,
            start_x: g.startx,
            stop_x: g.stopx,
            self_loop: is_self.then(|| self.self_loop(&g, line_y)),
            number: badge,
            central: s.central,
            label,
        };
        if let Some(l) = &layout.label {
            self.b.insert(l.x, l.y, l.x + l.width, l.y + l.height);
        }
        self.messages.push(layout);
        match s.activation {
            Some("activate") => self.activate(&s.to, None, Some(s.ast.clone())),
            Some(_) => self.deactivate(&s.from),
            None => {}
        }
        if matches!(s.central, Some("to" | "both")) {
            self.activate(&s.to, None, Some(s.ast.clone()));
        }
        if matches!(s.central, Some("from" | "both")) {
            self.activate(&s.from, None, Some(s.ast.clone()));
        }
    }

    /// The sequence number sits at the message's tail, or at its head for a reverse arrow.
    fn number_x(&self, s: &MessageStmt, g: &MessageGeom) -> f64 {
        let m = &self.env.m;
        let left = g.from_bounds + m.lifeline_half;
        if s.from == s.to {
            return left;
        }
        let ltr = g.startx <= g.stopx;
        if reverse_arrow(s.arrow) == ltr {
            g.to_bounds - m.lifeline_half
        } else {
            left
        }
    }

    fn note(&mut self, s: &NoteStmt) {
        let Some(g) = self.geometry.notes.get(&s.ast).cloned() else {
            let ids: Vec<&str> = s.participants.iter().map(String::as_str).collect();
            self.unknown(&ids);
            return;
        };
        let m = self.env.m.clone();
        self.b.bump(m.box_margin.y);
        let y = self.b.y;
        let height = g.label.height + 2.0 * m.note_margin.y;
        let span = (g.startx, g.startx + g.width);
        let x = self.env.align_x(
            self.env.cfg.note_align.as_deref(),
            span,
            g.label.width,
            m.note_margin.x,
        );
        let (x, width) = self.note_clear_of_borders(g.startx, g.width, x, g.label.width);
        self.b.bump(height);
        self.b.insert(g.startx, y, g.startx + width, y + height);
        self.notes.push(NoteLayout {
            ast: s.ast.clone(),
            placement: s.placement,
            participants: s.participants.clone(),
            rect: Rect {
                x: g.startx,
                y,
                width,
                height,
            },
            label: placed(&g.label, x, y + m.half(height - g.label.height)),
        });
    }

    /// Closes a frame: it reaches past its last row and holds its tab.
    fn close_frame(&mut self, min_width: f64, min_bottom: f64) -> Rect {
        let frame = self.b.close();
        let empty = frame.startx.is_none() || frame.stopx.is_none();
        let (sx, stopx) = if empty {
            column_span(self.env)
        } else {
            (frame.startx.unwrap_or(0.0), frame.stopx.unwrap_or(0.0))
        };
        let ex = stopx.max(sx + min_width);
        let sy = frame.starty.unwrap_or(0.0);
        let ey = frame
            .stopy
            .unwrap_or(self.b.y)
            .max(self.b.y)
            .max(min_bottom);
        if empty || Some(ex) != frame.stopx || Some(ey) != frame.stopy {
            self.b.insert(sx, sy, ex, ey);
        }
        let dy = ey - self.b.y;
        self.b.bump(dy);
        Rect {
            x: sx,
            y: sy,
            width: ex - sx,
            height: ey - sy,
        }
    }

    /// v12 wraps a fragment's titles, in brackets, to the fragment's reach.
    fn title_of(&self, label: &str, ast: &str) -> Option<LabelBox> {
        let reach = self.geometry.reach.get(ast)?;
        if label.is_empty() {
            return None;
        }
        let m = &self.env.m;
        // In cells the frame grows to hold its title instead: a title wrapped to a narrow reach
        // would break inside its words.
        let max = if m.cells {
            f64::INFINITY
        } else {
            (reach.width - 2.0 * m.wrap_padding).max(m.label_box_width)
        };
        let read = self
            .env
            .measure(label, &self.env.fonts.message, f64::INFINITY);
        if read.lines.iter().all(|line| {
            line.iter()
                .all(|r| naiad_core::preprocess::js_trim(&r.text).is_empty())
        }) {
            return None;
        }
        Some(self.env.measure_with(
            label,
            &self.env.fonts.message,
            max,
            false,
            Some(&|text: &str| format!("[{text}]")),
        ))
    }

    fn fragment(&mut self, ast: &str, fragment: &'static str, sections: &[crate::model::Section]) {
        let m = self.env.m.clone();
        let depth = self.b.frames.len();
        let title_room =
            |t: &Option<LabelBox>| t.as_ref().map_or(0.0, |t| t.height.max(m.label_box_height));
        self.b.bump(m.box_margin.y);
        self.b.open();
        let frame_starty = self.b.y;
        let title = self.title_of(sections.first().map_or("", |s| s.label.as_str()), ast);
        self.b
            .bump(m.box_margin.y + m.box_text_margin.y + title_room(&title));
        let index = self.fragments.len();
        self.fragments.push(None);
        let mut secs: Vec<(Option<String>, f64, Option<LabelBox>)> = Vec::new();
        for (i, section) in sections.iter().enumerate() {
            if i > 0 {
                self.b.bump(m.box_margin.y + m.box_text_margin.y);
                let text = self.title_of(&section.label, ast);
                let y = self.b.y;
                let room = title_room(&text);
                secs.push((section.ast.clone(), y, text));
                self.b.bump(m.box_margin.y + room);
            }
            self.statements(&section.statements);
        }
        let kind = self
            .env
            .measure(tab_word(fragment), &self.env.fonts.message, f64::INFINITY);
        let tab_w = m
            .label_box_width
            .max(kind.width + 2.0 * m.box_text_margin.x);
        let tab_h = m.label_box_height.max(kind.height) + m.label_box_extra;
        // The frame is wide enough for its title right of the tab and for each section label,
        // with room for its sides in cells. The title clears the tab as drawn, which grows past
        // `labelBoxWidth` for a long keyword (D734, #1361). Cells write the keyword on the
        // border, not in a tab beside the title, and keep `labelBoxWidth`.
        let slack = m.frame_label_slack;
        let beside = if m.cells { m.label_box_width } else { tab_w };
        let mut min_width = tab_w.max(title.as_ref().map_or(0.0, |t| t.width + beside + slack));
        for (_, _, t) in &secs {
            min_width = min_width.max(t.as_ref().map_or(0.0, |t| t.width + slack));
        }
        let text_y = |y: f64| y + m.box_margin.y + m.box_text_margin.y;
        // The frame's top as the rows grew it.
        let frame_starty = self
            .b
            .frames
            .last()
            .and_then(|f| f.starty)
            .unwrap_or(frame_starty);
        let mut bottom = (frame_starty + tab_h).max(
            title
                .as_ref()
                .map_or(0.0, |t| text_y(frame_starty) + t.height),
        );
        for (_, y, t) in &secs {
            bottom = bottom.max(t.as_ref().map_or(0.0, |t| text_y(*y) + t.height));
        }
        let r = self.close_frame(min_width, bottom);
        // The title and section labels, moved clear of box borders in cells; the frame (and any
        // frame around it) grows to hold a label that had to leave it (#1427).
        let title = title.map(|t| {
            let x = r.x + m.half(beside) + m.half(r.width) - m.half(t.width);
            placed(
                &t,
                self.in_frame(r, x, t.width),
                self.frame_label_y(&t, r.y, text_y),
            )
        });
        let sections: Vec<SectionLayout> = secs
            .into_iter()
            .map(|(ast, y, t)| SectionLayout {
                ast,
                y,
                label: t.map(|t| {
                    let x = self.in_frame(r, r.x + m.half(r.width - t.width), t.width);
                    placed(&t, x, self.frame_label_y(&t, y, text_y))
                }),
            })
            .collect();
        let r = self.grow_frame_for_labels(
            r,
            title
                .iter()
                .chain(sections.iter().filter_map(|sec| sec.label.as_ref())),
        );
        self.fragments[index] = Some(FragmentLayout {
            ast: ast.into(),
            kind: fragment,
            depth,
            rect: r,
            tab: Tab {
                rect: Rect {
                    x: r.x,
                    y: r.y,
                    width: tab_w,
                    height: tab_h,
                },
                text: kind,
            },
            title,
            sections,
        });
    }

    /// Grows `r` (and enclosing frames) across to contain any label moved outside it in cells
    /// (#1427).
    fn grow_frame_for_labels<'p>(
        &mut self,
        r: Rect,
        labels: impl Iterator<Item = &'p Placed>,
    ) -> Rect {
        if !self.env.m.cells || self.borders.is_empty() {
            return r;
        }
        let mut sx = r.x;
        let mut ex = r.x + r.width;
        for l in labels {
            if l.x < r.x + 1.0 {
                sx = sx.min(l.x - 2.0);
            }
            if l.x + l.width > r.x + r.width {
                ex = ex.max(l.x + l.width + 1.0);
            }
        }
        if sx == r.x && ex == r.x + r.width {
            return r;
        }
        self.b.insert(sx, r.y, ex, r.y + r.height);
        Rect {
            x: sx,
            width: ex - sx,
            ..r
        }
    }

    /// The top of a frame title or section label hung from the line at `y` (#1238, D723). v12
    /// drew the first baseline `boxMargin + boxTextMargin` and half a `boxTextMargin` below that
    /// line, whatever the font. The label never rises above its line, and never sinks below
    /// `text_y`, which the frame is sized to hold. Cells keep the label at `text_y`.
    fn frame_label_y(&self, label: &LabelBox, y: f64, text_y: impl Fn(f64) -> f64) -> f64 {
        let m = &self.env.m;
        let top = text_y(y);
        if m.cells {
            return top;
        }
        let first = label
            .baselines
            .as_ref()
            .and_then(|b| b.first().copied())
            .unwrap_or(label.baseline);
        top.min(y.max(top + m.half(m.box_text_margin.y) - first))
    }

    fn rect(&mut self, ast: &str, color: &str, statements: &[Statement]) {
        let m = self.env.m.clone();
        let depth = self.b.frames.len();
        self.b.bump(m.box_margin.y);
        self.b.open();
        let starty = self.b.y;
        self.b.bump(m.box_margin.y);
        let index = self.rects.len();
        self.rects.push(None);
        self.statements(statements);
        let starty = self
            .b
            .frames
            .last()
            .and_then(|f| f.starty)
            .unwrap_or(starty);
        let r = self.close_frame(0.0, starty);
        self.rects[index] = Some(RectLayout {
            ast: ast.into(),
            color: color.into(),
            depth,
            rect: r,
        });
    }
}

// ---- the layout --------------------------------------------------------------------------

const GLYPHS: [&str; 5] = ["actor", "boundary", "control", "entity", "database"];

fn labels_of(m: &Metrics, c: &Column<'_>) -> (f64, Option<f64>, Option<Band>, Option<f64>) {
    let neo = m.glyph_band > 0.0;
    let kind = c.p.kind.as_str();
    if kind == "collections" {
        let inset = if neo { m.stack_offset } else { 0.0 };
        return (
            m.stack_offset + m.half(c.height - inset),
            None,
            None,
            neo.then_some(inset),
        );
    }
    if !neo {
        let row = if kind == "actor" && m.figure_label_height > 0.0 {
            m.figure_label_height
        } else {
            c.height
        };
        return (m.symbol_label_top(kind) + m.half(row), None, None, None);
    }
    if !GLYPHS.contains(&kind) {
        return (m.half(c.height), None, None, None);
    }
    let text = c.label.height;
    let band = Band {
        height: m.glyph_band,
        top: c.height - m.label_lifeline_gap - text - m.glyph_label_gap,
        bottom: m.label_lifeline_gap + m.glyph_band,
    };
    (
        c.height - m.label_lifeline_gap - m.half(text),
        Some(band.bottom + m.glyph_label_gap + m.half(text)),
        Some(band),
        None,
    )
}

fn participant_layouts(env: &Env<'_>, footer: f64) -> Vec<ParticipantLayout> {
    let m = &env.m;
    let mut out = Vec::new();
    for (i, c) in env.columns.iter().enumerate() {
        if !c.visible {
            continue;
        }
        let destroyed = c.stopy.is_some();
        let stopy = c.stopy.unwrap_or(footer);
        let y2 = if env.mirror {
            stopy
        } else if destroyed {
            stopy + m.half(c.height)
        } else {
            footer
        };
        let (label_y, bottom_label_y, band, stack_inset) = labels_of(m, c);
        out.push(ParticipantLayout {
            id: c.p.id.clone(),
            ast: c.p.ast.clone(),
            kind: c.p.kind.clone(),
            label: c.label.clone(),
            x: c.x,
            width: c.width,
            height: c.height,
            label_y,
            bottom_label_y,
            band,
            stack_inset,
            top: c.top,
            bottom: env.mirror.then_some(stopy),
            lifeline: Lifeline {
                x: env.center(i),
                y1: c.top + lifeline_offset(m, c),
                y2,
            },
            created: c.p.created_by.is_some(),
            destroyed,
        });
    }
    out
}

fn box_layouts(
    model: &SequenceModel,
    env: &Env<'_>,
    boxes: &[PlacedBox],
    sizes: &BoxSizes,
    b: &mut Bounds,
) -> Vec<BoxLayout> {
    let m = &env.m;
    boxes
        .iter()
        .map(|pb| {
            let bx = &model.boxes[pb.index];
            let height = b.y;
            b.insert(pb.x, 0.0, pb.x + pb.width, height);
            let pad = 2.0 * m.box_margin.x;
            let y = -m.half(m.box_margin.y);
            let label_y = m.box_text_margin.y + m.half(sizes.label_height);
            let label = sizes
                .labels
                .get(&pb.index)
                .filter(|t| !t.lines.is_empty())
                .map(|t| {
                    placed(
                        t,
                        pb.x + m.half(pb.width - t.width),
                        label_y - m.half(t.height),
                    )
                });
            BoxLayout {
                ast: bx.ast.clone(),
                color: bx.color.clone(),
                participants: bx.participants.clone(),
                rect: Rect {
                    x: pb.x - pad,
                    y,
                    width: pb.width + 2.0 * pad,
                    height: height + m.box_margin.y - y,
                },
                label,
            }
        })
        .collect()
}

fn enclose(r: Rect, l: &SequenceLayout) -> Rect {
    let mut x1 = r.x;
    let mut y1 = r.y;
    let mut x2 = r.x + r.width;
    let mut y2 = r.y + r.height;
    let mut add = |r: Rect| {
        x1 = x1.min(r.x);
        y1 = y1.min(r.y);
        x2 = x2.max(r.x + r.width);
        y2 = y2.max(r.y + r.height);
    };
    let of = |p: &Placed| Rect {
        x: p.x,
        y: p.y,
        width: p.width,
        height: p.height,
    };
    for p in &l.participants {
        add(Rect {
            x: p.x,
            y: p.top,
            width: p.width,
            height: p.lifeline.y1 - p.top,
        });
        let label = |top: f64, at: f64| Rect {
            x: p.x,
            y: top + at - p.label.height / 2.0,
            width: p.width,
            height: p.label.height,
        };
        add(label(p.top, p.label_y));
        if let Some(bottom) = p.bottom {
            add(Rect {
                x: p.x,
                y: bottom,
                width: p.width,
                height: p.height,
            });
            add(label(bottom, p.bottom_label_y.unwrap_or(p.label_y)));
        }
        add(Rect {
            x: p.lifeline.x,
            y: p.lifeline.y1,
            width: 0.0,
            height: p.lifeline.y2 - p.lifeline.y1,
        });
    }
    for msg in &l.messages {
        if let Some(lb) = &msg.label {
            add(of(lb));
        }
        let lo = msg.start_x.min(msg.stop_x);
        let hi = msg
            .start_x
            .max(msg.stop_x)
            .max(msg.self_loop.map_or(msg.stop_x, |s| s.right));
        add(Rect {
            x: lo,
            y: msg.y,
            width: hi - lo,
            height: msg.self_loop.map_or(msg.y, |s| s.bottom) - msg.y,
        });
    }
    for b in &l.boxes {
        add(b.rect);
    }
    for n in &l.notes {
        add(n.rect);
    }
    for f in &l.fragments {
        add(f.rect);
    }
    for r in &l.rects {
        add(r.rect);
    }
    for a in &l.activations {
        add(a.rect);
    }
    for f in &l.fragments {
        if let Some(t) = &f.title {
            add(of(t));
        }
    }
    if let Some(t) = &l.title {
        add(of(t));
    }
    Rect {
        x: x1,
        y: y1,
        width: x2 - x1,
        height: y2 - y1,
    }
}

/// Lays out a sequence diagram in the profile's units: px for SVG, or cells (with a cell
/// measurer) for text. Warnings (dropped fonts, statements naming undeclared participants)
/// are appended to `warnings`.
pub fn layout_sequence(
    model: &SequenceModel,
    cfg: &SequenceConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    units: &UnitProfile,
    warnings: &mut Vec<Diagnostic>,
) -> SequenceLayout {
    let once = |grow: &HashMap<usize, (f64, f64)>, gaps: &HashMap<String, f64>| {
        layout_once(model, cfg, theme, measurer, units, grow, gaps)
    };
    let none = HashMap::new();
    // Every round warns, as upstream's rounds do.
    let (mut first, mut ws) = once(&none, &HashMap::new());
    warnings.append(&mut ws);
    if units.grid.is_none() {
        return first;
    }
    // In cells a lifeline is a line of cells that text must not cut: a message label wider than
    // the room between its lifelines widens the gap before its right-hand end, and the diagram
    // is laid out again (two rounds at most, as one widening can move a label placed off a
    // border).
    let mut gaps: HashMap<String, f64> = HashMap::new();
    for _ in 0..LABEL_ROUNDS {
        let more = label_room(&first);
        if more.is_empty() {
            break;
        }
        for (id, d) in more {
            *gaps.entry(id).or_insert(0.0) += d;
        }
        (first, ws) = once(&none, &gaps);
        warnings.append(&mut ws);
    }
    if !first.boxes.is_empty() {
        // In cells a box border is a line of cells that text must not cut: a box whose own self
        // messages or notes overran it is laid out again, that much wider.
        let grow = box_growth(model, &first);
        if !grow.is_empty() {
            (first, ws) = once(&grow, &gaps);
            warnings.append(&mut ws);
        }
    }
    first
}

/// How many times the label room is checked and the columns placed again (cells only).
const LABEL_ROUNDS: usize = 2;

/// The number of border-free cells strictly between `lo` and `hi` in the gap widened by
/// `before`'s margin, accounting for box borders inside `(lo, hi)` (#1427).
fn clear_gap_cells(
    lo: f64,
    hi: f64,
    before: &str,
    right: &str,
    at: &dyn Fn(&str) -> Option<f64>,
    layout: &SequenceLayout,
) -> f64 {
    let between: Vec<f64> = layout
        .boxes
        .iter()
        .flat_map(|b| [b.rect.x, b.rect.x + b.rect.width - 1.0])
        .filter(|&c| c > lo && c < hi)
        .collect();
    if between.is_empty() {
        return hi - lo - 1.0;
    }
    let x_before = at(before).unwrap_or(lo);
    // The last box listing a participant is its box (upstream's map, set box by box).
    let box_of = |id: &str| {
        layout
            .boxes
            .iter()
            .rev()
            .find(|b| b.participants.iter().any(|p| p == id))
    };
    let (box_before, box_right) = (box_of(before), box_of(right));
    let same = |a: Option<&BoxLayout>, b: Option<&BoxLayout>| match (a, b) {
        (Some(a), Some(b)) => std::ptr::eq(a, b),
        (None, None) => true,
        _ => false,
    };
    let gap_lo = match box_before {
        Some(bb) if !same(box_before, box_right) => bb.rect.x + bb.rect.width - 1.0,
        _ => between
            .iter()
            .copied()
            .filter(|&c| c < x_before)
            .fold(lo, f64::max),
    };
    let gap_hi = match box_right {
        Some(br) if !same(box_right, box_before) => br.rect.x,
        _ => hi,
    };
    gap_hi - gap_lo - 1.0
}

/// The cells to add after a column so that each message label between two participants fits
/// between their lifelines (and clear of any box borders between them, #1427) with a space on
/// each side: the gap just left of the message's right-hand end takes the shortfall (cells
/// only). In participant order, so the rounds are
/// deterministic.
fn label_room(layout: &SequenceLayout) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = Vec::new();
    let order: Vec<&str> = layout.participants.iter().map(|p| p.id.as_str()).collect();
    let at = |id: &str| {
        layout
            .participants
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.lifeline.x)
    };
    for msg in &layout.messages {
        let Some(label) = &msg.label else { continue };
        if msg.from == msg.to {
            continue;
        }
        let (Some(a), Some(b)) = (at(&msg.from), at(&msg.to)) else {
            continue;
        };
        let (lo, hi) = if a < b { (a, b) } else { (b, a) };
        let first = label.x;
        let last = label.x + label.width - 1.0;
        if first > lo && last < hi {
            continue;
        }
        let right = if a < b { &msg.to } else { &msg.from };
        let before = order
            .iter()
            .position(|o| *o == right.as_str())
            .and_then(|i| i.checked_sub(1))
            .map(|i| order[i]);
        let Some(before) = before else { continue };
        // The cells strictly between the lifelines (or box borders) hold the label, a space on
        // each side and, as a centred label sits a cell off the middle of an arrow that stops
        // short, one more each side.
        let short = label.width + 2.0 * 2.0 - clear_gap_cells(lo, hi, before, right, &at, layout);
        if short > 0.0 {
            match out.iter_mut().find(|(id, _)| id == before) {
                Some((_, d)) => *d = d.max(short),
                None => out.push((before.to_owned(), short)),
            }
        }
    }
    out
}

/// How far each box's members' self messages and notes reach past its sides, and a space; by
/// the box's index in the model.
fn box_growth(model: &SequenceModel, layout: &SequenceLayout) -> HashMap<usize, (f64, f64)> {
    let mut out = HashMap::new();
    let index: HashMap<&str, usize> = model
        .boxes
        .iter()
        .enumerate()
        .rev()
        .map(|(i, b)| (b.ast.as_str(), i))
        .collect();
    for bx in &layout.boxes {
        let members: HashSet<&str> = bx.participants.iter().map(String::as_str).collect();
        let right = bx.rect.x + bx.rect.width - 1.0;
        let mut lo = bx.rect.x;
        let mut hi = right;
        for msg in &layout.messages {
            let Some(sl) = msg.self_loop else { continue };
            if !members.contains(msg.from.as_str()) {
                continue;
            }
            let label = msg.label.as_ref().map_or(0.0, |l| l.x + l.width - 1.0);
            hi = hi.max(sl.right + 2.0).max(label + 2.0);
        }
        for n in &layout.notes {
            if !n
                .participants
                .iter()
                .all(|id| members.contains(id.as_str()))
            {
                continue;
            }
            lo = lo.min(n.rect.x - 2.0);
            hi = hi.max(n.rect.x + n.rect.width + 1.0);
        }
        if let Some(&owner) = index.get(bx.ast.as_str())
            && (lo < bx.rect.x || hi > right)
        {
            out.insert(owner, (bx.rect.x - lo, hi - right));
        }
    }
    out
}

fn layout_once(
    model: &SequenceModel,
    cfg: &SequenceConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    units: &UnitProfile,
    grow: &HashMap<usize, (f64, f64)>,
    gaps: &HashMap<String, f64>,
) -> (SequenceLayout, Vec<Diagnostic>) {
    let m = sequence_metrics(units, cfg, theme);
    let right_angles = cfg.right_angles && !m.cells;
    let mut ws = Vec::new();
    let fonts = fonts_of(cfg, theme, Some(&mut ws));
    let mut env = Env {
        numbers: sequence_numbers(&model.statements, cfg),
        m: Rc::new(m),
        fonts,
        cfg,
        auto_wrap: cfg.wrap,
        mirror: cfg.mirror_actors,
        right_angles,
        order: model.participants.iter().map(|p| p.id.as_str()).collect(),
        index: model
            .participants
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id.as_str(), i))
            .collect(),
        measurer,
        inline: theme.inline(),
        markdown_always_on: theme.markdown_always_on(),
        math_shown: Cell::new(false),
        columns: Vec::new(),
        warnings: RefCell::new(ws),
    };
    measure_columns(model, &mut env);
    actor_margins(model, &mut env);
    for (id, d) in gaps {
        if let Some(c) = env.col(id) {
            env.columns[c].margin += d;
        }
    }
    let sizes = box_sizes(model, &env);
    let m = env.m.clone();
    let mut b = Bounds {
        margin: Xy {
            x: m.box_margin.x + m.frame_margin_x,
            y: m.box_margin.y,
        },
        data: Extent::default(),
        frames: Vec::new(),
        y: 0.0,
    };
    let shown = shown_boxes(model, &env);
    let any_shown = !shown.is_empty();
    if any_shown {
        b.bump(m.box_margin.y);
        if shown.iter().any(|(_, bx)| !bx.label.is_empty()) {
            b.bump(sizes.label_height);
        }
    }
    let boxes = place_columns(&mut env, &sizes, &mut b, grow);
    let row_height = env.columns.first().map_or(m.height, |c| c.height);
    // The first row holds the label of every participant drawn in it. Under v12's classic geometry
    // a symbol's name hangs below its box, and v12 started the content at the box's height, over
    // the name (mermaid-js/mermaid-v13#1680). Under the band model every label is inside the row
    // already. A hidden participant, or one a message creates further down, is not in the row.
    let in_row = env
        .columns
        .iter()
        .filter(|c| c.visible && c.p.created_by.is_none())
        .map(|c| labels_of(&m, c).0 + m.half(c.label.height));
    b.bump(in_row.fold(row_height, f64::max));
    // The columns of the box borders, which labels keep clear of in cells.
    let pad = 2.0 * m.box_margin.x;
    let borders: Vec<f64> = if m.cells {
        boxes
            .iter()
            .flat_map(|g| [g.x - pad, g.x + g.width + pad - 1.0])
            .collect()
    } else {
        Vec::new()
    };
    let geometry = {
        let mut pass = XPass {
            env: &env,
            borders: &borders,
            g: Geometry::default(),
            open: HashMap::new(),
            stack: Vec::new(),
        };
        pass.visit(&model.statements);
        pass.g
    };
    let mut created_by = HashMap::new();
    let mut destroyed_by = HashMap::new();
    for (i, c) in env.columns.iter().enumerate() {
        if let Some(a) = &c.p.created_by {
            created_by.insert(a.clone(), i);
        }
        if let Some(a) = &c.p.destroyed_by {
            destroyed_by.insert(a.clone(), i);
        }
    }
    let mut rows = Rows {
        env: &mut env,
        geometry,
        b: &mut b,
        messages: Vec::new(),
        notes: Vec::new(),
        activations: Vec::new(),
        bar_starts: Vec::new(),
        started: 0,
        fragments: Vec::new(),
        rects: Vec::new(),
        open: HashMap::new(),
        created_by,
        destroyed_by,
        borders,
    };
    rows.statements(&model.statements);
    let Rows {
        messages,
        notes,
        activations,
        fragments,
        rects,
        ..
    } = rows;
    let footer = activations
        .iter()
        .map(|a| a.rect.y + a.rect.height)
        .fold(b.y + 2.0 * m.box_margin.y, f64::max);
    if env.mirror {
        b.bump(footer - b.y);
        b.bump(row_height + m.box_margin.y);
    }
    let participants = participant_layouts(&env, footer);
    let box_layouts = box_layouts(model, &env, &boxes, &sizes, &mut b);
    if any_shown {
        b.bump(m.box_margin.y);
    }
    let mut layout = SequenceLayout {
        participants,
        boxes: box_layouts,
        messages,
        activations,
        notes,
        fragments: fragments.into_iter().flatten().collect(),
        rects: rects.into_iter().flatten().collect(),
        title: None,
        bounds: Rect::default(),
    };
    let mut band = 0.0;
    if let Some(title) = model.title.as_deref().filter(|t| !t.is_empty()) {
        let text = env.measure(title, &env.fonts.title, f64::INFINITY);
        let sx = b.data.startx.unwrap_or(0.0);
        let ex = b.data.stopx.unwrap_or(0.0);
        let top = b.data.starty.unwrap_or(0.0) - m.diagram_margin_y - m.title_band;
        layout.title = Some(placed(
            &text,
            sx + m.half(ex - sx - text.width),
            top + m.half(m.title_band - text.height),
        ));
        band = m.title_band;
    }
    let sx = b.data.startx.unwrap_or(0.0);
    let ex = b.data.stopx.unwrap_or(0.0);
    let sy = b.data.starty.unwrap_or(0.0);
    let ey = b.data.stopy.unwrap_or(0.0);
    let mut height = ey - sy + 2.0 * m.diagram_margin_y + band;
    if env.mirror {
        height += m.bottom_margin_adj - m.box_margin.y;
    }
    if !env.order.is_empty() {
        height += m.footer_padding;
    }
    let view = Rect {
        x: sx - m.diagram_margin_x,
        y: sy - m.diagram_margin_y - band,
        width: ex - sx + 2.0 * m.diagram_margin_x,
        height,
    };
    layout.bounds = enclose(view, &layout);
    (layout, env.warnings.into_inner())
}

/// Deprecated alias of core's `MATH_NOT_RENDERED`, given next to it (or next to
/// `ASCII_DROPPED` for math, in text output) when a label shows a `$$…$$` pair as written.
pub const SEQUENCE_MATH: &str = "SEQUENCE_MATH";

/// Whether a label shows a `$$…$$` pair as written (no run is a box in naiad).
fn shows_math(label: &LabelBox) -> bool {
    let text = label
        .lines
        .iter()
        .map(|l| l.iter().map(|r| r.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n");
    text.find("$$")
        .is_some_and(|at| text[at + 2..].contains("$$"))
}
