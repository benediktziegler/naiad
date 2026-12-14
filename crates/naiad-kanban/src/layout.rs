// Ported from @mermaid-js/diagram-kanban 13.0.0-beta.5, `src/layout/layout.ts`,
// `src/layout/metrics.ts`, `src/layout/extent.ts` and `src/layout/adapter.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The kanban layout: columns side by side, each a stack of cards under its title, in v12's
//! geometry. It lays out in px for SVG, or in text cells with lengths of its own.

use naiad_core::jsnum;
use naiad_core::text::{Font, LabelBox, LabelOptions, Measurer, layout_label_with};
use naiad_core::theme::Theme;

use naiad_core::preprocess::js_trim;

use crate::config::{KanbanConfig, MIN_WRAP, WRAP_INSET};
use crate::model::{KanbanModel, PriorityKind, is_bar_priority};

/// The layout's lengths, in its units.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Lengths {
    title_inset: f64,
    column_gap: f64,
    title_row: f64,
    card_inset: f64,
    card_gap: f64,
    wrap_inset: f64,
    min_wrap: f64,
    label_inset: f64,
    icon_gap: f64,
    card_pad_y: f64,
    stack_end: f64,
    stack_min: f64,
    radius: f64,
    bar_inset_x: f64,
    bar_inset_y: f64,
    bar_width: f64,
    stroke: f64,
}

/// v12's px lengths (`KANBAN_METRICS`).
const PX: Lengths = Lengths {
    title_inset: 20.0,
    column_gap: 5.0,
    title_row: 25.0,
    card_inset: 15.0,
    card_gap: 5.0,
    wrap_inset: WRAP_INSET,
    min_wrap: MIN_WRAP,
    label_inset: 10.0,
    icon_gap: 6.0,
    card_pad_y: 10.0,
    stack_end: 30.0,
    stack_min: 50.0,
    radius: 5.0,
    bar_inset_x: 2.0,
    bar_inset_y: 2.0,
    bar_width: 4.0,
    stroke: 1.0,
};

/// The lengths in cells, for the text output (`KANBAN_CELL_METRICS`).
const CELLS: Lengths = Lengths {
    title_inset: 6.0,
    column_gap: 1.0,
    title_row: 1.0,
    card_inset: 4.0,
    card_gap: 0.0,
    wrap_inset: 8.0,
    min_wrap: 1.0,
    label_inset: 2.0,
    icon_gap: 0.0,
    card_pad_y: 1.0,
    stack_end: 2.0,
    stack_min: 3.0,
    radius: 0.0,
    bar_inset_x: 0.0,
    bar_inset_y: 0.0,
    bar_width: 1.0,
    stroke: 0.0,
};

/// How the ticket row adds to a card.
#[derive(Debug, Clone, Copy)]
struct MetaRow {
    grow: f64,
    lift: f64,
}

const PX_META_ROW: MetaRow = MetaRow {
    grow: 0.5,
    lift: 0.25,
};

const CELL_META_ROW: MetaRow = MetaRow {
    grow: 1.0,
    lift: 0.0,
};

/// A card whose ticket and assignee do not fit side by side stacks them, in either unit.
const STACKED_META_ROW: MetaRow = MetaRow {
    grow: 1.0,
    lift: 0.0,
};

/// A one-line title, measured for the room a one-line title leaves in the title row.
const TITLE_PROBE: &str = "M";

/// v12 places every column's top at `−COLUMN_TOP × W`.
const COLUMN_TOP: f64 = 1.5;

/// Labels are drawn in the theme font at normal weight.
pub const FONT_WEIGHT: u16 = 400;

/// Px per text cell, across and down (core's cell profile).
const CELL_PX: (f64, f64) = (8.0, 16.0);

/// A rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[allow(missing_docs)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    fn inflate(self, by: f64) -> Self {
        Self {
            x: self.x - by,
            y: self.y - by,
            width: self.width + 2.0 * by,
            height: self.height + 2.0 * by,
        }
    }
}

/// A laid-out label and its box's top left corner.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The box.
    pub rect: Rect,
    /// The label.
    pub text: LabelBox,
}

/// A laid-out icon: its square slot and the reference written for it.
#[derive(Debug, Clone, PartialEq)]
pub struct IconLayout {
    /// The slot.
    pub rect: Rect,
    /// The icon as written.
    pub reference: String,
}

/// A laid-out column.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnLayout {
    /// The column's item, an index into the model's items.
    pub item: usize,
    /// Its place from 1, left to right.
    pub ordinal: usize,
    /// The column's box.
    pub rect: Rect,
    /// Its title.
    pub title: Option<Placed>,
    /// Its icon.
    pub icon: Option<IconLayout>,
}

/// A card's priority bar: a vertical line.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    /// Its x.
    pub x: f64,
    /// Its top.
    pub y1: f64,
    /// Its bottom.
    pub y2: f64,
    /// Its stroke width.
    pub width: f64,
    /// The priority.
    pub priority: String,
}

/// A laid-out card.
#[derive(Debug, Clone, PartialEq)]
pub struct CardLayout {
    /// The card's item, an index into the model's items.
    pub item: usize,
    /// Its column, from 0.
    pub column: usize,
    /// Its place in the column, from 0.
    pub index: usize,
    /// The card's box.
    pub rect: Rect,
    /// Its title.
    pub title: Option<Placed>,
    /// Its ticket.
    pub ticket: Option<Placed>,
    /// Its assignee, right-aligned.
    pub assignee: Option<Placed>,
    /// Its priority bar.
    pub bar: Option<Bar>,
    /// Its icon.
    pub icon: Option<IconLayout>,
}

/// A laid-out board.
#[derive(Debug, Clone, PartialEq)]
pub struct KanbanLayout {
    /// Laid out in text cells rather than px.
    pub cells: bool,
    /// The font labels were measured in.
    pub font: Font,
    /// A column's width.
    pub section_width: f64,
    /// The title row every column shares.
    pub title_row: f64,
    /// The corner radius.
    pub radius: f64,
    /// The outline width of a card.
    pub stroke: f64,
    /// The outline width of a column: the theme's `kanbanColumnStrokeWidth` in px, a cell in
    /// cells.
    pub column_stroke: f64,
    /// The columns, left to right.
    pub columns: Vec<ColumnLayout>,
    /// The cards, column by column.
    pub cards: Vec<CardLayout>,
    /// Everything drawn, padded.
    pub bounds: Rect,
}

impl KanbanLayout {
    /// The first number the SVG would write that is not finite, in writing order.
    pub fn first_non_finite(&self) -> Option<f64> {
        let b = &self.bounds;
        let view = [b.x, b.y, b.width.ceil(), b.height.ceil()];
        let rect = |r: &Rect| [r.x, r.y, r.width, r.height];
        let columns = self.columns.iter().flat_map(|c| rect(&c.rect));
        let cards = self.cards.iter().flat_map(|c| rect(&c.rect));
        view.into_iter()
            .chain(columns)
            .chain(cards)
            .find(|v| !v.is_finite())
    }
}

struct Env<'a> {
    lengths: Lengths,
    meta: MetaRow,
    section_width: f64,
    padding: f64,
    font: Font,
    cells: bool,
    measurer: &'a dyn Measurer,
    theme: &'a Theme,
    /// Whether icons are drawn (not in cells).
    draw_icons: bool,
    /// A one-line icon's side.
    icon_size: f64,
    /// The least title width an icon beside it leaves room for.
    icon_min_title: f64,
    /// What a one-line title leaves of the title row.
    title_room: f64,
}

impl Env<'_> {
    fn measure(&self, text: Option<&str>, wrap: f64, markdown: bool) -> Option<LabelBox> {
        let source = self.theme.read_label(text?, markdown);
        let label = layout_label_with(
            &source.text,
            &self.font,
            wrap,
            self.measurer,
            LabelOptions {
                inline: Some(self.theme.inline()),
                markup: source.markup,
                ..LabelOptions::default()
            },
        );
        (!label.lines.is_empty()).then_some(label)
    }
}

/// An item's icon slot as measured.
#[derive(Debug, Clone)]
struct IconSlot {
    size: f64,
    reference: String,
    /// Whether the icon sits beside the title rather than above it.
    beside: bool,
}

/// An item's title and icon, measured together.
#[derive(Debug, Clone, Default)]
struct Header {
    title: Option<LabelBox>,
    icon: Option<IconSlot>,
    height: f64,
}

/// What a header is measured from.
struct HeaderSource<'m> {
    title: &'m str,
    markdown: bool,
    icon: Option<&'m str>,
}

/// Where a header is placed.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Align {
    Left,
    Centre,
}

/// Measures an item's title together with its icon slot. When `room` holds a one-line square
/// icon, `iconGap` and at least one probe character of title, the icon sits beside the title and
/// the title wraps in the remaining width; in a very narrow box it stacks above the title and
/// shrinks to fit `room` so neither overflows.
fn measure_header(env: &Env<'_>, source: &HeaderSource<'_>, room: f64) -> Header {
    let Some(icon) = source.icon.filter(|_| env.draw_icons) else {
        let title = env.measure(Some(source.title), room, source.markdown);
        let height = height_of(title.as_ref());
        return Header {
            title,
            icon: None,
            height,
        };
    };
    let gap = env.lengths.icon_gap;
    let slot = env.icon_size + gap;
    let beside = room >= slot + env.icon_min_title;
    let size = if beside {
        env.icon_size
    } else {
        jsnum::min(env.icon_size, room)
    };
    let title = env.measure(
        Some(source.title),
        if beside { room - slot } else { room },
        source.markdown,
    );
    let height = match &title {
        Some(t) if beside => jsnum::max(t.height, size),
        Some(t) => size + gap + t.height,
        None => size,
    };
    Header {
        title,
        icon: Some(IconSlot {
            size,
            reference: icon.to_owned(),
            beside,
        }),
        height,
    }
}

/// Places a measured header left-aligned at `anchor` or centred on `anchor`, starting at `y`.
fn place_header(
    header: Header,
    anchor: f64,
    y: f64,
    gap: f64,
    align: Align,
) -> (Option<Placed>, Option<IconLayout>) {
    let start = |width: f64| {
        if align == Align::Centre {
            anchor - width / 2.0
        } else {
            anchor
        }
    };
    let Some(icon) = header.icon else {
        return (
            header.title.map(|t| {
                let x = start(t.width);
                placed(t, x, y)
            }),
            None,
        );
    };
    let slot = |x: f64, y: f64| IconLayout {
        rect: Rect {
            x,
            y,
            width: icon.size,
            height: icon.size,
        },
        reference: icon.reference.clone(),
    };
    let Some(title) = header.title else {
        return (None, Some(slot(start(icon.size), y)));
    };
    if icon.beside {
        let icon_x = start(icon.size + gap + title.width);
        let title_x = icon_x + icon.size + gap;
        return (Some(placed(title, title_x, y)), Some(slot(icon_x, y)));
    }
    let title_x = start(title.width);
    let icon_x = start(icon.size);
    (
        Some(placed(title, title_x, y + icon.size + gap)),
        Some(slot(icon_x, y)),
    )
}

fn height_of(label: Option<&LabelBox>) -> f64 {
    label.map_or(0.0, |l| l.height)
}

fn placed(text: LabelBox, x: f64, y: f64) -> Placed {
    Placed {
        rect: Rect {
            x,
            y,
            width: text.width,
            height: text.height,
        },
        text,
    }
}

/// A card's input: its item and what the layout draws of it.
struct CardInput<'m> {
    item: usize,
    title: &'m str,
    markdown: bool,
    icon: Option<&'m str>,
    ticket: Option<&'m str>,
    assigned: Option<&'m str>,
    priority: Option<&'m str>,
}

/// Lays out `model` in px (`cells` false) or in text cells, with `font` and `measurer`;
/// labels give their inline span warnings to `inline`.
/// Returns the layout and the `KANBAN_CONFIG_IGNORED` warnings (path, message), in
/// upstream's order.
pub fn layout_kanban(
    model: &KanbanModel,
    config: &KanbanConfig,
    font: Font,
    measurer: &dyn Measurer,
    cells: bool,
    theme: &Theme,
) -> (KanbanLayout, Vec<(String, String)>) {
    let (asked, padding_px, ignored) = config.lengths();
    let mut warnings: Vec<(String, String)> =
        ignored.into_iter().map(|w| (w.path, w.message)).collect();
    let (lengths, meta) = if cells {
        (CELLS, CELL_META_ROW)
    } else {
        (PX, PX_META_ROW)
    };
    let from_px = |px: f64, scale: f64| {
        if cells {
            jsnum::max(0.0, jsnum::round(px / scale))
        } else {
            jsnum::max(0.0, px)
        }
    };
    // `W`: the config's, at least what leaves card labels `minWrap` to wrap at.
    let mut section_width = from_px(asked, CELL_PX.0);
    let least = lengths.wrap_inset + lengths.min_wrap;
    if section_width < least {
        let px = least * if cells { CELL_PX.0 } else { 1.0 };
        let message = format!(
            "Ignored kanban.sectionWidth: a column narrower than {} {} ({} px) leaves its cards no width; using {}",
            jsnum::to_string(least),
            if cells { "cells" } else { "px" },
            jsnum::to_string(px),
            jsnum::to_string(least)
        );
        let path = "kanban.sectionWidth".to_owned();
        match warnings.iter().position(|(p, _)| *p == path) {
            Some(at) => warnings[at].1 = message,
            None => warnings.insert(0, (path, message)),
        }
        section_width = least;
    }
    let mut env = Env {
        lengths,
        meta,
        section_width,
        padding: from_px(padding_px, CELL_PX.0),
        font,
        cells,
        measurer,
        theme,
        draw_icons: !cells,
        icon_size: 0.0,
        icon_min_title: lengths.min_wrap,
        title_room: 0.0,
    };
    // A one-line title: the icon's square slot, the least title width beside it, and the room a
    // one-line title leaves in the title row.
    let probe = env.measure(
        Some(TITLE_PROBE),
        section_width - lengths.title_inset,
        false,
    );
    let line = height_of(probe.as_ref());
    env.icon_size = line;
    env.icon_min_title = probe.map_or(lengths.min_wrap, |p| p.width);
    env.title_room = jsnum::max(0.0, lengths.title_row - line);
    (lay_out(&env, model), warnings)
}

fn lay_out(env: &Env<'_>, model: &KanbanModel) -> KanbanLayout {
    let l = env.lengths;
    let w = env.section_width;
    let top = -COLUMN_TOP * w;
    let columns_in: Vec<(usize, Vec<CardInput<'_>>)> = model
        .columns
        .iter()
        .filter(|c| c.item < model.items.len())
        .map(|c| {
            let cards = c
                .cards
                .iter()
                .filter_map(|&k| {
                    let card = model.items.get(k)?;
                    Some(CardInput {
                        item: k,
                        title: &card.label,
                        markdown: card.markdown,
                        icon: card.icon.as_deref().map(js_trim).filter(|i| !i.is_empty()),
                        ticket: card.ticket.as_deref(),
                        assigned: card.assigned.as_deref(),
                        priority: card
                            .priority
                            .as_deref()
                            .filter(|_| card.priority_kind != Some(PriorityKind::Other)),
                    })
                })
                .collect();
            (c.item, cards)
        })
        .collect();
    // Headers first: the tallest sets the row every column shares.
    let headers: Vec<Header> = columns_in
        .iter()
        .map(|(item, _)| {
            let c = &model.items[*item];
            measure_header(
                env,
                &HeaderSource {
                    title: &c.label,
                    markdown: c.markdown,
                    icon: c.icon.as_deref().map(js_trim).filter(|i| !i.is_empty()),
                },
                w - l.title_inset,
            )
        })
        .collect();
    let title_row = headers
        .iter()
        .map(|h| h.height + env.title_room)
        .fold(l.title_row, jsnum::max);
    let mut columns = Vec::with_capacity(columns_in.len());
    let mut cards = Vec::new();
    for (k, ((item, sources), header)) in columns_in.iter().zip(headers).enumerate() {
        // v12 centres column k (from 1) at `W·k + 5(k − 1)`.
        let left = w / 2.0 + k as f64 * (w + l.column_gap);
        let centre = left + w / 2.0;
        let stack_top = top + title_row;
        let mut y = stack_top;
        for (i, source) in sources.iter().enumerate() {
            let laid = card_of(env, source, k, i, centre, y);
            y += laid.rect.height + l.card_gap;
            cards.push(laid);
        }
        let height = jsnum::max(y - stack_top + l.stack_end, l.stack_min) + title_row - l.title_row;
        let (title, icon) = place_header(header, centre, top, l.icon_gap, Align::Centre);
        columns.push(ColumnLayout {
            item: *item,
            ordinal: k + 1,
            rect: Rect {
                x: left,
                y: top,
                width: w,
                height,
            },
            title,
            icon,
        });
    }
    let column_stroke = if env.cells {
        l.stroke
    } else {
        env.theme.number("kanbanColumnStrokeWidth")
    };
    let mut laid = KanbanLayout {
        cells: env.cells,
        font: env.font.clone(),
        section_width: w,
        title_row,
        radius: l.radius,
        stroke: l.stroke,
        column_stroke,
        columns,
        cards,
        bounds: Rect::default(),
    };
    laid.bounds = union(&drawn_rects(&laid)).inflate(env.padding);
    laid
}

/// One card, its top at `top`, centred on `centre`.
fn card_of(
    env: &Env<'_>,
    source: &CardInput<'_>,
    column: usize,
    index: usize,
    centre: f64,
    top: f64,
) -> CardLayout {
    let l = env.lengths;
    let wrap = env.section_width - l.wrap_inset;
    let header = measure_header(
        env,
        &HeaderSource {
            title: source.title,
            markdown: source.markdown,
            icon: source.icon,
        },
        wrap,
    );
    let ticket = env.measure(source.ticket, wrap, false);
    let assignee = env.measure(source.assigned, wrap, false);
    let width = env.section_width - l.card_inset;
    let left = centre - width / 2.0;
    let stacked = match (&ticket, &assignee) {
        (Some(t), Some(a)) => t.width + a.width >= width - 2.0 * l.label_inset,
        _ => false,
    };
    let meta = if stacked { STACKED_META_ROW } else { env.meta };
    let meta_row = if stacked {
        height_of(ticket.as_ref()) + height_of(assignee.as_ref())
    } else {
        jsnum::max(height_of(ticket.as_ref()), height_of(assignee.as_ref()))
    };
    let height = header.height + 2.0 * l.card_pad_y + meta_row * meta.grow;
    let title_top = top + l.card_pad_y - meta_row * meta.lift;
    let meta_top = title_top + header.height;
    let bar = source.priority.filter(|p| is_bar_priority(p)).map(|p| Bar {
        x: left + l.bar_inset_x,
        y1: top + l.bar_inset_y,
        y2: top + height - l.bar_inset_y,
        width: l.bar_width,
        priority: p.to_owned(),
    });
    let ticket_height = height_of(ticket.as_ref());
    let (title, icon) = place_header(
        header,
        left + l.label_inset,
        title_top,
        l.icon_gap,
        Align::Left,
    );
    CardLayout {
        item: source.item,
        column,
        index,
        rect: Rect {
            x: left,
            y: top,
            width,
            height,
        },
        title,
        icon,
        ticket: ticket.map(|t| placed(t, left + l.label_inset, meta_top)),
        assignee: assignee.map(|a| {
            let x = left + width - l.label_inset - a.width;
            let y = if stacked {
                meta_top + ticket_height
            } else {
                meta_top
            };
            placed(a, x, y)
        }),
        bar,
    }
}

/// Every drawn part's box, outlines included.
fn drawn_rects(layout: &KanbanLayout) -> Vec<Rect> {
    let half = layout.stroke / 2.0;
    let column_half = layout.column_stroke / 2.0;
    let mut out = Vec::new();
    for c in &layout.columns {
        out.push(c.rect.inflate(column_half));
        if let Some(t) = &c.title {
            out.push(t.rect);
        }
        if let Some(i) = &c.icon {
            out.push(i.rect);
        }
    }
    for c in &layout.cards {
        out.push(c.rect.inflate(half));
        for label in [&c.title, &c.ticket, &c.assignee].into_iter().flatten() {
            out.push(label.rect);
        }
        if let Some(i) = &c.icon {
            out.push(i.rect);
        }
        if let Some(b) = &c.bar {
            out.push(Rect {
                x: b.x - b.width / 2.0,
                y: b.y1,
                width: b.width,
                height: b.y2 - b.y1,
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
