// Ported from @mermaid-js/diagram-gantt 13.0.0-alpha.2, `src/layout/chart.ts`,
// `src/layout/rows.ts` and `src/layout/bounds.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The chart's frame: its rows, its time scale and the bounds of what is drawn.

use std::collections::HashMap;

use naiad_core::text::LabelBox;

use super::env::Env;
use crate::model::GanttModel;
use crate::schedule::{Plan, Scheduled};
use crate::time::js_round;

/// Whether a task is a `vert` marker.
pub fn is_vert(model: &GanttModel, t: &Scheduled) -> bool {
    model.tasks[t.index].has("vert")
}

/// Whether a task has a start and an end.
pub fn resolved(t: &Scheduled) -> bool {
    t.start.is_some() && t.end.is_some()
}

/// The span of times the scale maps onto the plot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Domain {
    /// The earliest start.
    pub start: f64,
    /// The latest end.
    pub end: f64,
}

/// A text's anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// `start`.
    Start,
    /// `middle`.
    Middle,
    /// `end`.
    End,
}

impl Anchor {
    /// The `text-anchor` value.
    pub fn as_str(self) -> &'static str {
        match self {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
            Anchor::End => "end",
        }
    }
}

/// A rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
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

/// The box of everything drawn.
#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

impl Default for Bounds {
    fn default() -> Self {
        Self {
            x1: f64::INFINITY,
            y1: f64::INFINITY,
            x2: f64::NEG_INFINITY,
            y2: f64::NEG_INFINITY,
        }
    }
}

impl Bounds {
    /// Takes in a point.
    pub fn point(&mut self, x: f64, y: f64) -> &mut Self {
        self.x1 = self.x1.min(x);
        self.y1 = self.y1.min(y);
        self.x2 = self.x2.max(x);
        self.y2 = self.y2.max(y);
        self
    }

    /// Takes in a rectangle by its two corners (a negative size still counts).
    pub fn rect(&mut self, r: Rect) -> &mut Self {
        self.point(r.x, r.y).point(r.x + r.width, r.y + r.height)
    }

    /// Takes in a rectangle as upstream's `RectUnion.add`: its left and top, then its right and
    /// bottom edges.
    pub fn add(&mut self, r: Rect) -> &mut Self {
        self.x1 = self.x1.min(r.x);
        self.y1 = self.y1.min(r.y);
        self.x2 = self.x2.max(r.x + r.width);
        self.y2 = self.y2.max(r.y + r.height);
        self
    }

    /// Takes in a label's box from its anchor and first baseline.
    pub fn text(&mut self, x: f64, y: f64, anchor: Anchor, text: &LabelBox) -> &mut Self {
        let w = text.width;
        let shift = match anchor {
            Anchor::Start => 0.0,
            Anchor::Middle => w / 2.0,
            Anchor::End => w,
        };
        self.add(Rect {
            x: x - shift,
            y: y - text.baseline,
            width: w,
            height: text.height,
        })
    }

    /// The box.
    pub fn rect_of(&self) -> Rect {
        Rect {
            x: self.x1,
            y: self.y1,
            width: self.x2 - self.x1,
            height: self.y2 - self.y1,
        }
    }
}

/// The rows of the chart.
pub struct Rows {
    /// How many rows.
    pub count: usize,
    /// Each task's row (by index), for the tasks that have one.
    pub of: HashMap<usize, i64>,
    /// Each section name and how many rows it takes, in v12's key order.
    pub sections: Vec<(String, usize)>,
}

/// An array index key (`"0"` … `"4294967294"`), which a JS object lists first, ascending.
fn index_key(k: &str) -> Option<u64> {
    if k.is_empty() || !k.bytes().all(|b| b.is_ascii_digit()) || (k.len() > 1 && k.starts_with('0'))
    {
        return None;
    }
    if k.len() > 10 {
        return None;
    }
    let n: u64 = k.parse().ok()?;
    (n <= (1u64 << 32) - 2).then_some(n)
}

/// The keys of a JS object filled in `keys` order, as `Object.keys` lists them.
pub fn object_key_order<'k>(keys: impl IntoIterator<Item = &'k str>) -> Vec<&'k str> {
    let mut seen = Vec::new();
    let mut set = std::collections::HashSet::new();
    for k in keys {
        if set.insert(k) {
            seen.push(k);
        }
    }
    let mut indexes: Vec<(u64, &str)> = seen
        .iter()
        .filter_map(|k| index_key(k).map(|n| (n, *k)))
        .collect();
    indexes.sort_by_key(|(n, _)| *n);
    let mut out: Vec<&str> = indexes.into_iter().map(|(_, k)| k).collect();
    out.extend(seen.into_iter().filter(|k| index_key(k).is_none()));
    out
}

/// The chart's rows.
pub fn rows_of(model: &GanttModel, tasks: &[Scheduled], names: &[String], compact: bool) -> Rows {
    let plain: Vec<&Scheduled> = tasks.iter().filter(|t| !is_vert(model, t)).collect();
    let mut of = HashMap::new();
    if !compact {
        for t in &plain {
            of.insert(t.index, t.order);
        }
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let mut order = Vec::new();
        for t in &plain {
            let name = names[t.index].as_str();
            *counts.entry(name).or_insert(0) += 1;
            order.push(name);
        }
        let sections = object_key_order(order)
            .into_iter()
            .map(|k| (k.to_owned(), counts[k]))
            .collect();
        return Rows {
            count: plain.len(),
            of,
            sections,
        };
    }
    // Every section name with a task takes at least one lane, even when none of its tasks
    // resolves; an unresolved task takes no lane.
    let mut groups: HashMap<&str, Vec<&Scheduled>> = HashMap::new();
    let mut order = Vec::new();
    for t in &plain {
        let name = names[t.index].as_str();
        let list = groups.entry(name).or_default();
        if resolved(t) {
            list.push(t);
        }
        order.push(name);
    }
    let mut sections = Vec::new();
    let mut offset = 0usize;
    for name in object_key_order(order) {
        let lanes = max_intersections(&groups[name], offset, &mut of) + 1;
        sections.push((name.to_owned(), lanes));
        offset += lanes;
    }
    Rows {
        count: offset,
        of,
        sections,
    }
}

/// v12 `getMaxIntersections`: greedy first free lane, by start then source order.
fn max_intersections(tasks: &[&Scheduled], offset: usize, of: &mut HashMap<usize, i64>) -> usize {
    let mut sorted: Vec<&Scheduled> = tasks.to_vec();
    v8_sort(&mut sorted, |a, b| {
        let d = a.start.unwrap_or(0.0) - b.start.unwrap_or(0.0);
        if d != 0.0 && !d.is_nan() {
            return d;
        }
        (a.order - b.order) as f64
    });
    let mut lanes: Vec<f64> = Vec::new();
    let mut max = 0;
    for t in sorted {
        let start = t.start.unwrap_or(f64::NAN);
        let lane = lanes
            .iter()
            .position(|&end| start >= end)
            .unwrap_or(lanes.len());
        let end = t.end.unwrap_or(f64::NAN);
        if lane == lanes.len() {
            lanes.push(end);
        } else {
            lanes[lane] = end;
        }
        of.insert(t.index, (lane + offset) as i64);
        max = max.max(lane);
    }
    max
}

/// `Array.prototype.sort` as V8 runs it (TimSort; binary insertion sort for short arrays),
/// so a comparator that is not a consistent order gives V8's result. `cmp` returns a number
/// as a JS comparator does.
pub fn v8_sort<T: Copy>(items: &mut [T], cmp: impl Fn(&T, &T) -> f64) {
    let n = items.len();
    if n < 2 {
        return;
    }
    let less = |a: &T, b: &T| cmp(a, b) < 0.0;
    let min_run = {
        let mut r = 0;
        let mut m = n;
        while m >= 64 {
            r |= m & 1;
            m >>= 1;
        }
        m + r
    };
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut low = 0;
    while low < n {
        let remaining = n - low;
        // CountAndMakeRun.
        let mut run = 1;
        if low + 1 < n {
            run = 2;
            let descending = less(&items[low + 1], &items[low]);
            let mut prev = low + 1;
            for idx in low + 2..n {
                let o = cmp(&items[idx], &items[prev]);
                if descending {
                    if o >= 0.0 || o.is_nan() {
                        break;
                    }
                } else if o < 0.0 {
                    break;
                }
                prev = idx;
                run += 1;
            }
            if descending {
                items[low..low + run].reverse();
            }
        }
        if run < min_run {
            let forced = min_run.min(remaining);
            // BinaryInsertionSort.
            for start in low + run..low + forced {
                let pivot = items[start];
                let (mut left, mut right) = (low, start);
                while left < right {
                    let mid = left + ((right - left) >> 1);
                    if less(&pivot, &items[mid]) {
                        right = mid;
                    } else {
                        left = mid + 1;
                    }
                }
                items.copy_within(left..start, left + 1);
                items[left] = pivot;
            }
            run = forced;
        }
        runs.push((low, run));
        low += run;
    }
    // Merge the runs left to right (stable; V8's galloping only differs for comparators that
    // are not consistent, on arrays of 64 or more).
    while runs.len() > 1 {
        let (a, la) = runs[0];
        let (_, lb) = runs[1];
        let mut merged: Vec<T> = Vec::with_capacity(la + lb);
        let (mut i, mut j) = (a, a + la);
        while i < a + la && j < a + la + lb {
            if less(&items[j], &items[i]) {
                merged.push(items[j]);
                j += 1;
            } else {
                merged.push(items[i]);
                i += 1;
            }
        }
        merged.extend_from_slice(&items[i..a + la]);
        merged.extend_from_slice(&items[j..a + la + lb]);
        items[a..a + la + lb].copy_from_slice(&merged);
        runs.splice(0..2, [(a, la + lb)]);
    }
}

/// v12's `taskArray.sort(taskCompare)`: by start; unresolved tasks compare equal.
pub fn by_start<'a>(tasks: &[&'a Scheduled]) -> Vec<&'a Scheduled> {
    let mut out = tasks.to_vec();
    v8_sort(&mut out, |a, b| match (a.start, b.start) {
        (Some(x), Some(y)) => x - y,
        _ => 0.0,
    });
    out
}

/// The chart: settings, rows, scale and bounds.
pub struct Chart<'a, 'e> {
    /// The settings.
    pub env: &'e Env<'a>,
    /// The model.
    pub model: &'a GanttModel,
    /// Each task's section name.
    pub names: Vec<String>,
    /// The schedule.
    pub plan: &'a Plan,
    /// The width.
    pub w: f64,
    /// The height.
    pub h: f64,
    /// A row's pitch.
    pub gap: f64,
    /// The plot's width.
    pub plot_width: f64,
    /// The rows.
    pub rows: Rows,
    /// The tasks with rows (not `vert`), in order.
    pub plain: Vec<&'a Scheduled>,
    /// The time domain, when a task with a row resolved.
    pub domain: Option<Domain>,
    categories: HashMap<String, usize>,
    /// The bounds of what is drawn.
    pub bounds: Bounds,
}

impl<'a, 'e> Chart<'a, 'e> {
    /// The chart of a schedule.
    pub fn new(env: &'e Env<'a>, model: &'a GanttModel, plan: &'a Plan) -> Self {
        let names: Vec<String> = model
            .tasks
            .iter()
            .map(|t| {
                t.section
                    .and_then(|s| model.sections.get(s))
                    .map(|s| s.text.clone())
                    .unwrap_or_default()
            })
            .collect();
        let rows = rows_of(model, &plan.tasks, &names, env.compact);
        let gap = env.bar_height + env.bar_gap;
        let w = env.width;
        let h = 2.0 * env.top_padding + rows.count as f64 * gap;
        let plot_width = w - env.left_padding - env.right_padding;
        let plain: Vec<&Scheduled> = plan.tasks.iter().filter(|t| !is_vert(model, t)).collect();
        let mut categories = HashMap::new();
        for t in &plain {
            let n = categories.len();
            categories.entry(names[t.index].clone()).or_insert(n);
        }
        let domain = if plan.tasks.iter().any(|t| !is_vert(model, t) && resolved(t)) {
            let mut start = f64::INFINITY;
            let mut end = f64::NEG_INFINITY;
            for t in &plan.tasks {
                if let Some(s) = t.start {
                    start = start.min(s);
                }
                if let Some(e) = t.end {
                    end = end.max(e);
                }
            }
            Some(Domain { start, end })
        } else {
            None
        };
        let mut bounds = Bounds::default();
        bounds.rect(Rect {
            x: 0.0,
            y: 0.0,
            width: w,
            height: h,
        });
        Self {
            env,
            model,
            names,
            plan,
            w,
            h,
            gap,
            plot_width,
            rows,
            plain,
            domain,
            categories,
            bounds,
        }
    }

    /// The colour slot of a section name.
    pub fn slot(&self, section: &str) -> usize {
        self.categories
            .get(section)
            .map_or(0, |&i| (i as f64 % self.env.number_section_styles) as usize)
    }

    /// The scale: a time onto [0, plot width], rounded.
    pub fn scale(&self, t: f64) -> f64 {
        let width = self.plot_width;
        match self.domain {
            Some(d) if d.end - d.start != 0.0 => {
                js_round(width * ((t - d.start) / (d.end - d.start)))
            }
            _ => js_round(width / 2.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_keys_as_javascript() {
        assert_eq!(
            object_key_order(["b", "10", "a", "2", "", "01", "b"]),
            vec!["2", "10", "b", "a", "", "01"]
        );
    }

    #[test]
    fn sorts_as_v8() {
        let mut v = vec![3, 1, 2, 5, 4];
        v8_sort(&mut v, |a, b| f64::from(*a - *b));
        assert_eq!(v, vec![1, 2, 3, 4, 5]);
        let mut big: Vec<i32> = (0..200).rev().collect();
        v8_sort(&mut big, |a, b| f64::from(*a - *b));
        assert!(big.windows(2).all(|w| w[0] <= w[1]));
    }
}
