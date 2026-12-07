// Ported from @mermaid-js/diagram-gantt 13.0.0-beta.5, `src/layout/bars.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Bars, milestones, `vert` markers and their labels (v12 `drawRects`), in v12's drawing
//! order: by start, `vert` markers last.

use std::collections::{HashMap, HashSet};

use naiad_core::text::{LabelBox, Style};

use super::chart::{Anchor, Chart, Rect, by_start, is_vert, resolved};
use super::metrics as m;
use crate::schedule::{Scheduled, click_targets};

/// What a bar is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarKind {
    /// A task bar.
    Bar,
    /// A milestone.
    Milestone,
    /// A `vert` marker.
    Vert,
}

/// Where a task label sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Inside the bar.
    Inside,
    /// Right of it.
    Right,
    /// Left of it.
    Left,
}

/// A placed label.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    /// Its anchor's x.
    pub x: f64,
    /// Its first baseline.
    pub y: f64,
    /// Its anchor.
    pub anchor: Anchor,
    /// The side of its bar (task labels).
    pub side: Side,
    /// The laid-out text.
    pub text: LabelBox,
}

/// A drawn task.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    /// Its rectangle.
    pub rect: Rect,
    /// The task's index.
    pub task: usize,
    /// The task's id.
    pub id: String,
    /// The task's AST id.
    pub ast: String,
    /// What it is.
    pub kind: BarKind,
    /// Tagged `milestone`.
    pub milestone: bool,
    /// Tagged `active`.
    pub active: bool,
    /// Tagged `done`.
    pub done: bool,
    /// Tagged `crit`.
    pub crit: bool,
    /// A click names it.
    pub clickable: bool,
    /// Its link.
    pub href: Option<String>,
    /// Its section's colour slot.
    pub slot: usize,
    /// The corner radius.
    pub radius: f64,
    /// A milestone's scale and pivot.
    pub pivot: Option<(f64, (f64, f64))>,
    /// Its label.
    pub label: Label,
}

struct Span<'a> {
    t: &'a Scheduled,
    kind: BarKind,
    milestone: bool,
    row: f64,
    start: f64,
    end: f64,
    render_end: f64,
    clickable: bool,
}

/// The tasks a `click` marks clickable, and each id's link (the last one winning).
fn clickable_tasks(c: &Chart<'_, '_>) -> (HashSet<usize>, HashMap<String, String>) {
    let mut out = HashSet::new();
    let mut links = HashMap::new();
    let model = c.model;
    for (i, targets) in click_targets(&model.tasks, &model.clicks)
        .into_iter()
        .enumerate()
    {
        let click = &model.clicks[i];
        for (k, at) in targets.into_iter().enumerate() {
            let Some(at) = at else { continue };
            out.insert(at);
            if let Some(href) = &click.href {
                links.insert(click.ids[k].clone(), href.clone());
            }
        }
    }
    (out, links)
}

fn rect_of(c: &Chart<'_, '_>, s: &Span<'_>) -> Rect {
    let env = c.env;
    let lp = env.left_padding;
    let shift = m::MILESTONE_CENTRE * (s.end - s.start) - m::MILESTONE_CENTRE * env.bar_height;
    let x = if s.milestone {
        s.start + lp + shift
    } else {
        s.start + lp
    };
    if s.kind == BarKind::Vert {
        return Rect {
            x,
            y: env.grid_line_start_padding,
            width: if s.milestone {
                env.bar_height
            } else {
                m::VERT_WIDTH * env.bar_height
            },
            height: c.plain.len() as f64 * c.gap + m::VERT_OVERHANG * env.bar_height,
        };
    }
    let y = s.row * c.gap + env.top_padding;
    if s.milestone {
        return Rect {
            x,
            y,
            width: env.bar_height,
            height: env.bar_height,
        };
    }
    Rect {
        x: s.start + lp,
        y,
        width: (s.render_end - s.start).max(0.0),
        height: env.bar_height,
    }
}

/// Where the bar the side is judged against ends. A bar's is its drawn end, `render_end`, as the
/// label's position reads it: v12's class rule read `end`, so with excludes a label wider than
/// the shortened bar but not than its whole span was called `inside` and drawn across the bar's
/// end (#1249, D729). A milestone is `bar_height` wide from its start; a `vert` marker keeps
/// `end` (its label is never on it).
fn side_end(bar_height: f64, s: &Span<'_>) -> f64 {
    if s.milestone {
        return s.start + bar_height;
    }
    if s.kind == BarKind::Vert {
        s.end
    } else {
        s.render_end
    }
}

/// v12's label rule: inside when it fits the drawn bar, else right of it unless that passes the
/// width (then left). The side follows the drawn width, which v12's class rule did not (D729).
fn label_of(c: &Chart<'_, '_>, s: &Span<'_>) -> Label {
    let env = c.env;
    let lp = env.left_padding;
    let font = if s.kind == BarKind::Vert {
        &env.fonts.vert
    } else {
        &env.fonts.task
    };
    let mut style = Style::NONE;
    if s.clickable {
        style = style | Style::BOLD;
    }
    if s.milestone {
        style = style | Style::ITALIC;
    }
    let text = env.label(&c.model.tasks[s.t.index].text, font, style);
    let tw = text.width;
    let outside = |end_x: f64| {
        if end_x + tw + m::LABEL_RIGHT_ROOM * lp > c.w {
            Side::Left
        } else {
            Side::Right
        }
    };
    let class_end = side_end(env.bar_height, s);
    let side = if tw > class_end - s.start {
        outside(class_end)
    } else {
        Side::Inside
    };
    if s.kind == BarKind::Vert {
        let y = env.grid_line_start_padding + c.plain.len() as f64 * c.gap + m::VERT_LABEL_GAP;
        return Label {
            x: s.start + lp,
            y,
            anchor: Anchor::Middle,
            side,
            text,
        };
    }
    let mut start_x = s.start;
    let mut end_x = s.render_end;
    if s.milestone {
        start_x += m::MILESTONE_CENTRE * (s.end - s.start) - m::MILESTONE_CENTRE * env.bar_height;
        end_x = start_x + env.bar_height;
    }
    let mut x = (end_x - start_x) / 2.0 + start_x + lp;
    if tw > end_x - start_x {
        x = if outside(end_x) == Side::Left {
            start_x + lp - m::LABEL_GAP
        } else {
            end_x + lp + m::LABEL_GAP
        };
    }
    // A label of several lines (D803) is centred on the bar as its one line would be: its first
    // baseline is lifted by half the extra lines. A third line reaches into the rows beside it.
    let lift = ((text.lines.len().saturating_sub(1)) as f64 * text.line_height) / 2.0;
    let y = s.row * c.gap
        + env.bar_height / 2.0
        + (env.font_size / 2.0 - m::LABEL_BASELINE_LIFT)
        + env.top_padding
        - lift;
    let anchor = match side {
        Side::Inside => Anchor::Middle,
        Side::Right => Anchor::Start,
        Side::Left => Anchor::End,
    };
    Label {
        x,
        y,
        anchor,
        side,
        text,
    }
}

/// v12's `transform-origin` of a milestone: the middle of its span, on the middle of its row.
fn pivot_of(c: &Chart<'_, '_>, s: &Span<'_>) -> (f64, f64) {
    let env = c.env;
    let row = if s.kind == BarKind::Vert { -1.0 } else { s.row };
    (
        s.start + env.left_padding + m::MILESTONE_CENTRE * (s.end - s.start),
        row * c.gap + env.top_padding + env.bar_height / 2.0,
    )
}

/// What v12's CSS draws: the rectangle rotated 45° and scaled about the pivot.
fn turned(c: &mut Chart<'_, '_>, r: Rect, o: (f64, f64)) {
    let a = (m::MILESTONE_ROTATION / m::HALF_TURN_DEGREES) * std::f64::consts::PI;
    let k = m::MILESTONE_SCALE;
    for (px, py) in [
        (r.x, r.y),
        (r.x + r.width, r.y),
        (r.x, r.y + r.height),
        (r.x + r.width, r.y + r.height),
    ] {
        let dx = px - o.0;
        let dy = py - o.1;
        c.bounds.point(
            o.0 + k * (dx * a.cos() - dy * a.sin()),
            o.1 + k * (dx * a.sin() + dy * a.cos()),
        );
    }
}

/// The drawn tasks.
pub fn bars_of(c: &mut Chart<'_, '_>) -> Vec<Bar> {
    let (clickable, links) = clickable_tasks(c);
    let model = c.model;
    let all: Vec<&Scheduled> = c.plan.tasks.iter().filter(|t| resolved(t)).collect();
    let sorted = by_start(&all);
    let ordered: Vec<&Scheduled> = sorted
        .iter()
        .filter(|t| !is_vert(model, t))
        .chain(sorted.iter().filter(|t| is_vert(model, t)))
        .copied()
        .collect();
    let mut out = Vec::new();
    for t in ordered {
        let task = &model.tasks[t.index];
        let kind = if task.has("vert") {
            BarKind::Vert
        } else if task.has("milestone") {
            BarKind::Milestone
        } else {
            BarKind::Bar
        };
        let row = c.rows.of.get(&t.index).copied();
        if kind != BarKind::Vert && row.is_none() {
            continue;
        }
        let (Some(start), Some(end)) = (t.start, t.end) else {
            continue;
        };
        let span = Span {
            t,
            kind,
            milestone: task.has("milestone"),
            row: row.unwrap_or(0) as f64,
            start: c.scale(start),
            end: c.scale(end),
            render_end: c.scale(t.render_end.unwrap_or(end)),
            clickable: clickable.contains(&t.index),
        };
        let rect = rect_of(c, &span);
        let label = label_of(c, &span);
        c.bounds.add(rect);
        let pivot = span.milestone.then(|| pivot_of(c, &span));
        if let Some(p) = pivot {
            turned(c, rect, p);
        }
        let href = if span.clickable {
            links.get(&task.id).cloned()
        } else {
            None
        };
        c.bounds.text(label.x, label.y, label.anchor, &label.text);
        out.push(Bar {
            rect,
            task: t.index,
            id: task.id.clone(),
            ast: task.ast.clone(),
            kind,
            milestone: span.milestone,
            active: task.has("active"),
            done: task.has("done"),
            crit: task.has("crit"),
            clickable: span.clickable,
            href,
            slot: c.slot(&c.names[t.index]),
            radius: m::BAR_RADIUS,
            pivot: pivot.map(|p| (m::MILESTONE_SCALE, p)),
            label,
        });
    }
    out
}
