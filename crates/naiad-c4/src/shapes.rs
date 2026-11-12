// Ported from @mermaid-js/diagram-c4 13.0.0-alpha.1, `src/layout/shapes.ts`,
// `src/layout/metrics.ts` and `src/layout/path.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// The outlines and path are based on Pele's `src/diagrams/c4/route.ts`
// (https://github.com/obsidianmd/pele), Copyright (c) 2026 kepano. MIT License.

//! The five C4 shapes as the layout sees them: which one an element is drawn as, its size
//! around its text, and its outline as a union of rectangles and ellipses, which the router
//! clips relations to. Also the layout's metrics and a relation's path.

use crate::model::{Bag, kind_parts};

/// The layout's px metrics.
pub mod m {
    pub const SECTION_GAP: f64 = 3.0;
    pub const MIN_WRAP_WIDTH: f64 = 32.0;
    pub const TYPE_SCALE: f64 = 0.75;
    pub const DESCR_SCALE: f64 = 0.82;
    pub const BOUNDARY_LABEL_TOP: f64 = 8.0;
    pub const BOUNDARY_TYPE_GAP: f64 = 5.0;
    pub const BOUNDARY_DESCR_GAP: f64 = 20.0;
    pub const BOUNDARY_LABEL_GROW: f64 = 2.0;
    pub const BOUNDARY_DESCR_SHRINK: f64 = 2.0;
    pub const MIN_FONT_SIZE: f64 = 1.0;
    pub const BOUNDARY_HEAD_PAD_X: f64 = 16.0;
    pub const BOUNDARY_RADIUS: f64 = 2.5;
    pub const TITLE_ROW: f64 = 60.0;
    pub const TITLE_FONT_SIZE: f64 = 16.0;
    pub const SHAPE_RADIUS: f64 = 12.0;
    pub const PERSON_HEAD: f64 = 26.0;
    pub const PERSON_HEAD_RADIUS: f64 = 13.0;
    pub const PERSON_HEAD_CENTRE: f64 = 14.0;
    pub const FRAME_INSET: f64 = 8.0;
    pub const CAP_MAX: f64 = 12.0;
    pub const CAP_MIN: f64 = 6.0;
    pub const CAP_DIVISOR: f64 = 14.0;
    pub const QUEUE_DIVISOR: f64 = 4.0;
    pub const LOOP: f64 = 28.0;
    pub const LOOP_LABEL_GAP: f64 = 4.0;
    pub const LOOP_ROOM: f64 = 64.0;
    pub const LOOP_SPREAD: f64 = 10.0;
    pub const LOOP_SPREAD_INSET: f64 = 4.0;
    pub const LANE: f64 = 20.0;
    pub const LANE_STEP: f64 = 7.0;
    pub const CORNER: f64 = 8.0;
    pub const LEAN: f64 = 30.0;
    pub const NARROW: f64 = 88.0;
    pub const WIDE: f64 = 160.0;
    pub const LABEL_PAD: f64 = 8.0;
    pub const NEAR: f64 = 6.0;
    pub const FRAME_NEAR: f64 = 3.0;
    pub const PORT_STEP: f64 = 12.0;
    pub const PORT_INSET: f64 = 8.0;
    pub const PAIR_SHIFT: f64 = 7.0;
    pub const LABEL_EDGE: f64 = 8.0;
    pub const ARROW: f64 = 10.0;
    pub const MAX_OFFSET: f64 = 2000.0;
    pub const SLIDE: [f64; 7] = [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8];
    pub const BESIDE_GAP: f64 = 2.0;
    pub const LEAN_SLACK: f64 = 14.0;
    pub const BESIDE_STEPS: usize = 8;
    pub const LINE_COVER: f64 = 0.5;
    pub const BESIDE_STEP_COST: f64 = 0.5;
    pub const CARE_BUDGET: f64 = 2_000_000.0;
    pub const LANE_TRIES: usize = 4;
    pub const PORT_CANDIDATES: usize = 4;
    pub const PORT_TRIES: usize = 9;
    pub const ACROSS_TRIES: usize = 9;
    pub const LANE_SPLIT: f64 = 4.0;
    pub const ELBOW_CROSSING_COST: f64 = 1e6;
    pub const DETOUR_CROSSING_COST: f64 = 8.0;
}

/// A shape an element is drawn as, or a boundary's frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// A person: a rounded box under a round head.
    Person,
    /// A rounded box.
    Rounded,
    /// A cylinder (database).
    Cyl,
    /// A horizontal cylinder (queue).
    HCyl,
    /// A box with frame lines (component).
    FrRect,
    /// A boundary's frame.
    Frame,
}

impl Form {
    /// Upstream's name for it.
    pub fn name(self) -> &'static str {
        match self {
            Form::Person => "person",
            Form::Rounded => "rounded",
            Form::Cyl => "cyl",
            Form::HCyl => "h-cyl",
            Form::FrRect => "fr-rect",
            Form::Frame => "frame",
        }
    }
}

/// A box with its outline's form.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outline {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub form: Form,
}

/// A rectangle by its sides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sides {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// The sides of a box.
pub fn sides_of(r: &Outline) -> Sides {
    Sides {
        x0: r.x,
        y0: r.y,
        x1: r.x + r.width,
        y1: r.y + r.height,
    }
}

/// v12's `SHAPE_KEYWORDS`: `$shape`, `$sprite` and `$tags` words, any case.
fn keyword(value: Option<&str>) -> Option<Form> {
    Some(match value?.to_lowercase().as_str() {
        "person" => Form::Person,
        "box" | "rounded" => Form::Rounded,
        "cylinder" | "database" | "db" => Form::Cyl,
        "queue" | "pipe" => Form::HCyl,
        "component" => Form::FrRect,
        _ => return None,
    })
}

/// v12 `resolveNodeShape`: `$shape`, else `$sprite`, else a `$tags` word, else the kind.
pub fn shape_of(element: &Bag) -> Form {
    if let Some(f) = keyword(element.field("shape")).or_else(|| keyword(element.field("sprite"))) {
        return f;
    }
    if let Some(tags) = element.field("tags") {
        for tag in tags.split(',') {
            if let Some(f) = keyword(Some(naiad_core::preprocess::js_trim(tag))) {
                return f;
            }
        }
    }
    let (family, store) = kind_parts(&element.kind);
    if family == "person" {
        return Form::Person;
    }
    match store {
        Some("db") => Form::Cyl,
        Some("queue") => Form::HCyl,
        _ => Form::Rounded,
    }
}

/// The cylinder's cap radius for a width.
pub fn cap_ry(w: f64) -> f64 {
    m::CAP_MAX.min(m::CAP_MIN.max(w / m::CAP_DIVISOR))
}

/// The queue's cap radius for a height.
pub fn queue_rx(h: f64) -> f64 {
    m::CAP_MAX.min(h / m::QUEUE_DIVISOR)
}

/// Padding totals across and down.
#[derive(Debug, Clone, Copy)]
pub struct Pad2 {
    pub x: f64,
    pub y: f64,
}

/// The shapes' padding.
#[derive(Debug, Clone, Copy)]
pub struct Room {
    pub pad: f64,
    pub least: f64,
    pub cylinder: Pad2,
    pub queue: Pad2,
    pub subroutine: Pad2,
}

/// A shape's size around its text, and its text's offset from the centre.
pub struct Size {
    pub w: f64,
    pub h: f64,
    pub dx: f64,
    pub dy: f64,
}

/// The size of `shape` around `tw` × `th` of text.
pub fn shape_size(shape: Form, tw: f64, th: f64, room: &Room) -> Size {
    let w = room.least.max(tw + 2.0 * room.pad);
    let h = th + 2.0 * room.pad;
    match shape {
        Form::Person => Size {
            w,
            h: h + m::PERSON_HEAD,
            dx: 0.0,
            dy: m::PERSON_HEAD / 2.0,
        },
        Form::Cyl => {
            let cw = room.least.max(tw + room.cylinder.x);
            let ry = cap_ry(cw);
            Size {
                w: cw,
                h: th + room.cylinder.y + 3.0 * ry,
                dx: 0.0,
                dy: ry / 2.0,
            }
        }
        Form::HCyl => {
            let qh = th + room.queue.y;
            let rx = queue_rx(qh);
            Size {
                w: room.least.max(tw + room.queue.x + 2.0 * rx),
                h: qh,
                dx: -rx / 2.0,
                dy: 0.0,
            }
        }
        Form::FrRect => Size {
            w: room
                .least
                .max(tw + room.subroutine.x + 2.0 * m::FRAME_INSET),
            h: th + room.subroutine.y,
            dx: 0.0,
            dy: 0.0,
        },
        Form::Rounded | Form::Frame => Size {
            w,
            h,
            dx: 0.0,
            dy: 0.0,
        },
    }
}

/// One piece of an outline.
#[derive(Debug, Clone, Copy)]
enum Piece {
    Rect(Sides),
    Ellipse { cx: f64, cy: f64, rx: f64, ry: f64 },
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Piece {
    Piece::Rect(Sides { x0, y0, x1, y1 })
}

fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Piece {
    Piece::Ellipse { cx, cy, rx, ry }
}

/// A rounded rectangle: two rectangles across and down, and a circle in each corner.
fn rounded_pieces(x: f64, y: f64, w: f64, h: f64, radius: f64, out: &mut Vec<Piece>) {
    let r = radius.min(w / 2.0).min(h / 2.0);
    // `Math.min` with NaN is NaN.
    let r = if w.is_nan() || h.is_nan() {
        f64::NAN
    } else {
        r
    };
    if r.is_nan() || r <= 0.0 {
        out.push(rect(x, y, x + w, y + h));
        return;
    }
    out.extend([
        rect(x + r, y, x + w - r, y + h),
        rect(x, y + r, x + w, y + h - r),
        ellipse(x + r, y + r, r, r),
        ellipse(x + w - r, y + r, r, r),
        ellipse(x + r, y + h - r, r, r),
        ellipse(x + w - r, y + h - r, r, r),
    ]);
}

/// The pieces of `b`'s outline.
fn pieces_of(b: &Outline) -> Vec<Piece> {
    let (x, y, w, h) = (b.x, b.y, b.width, b.height);
    let mut out = Vec::with_capacity(7);
    match b.form {
        Form::Person => {
            rounded_pieces(
                x,
                y + m::PERSON_HEAD,
                w,
                h - m::PERSON_HEAD,
                m::SHAPE_RADIUS,
                &mut out,
            );
            out.push(ellipse(
                x + w / 2.0,
                y + m::PERSON_HEAD_CENTRE,
                m::PERSON_HEAD_RADIUS,
                m::PERSON_HEAD_RADIUS,
            ));
        }
        Form::Cyl => {
            let ry = cap_ry(w);
            out.extend([
                rect(x, y + ry, x + w, y + h - ry),
                ellipse(x + w / 2.0, y + ry, w / 2.0, ry),
                ellipse(x + w / 2.0, y + h - ry, w / 2.0, ry),
            ]);
        }
        Form::HCyl => {
            let rx = queue_rx(h);
            out.extend([
                rect(x + rx, y, x + w - rx, y + h),
                ellipse(x + rx, y + h / 2.0, rx, h / 2.0),
                ellipse(x + w - rx, y + h / 2.0, rx, h / 2.0),
            ]);
        }
        Form::Frame => rounded_pieces(x, y, w, h, m::BOUNDARY_RADIUS, &mut out),
        Form::FrRect => out.push(rect(x, y, x + w, y + h)),
        Form::Rounded => rounded_pieces(x, y, w, h, m::SHAPE_RADIUS, &mut out),
    }
    out
}

/// How far along the segment from `p` by `d` it first meets the rectangle; infinite when it
/// misses.
pub fn hit_rect(s: &Sides, p: (f64, f64), d: (f64, f64)) -> f64 {
    let (px, py) = p;
    let (dx, dy) = d;
    let mut enter: f64 = 0.0;
    let mut leave: f64 = 1.0;
    if dx == 0.0 {
        if px < s.x0 || px > s.x1 {
            return f64::INFINITY;
        }
    } else {
        let a = (s.x0 - px) / dx;
        let b = (s.x1 - px) / dx;
        enter = js_max(enter, js_min(a, b));
        leave = js_min(leave, js_max(a, b));
    }
    if dy == 0.0 {
        if py < s.y0 || py > s.y1 {
            return f64::INFINITY;
        }
    } else {
        let a = (s.y0 - py) / dy;
        let b = (s.y1 - py) / dy;
        enter = js_max(enter, js_min(a, b));
        leave = js_min(leave, js_max(a, b));
    }
    if enter <= leave { enter } else { f64::INFINITY }
}

/// JavaScript `Math.min` of two numbers (NaN wins).
pub fn js_min(a: f64, b: f64) -> f64 {
    naiad_core::jsnum::min(a, b)
}

/// JavaScript `Math.max` of two numbers (NaN wins).
pub fn js_max(a: f64, b: f64) -> f64 {
    naiad_core::jsnum::max(a, b)
}

fn hit_ellipse(cx: f64, cy: f64, rx: f64, ry: f64, p: (f64, f64), d: (f64, f64)) -> f64 {
    let ux = d.0 / rx;
    let uy = d.1 / ry;
    let vx = (p.0 - cx) / rx;
    let vy = (p.1 - cy) / ry;
    let a = ux * ux + uy * uy;
    let b = 2.0 * (ux * vx + uy * vy);
    let c = vx * vx + vy * vy - 1.0;
    let disc = b * b - 4.0 * a * c;
    if a == 0.0 || disc < 0.0 {
        return f64::INFINITY;
    }
    let t = (-b - disc.sqrt()) / (2.0 * a);
    if (0.0..=1.0).contains(&t) {
        return t;
    }
    if c <= 0.0 { 0.0 } else { f64::INFINITY }
}

/// Where the segment from `p` to `q`, from outside, first meets `b`'s outline, as a fraction
/// of it.
pub fn hit(b: &Outline, p: (f64, f64), q: (f64, f64)) -> f64 {
    let d = (q.0 - p.0, q.1 - p.1);
    let mut t = f64::INFINITY;
    for piece in pieces_of(b) {
        let at = match piece {
            Piece::Rect(s) => hit_rect(&s, p, d),
            Piece::Ellipse { cx, cy, rx, ry } => hit_ellipse(cx, cy, rx, ry, p, d),
        };
        if at < t {
            t = at;
        }
    }
    t
}

/// A point.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// One command of a relation's path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cmd {
    M(f64, f64),
    L(f64, f64),
    Q(f64, f64, f64, f64),
    C(f64, f64, f64, f64, f64, f64),
}

/// An end of a relation: where it is and the way its arrowhead points.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct End {
    pub x: f64,
    pub y: f64,
    pub dx: f64,
    pub dy: f64,
}

/// A relation's path: a line; upright and level stretches with corners rounded to at most
/// `corner`; or a self-loop's cubic. The trims stop the line short of its ends.
pub fn relation_path(
    points: &[Point],
    controls: Option<&[Point; 2]>,
    is_loop: bool,
    start: End,
    end: End,
    start_trim: f64,
    end_trim: f64,
) -> Vec<Cmd> {
    let first = points[0];
    let last = points[points.len() - 1];
    let from = (
        first.x - start.dx * start_trim,
        first.y - start.dy * start_trim,
    );
    let to = (last.x - end.dx * end_trim, last.y - end.dy * end_trim);
    if is_loop && let Some([c1, c2]) = controls {
        return vec![
            Cmd::M(from.0, from.1),
            Cmd::C(c1.x, c1.y, c2.x, c2.y, to.0, to.1),
        ];
    }
    let mut out = vec![Cmd::M(from.0, from.1)];
    for i in 1..points.len().saturating_sub(1) {
        let prev = points[i - 1];
        let at = points[i];
        let next = points[i + 1];
        let ix = sign(at.x - prev.x);
        let iy = sign(at.y - prev.y);
        let ox = sign(next.x - at.x);
        let oy = sign(next.y - at.y);
        let r = js_min(
            js_min(m::CORNER, (at.x - prev.x + at.y - prev.y).abs() / 2.0),
            (next.x - at.x + next.y - at.y).abs() / 2.0,
        );
        out.push(Cmd::L(at.x - ix * r, at.y - iy * r));
        out.push(Cmd::Q(at.x, at.y, at.x + ox * r, at.y + oy * r));
    }
    out.push(Cmd::L(to.0, to.1));
    out
}

/// JavaScript `Math.sign`.
pub fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}
