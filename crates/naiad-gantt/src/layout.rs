// Ported from mermaid 12.3.0, `src/diagrams/gantt/ganttRenderer.js` (`draw`, `makeGantt`,
// `drawRects`, `drawExcludeDays`, `makeGrid`, `vertLabels`, `getMaxIntersections`) and
// `src/diagrams/common/common.ts` (`lineBreakRegex`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The gantt layout: rows, bars, labels, section names and the time axis, positioned as
//! Mermaid 12 positions them. Class names are v12's, so the conformance tests can compare them.

use naiad_core::jsnum::to_string;
use naiad_core::text::{Font, Measurer, Style};
use naiad_core::{Diagnostic, Range};

use crate::config::GanttConfig;
use crate::d3time::{Base, Interval, TimeScale, format_time};
use crate::dayjs;
use crate::db::exclude_ranges;
use crate::model::{GanttModel, Task};
use crate::time::{MS_DAY, MS_HOUR, MS_MINUTE, MS_SECOND, MS_WEEK, Time};

/// v12's `MAX_TICK_COUNT`: a `tickInterval` that would make more ticks is ignored.
const MAX_TICK_COUNT: f64 = 10_000.0;
/// naiad's bound on the ticks of one axis.
const TICK_LIMIT: usize = 10_001;
/// d3's axis offset for crisp lines (`devicePixelRatio` 1).
const TICK_OFFSET: f64 = 0.5;
/// d3's tick padding.
const TICK_PADDING: f64 = 3.0;
/// v12 draws the bottom axis this far above the bottom.
const AXIS_BOTTOM: f64 = 50.0;
/// A marker's width, as a share of the bar height.
const VERT_WIDTH: f64 = 0.08;
/// A marker label's distance below the rows.
const VERT_LABEL_GAP: f64 = 60.0;
/// The section names' x.
const SECTION_X: f64 = 10.0;

/// A rectangle.
#[derive(Debug, Clone, PartialEq)]
pub struct Rect {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// A row's background band.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// Where.
    pub rect: Rect,
    /// The section colour: the section's index modulo `numberSectionStyles`.
    pub style: usize,
    /// v12's class.
    pub class: String,
}

/// An excluded range of days.
#[derive(Debug, Clone, PartialEq)]
pub struct Exclude {
    /// The first day, `YYYY-MM-DD`.
    pub day: String,
    /// Where.
    pub rect: Rect,
}

/// What a bar is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarKind {
    /// A task.
    Task,
    /// A milestone: a square drawn as a diamond.
    Milestone,
    /// A vertical marker.
    Vert,
}

/// A task's bar.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    /// The task's index in the model.
    pub task: usize,
    /// The task's id.
    pub id: String,
    /// What it is.
    pub kind: BarKind,
    /// Where (a milestone's square before it is turned into a diamond).
    pub rect: Rect,
    /// The centre a milestone turns around (v12's `transform-origin`).
    pub origin: (f64, f64),
    /// v12's class.
    pub class: String,
    /// The section colour.
    pub style: usize,
}

/// Where a task's text goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// Centred in the bar.
    Inside,
    /// Left of the bar, end-anchored.
    Left,
    /// Right of the bar, start-anchored.
    Right,
}

/// A task's text.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    /// The task's index in the model.
    pub task: usize,
    /// The task's id.
    pub id: String,
    /// The text.
    pub text: String,
    /// The anchor point.
    pub x: f64,
    /// The baseline.
    pub y: f64,
    /// Where, relative to the bar.
    pub placement: Placement,
    /// v12's class.
    pub class: String,
    /// The measured width.
    pub width: f64,
}

/// A section's name, left of its rows.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionLabel {
    /// The name's lines (split at `<br>`).
    pub rows: Vec<String>,
    /// x.
    pub x: f64,
    /// The middle of the section's rows.
    pub y: f64,
    /// The first line's shift, in em, so the lines centre on `y`.
    pub dy: f64,
    /// The section colour, when the name belongs to a section with tasks.
    pub style: Option<usize>,
    /// v12's class.
    pub class: String,
}

/// An axis tick.
#[derive(Debug, Clone, PartialEq)]
pub struct Tick {
    /// The date.
    pub time: Time,
    /// x, relative to the axis.
    pub x: f64,
    /// The label.
    pub label: String,
}

/// A time axis: ticks with grid lines up (bottom axis) or down (top axis).
#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    /// The axis origin.
    pub at: (f64, f64),
    /// The grid lines' end, relative to the axis.
    pub y2: f64,
    /// The labels' y, relative to the axis.
    pub text_y: f64,
    /// Whether it is the top axis.
    pub top: bool,
    /// The ticks.
    pub ticks: Vec<Tick>,
}

/// The laid-out chart.
#[derive(Debug, Clone, PartialEq)]
pub struct GanttLayout {
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
    /// The title's position (centre, baseline).
    pub title: (f64, f64),
    /// Row bands.
    pub rows: Vec<Row>,
    /// Excluded days.
    pub excludes: Vec<Exclude>,
    /// Bars, in drawing order.
    pub bars: Vec<Bar>,
    /// Task texts, in drawing order.
    pub labels: Vec<Label>,
    /// Section names.
    pub sections: Vec<SectionLabel>,
    /// The bottom axis, then the top one.
    pub axes: Vec<Axis>,
}

/// Whether `k` is an array index, which `Object.keys` lists first, in numeric order.
fn array_index(k: &str) -> Option<u32> {
    let n: u32 = k.parse().ok()?;
    (n != u32::MAX && n.to_string() == k).then_some(n)
}

/// `Object.keys` order for keys inserted in `keys`' order.
fn object_key_order(keys: &[String]) -> Vec<String> {
    let mut index: Vec<(u32, String)> = keys
        .iter()
        .filter_map(|k| array_index(k).map(|n| (n, k.clone())))
        .collect();
    index.sort_by_key(|(n, _)| *n);
    let rest = keys.iter().filter(|k| array_index(k).is_none()).cloned();
    index.into_iter().map(|(_, k)| k).chain(rest).collect()
}

/// `getMaxIntersections`: packs a section's tasks into rows; sets their order.
fn max_intersections(tasks: &mut [(usize, Time, Time, i64)], offset: i64) -> i64 {
    let mut sorted: Vec<usize> = (0..tasks.len()).collect();
    // `startTime - startTime || order - order`, stable.
    sorted.sort_by(|&a, &b| {
        let (ta, tb) = (tasks[a], tasks[b]);
        let d = ta.1 - tb.1;
        let d = if d == 0.0 || d.is_nan() {
            (ta.3 - tb.3) as f64
        } else {
            d
        };
        d.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut timeline = vec![f64::NEG_INFINITY; tasks.len()];
    let mut max = 0;
    for i in sorted {
        for (j, slot) in timeline.iter_mut().enumerate() {
            if tasks[i].1 >= *slot {
                *slot = tasks[i].2;
                tasks[i].3 = j as i64 + offset;
                max = max.max(j as i64);
                break;
            }
        }
    }
    max
}

/// `common.lineBreakRegex` (`/<br\s*\/?>/gi`) split.
fn split_br(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut last = 0;
    let lower = s.to_ascii_lowercase();
    let b = lower.as_bytes();
    let mut i = 0;
    while i + 3 <= b.len() {
        if &b[i..i + 3] == b"<br" {
            let mut j = i + 3;
            while j < b.len() && naiad_core::preprocess::is_space(b[j] as char) && b[j] < 0x80 {
                j += 1;
            }
            if b.get(j) == Some(&b'/') {
                j += 1;
            }
            if b.get(j) == Some(&b'>') {
                out.push(s[last..i].to_owned());
                last = j + 1;
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out.push(s[last..].to_owned());
    out
}

/// The section's index in `categories`, modulo the styles.
fn style_of(categories: &[String], section: &str, n: f64) -> Option<usize> {
    categories
        .iter()
        .position(|c| c == section)
        .map(|i| (i as f64 % n) as usize)
}

/// naiad's bound on the weeks a `tickInterval` of several weeks walks (d3 steps through every
/// week to find the ticks).
const MAX_TICK_WEEKS: f64 = 1_000_000.0;

/// The tick interval `tickInterval` asks for, when it is valid and makes few enough ticks
/// (with v12's warning when it would make too many).
fn custom_interval(
    spec: Option<&str>,
    weekday: u8,
    domain: [Time; 2],
    warnings: &mut Vec<Diagnostic>,
) -> Option<Interval> {
    let spec = spec?;
    let digits = spec
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(spec.len());
    if digits == 0 || spec.starts_with('0') {
        return None;
    }
    let (count, unit) = spec.split_at(digits);
    let (base, ms) = match unit {
        "millisecond" => (Base::Millisecond(1.0), 1.0),
        "second" => (Base::Second, MS_SECOND),
        "minute" => (Base::Minute, MS_MINUTE),
        "hour" => (Base::Hour, MS_HOUR),
        "day" => (Base::Day, MS_DAY),
        "week" => (Base::Weekday(weekday), MS_WEEK),
        "month" => (Base::Month, 365.0 * MS_DAY / 12.0),
        _ => return None,
    };
    let every = naiad_core::jsnum::parse_number(count);
    let [min, max] = domain;
    let estimated = if min > max {
        f64::INFINITY
    } else {
        ((max - min) / (ms * every)).ceil()
    };
    let weeks = (max - min) / MS_WEEK;
    if estimated > MAX_TICK_COUNT || (unit == "week" && every > 1.0 && weeks > MAX_TICK_WEEKS) {
        warnings.push(Diagnostic::warning(
            "GANTT_TICK_INTERVAL_IGNORED",
            format!(
                "The tick interval `{spec}` would make too many ticks for the chart's dates, so the axis picks its own."
            ),
            Range::default(),
        ));
        return None;
    }
    Interval::every(base, every)
}

/// Lays out the chart. `warnings` gets v12's logged warnings.
///
/// # Errors
///
/// A `GANTT_DATE_FORMAT` diagnostic when the excluded days must be formatted with a
/// `dateFormat` dayjs cannot format with (v12's render throws there).
pub fn layout_gantt(
    model: &GanttModel,
    config: &GanttConfig,
    font_family: &str,
    measurer: &dyn Measurer,
    warnings: &mut Vec<Diagnostic>,
) -> Result<GanttLayout, Diagnostic> {
    let c = config;
    let w = c.use_width;
    let gap = c.bar_height + c.bar_gap;
    let nstyles = c.number_section_styles;
    let tasks = &model.tasks;
    let mut order: Vec<i64> = tasks.iter().map(|t| t.order).collect();
    let non_vert: Vec<usize> = (0..tasks.len()).filter(|&i| !tasks[i].vert).collect();

    let mut categories: Vec<String> = Vec::new();
    for &i in &non_vert {
        if !categories.contains(&tasks[i].section) {
            categories.push(tasks[i].section.clone());
        }
    }
    let compact = model.display_mode == "compact" || c.display_mode == "compact";
    let mut heights: Vec<(String, i64)> = Vec::new();
    let mut h = 2.0 * c.top_padding;
    if compact {
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        for &i in &non_vert {
            match groups.iter_mut().find(|(s, _)| *s == tasks[i].section) {
                Some((_, g)) => g.push(i),
                None => groups.push((tasks[i].section.clone(), vec![i])),
            }
        }
        let keys: Vec<String> = groups.iter().map(|(s, _)| s.clone()).collect();
        let mut intersections = 0;
        for key in object_key_order(&keys) {
            let members = &groups.iter().find(|(s, _)| *s == key).expect("listed").1;
            let mut rows: Vec<(usize, Time, Time, i64)> = members
                .iter()
                .map(|&i| (i, tasks[i].start_time, tasks[i].end_time, order[i]))
                .collect();
            let height = max_intersections(&mut rows, intersections) + 1;
            for (i, _, _, o) in rows {
                order[i] = o;
            }
            intersections += height;
            h += height as f64 * gap;
            heights.push((key, height));
        }
    } else {
        h += non_vert.len() as f64 * gap;
        let keys = object_key_order(&categories);
        for k in keys {
            let n = non_vert.iter().filter(|&&i| tasks[i].section == k).count() as i64;
            heights.push((k, n));
        }
    }

    // `d3.min` / `d3.max` skip NaN.
    let min = tasks
        .iter()
        .map(|t| t.start_time)
        .filter(|t| !t.is_nan())
        .reduce(f64::min);
    let max = tasks
        .iter()
        .map(|t| t.end_time)
        .filter(|t| !t.is_nan())
        .reduce(f64::max);
    let scale = TimeScale {
        domain: [min.unwrap_or(f64::NAN), max.unwrap_or(f64::NAN)],
        range: w - c.left_padding - c.right_padding,
    };
    let ts = |t: Time| scale.at(t);

    // Sorted by start, stable; markers last.
    let mut sorted: Vec<usize> = (0..tasks.len()).collect();
    sorted.sort_by(|&a, &b| {
        tasks[a]
            .start_time
            .partial_cmp(&tasks[b].start_time)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let excludes = draw_excludes(model, config, &sorted, &scale, h, warnings)?;
    let axes = axes(model, config, &scale, h, warnings);

    sorted.sort_by_key(|&i| tasks[i].vert);
    let sorted_non_vert: Vec<usize> = sorted.iter().copied().filter(|&i| !tasks[i].vert).collect();
    let mut rows = Vec::new();
    let mut seen: std::collections::HashSet<i64> = std::collections::HashSet::new();
    for &i in &sorted_non_vert {
        if !seen.insert(order[i]) {
            continue;
        }
        let style = style_of(&categories, &tasks[i].section, nstyles);
        rows.push(Row {
            rect: Rect {
                x: 0.0,
                y: order[i] as f64 * gap + c.top_padding - 2.0,
                width: w - c.right_padding / 2.0,
                height: gap,
            },
            style: style.unwrap_or(0),
            class: format!("section section{}", style.unwrap_or(0)),
        });
    }

    let font = Font {
        family: font_family.to_owned(),
        size: c.font_size,
        weight: 400,
    };
    let side = c.left_padding;
    let bh = c.bar_height;
    let mut bars = Vec::new();
    let mut labels = Vec::new();
    for &i in &sorted {
        let t = &tasks[i];
        let o = order[i] as f64;
        let style = style_of(&categories, &t.section, nstyles).unwrap_or(0);
        let start = ts(t.start_time);
        let end = ts(t.end_time);
        let render_end = ts(t.render_end_time.unwrap_or(t.end_time));
        let kind = if t.milestone {
            BarKind::Milestone
        } else if t.vert {
            BarKind::Vert
        } else {
            BarKind::Task
        };
        let x = if t.milestone {
            start + side + 0.5 * (end - start) - 0.5 * bh
        } else {
            start + side
        };
        let rect = Rect {
            x,
            y: if t.vert {
                c.grid_line_start_padding
            } else {
                o * gap + c.top_padding
            },
            width: if t.milestone {
                bh
            } else if t.vert {
                VERT_WIDTH * bh
            } else {
                render_end - start
            },
            height: if t.vert {
                non_vert.len() as f64 * (c.bar_height + c.bar_gap) + c.bar_height * 2.0
            } else {
                bh
            },
        };
        bars.push(Bar {
            task: i,
            id: t.id.clone(),
            kind,
            rect,
            origin: (
                start + side + 0.5 * (end - start),
                o * gap + c.top_padding + 0.5 * bh,
            ),
            class: bar_class(t, style),
            style,
        });
        labels.push(label(
            i,
            t,
            o,
            style,
            &font,
            measurer,
            config,
            &scale,
            w,
            non_vert.len(),
        ));
    }

    let mut sections = Vec::new();
    let mut prev_gap = 0i64;
    for (k, (name, n)) in heights.iter().enumerate() {
        let y = if k > 0 {
            prev_gap += heights[k - 1].1;
            (*n as f64 * gap) / 2.0 + prev_gap as f64 * gap + c.top_padding
        } else {
            (*n as f64 * gap) / 2.0 + c.top_padding
        };
        let lines = split_br(name);
        let style = style_of(&categories, name, nstyles);
        sections.push(SectionLabel {
            dy: -((lines.len() - 1) as f64) / 2.0,
            rows: lines,
            x: SECTION_X,
            y,
            style,
            class: style.map_or("sectionTitle".into(), |s| {
                format!("sectionTitle sectionTitle{s}")
            }),
        });
    }

    Ok(GanttLayout {
        width: w,
        height: h,
        title: (w / 2.0, c.title_top_margin),
        rows,
        excludes,
        bars,
        labels,
        sections,
        axes,
    })
}

/// The bar's class, as v12 builds it.
fn bar_class(t: &Task, sec: usize) -> String {
    let mut task_class = String::new();
    if t.active {
        task_class = if t.crit {
            " activeCrit".into()
        } else {
            " active".into()
        };
    } else if t.done {
        task_class = if t.crit {
            " doneCrit".into()
        } else {
            " done".into()
        };
    } else if t.crit {
        task_class.push_str(" crit");
    }
    if task_class.is_empty() {
        task_class = " task".into();
    }
    if t.milestone {
        task_class = format!(" milestone {task_class}");
    }
    if t.vert {
        task_class = format!(" vert {task_class}");
    }
    format!("task{task_class}{sec} {}", t.classes.join(" "))
}

#[allow(clippy::too_many_arguments)]
fn label(
    i: usize,
    t: &Task,
    o: f64,
    sec: usize,
    font: &Font,
    measurer: &dyn Measurer,
    c: &GanttConfig,
    scale: &TimeScale,
    w: f64,
    non_vert: usize,
) -> Label {
    let ts = |x: Time| scale.at(x);
    let bh = c.bar_height;
    let side = c.left_padding;
    let gap = c.bar_height + c.bar_gap;
    let text_width = measurer.width(&t.task, font, Style::NONE);

    // x
    let mut start_x = ts(t.start_time);
    let mut end_x = ts(t.render_end_time.unwrap_or(t.end_time));
    if t.milestone {
        start_x += 0.5 * (ts(t.end_time) - ts(t.start_time)) - 0.5 * bh;
        end_x = start_x + bh;
    }
    let (x, placement) = if t.vert {
        (ts(t.start_time) + side, Placement::Inside)
    } else if text_width > end_x - start_x {
        if end_x + text_width + 1.5 * side > w {
            (start_x + side - 5.0, Placement::Left)
        } else {
            (end_x + side + 5.0, Placement::Right)
        }
    } else {
        ((end_x - start_x) / 2.0 + start_x + side, Placement::Inside)
    };

    let y = if t.vert {
        c.grid_line_start_padding + non_vert as f64 * gap + VERT_LABEL_GAP
    } else {
        o * gap + c.bar_height / 2.0 + (c.font_size / 2.0 - 2.0) + c.top_padding
    };

    // class (v12 measures against the end, not the rendered end)
    let start_c = ts(t.start_time);
    let end_c = if t.milestone {
        start_c + bh
    } else {
        ts(t.end_time)
    };
    let class_str = t.classes.join(" ");
    let mut task_type = String::new();
    if t.active {
        task_type = if t.crit {
            format!("activeCritText{sec}")
        } else {
            format!("activeText{sec}")
        };
    }
    if t.done {
        task_type = if t.crit {
            format!("{task_type} doneCritText{sec}")
        } else {
            format!("{task_type} doneText{sec}")
        };
    } else if t.crit {
        task_type = format!("{task_type} critText{sec}");
    }
    if t.milestone {
        task_type.push_str(" milestoneText");
    }
    if t.vert {
        task_type.push_str(" vertText");
    }
    let width = to_string(text_width);
    let class = if text_width > end_c - start_c {
        if end_c + text_width + 1.5 * side > w {
            format!("{class_str} taskTextOutsideLeft taskTextOutside{sec} {task_type}")
        } else {
            format!(
                "{class_str} taskTextOutsideRight taskTextOutside{sec} {task_type} width-{width}"
            )
        }
    } else {
        format!("{class_str} taskText taskText{sec} {task_type} width-{width}")
    };
    Label {
        task: i,
        id: t.id.clone(),
        text: t.task.clone(),
        x,
        y,
        placement,
        class,
        width: text_width,
    }
}

/// `drawExcludeDays`.
fn draw_excludes(
    model: &GanttModel,
    c: &GanttConfig,
    sorted: &[usize],
    scale: &TimeScale,
    h: f64,
    warnings: &mut Vec<Diagnostic>,
) -> Result<Vec<Exclude>, Diagnostic> {
    if model.excludes.is_empty() && model.includes.is_empty() {
        return Ok(Vec::new());
    }
    let mut min: Option<Time> = None;
    let mut max: Option<Time> = None;
    for &i in sorted {
        let t = &model.tasks[i];
        if min.is_none_or(|m| t.start_time < m) {
            min = Some(t.start_time);
        }
        if max.is_none_or(|m| t.end_time > m) {
            max = Some(t.end_time);
        }
    }
    let (Some(min), Some(max)) = (min, max) else {
        return Ok(Vec::new());
    };
    if dayjs::diff_years(max, min) > 5.0 {
        warnings.push(Diagnostic::warning(
            "GANTT_EXCLUDES_NOT_DRAWN",
            "The chart spans more than five years, so excluded days are not drawn (as in Mermaid).",
            Range::default(),
        ));
        return Ok(Vec::new());
    }
    let ranges = exclude_ranges(model, min, max)
        .map_err(|e| Diagnostic::error(e.code, e.message, e.range))?;
    Ok(ranges
        .into_iter()
        .map(|(start, end)| {
            let x0 = scale.at(dayjs::start_of_day(start));
            Exclude {
                day: dayjs::format(start, "YYYY-MM-DD").expect("plain tokens"),
                rect: Rect {
                    x: x0 + c.left_padding,
                    y: c.grid_line_start_padding,
                    width: scale.at(dayjs::end_of_day(end)) - x0,
                    height: h - c.top_padding - c.grid_line_start_padding,
                },
            }
        })
        .collect())
}

/// `makeGrid`: the bottom axis and, with `topAxis`, the top one.
fn axes(
    model: &GanttModel,
    c: &GanttConfig,
    scale: &TimeScale,
    h: f64,
    warnings: &mut Vec<Diagnostic>,
) -> Vec<Axis> {
    let format = if !model.axis_format.is_empty() {
        model.axis_format.clone()
    } else if model.date_format == "D" {
        "%d".to_owned()
    } else {
        c.axis_format.clone()
    };
    let spec = model
        .tick_interval
        .as_deref()
        .filter(|s| !s.is_empty())
        .or(c.tick_interval.as_deref());
    let interval = custom_interval(spec, model.weekday.index(), scale.domain, warnings);
    let ticks: Vec<Tick> = scale
        .ticks(interval, TICK_LIMIT)
        .into_iter()
        .map(|t| Tick {
            time: t,
            x: scale.at(t) + TICK_OFFSET,
            label: format_time(&format, t),
        })
        .collect();
    let size = -h + c.top_padding + c.grid_line_start_padding;
    let mut out = vec![Axis {
        at: (c.left_padding, h - AXIS_BOTTOM),
        y2: size,
        text_y: size.max(0.0) + TICK_PADDING,
        top: false,
        ticks: ticks.clone(),
    }];
    if c.top_axis {
        out.push(Axis {
            at: (c.left_padding, c.top_padding),
            y2: -size,
            text_y: -(size.max(0.0) + TICK_PADDING),
            top: true,
            ticks,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_keys_list_indexes_first() {
        let keys: Vec<String> = ["b", "10", "a", "2", "01"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(object_key_order(&keys), ["2", "10", "b", "a", "01"]);
    }

    #[test]
    fn line_breaks() {
        assert_eq!(
            split_br("a<br>b<BR/>c<br />d<bra>"),
            ["a", "b", "c", "d<bra>"]
        );
    }
}
