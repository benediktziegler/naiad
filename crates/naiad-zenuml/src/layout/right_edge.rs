// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/layout/core-right-edge.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
//
// Adapted from https://github.com/mermaid-js/zenuml-core (MIT). Copyright (c) 2022 Peng Xiao.

//! The right edge of the Core SVG: the width of the context, the labels and the self calls the
//! fragments must contain.

use naiad_core::jsnum;

use super::columns::Columns;
use super::measure::{Ctx, Fonts, Purpose, format_create_label, format_sync_label};
use super::metrics::{FRAGMENT_PADDING, LABEL_PADDING};
use super::{FragmentFrame, Message, Rect};
use crate::emoji::resolve_emoji;
use crate::model::{Call, CallKind, IMPLICIT_STARTER, Statement};

fn bottom(f: &FragmentFrame) -> f64 {
    f.rect.y + f.rect.height
}

fn contain_y(outer: &FragmentFrame, inner: &FragmentFrame) -> bool {
    outer.rect.y <= inner.rect.y && bottom(outer) >= bottom(inner)
}

fn fragment_minimum_width(f: &FragmentFrame, fonts: &Fonts, ctx: &Ctx<'_>) -> f64 {
    let mut width = f.tab_rect.width.ceil() + 22.0;
    let guard_width = |condition: &str, keyword_width: f64| -> f64 {
        (10.0
            + ctx.core_text_width(&resolve_emoji(condition), &fonts.bold, Purpose::Svg)
            + keyword_width
            + if keyword_width != 0.0 && !condition.is_empty() {
                4.0
            } else {
                0.0
            })
        .ceil()
    };
    if let Some(condition) = f.guard_condition.as_deref().filter(|c| !c.is_empty()) {
        width = jsnum::max(
            width,
            guard_width(condition, f.guard_heading.as_ref().map_or(0.0, |h| h.width)),
        );
    }
    for sec in &f.sections {
        if sec.kind == "catch" || sec.kind == "finally" {
            width = jsnum::max(
                width,
                sec.keyword.as_ref().map_or(0.0, |k| k.width)
                    + sec.condition_width.unwrap_or(0.0)
                    + 18.0,
            );
        }
    }
    if f.fragment == "alt" {
        for sec in &f.sections {
            width = jsnum::max(
                width,
                guard_width(
                    sec.condition.as_deref().unwrap_or(""),
                    sec.keyword.as_ref().map_or(0.0, |k| k.width),
                ),
            );
        }
    }
    width
}

fn self_signature(call: &Call) -> String {
    let label = match &call.kind {
        CallKind::Create => format_create_label(call.args.as_deref()),
        CallKind::Sync { method } => format_sync_label(method, call.args.as_deref()),
    };
    // Match MessageCollector's width-only prefix. The real SVG label omits it.
    match &call.assignee {
        None => label,
        Some(assignee) => {
            let typed = [Some(assignee.as_str()), call.assignee_type.as_deref()]
                .into_iter()
                .flatten()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(":");
            format!("{typed} = {label}")
        }
    }
}

/// `coreContextWidth`: Core's `WidthOfContext.ts` measures the full source signature for self
/// calls before expanding the frame to fit the painted labels and loops.
pub(crate) fn core_context_width(
    statements: &[Statement],
    cols: &Columns,
    fonts: &Fonts,
    ctx: &Ctx<'_>,
) -> f64 {
    let Some(last) = cols.columns.last() else {
        return 0.0;
    };
    let right = last.center_x + last.slot_width / 2.0;
    let mut extra = 0.0;

    fn measure_self(
        stmt: &Statement,
        creation_owner: Option<&str>,
        cols: &Columns,
        fonts: &Fonts,
        ctx: &Ctx<'_>,
        right: f64,
        extra: &mut f64,
    ) {
        let Some((from, to)) = stmt.endpoints() else {
            return;
        };
        // Core's width collector uses the newly created instance as the owner of a keyword
        // return inside its constructor, even when the SVG points elsewhere.
        let constructor_return = matches!(stmt, Statement::Return(r) if !r.explicit_arrow)
            && Some(from) == creation_owner;
        if from != to && !constructor_return {
            return;
        }
        if matches!(stmt, Statement::Call(c) if matches!(c.kind, CallKind::Sync { .. }) && c.targets_virtual_starter)
        {
            return;
        }
        let Some(&index) = cols.index_of.get(from) else {
            return;
        };
        let col = &cols.columns[index];
        let label = match stmt {
            Statement::Call(c) => self_signature(c),
            Statement::Async(s) => s.label.clone(),
            Statement::Return(s) => s.label.clone(),
            _ => return,
        };
        let creation_padding = match stmt {
            Statement::Call(c) if matches!(c.kind, CallKind::Create) => col.slot_width / 2.0,
            _ => 0.0,
        };
        let width = ctx.core_text_width(&label, &fonts.main, Purpose::ColumnGap) + creation_padding;
        *extra = jsnum::max(*extra, width - (right - col.center_x));
    }

    fn visit(
        rows: &[Statement],
        creation_owner: Option<&str>,
        cols: &Columns,
        fonts: &Fonts,
        ctx: &Ctx<'_>,
        right: f64,
        extra: &mut f64,
    ) {
        for stmt in rows {
            match stmt {
                Statement::Fragment(f) => {
                    for section in &f.sections {
                        visit(
                            &section.statements,
                            creation_owner,
                            cols,
                            fonts,
                            ctx,
                            right,
                            extra,
                        );
                    }
                }
                Statement::Call(c) => {
                    let owner = matches!(c.kind, CallKind::Create).then_some(c.to.as_str());
                    visit(&c.statements, owner, cols, fonts, ctx, right, extra);
                }
                _ => {}
            }
            measure_self(stmt, creation_owner, cols, fonts, ctx, right, extra);
        }
    }
    visit(statements, None, cols, fonts, ctx, right, &mut extra);
    let _ = IMPLICIT_STARTER;
    jsnum::max(100.0, right) + extra
}

/// A fragment's right edge while the passes run.
struct Span {
    index: usize,
    right: f64,
    depth: usize,
}

fn fit_message_labels(messages: &[Message], initial_right: f64) -> f64 {
    let mut right = initial_right;
    for m in messages {
        if m.self_loop.is_some() {
            continue;
        }
        right = jsnum::max(right, m.label_x + m.label_box.width / 2.0 + LABEL_PADDING);
    }
    right
}

/// Expands the innermost owning frame around painted self-call ink after the slot pass.
fn fit_self_calls(
    messages: &[Message],
    fragments: &[FragmentFrame],
    spans: &mut [Span],
    fonts: &Fonts,
    ctx: &Ctx<'_>,
) -> f64 {
    let mut right = 0.0;
    for m in messages {
        let Some(self_loop) = m.self_loop else {
            continue;
        };
        let signature_x = m
            .self_assignment
            .as_ref()
            .map_or(m.from_x + 6.0, |a| a.signature_x);
        let width = ctx.core_text_width(&resolve_emoji(&m.label), &fonts.main, Purpose::Svg);
        let content_right =
            jsnum::round(jsnum::max(m.from_x + 29.5, signature_x + width)) + LABEL_PADDING;
        right = jsnum::max(right, content_right);
        let top = m.core_self_top.unwrap_or(m.y);
        ctx.spend(spans.len());
        if ctx.over() {
            return right;
        }
        let mut owner: Option<usize> = None;
        for (at, span) in spans.iter().enumerate() {
            let frame = &fragments[span.index];
            if top >= frame.rect.y
                && self_loop.bottom <= bottom(frame)
                && owner.is_none_or(|o| frame.rect.height < fragments[spans[o].index].rect.height)
            {
                owner = Some(at);
            }
        }
        if let Some(o) = owner {
            spans[o].right = jsnum::max(spans[o].right, content_right);
        }
    }
    right
}

fn count_containing_spans(fragments: &[FragmentFrame], spans: &mut [Span]) {
    for i in 0..spans.len() {
        for o in 0..spans.len() {
            if o == i {
                continue;
            }
            let inner = &fragments[spans[i].index];
            let outer = &fragments[spans[o].index];
            if contain_y(outer, inner)
                && outer.rect.x <= inner.rect.x
                && spans[o].right >= spans[i].right
            {
                spans[i].depth += 1;
            }
        }
    }
}

/// The right edge and the fragments with their final widths.
pub(crate) struct RightEdge {
    pub right: f64,
    pub fragments: Vec<FragmentFrame>,
}

/// `measureCoreRightEdge`: applies the Core SVG post-passes in their original order.
pub(crate) fn measure_core_right_edge(
    fragments: &[FragmentFrame],
    messages: &[Message],
    initial_right: f64,
    frame_border_right: f64,
    fonts: &Fonts,
    ctx: &Ctx<'_>,
) -> RightEdge {
    let mut right = initial_right;
    let mut spans: Vec<Span> = fragments
        .iter()
        .enumerate()
        .map(|(index, f)| Span {
            index,
            right: f.rect.x + f.rect.width,
            depth: 0,
        })
        .collect();
    right = fit_message_labels(messages, right);
    ctx.spend(2 * spans.len() * spans.len());
    if ctx.over() {
        return RightEdge {
            right,
            fragments: fragments.to_vec(),
        };
    }
    count_containing_spans(fragments, &mut spans);
    for entry in &mut spans {
        let target = right + frame_border_right - entry.depth as f64 * FRAGMENT_PADDING;
        if entry.right >= target - 20.0 && entry.right < target {
            entry.right = target;
        }
    }
    right = jsnum::max(
        right,
        fit_self_calls(messages, fragments, &mut spans, fonts, ctx) - frame_border_right,
    );
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by(|&a, &b| {
        let ha = fragments[spans[a].index].rect.height;
        let hb = fragments[spans[b].index].rect.height;
        ha.partial_cmp(&hb).unwrap_or(std::cmp::Ordering::Equal)
    });
    for inner_at in order {
        let f = &fragments[spans[inner_at].index];
        let widened = jsnum::max(
            jsnum::max(
                spans[inner_at].right,
                f.rect.x + fragment_minimum_width(f, fonts, ctx),
            ),
            f.tab_rect.x + f.tab_rect.width,
        );
        spans[inner_at].right = widened;
        for outer in &mut spans {
            let parent = &fragments[outer.index];
            if parent.rect.y < f.rect.y && parent.rect.x <= f.rect.x && contain_y(parent, f) {
                outer.right = jsnum::max(outer.right, widened + FRAGMENT_PADDING);
            }
        }
        right = jsnum::max(right, widened - frame_border_right);
    }
    RightEdge {
        right,
        fragments: spans
            .iter()
            .map(|s| {
                let fragment = &fragments[s.index];
                FragmentFrame {
                    rect: Rect {
                        width: s.right - fragment.rect.x,
                        ..fragment.rect
                    },
                    ..fragment.clone()
                }
            })
            .collect(),
    }
}
