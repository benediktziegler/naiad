// Ported from mermaid 12.3.0, the node shapes block diagrams use, in their classic look:
// `src/rendering-util/rendering-elements/shapes/{squareRect,roundedRect,drawRect,composite,
// question,hexagon,blockArrow,rectLeftInvArrow,leanLeft,leanRight,trapezoid,
// invertedTrapezoid,circle,doubleCircle,stadium,subroutine,cylinder,insertPolygonShape,util}.ts`
// and `src/rendering-util/rendering-elements/intersect/*.js`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Node shapes: their size around a label, what they draw, and where an edge meets them.
//!
//! v12 measures a shape by drawing it and reading its box (`getBBox`); naiad computes the box
//! the fixture generator's measurer reads (`tools/geometry/block.mjs`): an element's own
//! transform does not count, its children's do.

use naiad_core::jsnum::{max, min};

use crate::label::LabelBox;

/// A box as `[left, top, right, bottom]`, not normalized (v12's arithmetic can turn it).
pub type BBox = [f64; 4];

/// The union of two boxes, as the measurer takes it (`Math.min` and `Math.max`, NaN wins).
pub fn union(a: Option<BBox>, b: Option<BBox>) -> Option<BBox> {
    match (a, b) {
        (Some(a), Some(b)) => Some([
            min(a[0], b[0]),
            min(a[1], b[1]),
            max(a[2], b[2]),
            max(a[3], b[3]),
        ]),
        (a, None) => a,
        (None, b) => b,
    }
}

/// `b` moved by `(dx, dy)`.
pub fn shift(b: BBox, dx: f64, dy: f64) -> BBox {
    [b[0] + dx, b[1] + dy, b[2] + dx, b[3] + dy]
}

/// Grows `b` to take in `(x, y)` (comparisons, so NaN does not count).
pub fn extend(b: &mut BBox, x: f64, y: f64) {
    if x < b[0] {
        b[0] = x;
    }
    if y < b[1] {
        b[1] = y;
    }
    if x > b[2] {
        b[2] = x;
    }
    if y > b[3] {
        b[3] = y;
    }
}

/// The box of a list of points (a polygon's).
pub fn points_box(points: &[(f64, f64)]) -> Option<BBox> {
    if points.is_empty() {
        return None;
    }
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for &(x, y) in points {
        extend(&mut b, x, y);
    }
    Some(b)
}

/// A rect's or foreignObject's box: none without size.
pub fn rect_box(x: f64, y: f64, w: f64, h: f64) -> Option<BBox> {
    (w != 0.0 || h != 0.0).then_some([x, y, x + w, y + h])
}

/// JavaScript truthiness of an optional number.
fn truthy(v: Option<f64>) -> bool {
    v.is_some_and(|v| v != 0.0 && !v.is_nan())
}

/// What a shape draws, in the node's coordinates.
#[derive(Debug, Clone, PartialEq)]
pub enum Draw {
    /// A rect (`rx` rounds its corners).
    Rect {
        /// Left.
        x: f64,
        /// Top.
        y: f64,
        /// Width.
        w: f64,
        /// Height.
        h: f64,
        /// Corner radius.
        rx: f64,
    },
    /// A polygon, moved by `(tx, ty)`.
    Polygon {
        /// Corners.
        points: Vec<(f64, f64)>,
        /// Translation.
        tx: f64,
        /// Translation.
        ty: f64,
    },
    /// A circle at the origin.
    Circle {
        /// Radius.
        r: f64,
    },
    /// Two circles at the origin.
    DoubleCircle {
        /// The inner radius.
        inner: f64,
        /// The outer radius.
        outer: f64,
    },
    /// A cylinder: its path's top-left at `(tx, ty)`.
    Cylinder {
        /// Width.
        w: f64,
        /// Height of the side.
        h: f64,
        /// The ellipses' radii.
        rx: f64,
        /// The ellipses' radii.
        ry: f64,
        /// Translation.
        tx: f64,
        /// Translation.
        ty: f64,
    },
}

/// How an edge meets the shape.
#[derive(Debug, Clone, PartialEq)]
pub enum Hit {
    /// The node's box.
    Rect,
    /// A polygon, placed in the node's box by its own minima.
    Polygon(Vec<(f64, f64)>),
    /// A circle of this radius.
    Circle(f64),
    /// A cylinder with these ellipse radii.
    Cylinder(f64, f64),
}

/// A drawn shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// What it draws.
    pub draw: Draw,
    /// The label as laid out.
    pub label: LabelBox,
    /// The label's top-left corner.
    pub label_at: (f64, f64),
    /// The node's width after `updateNodeBounds`.
    pub width: f64,
    /// The node's height.
    pub height: f64,
    /// How edges meet it.
    pub hit: Hit,
}

/// The arc's box (an x-axis rotation of 0) from `(x1, y1)`, joined to `b`: its end and the
/// extremes of the ellipse the sweep passes (`tools/geometry/block.mjs`'s `arcBox`).
#[allow(clippy::too_many_arguments)]
fn arc_box(
    b: &mut BBox,
    x1: f64,
    y1: f64,
    rx: f64,
    ry: f64,
    large: bool,
    sweep: bool,
    x2: f64,
    y2: f64,
) {
    extend(b, x2, y2);
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || (x1 == x2 && y1 == y2) {
        return;
    }
    let dx = (x1 - x2) / 2.0;
    let dy = (y1 - y2) / 2.0;
    let lambda = (dx * dx) / (rx * rx) + (dy * dy) / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * dy * dy - ry * ry * dx * dx;
    let den = rx * rx * dy * dy + ry * ry * dx * dx;
    let mut k = max(0.0, num / den).sqrt();
    if large == sweep {
        k = -k;
    }
    let cxp = (k * rx * dy) / ry;
    let cyp = (-k * ry * dx) / rx;
    let cx = cxp + (x1 + x2) / 2.0;
    let cy = cyp + (y1 + y2) / 2.0;
    let t1 = ((dy - cyp) / ry).atan2((dx - cxp) / rx);
    let mut dt = ((-dy - cyp) / ry).atan2((-dx - cxp) / rx) - t1;
    if sweep && dt < 0.0 {
        dt += 2.0 * std::f64::consts::PI;
    }
    if !sweep && dt > 0.0 {
        dt -= 2.0 * std::f64::consts::PI;
    }
    for q in -4..=4 {
        let a = f64::from(q) * std::f64::consts::PI / 2.0;
        let rel = if dt > 0.0 { a - t1 } else { t1 - a };
        if rel > 0.0 && rel < dt.abs() {
            extend(b, cx + rx * a.cos(), cy + ry * a.sin());
        }
    }
}

impl Shape {
    /// The shape element's box in the node's coordinates (its own transform applied).
    pub fn shape_box(&self) -> Option<BBox> {
        match &self.draw {
            Draw::Rect { x, y, w, h, .. } => rect_box(*x, *y, *w, *h),
            Draw::Polygon { points, tx, ty } => points_box(points).map(|b| shift(b, *tx, *ty)),
            Draw::Circle { r } => Some([-r, -r, *r, *r]),
            Draw::DoubleCircle { inner, outer } => union(
                Some([-outer, -outer, *outer, *outer]),
                Some([-inner, -inner, *inner, *inner]),
            ),
            Draw::Cylinder {
                w,
                h,
                rx,
                ry,
                tx,
                ty,
            } => Some(shift(cylinder_box(*w, *h, *rx, *ry), *tx, *ty)),
        }
    }

    /// The label's box in the node's coordinates.
    pub fn label_box(&self) -> Option<BBox> {
        rect_box(
            self.label_at.0,
            self.label_at.1,
            self.label.width,
            self.label.height,
        )
    }

    /// The node group's box: the shape's and the label's.
    pub fn group_box(&self) -> Option<BBox> {
        union(self.shape_box(), self.label_box())
    }

    /// Where the line from the node's centre `(cx, cy)` towards `point` leaves the shape, and
    /// whether v12 returns its node there instead of a point (a polygon the line does not
    /// cross).
    pub fn intersect(&self, cx: f64, cy: f64, point: (f64, f64)) -> ((f64, f64), bool) {
        let node = Node {
            x: cx,
            y: cy,
            width: self.width,
            height: self.height,
        };
        match &self.hit {
            Hit::Polygon(points) => match intersect_polygon(&node, points, point) {
                Some(p) => (p, false),
                None => ((cx, cy), true),
            },
            _ => (self.intersect_point(cx, cy, point), false),
        }
    }

    fn intersect_point(&self, cx: f64, cy: f64, point: (f64, f64)) -> (f64, f64) {
        let node = Node {
            x: cx,
            y: cy,
            width: self.width,
            height: self.height,
        };
        match &self.hit {
            Hit::Rect => intersect_rect(&node, point),
            Hit::Polygon(points) => intersect_polygon(&node, points, point).unwrap_or((cx, cy)),
            Hit::Circle(r) => intersect_ellipse(&node, *r, *r, point),
            Hit::Cylinder(rx, ry) => {
                let (px, mut py) = intersect_rect(&node, point);
                let x = px - cx;
                if *rx != 0.0
                    && (x.abs() < node.width / 2.0
                        || (x.abs() == node.width / 2.0
                            && (py - cy).abs() > node.height / 2.0 - ry))
                {
                    let mut y = ry * ry * (1.0 - x * x / (rx * rx));
                    if y > 0.0 {
                        y = y.sqrt();
                    }
                    y = ry - y;
                    if point.1 - cy > 0.0 {
                        y = -y;
                    }
                    py += y;
                }
                (px, py)
            }
        }
    }
}

/// A cylinder path's box (`createCylinderPathD(0, 0, w, h, rx, ry)`).
fn cylinder_box(w: f64, h: f64, rx: f64, ry: f64) -> BBox {
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    // M0,ry a rx,ry 0,0,0 w,0 a rx,ry 0,0,0 -w,0 l0,h a rx,ry 0,0,0 w,0 l0,-h
    extend(&mut b, 0.0, ry);
    arc_box(&mut b, 0.0, ry, rx, ry, false, false, w, ry);
    arc_box(&mut b, w, ry, rx, ry, false, false, 0.0, ry);
    extend(&mut b, 0.0, ry + h);
    arc_box(&mut b, 0.0, ry + h, rx, ry, false, false, w, ry + h);
    extend(&mut b, w, ry);
    b
}

/// The cylinder's path data.
pub fn cylinder_path(w: f64, h: f64, rx: f64, ry: f64) -> String {
    use naiad_core::jsnum::to_string as js;
    format!(
        "M0,{ry} a{rx},{ry} 0,0,0 {w},0 a{rx},{ry} 0,0,0 {nw},0 l0,{h} a{rx},{ry} 0,0,0 {w},0 l0,{nh}",
        ry = js(ry),
        rx = js(rx),
        w = js(w),
        nw = js(-w),
        h = js(h),
        nh = js(-h),
    )
}

/// The node a shape's intersection reads: its centre and box.
struct Node {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

fn intersect_rect(node: &Node, point: (f64, f64)) -> (f64, f64) {
    let (x, y) = (node.x, node.y);
    let dx = point.0 - x;
    let dy = point.1 - y;
    let mut w = node.width / 2.0;
    let mut h = node.height / 2.0;
    let (sx, sy);
    if dy.abs() * w > dx.abs() * h {
        if dy < 0.0 {
            h = -h;
        }
        sx = if dy == 0.0 { 0.0 } else { h * dx / dy };
        sy = h;
    } else {
        if dx < 0.0 {
            w = -w;
        }
        sx = w;
        sy = if dx == 0.0 { 0.0 } else { w * dy / dx };
    }
    (x + sx, y + sy)
}

fn intersect_ellipse(node: &Node, rx: f64, ry: f64, point: (f64, f64)) -> (f64, f64) {
    let (cx, cy) = (node.x, node.y);
    let px = cx - point.0;
    let py = cy - point.1;
    let det = (rx * rx * py * py + ry * ry * px * px).sqrt();
    let mut dx = (rx * ry * px / det).abs();
    if point.0 < cx {
        dx = -dx;
    }
    let mut dy = (rx * ry * py / det).abs();
    if point.1 < cy {
        dy = -dy;
    }
    (cx + dx, cy + dy)
}

fn same_sign(a: f64, b: f64) -> bool {
    a * b > 0.0
}

fn intersect_line(
    p1: (f64, f64),
    p2: (f64, f64),
    q1: (f64, f64),
    q2: (f64, f64),
) -> Option<(f64, f64)> {
    let a1 = p2.1 - p1.1;
    let b1 = p1.0 - p2.0;
    let c1 = p2.0 * p1.1 - p1.0 * p2.1;
    let r3 = a1 * q1.0 + b1 * q1.1 + c1;
    let r4 = a1 * q2.0 + b1 * q2.1 + c1;
    let epsilon = 1e-6;
    if r3 != 0.0 && r4 != 0.0 && same_sign(r3, r4) {
        return None;
    }
    let a2 = q2.1 - q1.1;
    let b2 = q1.0 - q2.0;
    let c2 = q2.0 * q1.1 - q1.0 * q2.1;
    let r1 = a2 * p1.0 + b2 * p1.1 + c2;
    let r2 = a2 * p2.0 + b2 * p2.1 + c2;
    if r1.abs() < epsilon && r2.abs() < epsilon && same_sign(r1, r2) {
        return None;
    }
    let denom = a1 * b2 - a2 * b1;
    if denom == 0.0 {
        return None;
    }
    let x = (b1 * c2 - b2 * c1) / denom;
    let y = (a2 * c1 - a1 * c2) / denom;
    Some((x, y))
}

fn intersect_polygon(node: &Node, points: &[(f64, f64)], point: (f64, f64)) -> Option<(f64, f64)> {
    let (x1, y1) = (node.x, node.y);
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    for p in points {
        min_x = min(min_x, p.0);
        min_y = min(min_y, p.1);
    }
    let left = x1 - node.width / 2.0 - min_x;
    let top = y1 - node.height / 2.0 - min_y;
    let mut hits = Vec::new();
    for i in 0..points.len() {
        let p1 = points[i];
        let p2 = points[if i < points.len() - 1 { i + 1 } else { 0 }];
        if let Some(h) = intersect_line(
            (x1, y1),
            point,
            (left + p1.0, top + p1.1),
            (left + p2.0, top + p2.1),
        ) {
            hits.push(h);
        }
    }
    if hits.is_empty() {
        return None;
    }
    if hits.len() > 1 {
        let dist = |p: &(f64, f64)| {
            let dx = p.0 - point.0;
            let dy = p.1 - point.1;
            (dx * dx + dy * dy).sqrt()
        };
        // `Array.prototype.sort` is stable; NaN distances compare as equal.
        hits.sort_by(|p, q| {
            let (a, b) = (dist(p), dist(q));
            if a < b {
                std::cmp::Ordering::Less
            } else if a == b {
                std::cmp::Ordering::Equal
            } else {
                // `distp < distq ? -1 : distp === distq ? 0 : 1`: NaN sorts as greater.
                std::cmp::Ordering::Greater
            }
        });
    }
    Some(hits[0])
}

/// The node v12 hands a shape: its padding, its size (when it is placed), the label's
/// wrapping width, and the block's columns and directions.
#[derive(Debug, Clone)]
pub struct NodeIn<'a> {
    /// The shape's name (`squareRect`, `roundedRect`, `composite`, `question`, …).
    pub shape: &'a str,
    /// `node.padding`.
    pub padding: f64,
    /// `node.width` (`undefined` before layout, or for a size of 0).
    pub width: Option<f64>,
    /// `node.height`.
    pub height: Option<f64>,
    /// `node.wrappingWidth`.
    pub wrapping: f64,
    /// Whether the node is placed (its second drawing).
    pub positioned: bool,
    /// `node.widthInColumns`.
    pub width_in_columns: f64,
    /// A block arrow's directions.
    pub directions: &'a [String],
    /// The corner radius of `roundedRect` (the theme's `radius`).
    pub radius: f64,
}

/// Draws `node`, its label laid out by `label` at a given wrapping width.
pub fn draw(node: &NodeIn<'_>, label: &dyn Fn(f64) -> LabelBox) -> Shape {
    let p = node.padding;
    let mut width = node.width;
    let mut height = node.height;
    // labelHelper's `createText` width.
    let label_width = |w: Option<f64>| {
        if truthy(w) {
            w.unwrap_or(0.0)
        } else if node.wrapping != 0.0 && !node.wrapping.is_nan() {
            node.wrapping
        } else {
            200.0
        }
    };
    let centred = |l: &LabelBox| (-l.width / 2.0, -l.height / 2.0);
    let polygon = |points: Vec<(f64, f64)>, w: f64, h: f64| Draw::Polygon {
        points,
        tx: -w / 2.0,
        ty: h / 2.0,
    };
    let finish = |draw: Draw, l: LabelBox, at: (f64, f64), hit: Hit| {
        let mut s = Shape {
            draw,
            label: l,
            label_at: at,
            width: 0.0,
            height: 0.0,
            hit,
        };
        // updateNodeBounds: the shape element's own box, without its transform.
        let b = match &s.draw {
            Draw::Polygon { points, .. } => points_box(points),
            Draw::Cylinder { w, h, rx, ry, .. } => Some(cylinder_box(*w, *h, *rx, *ry)),
            _ => s.shape_box(),
        }
        .unwrap_or([0.0; 4]);
        s.width = b[2] - b[0];
        s.height = b[3] - b[1];
        s
    };
    match node.shape {
        "squareRect" | "roundedRect" => {
            let (px, py, rx) = if node.shape == "squareRect" {
                (2.0 * p, p, 0.0)
            } else {
                (p, p, node.radius)
            };
            let l = label(label_width(width));
            let tw = max(
                l.width + px * 2.0,
                width.filter(|_| truthy(width)).unwrap_or(0.0),
            );
            let th = max(
                l.height + py * 2.0,
                height.filter(|_| truthy(height)).unwrap_or(0.0),
            );
            let at = centred(&l);
            let mut s = finish(
                Draw::Rect {
                    x: -tw / 2.0,
                    y: -th / 2.0,
                    w: tw,
                    h: th,
                    rx,
                },
                l,
                at,
                Hit::Rect,
            );
            // Known bounds.
            s.width = tw;
            s.height = th;
            s
        }
        "composite" => {
            let l = label(label_width(width));
            let half = p / 2.0;
            let (tw, th, x, y) = if node.positioned {
                let tw = width.unwrap_or(0.0);
                let th = height.unwrap_or(0.0);
                (tw, th, -tw / 2.0, -th / 2.0)
            } else {
                (
                    l.width + p,
                    l.height + p,
                    -l.width / 2.0 - half,
                    -l.height / 2.0 - half,
                )
            };
            let at = centred(&l);
            finish(
                Draw::Rect {
                    x,
                    y,
                    w: tw,
                    h: th,
                    rx: 0.0,
                },
                l,
                at,
                Hit::Rect,
            )
        }
        "question" => {
            let l = label(label_width(width));
            let w = l.width + p;
            let h = l.height + p;
            let s = w + h;
            let points = vec![
                (s / 2.0, 0.0),
                (s, -s / 2.0),
                (s / 2.0, -s),
                (0.0, -s / 2.0),
            ];
            let at = centred(&l);
            let mut shape = finish(
                Draw::Polygon {
                    points,
                    tx: -s / 2.0 + 0.5,
                    ty: s / 2.0,
                },
                l,
                at,
                Hit::Rect,
            );
            // `calcIntersect` rebuilds the square from the node's width.
            let s2 = shape.width;
            shape.hit = Hit::Polygon(vec![
                (s2 / 2.0, 0.0),
                (s2, -s2 / 2.0),
                (s2 / 2.0, -s2),
                (0.0, -s2 / 2.0),
            ]);
            shape
        }
        "hexagon" => {
            if truthy(width) || truthy(height) {
                let m2 = height.unwrap_or(0.0) / 4.0;
                width = Some(width.unwrap_or(0.0) - 2.0 * m2 - p);
                height = Some(height.unwrap_or(0.0) - p);
            }
            let l = label(label_width(width));
            let h = if truthy(height) {
                height.unwrap_or(0.0)
            } else {
                l.height
            } + p;
            let m = h / 4.0;
            let w = if truthy(width) {
                width.unwrap_or(0.0)
            } else {
                l.width
            } + 2.0 * m
                + p;
            let points = vec![
                (m, 0.0),
                (w - m, 0.0),
                (w, -h / 2.0),
                (w - m, -h),
                (m, -h),
                (0.0, -h / 2.0),
            ];
            let at = centred(&l);
            finish(polygon(points.clone(), w, h), l, at, Hit::Polygon(points))
        }
        "block_arrow" => {
            let l = label(label_width(width));
            let height = l.height + 2.0 * p;
            let midpoint = height / 2.0;
            let natural = l.width + 2.0 * midpoint + p;
            let node_width = width.unwrap_or(0.0);
            let spanning = node.positioned && node.width_in_columns > 1.0 && node_width > natural;
            let w = if spanning { node_width } else { natural };
            let points = arrow_points(node.directions, &l, p, w);
            let at = centred(&l);
            finish(
                polygon(points.clone(), w, height),
                l,
                at,
                Hit::Polygon(points),
            )
        }
        "rect_left_inv_arrow" => {
            let l = label(label_width(width));
            let label_w = l.width + p;
            let h = max(l.height + p, height.unwrap_or(0.0));
            let notch_width = h / 4.0;
            let w = max(label_w, width.unwrap_or(0.0) - notch_width);
            let x = -w / 2.0;
            let y = -h / 2.0;
            let notch = y / 2.0;
            let points = vec![(x + notch, y), (x, 0.0), (x + notch, -y), (-x, -y), (-x, y)];
            let at = (-notch / 2.0 - l.width / 2.0, -(l.height / 2.0));
            finish(
                Draw::Polygon {
                    points: points.clone(),
                    tx: -notch / 2.0,
                    ty: 0.0,
                },
                l,
                at,
                Hit::Polygon(points),
            )
        }
        "lean_right" | "lean_left" | "trapezoid" | "inv_trapezoid" => {
            let l = label(label_width(width));
            let pad = if node.shape == "inv_trapezoid" {
                2.0 * p
            } else {
                p
            };
            let h = max(l.height + pad, height.unwrap_or(0.0));
            let w = max(l.width + pad, width.unwrap_or(0.0) - h);
            let q = 3.0 * h / 6.0;
            let points = match node.shape {
                "lean_right" => vec![(-q, 0.0), (w, 0.0), (w + q, -h), (0.0, -h)],
                "lean_left" => vec![(0.0, 0.0), (w + q, 0.0), (w, -h), (-(3.0 * h) / 6.0, -h)],
                "trapezoid" => vec![(-q, 0.0), (w + q, 0.0), (w, -h), (0.0, -h)],
                _ => vec![(0.0, 0.0), (w, 0.0), (w + q, -h), (-q, -h)],
            };
            let at = centred(&l);
            finish(polygon(points.clone(), w, h), l, at, Hit::Polygon(points))
        }
        "circle" => {
            let l = label(label_width(width));
            let r = (l.width.powi(2) + l.height.powi(2)).sqrt() / 2.0 + p / 2.0;
            let at = centred(&l);
            finish(Draw::Circle { r }, l, at, Hit::Circle(r))
        }
        "doublecircle" => {
            let l = label(label_width(width));
            let label_r = (l.width.powi(2) + l.height.powi(2)).sqrt() / 2.0;
            let inner = if truthy(width) {
                width.unwrap_or(0.0) / 2.0
            } else {
                label_r
            } + p;
            let outer = inner + 5.0;
            let at = centred(&l);
            finish(
                Draw::DoubleCircle { inner, outer },
                l,
                at,
                Hit::Circle(outer),
            )
        }
        "stadium" => {
            let l = label(label_width(width));
            let h = l.height + p;
            let inscribed = h * (std::f64::consts::PI / (2.0 * 49.0)).cos();
            let cap = max(0.0, inscribed.powi(2) - l.height.powi(2)).sqrt();
            let w = max(
                max(l.width + h / 4.0 + p, 1.5 * h + (h - inscribed)),
                l.width + p + h - cap,
            );
            let r = h / 2.0;
            let mut points = vec![(-w / 2.0 + r, -h / 2.0), (w / 2.0 - r, -h / 2.0)];
            points.extend(circle_points(-w / 2.0 + r, 0.0, r, 50, 90.0, 270.0));
            points.push((w / 2.0 - r, h / 2.0));
            points.extend(circle_points(w / 2.0 - r, 0.0, r, 50, 270.0, 450.0));
            let at = centred(&l);
            finish(
                Draw::Polygon {
                    points: points.clone(),
                    tx: 0.0,
                    ty: 0.0,
                },
                l,
                at,
                Hit::Polygon(points),
            )
        }
        "subroutine" => {
            let l = label(label_width(width));
            let tw = max(l.width + 16.0 + p, width.unwrap_or(0.0));
            let th = max(l.height + p, height.unwrap_or(0.0));
            let w = tw - 16.0;
            let h = th;
            let points = vec![
                (0.0, 0.0),
                (w, 0.0),
                (w, -h),
                (0.0, -h),
                (0.0, 0.0),
                (-8.0, 0.0),
                (w + 8.0, 0.0),
                (w + 8.0, -h),
                (-8.0, -h),
                (-8.0, 0.0),
            ];
            let at = centred(&l);
            finish(polygon(points.clone(), w, h), l, at, Hit::Polygon(points))
        }
        "cylinder" => {
            let original = width.unwrap_or(0.0);
            if truthy(width) {
                let mut w = width.unwrap_or(0.0) - p;
                if w < 8.0 {
                    w = 8.0;
                }
                width = Some(w);
            }
            if truthy(height) {
                let rx2 = original / 2.0;
                let ry2 = rx2 / (2.5 + original / 50.0);
                let mut h = height.unwrap_or(0.0) - p - ry2 * 3.0;
                if h < 8.0 {
                    h = 8.0;
                }
                height = Some(h);
            }
            let l = label(label_width(width));
            let w = max(width.unwrap_or(0.0), l.width) + p;
            let rx = w / 2.0;
            let ry = rx / (2.5 + w / 50.0);
            let h = max(height.unwrap_or(0.0), l.height) + p + ry;
            let at = (-(l.width / 2.0), -(l.height / 2.0) + p / 1.5);
            finish(
                Draw::Cylinder {
                    w,
                    h,
                    rx,
                    ry,
                    tx: -w / 2.0,
                    ty: -(h / 2.0 + ry),
                },
                l,
                at,
                Hit::Cylinder(rx, ry),
            )
        }
        // `rect` without rounding: squareRect.
        _ => draw(
            &NodeIn {
                shape: "squareRect",
                ..node.clone()
            },
            label,
        ),
    }
}

/// `generateCirclePoints`: points of an arc, mirrored through the origin.
fn circle_points(cx: f64, cy: f64, r: f64, n: usize, start: f64, end: f64) -> Vec<(f64, f64)> {
    let s = start * std::f64::consts::PI / 180.0;
    let e = end * std::f64::consts::PI / 180.0;
    let step = (e - s) / (n as f64 - 1.0);
    (0..n)
        .map(|i| {
            let a = s + i as f64 * step;
            let x = cx + r * a.cos();
            let y = cy + r * a.sin();
            (-x, -y)
        })
        .collect()
}

/// `getArrowPoints`: a block arrow's outline for its directions.
fn arrow_points(directions: &[String], l: &LabelBox, p: f64, width: f64) -> Vec<(f64, f64)> {
    let has = |d: &str| {
        directions.iter().any(|x| {
            x == d
                || (x == "x" && (d == "right" || d == "left"))
                || (x == "y" && (d == "up" || d == "down"))
        })
    };
    let key: Vec<&str> = ["right", "left", "up", "down"]
        .into_iter()
        .filter(|d| has(d))
        .collect();
    let padding = p / 2.0;
    let height = l.height + 4.0 * padding;
    let midpoint = height / 2.0;
    let w = width;
    let h = height;
    let m = midpoint;
    let pd = padding;
    match key.join("|").as_str() {
        "right|left|up|down" => vec![
            (0.0, 0.0),
            (m, 0.0),
            (w / 2.0, 2.0 * pd),
            (w - m, 0.0),
            (w, 0.0),
            (w, -h / 3.0),
            (w + 2.0 * pd, -h / 2.0),
            (w, -2.0 * h / 3.0),
            (w, -h),
            (w - m, -h),
            (w / 2.0, -h - 2.0 * pd),
            (m, -h),
            (0.0, -h),
            (0.0, -2.0 * h / 3.0),
            (-2.0 * pd, -h / 2.0),
            (0.0, -h / 3.0),
        ],
        "right|left|up" => vec![
            (m, 0.0),
            (w - m, 0.0),
            (w, -h / 2.0),
            (w - m, -h),
            (m, -h),
            (0.0, -h / 2.0),
        ],
        "right|left|down" => vec![(0.0, 0.0), (m, -h), (w - m, -h), (w, 0.0)],
        "right|up|down" => vec![(0.0, 0.0), (w, -m), (w, -h + m), (0.0, -h)],
        "left|up|down" => vec![(w, 0.0), (0.0, -m), (0.0, -h + m), (w, -h)],
        "right|left" => vec![
            (m, 0.0),
            (m, -pd),
            (w - m, -pd),
            (w - m, 0.0),
            (w, -h / 2.0),
            (w - m, -h),
            (w - m, -h + pd),
            (m, -h + pd),
            (m, -h),
            (0.0, -h / 2.0),
        ],
        "up|down" => vec![
            (w / 2.0, 0.0),
            (0.0, -pd),
            (m, -pd),
            (m, -h + pd),
            (0.0, -h + pd),
            (w / 2.0, -h),
            (w, -h + pd),
            (w - m, -h + pd),
            (w - m, -pd),
            (w, -pd),
        ],
        "right|up" => vec![(0.0, 0.0), (w, -m), (0.0, -h)],
        "right|down" => vec![(0.0, 0.0), (w, 0.0), (0.0, -h)],
        "left|up" => vec![(w, 0.0), (0.0, -m), (w, -h)],
        "left|down" => vec![(w, 0.0), (0.0, 0.0), (w, -h)],
        "right" => vec![
            (m, -pd),
            (m, -pd),
            (w - m, -pd),
            (w - m, 0.0),
            (w, -h / 2.0),
            (w - m, -h),
            (w - m, -h + pd),
            (m, -h + pd),
            (m, -h + pd),
        ],
        "left" => vec![
            (m, 0.0),
            (m, -pd),
            (w - m, -pd),
            (w - m, -h + pd),
            (m, -h + pd),
            (m, -h),
            (0.0, -h / 2.0),
        ],
        "up" => vec![
            (m, -pd),
            (m, -h + pd),
            (0.0, -h + pd),
            (w / 2.0, -h),
            (w, -h + pd),
            (w - m, -h + pd),
            (w - m, -pd),
        ],
        "down" => vec![
            (w / 2.0, 0.0),
            (0.0, -pd),
            (m, -pd),
            (m, -h + pd),
            (w - m, -h + pd),
            (w - m, -pd),
            (w, -pd),
        ],
        _ => vec![(0.0, 0.0)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cylinder_box_spans_both_ellipses() {
        let b = cylinder_box(40.0, 20.0, 20.0, 5.0);
        assert!((b[0] - 0.0).abs() < 1e-9 && (b[2] - 40.0).abs() < 1e-9);
        assert!(
            (b[1] - 0.0).abs() < 1e-9 && (b[3] - 30.0).abs() < 1e-9,
            "{b:?}"
        );
    }
}
