// Ported from @mermaid-js/diagram-gantt 13.0.0-alpha.2, `src/layout/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The gantt layout's metrics table: every length and factor the layout uses that is not a
//! `gantt.*` config value (the constants of v12's `ganttRenderer.js` and `styles.js`, and the
//! schema defaults of the config keys the layout reads).

/// Default `titleTopMargin`.
pub const TITLE_TOP_MARGIN: f64 = 25.0;
/// Default `barHeight`.
pub const BAR_HEIGHT: f64 = 20.0;
/// Default `barGap`.
pub const BAR_GAP: f64 = 4.0;
/// Default `topPadding`.
pub const TOP_PADDING: f64 = 50.0;
/// Default `rightPadding`.
pub const RIGHT_PADDING: f64 = 75.0;
/// Default `leftPadding`.
pub const LEFT_PADDING: f64 = 75.0;
/// Default `gridLineStartPadding`.
pub const GRID_LINE_START_PADDING: f64 = 35.0;
/// Default `fontSize`.
pub const FONT_SIZE: f64 = 11.0;
/// Default `sectionFontSize`.
pub const SECTION_FONT_SIZE: f64 = 11.0;
/// Default `numberSectionStyles`.
pub const NUMBER_SECTION_STYLES: f64 = 4.0;
/// Default `axisFormat`.
pub const AXIS_FORMAT: &str = "%Y-%m-%d";
/// Default `weekday`.
pub const WEEKDAY: &str = "sunday";
/// The width without a container.
pub const WIDTH: f64 = 1200.0;
/// A bar's corner radius.
pub const BAR_RADIUS: f64 = 3.0;
/// How far a row band starts above its bar.
pub const BAND_OFFSET: f64 = 2.0;
/// The part of `rightPadding` a band leaves out.
pub const BAND_RIGHT_TRIM: f64 = 0.5;
/// A milestone's centre on its span.
pub const MILESTONE_CENTRE: f64 = 0.5;
/// A milestone's scale.
pub const MILESTONE_SCALE: f64 = 0.8;
/// A `vert` marker's width, in bar heights.
pub const VERT_WIDTH: f64 = 0.08;
/// How far a `vert` marker passes the rows, in bar heights.
pub const VERT_OVERHANG: f64 = 2.0;
/// The gap below the rows to a `vert` label.
pub const VERT_LABEL_GAP: f64 = 60.0;
/// A `vert` label's size.
pub const VERT_FONT_SIZE: f64 = 15.0;
/// How far a task label's baseline sits above the bar's middle plus half the font size.
pub const LABEL_BASELINE_LIFT: f64 = 2.0;
/// The gap between a bar and a label outside it.
pub const LABEL_GAP: f64 = 5.0;
/// The room a label right of its bar needs, in `leftPadding`s.
pub const LABEL_RIGHT_ROOM: f64 = 1.5;
/// A section title's x.
pub const SECTION_X: f64 = 10.0;
/// A section title's line height, in ems.
pub const SECTION_LINE_EM: f64 = 1.0;
/// The bottom axis's distance from the bottom.
pub const AXIS_BOTTOM_GAP: f64 = 50.0;
/// A tick label's size.
pub const TICK_FONT_SIZE: f64 = 10.0;
/// d3's tick padding.
pub const TICK_PADDING: f64 = 3.0;
/// A tick label's `dy`, in ems.
pub const TICK_LABEL_EM: f64 = 1.0;
/// d3's automatic tick count.
pub const TICK_COUNT: f64 = 10.0;
/// The most ticks a `tickInterval` may draw.
pub const MAX_TICKS: usize = 10_000;
/// Excluded days are not drawn on a chart this many months long or longer.
pub const EXCLUDE_SPAN_MONTHS: f64 = 72.0;
/// The title's size.
pub const TITLE_FONT_SIZE: f64 = 18.0;
/// A normal weight.
pub const WEIGHT_NORMAL: u16 = 400;
/// A bar's stroke width.
pub const BAR_STROKE_WIDTH: f64 = 2.0;
/// The today line's stroke width.
pub const TODAY_STROKE_WIDTH: f64 = 2.0;
/// A row band's opacity.
pub const BAND_OPACITY: f64 = 0.2;
/// A tick's opacity.
pub const TICK_OPACITY: f64 = 0.8;
/// A milestone's rotation in degrees.
pub const MILESTONE_ROTATION: f64 = 45.0;
/// Degrees in a half turn.
pub const HALF_TURN_DEGREES: f64 = 180.0;
/// The section slots the style sheet colours.
pub const STYLED_SLOTS: usize = 4;

/// The milliseconds of a `tickInterval` unit.
pub fn tick_unit_ms(unit: &str) -> f64 {
    match unit {
        "millisecond" => 1.0,
        "second" => 1e3,
        "minute" => 6e4,
        "hour" => 3.6e6,
        "day" => 8.64e7,
        "week" => 6.048e8,
        _ => 2.628e9,
    }
}
