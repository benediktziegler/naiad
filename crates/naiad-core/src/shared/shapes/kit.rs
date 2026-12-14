// Ported from @mermaid-js/shared 13.0.0-beta.3, `src/shapes/kit.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The pieces the shapes are built from: the theme's paddings, sizers, insets and drawers.

use crate::svg::{Attrs, PathBuilder, SvgWriter, Value};
use crate::theme::Theme;

/// The smallest `hexagonSlant` drawn: a slant of 0 would put a hexagon's points at infinity.
const MIN_SLANT: f64 = 1.0;

/// Horizontal and vertical padding.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[allow(missing_docs)]
pub struct Xy {
    pub x: f64,
    pub y: f64,
}

/// The frame a shape is drawn round (the cloud's), when it differs from its box.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Frame {
    pub w: f64,
    pub h: f64,
}

/// The theme's paddings and radii for shapes.
#[derive(Debug, Clone, Copy, Default)]
#[allow(missing_docs)]
pub struct Pads {
    pub node: Xy,
    pub r: f64,
    pub pad: f64,
    pub stadium: Xy,
    pub hexagon: Xy,
    pub hexagon_slant: f64,
    pub subroutine: Xy,
    pub cylinder: Xy,
    pub lean: Xy,
    pub odd: Xy,
    pub ring_gap: f64,
    pub ring_pad: f64,
    pub circle_pad: f64,
    pub circle_min: f64,
    /// The radius of a diamond's rounded tips (`diamondRadius`); 0 draws them sharp.
    pub diamond_r: f64,
    /// The frame the shape's size gave, where it gave one.
    pub frame: Option<Frame>,
}

impl Pads {
    /// These pads with the frame a shape's size gave, where it gave one.
    pub fn framed(&self, frame: Option<Frame>) -> Pads {
        match frame {
            Some(_) => Pads { frame, ..*self },
            None => *self,
        }
    }
}

/// The theme's shape padding, over the diagram's own `padding`.
pub fn theme_pads(theme: &Theme, pad: f64) -> Pads {
    let pad_of = |name: &str| theme.padding(name, pad);
    let xy = |shape: &str| Xy {
        x: pad_of(&format!("{shape}PaddingX")),
        y: pad_of(&format!("{shape}PaddingY")),
    };
    Pads {
        node: xy("node"),
        r: theme.number("radius"),
        pad,
        stadium: xy("stadium"),
        hexagon: xy("hexagon"),
        hexagon_slant: crate::jsnum::max(theme.number("hexagonSlant"), MIN_SLANT),
        subroutine: xy("subroutine"),
        cylinder: xy("cylinder"),
        lean: xy("lean"),
        odd: xy("odd"),
        ring_gap: theme.number("doubleCircleGap"),
        ring_pad: pad_of("doubleCirclePadding"),
        circle_pad: pad_of("circlePadding"),
        circle_min: theme.number("circleMinDiameter"),
        diamond_r: theme.number("diamondRadius"),
        frame: None,
    }
}

/// A shape's box, the label's shift and, for the cloud, the frame it is drawn round.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    /// The width.
    pub w: f64,
    /// The height.
    pub h: f64,
    /// The label's shift down.
    pub dy: f64,
    /// The label's shift across.
    pub dx: f64,
    /// The frame the outline is drawn round.
    pub frame: Option<Frame>,
}

/// A size with the label shifted `dy` down.
pub const fn sz(w: f64, h: f64, dy: f64) -> Size {
    Size {
        w,
        h,
        dy,
        dx: 0.0,
        frame: None,
    }
}

/// Kept clear at each end of a flat side when edges spread along it.
pub const CORNER: f64 = 12.0;
/// A framed rectangle's two frame lines stand this far inside its sides.
pub const FRAME: f64 = 8.0;

/// No fill and no stroke.
pub fn none_paint() -> Attrs {
    Attrs::new()
        .with("fill", Value::from("none"))
        .with("stroke", Value::from("none"))
}

/// A flat side's span.
pub fn flat(w: f64, h: f64, s: bool) -> f64 {
    (if s { h } else { w }) - 2.0 * CORNER
}

/// A box with its top and bottom corners cut in by `cut`: ends spread along its slanted sides too.
pub fn flat_across(cut: f64, w: f64, h: f64, s: bool) -> f64 {
    (if s { h } else { w - 2.0 * cut }) - 2.0 * CORNER
}

/// Min and max coordinate along axis `u` (0 = x, 1 = y) across `polygons`.
fn axis_extent<'a>(polygons: impl IntoIterator<Item = &'a [f64]>, u: usize) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for c in polygons {
        let mut i = u;
        while i < c.len() {
            lo = lo.min(c[i]);
            hi = hi.max(c[i]);
            i += 2;
        }
    }
    (lo, hi)
}

/// How far a polygon's outline (`c`, flat coordinates) is inside its box on `side` at `t`: where
/// a line in from the side at `t` first meets it, `t` held within the polygon.
pub fn polygon_inset(c: &[f64], w: f64, h: f64, side: u8, t: f64) -> f64 {
    let (lo, hi) = axis_extent([c], usize::from(side & 1));
    polygon_hit(c, w, h, side, hi.min(lo.max(t)), true)
}

/// Where a line in from `side` at `t` first meets one closed polygon `c`, as a distance from
/// the box's side; infinite when the line misses it (`t` beyond its extent along the side).
/// `flat_side` includes edges running along `t` (`a == b`).
fn polygon_hit(c: &[f64], w: f64, h: f64, side: u8, t: f64, flat_side: bool) -> f64 {
    // `u` indexes the coordinate along the side, `u ^ 1` the one across it.
    let u = usize::from(side & 1);
    let far = if side == 1 || side == 2 { 1.0 } else { -1.0 };
    let mut best = f64::INFINITY;
    let mut i = 0;
    while i < c.len() {
        let j = (i + 2) % c.len();
        let (a, b) = (c[i + u], c[j + u]);
        if (a - t) * (b - t) > 0.0 || (a == b && !flat_side) {
            i += 2;
            continue;
        }
        let (av, bv) = (c[i + (u ^ 1)], c[j + (u ^ 1)]);
        let v = if a == b {
            far * (far * av).max(far * bv)
        } else {
            av + ((t - a) / (b - a)) * (bv - av)
        };
        best = best.min((if u == 1 { w } else { h }) / 2.0 - far * v);
        i += 2;
    }
    best
}

/// How far the drawn outline (`polygons`, as [`Shape::outline`](super::Shape::outline)) is
/// inside its box on `side` at `t`, for an end anywhere along the side: the nearest polygon the
/// line in from the side meets. Where it meets none (beyond the outline's ends along the side),
/// the nearest point of the outline's extent is taken, as [`polygon_inset`] holds `t` within
/// the polygon.
pub fn outline_inset(polygons: &[Vec<f64>], w: f64, h: f64, side: u8, t: f64) -> f64 {
    let (lo, hi) = axis_extent(polygons.iter().map(Vec::as_slice), usize::from(side & 1));
    // Just inside the extent, so a line along a flat end of the outline still meets its corner.
    let at = (hi - 1e-9).min((lo + 1e-9).max(t));
    polygons.iter().fold(f64::INFINITY, |best, c| {
        best.min(polygon_hit(c, w, h, side, at, false))
    })
}

/// An ellipse about (`cx`, `cy`) as a closed polygon of `n` corners, for an outline.
pub fn ellipse_polygon(cx: f64, cy: f64, rx: f64, ry: f64, n: usize) -> Vec<f64> {
    let mut out = Vec::with_capacity(2 * n);
    for i in 0..n {
        let a = (2.0 * std::f64::consts::PI * i as f64) / n as f64;
        out.push(cx + rx * crate::jsmath::cos(a));
        out.push(cy + ry * crate::jsmath::sin(a));
    }
    out
}

/// A rectangle with corners of radius `r`, as a closed polygon, for an outline.
pub fn rounded_rect_polygon(x: f64, y: f64, w: f64, h: f64, r: f64) -> Vec<f64> {
    use std::f64::consts::PI;
    let k = r.min(w / 2.0).min(h / 2.0);
    let corners = [
        (x + w - k, y + k, -PI / 2.0),
        (x + w - k, y + h - k, 0.0),
        (x + k, y + h - k, PI / 2.0),
        (x + k, y + k, PI),
    ];
    let mut out = Vec::with_capacity(72);
    for (cx, cy, a0) in corners {
        for i in 0..=8 {
            let a = a0 + (f64::from(i) * PI) / 16.0;
            out.push(cx + k * crate::jsmath::cos(a));
            out.push(cy + k * crate::jsmath::sin(a));
        }
    }
    out
}

/// A circle as wide as the box, about its centre: the outline of the round symbols.
pub fn circle_outline(w: f64, _h: f64, _p: &Pads) -> Vec<Vec<f64>> {
    vec![ellipse_polygon(0.0, 0.0, w / 2.0, w / 2.0, 64)]
}

/// The fraction of the way from `p` (about the node's centre, as a layout box's side) to the
/// centre at which the line first meets the outline `polygons` (flat coordinates about the
/// centre); 1 when it meets none (a shape that draws nothing: the end meets the centre).
pub fn toward_centre(p: (f64, f64), polygons: &[Vec<f64>]) -> f64 {
    let mut best: f64 = 1.0;
    for c in polygons {
        if c.len() < 2 {
            continue;
        }
        // Each side runs from corner `j` to the next one, `i`.
        let mut j = c.len() - 2;
        let mut i = 0;
        while i < c.len() {
            // p + s (-p) = a + u (b - a), for s and u in [0, 1].
            let (ex, ey) = (c[i] - c[j], c[i + 1] - c[j + 1]);
            let (ax, ay) = (c[j] - p.0, c[j + 1] - p.1);
            let den = ey * -p.0 + ex * p.1;
            if den != 0.0 {
                let s = (ax * ey - ay * ex) / den;
                let u = (ay * p.0 - ax * p.1) / den;
                if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&u) {
                    best = best.min(s);
                }
            }
            j = i;
            i += 2;
        }
    }
    best
}

/// How far an ellipse `depth` deep over a side `2 · half` long is in from the side at `t`.
pub fn bulge(t: f64, half: f64, depth: f64) -> f64 {
    let k = 1f64.min(t.abs() / half);
    depth * (1.0 - (1.0 - k * k).sqrt())
}

/// A round shape's inset.
pub fn round_inset(w: f64, h: f64, side: u8, t: f64) -> f64 {
    if side & 1 == 1 {
        bulge(t, h / 2.0, w / 2.0)
    } else {
        bulge(t, w / 2.0, h / 2.0)
    }
}

/// A round shape's span.
pub fn round_span(w: f64, h: f64, s: bool) -> f64 {
    (if s { h } else { w }) * 0.6
}

/// A cylinder's cap radius for its width.
pub fn cap_ry(w: f64) -> f64 {
    12f64.min(6f64.max(w / 14.0))
}

/// A horizontal cylinder's cap radius for its height.
pub fn queue_rx(h: f64) -> f64 {
    12f64.min(h / 4.0)
}

/// An upright cylinder's inset: its caps.
pub fn cap_inset(w: f64, _h: f64, side: u8, t: f64) -> f64 {
    if side & 1 == 1 {
        0.0
    } else {
        bulge(t, w / 2.0, cap_ry(w))
    }
}

/// The default box: the label with the node padding, at least 12 wide.
pub fn box_size(tw: f64, th: f64, p: &Pads) -> Size {
    sz(tw.max(12.0) + 2.0 * p.node.x, th + 2.0 * p.node.y, 0.0)
}

/// A box `ex` wider and `ey` taller than the label box, label shifted by `dy`.
pub fn grown(tw: f64, th: f64, p: &Pads, ex: f64, ey: f64, dy: f64, ex_h: f64) -> Size {
    let h = th + 2.0 * p.node.y + ey;
    sz(tw + 2.0 * p.node.x + ex + ex_h * h, h, dy)
}

/// A shape with its own total padding (v12's per-shape `labelPaddingX/Y`): `ex` wider and
/// `ex_h` × its height more for slanted sides. `each` applies the padding on each side instead.
pub fn padded(tw: f64, th: f64, pick: Xy, ex: f64, ex_h: f64, each: bool) -> Size {
    let k = if each { 2.0 } else { 1.0 };
    let h = th + k * pick.y;
    sz(tw + k * pick.x + ex + ex_h * h, h, 0.0)
}

/// v12 cylinder: the padding plus a cap height on top of the label, `extra` more for the lined
/// cylinder's second rim. It is at least `least` wide.
pub fn cylinder_size(tw: f64, th: f64, pad: Xy, extra: f64, least: f64) -> Size {
    let w = (tw + pad.x).max(least);
    let ry = cap_ry(w);
    sz(w, th + pad.y + 3.0 * ry + extra, ry / 2.0 + extra / 2.0)
}

fn n(v: f64) -> Value {
    Value::Num(v)
}

/// A rectangle as a `node` outline.
#[allow(clippy::too_many_arguments)]
pub fn draw_rect(w: &mut SvgWriter, x: f64, y: f64, ww: f64, hh: f64, rx: Option<f64>, a: &Attrs) {
    let attrs = Attrs::new()
        .with("x", n(x))
        .with("y", n(y))
        .with("width", n(ww))
        .with("height", n(hh))
        .with("rx", rx.map(Value::Num))
        .spread(a);
    w.outline("node", "rect", &attrs);
}

/// A `ww` × `hh` rectangle centred on the origin.
pub fn centred(w: &mut SvgWriter, ww: f64, hh: f64, a: &Attrs, rx: Option<f64>) {
    draw_rect(w, -ww / 2.0, -hh / 2.0, ww, hh, rx, a);
}

/// A polygon as a `node` outline.
pub fn poly(w: &mut SvgWriter, points: Vec<f64>, a: &Attrs) {
    let attrs = Attrs::new().with("points", Value::Points(points)).spread(a);
    w.outline("node", "polygon", &attrs);
}

/// Each corner of the closed polygon `points` as the three points of its rounding: where the
/// outline leaves the side before it, the corner itself, and where it joins the side after it.
/// The two are `r` from the corner along its sides, and never past a side's middle.
fn rounded_corners(points: &[f64], r: f64) -> Vec<[f64; 6]> {
    let n = points.len();
    let mut out = Vec::with_capacity(n / 2);
    for i in (0..n).step_by(2) {
        let (x, y) = (points[i], points[i + 1]);
        let mut corner = [x, y, 0.0, 0.0, 0.0, 0.0];
        for (slot, j) in [(2, (i + n - 2) % n), (4, (i + 2) % n)] {
            let (dx, dy) = (points[j] - x, points[j + 1] - y);
            let len = crate::jsnum::hypot(dx, dy);
            // A side of no length has no direction to round along: the corner stays where it is.
            let k = if len > 0.0 {
                (r.max(0.0) / len).min(0.5)
            } else {
                0.0
            };
            corner[slot] = x + dx * k;
            corner[slot + 1] = y + dy * k;
        }
        out.push([corner[2], corner[3], x, y, corner[4], corner[5]]);
    }
    out
}

/// The closed polygon `points` with every corner rounded by `r` (a theme's `diamondRadius`,
/// D909), as path data: each corner is a quadratic curve between the points `r` from it along
/// its two sides, with the corner as its control point.
pub fn rounded_poly_path(points: &[f64], r: f64) -> String {
    let mut b = PathBuilder::new();
    for (i, [sx, sy, cx, cy, ex, ey]) in rounded_corners(points, r).into_iter().enumerate() {
        b = if i == 0 {
            b.move_to(sx, sy)
        } else {
            b.line_to(sx, sy)
        };
        b = b.quad_to(cx, cy, ex, ey);
    }
    b.close().done()
}

/// The straight pieces [`rounded_polygon`] draws each rounded corner in.
pub const TIP_STEPS: usize = 4;

/// What [`rounded_poly_path`] draws as a closed polygon, each curve in `steps` straight pieces:
/// the outline edges end on.
pub fn rounded_polygon(points: &[f64], r: f64, steps: usize) -> Vec<f64> {
    let mut out = Vec::new();
    for [sx, sy, cx, cy, ex, ey] in rounded_corners(points, r) {
        for i in 0..=steps {
            let u = i as f64 / steps as f64;
            let (a, b, c) = ((1.0 - u) * (1.0 - u), 2.0 * u * (1.0 - u), u * u);
            out.push(a * sx + b * cx + c * ex);
            out.push(a * sy + b * cy + c * ey);
        }
    }
    out
}

/// A polygon as `role`, its corners rounded by `r`: the `polygon` element itself while `r` is
/// not above 0, so a theme without rounding draws what it always drew.
pub fn draw_poly(w: &mut SvgWriter, role: &'static str, points: Vec<f64>, r: f64, a: &Attrs) {
    if r > 0.0 {
        let attrs = Attrs::new()
            .with("d", Value::Str(rounded_poly_path(&points, r)))
            .spread(a);
        w.outline(role, "path", &attrs);
    } else {
        let attrs = Attrs::new().with("points", Value::Points(points)).spread(a);
        w.outline(role, "polygon", &attrs);
    }
}

/// A circle as an outline of `role`.
pub fn draw_circle(
    w: &mut SvgWriter,
    r: f64,
    a: &Attrs,
    role: &'static str,
    cx: Option<f64>,
    cy: Option<f64>,
) {
    let attrs = Attrs::new()
        .with("cx", cx.map(Value::Num))
        .with("cy", cy.map(Value::Num))
        .with("r", n(r))
        .spread(a);
    w.outline(role, "circle", &attrs);
}

/// A double circle's inner ring, of radius `r`.
pub fn ring(w: &mut SvgWriter, r: f64, line: &Attrs) {
    let a = line.clone().with("fill", Value::from("none"));
    draw_circle(w, r, &a, "divider", None, None);
}

/// A path as an outline of `role`, `{ d, ...a }`, with `fill: 'none'` last when `fill_none`.
pub fn path(w: &mut SvgWriter, role: &'static str, d: String, a: &Attrs, fill_none: bool) {
    let mut attrs = Attrs::new().with("d", Value::Str(d)).spread(a);
    if fill_none {
        attrs.set("fill", Value::from("none"));
    }
    w.outline(role, "path", &attrs);
}

/// Line segments [x0, y0, x1, y1, …] as one path's data, each pair of points a separate stroke.
pub fn segments(coords: &[f64]) -> String {
    let mut b = PathBuilder::new();
    let mut i = 0;
    while i + 3 < coords.len() {
        b = b
            .move_to(coords[i], coords[i + 1])
            .line_to(coords[i + 2], coords[i + 3]);
        i += 4;
    }
    b.done()
}

/// [`segments`] as one `divider`.
pub fn lines(w: &mut SvgWriter, coords: &[f64], a: &Attrs) {
    path(w, "divider", segments(coords), a, true);
}

/// A framed rectangle's two frame lines, [`FRAME`] inside each side of a `ww` × `hh` box.
pub fn frame_lines(w: &mut SvgWriter, ww: f64, hh: f64, line: &Attrs) {
    let x = ww / 2.0 - FRAME;
    lines(
        w,
        &[-x, -hh / 2.0, -x, hh / 2.0, x, -hh / 2.0, x, hh / 2.0],
        line,
    );
}

/// How far a document's wave line is above the box bottom.
pub const WAVE_DEPTH: f64 = 10.0;
/// How far each half of a wave's control point is off its line.
pub const WAVE_CONTROL: f64 = 12.0;

/// How far below its line a [`wave`] `2 · half` wide is at `x` from its middle.
pub fn wave_dip(x: f64, half: f64) -> f64 {
    let u = 1f64.min(x.abs() / half);
    2.0 * WAVE_CONTROL * u * (1.0 - u) * if x > 0.0 { -1.0 } else { 1.0 }
}

/// A lined shape's rule stands this far inside its left side.
pub const RULE: f64 = 8.0;

/// A rectangle whose bottom is a wave.
pub fn wave(w: &mut SvgWriter, ww: f64, hh: f64, a: &Attrs) {
    let x = ww / 2.0;
    let base = hh / 2.0 - WAVE_DEPTH;
    let q = ww / 4.0;
    let d = PathBuilder::new()
        .move_to(-x, -hh / 2.0)
        .line_to(x, -hh / 2.0)
        .line_to(x, base)
        .quad_to(x - q, base - WAVE_CONTROL, 0.0, base)
        .quad_to(-q, base + WAVE_CONTROL, -x, base)
        .close()
        .done();
    path(w, "node", d, a, false);
}

/// A cylinder's body between its caps.
#[derive(Debug, Clone, Copy)]
#[allow(missing_docs)]
pub struct Barrel {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub rx: f64,
    pub ry: f64,
}

/// An upright cylinder's outline: the body with both caps.
pub fn cylinder_path(b: &Barrel) -> String {
    PathBuilder::new()
        .move_to(b.left, b.top)
        .arc_to(b.rx, b.ry, 0.0, false, true, b.right, b.top)
        .line_to(b.right, b.bottom)
        .arc_to(b.rx, b.ry, 0.0, false, true, b.left, b.bottom)
        .close()
        .done()
}

/// The front of an upright cylinder's top cap, and with `extra` a second rim that far below it.
pub fn cylinder_rim(b: &Barrel, extra: f64) -> String {
    let mut p = PathBuilder::new()
        .move_to(b.left, b.top)
        .arc_to(b.rx, b.ry, 0.0, false, false, b.right, b.top);
    if extra != 0.0 {
        p = p.move_to(b.left, b.top + extra).arc_to(
            b.rx,
            b.ry,
            0.0,
            false,
            false,
            b.right,
            b.top + extra,
        );
    }
    p.done()
}

/// A cylinder on its side: the body with both caps.
pub fn queue_path(b: &Barrel) -> String {
    PathBuilder::new()
        .move_to(b.left, b.top)
        .line_to(b.right, b.top)
        .arc_to(b.rx, b.ry, 0.0, false, true, b.right, b.bottom)
        .line_to(b.left, b.bottom)
        .arc_to(b.rx, b.ry, 0.0, false, true, b.left, b.top)
        .close()
        .done()
}

/// The inner side of a queue's right cap.
pub fn queue_rim(b: &Barrel) -> String {
    PathBuilder::new()
        .move_to(b.right, b.top)
        .arc_to(b.rx, b.ry, 0.0, false, false, b.right, b.bottom)
        .done()
}

// The person figure, which flowchart's `person` shape and C4's person share (#683): a head over
// a body in c4model.com's proportions.
const HEAD: f64 = 0.23;
const HEAD_MIN: f64 = 16.0;
const HEAD_MAX: f64 = 80.0;
const OVERLAP: f64 = 0.27;
const BODY: f64 = 0.6;

/// The head's radius for a body `w` wide.
pub fn person_head(w: f64) -> f64 {
    HEAD_MAX.min(HEAD_MIN.max(w * HEAD))
}

/// How far below the figure's top its body starts, for a head of radius `r`.
pub fn person_neck(r: f64) -> f64 {
    2.0 * r - r * OVERLAP
}

/// The figure's height around a padded label `w` wide and `h` high, and the label's shift.
pub fn person_size(w: f64, h: f64) -> (f64, f64) {
    let r = person_head(w);
    let overlap = r * OVERLAP;
    let body = (overlap + h).max(w * BODY);
    (body + 2.0 * r - overlap, r)
}

/// The head's radius and the body's top (from the centre) of a figure `w` × `h`.
pub fn person_figure(w: f64, h: f64) -> (f64, f64) {
    let r = person_head(w);
    (r, -h / 2.0 + 2.0 * r - r * OVERLAP)
}
