// Ported from @mermaid-js/diagram-zenuml 13.0.0-beta.1, `src/layout/layout.ts`, `measure.ts`,
// `types.ts` and the `px` units of `src/layout/index.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The ZenUML layout: participant columns, then the statement rows, then the bounds. Every
//! measure is in px.

mod columns;
mod metrics;
mod rows;

use naiad_core::jsnum;
use naiad_core::preprocess::js_trim;
use naiad_core::text::{Font, LabelBox, LabelOptions, LabelSource, Measurer, layout_label_with};
use naiad_core::theme::Theme;

use crate::config::ZenumlConfig;
use crate::model::ZenumlModel;

pub(crate) use columns::GLYPH_KINDS;
pub use metrics::Metrics;

/// A rectangle: its corner and size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The measuring context: the theme's fonts and inline spans, and the render's measurer.
pub(crate) struct Ctx<'a> {
    pub theme: &'a Theme,
    pub measurer: &'a dyn Measurer,
}

/// The four fonts the diagram draws with.
pub(crate) struct Fonts {
    pub main: Font,
    pub small: Font,
    pub bold: Font,
    pub title: Font,
}

const WEIGHT_NORMAL: u16 = 400;
const WEIGHT_BOLD: u16 = 700;

impl Ctx<'_> {
    /// `measureText`: the label read as upstream reads it, laid out in `font` within
    /// `max_width`.
    pub fn measure(&self, text: &str, font: &Font, max_width: f64) -> LabelBox {
        let source: LabelSource = self.theme.read_label(text, false);
        layout_label_with(
            &source.text,
            font,
            max_width,
            self.measurer,
            LabelOptions {
                inline: Some(self.theme.inline()),
                markup: source.markup,
                ..LabelOptions::default()
            },
        )
    }

    /// `measureText` with no width limit.
    pub fn measure_free(&self, text: &str, font: &Font) -> LabelBox {
        self.measure(text, font, f64::INFINITY)
    }

    /// `zenumlFonts` in px: the family and size from the theme.
    pub fn fonts(&self) -> Fonts {
        let family = self.theme.value("fontFamily");
        let base = self.theme.number("fontSize");
        let size = if base.is_finite() && base > 0.0 {
            base
        } else {
            14.0
        };
        let small = jsnum::max(11.0, jsnum::round(size * 0.85));
        let title = jsnum::round(size * 1.25);
        let font = |size: f64, weight: u16| Font {
            family: family.clone(),
            size,
            weight,
        };
        Fonts {
            main: font(size, WEIGHT_NORMAL),
            small: font(small, WEIGHT_NORMAL),
            bold: font(size, WEIGHT_BOLD),
            title: font(title, WEIGHT_BOLD),
        }
    }
}

/// A participant column, measured and then placed. Its top, bottom and lifeline are set once
/// the rows are laid out.
#[derive(Debug, Clone)]
pub struct Participant {
    pub id: String,
    pub ast: String,
    pub kind: &'static str,
    pub is_implicit_starter: bool,
    pub color: Option<String>,
    pub x: f64,
    pub centre_x: f64,
    pub width: f64,
    pub height: f64,
    pub top_y: f64,
    pub bottom_y: f64,
    pub lifeline_top_y: f64,
    pub label_box: LabelBox,
    pub glyph_band: Option<f64>,
    pub stereotype_box: Option<LabelBox>,
    pub badge_box: Option<LabelBox>,
}

/// A group's box around its participants.
#[derive(Debug, Clone)]
pub struct Group {
    pub id: String,
    pub ast: String,
    pub rect: Rect,
    pub label_box: Option<LabelBox>,
    pub color: Option<String>,
}

/// The arrowhead of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrowHead {
    Filled,
    Open,
}

/// A self message's loop: how far right it reaches and how far down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelfLoop {
    pub right: f64,
    pub bottom: f64,
}

/// A message between two participants, with its label.
#[derive(Debug, Clone)]
pub struct Message {
    pub kind: &'static str,
    pub ast: String,
    pub from_x: f64,
    pub to_x: f64,
    pub y: f64,
    pub self_loop: Option<SelfLoop>,
    pub label: String,
    pub label_box: LabelBox,
    pub label_x: f64,
    pub label_y: f64,
    pub dashed: bool,
    pub arrow_head: ArrowHead,
    pub sequence_number: Option<u32>,
}

/// An activation bar on a participant's lifeline.
#[derive(Debug, Clone)]
pub struct Activation {
    pub depth: usize,
    pub rect: Rect,
    pub ast: String,
}

/// A comment note above a statement.
#[derive(Debug, Clone)]
pub struct Comment {
    pub ast: String,
    pub rect: Rect,
    pub label_box: LabelBox,
}

/// A fragment's guard, after its tab (`[condition]`).
#[derive(Debug, Clone)]
pub struct Guard {
    pub label_box: LabelBox,
    pub x: f64,
    pub y: f64,
}

/// A fragment section: its divider line, and its label when it has one.
#[derive(Debug, Clone)]
pub struct FragmentSection {
    pub ast: String,
    pub y: f64,
    pub label_box: Option<LabelBox>,
    pub label_x: f64,
    pub label_y: f64,
}

/// A fragment frame around its statements.
#[derive(Debug, Clone)]
pub struct Fragment {
    pub ast: String,
    pub fragment: &'static str,
    pub rect: Rect,
    pub tab_rect: Rect,
    pub tab_box: LabelBox,
    pub guard: Option<Guard>,
    pub sections: Vec<FragmentSection>,
}

/// A `ref` box spanning its participants.
#[derive(Debug, Clone)]
pub struct Reference {
    pub ast: String,
    pub rect: Rect,
    pub tab_rect: Rect,
    pub tab_box: LabelBox,
    pub label_box: LabelBox,
}

/// A divider line across the diagram with its label box.
#[derive(Debug, Clone)]
pub struct Divider {
    pub ast: String,
    pub y: f64,
    pub x1: f64,
    pub x2: f64,
    pub label_rect: Rect,
    pub label_box: LabelBox,
}

/// The diagram title, centred over the content.
#[derive(Debug, Clone)]
pub struct Title {
    pub label_box: LabelBox,
    pub x: f64,
    pub y: f64,
}

/// A laid-out ZenUML diagram in px.
#[derive(Debug, Clone)]
pub struct Layout {
    pub participants: Vec<Participant>,
    pub groups: Vec<Group>,
    pub messages: Vec<Message>,
    pub activations: Vec<Activation>,
    pub comments: Vec<Comment>,
    pub fragments: Vec<Fragment>,
    pub refs: Vec<Reference>,
    pub dividers: Vec<Divider>,
    pub title: Option<Title>,
    pub mirror_actors: bool,
    pub bounds: Rect,
}

/// The bounding box of everything added (upstream's `RectUnion`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct RectUnion {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl RectUnion {
    pub fn new() -> Self {
        RectUnion {
            x0: f64::INFINITY,
            y0: f64::INFINITY,
            x1: f64::NEG_INFINITY,
            y1: f64::NEG_INFINITY,
        }
    }

    pub fn add(&mut self, r: Rect) {
        self.x0 = jsnum::min(self.x0, r.x);
        self.y0 = jsnum::min(self.y0, r.y);
        self.x1 = jsnum::max(self.x1, r.x + r.width);
        self.y1 = jsnum::max(self.y1, r.y + r.height);
    }

    pub fn rect(&self) -> Rect {
        Rect {
            x: self.x0,
            y: self.y0,
            width: self.x1 - self.x0,
            height: self.y1 - self.y0,
        }
    }
}

/// Upstream's `rectFromBounds`: a rectangle from its two corners, never negative in size.
pub(crate) fn rect_from_bounds(x1: f64, y1: f64, x2: f64, y2: f64) -> Rect {
    Rect {
        x: x1,
        y: y1,
        width: jsnum::max(0.0, x2 - x1),
        height: jsnum::max(0.0, y2 - y1),
    }
}

/// The rectangle of a union, or the fallback box when its corner is not finite.
fn finite_rect(u: &RectUnion, fallback_w: f64, fallback_h: f64) -> Rect {
    let r = u.rect();
    if !r.x.is_finite() || !r.y.is_finite() {
        return Rect {
            x: 0.0,
            y: 0.0,
            width: fallback_w,
            height: fallback_h,
        };
    }
    r
}

/// Lays out a parsed model.
pub fn layout_zenuml(model: &ZenumlModel, config: &ZenumlConfig, ctx: &Ctx<'_>) -> Layout {
    let m = Metrics::new(config, ctx.theme);
    let fonts = ctx.fonts();
    let title_text = js_trim(model.title.as_deref().unwrap_or("")).to_owned();
    let title_box = (!title_text.is_empty()).then(|| ctx.measure_free(&title_text, &fonts.title));
    let title_band = title_box.as_ref().map_or(0.0, |b| b.height + m.title_gap_y);
    let cols = columns::layout_columns(model, &fonts, &m, ctx);
    let group_top_y = title_band;
    let header_top_y = group_top_y + cols.group_header_height;
    let rows_start_y = header_top_y + cols.header_height + m.first_row_gap;
    let mut rows = rows::layout_rows(&model.statements, &cols, &fonts, &m, ctx, rows_start_y);
    let has_content = !cols.columns.is_empty() || !model.statements.is_empty();
    let lifeline_bottom_y = if has_content {
        jsnum::max(
            rows.end_y,
            header_top_y + cols.header_height + m.footer_gap_y,
        )
    } else {
        m.empty_height
    };
    let mut participants = columns::build_participants(
        &cols.columns,
        &rows.created_y,
        header_top_y,
        lifeline_bottom_y,
    );
    let max_footer_h = if m.mirror_actors {
        participants
            .iter()
            .filter(|p| !p.is_implicit_starter)
            .fold(0.0, |acc, p| jsnum::max(acc, p.height))
    } else {
        0.0
    };
    let group_bottom_y = lifeline_bottom_y + max_footer_h + m.group_pad_bottom;
    let groups = columns::build_groups(&cols, &participants, group_top_y, group_bottom_y, &m);
    let mut raw = content_extent(&participants, &groups, &rows, m.mirror_actors);
    let content = finite_rect(&raw, m.empty_width, m.empty_height);
    let dividers = stretch_dividers(
        std::mem::take(&mut rows.dividers),
        content.x,
        content.x + content.width,
    );
    let title = title_box.map(|tb| {
        let cx = content.x + content.width / 2.0;
        let cy = tb.height / 2.0;
        raw.add(Rect {
            x: cx - tb.width / 2.0,
            y: cy - tb.height / 2.0,
            width: tb.width,
            height: tb.height,
        });
        Title {
            label_box: tb,
            x: cx,
            y: cy,
        }
    });
    for d in &dividers {
        raw.add(rect_from_bounds(
            d.x1,
            d.label_rect.y,
            d.x2,
            d.label_rect.y + d.label_rect.height,
        ));
    }
    let final_rect = finite_rect(&raw, m.empty_width, m.empty_height);
    let bounds = Rect {
        x: (final_rect.x - m.diagram_margin_x).floor(),
        y: (final_rect.y - m.diagram_margin_y).floor(),
        width: jsnum::max(1.0, (final_rect.width + 2.0 * m.diagram_margin_x).ceil()),
        height: jsnum::max(1.0, (final_rect.height + 2.0 * m.diagram_margin_y).ceil()),
    };
    Layout {
        participants: std::mem::take(&mut participants),
        groups,
        messages: rows.messages,
        activations: rows.activations,
        comments: rows.comments,
        fragments: rows.fragments,
        refs: rows.refs,
        dividers,
        title,
        mirror_actors: m.mirror_actors,
        bounds,
    }
}

/// Every drawn box's union (`computeContentExtent`).
fn content_extent(
    participants: &[Participant],
    groups: &[Group],
    rows: &rows::Rows,
    mirror_actors: bool,
) -> RectUnion {
    let mut u = RectUnion::new();
    for p in participants {
        u.add(rect_from_bounds(p.x, p.top_y, p.x + p.width, p.bottom_y));
        if mirror_actors && !p.is_implicit_starter {
            u.add(Rect {
                x: p.x,
                y: p.bottom_y,
                width: p.width,
                height: p.height,
            });
        }
    }
    for g in groups {
        u.add(g.rect);
    }
    for a in &rows.activations {
        u.add(a.rect);
    }
    for c in &rows.comments {
        u.add(c.rect);
    }
    for f in &rows.fragments {
        u.add(f.rect);
        u.add(f.tab_rect);
    }
    for r in &rows.refs {
        u.add(r.rect);
    }
    for d in &rows.dividers {
        u.add(rect_from_bounds(
            d.x1,
            d.label_rect.y,
            d.x2,
            d.label_rect.y + d.label_rect.height,
        ));
    }
    for msg in &rows.messages {
        let mut right = jsnum::max(msg.from_x, msg.to_x);
        if let Some(sl) = msg.self_loop {
            right = jsnum::max(right, sl.right);
        }
        let left = jsnum::min(msg.from_x, msg.to_x);
        let bottom = msg.self_loop.map_or(msg.y, |sl| sl.bottom);
        u.add(rect_from_bounds(left, msg.y, right, bottom));
        u.add(Rect {
            x: msg.label_x - msg.label_box.width / 2.0,
            y: msg.label_y - msg.label_box.height / 2.0,
            width: msg.label_box.width,
            height: msg.label_box.height,
        });
    }
    u
}

/// Widens each divider to the content's width (`stretchDividers`).
fn stretch_dividers(dividers: Vec<Divider>, x1: f64, x2: f64) -> Vec<Divider> {
    dividers
        .into_iter()
        .map(|mut d| {
            let left = jsnum::min(d.x1, x1);
            let right = jsnum::max(d.x2, x2);
            let cx = (left + right) / 2.0;
            d.x1 = left;
            d.x2 = right;
            d.label_rect.x = cx - d.label_rect.width / 2.0;
            d
        })
        .collect()
}
