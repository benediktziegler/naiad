// Ported from @mermaid-js/diagram-c4 13.0.0, `src/layout/shapes.ts`,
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
    /// Text output: the room across a relation label's text (one cell).
    pub const TEXT_LABEL_PAD: f64 = 8.0;
    /// How far a tag keeps from a shape (SVG output).
    pub const TAG_CLEAR: f64 = 6.0;
    /// D679: a pixel more than a tag needs at each end of its line.
    pub const TAG_SLACK: f64 = 1.0;
    /// D679: how far a tag's middle may lie off its own line and still sit on it.
    pub const ON_LINE_TOLERANCE: f64 = 1e-6;
    pub const NEAR: f64 = 6.0;
    pub const FRAME_NEAR: f64 = 3.0;
    pub const PORT_STEP: f64 = 12.0;
    pub const PORT_INSET: f64 = 8.0;
    pub const PAIR_SHIFT: f64 = 7.0;
    pub const LABEL_EDGE: f64 = 8.0;
    pub const ARROW: f64 = 10.0;
    pub const MAX_OFFSET: f64 = 2000.0;
    pub const SLIDE: [f64; 7] = [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8];
    /// The same, half as far apart, for a label the steps of `SLIDE` found no clear spot for.
    pub const FINE_SLIDE: [f64; 13] = [
        0.5, 0.45, 0.55, 0.4, 0.6, 0.35, 0.65, 0.3, 0.7, 0.25, 0.75, 0.2, 0.8,
    ];
    pub const BESIDE_GAP: f64 = 2.0;
    pub const LEAN_SLACK: f64 = 14.0;
    pub const BESIDE_STEPS: usize = 8;
    pub const LINE_COVER: f64 = 0.5;
    pub const BESIDE_STEP_COST: f64 = 0.5;
    /// Steps beside the line per label depth in the finer search.
    pub const FINE_SPLIT: f64 = 2.0;
    /// The same for a tag (SVG output).
    pub const TAG_SPLIT: f64 = 4.0;
    pub const CARE_BUDGET: f64 = 2_000_000.0;
    pub const LANE_TRIES: usize = 4;
    pub const PORT_CANDIDATES: usize = 4;
    pub const PORT_TRIES: usize = 9;
    pub const ACROSS_TRIES: usize = 9;
    pub const LANE_SPLIT: f64 = 4.0;
    pub const ELBOW_CROSSING_COST: f64 = 1e6;
    pub const DETOUR_CROSSING_COST: f64 = 8.0;
    /// What a bend costs a path through the channels between shapes, against its length.
    pub const CHANNEL_BEND: f64 = 100.0;
    /// What crossing a line already routed costs that path.
    pub const CHANNEL_CROSSING: f64 = 50.0;
}

/// A shape an element is drawn as, or a boundary's frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// A person: a body under a round head, drawn as the shared figure.
    Person,
    /// A person as a box with a head row (the text output's cell layout).
    PersonBox,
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
    /// A boundary's header box: a plain box the lines keep off where they can (tags only).
    Header,
}

impl Form {
    /// Upstream's name for it.
    pub fn name(self) -> &'static str {
        match self {
            Form::Person => "person",
            Form::PersonBox => "person-box",
            Form::Rounded => "rounded",
            Form::Cyl => "cyl",
            Form::HCyl => "h-cyl",
            Form::FrRect => "fr-rect",
            Form::Frame => "frame",
            Form::Header => "header",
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

use naiad_core::shared::shapes::kit::{Xy, cylinder_size, person_head, person_neck, person_size};
pub use naiad_core::shared::shapes::kit::{cap_ry, queue_rx};

/// A person's head: its centre and radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Head {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
}

/// A person's body.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The person's head and body in `b`. As a figure (the SVG): the shared person figure's head,
/// its radius from the width, at the top and overlapping the body. As a box (`figure` false,
/// the text output's cell layout): a head of radius 13 in a 26 px row.
pub fn person_parts(x: f64, y: f64, w: f64, h: f64, figure: bool) -> (Head, Body) {
    if !figure {
        return (
            Head {
                cx: x + w / 2.0,
                cy: y + m::PERSON_HEAD_CENTRE,
                r: m::PERSON_HEAD_RADIUS,
            },
            Body {
                x,
                y: y + m::PERSON_HEAD,
                width: w,
                height: h - m::PERSON_HEAD,
            },
        );
    }
    let r = person_head(w);
    let top = person_neck(r);
    (
        Head {
            cx: x + w / 2.0,
            cy: y + r,
            r,
        },
        Body {
            x,
            y: y + top,
            width: w,
            height: h - top,
        },
    )
}

/// What of a shape a relation label must not cover, as (x, y, width, height): its box, or for a
/// person drawn as a figure its head's square and its body, so that a label may sit in the
/// empty corners beside the head.
pub fn label_blockers(b: &Outline) -> Vec<(f64, f64, f64, f64)> {
    if b.form != Form::Person {
        return vec![(b.x, b.y, b.width, b.height)];
    }
    let (head, body) = person_parts(b.x, b.y, b.width, b.height, true);
    vec![
        (
            head.cx - head.r,
            head.cy - head.r,
            2.0 * head.r,
            2.0 * head.r,
        ),
        (body.x, body.y, body.width, body.height),
    ]
}

/// The part of a shape relations leave and reach from the side (D679): a person drawn as a
/// figure offers its body, so that a line beside it ends on the body, not the head; any other
/// shape (and a person on the cell profile, a box) offers its whole box. Ends are still clipped
/// to the real outline.
pub fn port_box(b: &Outline) -> Outline {
    if b.form != Form::Person {
        return *b;
    }
    let (_, body) = person_parts(b.x, b.y, b.width, b.height, true);
    Outline {
        x: body.x,
        y: body.y,
        width: body.width,
        height: body.height,
        form: Form::Rounded,
    }
}

/// How far below a shape's top the middle of its [`port_box`] lies, for a shape `h` high and
/// `w` wide drawn as `form`: the line a row of shapes holding a person lines up on (D679).
pub fn port_middle(form: Form, w: f64, h: f64) -> f64 {
    let port = port_box(&Outline {
        x: 0.0,
        y: 0.0,
        width: w,
        height: h,
        form,
    });
    port.y + port.height / 2.0
}

/// The outline form of an element drawn as `shape`: on the cell profile (`cell`) a person is
/// sized as a box with a head row, so its outline is `person-box`.
pub fn outline_form(shape: Form, cell: bool) -> Form {
    if cell && shape == Form::Person {
        Form::PersonBox
    } else {
        shape
    }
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
    /// A person is drawn as the figure (the SVG), not as a box with a head row (text output).
    pub figure: bool,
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
        Form::Person | Form::PersonBox if !room.figure || shape == Form::PersonBox => Size {
            w,
            h: h + m::PERSON_HEAD,
            dx: 0.0,
            dy: m::PERSON_HEAD / 2.0,
        },
        Form::Person | Form::PersonBox => {
            // The text is centred on the part of the body the head does not cover.
            let (ph, dy) = person_size(w, h);
            Size {
                w,
                h: ph,
                dx: 0.0,
                dy,
            }
        }
        Form::Cyl => {
            let pad = Xy {
                x: room.cylinder.x,
                y: room.cylinder.y,
            };
            let c = cylinder_size(tw, th, pad, 0.0, room.least);
            Size {
                w: c.w,
                h: c.h,
                dx: 0.0,
                dy: c.dy,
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
        Form::Rounded | Form::Frame | Form::Header => Size {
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
        Form::Person | Form::PersonBox => {
            let (head, body) = person_parts(x, y, w, h, b.form == Form::Person);
            rounded_pieces(
                body.x,
                body.y,
                body.width,
                body.height,
                m::SHAPE_RADIUS,
                &mut out,
            );
            out.push(ellipse(head.cx, head.cy, head.r, head.r));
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
        Form::FrRect | Form::Header => out.push(rect(x, y, x + w, y + h)),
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

/// Where along one axis `at + s·d` lies between lo and hi: every s, none, or an interval of s.
fn axis_span(lo: f64, hi: f64, at: f64, d: f64) -> Option<(f64, f64)> {
    if d == 0.0 {
        return (at >= lo && at <= hi).then_some((f64::NEG_INFINITY, f64::INFINITY));
    }
    let u = (lo - at) / d;
    let v = (hi - at) / d;
    Some((js_min(u, v), js_max(u, v)))
}

/// The s for which `p + s·n` is inside `piece`, as an interval; none when the line misses it.
fn span_in(piece: &Piece, p: (f64, f64), n: (f64, f64)) -> Option<(f64, f64)> {
    match *piece {
        Piece::Rect(r) => {
            let x = axis_span(r.x0, r.x1, p.0, n.0)?;
            let y = axis_span(r.y0, r.y1, p.1, n.1)?;
            let lo = js_max(x.0, y.0);
            let hi = js_min(x.1, y.1);
            (lo <= hi).then_some((lo, hi))
        }
        Piece::Ellipse { cx, cy, rx, ry } => {
            let (ux, uy) = (n.0 / rx, n.1 / ry);
            let (vx, vy) = ((p.0 - cx) / rx, (p.1 - cy) / ry);
            let a = ux * ux + uy * uy;
            let b = 2.0 * (ux * vx + uy * vy);
            let disc = b * b - 4.0 * a * (vx * vx + vy * vy - 1.0);
            if a == 0.0 || disc < 0.0 || disc.is_nan() {
                return None;
            }
            Some((
                (-b - disc.sqrt()) / (2.0 * a),
                (-b + disc.sqrt()) / (2.0 * a),
            ))
        }
    }
}

/// How far up from 0 the intervals cover without a gap; 0 when none holds 0.
fn reach(spans: &[(f64, f64)]) -> f64 {
    let mut far = 0.0;
    let mut grown = true;
    while grown {
        grown = false;
        for &(lo, hi) in spans {
            if lo <= far && hi > far {
                far = hi;
                grown = true;
            }
        }
    }
    far
}

/// How far `p` can move along the unit vector `n` and stay inside `b`'s outline: against `n`,
/// then along it; 0 each way when `p` is not inside.
pub fn inside_along(b: &Outline, p: (f64, f64), n: (f64, f64)) -> (f64, f64) {
    let spans: Vec<(f64, f64)> = pieces_of(b)
        .iter()
        .filter_map(|q| span_in(q, p, n))
        .collect();
    let back: Vec<(f64, f64)> = spans.iter().map(|&(lo, hi)| (-hi, -lo)).collect();
    (reach(&back), reach(&spans))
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
