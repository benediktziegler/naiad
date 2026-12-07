// Ported from @mermaid-js/diagram-journey 13.0.0-beta.5, `src/layout/layout.ts`,
// `src/layout/metrics.ts`, `src/layout/env.ts`, `src/layout/faces.ts`,
// `src/layout/extent.ts` and `src/score.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The journey layout: v12's `journeyRenderer` placement. Labels are measured first; every
//! length comes from the metrics table.

use std::collections::HashMap;

use naiad_core::svg::{PathBuilder, check_style};
use naiad_core::text::{Font, LabelBox, LabelOptions, Measurer, font_size_px, layout_label_with};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range, jsnum};

use crate::config::{JourneyConfig, Length, MAX_LENGTH};
use crate::model::{JourneyModel, Task};

/// v12 draws section fills from `fillType0`…`fillType7`.
pub const SECTION_SLOTS: usize = 8;

const SCORE_MIN: f64 = 0.0;
const SCORE_MAX: f64 = 5.0;
const SCORE_MID: f64 = 3.0;

/// The score a face is drawn at: `NaN` at the middle, the rest clamped to the scale.
pub fn drawn_score(score: f64) -> f64 {
    if score.is_nan() {
        SCORE_MID
    } else {
        score.clamp(SCORE_MIN, SCORE_MAX)
    }
}

const FACE_RADIUS: f64 = 15.0;

/// The lengths of one layout: the fixed ones, and the config lengths over their defaults.
#[derive(Debug, Clone, Copy)]
#[allow(missing_docs)]
pub struct Metrics {
    pub diagram_margin_x: f64,
    pub diagram_margin_y: f64,
    pub left_margin: f64,
    pub max_label_width: f64,
    pub width: f64,
    pub height: f64,
    pub task_margin: f64,
    pub box_text_margin: f64,
    pub band_top: f64,
    pub task_rows: f64,
    pub activity_rows: f64,
    pub activity_stroke: f64,
    pub head_back: f64,
    pub head_reach: f64,
    pub head_half: f64,
    pub legend_top: f64,
    pub legend_row: f64,
    pub legend_dot_x: f64,
    pub legend_text_x: f64,
    pub legend_baseline: f64,
    pub dot_radius: f64,
    pub dot_stroke: f64,
    pub dot_start: f64,
    pub dot_step: f64,
    pub face_top: f64,
    pub face_step: f64,
    pub face_radius: f64,
    pub face_stroke: f64,
    pub eye_offset: f64,
    pub eye_radius: f64,
    pub mouth_outer: f64,
    pub mouth_inner: f64,
    pub smile_drop: f64,
    pub sad_drop: f64,
    pub flat_drop: f64,
    pub flat_half: f64,
    pub task_line_stroke: f64,
    pub task_dash: f64,
    pub task_gap: f64,
    pub corner_radius: f64,
    pub box_stroke: f64,
    pub eye_stroke: f64,
    pub mouth_stroke: f64,
    pub title_baseline: f64,
}

/// A refused value as a warning shows it: a number as written, anything else as JSON, cut.
fn shown(value: &serde_json::Value) -> String {
    if let serde_json::Value::Number(n) = value {
        return n.as_f64().map_or_else(|| n.to_string(), jsnum::to_string);
    }
    let json = match value {
        serde_json::Value::String(s) => jsnum::json_string(s),
        v => v.to_string(),
    };
    let units: Vec<u16> = json.encode_utf16().take(60).collect();
    String::from_utf16_lossy(&units)
}

/// The metrics for `config`; with `warnings`, each refused length warns (`JOURNEY_CONFIG`).
pub fn metrics(config: &JourneyConfig, mut warnings: Option<&mut Vec<Diagnostic>>) -> Metrics {
    let mut set = |key: &str, l: &Length, default: f64| match l {
        Length::Px(x) => *x,
        Length::Refused(v) => {
            if let Some(w) = warnings.as_deref_mut() {
                w.push(Diagnostic::warning(
                    "JOURNEY_CONFIG",
                    format!(
                        "Ignored journey.{key} {}: a length is a number from 0 to {MAX_LENGTH} px; the default {default} is used",
                        shown(v)
                    ),
                    Range::default(),
                ));
            }
            default
        }
    };
    Metrics {
        diagram_margin_x: set("diagramMarginX", &config.diagram_margin_x, 50.0),
        diagram_margin_y: set("diagramMarginY", &config.diagram_margin_y, 10.0),
        left_margin: set("leftMargin", &config.left_margin, 150.0),
        max_label_width: set("maxLabelWidth", &config.max_label_width, 360.0),
        width: set("width", &config.width, 150.0),
        height: set("height", &config.height, 50.0),
        task_margin: set("taskMargin", &config.task_margin, 50.0),
        box_text_margin: set("boxTextMargin", &config.box_text_margin, 5.0),
        band_top: 50.0,
        task_rows: 2.0,
        activity_rows: 4.0,
        activity_stroke: 4.0,
        head_back: 5.0,
        head_reach: 1.0,
        head_half: 2.0,
        legend_top: 60.0,
        legend_row: 20.0,
        legend_dot_x: 20.0,
        legend_text_x: 40.0,
        legend_baseline: 7.0,
        dot_radius: 7.0,
        dot_stroke: 1.0,
        dot_start: 14.0,
        dot_step: 10.0,
        face_top: 300.0,
        face_step: 30.0,
        face_radius: FACE_RADIUS,
        face_stroke: 2.0,
        eye_offset: FACE_RADIUS / 3.0,
        eye_radius: 1.5,
        mouth_outer: FACE_RADIUS / 2.0,
        mouth_inner: FACE_RADIUS / 2.2,
        smile_drop: 2.0,
        sad_drop: 7.0,
        flat_drop: 7.0,
        flat_half: 5.0,
        task_line_stroke: 1.0,
        task_dash: 4.0,
        task_gap: 2.0,
        corner_radius: 3.0,
        box_stroke: 1.0,
        eye_stroke: 2.0,
        mouth_stroke: 1.0,
        title_baseline: 25.0,
    }
}

/// The fonts labels are measured and drawn in.
#[derive(Debug, Clone)]
pub struct Fonts {
    /// Section and task names.
    pub task: Font,
    /// Legend names.
    pub legend: Font,
    /// The title.
    pub title: Font,
}

/// The fonts: family keys inherit the theme font, and a family the style check refuses falls
/// back to it, with a warning when `warnings` is given.
pub fn fonts(
    config: &JourneyConfig,
    theme: &Theme,
    mut warnings: Option<&mut Vec<Diagnostic>>,
) -> Fonts {
    let family = theme.value("fontFamily");
    let size = theme.number("fontSize");
    let mut family_of = |key: &str, f: &Option<String>| -> String {
        let Some(f) = f
            .as_deref()
            .filter(|f| !naiad_core::preprocess::js_trim(f).is_empty())
        else {
            return family.clone();
        };
        let safe = safe_family(f);
        if safe.is_none()
            && let Some(w) = warnings.as_deref_mut()
        {
            w.push(Diagnostic::warning(
                "STYLE_VALUE_DROPPED",
                format!(
                    "Dropped journey.{key} {}: it is not a font family Mermaid allows",
                    jsnum::json_string(f)
                ),
                Range::default(),
            ));
        }
        safe.unwrap_or_else(|| family.clone())
    };
    let task_family = family_of("taskFontFamily", &config.task_font_family);
    let title_family = family_of("titleFontFamily", &config.title_font_family);
    let size_of = |v: &Option<String>, fallback: f64| {
        v.as_deref()
            .and_then(|s| font_size_px(s, size))
            .filter(|&s| s > 0.0)
            .unwrap_or(fallback)
    };
    Fonts {
        task: Font {
            family: task_family,
            size: size_of(&config.task_font_size, size),
            weight: 400,
        },
        legend: Font {
            family: family.clone(),
            size,
            weight: 400,
        },
        title: Font {
            family: title_family,
            size: size_of(
                &config.title_font_size,
                font_size_px("4ex", size).unwrap_or(size),
            ),
            weight: 700,
        },
    }
}

/// `checkStyle(['font-family:' + f]).text['font-family']`.
pub fn safe_family(f: &str) -> Option<String> {
    let mut ignored = Vec::new();
    check_style(&[format!("font-family:{f}")], &mut ignored)
        .text
        .str("font-family")
        .map(str::to_owned)
}

/// A rectangle.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[allow(missing_docs)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A label placed in a box.
#[derive(Debug, Clone)]
pub struct Placed {
    /// Where it is drawn.
    pub rect: Rect,
    /// The measured text.
    pub text: LabelBox,
}

/// A circle.
#[derive(Debug, Clone, Copy)]
#[allow(missing_docs)]
pub struct Circle {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
}

/// An actor's dot.
#[derive(Debug, Clone)]
pub struct Dot {
    /// The actor.
    pub actor: String,
    /// The mention's AST id, on a task.
    pub ast: Option<String>,
    /// The actor's colour slot.
    pub slot: usize,
    /// Where it is drawn.
    pub circle: Circle,
}

/// One legend row.
#[derive(Debug, Clone)]
pub struct LegendEntry {
    /// The actor.
    pub actor: String,
    /// Its dot.
    pub dot: Dot,
    /// Its name.
    pub label: Placed,
}

/// A section band.
#[derive(Debug, Clone)]
pub struct Band {
    /// The box.
    pub rect: Rect,
    /// The section line's AST id.
    pub ast: String,
    /// The section line it opened under.
    pub section: Option<usize>,
    /// Its colour slot.
    pub slot: usize,
    /// Its name.
    pub label: Option<Placed>,
}

/// What a face's mouth looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mouth {
    /// A score above the middle.
    Smile,
    /// A score below the middle.
    Sad,
    /// The middle, or not a number.
    Flat,
}

impl Mouth {
    /// The class suffix.
    pub fn name(self) -> &'static str {
        match self {
            Self::Smile => "smile",
            Self::Sad => "sad",
            Self::Flat => "flat",
        }
    }
}

/// A score face.
#[derive(Debug, Clone)]
pub struct Face {
    /// The outline.
    pub circle: Circle,
    /// The mouth.
    pub mouth: Mouth,
    /// The mouth's path.
    pub mouth_path: String,
    /// The eyes.
    pub eyes: [Circle; 2],
}

/// A placed task.
#[derive(Debug, Clone)]
pub struct TaskBox {
    /// The box.
    pub rect: Rect,
    /// The task's AST id.
    pub ast: String,
    /// Its colour slot (its band's).
    pub slot: usize,
    /// Its band.
    pub band: Option<usize>,
    /// Its name.
    pub label: Option<Placed>,
    /// The dashed line down to the faces: x, y1, y2.
    pub line: (f64, f64, f64),
    /// The face.
    pub face: Face,
    /// Its actors' dots.
    pub dots: Vec<Dot>,
}

/// The arrow under the tasks.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct Activity {
    pub y: f64,
    pub x1: f64,
    pub x2: f64,
    pub stroke_width: f64,
    pub head: String,
}

/// A laid-out journey.
#[derive(Debug, Clone)]
pub struct JourneyLayout {
    /// The legend.
    pub legend: Vec<LegendEntry>,
    /// Section bands.
    pub bands: Vec<Band>,
    /// Tasks.
    pub tasks: Vec<TaskBox>,
    /// The activity arrow.
    pub activity: Activity,
    /// Where the tasks start.
    pub left: f64,
    /// The title.
    pub title: Option<Placed>,
    /// What is drawn, with the margins.
    pub bounds: Rect,
    /// The fonts.
    pub fonts: Fonts,
    /// The metrics.
    pub m: Metrics,
}

struct Env<'a> {
    m: Metrics,
    fonts: Fonts,
    measurer: &'a dyn Measurer,
    theme: &'a Theme,
}

impl Env<'_> {
    /// A label read by the label rule (#1368) and laid out in `font`, wrapped at `max`;
    /// `keep_words` keeps a word wider than that whole.
    fn measure(&self, text: &str, font: &Font, max: f64, keep_words: bool) -> LabelBox {
        let source = self.theme.read_label(text, false);
        layout_label_with(
            &source.text,
            font,
            if max > 0.0 { max } else { 1.0 },
            self.measurer,
            LabelOptions {
                inline: Some(self.theme.inline()),
                markup: source.markup,
                keep_words,
                ..LabelOptions::default()
            },
        )
    }
}

/// A label centred in a box; `None` when it has no text.
fn centred(text: LabelBox, r: Rect) -> Option<Placed> {
    if text.lines.is_empty() {
        return None;
    }
    Some(Placed {
        rect: Rect {
            x: r.x + (r.width - text.width) / 2.0,
            y: r.y + (r.height - text.height) / 2.0,
            width: text.width,
            height: text.height,
        },
        text,
    })
}

/// v12's rule on the score as written: `NaN` compares false both ways, so it is flat.
fn mouth_of(score: f64) -> Mouth {
    if score > SCORE_MID {
        Mouth::Smile
    } else if score < SCORE_MID {
        Mouth::Sad
    } else {
        Mouth::Flat
    }
}

/// The y of a face's centre for a score already drawn to the scale, `drop` below v12's (D615).
fn face_y(m: &Metrics, drawn: f64, drop: f64) -> f64 {
    m.face_top + drop + (SCORE_MAX - drawn) * m.face_step
}

/// The y of the lowest face place, where every task line ends.
fn line_end(m: &Metrics) -> f64 {
    face_y(m, SCORE_MIN, 0.0)
}

/// v12's d3 arc band, half a ring between `mouth_inner` and `mouth_outer`.
fn arc_band(m: &Metrics, cx: f64, cy: f64, from: f64) -> String {
    let (o, i) = (m.mouth_outer, m.mouth_inner);
    PathBuilder::new()
        .move_to(cx + from * o, cy)
        .arc_to(o, o, 0.0, true, true, cx - from * o, cy)
        .line_to(cx - from * i, cy)
        .arc_to(i, i, 0.0, true, false, cx + from * i, cy)
        .close()
        .done()
}

fn face_of(m: &Metrics, cx: f64, score: f64, drop: f64) -> Face {
    let cy = face_y(m, drawn_score(score), drop);
    let mouth = mouth_of(score);
    let mouth_path = match mouth {
        Mouth::Smile => arc_band(m, cx, cy + m.smile_drop, 1.0),
        Mouth::Sad => arc_band(m, cx, cy + m.sad_drop, -1.0),
        Mouth::Flat => PathBuilder::new()
            .move_to(cx - m.flat_half, cy + m.flat_drop)
            .line_to(cx + m.flat_half, cy + m.flat_drop)
            .done(),
    };
    let eye = |side: f64| Circle {
        cx: cx + side * m.eye_offset,
        cy: cy - m.eye_offset,
        r: m.eye_radius,
    };
    Face {
        circle: Circle {
            cx,
            cy,
            r: m.face_radius,
        },
        mouth,
        mouth_path,
        eyes: [eye(-1.0), eye(1.0)],
    }
}

/// Each named actor's colour slot, in model order (`''` takes none).
fn actor_slots(model: &JourneyModel) -> Vec<(String, usize)> {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<(String, usize)> = Vec::new();
    for a in &model.actors {
        if !a.is_empty() && seen.insert(a.as_str()) {
            let n = out.len();
            out.push((a.clone(), n));
        }
    }
    out
}

fn legend_of(env: &Env<'_>, slots: &[(String, usize)]) -> (Vec<LegendEntry>, f64) {
    let m = &env.m;
    let mut legend = Vec::new();
    let mut widest = 0.0f64;
    let mut y = m.legend_top;
    for (actor, slot) in slots {
        let text = env.measure(actor, &env.fonts.legend, m.max_label_width, false);
        let (w, h, baseline) = (text.width, text.height, text.baseline);
        legend.push(LegendEntry {
            actor: actor.clone(),
            dot: Dot {
                actor: actor.clone(),
                ast: None,
                slot: *slot,
                circle: Circle {
                    cx: m.legend_dot_x,
                    cy: y,
                    r: m.dot_radius,
                },
            },
            label: Placed {
                rect: Rect {
                    x: m.legend_text_x + 2.0 * m.box_text_margin,
                    y: y + m.legend_baseline - baseline,
                    width: w,
                    height: h,
                },
                text,
            },
        });
        widest = widest.max(w);
        // The next row starts below this one's dot and label, and at least one row on.
        let top = (-m.dot_radius).min(m.legend_baseline - baseline);
        let bottom = m.dot_radius.max(m.legend_baseline - baseline + h);
        y += m.legend_row.max(bottom - top);
    }
    (legend, widest)
}

fn bad_score(score: f64) -> bool {
    score.is_nan() || !(SCORE_MIN..=SCORE_MAX).contains(&score)
}

/// One `JOURNEY_SCORE` warning per render, naming the tasks drawn at another score.
fn warn_scores(tasks: &[Task], warnings: &mut Vec<Diagnostic>) {
    let bad: Vec<&Task> = tasks.iter().filter(|t| bad_score(t.score)).collect();
    if bad.is_empty() {
        return;
    }
    let shown = bad
        .iter()
        .take(5)
        .map(|t| {
            format!(
                "{} ({})",
                jsnum::json_string(naiad_core::preprocess::js_trim(&t.name)),
                jsnum::to_string(t.score)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let more = if bad.len() > 5 {
        format!(" and {} more", bad.len() - 5)
    } else {
        String::new()
    };
    warnings.push(Diagnostic::warning(
        "JOURNEY_SCORE",
        format!(
            "Journey scores are drawn from {} to {}: {shown}{more}. A score that is not a number is drawn at {}, others at the nearest end.",
            jsnum::to_string(SCORE_MIN),
            jsnum::to_string(SCORE_MAX),
            jsnum::to_string(SCORE_MID)
        ),
        Range::default(),
    ));
}

/// The section line a task's run opened under: its index, else the last line of that name.
fn section_of(model: &JourneyModel, t: &Task) -> Option<usize> {
    if let Some(i) = t.section_index
        && i < model.sections.len()
    {
        return Some(i);
    }
    model.sections.iter().rposition(|s| s.name == t.section)
}

/// Task names, widths and section labels (D558, #649): names wrap at `width` but keep a word
/// wider than that whole, and a task box grows to its widest line. A section name wider than
/// its run of tasks shares the extra width out evenly among them. Names that fit keep v12's
/// `width`. The section labels are by the index of the run's first task.
fn widths_of(
    model: &JourneyModel,
    env: &Env<'_>,
) -> (Vec<LabelBox>, Vec<f64>, Vec<Option<LabelBox>>) {
    let m = &env.m;
    let all = &model.tasks;
    let names: Vec<LabelBox> = all
        .iter()
        .map(|t| env.measure(&t.name, &env.fonts.task, m.width, true))
        .collect();
    let mut widths: Vec<f64> = names.iter().map(|n| jsnum::max(m.width, n.width)).collect();
    let mut runs: Vec<Option<LabelBox>> = vec![None; all.len()];
    let mut last = "";
    for (i, t) in all.iter().enumerate() {
        if t.section == last {
            continue;
        }
        last = &t.section;
        let mut end = i + 1;
        while all.get(end).is_some_and(|n| n.section == t.section) {
            end += 1;
        }
        let mut width = (end - i - 1) as f64 * m.task_margin;
        for w in &widths[i..end] {
            width += w;
        }
        let text = env.measure(&t.section, &env.fonts.task, width, true);
        let extra = (text.width - width) / (end - i) as f64;
        if extra > 0.0 {
            for w in &mut widths[i..end] {
                *w += extra;
            }
        }
        runs[i] = Some(text);
    }
    (names, widths, runs)
}

/// How far a label taller than `height` grows its box: the tallest one's overflow, else 0.
fn growth<'l>(labels: impl IntoIterator<Item = &'l LabelBox>, height: f64) -> f64 {
    labels
        .into_iter()
        .fold(0.0, |most, l| jsnum::max(most, l.height - height))
}

/// How far grown bands move the task row, and grown bands and tasks the faces (D615).
#[derive(Debug, Clone, Copy)]
struct Drops {
    tasks: f64,
    faces: f64,
}

/// v12 `drawTasks`: a band per run of tasks under one section name, a box per task.
fn tasks_of(
    model: &JourneyModel,
    env: &Env<'_>,
    left: f64,
    slots: &HashMap<&str, usize>,
) -> (Vec<Band>, Vec<TaskBox>, Drops) {
    let m = &env.m;
    let all = &model.tasks;
    let (names, widths, mut runs) = widths_of(model, env);
    let band_growth = growth(runs.iter().flatten(), m.height);
    let drops = Drops {
        tasks: band_growth,
        faces: band_growth + growth(&names, m.height),
    };
    let task_y = m.task_rows * m.height + m.diagram_margin_y + drops.tasks;
    let mut bands: Vec<Band> = Vec::new();
    let mut tasks = Vec::new();
    let mut band: Option<usize> = None;
    let mut slot = 0;
    let mut x = left;
    for ((i, t), name) in all.iter().enumerate().zip(names) {
        if let Some(text) = runs[i].take() {
            let mut count = 1;
            while all.get(i + count).is_some_and(|n| n.section == t.section) {
                count += 1;
            }
            let at = section_of(model, t);
            band = Some(bands.len());
            slot = bands.len() % SECTION_SLOTS;
            let mut width = (count - 1) as f64 * m.task_margin;
            for w in &widths[i..i + count] {
                width += w;
            }
            // A label taller than the band grows it downward; its top stays at v12's.
            let rect = Rect {
                x,
                y: m.band_top,
                width,
                height: jsnum::max(m.height, text.height),
            };
            bands.push(Band {
                rect,
                ast: at.map_or_else(
                    || format!("s:{}", t.section),
                    |a| model.sections[a].ast.clone(),
                ),
                section: at,
                slot,
                label: centred(text, rect),
            });
        }
        let width = widths[i];
        // A label taller than the box grows it downward; the line, the face and the arrow move
        // down with the tallest box (D615).
        let rect = Rect {
            x,
            y: task_y,
            width,
            height: jsnum::max(m.height, name.height),
        };
        let cx = x + width / 2.0;
        let mut dots: Vec<Dot> = Vec::new();
        for actor in &t.people {
            let Some(&s) = slots.get(actor.as_str()) else {
                continue;
            };
            let ast = t.mentions.get(dots.len()).cloned();
            dots.push(Dot {
                actor: actor.clone(),
                ast,
                slot: s,
                circle: Circle {
                    cx: x + m.dot_start + dots.len() as f64 * m.dot_step,
                    cy: task_y,
                    r: m.dot_radius,
                },
            });
        }
        tasks.push(TaskBox {
            rect,
            ast: t.ast.clone(),
            slot,
            band,
            label: centred(name, rect),
            line: (cx, task_y, jsnum::max(line_end(m) + drops.faces, task_y)),
            face: face_of(m, cx, t.score, drops.faces),
            dots,
        });
        x += width + m.task_margin;
    }
    (bands, tasks, drops)
}

/// The arrow under the tasks: from `left` to a task margin past the last task.
fn activity_of(m: &Metrics, left: f64, tasks: &[TaskBox], drop: f64) -> Activity {
    let end = tasks.last().map_or(left, |t| t.rect.x + t.rect.width);
    let w = m.activity_stroke;
    let tip = end + m.task_margin;
    let x2 = tip - m.head_reach * w;
    let y = m.activity_rows * m.height + drop;
    let back = x2 - m.head_back * w;
    let head = PathBuilder::new()
        .move_to(back, y - m.head_half * w)
        .line_to(back, y + m.head_half * w)
        .line_to(tip, y)
        .close()
        .done();
    Activity {
        y,
        x1: left,
        x2,
        stroke_width: w,
        head,
    }
}

fn title_of(model: &JourneyModel, env: &Env<'_>, left: f64) -> Option<Placed> {
    let title = model.title.as_ref()?;
    let text = env.measure(title, &env.fonts.title, f64::INFINITY, false);
    let last = text.lines.len().checked_sub(1)?;
    let baseline = |i: usize| text.baseline_of(i);
    Some(Placed {
        rect: Rect {
            x: left,
            y: env.m.title_baseline - text.baseline - (baseline(last) - baseline(0)),
            width: text.width,
            height: text.height,
        },
        text,
    })
}

fn circle_rect(c: &Circle, stroke: f64) -> Rect {
    let r = c.r + stroke / 2.0;
    Rect {
        x: c.cx - r,
        y: c.cy - r,
        width: 2.0 * r,
        height: 2.0 * r,
    }
}

/// The smallest rectangle holding every drawn part, strokes included where the metrics give
/// their width.
fn drawn_box(m: &Metrics, l: &JourneyLayout) -> Rect {
    let mut out: Vec<Rect> = Vec::new();
    if let Some(t) = &l.title {
        out.push(t.rect);
    }
    for e in &l.legend {
        out.push(circle_rect(&e.dot.circle, m.dot_stroke));
        out.push(e.label.rect);
    }
    for b in &l.bands {
        out.push(b.rect);
        if let Some(lb) = &b.label {
            out.push(lb.rect);
        }
    }
    for t in &l.tasks {
        out.push(t.rect);
        if let Some(lb) = &t.label {
            out.push(lb.rect);
        }
        let half = m.task_line_stroke / 2.0;
        out.push(Rect {
            x: t.line.0 - half,
            y: t.line.1,
            width: 2.0 * half,
            height: t.line.2 - t.line.1,
        });
        out.push(circle_rect(&t.face.circle, m.face_stroke));
        for d in &t.dots {
            out.push(circle_rect(&d.circle, m.dot_stroke));
        }
    }
    let a = &l.activity;
    let tip = a.x2 + m.head_reach * a.stroke_width;
    let half = (a.stroke_width / 2.0).max(m.head_half * a.stroke_width);
    out.push(Rect {
        x: a.x1,
        y: a.y - half,
        width: tip - a.x1,
        height: 2.0 * half,
    });
    let (mut x1, mut y1, mut x2, mut y2) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for r in &out {
        x1 = x1.min(r.x);
        y1 = y1.min(r.y);
        x2 = x2.max(r.x + r.width);
        y2 = y2.max(r.y + r.height);
    }
    Rect {
        x: x1,
        y: y1,
        width: x2 - x1,
        height: y2 - y1,
    }
}

/// Measures and places everything.
pub fn layout_journey(
    model: &JourneyModel,
    config: &JourneyConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    warnings: &mut Vec<Diagnostic>,
) -> JourneyLayout {
    let m = metrics(config, Some(warnings));
    let fonts = fonts(config, theme, Some(warnings));
    let env = Env {
        m,
        fonts,
        measurer,
        theme,
    };
    warn_scores(&model.tasks, warnings);
    let slots = actor_slots(model);
    let (legend, widest) = legend_of(&env, &slots);
    // v12's `leftMargin` while the legend fits in it, else the legend's right edge plus a gap
    // as wide as its text inset.
    let inset = 2.0 * m.box_text_margin;
    let left = if slots.is_empty() {
        m.left_margin
    } else {
        m.left_margin.max(m.legend_text_x + inset + widest + inset)
    };
    let by_name: HashMap<&str, usize> = slots.iter().map(|(a, s)| (a.as_str(), *s)).collect();
    let (bands, tasks, drops) = tasks_of(model, &env, left, &by_name);
    let activity = activity_of(&m, left, &tasks, drops.faces);
    let title = title_of(model, &env, left);
    let mut out = JourneyLayout {
        legend,
        bands,
        tasks,
        activity,
        left,
        title,
        bounds: Rect::default(),
        fonts: env.fonts,
        m,
    };
    let b = drawn_box(&m, &out);
    out.bounds = Rect {
        x: b.x - m.diagram_margin_x,
        y: b.y - m.diagram_margin_y,
        width: b.width + 2.0 * m.diagram_margin_x,
        height: b.height + 2.0 * m.diagram_margin_y,
    };
    out
}
