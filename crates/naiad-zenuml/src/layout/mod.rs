// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/layout/layout.ts`, `types.ts` and the `px`
// units of `src/layout/index.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The ZenUML layout: participant columns, then the statement rows in ZenUML Core's vertical
//! layout, then the right edge and the bounds. Every measure is in px.

mod columns;
mod compat;
mod core;
mod measure;
mod metrics;
mod reserved;
mod right_edge;
mod rows;

use naiad_core::jsnum;
use naiad_core::preprocess::js_trim;
use naiad_core::text::LabelBox;

use crate::config::ZenumlConfig;
use crate::model::ZenumlModel;

pub(crate) use columns::is_glyph_kind;
pub(crate) use core::ref_body_offset;
pub(crate) use measure::{CommentBox, CommentRun, Ctx, FragmentText};
pub use metrics::Metrics;
pub(crate) use metrics::{
    COMMENT_FONT_ASCENT, CORE_FRAME_HEADER, CORE_SELF_CALL_ASYNC, CORE_SELF_CALL_SYNC,
    DIVIDER_BOX_HEIGHT, DIVIDER_PADDING_X, FRAGMENT_TAB_HEIGHT, FRAME_STROKE, FRAME_TAB_CUT,
    GROUP_BORDER_HALF, HEAD_HALF_WIDTH, HEAD_LENGTH, LIFELINE_STROKE, MESSAGE_STROKE,
    PARTICIPANT_EMOJI_WIDTH,
};

/// A rectangle: its corner and size.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A participant: its measured column and where it is placed.
#[derive(Debug, Clone)]
pub(crate) struct Participant {
    pub id: String,
    pub ast: String,
    pub kind: &'static str,
    pub is_implicit_starter: bool,
    pub color: Option<String>,
    pub created_by: Option<String>,
    pub label_box: LabelBox,
    pub label_width: f64,
    /// The glyph of the emoji written before the name, when it has its own row.
    pub emoji: Option<String>,
    pub reserved_icon: bool,
    pub stereotype_box: Option<LabelBox>,
    pub badge_box: Option<LabelBox>,
    pub glyph_band: Option<f64>,
    pub width: f64,
    pub slot_width: f64,
    pub height: f64,
    pub x: f64,
    pub center_x: f64,
    pub top_y: f64,
    pub bottom_y: f64,
    pub lifeline_top_y: f64,
    pub created_y: Option<f64>,
}

impl Participant {
    /// A participant with nothing set but its label.
    pub fn blank(label_box: LabelBox) -> Self {
        Participant {
            id: String::new(),
            ast: String::new(),
            kind: "participant",
            is_implicit_starter: false,
            color: None,
            created_by: None,
            label_box,
            label_width: 0.0,
            emoji: None,
            reserved_icon: false,
            stereotype_box: None,
            badge_box: None,
            glyph_band: None,
            width: 0.0,
            slot_width: 0.0,
            height: 0.0,
            x: 0.0,
            center_x: 0.0,
            top_y: 0.0,
            bottom_y: 0.0,
            lifeline_top_y: 0.0,
            created_y: None,
        }
    }
}

/// A group of participants.
#[derive(Debug, Clone)]
pub(crate) struct Group {
    pub id: String,
    pub ast: String,
    pub rect: Rect,
    pub label: Option<String>,
    pub color: Option<String>,
}

/// A message's number badge.
#[derive(Debug, Clone)]
pub(crate) struct SequenceBadge {
    pub text: String,
    pub rect: Rect,
}

/// A self call's loop.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SelfLoop {
    pub right: f64,
    pub bottom: f64,
}

/// The variable a self call assigns to.
#[derive(Debug, Clone)]
pub(crate) struct SelfAssignment {
    pub name: String,
    pub equals_x: f64,
    pub signature_x: f64,
}

/// A laid-out message.
#[derive(Debug, Clone)]
pub(crate) struct Message {
    pub kind: &'static str,
    pub ast: String,
    pub from: String,
    pub to: String,
    pub from_x: f64,
    pub to_x: f64,
    pub y: f64,
    pub core_self_top: Option<f64>,
    pub self_loop: Option<SelfLoop>,
    pub label: String,
    pub return_type: Option<String>,
    pub self_assignment: Option<SelfAssignment>,
    pub label_box: LabelBox,
    pub label_x: f64,
    pub label_y: f64,
    pub dashed: bool,
    pub arrow_head: &'static str,
    pub sequence_badge: Option<SequenceBadge>,
}

/// An occurrence bar.
#[derive(Debug, Clone)]
pub(crate) struct Activation {
    pub depth: usize,
    pub rect: Rect,
    pub ast: String,
}

/// A comment above a statement.
#[derive(Debug, Clone)]
pub(crate) struct Comment {
    pub ast: String,
    pub rect: Rect,
    pub label_box: CommentBox,
    pub baseline: f64,
    pub line_height: f64,
}

/// A divider between two sections of a fragment.
#[derive(Debug, Clone)]
pub(crate) struct FragmentSectionLine {
    pub ast: Option<String>,
    pub kind: String,
    pub y: f64,
    pub keyword: Option<FragmentText>,
    pub condition: Option<String>,
    pub condition_width: Option<f64>,
    pub content_inset_left: Option<f64>,
}

/// A fragment or ref frame.
#[derive(Debug, Clone)]
pub(crate) struct FragmentFrame {
    pub ast: String,
    pub number: Option<String>,
    pub number_width: f64,
    pub fragment: &'static str,
    pub depth: usize,
    pub rect: Rect,
    pub tab_rect: Rect,
    pub header_y: Option<f64>,
    pub svg_tab_label: FragmentText,
    pub ref_title: Option<LabelBox>,
    pub ref_content_inset: f64,
    pub guard_condition: Option<String>,
    pub guard_heading: Option<FragmentText>,
    pub sections: Vec<FragmentSectionLine>,
}

/// A ref statement: its frame is drawn as a fragment.
#[derive(Debug, Clone)]
pub(crate) struct RefStatement {
    pub rect: Rect,
}

/// A divider.
#[derive(Debug, Clone)]
pub(crate) struct Divider {
    pub ast: String,
    pub label: String,
    pub x1: f64,
    pub x2: f64,
    pub y: f64,
    pub label_width: f64,
    pub label_rect: Rect,
}

/// The diagram title.
#[derive(Debug, Clone)]
pub(crate) struct Title {
    pub text: String,
    pub label_box: LabelBox,
    pub y: f64,
    pub tab_rect: Rect,
}

/// The laid-out diagram.
pub(crate) struct Layout {
    pub participants: Vec<Participant>,
    pub groups: Vec<Group>,
    pub messages: Vec<Message>,
    pub activations: Vec<Activation>,
    pub comments: Vec<Comment>,
    /// The fragments and the refs' frames, drawn as fragments.
    pub fragments: Vec<FragmentFrame>,
    pub dividers: Vec<Divider>,
    pub title: Option<Title>,
    pub mirror_actors: bool,
    pub bounds: Rect,
}

/// What stops the layout.
#[derive(Debug)]
pub(crate) enum LayoutError {
    /// The layout spent more than its work budget (`maxLayoutWork`).
    TooMuchWork,
    /// The projected model breaks a limit.
    Limit(naiad_core::Diagnostic),
}

/// The union of rectangles (`RectUnion`).
struct RectUnion {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl RectUnion {
    fn new() -> Self {
        RectUnion {
            x0: f64::INFINITY,
            y0: f64::INFINITY,
            x1: f64::NEG_INFINITY,
            y1: f64::NEG_INFINITY,
        }
    }

    fn add(&mut self, r: Rect) {
        self.x0 = jsnum::min(self.x0, r.x);
        self.y0 = jsnum::min(self.y0, r.y);
        self.x1 = jsnum::max(self.x1, r.x + r.width);
        self.y1 = jsnum::max(self.y1, r.y + r.height);
    }

    fn rect(&self) -> Rect {
        Rect {
            x: self.x0,
            y: self.y0,
            width: self.x1 - self.x0,
            height: self.y1 - self.y0,
        }
    }
}

fn rect_from_bounds(x1: f64, y1: f64, x2: f64, y2: f64) -> Rect {
    Rect {
        x: x1,
        y: y1,
        width: jsnum::max(0.0, x2 - x1),
        height: jsnum::max(0.0, y2 - y1),
    }
}

fn finite_rect(box_: &RectUnion, fallback_w: f64, fallback_h: f64) -> Rect {
    let r = box_.rect();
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

/// `coreDiagramHeight`: the viewBox and content offsets from Core `buildGeometry.ts`.
fn core_diagram_height(rows: &rows::Rows, core_height: f64) -> f64 {
    let mut occurrence_bottom = 0.0;
    let mut other_bottom = 0.0;
    let mut return_bottom = 0.0;
    for act in &rows.activations {
        occurrence_bottom = jsnum::max(occurrence_bottom, act.rect.y + act.rect.height - 34.0);
    }
    for (msg, pad) in rows.messages.iter().zip(&rows.return_bottom_pads) {
        match msg.kind {
            "return" => {
                return_bottom = jsnum::max(return_bottom, msg.y - 34.0 + pad);
            }
            "create" => other_bottom = jsnum::max(other_bottom, msg.y + 40.0 - 34.0),
            _ => {
                other_bottom = jsnum::max(
                    other_bottom,
                    msg.self_loop.map_or(msg.y, |l| l.bottom) - 34.0,
                );
            }
        }
    }
    for f in &rows.fragments {
        other_bottom = jsnum::max(other_bottom, f.rect.y + f.rect.height - 34.0);
    }
    for r in &rows.refs {
        other_bottom = jsnum::max(other_bottom, r.rect.y + r.rect.height - 34.0);
    }
    for d in &rows.dividers {
        other_bottom = jsnum::max(other_bottom, d.y - 34.0);
    }
    jsnum::max(
        jsnum::max(
            jsnum::max(core_height + 28.0, occurrence_bottom + 13.0),
            other_bottom + 13.0,
        ),
        return_bottom,
    )
}

fn core_frame_bounds(
    last: &Participant,
    rows: &rows::Rows,
    height: f64,
    fallback: Rect,
    core_right: Option<f64>,
) -> Rect {
    let (border_left, border_right) = rows
        .core_borders
        .as_ref()
        .map_or((0.0, 0.0), |b| (b.0, b.1));
    let mut left = 11.0 + border_left;
    let mut number_left = 0.0;
    for msg in &rows.messages {
        if let Some(badge) = &msg.sequence_badge {
            number_left = jsnum::min(number_left, badge.rect.x);
        }
    }
    let mut extent = 0.0;
    let mut include = |rect: Rect, number_left: &mut f64| {
        *number_left = jsnum::min(*number_left, rect.x);
        extent = jsnum::max(extent, rect.x + rect.width);
    };
    for d in &rows.dividers {
        include(d.label_rect, &mut number_left);
    }
    for c in &rows.comments {
        include(c.rect, &mut number_left);
    }
    for m in &rows.messages {
        if m.self_loop.is_none() {
            number_left = jsnum::min(number_left, m.label_x - m.label_box.width / 2.0);
        }
    }
    left += jsnum::max(0.0, 10.0 - left - number_left);
    let mut width = core_right.unwrap_or(last.center_x + last.slot_width / 2.0);
    for r in &rows.refs {
        width = jsnum::max(width, r.rect.x + r.rect.width - border_right);
    }
    Rect {
        x: -left,
        width: jsnum::max(width, extent) + left + 11.0 + border_right,
        height: height + 47.0,
        ..fallback
    }
}

/// `layoutZenuml`: lays out a parsed model in px.
///
/// # Errors
///
/// [`LayoutError`] when the layout spends too much work or the projected model breaks a limit.
pub(crate) fn layout_zenuml(
    parsed: &ZenumlModel,
    config: &ZenumlConfig,
    ctx: &Ctx<'_>,
) -> Result<(Layout, Metrics), LayoutError> {
    let m = Metrics::new(config, ctx.theme);
    let compat = compat::project_core_compatibility(parsed, ctx.theme.limits())
        .map_err(LayoutError::Limit)?;
    let model = &compat.model;
    let fonts = ctx.fonts();
    let title_text = model
        .title
        .as_deref()
        .map(js_trim)
        .filter(|t| !t.is_empty());
    let title_box = title_text.map(|t| ctx.measure_free(t, &fonts.title));
    let title_tab = title_text.map(|t| core::diagram_title_tab(t, &fonts, ctx));
    let cols = columns::layout_columns(model, &model.statements, &fonts, &m, ctx);
    let header_top_y = CORE_FRAME_HEADER + metrics::CORE_PARTICIPANT_INSET_TOP;
    let rows = rows::layout_rows(model, &cols, &fonts, &m, ctx, &compat.empty_after);
    let right_edge = if cols.columns.is_empty() {
        None
    } else {
        Some(right_edge::measure_core_right_edge(
            &rows.fragments,
            &rows.messages,
            right_edge::core_context_width(&model.statements, &cols, &fonts, ctx),
            rows.core_borders.map_or(0.0, |b| b.1),
            &fonts,
            ctx,
        ))
    };
    if ctx.over() {
        return Err(LayoutError::TooMuchWork);
    }
    let mut row_fragments = rows.fragments.clone();
    if let Some(edge) = &right_edge {
        row_fragments.clone_from(&edge.fragments);
    }
    let core_height = rows.core_height;
    let measured_height = core_diagram_height(&rows, core_height);

    // placeLifelines
    let lifeline_end = measured_height + 46.0;
    let lifeline_bottom_y = jsnum::max(
        lifeline_end,
        header_top_y + cols.header_height + m.footer_gap_y,
    );
    let participants: Vec<Participant> = cols
        .columns
        .iter()
        .map(|col| {
            let created = rows.created_y.get(&col.id).copied();
            let top_y = created.unwrap_or(header_top_y);
            let lifeline_top_y = top_y + col.height;
            Participant {
                top_y,
                lifeline_top_y,
                bottom_y: jsnum::max(lifeline_bottom_y, lifeline_top_y),
                created_y: created,
                ..col.clone()
            }
        })
        .collect();
    let group_bottom_y = measured_height + 47.0;
    let groups: Vec<Group> = cols
        .groups
        .iter()
        .filter_map(|g| {
            let members: Vec<(f64, f64, f64)> = g
                .participants
                .iter()
                .filter_map(|id| participants.iter().find(|p| &p.id == id))
                .map(|p| (p.x, p.width, p.top_y))
                .collect();
            if members.is_empty() {
                return None;
            }
            Some(Group {
                id: g.id.clone(),
                ast: g.ast.clone(),
                rect: core::core_group_geometry(&members, group_bottom_y),
                label: g.label.clone(),
                color: g.color.clone(),
            })
        })
        .collect();

    // computeContentExtent
    let mut raw = RectUnion::new();
    for p in &participants {
        raw.add(rect_from_bounds(p.x, p.top_y, p.x + p.width, p.bottom_y));
        if m.mirror_actors && !p.is_implicit_starter {
            raw.add(Rect {
                x: p.x,
                y: p.bottom_y,
                width: p.width,
                height: p.height,
            });
        }
    }
    for g in &groups {
        raw.add(g.rect);
    }
    for a in &rows.activations {
        raw.add(a.rect);
    }
    for c in &rows.comments {
        raw.add(c.rect);
    }
    for f in &row_fragments {
        raw.add(f.rect);
        raw.add(f.tab_rect);
    }
    for r in &rows.refs {
        raw.add(r.rect);
    }
    for d in &rows.dividers {
        raw.add(rect_from_bounds(
            d.x1,
            d.label_rect.y,
            d.x2,
            d.label_rect.y + d.label_rect.height,
        ));
    }
    for msg in &rows.messages {
        if let Some(badge) = &msg.sequence_badge {
            raw.add(badge.rect);
        }
        let right = jsnum::max(
            jsnum::max(msg.from_x, msg.to_x),
            msg.self_loop.map_or(f64::NEG_INFINITY, |l| l.right),
        );
        let left = jsnum::min(msg.from_x, msg.to_x);
        let bottom = msg.self_loop.map_or(msg.y, |l| l.bottom);
        raw.add(rect_from_bounds(left, msg.y, right, bottom));
        raw.add(Rect {
            x: msg.label_x - msg.label_box.width / 2.0,
            y: msg.label_y - msg.label_box.height / 2.0,
            width: msg.label_box.width,
            height: msg.label_box.height,
        });
    }
    let title = match (title_text, &title_box, title_tab) {
        (Some(text), Some(b), Some(tab)) => Some(Title {
            text: text.to_owned(),
            label_box: b.clone(),
            y: (CORE_FRAME_HEADER - 0.5) / 2.0,
            tab_rect: tab,
        }),
        _ => None,
    };
    for d in &rows.dividers {
        raw.add(rect_from_bounds(
            d.x1,
            d.label_rect.y,
            d.x2,
            d.label_rect.y + d.label_rect.height,
        ));
    }
    let final_rect = finite_rect(&raw, m.empty_width, m.empty_height);
    let mut frame_bounds = Rect {
        x: (final_rect.x - m.diagram_margin_x).floor(),
        y: 0.0,
        width: jsnum::max(
            1.0,
            (jsnum::max(
                jsnum::max(final_rect.width, 1.0),
                title_box.as_ref().map_or(0.0, |b| b.width) + 10.0,
            ) + 2.0 * m.diagram_margin_x)
                .ceil(),
        ),
        height: jsnum::max(1.0, (final_rect.y + final_rect.height + 1.0).ceil()),
    };
    if !cols.columns.is_empty() && !m.mirror_actors {
        frame_bounds = core_frame_bounds(
            &cols.columns[cols.columns.len() - 1],
            &rows,
            measured_height,
            frame_bounds,
            right_edge.as_ref().map(|e| e.right),
        );
    }
    let bounds = match &title {
        Some(t) => Rect {
            width: jsnum::max(frame_bounds.width, t.tab_rect.width.ceil() + 2.0),
            ..frame_bounds
        },
        None => frame_bounds,
    };

    let restore = |ast: &String| {
        compat
            .source
            .get(ast)
            .cloned()
            .unwrap_or_else(|| ast.clone())
    };
    let messages = rows
        .messages
        .iter()
        .map(|msg| Message {
            ast: restore(&msg.ast),
            ..msg.clone()
        })
        .collect();
    let activations = rows
        .activations
        .iter()
        .map(|a| Activation {
            ast: restore(&a.ast),
            ..a.clone()
        })
        .collect();
    Ok((
        Layout {
            participants,
            groups,
            messages,
            activations,
            comments: rows.comments,
            fragments: row_fragments,
            dividers: rows.dividers,
            title,
            mirror_actors: m.mirror_actors,
            bounds,
        },
        m,
    ))
}
