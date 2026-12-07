// Ported from @mermaid-js/diagram-block 13.0.0-beta.5, `src/shapes/leaf.ts`,
// `src/shapes/outline.ts` and `src/shapes/block-arrow.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The block shapes as plain data: each leaf shape's natural size about its label and its
//! outline, the block arrow's polygon, and where a ray from a block's centre leaves its
//! outline (edges are clipped there). Outlines are about the block's centre, y down.

use naiad_core::jsnum::{self, hypot};
use naiad_core::theme::Theme;

/// A point.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// A block's outline, about its centre.
#[derive(Debug, Clone, PartialEq)]
pub enum Outline {
    /// A `width × height` box with corners rounded by `rx`.
    Rect {
        /// Width.
        width: f64,
        /// Height.
        height: f64,
        /// Corner radius.
        rx: f64,
    },
    /// The points in order.
    Polygon(Vec<Point>),
    /// An ellipse `rx × ry`.
    Ellipse {
        /// Horizontal radius.
        rx: f64,
        /// Vertical radius.
        ry: f64,
    },
    /// A `width × height` box whose top and bottom are half-ellipses `ry` deep.
    Cylinder {
        /// Width.
        width: f64,
        /// Height.
        height: f64,
        /// Cap depth.
        ry: f64,
    },
}

/// The flowchart shape a leaf is drawn as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Shape {
    Rect,
    Stadium,
    FrRect,
    Cyl,
    Circle,
    DblCirc,
    Diam,
    Hex,
    Odd,
    LeanR,
    LeanL,
    TrapB,
    TrapT,
    Composite,
    BlockArrow,
    Space,
}

impl Shape {
    /// The shape each block type is drawn as (`SHAPE_OF`).
    pub fn of(kind: &str) -> Shape {
        match kind {
            "circle" => Shape::Circle,
            "doublecircle" => Shape::DblCirc,
            "diamond" => Shape::Diam,
            "hexagon" => Shape::Hex,
            "stadium" => Shape::Stadium,
            "subroutine" => Shape::FrRect,
            "cylinder" => Shape::Cyl,
            "rect_left_inv_arrow" => Shape::Odd,
            "lean_right" => Shape::LeanR,
            "lean_left" => Shape::LeanL,
            "trapezoid" => Shape::TrapB,
            "inv_trapezoid" => Shape::TrapT,
            "block_arrow" => Shape::BlockArrow,
            "composite" => Shape::Composite,
            "space" => Shape::Space,
            _ => Shape::Rect,
        }
    }

    /// Upstream's name of the shape.
    pub fn name(self) -> &'static str {
        match self {
            Shape::Rect => "rect",
            Shape::Stadium => "stadium",
            Shape::FrRect => "fr-rect",
            Shape::Cyl => "cyl",
            Shape::Circle => "circle",
            Shape::DblCirc => "dbl-circ",
            Shape::Diam => "diam",
            Shape::Hex => "hex",
            Shape::Odd => "odd",
            Shape::LeanR => "lean-r",
            Shape::LeanL => "lean-l",
            Shape::TrapB => "trap-b",
            Shape::TrapT => "trap-t",
            Shape::Composite => "composite",
            Shape::BlockArrow => "block-arrow",
            Shape::Space => "space",
        }
    }
}

const MIN_SLANT: f64 = 1.0;
const MIN_LABEL_WIDTH: f64 = 12.0;
const FRAMES_WIDTH: f64 = 16.0;
/// How far in from each side the subroutine's frame lines are drawn.
pub const FRAME_INSET: f64 = FRAMES_WIDTH / 2.0;
const CYLINDER_MIN_WIDTH: f64 = 56.0;
const CAP_RY_MIN: f64 = 6.0;
const CAP_RY_MAX: f64 = 12.0;
const CAP_RY_DIVISOR: f64 = 14.0;
const CYLINDER_CAPS: f64 = 3.0;
const STADIUM_MIN_RATIO: f64 = 1.5;
const LEAN_SLANT: f64 = 0.5;
const SLANT_DIVISOR: f64 = 4.0;
const ODD_NOTCH: f64 = 0.25;

/// A padding pair.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Pad {
    pub x: f64,
    pub y: f64,
}

/// The theme's shape padding, over `block.padding`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Pads {
    pub node: Pad,
    pub pad: f64,
    pub stadium: Pad,
    pub hexagon: Pad,
    pub hexagon_slant: f64,
    pub subroutine: Pad,
    pub cylinder: Pad,
    pub lean: Pad,
    pub odd: Pad,
    pub ring_gap: f64,
    pub ring_pad: f64,
    pub circle_pad: f64,
    pub circle_min: f64,
}

/// The theme's shape padding (`padsOf`).
pub fn pads_of(theme: &Theme, pad: f64) -> Pads {
    let p = |name: &str| theme.padding(name, pad);
    let pair = |x: &str, y: &str| Pad { x: p(x), y: p(y) };
    Pads {
        node: pair("nodePaddingX", "nodePaddingY"),
        pad,
        stadium: pair("stadiumPaddingX", "stadiumPaddingY"),
        hexagon: pair("hexagonPaddingX", "hexagonPaddingY"),
        hexagon_slant: theme.number("hexagonSlant").max(MIN_SLANT),
        subroutine: pair("subroutinePaddingX", "subroutinePaddingY"),
        cylinder: pair("cylinderPaddingX", "cylinderPaddingY"),
        lean: pair("leanPaddingX", "leanPaddingY"),
        odd: pair("oddPaddingX", "oddPaddingY"),
        ring_gap: theme.number("doubleCircleGap"),
        ring_pad: p("doubleCirclePadding"),
        circle_pad: p("circlePadding"),
        circle_min: theme.number("circleMinDiameter"),
    }
}

/// A natural size: width, height, and the label's offset down from the centre.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[allow(missing_docs)]
pub struct Size {
    pub w: f64,
    pub h: f64,
    pub dy: f64,
}

fn padded(p: Pad, tw: f64, th: f64, ex: f64, ex_h: f64, each: bool) -> Size {
    let k = if each { 2.0 } else { 1.0 };
    let h = th + k * p.y;
    Size {
        w: tw + k * p.x + ex + ex_h * h,
        h,
        dy: 0.0,
    }
}

fn cap_ry(w: f64) -> f64 {
    CAP_RY_MAX.min(CAP_RY_MIN.max(w / CAP_RY_DIVISOR))
}

/// The natural size of `shape` about a label box `tw × th`.
pub fn leaf_size(shape: Shape, tw: f64, th: f64, p: &Pads) -> Size {
    let plain = |w: f64, h: f64| Size { w, h, dy: 0.0 };
    match shape {
        Shape::Stadium => {
            let Pad { x, y } = p.stadium;
            let h = th + y;
            let cap = (h * h - th * th).max(0.0).sqrt();
            plain(
                (tw + h / SLANT_DIVISOR + x)
                    .max(STADIUM_MIN_RATIO * h)
                    .max(tw + x + h - cap),
                h,
            )
        }
        Shape::FrRect => padded(p.subroutine, tw, th, FRAMES_WIDTH, 0.0, false),
        Shape::Cyl => {
            let w = (tw + p.cylinder.x).max(CYLINDER_MIN_WIDTH);
            let ry = cap_ry(w);
            Size {
                w,
                h: th + p.cylinder.y + CYLINDER_CAPS * ry,
                dy: ry / 2.0,
            }
        }
        Shape::Circle => {
            let d = (hypot(tw, th) + p.circle_pad).max(p.circle_min);
            plain(d, d)
        }
        Shape::DblCirc => {
            let d = hypot(tw, th) + 2.0 * (p.ring_pad + p.ring_gap);
            plain(d, d)
        }
        Shape::Diam => {
            let s = tw + th + 2.0 * p.pad;
            plain(s, s)
        }
        Shape::Hex => {
            let h = th + p.hexagon.y;
            plain(tw + 2.0 * (h / p.hexagon_slant) + p.hexagon.x, h)
        }
        Shape::Odd => padded(p.odd, tw, th, 0.0, ODD_NOTCH, false),
        Shape::LeanR | Shape::LeanL | Shape::TrapB => {
            padded(p.lean, tw, th, 0.0, LEAN_SLANT, false)
        }
        Shape::TrapT => padded(p.lean, tw, th, 0.0, LEAN_SLANT, true),
        _ => plain(
            tw.max(MIN_LABEL_WIDTH) + 2.0 * p.node.x,
            th + 2.0 * p.node.y,
        ),
    }
}

/// Whether `shape` keeps its natural size in its cell (circle, double circle, diamond).
pub fn keeps_size(shape: Shape) -> bool {
    matches!(shape, Shape::Circle | Shape::DblCirc | Shape::Diam)
}

fn polygon(coords: &[f64]) -> Outline {
    Outline::Polygon(
        coords
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[x, y]| Point { x, y })
            .collect(),
    )
}

fn slanted(w: f64, h: f64, [tl, tr, br, bl]: [bool; 4]) -> Outline {
    let s = h / SLANT_DIVISOR;
    let l = -w / 2.0;
    let r = w / 2.0;
    polygon(&[
        if tl { l + s } else { l },
        -h / 2.0,
        if tr { r - s } else { r },
        -h / 2.0,
        if br { r - s } else { r },
        h / 2.0,
        if bl { l + s } else { l },
        h / 2.0,
    ])
}

/// The outline of a leaf shape.
pub fn leaf_outline(shape: Shape, w: f64, h: f64, p: &Pads, rx: f64) -> Outline {
    match shape {
        Shape::Stadium => Outline::Rect {
            width: w,
            height: h,
            rx: (h / 2.0).min(w / 2.0),
        },
        Shape::FrRect => Outline::Rect {
            width: w,
            height: h,
            rx: 0.0,
        },
        Shape::Cyl => Outline::Cylinder {
            width: w,
            height: h,
            ry: cap_ry(w),
        },
        Shape::Circle | Shape::DblCirc => Outline::Ellipse {
            rx: w / 2.0,
            ry: w / 2.0,
        },
        Shape::Diam => polygon(&[0.0, -h / 2.0, w / 2.0, 0.0, 0.0, h / 2.0, -w / 2.0, 0.0]),
        Shape::Hex => {
            let point = h / p.hexagon_slant;
            let x = w / 2.0;
            let y = h / 2.0;
            polygon(&[
                -x + point,
                -y,
                x - point,
                -y,
                x,
                0.0,
                x - point,
                y,
                -x + point,
                y,
                -x,
                0.0,
            ])
        }
        Shape::Odd => {
            let x = w / 2.0;
            let y = h / 2.0;
            polygon(&[-x, -y, x, -y, x, y, -x, y, -x + h * ODD_NOTCH, 0.0])
        }
        Shape::LeanR => slanted(w, h, [true, false, true, false]),
        Shape::LeanL => slanted(w, h, [false, true, false, true]),
        Shape::TrapB => slanted(w, h, [true, true, false, false]),
        Shape::TrapT => slanted(w, h, [false, false, true, true]),
        _ => Outline::Rect {
            width: w,
            height: h,
            rx: rx.min(w / 2.0).min(h / 2.0),
        },
    }
}

// ---- outlines ---------------------------------------------------------------------------

/// The outline's extent about the centre: `[minX, minY, maxX, maxY]`.
pub fn outline_extent(o: &Outline) -> [f64; 4] {
    match o {
        Outline::Rect { width, height, .. } | Outline::Cylinder { width, height, .. } => {
            [-width / 2.0, -height / 2.0, width / 2.0, height / 2.0]
        }
        Outline::Ellipse { rx, ry } => [-rx, -ry, *rx, *ry],
        Outline::Polygon(points) => {
            if points.is_empty() {
                return [0.0; 4];
            }
            let mut e = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            for p in points {
                e[0] = naiad_core::jsnum::min(e[0], p.x);
                e[1] = naiad_core::jsnum::min(e[1], p.y);
                e[2] = naiad_core::jsnum::max(e[2], p.x);
                e[3] = naiad_core::jsnum::max(e[3], p.y);
            }
            e
        }
    }
}

fn box_exit(hw: f64, hh: f64, dx: f64, dy: f64) -> f64 {
    let tx = if dx == 0.0 {
        f64::INFINITY
    } else {
        hw / dx.abs()
    };
    let ty = if dy == 0.0 {
        f64::INFINITY
    } else {
        hh / dy.abs()
    };
    naiad_core::jsnum::min(tx, ty)
}

fn ellipse_exit(rx: f64, ry: f64, cy: f64, dx: f64, dy: f64) -> f64 {
    if rx <= 0.0 || ry <= 0.0 {
        return 0.0;
    }
    let a = (dx / rx).powi(2) + (dy / ry).powi(2);
    let b = (-2.0 * dy * cy) / (ry * ry);
    let c = (cy / ry).powi(2) - 1.0;
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        0.0
    } else {
        naiad_core::jsnum::max(0.0, (-b + disc.sqrt()) / (2.0 * a))
    }
}

fn polygon_exit(points: &[Point], dx: f64, dy: f64) -> f64 {
    let mut best = 0.0;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        let ex = b.x - a.x;
        let ey = b.y - a.y;
        let den = dx * ey - dy * ex;
        if den == 0.0 {
            continue;
        }
        let t = (a.x * ey - a.y * ex) / den;
        let u = (a.x * dy - a.y * dx) / den;
        if t > best && (0.0..=1.0).contains(&u) {
            best = t;
        }
    }
    best
}

fn rounded_exit(w: f64, h: f64, rx: f64, dx: f64, dy: f64) -> f64 {
    let hw = w / 2.0;
    let hh = h / 2.0;
    let t = box_exit(hw, hh, dx, dy);
    let r = naiad_core::jsnum::min(naiad_core::jsnum::min(rx, hw), hh);
    if r <= 0.0 {
        return t;
    }
    let x = (t * dx).abs();
    let y = (t * dy).abs();
    if x <= hw - r || y <= hh - r {
        return t;
    }
    let cx = hw - r;
    let cy = hh - r;
    let ax = dx.abs();
    let ay = dy.abs();
    let b = -2.0 * (ax * cx + ay * cy);
    let c = cx * cx + cy * cy - r * r;
    let disc = b * b - 4.0 * c;
    if disc < 0.0 {
        t
    } else {
        (-b + disc.sqrt()) / 2.0
    }
}

/// Where the ray from the centre towards `(dx, dy)` leaves the outline, in the block's frame.
pub fn clip_outline(o: &Outline, dx: f64, dy: f64) -> Point {
    let len = hypot(dx, dy);
    if len.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return Point { x: 0.0, y: 0.0 };
    }
    let ux = dx / len;
    let uy = dy / len;
    let t = match o {
        Outline::Rect { width, height, rx } => rounded_exit(*width, *height, *rx, ux, uy),
        Outline::Ellipse { rx, ry } => ellipse_exit(*rx, *ry, 0.0, ux, uy),
        Outline::Polygon(points) => {
            if points.len() >= 3 {
                polygon_exit(points, ux, uy)
            } else {
                0.0
            }
        }
        Outline::Cylinder { width, height, ry } => {
            let ry = ry.min(height / 2.0);
            let body = box_exit(width / 2.0, height / 2.0 - ry, ux, uy);
            let cap_y = height / 2.0 - ry;
            let m = naiad_core::jsnum::max;
            m(
                m(body, ellipse_exit(width / 2.0, ry, -cap_y, ux, uy)),
                ellipse_exit(width / 2.0, ry, cap_y, ux, uy),
            )
        }
    };
    if t.is_finite() {
        Point {
            x: t * ux,
            y: t * uy,
        }
    } else {
        Point { x: 0.0, y: 0.0 }
    }
}

// ---- block arrows -----------------------------------------------------------------------

/// The sides `directions` point to, each once (`x` is right and left, `y` up and down), in
/// the order first named.
pub fn arrow_sides(directions: &[String]) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    let mut add = |d: &'static str| {
        if !out.contains(&d) {
            out.push(d);
        }
    };
    for d in directions {
        match d.as_str() {
            "x" => {
                add("right");
                add("left");
            }
            "y" => {
                add("up");
                add("down");
            }
            "right" => add("right"),
            "left" => add("left"),
            "up" => add("up"),
            "down" => add("down"),
            _ => {}
        }
    }
    out
}

struct ArrowMetrics {
    height: f64,
    midpoint: f64,
    padding: f64,
    width: f64,
}

fn arrow_metrics(tw: f64, th: f64, node_padding: f64, total: Option<f64>) -> ArrowMetrics {
    let padding = node_padding / 2.0;
    let height = th + 4.0 * padding;
    let midpoint = height / 2.0;
    ArrowMetrics {
        height,
        midpoint,
        padding,
        width: total.unwrap_or(tw + 2.0 * midpoint + 2.0 * padding),
    }
}

/// v12 `getArrowPoints`: the polygon for `directions`, in v12's frame.
fn arrow_points(directions: &[String], m: &ArrowMetrics) -> Vec<Point> {
    let sides = arrow_sides(directions);
    let key: Vec<&str> = ["right", "left", "up", "down"]
        .into_iter()
        .filter(|d| sides.contains(d))
        .collect();
    let ArrowMetrics {
        height: h,
        midpoint: mid,
        padding: pad,
        width: w,
    } = *m;
    let pts: Vec<(f64, f64)> = match key.join("|").as_str() {
        "right|left|up|down" => vec![
            (0.0, 0.0),
            (mid, 0.0),
            (w / 2.0, 2.0 * pad),
            (w - mid, 0.0),
            (w, 0.0),
            (w, -h / 3.0),
            (w + 2.0 * pad, -h / 2.0),
            (w, (-2.0 * h) / 3.0),
            (w, -h),
            (w - mid, -h),
            (w / 2.0, -h - 2.0 * pad),
            (mid, -h),
            (0.0, -h),
            (0.0, (-2.0 * h) / 3.0),
            (-2.0 * pad, -h / 2.0),
            (0.0, -h / 3.0),
        ],
        "right|left|up" => vec![
            (mid, 0.0),
            (w - mid, 0.0),
            (w, -h / 2.0),
            (w - mid, -h),
            (mid, -h),
            (0.0, -h / 2.0),
        ],
        "right|left|down" => vec![(0.0, 0.0), (mid, -h), (w - mid, -h), (w, 0.0)],
        "right|up|down" => vec![(0.0, 0.0), (w, -mid), (w, -h + mid), (0.0, -h)],
        "left|up|down" => vec![(w, 0.0), (0.0, -mid), (0.0, -h + mid), (w, -h)],
        "right|left" => vec![
            (mid, 0.0),
            (mid, -pad),
            (w - mid, -pad),
            (w - mid, 0.0),
            (w, -h / 2.0),
            (w - mid, -h),
            (w - mid, -h + pad),
            (mid, -h + pad),
            (mid, -h),
            (0.0, -h / 2.0),
        ],
        "up|down" => vec![
            (w / 2.0, 0.0),
            (0.0, -pad),
            (mid, -pad),
            (mid, -h + pad),
            (0.0, -h + pad),
            (w / 2.0, -h),
            (w, -h + pad),
            (w - mid, -h + pad),
            (w - mid, -pad),
            (w, -pad),
        ],
        "right|up" => vec![(0.0, 0.0), (w, -mid), (0.0, -h)],
        "right|down" => vec![(0.0, 0.0), (w, 0.0), (0.0, -h)],
        "left|up" => vec![(w, 0.0), (0.0, -mid), (w, -h)],
        "left|down" => vec![(w, 0.0), (0.0, 0.0), (w, -h)],
        "right" => vec![
            (mid, -pad),
            (mid, -pad),
            (w - mid, -pad),
            (w - mid, 0.0),
            (w, -h / 2.0),
            (w - mid, -h),
            (w - mid, -h + pad),
            (mid, -h + pad),
            (mid, -h + pad),
        ],
        "left" => vec![
            (mid, 0.0),
            (mid, -pad),
            (w - mid, -pad),
            (w - mid, -h + pad),
            (mid, -h + pad),
            (mid, -h),
            (0.0, -h / 2.0),
        ],
        "up" => vec![
            (mid, -pad),
            (mid, -h + pad),
            (0.0, -h + pad),
            (w / 2.0, -h),
            (w, -h + pad),
            (w - mid, -h + pad),
            (w - mid, -pad),
        ],
        "down" => vec![
            (w / 2.0, 0.0),
            (0.0, -pad),
            (mid, -pad),
            (mid, -h + pad),
            (w - mid, -h + pad),
            (w - mid, -pad),
            (w, -pad),
        ],
        _ => vec![(0.0, 0.0)],
    };
    pts.into_iter().map(|(x, y)| Point { x, y }).collect()
}

/// v12 `block_arrow`'s natural size about a label box, with the block padding.
pub fn block_arrow_size(directions: &[String], tw: f64, th: f64, padding: f64) -> Size {
    let m = arrow_metrics(tw, th, padding, None);
    let (rx, ry) = block_arrow_reach(directions, tw, th, padding);
    Size {
        w: m.width + 2.0 * rx,
        h: m.height + 2.0 * ry,
        dy: 0.0,
    }
}

/// How far the polygon for `directions` reaches past its body (the box `arrowMetrics` gives) on
/// each side, across and down. Only the four-way arrow reaches out (its heads, `2 · padding`);
/// every other polygon fits its body, and reaches 0.
pub fn block_arrow_reach(directions: &[String], tw: f64, th: f64, padding: f64) -> (f64, f64) {
    let m = arrow_metrics(tw, th, padding, None);
    let (mut x, mut y) = (0.0f64, 0.0f64);
    for p in arrow_points(directions, &m) {
        x = jsnum::max(jsnum::max(x, -p.x), p.x - m.width);
        y = jsnum::max(jsnum::max(y, p.y), -p.y - m.height);
    }
    (x, y)
}

/// The arrow's polygon about the block's centre, `width` wide.
pub fn block_arrow_polygon(
    directions: &[String],
    tw: f64,
    th: f64,
    padding: f64,
    width: f64,
) -> Outline {
    let m = arrow_metrics(tw, th, padding, Some(width));
    Outline::Polygon(
        arrow_points(directions, &m)
            .into_iter()
            .map(|p| Point {
                x: p.x - width / 2.0,
                y: p.y + m.height / 2.0,
            })
            .collect(),
    )
}
