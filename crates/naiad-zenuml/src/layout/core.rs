// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/layout/{span-positions,core-participant,
// core-group,core-comment,core-return,core-vertical,core-return-debt,core-frame,frame-tab}.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
//
// Adapted from https://github.com/mermaid-js/zenuml-core (MIT). Copyright (c) 2022 Peng Xiao.

//! The geometry of ZenUML Core compatibility: the participant spans, the vertical layout of the
//! statement rows, the return debt and the frames.

use std::collections::HashMap;

use naiad_core::jsnum;
use naiad_core::preprocess::is_space;

use super::Rect;
use super::measure::{Ctx, Fonts, FragmentText, Purpose, measure_fragment_text};
use super::metrics::{
    COMMENT_FONT_ASCENT, COMMENT_LINE_HEIGHT, CORE_FRAGMENT_GUARD, CORE_FRAME_HEADER,
    CORE_SELF_CALL_ASYNC, CORE_SELF_CALL_SYNC, CORE_STATEMENT_MARGIN, FRAGMENT_PAD_BOTTOM,
    FRAGMENT_PADDING, FRAGMENT_TAB_HEIGHT, FRAME_STROKE, FRAME_TAB_CUT, LIFELINE_STROKE,
    MIN_PARTICIPANT_WIDTH, PARTICIPANT_BOX_PADDING, PARTICIPANT_EMOJI_WIDTH,
    PARTICIPANT_ICON_ROW_WIDTH, PARTICIPANT_MAX_WIDTH, REF_BODY_PADDING, RETURN_STROKE_OFFSET,
    STEREOTYPE_BOX_OVERHEAD,
};
use crate::emoji::resolve_emoji;
use crate::model::{Call, CallKind, Fragment, IMPLICIT_STARTER, Reference, Statement};
use crate::parser::decode_string;

// ---- span positions -----------------------------------------------------------------------

/// A minimum distance between two columns.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Constraint {
    pub from: usize,
    pub to: usize,
    pub length: f64,
}

#[derive(Debug, Clone, Copy)]
struct Gap {
    position: f64,
    velocity: f64,
}

#[derive(Debug, Clone, Copy)]
struct PathEntry {
    position: f64,
    velocity: f64,
    predecessor: Option<usize>,
}

/// Evaluates the longest path and finds when a faster candidate overtakes it.
fn path_at(gaps: &[Gap], incoming: &[Vec<Constraint>], epsilon: f64) -> (Vec<PathEntry>, f64) {
    let mut path = vec![PathEntry {
        position: 0.0,
        velocity: 0.0,
        predecessor: None,
    }];
    let mut next_change = f64::INFINITY;
    for to in 1..incoming.len() {
        let before = path[to - 1];
        let gap = gaps[to - 1];
        let mut best = PathEntry {
            position: before.position + gap.position,
            velocity: before.velocity + gap.velocity,
            predecessor: None,
        };
        for edge in &incoming[to] {
            let entry = path[edge.from];
            let candidate = PathEntry {
                position: entry.position + edge.length,
                velocity: entry.velocity,
                predecessor: Some(edge.from),
            };
            let difference = best.position - candidate.position;
            if difference < -epsilon
                || (difference.abs() <= epsilon && best.velocity < candidate.velocity)
            {
                if best.velocity > candidate.velocity {
                    next_change = jsnum::min(
                        next_change,
                        -difference / (best.velocity - candidate.velocity),
                    );
                }
                best = candidate;
            } else if candidate.velocity > best.velocity {
                next_change = jsnum::min(
                    next_change,
                    difference / (candidate.velocity - best.velocity),
                );
            }
        }
        path.push(best);
    }
    (path, next_change)
}

fn freeze_critical_gaps(path: &[PathEntry], gaps: &mut [Gap]) {
    let mut at = path.len() - 1;
    while at > 0 {
        if let Some(preceding) = path[at].predecessor {
            at = preceding;
        } else {
            at -= 1;
            gaps[at].velocity = 0.0;
        }
    }
}

fn advance_gaps(gaps: &mut [Gap], next_change: f64) -> bool {
    let mut advanced = false;
    for gap in gaps {
        let next = gap.position + gap.velocity * next_change;
        if next > gap.position {
            advanced = true;
            gap.position = next;
        }
    }
    advanced
}

/// `solveSpanPositions`: the positions relative to the first participant's centre.
pub(crate) fn solve_span_positions(
    count: usize,
    constraints: &[Constraint],
    ctx: &Ctx<'_>,
) -> Vec<f64> {
    if count == 0 {
        return Vec::new();
    }
    let epsilon = f64::EPSILON.sqrt();
    let mut gaps = vec![
        Gap {
            position: 0.0,
            velocity: 1.0
        };
        count - 1
    ];
    let mut incoming: Vec<Vec<Constraint>> = vec![Vec::new(); count];
    for edge in constraints {
        incoming[edge.to].push(*edge);
    }
    for edges in &mut incoming {
        edges.sort_by_key(|e| e.from);
    }
    // Each growth phase either freezes a gap or reaches a change in its critical path.
    loop {
        ctx.spend(count + constraints.len());
        let (path, next_change) = path_at(&gaps, &incoming, epsilon);
        let positions = || path.iter().map(|e| e.position).collect::<Vec<_>>();
        if ctx.over() || !next_change.is_finite() {
            return positions();
        }
        if path[path.len() - 1].velocity > 0.0 {
            freeze_critical_gaps(&path, &mut gaps);
        } else if !advance_gaps(&mut gaps, next_change) {
            return positions();
        }
    }
}

// ---- participants ---------------------------------------------------------------------------

/// What `coreParticipantWidth` and `coreParticipantSlot` measure.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PMeasure {
    pub text_width: f64,
    pub icon: bool,
    pub emoji: bool,
    pub stereotype_width: Option<f64>,
}

/// SVG visual width.
pub(crate) fn core_participant_width(m: &PMeasure) -> f64 {
    let icon = if m.icon {
        PARTICIPANT_ICON_ROW_WIDTH
    } else {
        0.0
    };
    let emoji = if m.emoji {
        PARTICIPANT_EMOJI_WIDTH
    } else {
        0.0
    };
    let stereotype = m
        .stereotype_width
        .map_or(0.0, |w| w + STEREOTYPE_BOX_OVERHEAD);
    jsnum::min(
        jsnum::max(
            jsnum::max(
                m.text_width + PARTICIPANT_BOX_PADDING + icon + emoji,
                stereotype,
            ),
            MIN_PARTICIPANT_WIDTH,
        ),
        PARTICIPANT_MAX_WIDTH,
    )
}

/// Slot sizing from Core `Coordinates.ts`: Core measures slots separately from the visible
/// participant boxes.
pub(crate) fn core_participant_slot(m: &PMeasure, margin: f64) -> f64 {
    let icon = if m.icon { 40.0 } else { 0.0 };
    let emoji = if m.emoji { 24.0 } else { 0.0 };
    let label = jsnum::round(m.text_width);
    let stereotype = jsnum::round(m.stereotype_width.unwrap_or(0.0));
    jsnum::max(
        jsnum::max(label + icon + emoji, stereotype),
        MIN_PARTICIPANT_WIDTH,
    ) + margin
}

/// Core's group reaches two pixels outside the members and starts above their headers.
pub(crate) fn core_group_geometry(members: &[(f64, f64, f64)], diagram_bottom: f64) -> Rect {
    let mut min_left = f64::INFINITY;
    let mut max_right = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    for &(x, width, top_y) in members {
        min_left = jsnum::min(min_left, x);
        max_right = jsnum::max(max_right, x + width);
        min_y = jsnum::min(min_y, top_y);
    }
    let outline_margin = -2.0;
    let x = min_left + outline_margin;
    let y = min_y - 20.0 + 1.5;
    let width = max_right - min_left - 2.0 * outline_margin;
    let height = jsnum::max(0.0, diagram_bottom - y);
    Rect {
        x,
        y,
        width,
        height,
    }
}

// ---- returns and comments -------------------------------------------------------------------

/// An anchor of a return: a lifeline position and the occurrence layers on it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Anchor {
    pub position: f64,
    pub layers: f64,
}

fn center_of_right_wall(a: Anchor, side: f64) -> f64 {
    if a.layers <= 1.0 {
        a.position
    } else {
        a.position + side * (a.layers - 1.0)
    }
}

fn right_edge_of_right_wall(a: Anchor, side: f64) -> f64 {
    a.position + side * a.layers
}

fn left_edge_of_right_wall(a: Anchor, side: f64) -> f64 {
    if a.layers == 0.0 {
        a.position
    } else {
        center_of_right_wall(a, side) - side
    }
}

/// `coreReturnEndpoints`: Core offsets each successive right-wall centre by an occurrence side.
pub(crate) fn core_return_endpoints(from: Anchor, to: Anchor, side: f64) -> (f64, f64) {
    let reverse = to.position < from.position;
    if reverse {
        (
            left_edge_of_right_wall(from, side),
            right_edge_of_right_wall(to, side) + LIFELINE_STROKE,
        )
    } else {
        (
            right_edge_of_right_wall(from, side) + RETURN_STROKE_OFFSET,
            left_edge_of_right_wall(to, side),
        )
    }
}

/// The position of a comment above a statement.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CommentPosition {
    pub x: f64,
    pub baseline: f64,
    pub height: f64,
    pub line_height: f64,
}

/// `coreCommentPosition`.
pub(crate) fn core_comment_position(
    top: f64,
    anchor_x: f64,
    inside_occurrence: bool,
    occurrence_side: f64,
    line_count: usize,
) -> CommentPosition {
    let offset = if inside_occurrence {
        occurrence_side + 1.0
    } else {
        1.0
    };
    CommentPosition {
        x: anchor_x + offset,
        baseline: top + COMMENT_FONT_ASCENT,
        height: line_count as f64 * COMMENT_LINE_HEIGHT,
        line_height: COMMENT_LINE_HEIGHT,
    }
}

// ---- frame tabs ------------------------------------------------------------------------------

/// What a fragment tab names.
#[derive(Debug, Clone)]
pub(crate) struct Heading {
    pub tab_label: String,
    pub custom_title: bool,
}

/// `measureFragmentTabLabel`.
pub(crate) fn measure_fragment_tab_label(
    heading: &Heading,
    fonts: &Fonts,
    ctx: &Ctx<'_>,
) -> FragmentText {
    let label = if !heading.custom_title && heading.tab_label == "tcf" {
        "try"
    } else {
        &heading.tab_label
    };
    measure_fragment_text(label, &fonts.bold, ctx, !heading.custom_title)
}

/// `fragmentNumberInset`.
pub(crate) fn fragment_number_inset(number: Option<&str>, number_width: f64) -> f64 {
    if number.is_none() {
        0.0
    } else {
        number_width + 14.0
    }
}

/// `fragmentTabRect`.
pub(crate) fn fragment_tab_rect(
    x: f64,
    y: f64,
    label_width: f64,
    number: Option<&str>,
    number_width: f64,
) -> Rect {
    Rect {
        x,
        y,
        width: 26.0
            + fragment_number_inset(number, number_width)
            + label_width
            + 4.0
            + FRAME_TAB_CUT,
        height: FRAGMENT_TAB_HEIGHT,
    }
}

/// `\s+` replaced by one space.
pub(crate) fn collapse_spaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_space = false;
    for ch in text.chars() {
        if is_space(ch) {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(ch);
            in_space = false;
        }
    }
    out
}

/// `diagramTitleTab`.
pub(crate) fn diagram_title_tab(title: &str, fonts: &Fonts, ctx: &Ctx<'_>) -> Rect {
    let width = ctx.core_text_width(
        &resolve_emoji(&collapse_spaces(title)),
        &fonts.title,
        Purpose::Svg,
    );
    Rect {
        x: 1.0,
        y: 1.0,
        width: width + 8.0 + FRAME_TAB_CUT,
        height: CORE_FRAME_HEADER - 1.0,
    }
}

/// Whether `label` is a Core string literal: `"(?:[^"\\]|\\.|"")*"`.
fn is_string_literal(label: &str) -> bool {
    let chars: Vec<char> = label.chars().collect();
    if chars.len() < 2 || chars[0] != '"' || chars[chars.len() - 1] != '"' {
        return false;
    }
    let inner = &chars[1..chars.len() - 1];
    let mut i = 0;
    while i < inner.len() {
        match inner[i] {
            '\\' => {
                // `\\.`: the dot takes any character but a line terminator.
                match inner.get(i + 1) {
                    Some(c) if !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') => i += 2,
                    _ => return false,
                }
            }
            '"' => {
                if inner.get(i + 1) == Some(&'"') {
                    i += 2;
                } else {
                    return false;
                }
            }
            _ => i += 1,
        }
    }
    true
}

/// `sectionTabTitle`: section labels can be Core string literals or names.
pub(crate) fn section_tab_title(label: &str) -> String {
    let text = if is_string_literal(label) {
        decode_string(label).value
    } else {
        label.to_owned()
    };
    resolve_emoji(&text)
}

/// `refBodyOffset`: Core centres the ref body between the first lifeline and the padded right
/// edge.
pub(crate) fn ref_body_offset(left_inset: f64) -> f64 {
    (left_inset - REF_BODY_PADDING) / 2.0
}

// ---- the vertical layout ---------------------------------------------------------------------

/// One statement's row.
#[derive(Debug, Clone, Default)]
pub(crate) struct Row {
    pub key: String,
    pub kind: &'static str,
    pub depth: usize,
    pub top: f64,
    pub height: f64,
    pub comment_height: f64,
    pub number: String,
    pub is_self: bool,
    pub has_block: bool,
    pub assignment: bool,
    pub parent_block_kind: Option<&'static str>,
    pub section_reset: bool,
}

/// `isCollapsedCoreReturn`.
pub(crate) fn is_collapsed_core_return(row: Option<&Row>) -> bool {
    row.is_some_and(|row| {
        row.kind == "return"
            && row.height - row.comment_height == if row.is_self { 4.0 } else { 0.0 }
    })
}

/// `coreMessageHeight`.
pub(crate) fn core_message_height(is_async: bool, is_self: bool) -> f64 {
    if !is_self {
        return 16.0;
    }
    if is_async {
        CORE_SELF_CALL_ASYNC.height
    } else {
        CORE_SELF_CALL_SYNC.height
    }
}

/// The result of the vertical layout.
pub(crate) struct CoreVertical {
    pub rows: Vec<Row>,
    pub by_ast: HashMap<String, usize>,
    pub creation_tops: HashMap<String, f64>,
    pub total_height: f64,
}

#[derive(Clone)]
struct Block {
    top: f64,
    depth: usize,
    prefix: String,
    offset: usize,
    inside_occurrence: bool,
    parent_block_kind: Option<&'static str>,
    section_reset: bool,
    parallel: bool,
}

struct VerticalLayout<'a> {
    rows: Vec<Row>,
    by_ast: HashMap<String, usize>,
    creation_tops: HashMap<String, f64>,
    measure_comment: &'a dyn Fn(&Statement) -> f64,
    measure_ref: &'a dyn Fn(&Reference) -> f64,
    empty_after: &'a HashMap<String, usize>,
}

impl VerticalLayout<'_> {
    fn empty(&self, ast: &str) -> usize {
        self.empty_after.get(ast).copied().unwrap_or(0)
    }

    fn layout_block(&mut self, statements: &[Statement], block: &Block) -> f64 {
        if statements.is_empty() {
            return block.top;
        }
        let mut cursor = block.top + CORE_STATEMENT_MARGIN;
        let prefix = if block.prefix.is_empty() {
            String::new()
        } else {
            format!("{}.", block.prefix)
        };
        let mut skipped = 0usize;
        for (index, stmt) in statements.iter().enumerate() {
            if block.parallel && index != 0 {
                cursor += 1.0;
            }
            let number = format!("{prefix}{}", block.offset + index + skipped + 1);
            let insertion = self.rows.len();
            let mut inner = block.clone();
            inner.top = cursor;
            let row = self.measure_row(
                stmt,
                &inner,
                &number,
                index == 0,
                index == statements.len() - 1,
            );
            let height = row.height;
            self.rows[insertion] = row;
            self.by_ast.insert(stmt.ast().to_owned(), insertion);
            let empty = self.empty(stmt.ast());
            skipped += empty;
            cursor += height
                + CORE_STATEMENT_MARGIN
                + empty as f64 * (CORE_STATEMENT_MARGIN + if block.parallel { 1.0 } else { 0.0 });
        }
        cursor
    }

    fn measure_row(
        &mut self,
        stmt: &Statement,
        block: &Block,
        number: &str,
        first: bool,
        last: bool,
    ) -> Row {
        let (kind, is_self, has_block) = match stmt {
            Statement::Call(c) => {
                let is_self = c.from == c.to
                    && !(matches!(c.kind, CallKind::Sync { .. }) && c.targets_virtual_starter);
                // An empty brace pair does not create a constructor block in Core.
                let has_block = !c.statements.is_empty()
                    || (matches!(c.kind, CallKind::Sync { .. }) && c.has_block);
                let kind = if matches!(c.kind, CallKind::Create) {
                    "create"
                } else {
                    "sync"
                };
                (kind, is_self, has_block)
            }
            Statement::Async(s) => ("async", s.from == s.to, false),
            Statement::Return(s) => ("return", s.from == s.to, false),
            Statement::Fragment(_) => ("fragment", false, false),
            Statement::Ref(_) => ("ref", false, false),
            Statement::Divider(_) => ("divider", false, false),
        };
        let comment_height = (self.measure_comment)(stmt);
        let mut inner = block.clone();
        inner.prefix = number.to_owned();
        // Reserve the parent entry before laying out a body.
        self.rows.push(Row::default());
        let height = self.measure_statement(stmt, &inner, comment_height, is_self, has_block, last);
        Row {
            key: stmt.ast().to_owned(),
            kind,
            depth: block.depth,
            top: block.top,
            height,
            comment_height,
            number: number.to_owned(),
            is_self,
            has_block,
            assignment: matches!(stmt, Statement::Call(c) if c.assignee.as_deref().is_some_and(|a| !a.is_empty())),
            parent_block_kind: block.parent_block_kind,
            section_reset: block.section_reset && first,
        }
    }

    fn measure_call(
        &mut self,
        stmt: &Call,
        block: &Block,
        comment_height: f64,
        is_self: bool,
        has_block: bool,
    ) -> f64 {
        let create = matches!(stmt.kind, CallKind::Create);
        if create {
            self.creation_tops
                .insert(stmt.to.clone(), block.top + comment_height);
        }
        let height = if create {
            40.0
        } else {
            core_message_height(false, is_self)
        };
        let start = block.top + comment_height + height;
        let body = if has_block {
            let inner = Block {
                top: start,
                depth: block.depth + 1,
                prefix: block.prefix.clone(),
                offset: 0,
                inside_occurrence: true,
                parent_block_kind: Some(if create { "create" } else { "sync" }),
                section_reset: false,
                parallel: false,
            };
            self.layout_block(&stmt.statements, &inner) - start + 2.0
        } else {
            22.0
        };
        let assignment =
            stmt.assignee.as_deref().is_some_and(|a| !a.is_empty()) && (create || !is_self);
        // A constructor body includes the full return row after the occurrence.
        let return_height = if create && has_block { 16.0 } else { 12.0 };
        comment_height + height + body + if assignment { return_height } else { 0.0 }
    }

    fn measure_fragment(&mut self, stmt: &Fragment, block: &Block, comment_height: f64) -> f64 {
        let mut cursor = block.top + FRAME_STROKE + FRAGMENT_TAB_HEIGHT + comment_height;
        let mut offset = 0usize;
        for (index, section) in stmt.sections.iter().enumerate() {
            if stmt.fragment == "alt" {
                cursor += CORE_FRAGMENT_GUARD;
            } else if stmt.fragment == "try" && index > 0 {
                cursor += 20.0;
            } else if stmt.fragment != "try"
                && stmt.fragment != "section"
                && section.label.as_deref().is_some_and(|l| !l.is_empty())
            {
                cursor += CORE_FRAGMENT_GUARD;
            }
            if index > 0 {
                cursor += 8.0 + 1.0;
            }
            let inner = Block {
                top: cursor,
                depth: block.depth + 1,
                prefix: block.prefix.clone(),
                offset,
                inside_occurrence: block.inside_occurrence,
                parent_block_kind: None,
                section_reset: index > 0,
                parallel: stmt.fragment == "par",
            };
            cursor = self.layout_block(&section.statements, &inner);
            offset += section.statements.len();
            for stat in &section.statements {
                offset += self.empty(stat.ast());
            }
        }
        cursor - block.top + FRAGMENT_PAD_BOTTOM + FRAME_STROKE
    }

    fn measure_statement(
        &mut self,
        stmt: &Statement,
        block: &Block,
        comment_height: f64,
        is_self: bool,
        has_block: bool,
        is_last: bool,
    ) -> f64 {
        match stmt {
            Statement::Call(c) => self.measure_call(c, block, comment_height, is_self, has_block),
            Statement::Async(_) => comment_height + core_message_height(true, is_self),
            Statement::Return(_) => {
                // The last return inside an occurrence has a collapsing margin.
                if is_self {
                    comment_height
                        + if is_last && block.inside_occurrence {
                            4.0
                        } else {
                            20.0
                        }
                } else {
                    comment_height
                        + if is_last && block.inside_occurrence {
                            0.0
                        } else {
                            16.0
                        }
                }
            }
            Statement::Divider(_) => comment_height + 40.0,
            Statement::Ref(r) => comment_height + (self.measure_ref)(r),
            Statement::Fragment(f) => self.measure_fragment(f, block, comment_height),
        }
    }
}

/// `layoutCoreVertical`.
pub(crate) fn layout_core_vertical(
    statements: &[Statement],
    measure_comment: &dyn Fn(&Statement) -> f64,
    measure_ref: &dyn Fn(&Reference) -> f64,
    empty_after: &HashMap<String, usize>,
) -> CoreVertical {
    let mut layout = VerticalLayout {
        rows: Vec::new(),
        by_ast: HashMap::new(),
        creation_tops: HashMap::new(),
        measure_comment,
        measure_ref,
        empty_after,
    };
    let total_height = layout.layout_block(
        statements,
        &Block {
            top: 56.0,
            depth: 0,
            prefix: String::new(),
            offset: 0,
            inside_occurrence: false,
            parent_block_kind: None,
            section_reset: false,
            parallel: false,
        },
    );
    CoreVertical {
        rows: layout.rows,
        by_ast: layout.by_ast,
        creation_tops: layout.creation_tops,
        total_height,
    }
}

// ---- return debt -----------------------------------------------------------------------------

fn set_at<T: Clone>(v: &mut Vec<T>, index: usize, value: T, fill: T) {
    if index >= v.len() {
        v.resize(index + 1, fill);
    }
    v[index] = value;
}

/// `computeReturnDebt`: the pixels each row moves down, and `inner:<key>` the growth of a
/// call's occurrence.
pub(crate) fn compute_return_debt(
    rows: &[Row],
    return_height: f64,
    ctx: &Ctx<'_>,
) -> HashMap<String, f64> {
    let mut result: HashMap<String, f64> = HashMap::new();
    // Per-depth cumulative debt, and only the direct returns at each depth.
    let mut debt_by_depth: Vec<f64> = vec![0.0];
    let mut direct_debt_by_depth: Vec<f64> = vec![0.0];
    let mut max_depth: usize = 0;
    let mut owner_keys: Vec<Option<String>> = vec![None];
    let mut owner_kinds: Vec<Option<&'static str>> = vec![None];
    // The +1px a non-block assignment shifts the rows after it.
    let mut nb_assign_shift: Vec<f64> = vec![0.0];
    let mut has_assignment: Vec<bool> = vec![false];

    let get = |v: &Vec<f64>, i: usize| v.get(i).copied().unwrap_or(0.0);

    for info in rows {
        let depth = info.depth;
        while max_depth > depth {
            // closeBlock
            let closed_debt = debt_by_depth.pop().unwrap_or(0.0);
            let direct_debt = direct_debt_by_depth.pop().unwrap_or(0.0);
            let owner_key = owner_keys.pop().flatten();
            let owner_kind = owner_kinds.pop().flatten();
            let has_assign = has_assignment.pop().unwrap_or(false);
            nb_assign_shift.pop();
            max_depth -= 1;
            let inner_debt =
                closed_debt - direct_debt + jsnum::max(direct_debt - return_height, 0.0);
            if let Some(key) = &owner_key
                && inner_debt > 0.0
            {
                result.insert(format!("inner:{key}"), inner_debt);
            }
            if owner_key.is_some() && owner_kind == Some("sync") {
                let cur = get(&debt_by_depth, max_depth);
                set_at(&mut debt_by_depth, max_depth, cur + inner_debt, 0.0);
                if has_assign {
                    let cur = get(&debt_by_depth, max_depth);
                    set_at(&mut debt_by_depth, max_depth, cur + 4.0, 0.0);
                }
            }
        }
        // descendTo
        while max_depth < depth {
            max_depth += 1;
            debt_by_depth.push(0.0);
            direct_debt_by_depth.push(0.0);
            owner_keys.push(None);
            owner_kinds.push(None);
            has_assignment.push(false);
            nb_assign_shift.push(0.0);
        }
        if info.section_reset && depth < debt_by_depth.len() {
            debt_by_depth[depth] = 0.0;
            set_at(&mut direct_debt_by_depth, depth, 0.0, 0.0);
        }
        let mut total_debt = 0.0;
        ctx.spend(depth + 1);
        for d in 0..=depth {
            total_debt += get(&debt_by_depth, d) + get(&nb_assign_shift, d);
        }
        result.insert(info.key.clone(), total_debt);
        // addReturnDebt
        if info.kind == "return" && !info.is_self && info.height <= 0.0 {
            let direct_debt = get(&direct_debt_by_depth, depth);
            let cur = get(&debt_by_depth, depth);
            set_at(&mut debt_by_depth, depth, cur + return_height, 0.0);
            set_at(
                &mut direct_debt_by_depth,
                depth,
                direct_debt + return_height,
                0.0,
            );
            // The first adjusted return in a sync block needs one extra pixel.
            if direct_debt == 0.0 && total_debt != 0.0 && info.parent_block_kind == Some("sync") {
                let cur = get(&nb_assign_shift, depth);
                set_at(&mut nb_assign_shift, depth, cur + 1.0, 0.0);
            }
        }
        // recordBlockOwner
        if (info.kind == "sync" || info.kind == "create") && info.has_block {
            let depth = info.depth + 1;
            let assign = info.kind == "sync" && info.assignment && !info.is_self;
            if depth > max_depth {
                max_depth = depth;
            }
            set_at(&mut debt_by_depth, depth, 0.0, 0.0);
            set_at(&mut direct_debt_by_depth, depth, 0.0, 0.0);
            set_at(&mut owner_keys, depth, Some(info.key.clone()), None);
            set_at(&mut owner_kinds, depth, Some(info.kind), None);
            set_at(&mut has_assignment, depth, assign, false);
        }
        if ctx.over() {
            return result;
        }
    }
    while max_depth > 0 {
        let closed_debt = debt_by_depth.pop().unwrap_or(0.0);
        let direct_debt = direct_debt_by_depth.pop().unwrap_or(0.0);
        let owner_key = owner_keys.pop().flatten();
        let owner_kind = owner_kinds.pop().flatten();
        let has_assign = has_assignment.pop().unwrap_or(false);
        nb_assign_shift.pop();
        max_depth -= 1;
        let inner_debt = closed_debt - direct_debt + jsnum::max(direct_debt - return_height, 0.0);
        if let Some(key) = &owner_key
            && inner_debt > 0.0
        {
            result.insert(format!("inner:{key}"), inner_debt);
        }
        if owner_key.is_some() && owner_kind == Some("sync") {
            let cur = get(&debt_by_depth, max_depth);
            set_at(&mut debt_by_depth, max_depth, cur + inner_debt, 0.0);
            if has_assign {
                let cur = get(&debt_by_depth, max_depth);
                set_at(&mut debt_by_depth, max_depth, cur + 4.0, 0.0);
            }
        }
    }
    result
}

// ---- frames -----------------------------------------------------------------------------------

/// A fragment's or ref's span of participants.
#[derive(Debug, Clone)]
pub(crate) struct Frame {
    pub ast: String,
    pub left: f64,
    pub right: f64,
    pub children: Vec<Frame>,
}

/// A frame's horizontal extent.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FrameMetrics {
    pub x1: f64,
    pub x2: f64,
    pub content_inset_left: f64,
}

fn collect_frame(
    statements: &[&Statement],
    index: &HashMap<String, usize>,
    frames: &mut Vec<Frame>,
    origin: &str,
) -> (f64, f64) {
    let mut left = f64::INFINITY;
    let mut right = f64::NEG_INFINITY;
    let touch = |id: &str, left: &mut f64, right: &mut f64| {
        if let Some(&v) = index.get(id) {
            *left = jsnum::min(*left, v as f64);
            *right = jsnum::max(*right, v as f64);
        }
    };
    for stmt in statements {
        if let Some((from, to)) = stmt.endpoints() {
            touch(from, &mut left, &mut right);
            let explicit_or_not_return = match stmt {
                Statement::Return(r) => r.explicit_arrow,
                _ => true,
            };
            if explicit_or_not_return {
                touch(to, &mut left, &mut right);
            }
        }
        if let Statement::Call(c) = stmt {
            let inner: Vec<&Statement> = c.statements.iter().collect();
            let (l, r) = collect_frame(&inner, index, frames, &c.to);
            left = jsnum::min(left, l);
            right = jsnum::max(right, r);
            continue;
        }
        if !matches!(stmt, Statement::Fragment(_) | Statement::Ref(_)) {
            continue;
        }
        let frame = child_frame(stmt, index, origin);
        left = jsnum::min(left, frame.left);
        right = jsnum::max(right, frame.right);
        frames.push(frame);
    }
    (left, right)
}

fn child_frame(stmt: &Statement, index: &HashMap<String, usize>, origin: &str) -> Frame {
    let mut children = Vec::new();
    let (own_left, own_right) = match stmt {
        Statement::Ref(r) => r.participants.iter().fold(
            (f64::INFINITY, f64::NEG_INFINITY),
            |(l, rr), id| match index.get(id) {
                None => (l, rr),
                Some(&i) => (jsnum::min(i as f64, l), jsnum::max(i as f64, rr)),
            },
        ),
        Statement::Fragment(f) => {
            let flat: Vec<&Statement> = f
                .sections
                .iter()
                .flat_map(|s| s.statements.iter())
                .collect();
            collect_frame(&flat, index, &mut children, origin)
        }
        _ => (f64::INFINITY, f64::NEG_INFINITY),
    };
    // Two distinct endpoints define an explicit span. A single endpoint also includes the
    // caller, as the Core context frame does.
    let has_ref_span = matches!(stmt, Statement::Ref(_)) && own_left < own_right;
    let origin_index = if has_ref_span {
        None
    } else {
        index.get(origin).map(|&i| i as f64)
    };
    Frame {
        ast: stmt.ast().to_owned(),
        left: jsnum::min(origin_index.unwrap_or(f64::INFINITY), own_left),
        right: jsnum::max(origin_index.unwrap_or(f64::NEG_INFINITY), own_right),
        children,
    }
}

fn longest_path(frame: &Frame, left_edge: bool, ctx: &Ctx<'_>) -> usize {
    ctx.spend(frame.children.len() + 1);
    let edge = |f: &Frame| if left_edge { f.left } else { f.right };
    let mut depth = 0;
    if ctx.over() {
        return 1;
    }
    for child in &frame.children {
        if edge(child) == edge(frame) {
            depth = depth.max(longest_path(child, left_edge, ctx));
        }
    }
    depth + 1
}

/// The columns the frames are measured against.
pub(crate) struct FrameColumn {
    pub center_x: f64,
    pub slot_width: f64,
}

/// The measured frames and the border the outermost ones add.
pub(crate) struct CoreFrames {
    pub frames: HashMap<String, FrameMetrics>,
    pub left: f64,
    pub right: f64,
}

/// `measureCoreFrames`.
pub(crate) fn measure_core_frames(
    statements: &[Statement],
    index_of: &HashMap<String, usize>,
    columns: &[FrameColumn],
    ctx: &Ctx<'_>,
) -> CoreFrames {
    let flat: Vec<&Statement> = statements.iter().collect();
    let mut roots = Vec::new();
    collect_frame(&flat, index_of, &mut roots, IMPLICIT_STARTER);
    let mut frames = HashMap::new();
    let mut left = 0.0;
    let mut right = 0.0;
    let mut pending: Vec<(&Frame, bool)> = roots.iter().map(|f| (f, true)).collect();
    let column = |at: f64| -> Option<&FrameColumn> {
        (at.is_finite() && at >= 0.0)
            .then(|| columns.get(at as usize))
            .flatten()
    };
    while let Some((frame, is_root)) = pending.pop() {
        if ctx.over() {
            break;
        }
        let l = column(frame.left);
        let r = column(frame.right);
        let border_left = longest_path(frame, true, ctx) as f64 * FRAGMENT_PADDING;
        let border_right = longest_path(frame, false, ctx) as f64 * FRAGMENT_PADDING;
        if let (Some(l), Some(r)) = (l, r) {
            let span_left = l.center_x - l.slot_width / 2.0;
            let span_right = r.center_x + r.slot_width / 2.0;
            frames.insert(
                frame.ast.clone(),
                FrameMetrics {
                    x1: span_left - border_left,
                    content_inset_left: border_left + l.slot_width / 2.0,
                    x2: jsnum::max(span_right, span_left + 100.0) + border_right,
                },
            );
        } else {
            let width = columns
                .last()
                .map_or(0.0, |last| last.center_x + last.slot_width / 2.0);
            frames.insert(
                frame.ast.clone(),
                FrameMetrics {
                    x1: -border_left,
                    x2: jsnum::max(200.0, width) - border_left,
                    content_inset_left: border_left,
                },
            );
        }
        if is_root {
            left = jsnum::max(left, border_left);
            right = jsnum::max(right, border_right);
        }
        pending.extend(frame.children.iter().map(|c| (c, false)));
    }
    CoreFrames {
        frames,
        left,
        right,
    }
}
