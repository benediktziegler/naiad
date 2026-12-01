// Ported from @mermaid-js/diagram-gantt 13.0.0-alpha.2, `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The chart's colours: v12's `styles.js` cascade, worked out per bar and label.

use naiad_core::theme::Theme;

use crate::layout::metrics as m;
use crate::layout::{Bar, BarKind, GanttLayout, Side};

/// v12's precedence: `active` before `done`, either combined with `crit`.
pub fn state_of(bar: &Bar) -> &'static str {
    if bar.active {
        return if bar.crit { "activeCrit" } else { "active" };
    }
    if bar.done {
        return if bar.crit { "doneCrit" } else { "done" };
    }
    if bar.crit { "crit" } else { "task" }
}

/// `.task0`–`.task3`, `.active0`… in `styles.js`: each state's fill and stroke.
fn state_paint(state: &str) -> (&'static str, &'static str) {
    match state {
        "active" => ("activeTaskBkgColor", "activeTaskBorderColor"),
        "done" => ("doneTaskBkgColor", "doneTaskBorderColor"),
        "crit" => ("critBkgColor", "critBorderColor"),
        "activeCrit" => ("activeTaskBkgColor", "critBorderColor"),
        "doneCrit" => ("doneTaskBkgColor", "critBorderColor"),
        _ => ("taskBkgColor", "taskBorderColor"),
    }
}

/// `.section0`, `.section1, .section3`, `.section2`.
fn band_fill(slot: usize) -> &'static str {
    match slot {
        0 => "sectionBkgColor",
        2 => "sectionBkgColor2",
        1 | 3 => "altSectionBkgColor",
        _ => TEXT,
    }
}

const TEXT: &str = "textColor";
const TITLE: &str = "titleColor";
const EXCLUDE: &str = "excludeBkgColor";
const GRID: &str = "gridColor";
const TODAY: &str = "todayLineColor";
const VERT: &str = "vertLineColor";
const INSIDE: &str = "taskTextColor";
const CRIT: &str = "critTextColor";
const OUTSIDE: &str = "taskTextOutsideColor";
const DARK: &str = "taskTextDarkColor";

/// A clickable label (`.taskText.clickable`): v12's `taskTextClickableColor`, #003163 in every
/// theme, so a constant rather than a theme variable.
const CLICKABLE: &str = "#003163";

fn styled(slot: usize) -> bool {
    slot < m::STYLED_SLOTS
}

fn bar_colours(bar: &Bar) -> (&'static str, Option<&'static str>) {
    let own = styled(bar.slot).then(|| state_paint(state_of(bar)));
    // `.vert` comes after the state rules in `styles.js`, so its stroke wins.
    let stroke = if bar.kind == BarKind::Vert {
        Some(VERT)
    } else {
        own.map(|o| o.1)
    };
    (own.map_or(TEXT, |o| o.0), stroke)
}

/// A task label's fill: v12's cascade over its classes, worked out. A theme variable's name,
/// or [`CLICKABLE`].
fn label_colour(bar: &Bar) -> &'static str {
    let own = styled(bar.slot);
    let outside = bar.label.side != Side::Inside;
    if own && outside && bar.done {
        return OUTSIDE;
    }
    if bar.clickable {
        return CLICKABLE;
    }
    if own && bar.active && bar.crit {
        return DARK;
    }
    if bar.kind == BarKind::Vert {
        return VERT;
    }
    if own && (bar.active || bar.done) {
        return DARK;
    }
    if outside {
        return if own { OUTSIDE } else { DARK };
    }
    // An inside label of a bar in no other state: `.critText0` on a critical bar, else
    // `.taskText0`.
    match (own, bar.crit) {
        (false, _) => TEXT,
        (true, true) => CRIT,
        (true, false) => INSIDE,
    }
}

/// A bar's fill and stroke.
pub struct BarPaint {
    /// The fill.
    pub fill: String,
    /// The stroke.
    pub stroke: Option<String>,
}

/// Every paint the chart uses.
pub struct Paints {
    /// Each bar's.
    pub bars: Vec<BarPaint>,
    /// Each bar label's fill.
    pub labels: Vec<String>,
    /// Each band's fill.
    pub bands: Vec<String>,
    /// Each section title's fill.
    pub sections: Vec<String>,
    /// The excluded days.
    pub exclude: String,
    /// The grid lines.
    pub grid: String,
    /// The tick labels.
    pub tick_text: String,
    /// The today line.
    pub today: String,
    /// The title.
    pub title: String,
}

/// The paints, read in upstream's order (the root style declares the aliases in read order),
/// each only for what is drawn.
pub fn paints(theme: &Theme, layout: &GanttLayout) -> Paints {
    // Each name is read once, as upstream's `Map` does.
    let cache = std::cell::RefCell::new(std::collections::HashMap::<&str, String>::new());
    let c = |name: &'static str| {
        cache
            .borrow_mut()
            .entry(name)
            .or_insert_with(|| theme.color(name))
            .clone()
    };
    let when = |drawn: bool, name: &'static str| {
        if drawn { c(name) } else { "none".to_owned() }
    };
    let ticks = !layout.bottom_axis.ticks.is_empty();
    let bars = layout
        .bars
        .iter()
        .map(|b| {
            let (fill, stroke) = bar_colours(b);
            let fill = c(fill);
            BarPaint {
                fill,
                stroke: stroke.map(c),
            }
        })
        .collect();
    let labels = layout
        .bars
        .iter()
        .map(|b| match label_colour(b) {
            CLICKABLE => CLICKABLE.to_owned(),
            name => c(name),
        })
        .collect();
    let bands = layout.bands.iter().map(|b| c(band_fill(b.slot))).collect();
    let sections = layout
        .sections
        .iter()
        .map(|s| c(if styled(s.slot) { TITLE } else { TEXT }))
        .collect();
    Paints {
        bars,
        labels,
        bands,
        sections,
        exclude: when(!layout.excludes.is_empty(), EXCLUDE),
        grid: when(ticks, GRID),
        tick_text: when(ticks, TEXT),
        today: when(layout.today.is_some(), TODAY),
        title: when(layout.title.is_some(), TITLE),
    }
}
