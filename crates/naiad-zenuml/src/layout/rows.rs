// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/layout/rows.ts` and
// `src/layout/message-rows.ts` (the `px` units, which always have a Core row).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Lays out the statement rows: the messages, the occurrences, the comments, the fragments,
//! the refs and the dividers, at the positions ZenUML Core's vertical layout gives them.

use std::collections::HashMap;

use naiad_core::jsnum;
use naiad_core::text::{LabelBox, Style};

use super::columns::Columns;
use super::core::{
    Anchor, CoreFrames, CoreVertical, FrameColumn, Heading, Row, compute_return_debt,
    core_comment_position, core_message_height, core_return_endpoints, fragment_tab_rect,
    is_collapsed_core_return, layout_core_vertical, measure_core_frames,
    measure_fragment_tab_label, ref_body_offset, section_tab_title,
};
use super::measure::{
    Ctx, Fonts, Purpose, assignment_return, format_create_label, format_sync_label,
    measure_core_comment, measure_fragment_text,
};
use super::metrics::{
    COMMENT_LINE_HEIGHT, CORE_FRAGMENT_GUARD, CORE_FRAGMENT_HEADER,
    CORE_FRAGMENT_SECTION_SEPARATOR, CORE_FRAME_HEADER, CORE_PARTICIPANT_INSET_TOP,
    CORE_REF_HEIGHT, CORE_SELF_CALL_ASYNC, CORE_SELF_CALL_SYNC, CORE_STATEMENT_MARGIN,
    CORE_TRY_SECTION_LABEL, DIVIDER_BOX_HEIGHT, DIVIDER_PADDING_X, FRAME_STROKE, Metrics,
    REF_BODY_PADDING,
};
use super::{
    Activation, Comment, Divider, FragmentFrame, FragmentSectionLine, Message, Rect, RefStatement,
    SelfAssignment, SelfLoop, SequenceBadge,
};
use crate::emoji::resolve_emoji;
use crate::model::{
    Call, CallKind, Fragment, FragmentSection, IMPLICIT_STARTER, Reference, Statement, ZenumlModel,
};

/// What the rows lay out.
pub(crate) struct Rows {
    pub messages: Vec<Message>,
    /// `coreReturnBottomPad` of each message.
    pub return_bottom_pads: Vec<f64>,
    pub activations: Vec<Activation>,
    pub comments: Vec<Comment>,
    pub fragments: Vec<FragmentFrame>,
    pub refs: Vec<RefStatement>,
    pub dividers: Vec<Divider>,
    pub created_y: HashMap<String, f64>,
    pub core_borders: Option<(f64, f64)>,
    pub core_height: f64,
}

/// An open occurrence bar.
#[derive(Debug, Clone)]
struct Bar {
    participant: String,
    depth: usize,
    ast: String,
    x: f64,
    start_y: f64,
}

/// The options of a message to place.
struct MessageOpts {
    kind: &'static str,
    ast: String,
    from: String,
    to: String,
    label: String,
    assignee: Option<String>,
    virtual_starter: bool,
    dashed: bool,
    arrow_head: &'static str,
    implicit_return: bool,
    return_ordinal: Option<usize>,
}

/// Where a message goes.
struct Coords {
    from_x: f64,
    to_x: f64,
    y: f64,
    label_x: f64,
    label_y: f64,
    self_loop: Option<SelfLoop>,
    return_type: Option<String>,
    self_assignment: Option<SelfAssignment>,
    core_self_top: Option<f64>,
}

struct RowWalker<'a> {
    cols: &'a Columns,
    fonts: &'a Fonts,
    m: &'a Metrics,
    ctx: &'a Ctx<'a>,
    messages: Vec<Message>,
    return_bottom_pads: Vec<f64>,
    activations: Vec<Activation>,
    comments: Vec<Comment>,
    fragments: Vec<FragmentFrame>,
    refs: Vec<RefStatement>,
    dividers: Vec<Divider>,
    created_y: HashMap<String, f64>,
    y: f64,
    row: Option<usize>,
    core: CoreVertical,
    debt: HashMap<String, f64>,
    core_frames: CoreFrames,
    seq_no: usize,
    sequence_path: String,
    act_stacks: HashMap<String, Vec<Bar>>,
    frame_depth: usize,
}

fn tab_label_heading(label: &str, custom: bool) -> Heading {
    Heading {
        tab_label: label.to_owned(),
        custom_title: custom,
    }
}

/// `formatGuardLabel` for a section after the first.
fn guard_label_later(kind: &str, written: Option<&str>) -> String {
    match written.map(resolve_emoji).filter(|l| !l.is_empty()) {
        Some(label) => format!("[{kind} {label}]"),
        None => format!("[{kind}]"),
    }
}

/// `formatGuardLabel` for the first section: nothing without a label.
fn guard_label_first(written: Option<&str>) -> Option<String> {
    let label = resolve_emoji(written?);
    (!label.is_empty()).then(|| format!("[{label}]"))
}

struct Guard {
    condition: Option<String>,
    keyword: Option<String>,
}

/// `fragmentGuardText`.
fn fragment_guard_text(stmt: &Fragment) -> Guard {
    let written = stmt
        .sections
        .first()
        .and_then(|s| s.label.as_deref())
        .or(stmt.label.as_deref());
    let Some(written) = written.filter(|w| !w.is_empty()) else {
        return Guard {
            condition: None,
            keyword: None,
        };
    };
    let condition = resolve_emoji(written);
    let keyword = match stmt.fragment {
        "alt" | "opt" => Some("if".to_owned()),
        "loop" => Some(
            stmt.sections
                .first()
                .map_or_else(|| "loop".to_owned(), |s| s.kind.clone()),
        ),
        _ => None,
    };
    Guard {
        condition: Some(condition),
        keyword,
    }
}

impl<'a> RowWalker<'a> {
    fn row_top(&self, row: &Row) -> f64 {
        CORE_FRAME_HEADER + row.top + self.debt.get(&row.key).copied().unwrap_or(0.0)
    }

    fn cur(&self) -> &Row {
        &self.core.rows[self.row.unwrap_or(0)]
    }

    fn col(&self, id: &str) -> Option<&super::Participant> {
        self.cols.index_of.get(id).map(|&i| &self.cols.columns[i])
    }

    fn side(&self) -> f64 {
        (self.m.activation_width / 2.0).floor()
    }

    fn walk(&mut self, statements: &[Statement]) {
        let parent = self.sequence_path.clone();
        for stmt in statements {
            if self.ctx.over() {
                break;
            }
            if let Some(&i) = self.core.by_ast.get(stmt.ast()) {
                self.sequence_path = self.core.rows[i].number.clone();
            }
            self.walk_one(stmt);
        }
        self.sequence_path = parent;
    }

    fn walk_one(&mut self, stmt: &Statement) {
        let enclosing = self.row;
        let row_index = self.core.by_ast.get(stmt.ast()).copied();
        self.row = row_index;
        if let Some(i) = row_index {
            self.y = self.row_top(&self.core.rows[i].clone());
        }
        if stmt.comment().is_some_and(|c| !c.is_empty())
            && !(row_index.is_some() && matches!(stmt, Statement::Fragment(_)))
        {
            self.place_comment(stmt);
        }
        match stmt {
            Statement::Call(c) => match c.kind {
                CallKind::Sync { .. } => self.place_sync(c),
                CallKind::Create => self.place_create(c),
            },
            Statement::Async(s) => {
                self.emit_message(MessageOpts {
                    kind: "async",
                    ast: s.ast.clone(),
                    from: s.from.clone(),
                    to: s.to.clone(),
                    label: s.label.clone(),
                    assignee: None,
                    virtual_starter: false,
                    dashed: false,
                    arrow_head: "open",
                    implicit_return: false,
                    return_ordinal: None,
                });
            }
            Statement::Return(s) => {
                self.emit_message(MessageOpts {
                    kind: "return",
                    ast: s.ast.clone(),
                    from: s.from.clone(),
                    to: s.to.clone(),
                    label: s.label.clone(),
                    assignee: None,
                    virtual_starter: false,
                    dashed: true,
                    arrow_head: "open",
                    implicit_return: false,
                    return_ordinal: None,
                });
            }
            Statement::Fragment(f) => self.place_fragment(f),
            Statement::Ref(r) => self.place_ref(r),
            Statement::Divider(d) => self.place_divider(d),
        }
        if let Some(i) = row_index {
            let row = &self.core.rows[i];
            self.y = self.row_top(row) + row.height + CORE_STATEMENT_MARGIN;
        }
        self.row = enclosing;
    }

    fn active_depth(&self, participant: &str) -> usize {
        self.act_stacks.get(participant).map_or(0, Vec::len)
    }

    fn anchor_x(&self, participant: &str, side: &str) -> f64 {
        let Some(col) = self.col(participant) else {
            return 0.0;
        };
        let Some(top) = self.act_stacks.get(participant).and_then(|s| s.last()) else {
            return col.center_x;
        };
        match side {
            "left" => top.x,
            "right" => top.x + self.m.activation_width,
            _ => top.x + self.m.activation_width / 2.0,
        }
    }

    fn push_activation(
        &mut self,
        participant: &str,
        ast: &str,
        start_y: f64,
        virtual_starter: bool,
    ) -> Option<Bar> {
        let center = if virtual_starter {
            0.0
        } else {
            self.col(participant)?.center_x
        };
        let stack = self.act_stacks.entry(participant.to_owned()).or_default();
        let depth = stack.len();
        let x = center - (self.m.activation_width / 2.0).floor()
            + depth as f64 * self.m.activation_step_x;
        let bar = Bar {
            participant: participant.to_owned(),
            depth,
            ast: ast.to_owned(),
            x,
            start_y,
        };
        stack.push(bar.clone());
        Some(bar)
    }

    fn pop_activation(&mut self, bar: Option<&Bar>, end_y: f64) {
        let Some(bar) = bar else {
            return;
        };
        if let Some(stack) = self.act_stacks.get_mut(&bar.participant) {
            stack.pop();
        }
        let height = jsnum::max(self.m.activation_min_height, end_y - bar.start_y);
        self.activations.push(Activation {
            depth: bar.depth,
            rect: Rect {
                x: bar.x,
                y: bar.start_y,
                width: self.m.activation_width,
                height,
            },
            ast: bar.ast.clone(),
        });
    }

    fn comment_anchor_column(&self, stmt: &Statement) -> Option<&super::Participant> {
        match stmt {
            Statement::Ref(r) => match r.participants.first() {
                Some(first) => self.col(first),
                None => self.cols.columns.first(),
            },
            Statement::Fragment(_) | Statement::Divider(_) => self.cols.columns.first(),
            _ => {
                let (from, to) = stmt.endpoints()?;
                self.col(to).or_else(|| self.col(from))
            }
        }
    }

    fn place_comment(&mut self, stmt: &Statement) {
        let text = stmt.comment().unwrap_or("");
        let endpoints = stmt.endpoints();
        let from = match endpoints {
            Some((from, _)) => self.col(from),
            None => self.comment_anchor_column(stmt),
        };
        let to = endpoints.and_then(|(_, to)| self.col(to));
        let create = matches!(stmt, Statement::Call(c) if matches!(c.kind, CallKind::Create));
        let anchor = match (from, to) {
            (Some(f), Some(t)) if create && f.center_x > t.center_x => Some(t),
            _ => from,
        };
        let anchor_x = anchor.map_or(10.0, |a| a.center_x);
        let label_box = measure_core_comment(text, &self.fonts.bold, self.ctx);
        // A taller user-configured participant can extend into the default Core text band.
        let anchor_bottom =
            CORE_FRAME_HEADER + CORE_PARTICIPANT_INSET_TOP + self.cols.header_height;
        let top = jsnum::max(self.y, anchor_bottom);
        let inside = endpoints.is_some_and(|(from, _)| self.active_depth(from) > 0);
        let placement = core_comment_position(
            top,
            anchor_x,
            inside,
            self.side(),
            label_box.lines.len().max(1),
        );
        let rect = Rect {
            x: placement.x,
            y: top,
            width: label_box.width,
            height: placement.height,
        };
        self.y += rect.height;
        self.comments.push(Comment {
            ast: stmt.ast().to_owned(),
            rect,
            label_box,
            baseline: placement.baseline,
            line_height: placement.line_height,
        });
    }

    fn next_sequence_number(&mut self, implicit_return: bool) -> bool {
        if self.m.show_sequence_numbers && !implicit_return {
            self.seq_no += 1;
            true
        } else {
            false
        }
    }

    fn resolve_target_x(
        &self,
        to: &str,
        to_col: Option<&super::Participant>,
        ltr: bool,
        kind: &str,
    ) -> f64 {
        if let Some(col) = to_col
            && (kind == "sync" || kind == "async")
        {
            let side = self.side();
            let depth = self.active_depth(to) as f64;
            let direction = if ltr { -1.0 } else { 1.0 };
            return if kind == "sync" {
                col.center_x + direction * side + depth * side
            } else {
                col.center_x + direction * depth * side
            };
        }
        self.anchor_x(to, if ltr { "left" } else { "right" })
    }

    fn resolve_message_endpoints(&self, opts: &MessageOpts) -> (f64, f64) {
        let from_col = self.col(&opts.from);
        let to_col = self.col(&opts.to);
        if opts.kind == "return"
            && let (Some(f), Some(t)) = (from_col, to_col)
        {
            return core_return_endpoints(
                Anchor {
                    position: f.center_x,
                    layers: self.active_depth(&opts.from) as f64,
                },
                Anchor {
                    position: t.center_x,
                    layers: self.active_depth(&opts.to) as f64,
                },
                self.side(),
            );
        }
        let ltr = from_col.map_or(0.0, |c| c.center_x) <= to_col.map_or(0.0, |c| c.center_x);
        let depth = self.active_depth(&opts.from);
        let from_x = match from_col {
            Some(col) if depth > 0 && opts.kind != "return" => {
                col.center_x
                    + (depth as f64 - if ltr { 0.0 } else { 2.0 }) * self.m.activation_step_x
            }
            _ => self.anchor_x(&opts.from, if ltr { "right" } else { "left" }),
        };
        (
            from_x,
            self.resolve_target_x(&opts.to, to_col, ltr, opts.kind),
        )
    }

    fn measure_sequence_badge(
        &self,
        coords: &Coords,
        label_width: f64,
        kind: &str,
        return_ordinal: Option<usize>,
    ) -> Option<SequenceBadge> {
        if !self.m.show_sequence_numbers {
            return None;
        }
        let text = match return_ordinal {
            None => self.sequence_path.clone(),
            Some(n) => format!("{}.{n}", self.sequence_path),
        };
        let width = self
            .ctx
            .measurer
            .width(&text, &self.fonts.small, Style::NONE)
            + 8.0;
        let straight = coords.self_loop.is_none() && kind != "return";
        let edge = jsnum::min(coords.from_x, coords.to_x) - 4.0
            + if straight || coords.self_loop.is_some() {
                1.0
            } else {
                0.0
            };
        // A starter label can be wider than the fixed span to the first lifeline.
        let right = jsnum::min(edge, coords.label_x - label_width / 2.0 - 3.0);
        let baseline = if let Some(top) = coords.core_self_top {
            top + 12.0
        } else if kind == "return" {
            coords.y.floor() - 3.0
        } else if kind == "create" {
            coords.y - 3.0
        } else {
            coords.y - 3.5
        };
        Some(SequenceBadge {
            text,
            rect: Rect {
                x: right - width,
                y: baseline - 12.0,
                width,
                height: 16.0,
            },
        })
    }

    fn record_message(&mut self, opts: &MessageOpts, coords: Coords, label_box: LabelBox) {
        let badge =
            self.measure_sequence_badge(&coords, label_box.width, opts.kind, opts.return_ordinal);
        let pad = (opts.kind == "return"
            && !opts.implicit_return
            && is_collapsed_core_return(self.row.map(|i| &self.core.rows[i])))
        .then_some(45.5);
        self.return_bottom_pads
            .push(pad.unwrap_or(if opts.implicit_return { 46.0 } else { 44.5 }));
        self.messages.push(Message {
            kind: opts.kind,
            ast: opts.ast.clone(),
            from: opts.from.clone(),
            to: opts.to.clone(),
            from_x: coords.from_x,
            to_x: coords.to_x,
            y: coords.y,
            core_self_top: coords.core_self_top,
            self_loop: coords.self_loop,
            label: opts.label.clone(),
            return_type: coords.return_type,
            self_assignment: coords.self_assignment,
            label_box,
            label_x: coords.label_x,
            label_y: coords.label_y,
            dashed: opts.dashed,
            arrow_head: opts.arrow_head,
            sequence_badge: badge,
        });
    }

    fn message_y(&self, kind: &str, implicit_return: bool, label_box: &LabelBox) -> f64 {
        let row = self.row.map(|i| &self.core.rows[i]);
        if let Some(row) = row {
            if kind == "sync" || kind == "async" {
                return self.row_top(row)
                    + row.comment_height
                    + core_message_height(kind == "async", false)
                    - 0.5;
            }
            if kind == "return" && !implicit_return {
                let offset = row.comment_height;
                return self.row_top(row)
                    + offset
                    + if is_collapsed_core_return(Some(row)) {
                        16.5
                    } else {
                        15.5
                    };
            }
        }
        self.y + 15.0 * label_box.lines.len() as f64 + 0.5
    }

    fn emit_message(&mut self, opts: MessageOpts) -> usize {
        self.next_sequence_number(opts.implicit_return);
        let label_box = self.ctx.measure_free(&opts.label, &self.fonts.main);
        let self_return = opts.kind == "return" && opts.from == opts.to;
        if opts.from == opts.to && !self_return && !opts.virtual_starter {
            return self.emit_self_message(opts, label_box);
        }
        let (end_from, end_to) = self.resolve_message_endpoints(&opts);
        let from_x = if opts.virtual_starter {
            self.anchor_x(&opts.from, "left")
        } else {
            end_from
        };
        let to_x = if opts.virtual_starter {
            (self.m.activation_width / 2.0).floor()
        } else {
            end_to
        };
        let msg_y = self.message_y(opts.kind, opts.implicit_return, &label_box);
        let direction = sign(to_x - from_x);
        let label_x = if self_return {
            from_x + 20.0 + label_box.width / 2.0
        } else {
            (from_x + to_x) / 2.0
                + ((if opts.kind == "return" { 0.0 } else { 0.5 }) - direction * 3.5)
        };
        let label_y = jsnum::min(
            msg_y - 2.5 + label_box.height / 2.0 - label_box.baseline,
            msg_y - label_box.height / 2.0,
        );
        self.record_message(
            &opts,
            Coords {
                from_x,
                to_x,
                y: msg_y,
                label_x,
                label_y,
                self_loop: None,
                return_type: None,
                self_assignment: None,
                core_self_top: None,
            },
            label_box,
        );
        self.messages.len() - 1
    }

    fn emit_self_message(&mut self, opts: MessageOpts, label_box: LabelBox) -> usize {
        let row = self.cur().clone();
        let start_x = match self.col(&opts.from) {
            Some(col) => col.center_x + self.active_depth(&opts.from) as f64 * self.side(),
            None => self.anchor_x(&opts.from, "right"),
        };
        let core_top = CORE_FRAME_HEADER + row.top + row.comment_height;
        let self_call = if opts.kind == "async" {
            CORE_SELF_CALL_ASYNC
        } else {
            CORE_SELF_CALL_SYNC
        };
        let msg_y = core_top + self_call.arrow_top + 2.0;
        let right = start_x + self.m.self_loop_reach;
        let bottom = core_top + self_call.arrow_top + 15.0;
        let label_x = start_x + 6.0 + label_box.width / 2.0;
        let label_y = jsnum::min(
            msg_y - label_box.height / 2.0,
            core_top + self_call.label_baseline - label_box.baseline + label_box.height / 2.0,
        );
        let self_assignment = opts
            .assignee
            .as_deref()
            .map(|name| self.self_assignment(name, start_x));
        let measured = match &self_assignment {
            Some(a) => LabelBox {
                width: a.signature_x - start_x - 6.0 + label_box.width,
                ..label_box
            },
            None => label_box,
        };
        self.record_message(
            &opts,
            Coords {
                from_x: start_x,
                to_x: start_x,
                y: msg_y,
                label_x,
                label_y,
                self_loop: Some(SelfLoop { right, bottom }),
                return_type: None,
                self_assignment,
                core_self_top: Some(core_top),
            },
            measured,
        );
        self.messages.len() - 1
    }

    fn self_assignment(&self, name: &str, from_x: f64) -> SelfAssignment {
        let width = |text: &str| {
            self.ctx
                .core_text_width(text, &self.fonts.main, Purpose::Svg)
        };
        let equals_x = from_x + 6.0 + width(name) + 4.0;
        SelfAssignment {
            name: name.to_owned(),
            equals_x,
            signature_x: equals_x + width("=") + 4.0,
        }
    }

    fn place_sync(&mut self, stmt: &Call) {
        let CallKind::Sync { method } = &stmt.kind else {
            return;
        };
        let assignee = stmt.assignee.as_deref().filter(|a| !a.is_empty()).map(|a| {
            [Some(a), stmt.assignee_type.as_deref()]
                .into_iter()
                .flatten()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(":")
        });
        let at = self.emit_message(MessageOpts {
            kind: "sync",
            ast: stmt.ast.clone(),
            from: stmt.from.clone(),
            to: stmt.to.clone(),
            label: format_sync_label(method, stmt.args.as_deref()),
            assignee,
            virtual_starter: stmt.targets_virtual_starter,
            dashed: false,
            arrow_head: "filled",
            implicit_return: false,
            return_ordinal: None,
        });
        let msg = &self.messages[at];
        let bar_start = if msg.core_self_top.is_some() && self.row.is_some() {
            let row = self.cur();
            self.row_top(row) + row.comment_height + core_message_height(false, true) - 0.5
        } else {
            msg.self_loop.map_or(msg.y, |l| l.bottom)
        };
        self.run_call_body(stmt, bar_start);
    }

    fn place_create(&mut self, stmt: &Call) {
        let can_box = self
            .col(&stmt.to)
            .is_some_and(|c| c.created_by.as_deref() == Some(stmt.ast.as_str()))
            && stmt.from != stmt.to
            && !self.created_y.contains_key(&stmt.to);
        let bar_start = if can_box {
            self.place_created_box(stmt)
        } else {
            let at = self.emit_message(MessageOpts {
                kind: "create",
                ast: stmt.ast.clone(),
                from: stmt.from.clone(),
                to: stmt.to.clone(),
                label: format_create_label(stmt.args.as_deref()),
                assignee: None,
                virtual_starter: false,
                dashed: false,
                arrow_head: "filled",
                implicit_return: false,
                return_ordinal: None,
            });
            let msg = &self.messages[at];
            msg.self_loop.map_or(msg.y, |l| l.bottom)
        };
        self.run_call_body(stmt, bar_start);
    }

    fn place_created_box(&mut self, stmt: &Call) -> f64 {
        let row_top = self.cur().top;
        let top = jsnum::max(
            CORE_FRAME_HEADER + 28.0,
            CORE_FRAME_HEADER
                + self
                    .core
                    .creation_tops
                    .get(&stmt.to)
                    .copied()
                    .unwrap_or(row_top),
        );
        self.created_y.insert(stmt.to.clone(), top);
        let label = format_create_label(stmt.args.as_deref());
        let label_box = self.ctx.measure_free(&label, &self.fonts.main);
        let to_col = self.col(&stmt.to).cloned();
        let Some(to_col) = to_col else {
            return top;
        };
        let from = self.col(&stmt.from).map_or(0.0, |c| c.center_x);
        let ltr = from <= to_col.center_x;
        let depth = self.active_depth(&stmt.from) as f64;
        let from_x = from + if ltr { 1.0 } else { -1.0 } * depth * self.side();
        let to_x = if ltr {
            to_col.x
        } else {
            to_col.x + to_col.width
        };
        let y = top + to_col.height / 2.0;
        let label_x = (from_x + to_x) / 2.0 + if ltr { -2.5 } else { 3.5 };
        self.next_sequence_number(false);
        let opts = MessageOpts {
            kind: "create",
            ast: stmt.ast.clone(),
            from: stmt.from.clone(),
            to: stmt.to.clone(),
            label,
            assignee: None,
            virtual_starter: false,
            dashed: true,
            arrow_head: "open",
            implicit_return: false,
            return_ordinal: None,
        };
        let label_y = jsnum::min(
            y - label_box.height / 2.0,
            y - 3.0 + label_box.height / 2.0 - label_box.baseline,
        );
        self.record_message(
            &opts,
            Coords {
                from_x,
                to_x,
                y,
                label_x,
                label_y,
                self_loop: None,
                return_type: None,
                self_assignment: None,
                core_self_top: None,
            },
            label_box,
        );
        top + to_col.height
    }

    fn run_call_body(&mut self, stmt: &Call, bar_start: f64) {
        let Some(row_index) = self.row else {
            return;
        };
        let row = self.core.rows[row_index].clone();
        let is_sync = matches!(stmt.kind, CallKind::Sync { .. });
        let top = bar_start - if is_sync { 1.5 } else { 2.0 };
        let virtual_starter = is_sync && stmt.targets_virtual_starter;
        let participant = if virtual_starter {
            IMPLICIT_STARTER
        } else {
            stmt.to.as_str()
        };
        let bar = self.push_activation(participant, &stmt.ast, top, virtual_starter);
        self.walk(&stmt.statements);
        let message_height = if is_sync {
            core_message_height(false, row.is_self)
        } else {
            40.0
        };
        let inner_debt = self
            .debt
            .get(&format!("inner:{}", stmt.ast))
            .copied()
            .unwrap_or(0.0);
        let assignment = assignment_return(stmt);
        let height = if is_sync {
            row.height - message_height - row.comment_height
                + 2.0
                + inner_debt
                + if assignment.is_some() && row.has_block {
                    4.0
                } else {
                    0.0
                }
        } else {
            jsnum::max(self.row_top(&row) + row.height - top, 24.0)
        };
        self.pop_activation(bar.as_ref(), top + height);
        if let Some(assignment) = assignment {
            self.emit_core_assignment_return(
                stmt,
                assignment,
                top + height - 2.0,
                bar.as_ref().map_or(0, |b| b.depth),
            );
        }
    }

    /// Core places the synthetic return at the bottom of the occurrence.
    fn assignment_return_endpoints(&self, stmt: &Call, bar_depth: usize) -> (f64, f64) {
        let from = self.col(&stmt.to).map_or(0.0, |c| c.center_x);
        let to = self.col(&stmt.from).map_or(0.0, |c| c.center_x);
        let side = self.side();
        let ltr = to < from;
        let from_x = from + if ltr { -side } else { side } + 1.0 + bar_depth as f64 * side;
        let sender_depth = self.active_depth(&stmt.from) as f64;
        let sync = matches!(stmt.kind, CallKind::Sync { .. });
        let shift = if !sync {
            if sender_depth != 0.0 {
                jsnum::max(sender_depth - 1.0, 0.0) * side + if ltr { side + 2.0 } else { -side }
            } else {
                0.0
            }
        } else if sender_depth == 0.0 {
            if ltr { 2.0 } else { 1.0 }
        } else if ltr {
            sender_depth * side + 2.0
        } else {
            (sender_depth - 2.0) * side
        };
        (from_x, to + shift)
    }

    fn emit_core_assignment_return(
        &mut self,
        stmt: &Call,
        assignment: &str,
        y: f64,
        bar_depth: usize,
    ) {
        let (from_x, to_x) = self.assignment_return_endpoints(stmt, bar_depth);
        let label_box = self.ctx.measure_free(assignment, &self.fonts.main);
        let opts = MessageOpts {
            kind: "return",
            ast: stmt.ast.clone(),
            from: stmt.to.clone(),
            to: stmt.from.clone(),
            label: assignment.to_owned(),
            assignee: None,
            virtual_starter: false,
            dashed: true,
            arrow_head: "open",
            implicit_return: true,
            return_ordinal: Some(stmt.statements.len() + 1),
        };
        let return_type = stmt.assignee_type.clone();
        let direction = if from_x > to_x { 1.0 } else { -1.0 };
        let label_x = (from_x + to_x) / 2.0 + direction * 3.5;
        let width = |text: &str| {
            self.ctx
                .core_text_width(text, &self.fonts.main, Purpose::Svg)
        };
        let typed_width = return_type
            .as_deref()
            .filter(|t| !t.is_empty())
            .map_or(0.0, |t| width(assignment) + width(":") + width(t));
        let wide = return_type.is_some() && typed_width + 16.0 > (to_x - from_x).abs() - 7.0;
        let label_y = jsnum::min(
            y - label_box.height / 2.0,
            y - 3.0 + label_box.height / 2.0 - label_box.baseline,
        );
        let measured = if return_type.as_deref().is_some_and(|t| !t.is_empty()) {
            LabelBox {
                width: typed_width + 8.0,
                ..label_box
            }
        } else {
            label_box
        };
        self.record_message(
            &opts,
            Coords {
                from_x,
                to_x,
                y,
                label_x: if wide {
                    jsnum::min(from_x, to_x)
                        + if direction > 0.0 { 7.0 } else { 0.0 }
                        + (typed_width + 16.0) / 2.0
                } else {
                    label_x
                },
                label_y,
                self_loop: None,
                return_type,
                self_assignment: None,
                core_self_top: None,
            },
            measured,
        );
    }

    // ---- fragments ---------------------------------------------------------------------

    fn place_fragment_divider(
        &mut self,
        sec: &FragmentSection,
        kind: &str,
        previous_y: f64,
    ) -> FragmentSectionLine {
        self.y += CORE_FRAGMENT_SECTION_SEPARATOR;
        let row = sec
            .statements
            .first()
            .and_then(|first| self.core.by_ast.get(first.ast()))
            .map(|&i| &self.core.rows[i]);
        let guard_height = if kind == "try" {
            CORE_TRY_SECTION_LABEL
        } else {
            CORE_FRAGMENT_GUARD
        };
        let div_y = row.map_or(previous_y, |r| {
            CORE_FRAME_HEADER + r.top - guard_height - 17.0
        });
        let sec_text = guard_label_later(&sec.kind, sec.label.as_deref());
        // The label box is measured for its warnings alone.
        self.ctx.measure_resolved(&sec_text, &self.fonts.small);
        self.y = div_y + guard_height;
        let condition = resolve_emoji(sec.label.as_deref().unwrap_or(""));
        let section_font = if kind == "try" {
            &self.fonts.bold
        } else {
            &self.fonts.small
        };
        let keyword = measure_fragment_text(&sec.kind, section_font, self.ctx, true);
        let condition_width = (kind == "try").then(|| {
            self.ctx
                .core_text_width(&condition, &self.fonts.bold, Purpose::Svg)
        });
        FragmentSectionLine {
            ast: Some(sec.ast.clone()),
            kind: sec.kind.clone(),
            y: div_y,
            keyword: Some(keyword),
            condition: Some(condition),
            condition_width,
            content_inset_left: None,
        }
    }

    fn walk_fragment_sections(&mut self, stmt: &Fragment, top_y: f64) -> Vec<FragmentSectionLine> {
        let mut sections: Vec<FragmentSectionLine> = Vec::new();
        for (i, sec) in stmt.sections.iter().enumerate() {
            if i > 0 {
                let previous = sections.last().map_or(top_y, |s| s.y);
                let line = self.place_fragment_divider(sec, stmt.fragment, previous);
                sections.push(line);
            }
            if !sec.statements.is_empty() {
                self.y += CORE_STATEMENT_MARGIN;
            }
            self.walk(&sec.statements);
        }
        sections
    }

    fn place_fragment(&mut self, stmt: &Fragment) {
        let depth = self.frame_depth;
        let top_y = self.y;
        let row = self.cur().clone();
        let comment_height = row.comment_height;
        let custom_title = (stmt.fragment == "section")
            .then(|| stmt.label.as_deref().filter(|l| !l.is_empty()))
            .flatten()
            .map(section_tab_title)
            .filter(|t| !t.is_empty());
        let (heading, guard, guard_label) = if let Some(custom) = &custom_title {
            // The tab label is measured for its warnings alone.
            self.ctx.measure_free(custom, &self.fonts.bold);
            (
                tab_label_heading(custom, true),
                Guard {
                    condition: None,
                    keyword: None,
                },
                None,
            )
        } else {
            self.ctx.measure_free(stmt.fragment, &self.fonts.bold);
            let first = stmt.sections.first();
            let guard_label = guard_label_first(first.map_or(stmt.label.as_deref(), |s| {
                s.label.as_deref().or(stmt.label.as_deref())
            }));
            if let Some(label) = &guard_label {
                self.ctx.measure_resolved(label, &self.fonts.small);
            }
            (
                tab_label_heading(stmt.fragment, false),
                fragment_guard_text(stmt),
                guard_label,
            )
        };
        let primary_guard = stmt.fragment == "alt" || guard_label.is_some();
        self.y = top_y
            + CORE_FRAGMENT_HEADER
            + comment_height
            + if primary_guard {
                CORE_FRAGMENT_GUARD
            } else {
                0.0
            };
        self.frame_depth += 1;
        let mut sections = self.walk_fragment_sections(stmt, top_y);
        self.frame_depth -= 1;
        let core_frame = self.core_frames.frames.get(&stmt.ast).copied();
        let (x1, x2, inset) = core_frame.map_or_else(
            || {
                let first = self.cols.columns.first().map_or(0.0, |c| c.x);
                let last = self.cols.columns.last().map_or(200.0, |c| c.x + c.width);
                (first, last, 0.0)
            },
            |f| (f.x1, f.x2, f.content_inset_left),
        );
        if sections.is_empty() && core_frame.is_some() && stmt.fragment == "par" {
            for statement in stmt
                .sections
                .first()
                .map_or(&[][..], |s| s.statements.get(1..).unwrap_or(&[]))
            {
                if let Some(&i) = self.core.by_ast.get(statement.ast()) {
                    sections.push(FragmentSectionLine {
                        ast: None,
                        kind: "par".to_owned(),
                        y: CORE_FRAME_HEADER + self.core.rows[i].top - 1.0,
                        keyword: None,
                        condition: None,
                        condition_width: None,
                        content_inset_left: Some(inset),
                    });
                }
            }
        }
        let bottom_y = self.row_top(&row) + row.height;
        let rect = Rect {
            x: x1,
            y: top_y,
            width: x2 - x1,
            height: bottom_y - top_y,
        };
        self.place_core_fragment_comment(stmt, x1, top_y, comment_height);
        let number = self
            .m
            .show_sequence_numbers
            .then(|| self.sequence_path.clone());
        let number_width = number.as_ref().map_or(0.0, |n| {
            (self.ctx.measurer.width(n, &self.fonts.small, Style::NONE) * 64.0).ceil() / 64.0
        });
        let guard_heading = guard
            .keyword
            .as_deref()
            .map(|k| measure_fragment_text(k, &self.fonts.small, self.ctx, true));
        let svg_tab_label = measure_fragment_tab_label(&heading, self.fonts, self.ctx);
        let svg_tab = fragment_tab_rect(
            rect.x + 1.0,
            top_y + 1.0 + comment_height,
            svg_tab_label.width,
            number.as_deref(),
            number_width,
        );
        self.fragments.push(FragmentFrame {
            ast: stmt.ast.clone(),
            number,
            number_width,
            fragment: stmt.fragment,
            depth,
            rect,
            tab_rect: svg_tab,
            header_y: Some(svg_tab.y),
            svg_tab_label,
            ref_title: None,
            ref_content_inset: 0.0,
            guard_condition: guard.condition,
            guard_heading,
            sections,
        });
        self.y = bottom_y + CORE_STATEMENT_MARGIN;
    }

    fn place_core_fragment_comment(&mut self, stmt: &Fragment, left: f64, top: f64, height: f64) {
        let Some(comment) = stmt.comment.as_deref().filter(|c| !c.is_empty()) else {
            return;
        };
        if height == 0.0 {
            return;
        }
        let label_box = measure_core_comment(comment, &self.fonts.bold, self.ctx);
        self.comments.push(Comment {
            ast: stmt.ast.clone(),
            rect: Rect {
                x: left + 1.0,
                y: top + 1.0,
                width: label_box.width,
                height,
            },
            label_box,
            baseline: top + 16.0,
            line_height: 20.0,
        });
    }

    fn place_ref(&mut self, stmt: &Reference) {
        let row = self.cur().clone();
        // The tab is measured for its warnings alone.
        self.ctx.measure_free("ref", &self.fonts.bold);
        let label_box = self.ctx.measure_resolved(&stmt.label, &self.fonts.title);
        let number = self
            .m
            .show_sequence_numbers
            .then(|| self.sequence_path.clone());
        let number_width = number.as_ref().map_or(0.0, |n| {
            (self.ctx.core_text_width(n, &self.fonts.small, Purpose::Svg) * 64.0).ceil() / 64.0
        });
        let heading = tab_label_heading("ref", false);
        let svg_tab_label = measure_fragment_tab_label(&heading, self.fonts, self.ctx);
        let svg_tab = fragment_tab_rect(
            0.0,
            0.0,
            svg_tab_label.width,
            number.as_deref(),
            number_width,
        );
        let core_frame = self.core_frames.frames.get(&stmt.ast).copied();
        let inset = core_frame.map_or(0.0, |f| f.content_inset_left);
        // The shifted centre still needs padding on the tighter side of the frame.
        let body_padding = 2.0 * (ref_body_offset(inset).abs() + REF_BODY_PADDING);
        let min_w = jsnum::max(svg_tab.width.ceil() + 22.0, label_box.width + body_padding);
        let (x1, x2) = match core_frame {
            Some(f) => (f.x1, f.x2),
            None => {
                let targets: Vec<&super::Participant> = stmt
                    .participants
                    .iter()
                    .filter_map(|id| self.col(id))
                    .collect();
                let columns: Vec<&super::Participant> = if targets.is_empty() {
                    self.cols.columns.iter().collect()
                } else {
                    targets
                };
                if columns.is_empty() {
                    (
                        0.0,
                        jsnum::max(self.m.participant_min_width, self.m.empty_width),
                    )
                } else {
                    (
                        columns
                            .iter()
                            .fold(f64::INFINITY, |a, c| jsnum::min(a, c.x)),
                        columns
                            .iter()
                            .fold(f64::NEG_INFINITY, |a, c| jsnum::max(a, c.x + c.width)),
                    )
                }
            }
        };
        let (x1, x2) = if x2 - x1 >= min_w {
            (x1, x2)
        } else {
            (x1, x1 + min_w)
        };
        let height = row.height - row.comment_height;
        let top_y = self.y;
        let rect = Rect {
            x: x1,
            y: top_y,
            width: x2 - x1,
            height,
        };
        let tab_rect = Rect {
            x: x1 + 1.0,
            y: top_y + 1.0,
            ..svg_tab
        };
        self.fragments.push(FragmentFrame {
            ast: stmt.ast.clone(),
            number,
            number_width,
            fragment: "ref",
            depth: self.frame_depth,
            rect,
            tab_rect,
            header_y: None,
            svg_tab_label,
            ref_title: Some(label_box),
            ref_content_inset: inset,
            guard_condition: None,
            guard_heading: None,
            sections: Vec::new(),
        });
        self.refs.push(RefStatement { rect });
        self.y = top_y + height;
    }

    fn place_divider(&mut self, stmt: &crate::model::Divider) {
        let row = self.cur().clone();
        // The label box is measured for its warnings alone.
        self.ctx.measure_free(&stmt.label, &self.fonts.bold);
        let (Some(first), Some(last)) = (self.cols.columns.first(), self.cols.columns.last())
        else {
            return;
        };
        // Core builds dividers from the raw column span before frame expansion.
        let x1 = first.center_x - first.slot_width / 2.0;
        let right = last.center_x + last.slot_width / 2.0;
        let x2 = jsnum::max(x1 + 200.0, right);
        let y = self.y + (row.height - row.comment_height) / 2.0;
        let label = resolve_emoji(&stmt.label);
        let width = self
            .ctx
            .core_text_width(&label, &self.fonts.bold, Purpose::Svg);
        let box_width = width + 2.0 * (DIVIDER_PADDING_X + FRAME_STROKE);
        self.dividers.push(Divider {
            ast: stmt.ast.clone(),
            label,
            x1,
            x2,
            y,
            label_width: width,
            label_rect: Rect {
                x: (x1 + x2 - box_width) / 2.0,
                y: y - DIVIDER_BOX_HEIGHT / 2.0,
                width: box_width,
                height: DIVIDER_BOX_HEIGHT,
            },
        });
    }
}

/// `Math.sign`.
fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// `layoutRows`: lays out every statement row top to bottom.
pub(crate) fn layout_rows(
    model: &ZenumlModel,
    cols: &Columns,
    fonts: &Fonts,
    m: &Metrics,
    ctx: &Ctx<'_>,
    empty_after: &HashMap<String, usize>,
) -> Rows {
    let measure_comment = |stmt: &Statement| -> f64 {
        match stmt.comment().filter(|c| !c.is_empty()) {
            Some(comment) => {
                measure_core_comment(comment, &fonts.bold, ctx)
                    .lines
                    .len()
                    .max(1) as f64
                    * COMMENT_LINE_HEIGHT
            }
            None => 0.0,
        }
    };
    let measure_ref = |stmt: &Reference| -> f64 {
        jsnum::max(
            CORE_REF_HEIGHT,
            54.0 + ctx.measure_free(&stmt.label, &fonts.title).height,
        )
    };
    let core = layout_core_vertical(
        &model.statements,
        &measure_comment,
        &measure_ref,
        empty_after,
    );
    let debt = compute_return_debt(&core.rows, 16.0, ctx);
    let frame_columns: Vec<FrameColumn> = cols
        .columns
        .iter()
        .map(|c| FrameColumn {
            center_x: c.center_x,
            slot_width: c.slot_width,
        })
        .collect();
    let core_frames = measure_core_frames(&model.statements, &cols.index_of, &frame_columns, ctx);
    let core_height = core.total_height;
    let core_borders = Some((core_frames.left, core_frames.right));
    let mut walker = RowWalker {
        cols,
        fonts,
        m,
        ctx,
        messages: Vec::new(),
        return_bottom_pads: Vec::new(),
        activations: Vec::new(),
        comments: Vec::new(),
        fragments: Vec::new(),
        refs: Vec::new(),
        dividers: Vec::new(),
        created_y: HashMap::new(),
        y: 0.0,
        row: None,
        core,
        debt,
        core_frames,
        seq_no: 0,
        sequence_path: String::new(),
        act_stacks: HashMap::new(),
        frame_depth: 0,
    };
    walker.walk(&model.statements);
    Rows {
        messages: walker.messages,
        return_bottom_pads: walker.return_bottom_pads,
        activations: walker.activations,
        comments: walker.comments,
        fragments: walker.fragments,
        refs: walker.refs,
        dividers: walker.dividers,
        created_y: walker.created_y,
        core_borders,
        core_height,
    }
}
