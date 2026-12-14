// Ported from @mermaid-js/diagram-zenuml 13.0.0-beta.1, `src/layout/rows.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The statement rows: every statement is placed top to bottom from the first row's y, each
//! message's end on the activation bar of its participant, and each fragment's frame widened to
//! its content.

use std::collections::HashMap;

use naiad_core::jsnum;
use naiad_core::text::LabelBox;

use super::columns::{Column, Columns, assignee_label};
use super::{
    Activation, ArrowHead, Comment, Ctx, Divider, Fonts, Fragment, FragmentSection, Guard, Message,
    Metrics, Rect, Reference, SelfLoop,
};
use crate::model::{
    AsyncMessage, Call, CallKind, Divider as ModelDivider, Fragment as ModelFragment,
    Reference as ModelRef, ReturnMessage, Statement,
};

/// The laid rows: everything drawn by the statements, and where the rows end.
pub(crate) struct Rows {
    pub messages: Vec<Message>,
    pub activations: Vec<Activation>,
    pub comments: Vec<Comment>,
    pub fragments: Vec<Fragment>,
    pub refs: Vec<Reference>,
    pub dividers: Vec<Divider>,
    pub created_y: HashMap<String, f64>,
    pub end_y: f64,
}

/// An open activation bar: where it stands and where it starts.
#[derive(Clone)]
struct Bar {
    participant: String,
    depth: usize,
    ast: String,
    x: f64,
    start_y: f64,
}

/// A fragment being laid out: how far its content reaches.
struct Frame {
    min_x: f64,
    max_x: f64,
    has_content: bool,
}

/// What a message is and how it is drawn.
struct MsgOpts {
    kind: &'static str,
    ast: String,
    from: String,
    to: String,
    label: String,
    dashed: bool,
    arrow_head: ArrowHead,
    implicit_return: bool,
    to_box_edge: bool,
}

/// Where a message was drawn: its y, and its loop when it is a self message.
#[derive(Clone, Copy)]
struct Geom {
    y: f64,
    self_loop: Option<SelfLoop>,
}

impl Geom {
    /// The y where a call's block starts (its loop's bottom for a self message).
    fn bottom(&self) -> f64 {
        self.self_loop.map_or(self.y, |s| s.bottom)
    }
}

/// A fragment section after placement: its divider, and its label box.
struct PlacedSection {
    ast: String,
    y: f64,
    label_box: Option<LabelBox>,
}

/// Where a message's ends, label and sequence number are.
struct Placed {
    from_x: f64,
    to_x: f64,
    label_x: f64,
    label_y: f64,
    geom: Geom,
    seq: Option<u32>,
}

/// The `[label]` guard of a fragment or `[kind label]` of a later section.
fn guard_text(kind: &str, label: Option<&str>, first: bool) -> Option<String> {
    match (first, label.filter(|l| !l.is_empty())) {
        (true, Some(l)) => Some(format!("[{l}]")),
        (true, None) => None,
        (false, Some(l)) => Some(format!("[{kind} {l}]")),
        (false, None) => Some(format!("[{kind}]")),
    }
}

fn stmt_comment(s: &Statement) -> Option<&str> {
    match s {
        Statement::Call(c) => c.comment.as_deref(),
        Statement::Async(a) => a.comment.as_deref(),
        Statement::Return(r) => r.comment.as_deref(),
        Statement::Fragment(f) => f.comment.as_deref(),
        Statement::Ref(r) => r.comment.as_deref(),
        Statement::Divider(d) => d.comment.as_deref(),
    }
}

/// The text of a call's label: `method(args)` or `new Type(args)`.
fn call_label(c: &Call) -> String {
    let args = c.args.as_deref().unwrap_or("");
    match &c.kind {
        CallKind::Sync { method } => format!("{method}({args})"),
        CallKind::Create => format!("new {}({args})", c.to),
    }
}

struct Walker<'a> {
    cols: &'a Columns,
    fonts: &'a Fonts,
    m: &'a Metrics,
    ctx: &'a Ctx<'a>,
    out: Rows,
    y: f64,
    seq_no: u32,
    act_stacks: HashMap<String, Vec<Bar>>,
    open_frames: Vec<Frame>,
}

impl<'a> Walker<'a> {
    fn expand_frames(&mut self, x1: f64, x2: f64) {
        let lo = jsnum::min(x1, x2);
        let hi = jsnum::max(x1, x2);
        for frame in &mut self.open_frames {
            frame.min_x = jsnum::min(frame.min_x, lo);
            frame.max_x = jsnum::max(frame.max_x, hi);
            frame.has_content = true;
        }
    }

    fn walk(&mut self, statements: &[Statement]) {
        for s in statements {
            self.walk_one(s);
        }
    }

    fn walk_one(&mut self, s: &Statement) {
        if let Some(text) = stmt_comment(s).filter(|t| !t.is_empty()) {
            self.place_comment(s, text);
        }
        match s {
            Statement::Call(c) => match c.kind {
                CallKind::Sync { .. } => self.place_sync(c),
                CallKind::Create => self.place_create(c),
            },
            Statement::Async(a) => self.place_async(a),
            Statement::Return(r) => self.place_return(r),
            Statement::Fragment(f) => self.place_fragment(f),
            Statement::Ref(r) => self.place_ref(r),
            Statement::Divider(d) => self.place_divider(d),
        }
    }

    fn anchor_column(&self, s: &Statement) -> Option<&'a Column> {
        let cols = self.cols;
        match s {
            Statement::Ref(r) => match r.participants.first() {
                Some(first) => cols.by_id(first),
                None => cols.columns.first(),
            },
            Statement::Fragment(_) | Statement::Divider(_) => cols.columns.first(),
            Statement::Call(c) => cols.by_id(&c.to).or_else(|| cols.by_id(&c.from)),
            Statement::Async(a) => cols.by_id(&a.to).or_else(|| cols.by_id(&a.from)),
            Statement::Return(r) => cols.by_id(&r.to).or_else(|| cols.by_id(&r.from)),
        }
    }

    fn statement_ast(s: &Statement) -> &str {
        match s {
            Statement::Call(c) => &c.ast,
            Statement::Async(a) => &a.ast,
            Statement::Return(r) => &r.ast,
            Statement::Fragment(f) => &f.ast,
            Statement::Ref(r) => &r.ast,
            Statement::Divider(d) => &d.ast,
        }
    }

    fn place_comment(&mut self, s: &Statement, text: &str) {
        let m = self.m;
        let label_box = self
            .ctx
            .measure(text, &self.fonts.small, m.comment_max_width);
        let width = label_box.width + 2.0 * m.comment_pad_x;
        let height = label_box.height + 2.0 * m.comment_pad_y;
        let anchor = self.anchor_column(s);
        let cx = anchor.map_or(width / 2.0, |c| c.centre_x);
        let x = jsnum::max(0.0, cx - width / 2.0);
        let rect = Rect {
            x,
            y: self.y,
            width,
            height,
        };
        self.out.comments.push(Comment {
            ast: Self::statement_ast(s).to_owned(),
            rect,
            label_box,
        });
        self.expand_frames(rect.x, rect.x + rect.width);
        self.y += height + m.comment_gap_y;
    }

    fn next_sequence_number(&mut self, implicit_return: bool) -> Option<u32> {
        if self.m.show_sequence_numbers && !implicit_return {
            self.seq_no += 1;
            Some(self.seq_no)
        } else {
            None
        }
    }

    /// `anchorX`: the column's centre, or the edge of its innermost activation bar.
    fn anchor_x(&self, participant: &str, side: Side) -> f64 {
        let Some(col) = self.cols.by_id(participant) else {
            return 0.0;
        };
        let top = self.act_stacks.get(participant).and_then(|s| s.last());
        let Some(top) = top else {
            return col.centre_x;
        };
        match side {
            Side::Left => top.x,
            Side::Right => top.x + self.m.activation_width,
        }
    }

    fn push_activation(&mut self, participant: &str, ast: &str, start_y: f64) -> Option<Bar> {
        let col = self.cols.by_id(participant)?;
        let aw = self.m.activation_width;
        let stack = self.act_stacks.entry(participant.to_owned()).or_default();
        let depth = stack.len();
        let x = col.centre_x - aw / 2.0 + depth as f64 * self.m.activation_step_x;
        let bar = Bar {
            participant: participant.to_owned(),
            depth,
            ast: ast.to_owned(),
            x,
            start_y,
        };
        stack.push(bar.clone());
        self.expand_frames(x, x + aw);
        Some(bar)
    }

    fn pop_activation(&mut self, bar: Option<Bar>, end_y: f64) {
        let Some(bar) = bar else {
            return;
        };
        if let Some(stack) = self.act_stacks.get_mut(&bar.participant) {
            stack.pop();
        }
        let height = jsnum::max(self.m.activation_min_height, end_y - bar.start_y);
        let rect = Rect {
            x: bar.x,
            y: bar.start_y,
            width: self.m.activation_width,
            height,
        };
        self.out.activations.push(Activation {
            depth: bar.depth,
            rect,
            ast: bar.ast,
        });
        self.expand_frames(rect.x, rect.x + rect.width);
    }

    fn record(&mut self, o: &MsgOpts, at: Placed, label_box: LabelBox) {
        self.out.messages.push(Message {
            kind: o.kind,
            ast: o.ast.clone(),
            from_x: at.from_x,
            to_x: at.to_x,
            y: at.geom.y,
            self_loop: at.geom.self_loop,
            label: o.label.clone(),
            label_box,
            label_x: at.label_x,
            label_y: at.label_y,
            dashed: o.dashed,
            arrow_head: o.arrow_head,
            sequence_number: at.seq,
        });
    }

    fn emit_message(&mut self, o: MsgOpts) -> Geom {
        let m = self.m;
        let label_box = self.ctx.measure_free(&o.label, &self.fonts.main);
        let seq = self.next_sequence_number(o.implicit_return);
        if o.from == o.to {
            return self.emit_self_message(o, label_box, seq);
        }
        let cols = self.cols;
        let from_col = cols.by_id(&o.from);
        let to_col = cols.by_id(&o.to);
        let from_c = from_col.map_or(0.0, |c| c.centre_x);
        let to_c = to_col.map_or(0.0, |c| c.centre_x);
        let ltr = from_c <= to_c;
        let from_x = self.anchor_x(&o.from, if ltr { Side::Right } else { Side::Left });
        let to_x = match to_col {
            Some(col) if o.to_box_edge => {
                if ltr {
                    col.x
                } else {
                    col.x + col.width
                }
            }
            _ => self.anchor_x(&o.to, if ltr { Side::Left } else { Side::Right }),
        };
        let msg_y = self.y + label_box.height + m.message_label_gap;
        let label_x = (from_x + to_x) / 2.0;
        let label_y = msg_y - m.message_label_gap - label_box.height / 2.0;
        let geom = Geom {
            y: msg_y,
            self_loop: None,
        };
        let half = label_box.width / 2.0;
        let lo = jsnum::min(jsnum::min(from_x, to_x), label_x - half);
        let hi = jsnum::max(jsnum::max(from_x, to_x), label_x + half);
        let at = Placed {
            from_x,
            to_x,
            label_x,
            label_y,
            geom,
            seq,
        };
        self.record(&o, at, label_box);
        self.expand_frames(lo, hi);
        self.y = msg_y + m.message_row_gap;
        geom
    }

    fn emit_self_message(&mut self, o: MsgOpts, label_box: LabelBox, seq: Option<u32>) -> Geom {
        let m = self.m;
        let start_x = self.anchor_x(&o.from, Side::Right);
        let msg_y = self.y + label_box.height + m.message_label_gap;
        let right = start_x + m.self_loop_reach;
        let bottom = msg_y + m.self_loop_drop;
        let label_x = start_x + jsnum::max(m.self_loop_reach / 2.0, label_box.width / 2.0);
        let label_y = msg_y - m.message_label_gap - label_box.height / 2.0;
        let geom = Geom {
            y: msg_y,
            self_loop: Some(SelfLoop { right, bottom }),
        };
        let at = Placed {
            from_x: start_x,
            to_x: start_x,
            label_x,
            label_y,
            geom,
            seq,
        };
        self.record(&o, at, label_box.clone());
        self.expand_frames(start_x, jsnum::max(right, label_x + label_box.width / 2.0));
        self.y = bottom + m.self_loop_after_gap;
        geom
    }

    fn finish_call_activation(
        &mut self,
        call: &Call,
        bar: Option<Bar>,
        bar_start: f64,
        always_pad_bottom: bool,
    ) {
        let has_direct_return = call
            .statements
            .iter()
            .any(|s| matches!(s, Statement::Return(_)));
        if let Some(assignee) = call.assignee.as_deref().filter(|a| !a.is_empty())
            && !has_direct_return
        {
            let label = assignee_label(assignee, call.assignee_type.as_deref());
            let ret = self.emit_message(MsgOpts {
                kind: "return",
                ast: call.ast.clone(),
                from: call.to.clone(),
                to: call.from.clone(),
                label,
                dashed: true,
                arrow_head: ArrowHead::Open,
                implicit_return: true,
                to_box_edge: false,
            });
            self.pop_activation(bar, ret.bottom());
            return;
        }
        if bar.is_none() && !always_pad_bottom {
            return;
        }
        let m = self.m;
        let bar_end = jsnum::max(
            bar_start + m.activation_min_height,
            self.y - m.message_row_gap / 2.0,
        );
        self.pop_activation(bar, bar_end);
        self.y = jsnum::max(self.y, bar_end + m.activation_pad_bottom);
    }

    fn run_call_body(&mut self, call: &Call, bar_start: f64, always_activate: bool) {
        let has_nested = !call.statements.is_empty();
        let needs_bar = always_activate || has_nested || call.assignee.is_some();
        let bar = if needs_bar {
            self.push_activation(&call.to, &call.ast, bar_start)
        } else {
            None
        };
        if has_nested {
            self.walk(&call.statements);
        } else if always_activate || bar.is_some() {
            self.y = jsnum::max(self.y, bar_start + self.m.activation_min_height);
        }
        self.finish_call_activation(call, bar, bar_start, always_activate);
    }

    fn place_sync(&mut self, call: &Call) {
        let label = call_label(call);
        let geom = self.emit_message(MsgOpts {
            kind: "sync",
            ast: call.ast.clone(),
            from: call.from.clone(),
            to: call.to.clone(),
            label,
            dashed: false,
            arrow_head: ArrowHead::Filled,
            implicit_return: false,
            to_box_edge: false,
        });
        let bar_start = geom.bottom();
        self.run_call_body(call, bar_start, true);
    }

    /// `placeCreatedBox`: a participant created by this call gets its box where the arrow lands.
    fn place_created_box(&mut self, call: &Call, to_col: &Column) -> f64 {
        let m = self.m;
        let label = call_label(call);
        let label_box = self.ctx.measure_free(&label, &self.fonts.main);
        let box_top = self.y;
        self.out.created_y.insert(call.to.clone(), box_top);
        let mid_y = box_top + to_col.height / 2.0;
        self.y = jsnum::max(self.y, mid_y - label_box.height - m.message_label_gap);
        let geom = self.emit_message(MsgOpts {
            kind: "create",
            ast: call.ast.clone(),
            from: call.from.clone(),
            to: call.to.clone(),
            label,
            dashed: false,
            arrow_head: ArrowHead::Filled,
            implicit_return: false,
            to_box_edge: true,
        });
        let aligned_top = geom.y - to_col.height / 2.0;
        let final_top = jsnum::max(box_top, aligned_top);
        self.out.created_y.insert(call.to.clone(), final_top);
        self.expand_frames(to_col.x, to_col.x + to_col.width);
        let bar_start = final_top + to_col.height;
        self.y = jsnum::max(self.y, bar_start + m.message_row_gap / 2.0);
        bar_start
    }

    fn can_create_participant_box(&self, call: &Call, to_col: Option<&Column>) -> bool {
        to_col.is_some_and(|c| {
            c.created_by.as_deref() == Some(call.ast.as_str())
                && call.from != call.to
                && !self.out.created_y.contains_key(&call.to)
        })
    }

    fn place_create(&mut self, call: &Call) {
        let cols = self.cols;
        let to_col = cols.by_id(&call.to);
        let bar_start = match to_col {
            Some(col) if self.can_create_participant_box(call, Some(col)) => {
                self.place_created_box(call, col)
            }
            _ => {
                let geom = self.emit_message(MsgOpts {
                    kind: "create",
                    ast: call.ast.clone(),
                    from: call.from.clone(),
                    to: call.to.clone(),
                    label: call_label(call),
                    dashed: false,
                    arrow_head: ArrowHead::Filled,
                    implicit_return: false,
                    to_box_edge: false,
                });
                geom.bottom()
            }
        };
        self.run_call_body(call, bar_start, false);
    }

    fn place_async(&mut self, a: &AsyncMessage) {
        self.emit_message(MsgOpts {
            kind: "async",
            ast: a.ast.clone(),
            from: a.from.clone(),
            to: a.to.clone(),
            label: a.label.clone(),
            dashed: false,
            arrow_head: ArrowHead::Open,
            implicit_return: false,
            to_box_edge: false,
        });
    }

    fn place_return(&mut self, r: &ReturnMessage) {
        self.emit_message(MsgOpts {
            kind: "return",
            ast: r.ast.clone(),
            from: r.from.clone(),
            to: r.to.clone(),
            label: r.label.clone(),
            dashed: true,
            arrow_head: ArrowHead::Open,
            implicit_return: false,
            to_box_edge: false,
        });
    }

    /// `measureTab`: a tab's label box, its width and its height.
    fn measure_tab(&self, label: &str) -> (LabelBox, f64, f64) {
        let m = self.m;
        let tab_box = self.ctx.measure_free(label, &self.fonts.bold);
        let tab_w = tab_box.width + 2.0 * m.fragment_tab_pad_x;
        let tab_h = jsnum::max(m.fragment_tab_height, tab_box.height + 6.0);
        (tab_box, tab_w, tab_h)
    }

    /// The fragment's guard: its label box and height.
    fn measure_guard(&self, f: &ModelFragment) -> Option<(String, LabelBox)> {
        let first = f.sections.first();
        let kind = first.map_or(f.fragment, |s| s.kind.as_str());
        let label = first
            .and_then(|s| s.label.as_deref())
            .or(f.label.as_deref());
        let text = guard_text(kind, label, true)?;
        let boxed = self.ctx.measure_free(&text, &self.fonts.small);
        Some((text, boxed))
    }

    fn place_fragment_divider(&mut self, sec: &crate::model::FragmentSection) -> PlacedSection {
        let div_y = self.y;
        let text = guard_text(&sec.kind, sec.label.as_deref(), false);
        let label_box = text
            .as_ref()
            .map(|t| self.ctx.measure_free(t, &self.fonts.small));
        let gap = label_box.as_ref().map_or(0.0, |b| b.height) + self.m.fragment_section_gap_y;
        self.y = div_y + jsnum::max(self.m.fragment_section_header_h, gap);
        PlacedSection {
            ast: sec.ast.clone(),
            y: div_y,
            label_box,
        }
    }

    fn walk_fragment_sections(&mut self, f: &ModelFragment) -> Vec<PlacedSection> {
        let mut out = Vec::new();
        for (i, sec) in f.sections.iter().enumerate() {
            if i > 0 {
                out.push(self.place_fragment_divider(sec));
            }
            self.walk(&sec.statements);
        }
        out
    }

    /// `fragmentHorizontalSpan`: the frame's left and right edges.
    fn fragment_span(
        &self,
        frame: &Frame,
        depth: usize,
        tab_w: f64,
        guard_w: f64,
        sections: &[PlacedSection],
    ) -> (f64, f64) {
        let m = self.m;
        let pad_x = m.fragment_pad_x + depth as f64 * m.fragment_nest_step_x;
        let (x1, mut x2) = if frame.has_content {
            (frame.min_x - pad_x, frame.max_x + pad_x)
        } else {
            let cols = &self.cols.columns;
            let x1 = cols.first().map_or(0.0, |c| c.x);
            let x2 = cols.last().map_or(m.empty_width, |c| c.x + c.width);
            (x1, x2)
        };
        let header_min_w = tab_w
            + if guard_w > 0.0 {
                m.fragment_guard_gap_x + guard_w + m.fragment_tab_pad_x
            } else {
                0.0
            }
            + m.fragment_tab_pad_x;
        let section_min_w = sections.iter().fold(0.0, |acc, s| {
            jsnum::max(
                acc,
                s.label_box.as_ref().map_or(0.0, |b| b.width) + 2.0 * m.fragment_tab_pad_x,
            )
        });
        let min_w = jsnum::max(header_min_w, section_min_w);
        if x2 - x1 < min_w {
            x2 = x1 + min_w;
        }
        (x1, x2)
    }

    fn place_fragment(&mut self, f: &ModelFragment) {
        let m = self.m;
        let depth = self.open_frames.len();
        let top_y = self.y;
        let (tab_box, tab_w, tab_h) = self.measure_tab(f.fragment);
        let guard = self.measure_guard(f);
        let guard_h = guard.as_ref().map_or(0.0, |(_, b)| b.height + 6.0);
        let header_h = jsnum::max(tab_h, guard_h);
        self.open_frames.push(Frame {
            min_x: f64::INFINITY,
            max_x: f64::NEG_INFINITY,
            has_content: false,
        });
        self.y = top_y + header_h + m.fragment_pad_top;
        let sections = self.walk_fragment_sections(f);
        let frame = self.open_frames.pop().unwrap_or(Frame {
            min_x: f64::INFINITY,
            max_x: f64::NEG_INFINITY,
            has_content: false,
        });
        let guard_w = guard.as_ref().map_or(0.0, |(_, b)| b.width);
        let (x1, x2) = self.fragment_span(&frame, depth, tab_w, guard_w, &sections);
        let min_bottom_y = top_y + header_h + m.fragment_pad_top + m.fragment_pad_bottom;
        let bottom_y = jsnum::max(self.y + m.fragment_pad_bottom, min_bottom_y);
        let rect = Rect {
            x: x1,
            y: top_y,
            width: x2 - x1,
            height: bottom_y - top_y,
        };
        let tab_rect = Rect {
            x: x1,
            y: top_y,
            width: tab_w,
            height: tab_h,
        };
        let guard = guard.map(|(_, label_box)| Guard {
            x: tab_rect.x + tab_rect.width + m.fragment_guard_gap_x + label_box.width / 2.0,
            y: top_y + tab_rect.height / 2.0,
            label_box,
        });
        let placed: Vec<FragmentSection> = sections
            .into_iter()
            .filter_map(|s| {
                let label_box = s.label_box?;
                Some(FragmentSection {
                    ast: s.ast,
                    y: s.y,
                    label_x: x1 + m.fragment_tab_pad_x + label_box.width / 2.0,
                    label_y: s.y + m.fragment_section_header_h / 2.0,
                    label_box: Some(label_box),
                })
            })
            .collect();
        self.out.fragments.push(Fragment {
            ast: f.ast.clone(),
            fragment: f.fragment,
            rect,
            tab_rect,
            tab_box,
            guard,
            sections: placed,
        });
        self.expand_frames(rect.x, rect.x + rect.width);
        self.y = bottom_y + m.fragment_after_gap;
    }

    fn place_ref(&mut self, r: &ModelRef) {
        let m = self.m;
        let cols = self.cols;
        let targets: Vec<&Column> = r
            .participants
            .iter()
            .filter_map(|id| cols.by_id(id))
            .collect();
        let span: Vec<&Column> = if targets.is_empty() {
            cols.columns.iter().collect()
        } else {
            targets
        };
        let mut x1 = span
            .iter()
            .fold(f64::INFINITY, |acc, c| jsnum::min(acc, c.x));
        let mut x2 = span
            .iter()
            .fold(f64::NEG_INFINITY, |acc, c| jsnum::max(acc, c.x + c.width));
        if span.is_empty() {
            x1 = 0.0;
            x2 = m.empty_width;
        }
        let (tab_box, tab_w, tab_h) = self.measure_tab("ref");
        let label_box = self.ctx.measure_free(&r.label, &self.fonts.main);
        let min_w = jsnum::max(tab_w + m.ref_pad_x, label_box.width + 2.0 * m.ref_pad_x);
        if x2 - x1 < min_w {
            let extra = (min_w - (x2 - x1)) / 2.0;
            x1 -= extra;
            x2 += extra;
        }
        let height = jsnum::max(m.ref_height, tab_h + label_box.height + m.ref_gap_y);
        let top_y = self.y;
        let rect = Rect {
            x: x1,
            y: top_y,
            width: x2 - x1,
            height,
        };
        let tab_rect = Rect {
            x: x1,
            y: top_y,
            width: tab_w,
            height: tab_h,
        };
        self.out.refs.push(Reference {
            ast: r.ast.clone(),
            rect,
            tab_rect,
            tab_box,
            label_box,
        });
        self.expand_frames(rect.x, rect.x + rect.width);
        self.y = top_y + height + m.ref_gap_y;
    }

    fn place_divider(&mut self, d: &ModelDivider) {
        let m = self.m;
        let label_box = self.ctx.measure_free(&d.label, &self.fonts.bold);
        let box_w = label_box.width + 2.0 * m.divider_pad_x;
        let box_h = label_box.height + 2.0 * m.divider_pad_y;
        let cols = self.cols;
        let base_x1 = cols.columns.first().map_or(0.0, |c| c.x);
        let base_x2 = cols
            .columns
            .last()
            .map_or(jsnum::max(box_w, m.empty_width), |c| c.x + c.width);
        let cx = (base_x1 + base_x2) / 2.0;
        let x1 = jsnum::min(base_x1, cx - box_w / 2.0 - m.divider_pad_x);
        let x2 = jsnum::max(base_x2, cx + box_w / 2.0 + m.divider_pad_x);
        let top_y = self.y;
        let mid_y = top_y + box_h / 2.0;
        let label_rect = Rect {
            x: cx - box_w / 2.0,
            y: top_y,
            width: box_w,
            height: box_h,
        };
        self.out.dividers.push(Divider {
            ast: d.ast.clone(),
            y: mid_y,
            x1,
            x2,
            label_rect,
            label_box,
        });
        self.expand_frames(x1, x2);
        self.y = top_y + box_h + m.divider_gap_y;
    }
}

/// Which edge of a column's activation bar a message ends on.
#[derive(Clone, Copy)]
enum Side {
    Left,
    Right,
}

/// Lays out every statement row top to bottom, from `start_y`.
pub(crate) fn layout_rows(
    statements: &[Statement],
    cols: &Columns,
    fonts: &Fonts,
    m: &Metrics,
    ctx: &Ctx<'_>,
    start_y: f64,
) -> Rows {
    let mut w = Walker {
        cols,
        fonts,
        m,
        ctx,
        out: Rows {
            messages: Vec::new(),
            activations: Vec::new(),
            comments: Vec::new(),
            fragments: Vec::new(),
            refs: Vec::new(),
            dividers: Vec::new(),
            created_y: HashMap::new(),
            end_y: 0.0,
        },
        y: start_y,
        seq_no: 0,
        act_stacks: HashMap::new(),
        open_frames: Vec::new(),
    };
    w.walk(statements);
    let mut out = w.out;
    out.end_y = w.y;
    out
}
