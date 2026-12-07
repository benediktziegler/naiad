// Ported from @mermaid-js/diagram-gantt 13.0.0-beta.5, `src/layout/parts.ts` and
// `src/layout/ticks.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The row bands, section titles, excluded days, axes, today line and title.

use std::collections::{HashMap, HashSet};

use naiad_core::text::{LabelBox, Style, VerticalMetrics};
use naiad_core::{Diagnostic, Range};

use super::chart::{Anchor, Chart, Rect, by_start};
use super::metrics as m;
use crate::axis;
use crate::dates::{self, Unit};
use crate::schedule::{LimitError, Steps, day_cost, is_excluded, weekend_start};
use crate::time::{self, Time};

/// Excluded days are not drawn on a chart over five years long.
pub const GANTT_EXCLUDES_NOT_DRAWN: &str = "GANTT_EXCLUDES_NOT_DRAWN";
/// A `tickInterval` was not used: automatic ticks are drawn.
pub const GANTT_TICK_INTERVAL_IGNORED: &str = "GANTT_TICK_INTERVAL_IGNORED";

/// A row's band.
#[derive(Debug, Clone, PartialEq)]
pub struct Band {
    /// Its rectangle.
    pub rect: Rect,
    /// The colour slot of its first task's section.
    pub slot: usize,
}

/// A section title.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionTitle {
    /// The section name.
    pub section: String,
    /// The AST id of the first section statement with that name holding a drawn task.
    pub ast: Option<String>,
    /// Its colour slot.
    pub slot: usize,
    /// How many rows it spans.
    pub rows: usize,
    /// Its left edge.
    pub x: f64,
    /// The middle of its rows.
    pub y: f64,
    /// Its lines.
    pub text: LabelBox,
    /// The distance between its lines.
    pub line_height: f64,
}

/// A tick.
#[derive(Debug, Clone, PartialEq)]
pub struct Tick {
    /// Its time.
    pub time: Time,
    /// Its x.
    pub x: f64,
    /// Its label.
    pub label: String,
    /// The label's width.
    pub width: f64,
}

/// A time axis.
#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    /// Its line.
    pub y: f64,
    /// Where the tick lines start.
    pub y1: f64,
    /// Where they end.
    pub y2: f64,
    /// The labels' baseline.
    pub label_y: f64,
    /// The ticks.
    pub ticks: Vec<Tick>,
}

/// The today line.
#[derive(Debug, Clone, PartialEq)]
pub struct Today {
    /// Its x.
    pub x: f64,
    /// Its top.
    pub y1: f64,
    /// Its bottom.
    pub y2: f64,
    /// `todayMarker`'s style.
    pub style: Option<String>,
}

/// The title.
#[derive(Debug, Clone, PartialEq)]
pub struct Title {
    /// Its centre.
    pub x: f64,
    /// Its baseline.
    pub y: f64,
    /// Its text.
    pub text: LabelBox,
}

/// One band per row, coloured by the first task (by start) in it.
pub fn bands_of(c: &mut Chart<'_, '_>) -> Vec<Band> {
    let env = c.env;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in by_start(&c.plain) {
        let Some(&row) = c.rows.of.get(&t.index) else {
            continue;
        };
        if !seen.insert(row) {
            continue;
        }
        let rect = Rect {
            x: 0.0,
            y: row as f64 * c.gap + env.top_padding - m::BAND_OFFSET,
            width: c.w - env.right_padding * m::BAND_RIGHT_TRIM,
            height: c.gap,
        };
        // Its corners, not `add`: a `rightPadding` past twice the width makes the width negative.
        c.bounds.rect(rect);
        out.push(Band {
            rect,
            slot: c.slot(&c.names[t.index]),
        });
    }
    out
}

/// v12 `vertLabels`: one title per section name, centred on its rows.
pub fn sections_of(c: &mut Chart<'_, '_>) -> Vec<SectionTitle> {
    let env = c.env;
    let model = c.model;
    let mut asts: HashMap<&str, &str> = HashMap::new();
    for t in &c.plain {
        if let Some(s) = model.tasks[t.index]
            .section
            .and_then(|s| model.sections.get(s))
        {
            asts.entry(s.text.as_str()).or_insert(s.ast.as_str());
        }
    }
    let mut before = 0usize;
    let mut out = Vec::new();
    let sections = c.rows.sections.clone();
    for (name, n) in sections {
        let y = (n as f64 * c.gap) / 2.0 + before as f64 * c.gap + env.top_padding;
        before += n;
        let text = env.section_label(&name);
        let line_height = m::SECTION_LINE_EM * env.fonts.section.size;
        let pitch = (text.lines.len().max(1) - 1) as f64 * line_height;
        let top = y - pitch / 2.0 - text.line_height / 2.0;
        c.bounds.add(Rect {
            x: m::SECTION_X,
            y: top,
            width: text.width,
            height: pitch + text.line_height,
        });
        out.push(SectionTitle {
            ast: asts.get(name.as_str()).map(|s| (*s).to_owned()),
            slot: c.slot(&name),
            section: name,
            rows: n,
            x: m::SECTION_X,
            y,
            text,
            line_height,
        });
    }
    out
}

/// v12 `drawExcludeDays`: runs of excluded days over the tasks, none past five years.
pub fn excludes_of(
    c: &mut Chart<'_, '_>,
    warnings: &mut Vec<Diagnostic>,
    steps: &mut Steps,
) -> Result<Vec<Rect>, LimitError> {
    let env = c.env;
    let model = c.model;
    if model.excludes.is_empty() && model.includes.is_empty() {
        return Ok(Vec::new());
    }
    let mut span: Option<(Time, Time)> = None;
    let (mut start, mut end): (Option<Time>, Option<Time>) = (None, None);
    for t in &c.plan.tasks {
        if let Some(s) = t.start
            && start.is_none_or(|x| s < x)
        {
            start = Some(s);
        }
        if let Some(e) = t.end
            && end.is_none_or(|x| e > x)
        {
            end = Some(e);
        }
    }
    if let (Some(s), Some(e)) = (start, end) {
        span = Some((s, e));
    }
    let Some((start, end)) = span else {
        return Ok(Vec::new());
    };
    // `<=` is false for an invalid date, as in JavaScript.
    if dates::add(start, m::EXCLUDE_SPAN_MONTHS, Unit::Month) <= end {
        warnings.push(Diagnostic::warning(
            GANTT_EXCLUDES_NOT_DRAWN,
            "The chart spans more than 5 years, so excluded days are not drawn (they still push task ends out).",
            Range::default(),
        ));
        return Ok(Vec::new());
    }
    let includes: HashSet<&str> = model.includes.iter().map(String::as_str).collect();
    let excludes: HashSet<&str> = model.excludes.iter().map(String::as_str).collect();
    let weekend = weekend_start(&model.weekend);
    let y = env.grid_line_start_padding;
    let height = c.h - env.top_padding - env.grid_line_start_padding;
    let cost = day_cost(&model.date_format);
    let plot_left = env.left_padding;
    let plot_right = env.left_padding + c.plot_width;
    let mut out = Vec::new();
    let mut run: Option<(Time, Time)> = None;
    let mut d = start;
    while d <= end {
        steps.take(cost)?;
        if is_excluded(d, &model.date_format, &includes, &excludes, weekend) {
            run = Some((run.map_or(d, |r| r.0), d));
        } else if let Some((a, b)) = run.take() {
            let from = time::set_hours(a, 0.0, 0.0, 0.0, 0.0);
            let to = time::set_hours(b, 23.0, 59.0, 59.0, 999.0);
            let x = |t: Time| c.scale(t) + env.left_padding;
            // Clamped to the plot: v12 draws a run that starts before the first task outside
            // its viewBox, where it is clipped; growing the bounds to it would shift the chart.
            let left = x(from).max(plot_left);
            let right = x(to).min(plot_right);
            if right > left {
                let r = Rect {
                    x: left,
                    y,
                    width: right - left,
                    height,
                };
                c.bounds.add(r);
                out.push(r);
            }
        }
        d = dates::add_days(d, 1.0);
    }
    Ok(out)
}

/// The tick times for the domain, and the warning when a `tickInterval` was not used.
fn ticks_of(
    start: Time,
    end: Time,
    interval: Option<&str>,
    weekday: &str,
) -> (Vec<Time>, Option<(String, f64)>) {
    let auto = || {
        // d3 gives a one-instant domain a 1 ms step, so its one tick is the instant, and a
        // reversed domain its ticks in reverse.
        if start > end {
            let mut t = axis::auto_ticks(end, start, m::TICK_COUNT);
            t.reverse();
            t
        } else {
            axis::auto_ticks(start, end, m::TICK_COUNT)
        }
    };
    let Some((every, unit)) = interval.and_then(axis::interval) else {
        return (auto(), None);
    };
    let estimate = if start > end {
        f64::INFINITY
    } else {
        ((end - start) / (m::tick_unit_ms(unit) * every)).ceil()
    };
    let name = format!("{}{unit}", naiad_core::jsnum::to_string(every));
    if estimate <= m::MAX_TICKS as f64
        && let Some(times) = axis::interval_ticks(&name, weekday, start, end, m::MAX_TICKS)
    {
        return (times, None);
    }
    (auto(), Some((name, estimate)))
}

fn axis_format_of(c: &Chart<'_, '_>) -> String {
    if !c.model.axis_format.is_empty() {
        return c.model.axis_format.clone();
    }
    if c.model.date_format == "D" {
        return "%d".into();
    }
    c.env
        .axis_format
        .clone()
        .unwrap_or_else(|| m::AXIS_FORMAT.into())
}

fn ticks_for(c: &Chart<'_, '_>, warnings: &mut Vec<Diagnostic>) -> Vec<Tick> {
    let env = c.env;
    let Some(domain) = c.domain else {
        return Vec::new();
    };
    let weekday = c
        .model
        .weekday
        .clone()
        .or_else(|| env.weekday.clone())
        .unwrap_or_else(|| m::WEEKDAY.into());
    let interval = c
        .model
        .tick_interval
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| env.tick_interval.clone());
    let (times, too_many) = ticks_of(domain.start, domain.end, interval.as_deref(), &weekday);
    if let Some((name, estimate)) = too_many {
        warnings.push(Diagnostic::warning(
            GANTT_TICK_INTERVAL_IGNORED,
            if estimate.is_finite() {
                format!(
                    "tickInterval {name} would draw more than {} ticks (about {}), so automatic ticks are drawn instead.",
                    m::MAX_TICKS,
                    naiad_core::jsnum::to_string(estimate)
                )
            } else {
                format!(
                    "tickInterval {name} is not used: the chart starts after it ends, so automatic ticks are drawn instead."
                )
            },
            Range::default(),
        ));
    }
    let format = axis_format_of(c);
    times
        .into_iter()
        .map(|time| {
            let label = axis::time_format(&format, time);
            let width = env.tick_label(&label).width;
            Tick {
                time,
                x: c.scale(time) + env.left_padding,
                label,
                width,
            }
        })
        .collect()
}

fn axis_bounds(c: &mut Chart<'_, '_>, axis: &Axis, metrics: VerticalMetrics) {
    for t in &axis.ticks {
        c.bounds.point(t.x, axis.y1).point(t.x, axis.y2);
        c.bounds.add(Rect {
            x: t.x - t.width / 2.0,
            y: axis.label_y - metrics.ascent,
            width: t.width,
            height: metrics.line_height,
        });
    }
}

/// The bottom axis, and the top axis when `topAxis` is set.
pub fn axes_of(c: &mut Chart<'_, '_>, warnings: &mut Vec<Diagnostic>) -> (Axis, Option<Axis>) {
    let env = c.env;
    let metrics = env.measurer().metrics(&env.fonts.tick);
    let ticks = ticks_for(c, warnings);
    let y = c.h - m::AXIS_BOTTOM_GAP;
    let grid = c.h - env.top_padding - env.grid_line_start_padding;
    let any = !ticks.is_empty();
    let bottom = Axis {
        y,
        y1: y,
        y2: if any { y - grid } else { y },
        label_y: y + m::TICK_PADDING + m::TICK_LABEL_EM * env.fonts.tick.size,
        ticks: ticks.clone(),
    };
    axis_bounds(c, &bottom, metrics);
    if !env.top_axis && !c.model.top_axis {
        return (bottom, None);
    }
    let top = env.top_padding;
    let top_axis = Axis {
        y: top,
        y1: top,
        y2: if any { top + grid } else { top },
        label_y: top - m::TICK_PADDING,
        ticks,
    };
    axis_bounds(c, &top_axis, metrics);
    (bottom, Some(top_axis))
}

/// v12 `drawToday`, drawn only when `now` is in the domain.
pub fn today_of(c: &mut Chart<'_, '_>, now: Time) -> Option<Today> {
    let env = c.env;
    let domain = c.domain?;
    let marker = &c.model.today_marker;
    if marker == "off" {
        return None;
    }
    let (lo, hi) = (domain.start.min(domain.end), domain.start.max(domain.end));
    if now < lo || now > hi {
        return None;
    }
    let today = Today {
        x: c.scale(now) + env.left_padding,
        y1: env.title_top_margin,
        y2: c.h - env.title_top_margin,
        style: (!marker.is_empty()).then(|| marker.clone()),
    };
    c.bounds.point(today.x, today.y1).point(today.x, today.y2);
    Some(today)
}

/// The title at the middle of the width; none when empty. A title of several lines (D803) grows
/// upward, its last line where a one-line title sits, so it never covers the chart; the bounds
/// grow to hold it.
pub fn title_of(c: &mut Chart<'_, '_>) -> Option<Title> {
    let raw = c.model.title.as_deref()?;
    if naiad_core::preprocess::js_trim(raw).is_empty() {
        return None;
    }
    let text = c.env.label(raw, &c.env.fonts.title, Style::NONE);
    let y = c.env.title_top_margin - (text.lines.len().saturating_sub(1)) as f64 * text.line_height;
    let title = Title {
        x: c.w / 2.0,
        y,
        text,
    };
    c.bounds.text(title.x, title.y, Anchor::Middle, &title.text);
    Some(title)
}
