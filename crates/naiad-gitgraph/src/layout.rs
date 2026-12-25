// Ported from @mermaid-js/diagram-gitgraph 13.0.0-alpha.1, `src/layout/metrics.ts`,
// `src/layout/env.ts`, `src/layout/place.ts`, `src/layout/labels.ts`, `src/layout/arrows.ts`
// and `src/layout/layout.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The git graph layout: lanes for the branches, a place along them for each commit, the
//! id labels and tags, the arrows from parents to children, the title and the drawn bounds.
//! Every length comes from [`GIT_METRICS`], the config or the theme's geometry variables.

use std::collections::HashMap;

use naiad_core::jsnum::{max as jmax, min as jmin};
use naiad_core::preprocess::js_trim;
use naiad_core::text::{Font, Measurer, Style};
use naiad_core::theme::Theme;

use crate::config::Settings;
use crate::model::{CommitType, Direction, GitGraphModel};

/// The axis: commit steps and lane pitches.
#[derive(Debug, Clone, Copy)]
pub struct AxisMetrics {
    /// The step between commits.
    pub step: f64,
    /// A commit's offset past its step.
    pub offset: f64,
    /// Where TB and BT start.
    pub start: f64,
    /// The pitch between lanes.
    pub lane_pitch: f64,
    /// The extra pitch with rotated commit labels.
    pub rotated_lane_pitch: f64,
    /// How far LR lanes sit above v12 classic's spot.
    pub lane_lift: f64,
}

/// The commit id labels.
#[derive(Debug, Clone, Copy)]
#[allow(missing_docs)]
pub struct CommitLabelMetrics {
    pub baseline: f64,
    pub box_top: f64,
    pub pad: f64,
    pub side_text: f64,
    pub side_box: f64,
    pub side_top: f64,
    pub angle: f64,
    pub shift_x: f64,
    pub shift_x_pad: f64,
    pub shift_unit: f64,
    pub shift_x_rate: f64,
    pub shift_y: f64,
    pub shift_y_rate: f64,
}

/// The tags.
#[derive(Debug, Clone, Copy)]
#[allow(missing_docs)]
pub struct TagMetrics {
    pub baseline: f64,
    pub middle: f64,
    pub step: f64,
    pub pad_x: f64,
    pub pad_y: f64,
    pub hole: f64,
    pub angle: f64,
    pub side_shift: f64,
    pub side_text_shift: f64,
    pub side_body: f64,
    pub side_text_x: f64,
    pub side_text_baseline: f64,
}

/// The branch labels.
#[derive(Debug, Clone, Copy)]
#[allow(missing_docs)]
pub struct BranchLabelMetrics {
    pub box_left: f64,
    pub shift_x: f64,
    pub box_extra_x: f64,
    pub box_extra_y: f64,
    pub rotated_shift: f64,
    pub text_rise: f64,
    pub side_box: f64,
    pub side_text: f64,
    pub label_gap: f64,
}

/// The arrows.
#[derive(Debug, Clone, Copy)]
#[allow(missing_docs)]
pub struct ArrowMetrics {
    pub rerouted_radius: f64,
    pub radius: f64,
    pub lane_gap: f64,
    pub lane_tries: u32,
    pub lane_shrink: f64,
}

/// The rest: the title and tag fonts, the config defaults.
#[derive(Debug, Clone, Copy)]
#[allow(missing_docs)]
pub struct CommonMetrics {
    pub title_font_size: f64,
    pub title_font_weight: u16,
    pub tag_font_weight: u16,
    pub title_top_margin: f64,
    pub diagram_padding: f64,
}

/// Every length the layout uses (upstream's `GIT_METRICS`).
#[derive(Debug, Clone, Copy)]
#[allow(missing_docs)]
pub struct Metrics {
    pub axis: AxisMetrics,
    pub commit_label: CommitLabelMetrics,
    pub tag: TagMetrics,
    pub branch_label: BranchLabelMetrics,
    pub arrow: ArrowMetrics,
    pub common: CommonMetrics,
}

/// The metrics table.
pub const GIT_METRICS: Metrics = Metrics {
    axis: AxisMetrics {
        step: 40.0,
        offset: 10.0,
        start: 30.0,
        lane_pitch: 50.0,
        rotated_lane_pitch: 40.0,
        lane_lift: 2.0,
    },
    commit_label: CommitLabelMetrics {
        baseline: 25.0,
        box_top: 13.5,
        pad: 2.0,
        side_text: 16.0,
        side_box: 5.0,
        side_top: 12.0,
        angle: -45.0,
        shift_x: -7.5,
        shift_x_pad: 10.0,
        shift_unit: 25.0,
        shift_x_rate: 9.5,
        shift_y: 10.0,
        shift_y_rate: 8.5,
    },
    tag: TagMetrics {
        baseline: 16.0,
        middle: 19.2,
        step: 20.0,
        pad_x: 4.0,
        pad_y: 2.0,
        hole: 1.5,
        angle: 45.0,
        side_shift: 12.0,
        side_text_shift: 14.0,
        side_body: 10.0,
        side_text_x: 5.0,
        side_text_baseline: 3.0,
    },
    branch_label: BranchLabelMetrics {
        box_left: 4.0,
        shift_x: -19.0,
        box_extra_x: 18.0,
        box_extra_y: 4.0,
        rotated_shift: 30.0,
        text_rise: 2.0,
        side_box: 10.0,
        side_text: 5.0,
        label_gap: 10.0,
    },
    arrow: ArrowMetrics {
        rerouted_radius: 10.0,
        radius: 20.0,
        lane_gap: 10.0,
        lane_tries: 5,
        lane_shrink: 5.0,
    },
    common: CommonMetrics {
        title_font_size: 18.0,
        title_font_weight: 400,
        tag_font_weight: 400,
        title_top_margin: 25.0,
        diagram_padding: 8.0,
    },
};

/// The geometry theme variables, as the layout uses them.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Geometry {
    pub commit_radius: f64,
    /// `gitLaneShift` − `laneLift`.
    pub lane_offset: f64,
    pub branch_label_padding_x: f64,
    pub branch_label_padding_y: f64,
    pub branch_label_radius: f64,
    /// −`gitBranchLabelShiftX`.
    pub branch_label_offset_x: f64,
    pub branch_label_offset_y: f64,
    pub arrow_width: f64,
}

impl Geometry {
    /// The theme's geometry variables.
    pub fn of(theme: &Theme) -> Self {
        let n = |name: &str| theme.number(name);
        Self {
            commit_radius: n("gitCommitRadius"),
            lane_offset: n("gitLaneShift") - GIT_METRICS.axis.lane_lift,
            branch_label_padding_x: n("gitBranchLabelPaddingX"),
            branch_label_padding_y: n("gitBranchLabelPaddingY"),
            branch_label_radius: n("gitBranchLabelRadius"),
            branch_label_offset_x: -n("gitBranchLabelShiftX"),
            branch_label_offset_y: n("gitBranchLabelOffsetY"),
            arrow_width: n("gitArrowWidth"),
        }
    }
}

/// The fonts the layout measures with.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct Fonts {
    pub branch: Font,
    pub commit: Font,
    pub tag: Font,
    pub title: Font,
}

/// A CSS weight as upstream reads `fontWeight`: `bold` and `bolder` are 700, a positive
/// number is itself, anything else 400.
fn weight_of(value: &str) -> u16 {
    if value == "bold" || value == "bolder" {
        return 700;
    }
    let n = naiad_core::jsnum::parse_number(value);
    if n.is_finite() && n > 0.0 {
        n.min(f64::from(u16::MAX)) as u16
    } else {
        400
    }
}

/// Measured text: its lines, font and box, the box's top left at (`x`, `y`).
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    /// The lines.
    pub lines: Vec<String>,
    /// The font it was measured in.
    pub font: Font,
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// The widest line.
    pub width: f64,
    /// All lines.
    pub height: f64,
    /// Distance between baselines.
    pub line_height: f64,
    /// The first baseline below the top.
    pub baseline: f64,
}

impl Text {
    /// Moved so that its first baseline is at (`x`, `baseline`).
    fn at_baseline(mut self, x: f64, baseline: f64) -> Self {
        self.x = x;
        self.y = baseline - self.baseline;
        self
    }

    fn rect(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }
}

/// A point.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// A rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// SVG `translate(dx, dy) rotate(angle, cx, cy)`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Transform {
    pub dx: f64,
    pub dy: f64,
    pub angle: f64,
    pub cx: f64,
    pub cy: f64,
}

/// Where `t` takes `p`.
pub fn apply(t: Option<&Transform>, p: Point) -> Point {
    let Some(t) = t else {
        return p;
    };
    let a = t.angle * (std::f64::consts::PI / 180.0);
    let (cos, sin) = (a.cos(), a.sin());
    let x = p.x - t.cx;
    let y = p.y - t.cy;
    Point {
        x: t.cx + x * cos - y * sin + t.dx,
        y: t.cy + x * sin + y * cos + t.dy,
    }
}

/// A growing bounding box.
#[derive(Debug, Clone, Copy)]
struct Bounds {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

impl Bounds {
    fn new() -> Self {
        Self {
            x1: f64::INFINITY,
            y1: f64::INFINITY,
            x2: f64::NEG_INFINITY,
            y2: f64::NEG_INFINITY,
        }
    }

    fn point(&mut self, p: Point, reach: f64) -> &mut Self {
        self.x1 = jmin(self.x1, p.x - reach);
        self.y1 = jmin(self.y1, p.y - reach);
        self.x2 = jmax(self.x2, p.x + reach);
        self.y2 = jmax(self.y2, p.y + reach);
        self
    }

    fn rect(&mut self, r: Rect, t: Option<&Transform>) -> &mut Self {
        for (x, y) in [
            (r.x, r.y),
            (r.x + r.width, r.y),
            (r.x + r.width, r.y + r.height),
            (r.x, r.y + r.height),
        ] {
            self.point(apply(t, Point { x, y }), 0.0);
        }
        self
    }

    fn empty(&self) -> bool {
        self.x1 > self.x2
    }

    fn padded(&self, pad: f64) -> Rect {
        if self.empty() {
            return Rect {
                x: -pad,
                y: -pad,
                width: 2.0 * pad,
                height: 2.0 * pad,
            };
        }
        Rect {
            x: self.x1 - pad,
            y: self.y1 - pad,
            width: self.x2 - self.x1 + 2.0 * pad,
            height: self.y2 - self.y1 + 2.0 * pad,
        }
    }
}

/// A branch line.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Line {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

/// A branch's name in its box.
#[derive(Debug, Clone, PartialEq)]
pub struct BranchLabel {
    /// The box.
    pub rect: Rect,
    /// Its corner radius.
    pub radius: f64,
    /// The name.
    pub text: Text,
}

/// A branch's lane.
#[derive(Debug, Clone, PartialEq)]
pub struct Lane {
    /// The branch, in drawing order.
    pub index: usize,
    /// Its place across the commit axis.
    pub pos: f64,
    /// Its dashed line, when branches are drawn.
    pub line: Option<Line>,
    /// Its label, when branches are drawn.
    pub label: Option<BranchLabel>,
}

/// A commit's id label.
#[derive(Debug, Clone, PartialEq)]
pub struct CommitLabel {
    /// The box.
    pub rect: Rect,
    /// The id.
    pub text: Text,
    /// The turn, when labels are rotated.
    pub transform: Option<Transform>,
}

/// A tag: a flag with a hole.
#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    /// The flag's corners.
    pub points: [Point; 6],
    /// The hole's centre.
    pub hole: Point,
    /// The hole's radius.
    pub hole_r: f64,
    /// The tag.
    pub text: Text,
    /// The flag's and hole's transform (TB and BT).
    pub transform: Option<Transform>,
    /// The text's transform (TB and BT).
    pub text_transform: Option<Transform>,
}

/// A placed commit.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedCommit {
    /// Its index in the model's commits.
    pub commit: usize,
    /// Its branch's lane.
    pub lane: usize,
    /// The bullet's centre.
    pub at: Point,
    /// What it is drawn as: its `type:` for a merge, else its kind.
    pub symbol: CommitType,
    /// The bullet's radius.
    pub radius: f64,
    /// Its id label.
    pub label: Option<CommitLabel>,
    /// Its tags in source order.
    pub tags: Vec<Tag>,
}

/// A path command.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cmd {
    /// Move.
    M(f64, f64),
    /// Line.
    L(f64, f64),
    /// A quarter circle of radius `r`, its sweep flag, to (x, y).
    A(f64, bool, f64, f64),
}

impl Cmd {
    fn point(self) -> Point {
        let (x, y) = match self {
            Self::M(x, y) | Self::L(x, y) | Self::A(_, _, x, y) => (x, y),
        };
        Point { x, y }
    }
}

/// An arrow from a parent to a child.
#[derive(Debug, Clone, PartialEq)]
pub struct Arrow {
    /// The parent's index.
    pub from: usize,
    /// The child's index.
    pub to: usize,
    /// The lane whose colour it takes.
    pub lane: usize,
    /// Whether it bends around commits in the way.
    pub rerouted: bool,
    /// Its path.
    pub path: Vec<Cmd>,
}

/// A laid-out git graph.
#[derive(Debug, Clone, PartialEq)]
pub struct GitLayout {
    /// The direction.
    pub direction: Direction,
    /// One per branch, in drawing order.
    pub lanes: Vec<Lane>,
    /// One per commit, by `seq`.
    pub commits: Vec<PlacedCommit>,
    /// The arrows.
    pub arrows: Vec<Arrow>,
    /// The arrows' stroke width.
    pub arrow_width: f64,
    /// The branch lines' stroke width.
    pub line_width: f64,
    /// The title.
    pub title: Option<Text>,
    /// What is drawn, padded.
    pub bounds: Rect,
}

impl GitLayout {
    /// The first number the SVG would write that is not finite (upstream throws on it).
    pub fn first_non_finite(&self) -> Option<f64> {
        let b = &self.bounds;
        let mut all: Vec<f64> = vec![b.x, b.y, b.width.ceil(), b.height.ceil()];
        let rect = |all: &mut Vec<f64>, r: &Rect| all.extend([r.x, r.y, r.width, r.height]);
        let text = |all: &mut Vec<f64>, t: &Text| {
            all.extend([t.x, t.y, t.width, t.height, t.line_height, t.baseline]);
        };
        let transform = |all: &mut Vec<f64>, t: &Option<Transform>| {
            if let Some(t) = t {
                all.extend([t.dx, t.dy, t.angle, t.cx, t.cy]);
            }
        };
        for l in &self.lanes {
            if let Some(line) = &l.line {
                all.extend([line.x1, line.y1, line.x2, line.y2, self.line_width]);
            }
            if let Some(label) = &l.label {
                rect(&mut all, &label.rect);
                text(&mut all, &label.text);
            }
        }
        for a in &self.arrows {
            all.push(self.arrow_width);
            for c in &a.path {
                if let Cmd::A(r, _, _, _) = c {
                    all.push(*r);
                }
                let p = c.point();
                all.extend([p.x, p.y]);
            }
        }
        for c in &self.commits {
            all.extend([c.at.x, c.at.y, c.radius]);
        }
        for c in &self.commits {
            if let Some(l) = &c.label {
                transform(&mut all, &l.transform);
                rect(&mut all, &l.rect);
                text(&mut all, &l.text);
            }
            for t in &c.tags {
                transform(&mut all, &t.transform);
                all.extend(t.points.iter().flat_map(|p| [p.x, p.y]));
                all.extend([t.hole.x, t.hole.y, t.hole_r]);
                transform(&mut all, &t.text_transform);
                text(&mut all, &t.text);
            }
        }
        if let Some(t) = &self.title {
            text(&mut all, t);
        }
        all.into_iter().find(|v| !v.is_finite())
    }
}

/// The layout's inputs.
struct Env<'a> {
    m: Metrics,
    g: Geometry,
    s: Settings,
    fonts: Fonts,
    measurer: &'a dyn Measurer,
}

impl Env<'_> {
    fn text(&self, written: Vec<String>, font: &Font) -> Text {
        let lines: Vec<String> = written
            .iter()
            .map(|l| naiad_core::text::decode_entities(l))
            .collect();
        let metrics = self.measurer.metrics(font);
        let mut width: f64 = 0.0;
        for line in &lines {
            width = jmax(width, self.measurer.width(line, font, Style::NONE));
        }
        Text {
            height: lines.len() as f64 * metrics.line_height,
            lines,
            font: font.clone(),
            x: 0.0,
            y: 0.0,
            width,
            line_height: metrics.line_height,
            baseline: metrics.ascent,
        }
    }
}

/// The layout's fonts from the theme.
pub fn fonts_of(theme: &Theme) -> Fonts {
    let m = GIT_METRICS;
    let family = theme.value("fontFamily");
    let weight = weight_of(&theme.value("fontWeight"));
    let font_size = theme.number("fontSize");
    let size = |name: &str| {
        let n = theme.number(name);
        if n.is_finite() && n > 0.0 {
            n
        } else {
            font_size
        }
    };
    let font = |size: f64, weight: u16| Font {
        family: family.clone(),
        size,
        weight,
    };
    Fonts {
        branch: font(font_size, weight),
        commit: font(size("commitLabelFontSize"), weight),
        tag: font(size("tagLabelFontSize"), m.common.tag_font_weight),
        title: font(m.common.title_font_size, m.common.title_font_weight),
    }
}

/// Branch names break only on a newline; each line is trimmed.
fn name_lines(name: &str) -> Vec<String> {
    name.split('\n').map(|l| js_trim(l).to_owned()).collect()
}

/// Where the commits and lanes go.
struct Placement<'m> {
    /// Each commit id to its index; a repeated id to its last commit.
    index: HashMap<&'m str, usize>,
    lanes: Vec<f64>,
    names: Vec<Text>,
    points: Vec<Point>,
    raw: Vec<f64>,
    lane_of: Vec<usize>,
    max_pos: f64,
}

/// Where a branch label's box starts across the lanes, relative to the lane, and its size.
fn label_span(env: &Env, dir: Direction, name: &Text) -> (f64, f64) {
    let bl = env.m.branch_label;
    if dir == Direction::LR {
        let size = name.height + bl.box_extra_y + env.g.branch_label_padding_y;
        return (env.g.lane_offset - size / 2.0, size);
    }
    (
        -name.width / 2.0 - bl.side_box + env.g.branch_label_offset_x,
        name.width + bl.box_extra_x + env.g.branch_label_padding_x,
    )
}

fn place<'m>(env: &Env, model: &'m GitGraphModel) -> Placement<'m> {
    let axis = env.m.axis;
    let dir = model.direction;
    let vertical = dir != Direction::LR;
    let names: Vec<Text> = model
        .branches
        .iter()
        .map(|b| env.text(name_lines(&b.name), &env.fonts.branch))
        .collect();
    let mut lanes = Vec::with_capacity(names.len());
    let mut at = 0.0;
    let mut label_end = f64::NEG_INFINITY;
    for t in &names {
        if env.s.show_branches {
            let (start, size) = label_span(env, dir, t);
            // Only where v12's boxes would overlap: then clear the previous one by `labelGap`.
            if at + start < label_end {
                at = label_end + env.m.branch_label.label_gap - start;
            }
            label_end = at + start + size;
        }
        lanes.push(at);
        at += axis.lane_pitch
            + if env.s.rotate_commit_label {
                axis.rotated_lane_pitch
            } else {
                0.0
            }
            + if vertical { t.width / 2.0 } else { 0.0 };
    }
    let lane_index: HashMap<&str, usize> = model
        .branches
        .iter()
        .enumerate()
        .map(|(i, b)| (b.name.as_str(), i))
        .collect();
    let commits = &model.commits;
    let lane_of: Vec<usize> = commits
        .iter()
        .map(|c| lane_index.get(c.branch.as_str()).copied().unwrap_or(0))
        .collect();
    let mut index = HashMap::with_capacity(commits.len());
    for (i, c) in commits.iter().enumerate() {
        index.insert(c.id.as_str(), i);
    }
    // Parents placed before the commit: made earlier, and not the commit itself.
    let earlier: Vec<Vec<usize>> = (0..commits.len())
        .map(|i| {
            let c = &commits[i];
            c.parents
                .iter()
                .filter_map(|p| index.get(p.as_str()).copied())
                .filter(|&j| j != i && commits[j].seq < c.seq)
                .collect()
        })
        .collect();
    // Ties go to the later parent, as v12's `>=` / `<=` comparisons do.
    let closest = |js: &[usize], pos: &[f64], low: bool| -> usize {
        let mut best = js[0];
        for &j in js {
            if if low {
                pos[j] <= pos[best]
            } else {
                pos[j] >= pos[best]
            } {
                best = j;
            }
        }
        best
    };
    let mut order: Vec<usize> = (0..commits.len()).collect();
    order.sort_by_key(|&i| commits[i].seq);
    let n = commits.len();
    let mut along = vec![0.0; n];
    let mut raw = vec![0.0; n];
    let mut max_pos: f64 = 0.0;
    if dir == Direction::BT && env.s.parallel_commits {
        let mut first = vec![0.0; n];
        let mut roots = vec![false; n];
        let mut cur = axis.start;
        let mut deepest = axis.start;
        for &i in &order {
            let ps = &earlier[i];
            if ps.is_empty() {
                roots[i] = true;
            } else {
                cur = first[closest(ps, &first, true)] + axis.step;
                deepest = jmax(deepest, cur);
            }
            first[i] = cur + axis.offset;
        }
        let mut second = vec![0.0; n];
        for i in 0..n {
            if roots[i] {
                second[i] = deepest + axis.start;
            }
        }
        for &i in &order {
            if roots[i] {
                continue;
            }
            second[i] = second[closest(&earlier[i], &second, true)] - axis.step - axis.offset;
        }
        for &i in order.iter().rev() {
            let pos = second[i] - axis.step;
            raw[i] = pos;
            along[i] = pos;
            max_pos = jmax(max_pos, pos + axis.step);
        }
    } else {
        let mut pos = if vertical { axis.start } else { 0.0 };
        let seq: Vec<usize> = if dir == Direction::BT {
            order.iter().rev().copied().collect()
        } else {
            order
        };
        for &i in &seq {
            if env.s.parallel_commits {
                let ps = &earlier[i];
                pos = if ps.is_empty() {
                    if vertical { axis.start } else { 0.0 }
                } else {
                    along[closest(ps, &along, false)] + axis.step
                };
            }
            raw[i] = pos;
            along[i] = pos + axis.offset;
            pos += axis.step + axis.offset;
            max_pos = jmax(max_pos, pos);
        }
    }
    let points = (0..n)
        .map(|i| {
            let lane = lanes.get(lane_of[i]).copied().unwrap_or(0.0);
            if vertical {
                Point {
                    x: lane,
                    y: along[i],
                }
            } else {
                Point {
                    x: along[i],
                    y: lane + env.g.lane_offset,
                }
            }
        })
        .collect();
    Placement {
        index,
        lanes,
        names,
        points,
        raw,
        lane_of,
        max_pos,
    }
}

fn lanes_of(env: &Env, model: &GitGraphModel, p: &Placement) -> Vec<Lane> {
    let axis = env.m.axis;
    let bl = env.m.branch_label;
    let g = env.g;
    let dir = model.direction;
    (0..model.branches.len())
        .map(|i| {
            let pos = p.lanes[i];
            if !env.s.show_branches {
                return Lane {
                    index: i,
                    pos,
                    line: None,
                    label: None,
                };
            }
            let name = &p.names[i];
            let spine = if dir == Direction::LR {
                pos + g.lane_offset
            } else {
                pos
            };
            let width = name.width + bl.box_extra_x + g.branch_label_padding_x;
            let height = name.height + bl.box_extra_y + g.branch_label_padding_y;
            let (start, _) = label_span(env, dir, name);
            let (rect, text_x) = if dir == Direction::LR {
                let rotated = if env.s.rotate_commit_label {
                    bl.rotated_shift
                } else {
                    0.0
                };
                let x = -name.width - bl.box_left - rotated + bl.shift_x;
                (
                    Rect {
                        x,
                        y: pos + start,
                        width,
                        height,
                    },
                    x + (width - name.width) / 2.0,
                )
            } else {
                let y = if dir == Direction::TB {
                    0.0 - g.branch_label_offset_y
                } else {
                    p.max_pos + g.branch_label_offset_y
                };
                (
                    Rect {
                        x: pos + start,
                        y,
                        width,
                        height,
                    },
                    pos - name.width / 2.0 - bl.side_text,
                )
            };
            // v12's label group: centred in the box, `textRise` higher; its first baseline 1em
            // down.
            let top = rect.y + (height - name.height) / 2.0 - bl.text_rise;
            let size = name.font.size;
            let text = name.clone().at_baseline(text_x, top + size);
            let (from, to) = if dir == Direction::BT {
                (p.max_pos, axis.start)
            } else {
                (axis.start, p.max_pos)
            };
            let line = if dir == Direction::LR {
                Line {
                    x1: 0.0,
                    y1: spine,
                    x2: p.max_pos,
                    y2: spine,
                }
            } else {
                Line {
                    x1: pos,
                    y1: from,
                    x2: pos,
                    y2: to,
                }
            };
            Lane {
                index: i,
                pos,
                line: Some(line),
                label: Some(BranchLabel {
                    rect,
                    radius: g.branch_label_radius,
                    text,
                }),
            }
        })
        .collect()
}

/// The id label at `at`; `raw` is v12's `pos` (the commit's place before the offset). Never
/// on a cherry-pick, on a merge only with `id:`.
fn commit_label(
    env: &Env,
    model: &GitGraphModel,
    c: usize,
    at: Point,
    raw: f64,
) -> Option<CommitLabel> {
    let commit = &model.commits[c];
    let labelled = commit.kind != CommitType::CherryPick
        && (commit.kind != CommitType::Merge || commit.custom_id);
    if !env.s.show_commit_label || !labelled {
        return None;
    }
    let cl = env.m.commit_label;
    let t = env.text(vec![commit.id.clone()], &env.fonts.commit);
    let w = t.width;
    let h = t.height;
    let (bw, bh) = (w + 2.0 * cl.pad, h + 2.0 * cl.pad);
    if model.direction == Direction::LR {
        let rect = Rect {
            x: at.x - w / 2.0 - cl.pad,
            y: at.y + cl.box_top,
            width: bw,
            height: bh,
        };
        let text = t.at_baseline(at.x - w / 2.0, at.y + cl.baseline);
        let transform = env.s.rotate_commit_label.then_some(Transform {
            dx: cl.shift_x - ((w + cl.shift_x_pad) / cl.shift_unit) * cl.shift_x_rate,
            dy: cl.shift_y + (w / cl.shift_unit) * cl.shift_y_rate,
            angle: cl.angle,
            cx: raw,
            cy: at.y,
        });
        return Some(CommitLabel {
            rect,
            text,
            transform,
        });
    }
    let rect = Rect {
        x: at.x - (w + cl.side_text + cl.side_box),
        y: at.y - cl.side_top,
        width: bw,
        height: bh,
    };
    let text = t.at_baseline(at.x - (w + cl.side_text), at.y + h - cl.side_top);
    let transform = env.s.rotate_commit_label.then_some(Transform {
        dx: 0.0,
        dy: 0.0,
        angle: cl.angle,
        cx: at.x,
        cy: at.y,
    });
    Some(CommitLabel {
        rect,
        text,
        transform,
    })
}

/// The tags, in source order; v12 stacks them from the last, which is nearest the commit.
fn tags_of(env: &Env, model: &GitGraphModel, c: usize, at: Point, raw: f64) -> Vec<Tag> {
    let tags = &model.commits[c].tags;
    if tags.is_empty() {
        return Vec::new();
    }
    let tm = env.m.tag;
    let texts: Vec<Text> = tags
        .iter()
        .map(|tag| env.text(vec![tag.clone()], &env.fonts.tag))
        .collect();
    let mut max_w: f64 = 0.0;
    let mut max_h: f64 = 0.0;
    for t in &texts {
        max_w = jmax(max_w, t.width);
        max_h = jmax(max_h, t.height);
    }
    let h2 = max_h / 2.0;
    let n = tags.len();
    texts
        .into_iter()
        .enumerate()
        .map(|(i, t)| {
            let y_offset = (n - 1 - i) as f64 * tm.step;
            let pt = |x: f64, y: f64| Point { x, y };
            if model.direction == Direction::LR {
                let ly = at.y - tm.middle - y_offset;
                let left = at.x - max_w / 2.0 - tm.pad_x;
                let right = at.x + max_w / 2.0 + tm.pad_x;
                let tail = raw - max_w / 2.0 - tm.pad_x / 2.0;
                let x = at.x - t.width / 2.0;
                return Tag {
                    points: [
                        pt(tail, ly + tm.pad_y),
                        pt(tail, ly - tm.pad_y),
                        pt(left, ly - h2 - tm.pad_y),
                        pt(right, ly - h2 - tm.pad_y),
                        pt(right, ly + h2 + tm.pad_y),
                        pt(left, ly + h2 + tm.pad_y),
                    ],
                    hole: pt(raw - max_w / 2.0 + tm.pad_x / 2.0, ly),
                    hole_r: tm.hole,
                    text: t.at_baseline(x, at.y - tm.baseline - y_offset),
                    transform: None,
                    text_transform: None,
                };
            }
            let yo = raw + y_offset;
            let body = at.x + tm.side_body;
            let end = body + max_w + tm.pad_x;
            let rotate = |d: f64| Transform {
                dx: d,
                dy: d,
                angle: tm.angle,
                cx: at.x,
                cy: raw,
            };
            Tag {
                points: [
                    pt(at.x, yo + tm.pad_y),
                    pt(at.x, yo - tm.pad_y),
                    pt(body, yo - h2 - tm.pad_y),
                    pt(end, yo - h2 - tm.pad_y),
                    pt(end, yo + h2 + tm.pad_y),
                    pt(body, yo + h2 + tm.pad_y),
                ],
                hole: pt(at.x + tm.pad_x / 2.0, yo),
                hole_r: tm.hole,
                text: t.at_baseline(at.x + tm.side_text_x, yo + tm.side_text_baseline),
                transform: Some(rotate(tm.side_shift)),
                text_transform: Some(rotate(tm.side_text_shift)),
            }
        })
        .collect()
}

/// The lanes taken by branch lines and rerouted arrows, sorted, to find a free one quickly.
struct Taken {
    /// The lanes that are not NaN, sorted.
    sorted: Vec<f64>,
    /// Whether a NaN lane was taken (then no lane is ever free).
    nan: bool,
}

impl Taken {
    fn push(&mut self, lane: f64) {
        if lane.is_nan() {
            self.nan = true;
            return;
        }
        let at = self.sorted.partition_point(|&x| x < lane);
        self.sorted.insert(at, lane);
    }

    /// `taken.every((lane) => Math.abs(lane - candidate) >= gap)`.
    fn free(&self, candidate: f64, gap: f64) -> bool {
        if self.sorted.is_empty() && !self.nan {
            return true;
        }
        if self.nan || candidate.is_nan() {
            return false;
        }
        // The nearest lanes on either side are the closest ones.
        let at = self.sorted.partition_point(|&x| x < candidate);
        let ok = |j: usize| (self.sorted[j] - candidate).abs() >= gap;
        (at == 0 || ok(at - 1)) && (at == self.sorted.len() || ok(at))
    }
}

fn arrows_of(env: &Env, model: &GitGraphModel, p: &Placement) -> Vec<Arrow> {
    let am = env.m.arrow;
    let dir = model.direction;
    let commits = &model.commits;
    let index = &p.index;
    let mut taken = Taken {
        sorted: Vec::new(),
        nan: false,
    };
    if env.s.show_branches {
        for &pos in &p.lanes {
            taken.push(if dir == Direction::LR {
                pos + env.g.lane_offset
            } else {
                pos
            });
        }
    }
    let mut find_lane = |lo: f64, hi: f64| -> f64 {
        let mut far = hi;
        let mut depth = 0;
        loop {
            let candidate = lo + (lo - far).abs() / 2.0;
            if depth > am.lane_tries {
                return candidate;
            }
            if taken.free(candidate, am.lane_gap) {
                taken.push(candidate);
                return candidate;
            }
            far -= (lo - far).abs() / am.lane_shrink;
            depth += 1;
        }
    };
    // Each branch's commits' seqs, ascending, to find one between two others.
    let mut seqs: HashMap<&str, Vec<usize>> = HashMap::new();
    for c in commits {
        seqs.entry(c.branch.as_str()).or_default().push(c.seq);
    }
    for list in seqs.values_mut() {
        list.sort_unstable();
    }
    let between = |branch: &str, lo: usize, hi: usize| -> bool {
        seqs.get(branch).is_some_and(|list| {
            let at = list.partition_point(|&s| s <= lo);
            list.get(at).is_some_and(|&s| s < hi)
        })
    };
    let mut out = Vec::new();
    for (bi, b) in commits.iter().enumerate() {
        for (k, parent) in b.parents.iter().enumerate() {
            let Some(&ai) = index.get(parent.as_str()) else {
                continue;
            };
            // A self-parent draws nothing; a repeated parent one arrow, as v12's two coincide.
            if ai == bi || b.parents.iter().position(|q| q == parent) != Some(k) {
                continue;
            }
            let a = &commits[ai];
            let p1 = p.points[ai];
            let p2 = p.points[bi];
            let second = b.kind == CommitType::Merge && Some(&a.id) != b.parents.first();
            let mut lane = if second { p.lane_of[ai] } else { p.lane_of[bi] };
            let b_furthest = if dir == Direction::LR {
                p1.y < p2.y
            } else {
                p1.x < p2.x
            };
            let branch = if b_furthest { &b.branch } else { &a.branch };
            let rerouted = between(branch, a.seq, b.seq);
            let path = if rerouted {
                let r = am.rerouted_radius;
                let line_y = if p1.y < p2.y {
                    find_lane(p1.y, p2.y)
                } else {
                    find_lane(p2.y, p1.y)
                };
                let line_x = if p1.x < p2.x {
                    find_lane(p1.x, p2.x)
                } else {
                    find_lane(p2.x, p1.x)
                };
                if dir != Direction::LR {
                    let s = if dir == Direction::TB { 1.0 } else { -1.0 };
                    // TB bends down then along; BT the same mirrored, so the arc sweeps swap.
                    let (s1, s2) = if dir == Direction::TB {
                        (true, false)
                    } else {
                        (false, true)
                    };
                    if p1.x < p2.x {
                        vec![
                            Cmd::M(p1.x, p1.y),
                            Cmd::L(line_x - r, p1.y),
                            Cmd::A(r, s1, line_x, p1.y + s * r),
                            Cmd::L(line_x, p2.y - s * r),
                            Cmd::A(r, s2, line_x + r, p2.y),
                            Cmd::L(p2.x, p2.y),
                        ]
                    } else {
                        lane = p.lane_of[ai];
                        vec![
                            Cmd::M(p1.x, p1.y),
                            Cmd::L(line_x + r, p1.y),
                            Cmd::A(r, s2, line_x, p1.y + s * r),
                            Cmd::L(line_x, p2.y - s * r),
                            Cmd::A(r, s1, line_x - r, p2.y),
                            Cmd::L(p2.x, p2.y),
                        ]
                    }
                } else if p1.y < p2.y {
                    vec![
                        Cmd::M(p1.x, p1.y),
                        Cmd::L(p1.x, line_y - r),
                        Cmd::A(r, false, p1.x + r, line_y),
                        Cmd::L(p2.x - r, line_y),
                        Cmd::A(r, true, p2.x, line_y + r),
                        Cmd::L(p2.x, p2.y),
                    ]
                } else {
                    lane = p.lane_of[ai];
                    vec![
                        Cmd::M(p1.x, p1.y),
                        Cmd::L(p1.x, line_y + r),
                        Cmd::A(r, true, p1.x + r, line_y),
                        Cmd::L(p2.x - r, line_y),
                        Cmd::A(r, false, p2.x, line_y - r),
                        Cmd::L(p2.x, p2.y),
                    ]
                }
            } else {
                plain(dir, p1, p2, second, am.radius)
            };
            out.push(Arrow {
                from: ai,
                to: bi,
                lane,
                rerouted,
                path,
            });
        }
    }
    out
}

/// An arrow with no commit in the way: one corner, or straight along a lane.
fn plain(dir: Direction, p1: Point, p2: Point, second: bool, r: f64) -> Vec<Cmd> {
    let start = Cmd::M(p1.x, p1.y);
    let end = Cmd::L(p2.x, p2.y);
    if dir == Direction::LR {
        if p1.y == p2.y {
            return vec![start, end];
        }
        let s = if p1.y < p2.y { 1.0 } else { -1.0 };
        // Into a merge from its second parent: along the source lane first, then across.
        if second {
            return vec![
                start,
                Cmd::L(p2.x - r, p1.y),
                Cmd::A(r, s > 0.0, p2.x, p1.y + s * r),
                end,
            ];
        }
        return vec![
            start,
            Cmd::L(p1.x, p2.y - s * r),
            Cmd::A(r, s <= 0.0, p1.x + r, p2.y),
            end,
        ];
    }
    if p1.x == p2.x {
        return vec![start, end];
    }
    let s = if dir == Direction::TB { 1.0 } else { -1.0 };
    let right = p1.x < p2.x;
    let h = if right { 1.0 } else { -1.0 };
    // TB rightward: across with sweep 1, into a merge with sweep 0; leftward the other way
    // round; BT mirrors TB.
    let across = right == (dir == Direction::TB);
    let into = !across;
    if second {
        return vec![
            start,
            Cmd::L(p1.x, p2.y - s * r),
            Cmd::A(r, into, p1.x + h * r, p2.y),
            end,
        ];
    }
    vec![
        start,
        Cmd::L(p2.x - h * r, p1.y),
        Cmd::A(r, across, p2.x, p1.y + s * r),
        end,
    ]
}

/// Lays out a git graph in its direction.
pub fn layout_git_graph(
    model: &GitGraphModel,
    settings: Settings,
    theme: &Theme,
    measurer: &dyn Measurer,
) -> GitLayout {
    let env = Env {
        m: GIT_METRICS,
        g: Geometry::of(theme),
        s: settings,
        fonts: fonts_of(theme),
        measurer,
    };
    let line_width = theme.number("strokeWidth");
    let p = place(&env, model);
    let lanes = lanes_of(&env, model, &p);
    let commits: Vec<PlacedCommit> = model
        .commits
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let at = p.points[i];
            let raw = p.raw[i];
            PlacedCommit {
                commit: i,
                lane: p.lane_of[i],
                at,
                symbol: c.custom_type.unwrap_or(c.kind),
                radius: env.g.commit_radius,
                label: commit_label(&env, model, i, at, raw),
                tags: tags_of(&env, model, i, at, raw),
            }
        })
        .collect();
    let arrows = arrows_of(&env, model, &p);
    let mut drawn = drawn_bounds(&env, line_width, &lanes, &commits, &arrows);
    let title = model
        .title
        .as_deref()
        .filter(|t| !js_trim(t).is_empty())
        .map(|t| {
            let text = env.text(vec![t.to_owned()], &env.fonts.title);
            let b = drawn.padded(0.0);
            let x = b.x + b.width / 2.0 - text.width / 2.0;
            text.at_baseline(x, -env.s.title_top_margin)
        });
    if let Some(t) = &title {
        drawn.rect(t.rect(), None);
    }
    GitLayout {
        direction: model.direction,
        lanes,
        commits,
        arrows,
        arrow_width: env.g.arrow_width,
        line_width,
        title,
        bounds: drawn.padded(env.s.diagram_padding),
    }
}

/// What is drawn: branch lines with their stroke, label boxes and text, bullets, commit labels
/// and tags at every corner their transform moves, and the arrows' vertices with half their
/// stroke.
fn drawn_bounds(
    env: &Env,
    line_width: f64,
    lanes: &[Lane],
    commits: &[PlacedCommit],
    arrows: &[Arrow],
) -> Bounds {
    let mut b = Bounds::new();
    for lane in lanes {
        if let Some(l) = &lane.line {
            let half = line_width / 2.0;
            b.point(Point { x: l.x1, y: l.y1 }, half)
                .point(Point { x: l.x2, y: l.y2 }, half);
        }
        if let Some(label) = &lane.label {
            b.rect(label.rect, None).rect(label.text.rect(), None);
        }
    }
    for c in commits {
        b.point(c.at, c.radius);
        if let Some(l) = &c.label {
            b.rect(l.rect, l.transform.as_ref())
                .rect(l.text.rect(), l.transform.as_ref());
        }
        for t in &c.tags {
            for pt in &t.points {
                b.point(apply(t.transform.as_ref(), *pt), 0.0);
            }
            b.point(apply(t.transform.as_ref(), t.hole), t.hole_r);
            b.rect(t.text.rect(), t.text_transform.as_ref());
        }
    }
    let half = env.g.arrow_width / 2.0;
    for a in arrows {
        for c in &a.path {
            b.point(c.point(), half);
        }
    }
    b
}
