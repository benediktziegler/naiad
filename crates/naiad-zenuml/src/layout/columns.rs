// Ported from @mermaid-js/diagram-zenuml 13.0.0-beta.1, `src/layout/columns.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Participant column sizing and horizontal placement: each participant is measured, then the
//! gaps between columns widen so every message's label and every group's label fits.

use std::collections::HashMap;

use naiad_core::jsnum;
use naiad_core::text::LabelBox;

use super::{Ctx, Fonts, Group as LaidGroup, Metrics, Participant as LaidParticipant, Rect};
use crate::model::{Call, CallKind, IMPLICIT_STARTER, Statement, ZenumlModel};

/// Participant kinds drawn with an icon glyph above their label.
pub(crate) const GLYPH_KINDS: [&str; 6] = [
    "actor", "boundary", "control", "entity", "database", "starter",
];

/// A measured participant column.
#[derive(Debug, Clone)]
pub(crate) struct Column {
    pub id: String,
    pub ast: String,
    pub kind: &'static str,
    pub is_implicit_starter: bool,
    pub color: Option<String>,
    pub group_id: Option<String>,
    pub created_by: Option<String>,
    pub label_box: LabelBox,
    pub stereotype_box: Option<LabelBox>,
    pub badge_box: Option<LabelBox>,
    pub glyph_band: Option<f64>,
    pub width: f64,
    pub height: f64,
    pub x: f64,
    pub centre_x: f64,
}

/// A group as measured: its label's box, and its participants.
#[derive(Debug, Clone)]
pub(crate) struct GroupMeasure {
    pub id: String,
    pub ast: String,
    pub label_box: Option<LabelBox>,
    pub color: Option<String>,
    pub participants: Vec<String>,
}

/// The measured columns and groups, placed.
pub(crate) struct Columns {
    pub columns: Vec<Column>,
    pub index_of: HashMap<String, usize>,
    pub groups: Vec<GroupMeasure>,
    pub header_height: f64,
    pub group_header_height: f64,
}

impl Columns {
    /// The column of a participant id.
    pub fn by_id(&self, id: &str) -> Option<&Column> {
        self.index_of.get(id).map(|&i| &self.columns[i])
    }
}

/// A message's horizontal demand: its ends and the width its label needs.
struct Demand {
    from: String,
    to: String,
    label_width: f64,
}

/// `formatSyncLabel` / `formatCreateLabel`'s argument text: `args` or empty.
fn args_text(args: Option<&str>) -> &str {
    args.unwrap_or("")
}

/// `formatAssigneeLabel`: `Type var` when typed, else the variable.
pub(crate) fn assignee_label(assignee: &str, assignee_type: Option<&str>) -> String {
    match assignee_type {
        Some(t) if !t.is_empty() => format!("{t} {assignee}"),
        _ => assignee.to_owned(),
    }
}

/// `badgeTextOf`: the `@annotator` badge of a cloud, or of a plain participant.
fn badge_text(annotator: Option<&str>, kind: &str) -> Option<String> {
    if kind == "cloud" {
        return Some(format!("@{}", annotator.unwrap_or("Cloud")));
    }
    match annotator {
        Some(a) if kind == "participant" => Some(format!("@{a}")),
        _ => None,
    }
}

fn stereotype_text(stereotype: Option<&str>) -> Option<String> {
    stereotype
        .filter(|s| !s.is_empty())
        .map(|s| format!("\u{ab}{s}\u{bb}"))
}

fn measure_implicit_starter(fonts: &Fonts, m: &Metrics, ctx: &Ctx<'_>) -> Column {
    let label_box = ctx.measure_free("", &fonts.main);
    let height = jsnum::max(
        m.participant_min_height,
        m.starter_radius * 2.0 + m.participant_pad_y * 2.0,
    );
    Column {
        id: IMPLICIT_STARTER.to_owned(),
        ast: "starter".to_owned(),
        kind: "starter",
        is_implicit_starter: true,
        color: None,
        group_id: None,
        created_by: None,
        label_box,
        stereotype_box: None,
        badge_box: None,
        glyph_band: None,
        width: m.starter_width,
        height,
        x: 0.0,
        centre_x: 0.0,
    }
}

fn measure_participant(
    p: &crate::model::Participant,
    fonts: &Fonts,
    m: &Metrics,
    ctx: &Ctx<'_>,
) -> Column {
    let label_box = ctx.measure_free(&p.label, &fonts.bold);
    let stereotype_box = stereotype_text(p.stereotype.as_deref())
        .filter(|t| !t.is_empty())
        .map(|t| ctx.measure_free(&t, &fonts.small));
    let badge_box = badge_text(p.annotator.as_deref(), p.kind)
        .filter(|t| !t.is_empty())
        .map(|t| ctx.measure_free(&t, &fonts.small));
    let mut max_text_width = label_box.width;
    let mut stack_h = label_box.height;
    let mut count = 1usize;
    for b in [&stereotype_box, &badge_box].into_iter().flatten() {
        max_text_width = jsnum::max(max_text_width, b.width);
        stack_h += b.height;
        count += 1;
    }
    let text_stack_h = stack_h + (count - 1) as f64 * m.participant_line_gap;
    let explicit_w = p.width.map_or(0.0, |w| {
        naiad_core::layout::units::from_px(
            &naiad_core::layout::units::PX_PROFILE,
            w,
            true,
            m.participant_min_width,
        )
    });
    let width = jsnum::max(
        m.participant_min_width,
        jsnum::max(max_text_width + 2.0 * m.participant_pad_x, explicit_w),
    );
    let (height, glyph_band) = if !GLYPH_KINDS.contains(&p.kind) {
        (
            jsnum::max(
                m.participant_min_height,
                text_stack_h + 2.0 * m.participant_pad_y,
            ),
            None,
        )
    } else {
        let band = (m.glyph_band > 0.0).then_some(m.glyph_band);
        let glyph_height = band.unwrap_or(m.glyph_classic_height);
        let h = jsnum::max(
            m.participant_min_height,
            glyph_height + m.glyph_label_gap + text_stack_h + m.participant_pad_y,
        );
        (h, band)
    };
    Column {
        id: p.id.clone(),
        ast: p.ast.clone(),
        kind: p.kind,
        is_implicit_starter: false,
        color: p.color.clone(),
        group_id: p.group_id.clone(),
        created_by: p.created_by.clone(),
        label_box,
        stereotype_box,
        badge_box,
        glyph_band,
        width,
        height,
        x: 0.0,
        centre_x: 0.0,
    }
}

/// `pushCallDemands`: the call's own label, its nested messages, and the implicit return.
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
        label_width: ctx.measure_free(label, &fonts.main).width,
    });
    collect_demands(&call.statements, fonts, ctx, out);
    if let Some(assignee) = call.assignee.as_deref() {
        let has_return = call
            .statements
            .iter()
            .any(|s| matches!(s, Statement::Return(_)));
        if !assignee.is_empty() && !has_return {
            let ret = assignee_label(assignee, call.assignee_type.as_deref());
            out.push(Demand {
                from: call.to.clone(),
                to: call.from.clone(),
                label_width: ctx.measure_free(&ret, &fonts.main).width,
            });
        }
    }
}

fn collect_statement(s: &Statement, fonts: &Fonts, ctx: &Ctx<'_>, out: &mut Vec<Demand>) {
    match s {
        Statement::Call(c) => {
            let label = match &c.kind {
                CallKind::Sync { method } => format!("{method}({})", args_text(c.args.as_deref())),
                CallKind::Create => format!("new {}({})", c.to, args_text(c.args.as_deref())),
            };
            push_call_demands(c, &label, fonts, ctx, out);
        }
        Statement::Async(a) => out.push(Demand {
            from: a.from.clone(),
            to: a.to.clone(),
            label_width: ctx.measure_free(&a.label, &fonts.main).width,
        }),
        Statement::Return(r) => out.push(Demand {
            from: r.from.clone(),
            to: r.to.clone(),
            label_width: ctx.measure_free(&r.label, &fonts.main).width,
        }),
        Statement::Fragment(f) => {
            for sec in &f.sections {
                collect_demands(&sec.statements, fonts, ctx, out);
            }
        }
        Statement::Ref(_) | Statement::Divider(_) => {}
    }
}

fn collect_demands(statements: &[Statement], fonts: &Fonts, ctx: &Ctx<'_>, out: &mut Vec<Demand>) {
    for s in statements {
        collect_statement(s, fonts, ctx, out);
    }
}

/// `placePositions`: each column's left edge and centre, from the gaps between them.
fn place_positions(columns: &mut [Column], gaps: &[f64]) {
    let mut cursor = 0.0;
    for (i, col) in columns.iter_mut().enumerate() {
        col.x = cursor;
        col.centre_x = cursor + col.width / 2.0;
        cursor += col.width + gaps.get(i).copied().unwrap_or(0.0);
    }
}

/// `expandSelfGap`: a self message's label needs room in the gap after its column.
fn expand_self_gap(
    columns: &[Column],
    gaps: &mut [f64],
    idx: usize,
    label_width: f64,
    m: &Metrics,
) {
    if idx >= gaps.len() {
        return;
    }
    let self_need = jsnum::max(m.self_loop_reach, label_width) + m.message_label_pad_x;
    let current = columns[idx].width / 2.0 + gaps[idx] + columns[idx + 1].width / 2.0;
    if current < self_need {
        gaps[idx] += self_need - current;
    }
}

/// `expandSpanGaps`: the gaps between two columns grow so their span fits `needed`.
fn expand_span_gaps(columns: &[Column], gaps: &mut [f64], lo: usize, hi: usize, needed: f64) {
    let mut span = columns[lo].width / 2.0 + columns[hi].width / 2.0;
    for g in &gaps[lo..hi] {
        span += g;
    }
    for col in &columns[lo + 1..hi] {
        span += col.width;
    }
    if span >= needed {
        return;
    }
    let share = (needed - span) / (hi - lo) as f64;
    for g in &mut gaps[lo..hi] {
        *g += share;
    }
}

fn expand_gaps_for_messages(
    columns: &[Column],
    index_of: &HashMap<String, usize>,
    gaps: &mut [f64],
    demands: &[Demand],
    m: &Metrics,
) {
    let num_extra = if m.show_sequence_numbers {
        m.number_radius * 2.0 + m.number_offset_x
    } else {
        0.0
    };
    for d in demands {
        let (Some(&fi), Some(&ti)) = (index_of.get(&d.from), index_of.get(&d.to)) else {
            continue;
        };
        if fi == ti {
            expand_self_gap(columns, gaps, fi, d.label_width, m);
            continue;
        }
        let needed = d.label_width + m.message_label_pad_x + num_extra;
        expand_span_gaps(columns, gaps, fi.min(ti), fi.max(ti), needed);
    }
}

/// `expandSingleGroup`: a group's label needs its span, widening the gaps or the one column.
fn expand_single_group(
    columns: &mut [Column],
    index_of: &HashMap<String, usize>,
    gaps: &mut [f64],
    g: &GroupMeasure,
    m: &Metrics,
) {
    let Some(label_box) = &g.label_box else {
        return;
    };
    if g.participants.is_empty() {
        return;
    }
    let indices: Vec<usize> = g
        .participants
        .iter()
        .filter_map(|id| index_of.get(id).copied())
        .collect();
    let (Some(&lo), Some(&hi)) = (indices.iter().min(), indices.iter().max()) else {
        return;
    };
    let mut span = columns[lo].width;
    for i in lo..hi {
        span += gaps[i] + columns[i + 1].width;
    }
    let needed = label_box.width + 2.0 * m.group_pad_x;
    if span >= needed {
        return;
    }
    let deficit = needed - span;
    if lo == hi {
        columns[lo].width += deficit;
        return;
    }
    let share = deficit / (hi - lo) as f64;
    for gap in &mut gaps[lo..hi] {
        *gap += share;
    }
}

fn initial_gaps(columns: &[Column], m: &Metrics) -> Vec<f64> {
    columns
        .windows(2)
        .map(|pair| {
            let (left, right) = (&pair[0], &pair[1]);
            let mut gap = m.actor_margin;
            if left.group_id != right.group_id {
                gap += if left.group_id.is_some() {
                    m.group_pad_x
                } else {
                    0.0
                };
                gap += if right.group_id.is_some() {
                    m.group_pad_x
                } else {
                    0.0
                };
            }
            gap
        })
        .collect()
}

fn group_header_height(groups: &[GroupMeasure], m: &Metrics) -> f64 {
    if groups.is_empty() {
        return 0.0;
    }
    let max_label_h = groups.iter().fold(0.0, |acc, g| {
        jsnum::max(acc, g.label_box.as_ref().map_or(0.0, |b| b.height))
    });
    m.group_pad_top
        + if max_label_h > 0.0 {
            max_label_h + m.group_label_gap
        } else {
            0.0
        }
}

/// Measures every participant column and group, then places the columns.
pub(crate) fn layout_columns(
    model: &ZenumlModel,
    fonts: &Fonts,
    m: &Metrics,
    ctx: &Ctx<'_>,
) -> Columns {
    let mut columns: Vec<Column> = Vec::new();
    if model.has_implicit_starter {
        columns.push(measure_implicit_starter(fonts, m, ctx));
    }
    for p in &model.participants {
        columns.push(measure_participant(p, fonts, m, ctx));
    }
    let index_of: HashMap<String, usize> = columns
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id.clone(), i))
        .collect();
    let groups: Vec<GroupMeasure> = model
        .groups
        .iter()
        .map(|g| GroupMeasure {
            id: g.id.clone(),
            ast: g.ast.clone(),
            label_box: g
                .label
                .as_deref()
                .map(|l| ctx.measure(l, &fonts.bold, f64::INFINITY)),
            color: g.color.clone(),
            participants: g.participants.clone(),
        })
        .collect();
    let mut gaps = initial_gaps(&columns, m);
    let mut demands = Vec::new();
    collect_demands(&model.statements, fonts, ctx, &mut demands);
    expand_gaps_for_messages(&columns, &index_of, &mut gaps, &demands, m);
    for g in &groups {
        expand_single_group(&mut columns, &index_of, &mut gaps, g, m);
    }
    place_positions(&mut columns, &gaps);
    // The header is as tall as the tallest column that is not created later.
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
        .fold(0.0, |acc, &i| jsnum::max(acc, columns[i].height));
    for i in top {
        columns[i].height = header_height;
    }
    let group_header_height = group_header_height(&groups, m);
    Columns {
        columns,
        index_of,
        groups,
        header_height,
        group_header_height,
    }
}

/// The laid participants: each column's top, lifeline and created position.
pub(crate) fn build_participants(
    columns: &[Column],
    created_y: &HashMap<String, f64>,
    header_top_y: f64,
    bottom_y: f64,
) -> Vec<LaidParticipant> {
    columns
        .iter()
        .map(|col| {
            let created = created_y.get(&col.id).copied();
            let top_y = created.unwrap_or(header_top_y);
            let lifeline_top_y = top_y + col.height;
            LaidParticipant {
                id: col.id.clone(),
                ast: col.ast.clone(),
                kind: col.kind,
                is_implicit_starter: col.is_implicit_starter,
                color: col.color.clone(),
                x: col.x,
                centre_x: col.centre_x,
                width: col.width,
                height: col.height,
                top_y,
                bottom_y: jsnum::max(bottom_y, lifeline_top_y),
                lifeline_top_y,
                label_box: col.label_box.clone(),
                glyph_band: col.glyph_band,
                stereotype_box: col.stereotype_box.clone(),
                badge_box: col.badge_box.clone(),
            }
        })
        .collect()
}

/// The laid groups: each one's box around its present participants.
pub(crate) fn build_groups(
    cols: &Columns,
    participants: &[LaidParticipant],
    group_top_y: f64,
    group_bottom_y: f64,
    m: &Metrics,
) -> Vec<LaidGroup> {
    let by_id: HashMap<&str, &LaidParticipant> =
        participants.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut out = Vec::new();
    for g in &cols.groups {
        let members: Vec<&LaidParticipant> = g
            .participants
            .iter()
            .filter_map(|id| by_id.get(id.as_str()).copied())
            .collect();
        if members.is_empty() {
            continue;
        }
        let min_x = members.iter().map(|p| p.x).fold(f64::INFINITY, jsnum::min) - m.group_pad_x;
        let max_x = members
            .iter()
            .map(|p| p.x + p.width)
            .fold(f64::NEG_INFINITY, jsnum::max)
            + m.group_pad_x;
        let rect = Rect {
            x: min_x,
            y: group_top_y,
            width: max_x - min_x,
            height: group_bottom_y - group_top_y,
        };
        out.push(LaidGroup {
            id: g.id.clone(),
            ast: g.ast.clone(),
            rect,
            label_box: g.label_box.clone(),
            color: g.color.clone(),
        });
    }
    out
}
