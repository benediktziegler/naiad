// Ported from @mermaid-js/diagram-ishikawa 13.0.0-beta.5, `src/layout/layout.ts`,
// `src/layout/metrics.ts`, `src/layout/side.ts` and `src/layout/geometry.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Lays out an ishikawa diagram in px: the spine along y = `spineY` ending at the head's back
//! (x = 0), the head to its right, and the causes in pairs to the left, each pair's upper and
//! lower cause on a diagonal bone with its sub-causes along it.

use naiad_core::jsmath;
use naiad_core::jsnum::{self, hypot};
use naiad_core::text::{Font, LabelBox, LabelOptions, Measurer, layout_label_with};
use naiad_core::theme::Theme;

use crate::label_source::ishikawa_label_source;

use crate::model::{IshikawaModel, upper};

/// v12's lengths and stroke widths.
pub mod metrics {
    #![allow(missing_docs)]
    pub const SPINE_BASE: f64 = 250.0;
    pub const SIDE_POOL: f64 = 500.0;
    pub const SIDE_MIN: f64 = 75.0;
    pub const SLOT_FACTOR: f64 = 2.0;
    pub const LEAF_FACTOR: f64 = 0.2;
    pub const ANGLE_DEGREES: f64 = 82.0;
    pub const BONE_STUB: f64 = 30.0;
    pub const BONE_BASE: f64 = 60.0;
    pub const BONE_PER_CHILD: f64 = 5.0;
    pub const FIRST_PAIR_X: f64 = -20.0;
    pub const LABEL_OFFSET: f64 = 11.0;
    pub const BOX_PAD_X: f64 = 20.0;
    pub const BOX_PAD_Y: f64 = 2.0;
    pub const HEAD_MIN_WIDTH: f64 = 60.0;
    pub const HEAD_MIN_HEIGHT: f64 = 40.0;
    pub const HEAD_PAD_X: f64 = 6.0;
    pub const HEAD_PAD_Y: f64 = 40.0;
    pub const HEAD_LINES: f64 = 2.0;
    pub const HEAD_CONTROL: f64 = 2.4;
    pub const HEAD_TEXT_NUDGE: f64 = 3.0;
    pub const HEAD_FONT_SIZE: f64 = 14.0;
    pub const HEAD_WEIGHT: u16 = 600;
    pub const LABEL_WEIGHT: u16 = 400;
    pub const EFFECT_WRAP: f64 = 110.0;
    pub const SUB_CAUSE_WRAP: f64 = 144.0;
    pub const WRAP_REFERENCE_SIZE: f64 = 16.0;
    pub const ARROW_SIZE: f64 = 6.0;
    pub const BONE_STROKE: f64 = 2.0;
    pub const SUB_BONE_STROKE: f64 = 1.0;
    pub const OUTLINE_STROKE: f64 = 2.0;
}

use metrics as m;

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

/// A line segment from (x1, y1) to (x2, y2).
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Segment {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

/// The spine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    /// Where it runs.
    pub seg: Segment,
    /// Its stroke width.
    pub stroke: f64,
}

/// A bone's arrowhead: a triangle with its tip at the bone's start.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Arrow {
    pub tip: Point,
    pub left: Point,
    pub right: Point,
}

/// A cause's or sub-cause's bone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bone {
    /// Where it runs.
    pub seg: Segment,
    /// Its stroke width.
    pub stroke: f64,
    /// Its arrowhead.
    pub arrow: Arrow,
}

/// A placed label: its box and its laid-out text.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The box.
    pub rect: Rect,
    /// The text.
    pub text: LabelBox,
}

/// How a label sits at its bone's end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A cause's label, centred under or over the bone's end.
    Cause,
    /// A horizontal sub-cause's label, left of the bone's end.
    Align,
    /// A diagonal sub-cause's label above the spine.
    Up,
    /// A diagonal sub-cause's label below the spine.
    Down,
}

impl Kind {
    /// The class upstream writes for it.
    pub fn class(self) -> &'static str {
        match self {
            Kind::Cause => "cause",
            Kind::Align => "align",
            Kind::Up => "up",
            Kind::Down => "down",
        }
    }
}

/// The head: the effect's outline and label.
#[derive(Debug, Clone, PartialEq)]
pub struct Head {
    /// The outline's top.
    pub top: Point,
    /// The outline's bottom.
    pub bottom: Point,
    /// The control point of its curve.
    pub control: Point,
    /// Its stroke width.
    pub stroke: f64,
    /// The label.
    pub label: Placed,
}

/// A sub-cause.
#[derive(Debug, Clone, PartialEq)]
pub struct SubCause {
    /// The cause, an index into the model's causes.
    pub cause: usize,
    /// How its label sits.
    pub kind: Kind,
    /// Its bone.
    pub bone: Bone,
    /// Its label.
    pub label: Placed,
}

/// A top-level cause with its sub-causes.
#[derive(Debug, Clone, PartialEq)]
pub struct CauseLayout {
    /// The cause, an index into the model's causes.
    pub cause: usize,
    /// Its bone.
    pub bone: Bone,
    /// Its label.
    pub label: Placed,
    /// The box around the label.
    pub boxed: Rect,
    /// The box's stroke width.
    pub box_stroke: f64,
    /// Every cause under it, in v12's drawing order.
    pub sub_causes: Vec<SubCause>,
}

/// An upper and a lower cause.
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    /// The causes, upper first.
    pub causes: Vec<CauseLayout>,
}

/// A laid-out ishikawa diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct IshikawaLayout {
    /// The spine; none for an empty body.
    pub spine: Option<Line>,
    /// The head; none for an empty body.
    pub head: Option<Head>,
    /// The pairs, from the head leftwards.
    pub pairs: Vec<Pair>,
    /// The head's font size.
    pub head_font_size: f64,
    /// The labels' font size.
    pub label_font_size: f64,
    /// Everything drawn, strokes included, with the padding around it.
    pub bounds: Rect,
}

fn points_box(points: &[Point]) -> Rect {
    let (mut x0, mut y0) = (f64::INFINITY, f64::INFINITY);
    let (mut x1, mut y1) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in points {
        x0 = jsnum::min(x0, p.x);
        y0 = jsnum::min(y0, p.y);
        x1 = jsnum::max(x1, p.x);
        y1 = jsnum::max(y1, p.y);
    }
    Rect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    }
}

fn corners(r: &Rect) -> [Point; 2] {
    [
        Point { x: r.x, y: r.y },
        Point {
            x: r.x + r.width,
            y: r.y + r.height,
        },
    ]
}

fn box_union(boxes: &[Rect]) -> Rect {
    if boxes.is_empty() {
        return Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        };
    }
    let points: Vec<Point> = boxes.iter().flat_map(corners).collect();
    points_box(&points)
}

fn grown(b: Rect, d: f64) -> Rect {
    Rect {
        x: b.x - d,
        y: b.y - d,
        width: b.width + 2.0 * d,
        height: b.height + 2.0 * d,
    }
}

fn segment_box(s: &Segment) -> Rect {
    points_box(&[Point { x: s.x1, y: s.y1 }, Point { x: s.x2, y: s.y2 }])
}

/// The box of the quadratic from `p0` through control `c` to `p2`, its extremes included.
fn quad_box(p0: Point, c: Point, p2: Point) -> Rect {
    let mut points = vec![p0, p2];
    for axis in 0..2 {
        let get = |p: Point| if axis == 0 { p.x } else { p.y };
        let den = get(p0) - 2.0 * get(c) + get(p2);
        if den == 0.0 {
            continue;
        }
        let t = (get(p0) - get(c)) / den;
        if t > 0.0 && t < 1.0 {
            let at = |a: f64, b: f64, d: f64| {
                (1.0 - t) * (1.0 - t) * a + 2.0 * t * (1.0 - t) * b + t * t * d
            };
            points.push(Point {
                x: at(p0.x, c.x, p2.x),
                y: at(p0.y, c.y, p2.y),
            });
        }
    }
    points_box(&points)
}

/// The direction of a side in y: −1 above the spine (y grows down), 1 below.
fn sign(up: bool) -> f64 {
    if up { -1.0 } else { 1.0 }
}

/// v12's sub-cause bones: even depths are horizontal, odd depths diagonal.
fn horizontal(depth: usize) -> bool {
    depth.is_multiple_of(2)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

struct Env<'a> {
    measurer: &'a dyn Measurer,
    theme: &'a Theme,
    head: Font,
    label: Font,
    cos: f64,
    sin: f64,
}

impl Env<'_> {
    /// A label read by the label rule (#1368). v12's word wrap never split a word: keep one
    /// wider than the width whole.
    fn measure(&self, text: &str, font: &Font, max_width: f64) -> LabelBox {
        let source = ishikawa_label_source(text, self.theme);
        layout_label_with(
            &source.text,
            font,
            max_width,
            self.measurer,
            LabelOptions {
                inline: Some(self.theme.inline()),
                markup: source.markup,
                keep_words: true,
                ..LabelOptions::default()
            },
        )
    }
}

/// Lays out `model` with the theme's font family and size and the config's padding; labels
/// give their inline span and markdown warnings to the theme's inline spans.
pub fn layout_ishikawa(
    model: &IshikawaModel,
    family: &str,
    font_size: f64,
    padding: f64,
    measurer: &dyn Measurer,
    theme: &Theme,
) -> IshikawaLayout {
    let angle = m::ANGLE_DEGREES * std::f64::consts::PI / 180.0;
    let env = Env {
        measurer,
        theme,
        head: Font {
            family: family.to_owned(),
            size: m::HEAD_FONT_SIZE,
            weight: m::HEAD_WEIGHT,
        },
        label: Font {
            family: family.to_owned(),
            size: font_size,
            weight: m::LABEL_WEIGHT,
        },
        cos: jsmath::cos(angle),
        sin: jsmath::sin(angle),
    };
    let Some(effect) = &model.effect else {
        // v12 drew nothing at all for an empty body.
        return IshikawaLayout {
            spine: None,
            head: None,
            pairs: Vec::new(),
            head_font_size: m::HEAD_FONT_SIZE,
            label_font_size: font_size,
            bounds: grown(box_union(&[]), padding),
        };
    };
    let causes = &model.roots;
    let (upper_len, lower_len) = side_lengths(model, font_size);
    let spine_y = jsnum::max(upper_len, m::SPINE_BASE);
    // The effect wraps by the size it is drawn at, the same in every theme.
    let head_wrap = m::EFFECT_WRAP * m::HEAD_FONT_SIZE / m::WRAP_REFERENCE_SIZE;
    let head = place_head(env.measure(&effect.text, &env.head, head_wrap), spine_y);
    let sub_wrap = m::SUB_CAUSE_WRAP * font_size / m::WRAP_REFERENCE_SIZE;
    let mut pairs = Vec::new();
    let mut spine_x = if causes.is_empty() {
        0.0
    } else {
        m::FIRST_PAIR_X
    };
    let mut p = 0;
    while p * 2 < causes.len() {
        // Each cause's bone and label first: the pair may start further left, off the head.
        let mut members = Vec::new();
        for index in [p * 2, p * 2 + 1] {
            let Some(&cause) = causes.get(index) else {
                continue;
            };
            let up = upper(index);
            let length = if up { upper_len } else { lower_len };
            let text = env.measure(&model.causes[cause].text, &env.label, f64::INFINITY);
            let start = Point {
                x: spine_x,
                y: spine_y,
            };
            members.push(cause_bone(&env, model, cause, up, length, text, start));
        }
        let over = over_head(&members, &head);
        let laid: Vec<CauseLayout> = members
            .into_iter()
            .map(|member| place_cause(&env, model, member.shifted(-over), sub_wrap))
            .collect();
        let mut left = f64::INFINITY;
        for c in &laid {
            left = jsnum::min(left, c.label.rect.x);
            for s in &c.sub_causes {
                left = jsnum::min(left, s.label.rect.x);
            }
        }
        pairs.push(Pair { causes: laid });
        spine_x = left;
        p += 1;
    }
    let spine = Line {
        seg: Segment {
            x1: spine_x,
            y1: spine_y,
            x2: 0.0,
            y2: spine_y,
        },
        stroke: m::BONE_STROKE,
    };
    let bounds = grown(box_union(&drawn_boxes(&spine, &head, &pairs)), padding);
    IshikawaLayout {
        spine: Some(spine),
        head: Some(head),
        pairs,
        head_font_size: m::HEAD_FONT_SIZE,
        label_font_size: font_size,
        bounds,
    }
}

/// Each side's length (v12 `sideStats`): with any descendants, `sidePool` shared by
/// descendant count, at least `sideMin`; else `spineBase` each. Then at least
/// `max × slotFactor × fontSize`.
fn side_lengths(model: &IshikawaModel, font_size: f64) -> (f64, f64) {
    // (total, max) per side, upper first.
    let mut stats = [(0usize, 0usize); 2];
    for (i, &cause) in model.roots.iter().enumerate() {
        let side = &mut stats[usize::from(!upper(i))];
        let n = model.cause_count(&model.causes[cause].causes);
        side.0 += n;
        side.1 = side.1.max(n);
    }
    let total = (stats[0].0 + stats[1].0) as f64;
    let share = |n: usize| {
        if total > 0.0 {
            jsnum::max(m::SIDE_MIN, m::SIDE_POOL * (n as f64 / total))
        } else {
            m::SPINE_BASE
        }
    };
    let slot = m::SLOT_FACTOR * font_size;
    (
        jsnum::max(share(stats[0].0), stats[0].1 as f64 * slot),
        jsnum::max(share(stats[1].0), stats[1].1 as f64 * slot),
    )
}

/// The head at `(0, spineY)` and its label (v12 `drawHead`).
fn place_head(text: LabelBox, spine_y: f64) -> Head {
    let width = jsnum::max(m::HEAD_MIN_WIDTH, text.width + m::HEAD_PAD_X);
    let height = jsnum::max(
        m::HEAD_MIN_HEIGHT,
        text.height * m::HEAD_LINES + m::HEAD_PAD_Y,
    );
    Head {
        top: Point {
            x: 0.0,
            y: spine_y - height / 2.0,
        },
        bottom: Point {
            x: 0.0,
            y: spine_y + height / 2.0,
        },
        control: Point {
            x: width * m::HEAD_CONTROL,
            y: spine_y,
        },
        stroke: m::OUTLINE_STROKE,
        label: Placed {
            rect: Rect {
                x: (width - text.width) / 2.0 + m::HEAD_TEXT_NUDGE,
                y: spine_y - text.height / 2.0,
                width: text.width,
                height: text.height,
            },
            text,
        },
    }
}

/// A label of `kind` placed by its text point `anchor`, as v12's text attributes placed it.
fn place_label(text: LabelBox, kind: Kind, anchor: Point) -> Placed {
    let (width, height) = (text.width, text.height);
    // v12 moved a label's first line up by half its extra lines.
    let extra = jsnum::max(0.0, height - text.line_height) / 2.0;
    let mut x = anchor.x - width;
    let mut y = anchor.y - height / 2.0;
    match kind {
        Kind::Cause => x = anchor.x - width / 2.0,
        Kind::Up => y = anchor.y - extra - text.baseline,
        Kind::Down => y = anchor.y - extra,
        Kind::Align => {}
    }
    Placed {
        rect: Rect {
            x,
            y,
            width,
            height,
        },
        text,
    }
}

/// v12's arrow marker as a triangle: its tip at the bone's start, `arrowSize × stroke` long and
/// wide.
fn arrow_of(s: &Segment, stroke: f64) -> Arrow {
    let tip = Point { x: s.x1, y: s.y1 };
    let len = hypot(s.x2 - s.x1, s.y2 - s.y1);
    if len == 0.0 {
        return Arrow {
            tip,
            left: tip,
            right: tip,
        };
    }
    let size = m::ARROW_SIZE * stroke;
    let ux = (s.x2 - s.x1) / len;
    let uy = (s.y2 - s.y1) / len;
    let base = Point {
        x: tip.x + ux * size,
        y: tip.y + uy * size,
    };
    let px = (-uy * size) / 2.0;
    let py = (ux * size) / 2.0;
    Arrow {
        tip,
        left: Point {
            x: base.x + px,
            y: base.y + py,
        },
        right: Point {
            x: base.x - px,
            y: base.y - py,
        },
    }
}

fn bone(seg: Segment, stroke: f64) -> Bone {
    Bone {
        seg,
        stroke,
        arrow: arrow_of(&seg, stroke),
    }
}

/// A top-level cause's bone and boxed label, before its sub-causes.
struct Member {
    cause: usize,
    up: bool,
    seg: Segment,
    dy: f64,
    label: Placed,
    boxed: Rect,
}

impl Member {
    /// Moved `dx` in x.
    fn shifted(mut self, dx: f64) -> Self {
        if dx == 0.0 {
            return self;
        }
        self.seg.x1 += dx;
        self.seg.x2 += dx;
        self.label.rect.x += dx;
        self.boxed.x += dx;
        self
    }
}

/// A cause's bone from `start` and its boxed label; the bone is long enough that the box
/// clears the spine.
fn cause_bone(
    env: &Env<'_>,
    model: &IshikawaModel,
    cause: usize,
    up: bool,
    length: f64,
    text: LabelBox,
    start: Point,
) -> Member {
    let dir = sign(up);
    let has_causes = !model.causes[cause].causes.is_empty();
    let v12_len = length * if has_causes { 1.0 } else { m::LEAF_FACTOR };
    let clear = (text.height / 2.0 + m::BOX_PAD_Y - m::LABEL_OFFSET) / env.sin;
    let line_len = jsnum::max(v12_len, clear);
    let dy = env.sin * line_len * dir;
    let seg = Segment {
        x1: start.x,
        y1: start.y,
        x2: start.x - env.cos * line_len,
        y2: start.y + dy,
    };
    let label = place_label(
        text,
        Kind::Cause,
        Point {
            x: seg.x2,
            y: seg.y2 + m::LABEL_OFFSET * dir,
        },
    );
    let boxed = Rect {
        x: label.rect.x - m::BOX_PAD_X,
        y: label.rect.y - m::BOX_PAD_Y,
        width: label.rect.width + 2.0 * m::BOX_PAD_X,
        height: label.rect.height + 2.0 * m::BOX_PAD_Y,
    };
    Member {
        cause,
        up,
        seg,
        dy,
        label,
        boxed,
    }
}

/// How far the pair's cause boxes reach over the head's back on the head's rows; 0 when they
/// clear it.
fn over_head(members: &[Member], head: &Head) -> f64 {
    let mut over = 0.0;
    for Member { boxed, .. } in members {
        if boxed.y < head.bottom.y && boxed.y + boxed.height > head.top.y {
            // The head's x is 0.
            over = jsnum::max(over, boxed.x + boxed.width - 0.0);
        }
    }
    over
}

/// One descendant of a cause, as v12 `flattenTree` lists it.
struct Entry {
    cause: usize,
    depth: usize,
    /// The entry it hangs from; none for the cause itself.
    parent: Option<usize>,
}

/// v12 `flattenTree`: one entry per descendant (depth from 2), each sibling list reversed on
/// the upper side, and each entry's slot along the cause's bone: even depths pre-order, odd
/// depths post-order.
fn flatten(model: &IshikawaModel, cause: usize, up: bool) -> (Vec<Entry>, Vec<usize>) {
    struct List {
        nodes: Vec<usize>,
        at: usize,
        owner: Option<usize>,
        depth: usize,
    }
    let ordered = |nodes: &[usize]| -> Vec<usize> {
        if up {
            nodes.iter().rev().copied().collect()
        } else {
            nodes.to_vec()
        }
    };
    let mut entries: Vec<Entry> = Vec::new();
    let mut slots: Vec<usize> = Vec::new();
    let mut next = 0;
    let mut stack = vec![List {
        nodes: ordered(&model.causes[cause].causes),
        at: 0,
        owner: None,
        depth: 2,
    }];
    while let Some(list) = stack.last_mut() {
        let Some(&child) = list.nodes.get(list.at) else {
            let list = stack.pop().unwrap_or_else(|| unreachable!());
            // The owner is at the depth above: odd when this list is even.
            if horizontal(list.depth)
                && let Some(owner) = list.owner
            {
                slots[owner] = next;
                next += 1;
            }
            continue;
        };
        list.at += 1;
        let depth = list.depth;
        let index = entries.len();
        entries.push(Entry {
            cause: child,
            depth,
            parent: list.owner,
        });
        slots.push(0);
        let flat = horizontal(depth);
        if flat {
            slots[index] = next;
            next += 1;
        }
        let kids = &model.causes[child].causes;
        if !kids.is_empty() {
            stack.push(List {
                nodes: ordered(kids),
                at: 0,
                owner: Some(index),
                depth: depth + 1,
            });
        } else if !flat {
            slots[index] = next;
            next += 1;
        }
    }
    (entries, slots)
}

/// A bone sub-causes hang from, and how many of its diagonal children are placed.
#[derive(Clone, Copy)]
struct Parent {
    seg: Segment,
    child_count: usize,
    placed: usize,
}

/// A cause's bone, its boxed label, and its sub-causes (v12 `drawBranch`).
fn place_cause(env: &Env<'_>, model: &IshikawaModel, member: Member, wrap: f64) -> CauseLayout {
    let Member {
        cause,
        up,
        seg,
        dy,
        label,
        boxed,
    } = member;
    let dir = sign(up);
    let (entries, slots) = flatten(model, cause, up);
    let n = entries.len() as f64;
    let slot_y = |slot: usize| seg.y1 + dy * ((slot as f64 + 1.0) / (n + 1.0));
    let mut cause_parent = Parent {
        seg,
        child_count: model.causes[cause].causes.len(),
        placed: 0,
    };
    let mut parents: Vec<Option<Parent>> = vec![None; entries.len()];
    let odd_kind = if up { Kind::Up } else { Kind::Down };
    let mut sub_causes = Vec::with_capacity(entries.len());
    for (i, entry) in entries.iter().enumerate() {
        let y = slot_y(slots[i]);
        let parent: &mut Parent = match entry.parent {
            None => &mut cause_parent,
            Some(p) => match parents[p].as_mut() {
                Some(p) => p,
                None => unreachable!("a parent entry with causes is registered"),
            },
        };
        let from = parent.seg;
        let child_count = model.causes[entry.cause].causes.len();
        let (sub, kind) = if horizontal(entry.depth) {
            // On the parent's diagonal at the slot's y, reaching left.
            let reach_y = from.y2 - from.y1;
            let x0 = lerp(
                from.x1,
                from.x2,
                if reach_y != 0.0 {
                    (y - from.y1) / reach_y
                } else {
                    0.5
                },
            );
            let len = if child_count > 0 {
                m::BONE_BASE + child_count as f64 * m::BONE_PER_CHILD
            } else {
                m::BONE_STUB
            };
            (
                Segment {
                    x1: x0,
                    y1: y,
                    x2: x0 - len,
                    y2: y,
                },
                Kind::Align,
            )
        } else {
            // From evenly spaced points on the parent's horizontal, parallel to the cause's
            // bone.
            let nth = parent.placed;
            parent.placed += 1;
            let x0 = lerp(
                from.x1,
                from.x2,
                (parent.child_count - nth) as f64 / (parent.child_count as f64 + 1.0),
            );
            (
                Segment {
                    x1: x0,
                    y1: from.y1,
                    x2: x0 - env.cos * ((y - from.y1) / (env.sin * dir)),
                    y2: y,
                },
                odd_kind,
            )
        };
        if child_count > 0 {
            parents[i] = Some(Parent {
                seg: sub,
                child_count,
                placed: 0,
            });
        }
        let text = env.measure(&model.causes[entry.cause].text, &env.label, wrap);
        sub_causes.push(SubCause {
            cause: entry.cause,
            kind,
            bone: bone(sub, m::SUB_BONE_STROKE),
            label: place_label(text, kind, Point { x: sub.x2, y }),
        });
    }
    CauseLayout {
        cause,
        bone: bone(seg, m::BONE_STROKE),
        label,
        boxed,
        box_stroke: m::OUTLINE_STROKE,
        sub_causes,
    }
}

/// Every box drawn, strokes included: the bounds are their union.
fn drawn_boxes(spine: &Line, head: &Head, pairs: &[Pair]) -> Vec<Rect> {
    let mut out = vec![grown(segment_box(&spine.seg), spine.stroke / 2.0)];
    out.push(grown(
        quad_box(head.bottom, head.control, head.top),
        head.stroke / 2.0,
    ));
    out.push(head.label.rect);
    let bone_boxes = |b: &Bone, out: &mut Vec<Rect>| {
        out.push(grown(segment_box(&b.seg), b.stroke / 2.0));
        out.push(points_box(&[b.arrow.tip, b.arrow.left, b.arrow.right]));
    };
    for pair in pairs {
        for c in &pair.causes {
            bone_boxes(&c.bone, &mut out);
            out.push(grown(c.boxed, c.box_stroke / 2.0));
            out.push(c.label.rect);
            for s in &c.sub_causes {
                bone_boxes(&s.bone, &mut out);
                out.push(s.label.rect);
            }
        }
    }
    out
}
