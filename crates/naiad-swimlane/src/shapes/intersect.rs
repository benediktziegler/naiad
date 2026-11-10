// Ported from mermaid 12.3.0, `src/rendering-util/rendering-elements/intersect/` (`intersect-rect.js`,
// `intersect-polygon.js`, `intersect-line.js`, `intersect-ellipse.js`, `intersect-circle.js`),
// the `node.intersect` functions of `shapes/*.ts` and `faceProjectIntersect`, `ringIntersect`
// and `faceCentreIntersect` of `shapes/bpmnShapeCore.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Where an edge toward a point leaves a node's outline (`node.intersect(point)`), from the
//! node's laid-out centre and size.

/// A point.
pub type Pt = (f64, f64);

/// A node's centre and size after the layout (`node.x`, `node.y`, `node.width`, `node.height`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// Centre.
    pub x: f64,
    /// Centre.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// What a shape's `node.intersect` does.
#[derive(Debug, Clone, PartialEq)]
pub enum Intersect {
    /// `intersect.rect(node, point)`.
    Rect,
    /// `intersect.circle(node, r, point)`.
    Circle(f64),
    /// `intersect.circle(node, (node.width ?? fallback) / 2, point)`.
    HalfWidthCircle(f64),
    /// `intersect.polygon(node, points, point)`, the points in the shape's own frame.
    Polygon(Vec<Pt>),
    /// `question`'s `calcIntersect`: a diamond as wide as the node.
    Diamond,
    /// `cylinder` and `linedCylinder`: the rectangle, bent by the elliptic caps.
    Cylinder {
        /// The caps' horizontal radius.
        rx: f64,
        /// The caps' vertical radius.
        ry: f64,
    },
    /// `tiltedCylinder`: the caps on the left and right.
    TiltedCylinder {
        /// The caps' horizontal radius.
        rx: f64,
        /// The caps' vertical radius.
        ry: f64,
    },
    /// The icon and image shapes: the rectangle without a label, else the outline of the icon
    /// (or image) and the label below or above it.
    Icon {
        /// The icon's (or image's) width.
        width: f64,
        /// The icon's height.
        height: f64,
        /// The label's width.
        label_w: f64,
        /// The label's height.
        label_h: f64,
        /// The space between the label and the icon.
        label_padding: f64,
        /// Whether the label is above the icon.
        top: bool,
        /// Whether the node has a label.
        labelled: bool,
    },
    /// `faceProjectIntersect(node, w, h, point, face)`.
    Face {
        /// The face width.
        w: f64,
        /// The face height.
        h: f64,
        /// Whether the face is fixed to the left one (`bpmnAnnotation`'s bracket).
        left: bool,
    },
    /// `ringIntersect(node, diameter, point)`.
    Ring(f64),
    /// `faceCentreIntersect(node, w, h, point)`.
    FaceCentre {
        /// The face width.
        w: f64,
        /// The face height.
        h: f64,
    },
}

/// `intersectRect`.
pub fn rect(node: Bounds, p: Pt) -> Pt {
    let (x, y) = (node.x, node.y);
    let (dx, dy) = (p.0 - x, p.1 - y);
    let (mut w, mut h) = (node.width / 2.0, node.height / 2.0);
    let (sx, sy);
    if dy.abs() * w > dx.abs() * h {
        if dy < 0.0 {
            h = -h;
        }
        sx = if dy == 0.0 { 0.0 } else { (h * dx) / dy };
        sy = h;
    } else {
        if dx < 0.0 {
            w = -w;
        }
        sx = w;
        sy = if dx == 0.0 { 0.0 } else { (w * dy) / dx };
    }
    (x + sx, y + sy)
}

/// `intersectEllipse`.
pub fn ellipse(node: Bounds, rx: f64, ry: f64, p: Pt) -> Pt {
    let (cx, cy) = (node.x, node.y);
    let (px, py) = (cx - p.0, cy - p.1);
    let det = (rx * rx * py * py + ry * ry * px * px).sqrt();
    let mut dx = ((rx * ry * px) / det).abs();
    if p.0 < cx {
        dx = -dx;
    }
    let mut dy = ((rx * ry * py) / det).abs();
    if p.1 < cy {
        dy = -dy;
    }
    (cx + dx, cy + dy)
}

/// `intersectLine`: where the segment `p1`–`p2` meets the line `q1`–`q2`, if they meet.
fn line(p1: Pt, p2: Pt, q1: Pt, q2: Pt) -> Option<Pt> {
    let same_sign = |a: f64, b: f64| a * b > 0.0;
    let a1 = p2.1 - p1.1;
    let b1 = p1.0 - p2.0;
    let c1 = p2.0 * p1.1 - p1.0 * p2.1;
    let r3 = a1 * q1.0 + b1 * q1.1 + c1;
    let r4 = a1 * q2.0 + b1 * q2.1 + c1;
    if r3 != 0.0 && r4 != 0.0 && same_sign(r3, r4) {
        return None;
    }
    let a2 = q2.1 - q1.1;
    let b2 = q1.0 - q2.0;
    let c2 = q2.0 * q1.1 - q1.0 * q2.1;
    let r1 = a2 * p1.0 + b2 * p1.1 + c2;
    let r2 = a2 * p2.0 + b2 * p2.1 + c2;
    let epsilon = 1e-6;
    if r1.abs() < epsilon && r2.abs() < epsilon && same_sign(r1, r2) {
        return None;
    }
    let denom = a1 * b2 - a2 * b1;
    if denom == 0.0 {
        return None;
    }
    Some(((b1 * c2 - b2 * c1) / denom, (a2 * c1 - a1 * c2) / denom))
}

/// `intersectPolygon`: the polygon's corner at its smallest coordinates is put at the node's
/// top left corner; the nearest crossing to `p`, or the node's centre when there is none.
pub fn polygon(node: Bounds, points: &[Pt], p: Pt) -> Pt {
    let (x1, y1) = (node.x, node.y);
    let min_x = points
        .iter()
        .fold(f64::INFINITY, |m, q| naiad_core::jsnum::min(m, q.0));
    let min_y = points
        .iter()
        .fold(f64::INFINITY, |m, q| naiad_core::jsnum::min(m, q.1));
    let left = x1 - node.width / 2.0 - min_x;
    let top = y1 - node.height / 2.0 - min_y;
    let mut hits: Vec<Pt> = Vec::new();
    for i in 0..points.len() {
        let a = points[i];
        let b = points[if i + 1 < points.len() { i + 1 } else { 0 }];
        if let Some(h) = line(
            (x1, y1),
            p,
            (left + a.0, top + a.1),
            (left + b.0, top + b.1),
        ) {
            hits.push(h);
        }
    }
    let dist = |q: &Pt| ((q.0 - p.0) * (q.0 - p.0) + (q.1 - p.1) * (q.1 - p.1)).sqrt();
    // `sort` with `<` (a stable merge sort in V8): the first of the nearest wins.
    let mut best: Option<Pt> = None;
    for h in hits {
        match best {
            Some(b) if dist(&h).partial_cmp(&dist(&b)) != Some(std::cmp::Ordering::Less) => {}
            _ => best = Some(h),
        }
    }
    best.unwrap_or((x1, y1))
}

/// `Math.min(Math.max(value, low), high)`.
fn clamp(v: f64, low: f64, high: f64) -> f64 {
    naiad_core::jsnum::min(naiad_core::jsnum::max(v, low), high)
}

/// `Math.sign`.
fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// The corner inset `faceProjectIntersect` keeps edges away from.
const CORNER_INSET: f64 = 8.0;

/// `faceProjectIntersect`, with the left face fixed or not.
fn face_project(node: Bounds, width: f64, height: f64, p: Pt, left: bool) -> Pt {
    let (cx, cy) = (node.x, node.y);
    let (hw, hh) = (width / 2.0, height / 2.0);
    let (dx, dy) = (p.0 - cx, p.1 - cy);
    let horizontal = left || dx.abs() * hh > dy.abs() * hw;
    let reach = |half: f64| {
        naiad_core::jsnum::max(0.0, half - naiad_core::jsnum::min(CORNER_INSET, half / 2.0))
    };
    if horizontal {
        let x = cx + if !left && dx >= 0.0 { hw } else { -hw };
        (x, clamp(p.1, cy - reach(hh), cy + reach(hh)))
    } else {
        let y = cy + if dy >= 0.0 { hh } else { -hh };
        (clamp(p.0, cx - reach(hw), cx + reach(hw)), y)
    }
}

/// `ringIntersect`.
fn ring(node: Bounds, diameter: f64, p: Pt) -> Pt {
    let (cx, cy) = (node.x, node.y);
    let radius = diameter / 2.0;
    let (dx, dy) = (p.0 - cx, p.1 - cy);
    let reach = radius * 0.85;
    let or1 = |v: f64| if v == 0.0 || v.is_nan() { 1.0 } else { v };
    if dy.abs() >= dx.abs() {
        let along = clamp(dx, -reach, reach);
        (
            cx + along,
            cy + sign(or1(dy)) * (radius * radius - along * along).sqrt(),
        )
    } else {
        let along = clamp(dy, -reach, reach);
        (
            cx + sign(or1(dx)) * (radius * radius - along * along).sqrt(),
            cy + along,
        )
    }
}

/// `faceCentreIntersect`.
fn face_centre(node: Bounds, width: f64, height: f64, p: Pt) -> Pt {
    let (cx, cy) = (node.x, node.y);
    let (hw, hh) = (width / 2.0, height / 2.0);
    let (dx, dy) = (p.0 - cx, p.1 - cy);
    if dx.abs() * hh > dy.abs() * hw {
        (cx + sign(dx) * hw, cy)
    } else {
        let d = if dy == 0.0 || dy.is_nan() { 1.0 } else { dy };
        (cx, cy + sign(d) * hh)
    }
}

impl Intersect {
    /// `node.intersect(point)`.
    pub fn at(&self, node: Bounds, p: Pt) -> Pt {
        match self {
            Self::Rect => rect(node, p),
            Self::Circle(r) => ellipse(node, *r, *r, p),
            Self::HalfWidthCircle(fallback) => {
                let w = if node.width.is_nan() {
                    *fallback
                } else {
                    node.width
                };
                ellipse(node, w / 2.0, w / 2.0, p)
            }
            Self::Polygon(points) => polygon(node, points, p),
            Self::Diamond => {
                let s = node.width;
                let pts = [
                    (s / 2.0, 0.0),
                    (s, -s / 2.0),
                    (s / 2.0, -s),
                    (0.0, -s / 2.0),
                ];
                polygon(node, &pts, p)
            }
            Self::Cylinder { rx, ry } => {
                let (rx, ry) = (*rx, *ry);
                let mut pos = rect(node, p);
                let x = pos.0 - node.x;
                if rx != 0.0
                    && (x.abs() < node.width / 2.0
                        || (x.abs() == node.width / 2.0
                            && (pos.1 - node.y).abs() > node.height / 2.0 - ry))
                {
                    let mut y = ry * ry * (1.0 - (x * x) / (rx * rx));
                    if y > 0.0 {
                        y = y.sqrt();
                    }
                    y = ry - y;
                    if p.1 - node.y > 0.0 {
                        y = -y;
                    }
                    pos.1 += y;
                }
                pos
            }
            Self::TiltedCylinder { rx, ry } => {
                let (rx, ry) = (*rx, *ry);
                let mut pos = rect(node, p);
                let y = pos.1 - node.y;
                if ry != 0.0
                    && (y.abs() < node.height / 2.0
                        || (y.abs() == node.height / 2.0
                            && (pos.0 - node.x).abs() > node.width / 2.0 - rx))
                {
                    let mut x = rx * rx * (1.0 - (y * y) / (ry * ry));
                    if x != 0.0 {
                        x = x.abs().sqrt();
                    }
                    x = rx - x;
                    if p.0 - node.x > 0.0 {
                        x = -x;
                    }
                    pos.0 += x;
                }
                pos
            }
            Self::Icon {
                width,
                height,
                label_w,
                label_h,
                label_padding,
                top,
                labelled,
            } => {
                if !labelled {
                    return rect(node, p);
                }
                let (dx, dy, nh) = (node.x, node.y, node.height);
                let (w, h, bw, bh, lp) = (*width, *height, *label_w, *label_h, *label_padding);
                let pts = if *top {
                    [
                        (dx - bw / 2.0, dy - nh / 2.0),
                        (dx + bw / 2.0, dy - nh / 2.0),
                        (dx + bw / 2.0, dy - nh / 2.0 + bh + lp),
                        (dx + w / 2.0, dy - nh / 2.0 + bh + lp),
                        (dx + w / 2.0, dy + nh / 2.0),
                        (dx - w / 2.0, dy + nh / 2.0),
                        (dx - w / 2.0, dy - nh / 2.0 + bh + lp),
                        (dx - bw / 2.0, dy - nh / 2.0 + bh + lp),
                    ]
                } else {
                    [
                        (dx - w / 2.0, dy - nh / 2.0),
                        (dx + w / 2.0, dy - nh / 2.0),
                        (dx + w / 2.0, dy - nh / 2.0 + h),
                        (dx + bw / 2.0, dy - nh / 2.0 + h),
                        (dx + bw / 2.0 / 2.0, dy + nh / 2.0),
                        (dx - bw / 2.0, dy + nh / 2.0),
                        (dx - bw / 2.0, dy - nh / 2.0 + h),
                        (dx - w / 2.0, dy - nh / 2.0 + h),
                    ]
                };
                polygon(node, &pts, p)
            }
            Self::Face { w, h, left } => face_project(node, *w, *h, p, *left),
            Self::Ring(d) => ring(node, *d, p),
            Self::FaceCentre { w, h } => face_centre(node, *w, *h, p),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: Bounds = Bounds {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
    };

    #[test]
    fn rect_meets_the_border() {
        assert_eq!(rect(B, (200.0, 0.0)), (50.0, 0.0));
        assert_eq!(rect(B, (0.0, -100.0)), (0.0, -20.0));
    }

    #[test]
    fn polygon_matches_rect_for_a_box() {
        let pts = [(0.0, 0.0), (100.0, 0.0), (100.0, 40.0), (0.0, 40.0)];
        assert_eq!(polygon(B, &pts, (200.0, 0.0)), (50.0, 0.0));
        // No crossing: the centre.
        assert_eq!(polygon(B, &[], (200.0, 0.0)), (0.0, 0.0));
    }
}
