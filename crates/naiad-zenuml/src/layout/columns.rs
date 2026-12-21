// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/layout/columns.ts` (the `px` units).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Participant column sizing and horizontal placement: each participant is measured, then the
//! columns are placed by the span constraints of the messages between them.

use std::collections::HashMap;

use naiad_core::jsnum;
use naiad_core::text::LabelBox;

use super::Participant;
use super::core::{
    Constraint, PMeasure, core_participant_slot, core_participant_width, solve_span_positions,
};
use super::measure::{
    Ctx, Fonts, Purpose, assignment_return, format_create_label, format_sync_label,
};
use super::metrics::Metrics;
use super::reserved::reserves_core_icon_slot;
use crate::emoji::{emoji_glyph, resolve_emoji};
use crate::model::{Call, CallKind, IMPLICIT_STARTER, Statement, ZenumlModel};

/// Participant kinds drawn with an inline icon beside their text label.
pub(crate) const GLYPH_KINDS: [&str; 5] = ["actor", "boundary", "control", "entity", "database"];

pub(crate) fn is_glyph_kind(kind: &str) -> bool {
    GLYPH_KINDS.contains(&kind)
}

/// The measured columns, with their groups.
pub(crate) struct Columns {
    pub columns: Vec<Participant>,
    pub index_of: HashMap<String, usize>,
    pub groups: Vec<MeasuredGroup>,
    pub header_height: f64,
}

/// A group as the columns measure it.
pub(crate) struct MeasuredGroup {
    pub id: String,
    pub ast: String,
    pub label: Option<String>,
    pub color: Option<String>,
    pub participants: Vec<String>,
}

fn badge_text_of(p: &crate::model::Participant, reserved_icon: bool) -> Option<String> {
    if reserved_icon {
        return None;
    }
    if p.kind == "cloud" {
        return Some(format!("@{}", p.annotator.as_deref().unwrap_or("Cloud")));
    }
    match &p.annotator {
        Some(a) if p.kind == "participant" => Some(format!("@{a}")),
        _ => None,
    }
}

fn measure_implicit_starter(fonts: &Fonts, m: &Metrics, ctx: &Ctx<'_>) -> Participant {
    let label_box = ctx.measure_free("", &fonts.main);
    let height = jsnum::max(
        m.participant_min_height,
        m.starter_radius * 2.0 + m.participant_pad_y * 2.0,
    );
    Participant {
        id: IMPLICIT_STARTER.to_owned(),
        ast: "starter".to_owned(),
        kind: "starter",
        is_implicit_starter: true,
        width: m.starter_width,
        slot_width: m.starter_width + m.actor_margin,
        height,
        ..Participant::blank(label_box)
    }
}

fn has_stereotype(p: &crate::model::Participant) -> bool {
    p.stereotype.as_deref().is_some_and(|s| !s.is_empty())
}

fn glyph_band_or_classic(m: &Metrics) -> f64 {
    if m.glyph_band != 0.0 {
        m.glyph_band
    } else {
        m.glyph_classic_height
    }
}

fn separate_emoji_row(p: &crate::model::Participant, m: &Metrics, reserved_icon: bool) -> bool {
    if has_stereotype(p) || badge_text_of(p, reserved_icon).is_some() {
        return false;
    }
    if p.kind == "participant" || p.kind == "starter" {
        return true;
    }
    is_glyph_kind(p.kind) && glyph_band_or_classic(m) == 24.0
}

struct Labels {
    label_box: LabelBox,
    stereotype_box: Option<LabelBox>,
    badge_box: Option<LabelBox>,
    max_text_width: f64,
    text_stack_h: f64,
}

fn measure_participant_labels(
    p: &crate::model::Participant,
    fonts: &Fonts,
    m: &Metrics,
    ctx: &Ctx<'_>,
    reserved_icon: bool,
) -> Labels {
    let separate = separate_emoji_row(p, m, reserved_icon);
    let text = match (&p.emoji, separate) {
        (Some(e), false) => format!("{} {}", emoji_glyph(e), p.label),
        _ => p.label.clone(),
    };
    let label_box = ctx.measure_resolved(&text, &fonts.bold);
    let stereotype_box = p
        .stereotype
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|s| ctx.measure_free(&format!("\u{ab}{s}\u{bb}"), &fonts.small));
    let badge_box = badge_text_of(p, reserved_icon)
        .filter(|t| !t.is_empty())
        .map(|t| ctx.measure_free(&t, &fonts.small));
    let mut boxes = vec![&label_box];
    boxes.extend(stereotype_box.as_ref());
    boxes.extend(badge_box.as_ref());
    let max_text_width = boxes
        .iter()
        .fold(f64::NEG_INFINITY, |a, b| jsnum::max(a, b.width));
    let text_stack_h = boxes.iter().map(|b| b.height).sum::<f64>()
        + (boxes.len() as f64 - 1.0) * m.participant_line_gap;
    Labels {
        label_box,
        stereotype_box,
        badge_box,
        max_text_width,
        text_stack_h,
    }
}

fn participant_width(p: &crate::model::Participant, text_width: f64, m: &Metrics) -> f64 {
    let explicit = p
        .width
        .map_or(0.0, |w| jsnum::max(m.participant_min_width, w));
    jsnum::max(
        jsnum::max(
            m.participant_min_width,
            text_width + 2.0 * m.participant_pad_x,
        ),
        explicit,
    )
}

fn participant_height(
    kind: &str,
    labels: &Labels,
    m: &Metrics,
    core_shape: bool,
) -> (f64, Option<f64>) {
    let glyph_band = (is_glyph_kind(kind) && m.glyph_band > 0.0).then_some(m.glyph_band);
    // Core's normal SVG header is 40px regardless of intrinsic line metrics.
    if core_shape && labels.label_box.lines.len() == 1 {
        return (m.participant_min_height, glyph_band);
    }
    if !is_glyph_kind(kind) {
        let height = jsnum::max(
            m.participant_min_height,
            labels.text_stack_h + 2.0 * m.participant_pad_y,
        );
        return (height, None);
    }
    let glyph_height = glyph_band.unwrap_or(m.glyph_classic_height);
    let height = jsnum::max(
        m.participant_min_height,
        jsnum::max(glyph_height, labels.text_stack_h) + 2.0 * m.participant_pad_y,
    );
    (height, glyph_band)
}

/// Selecting an already typed participant as starter does not remove its icon.
fn visual_kind(p: &crate::model::Participant) -> &'static str {
    if p.kind != "starter" {
        return p.kind;
    }
    let Some(annotator) = &p.annotator else {
        return p.kind;
    };
    let lower = annotator.to_lowercase();
    GLYPH_KINDS
        .iter()
        .find(|k| **k == lower)
        .copied()
        .unwrap_or(p.kind)
}

fn measure_participant(
    source: &crate::model::Participant,
    fonts: &Fonts,
    m: &Metrics,
    ctx: &Ctx<'_>,
) -> Participant {
    let mut p = source.clone();
    p.kind = visual_kind(source);
    let reserved_icon = reserves_core_icon_slot(p.annotator.as_deref());
    let labels = measure_participant_labels(&p, fonts, m, ctx, reserved_icon);
    let icon_width = if is_glyph_kind(p.kind) || reserved_icon {
        glyph_band_or_classic(m) + 4.0
    } else {
        0.0
    };
    let emoji = if separate_emoji_row(&p, m, reserved_icon) {
        p.emoji.as_deref().map(emoji_glyph)
    } else {
        None
    };
    // The classic slot measures the source spelling in the normal theme font. A code-formatted
    // alias can paint wider in monospace even after removing its delimiters.
    let label_width = jsnum::max(
        ctx.core_text_width(&resolve_emoji(&p.label), &fonts.bold, Purpose::Svg),
        labels.label_box.width,
    );
    // The classic 24px icon uses a separate slot width in Core, even when the visible box
    // already has the correct width.
    let default_glyph_band = m.glyph_band == 0.0 || m.glyph_band == m.glyph_classic_height;
    let core_shape = p.width.is_none() && default_glyph_band && labels.badge_box.is_none();
    let measurement = PMeasure {
        text_width: label_width,
        icon: icon_width > 0.0,
        emoji: emoji.is_some(),
        stereotype_width: labels.stereotype_box.as_ref().map(|_| {
            ctx.core_text_width(
                &format!("\u{ab}{}\u{bb}", p.stereotype.as_deref().unwrap_or("")),
                &fonts.bold,
                Purpose::Svg,
            )
        }),
    };
    let width = if core_shape {
        core_participant_width(&measurement)
    } else {
        participant_width(
            &p,
            labels.max_text_width + icon_width + if emoji.is_some() { 20.0 } else { 0.0 },
            m,
        )
    };
    let (height, glyph_band) = participant_height(p.kind, &labels, m, core_shape);
    let slot_width = if core_shape {
        core_participant_slot(&measurement, m.actor_margin)
    } else {
        width + m.actor_margin
    };
    Participant {
        id: p.id,
        ast: p.ast,
        kind: p.kind,
        is_implicit_starter: false,
        color: p.color,
        created_by: p.created_by,
        label_width,
        emoji,
        reserved_icon,
        stereotype_box: labels.stereotype_box,
        badge_box: labels.badge_box,
        glyph_band,
        width,
        slot_width,
        height,
        ..Participant::blank(labels.label_box)
    }
}

/// A message's demand on the distance between its two columns.
struct Demand {
    from: String,
    to: String,
    label_width: f64,
    creation: bool,
}

fn push_call_demands(
    call: &Call,
    label: &str,
    fonts: &Fonts,
    ctx: &Ctx<'_>,
    out: &mut Vec<Demand>,
) {
    out.push(Demand {
        from: call.from.clone(),
        to: call.to.clone(),
        label_width: ctx.core_text_width(label, &fonts.main, Purpose::ColumnGap),
        creation: matches!(call.kind, CallKind::Create),
    });
    collect_message_demands(&call.statements, fonts, ctx, out);
    if let Some(ret) = assignment_return(call) {
        out.push(Demand {
            from: call.to.clone(),
            to: call.from.clone(),
            label_width: ctx.core_text_width(ret, &fonts.main, Purpose::ColumnGap),
            creation: false,
        });
    }
}

fn collect_message_demands(
    statements: &[Statement],
    fonts: &Fonts,
    ctx: &Ctx<'_>,
    out: &mut Vec<Demand>,
) {
    for stmt in statements {
        match stmt {
            Statement::Call(c) => {
                let label = match &c.kind {
                    CallKind::Sync { method } => format_sync_label(method, c.args.as_deref()),
                    CallKind::Create => format_create_label(c.args.as_deref()),
                };
                push_call_demands(c, &label, fonts, ctx, out);
            }
            Statement::Async(s) => out.push(Demand {
                from: s.from.clone(),
                to: s.to.clone(),
                label_width: ctx.core_text_width(&s.label, &fonts.main, Purpose::ColumnGap),
                creation: false,
            }),
            Statement::Return(s) => out.push(Demand {
                from: s.from.clone(),
                to: s.to.clone(),
                label_width: ctx.core_text_width(&s.label, &fonts.main, Purpose::ColumnGap),
                creation: false,
            }),
            Statement::Fragment(f) => {
                for sec in &f.sections {
                    collect_message_demands(&sec.statements, fonts, ctx, out);
                }
            }
            Statement::Ref(_) | Statement::Divider(_) => {}
        }
    }
}

fn place_span_positions(
    columns: &mut [Participant],
    index_of: &HashMap<String, usize>,
    demands: &[Demand],
    m: &Metrics,
    ctx: &Ctx<'_>,
) {
    let slots: Vec<f64> = columns.iter().map(|c| c.slot_width).collect();
    let mut constraints: Vec<Constraint> = slots
        .windows(2)
        .enumerate()
        .map(|(i, w)| Constraint {
            from: i,
            to: i + 1,
            length: (w[0] + w[1]) / 2.0,
        })
        .collect();
    for demand in demands {
        let (Some(&from), Some(&to)) = (index_of.get(&demand.from), index_of.get(&demand.to))
        else {
            continue;
        };
        if from == to {
            continue;
        }
        let lo = from.min(to);
        let hi = from.max(to);
        let creation_width = if demand.creation {
            slots[to] / 2.0
        } else {
            0.0
        };
        constraints.push(Constraint {
            from: lo,
            to: hi,
            length: demand.label_width + creation_width + m.message_label_pad_x,
        });
    }
    let positions = solve_span_positions(columns.len(), &constraints, ctx);
    // Core starts at the slot's left edge, independently of the visible box width.
    let origin = slots.first().copied().unwrap_or(0.0) / 2.0;
    for (i, column) in columns.iter_mut().enumerate() {
        column.center_x = origin + positions[i];
        column.x = column.center_x - column.width / 2.0;
    }
}

/// Measures all participant columns and groups, and assigns horizontal column coordinates.
pub(crate) fn layout_columns(
    model: &ZenumlModel,
    statements: &[Statement],
    fonts: &Fonts,
    m: &Metrics,
    ctx: &Ctx<'_>,
) -> Columns {
    let mut columns = Vec::new();
    // Core OrderedParticipants supplies a visual starter to an empty context.
    if model.has_implicit_starter || model.participants.is_empty() {
        columns.push(measure_implicit_starter(fonts, m, ctx));
    }
    for p in &model.participants {
        columns.push(measure_participant(p, fonts, m, ctx));
    }
    let mut index_of = HashMap::new();
    for (i, col) in columns.iter().enumerate() {
        index_of.insert(col.id.clone(), i);
    }
    let groups = model
        .groups
        .iter()
        .map(|g| {
            if let Some(label) = &g.label {
                // The label box is measured for its warnings alone.
                ctx.measure(label, &fonts.bold, f64::INFINITY);
            }
            MeasuredGroup {
                id: g.id.clone(),
                ast: g.ast.clone(),
                label: g.label.clone(),
                color: g.color.clone(),
                participants: g.participants.clone(),
            }
        })
        .collect();
    let mut demands = Vec::new();
    collect_message_demands(statements, fonts, ctx, &mut demands);
    place_span_positions(&mut columns, &index_of, &demands, m, ctx);
    let top: Vec<usize> = (0..columns.len())
        .filter(|&i| columns[i].created_by.is_none())
        .collect();
    let source: Vec<usize> = if top.is_empty() {
        (0..columns.len()).collect()
    } else {
        top.clone()
    };
    let header_height = source
        .iter()
        .map(|&i| columns[i].height)
        .fold(None, |acc: Option<f64>, h| {
            Some(acc.map_or(h, |a| jsnum::max(a, h)))
        })
        .unwrap_or(0.0);
    for i in top {
        columns[i].height = header_height;
    }
    Columns {
        columns,
        index_of,
        groups,
        header_height,
    }
}
