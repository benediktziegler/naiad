// Ported from @mermaid-js/diagram-usecase 13.0.0-alpha.1, `src/layout/clip.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Edge ends on an oval use case moved from its box onto the oval.

use std::collections::{HashMap, HashSet};

use naiad_core::layout::{Axis, LayoutModel, LayoutModelNode, RoutePoint};

use super::Prepared;

/// An oval: centre and radii.
#[derive(Debug, Clone, Copy)]
pub struct Oval {
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
}

/// The oval a placed node's box holds.
pub fn oval_of(n: &LayoutModelNode) -> Oval {
    Oval {
        cx: n.x,
        cy: n.y,
        rx: n.width / 2.0,
        ry: n.height / 2.0,
    }
}

/// `(x − cx)² / rx² + (y − cy)² / ry²`: 1 on the oval, below 1 inside it.
fn level(o: Oval, p: &RoutePoint) -> f64 {
    let u = (p.x - o.cx) / o.rx;
    let v = (p.y - o.cy) / o.ry;
    u * u + v * v
}

fn axis_of(from: &RoutePoint, to: (f64, f64)) -> Axis {
    if (to.0 - from.x).abs() >= (to.1 - from.y).abs() {
        Axis::H
    } else {
        Axis::V
    }
}

fn same(a: &RoutePoint, b: &RoutePoint) -> bool {
    a.x == b.x && a.y == b.y
}

/// How near 0 a step along a segment counts as no step.
const NO_STEP: f64 = 1e-9;

struct Cut {
    keep: usize,
    hit: Option<(f64, f64)>,
    stepped: bool,
}

/// From the last point outside the oval, along the line through the point after it, to where
/// that line enters the oval. `None` when nothing changes.
fn cut(seq: &[RoutePoint], o: Oval) -> Option<Cut> {
    if !(o.rx > 0.0 && o.ry > 0.0 && o.rx.is_finite() && o.ry.is_finite()) || seq.is_empty() {
        return None;
    }
    let mut end = seq.len() - 1;
    while end > 0 && same(&seq[end - 1], &seq[end]) {
        end -= 1;
    }
    let mut k = end as isize - 1;
    while k >= 0 && level(o, &seq[k as usize]) < 1.0 {
        k -= 1;
    }
    if k < 0 {
        return None;
    }
    let k = k as usize;
    let a = &seq[k];
    let b = &seq[k + 1];
    let u = (a.x - o.cx) / o.rx;
    let v = (a.y - o.cy) / o.ry;
    let du = (b.x - a.x) / o.rx;
    let dv = (b.y - a.y) / o.ry;
    let qa = du * du + dv * dv;
    let qb = 2.0 * (u * du + v * dv);
    let qc = u * u + v * v - 1.0;
    let disc = qb * qb - 4.0 * qa * qc;
    if disc >= 0.0 {
        let s = (-qb - disc.sqrt()) / (2.0 * qa);
        if s >= -NO_STEP {
            if s <= NO_STEP {
                return Some(Cut {
                    keep: k + 1,
                    hit: None,
                    stepped: false,
                });
            }
            return Some(Cut {
                keep: k + 1,
                hit: Some((a.x + s * (b.x - a.x), a.y + s * (b.y - a.y))),
                stepped: false,
            });
        }
    }
    // The line runs past the oval, so `b` is the end, left outside: one step toward the centre.
    let r = level(o, b).sqrt();
    if r == 0.0 {
        return None;
    }
    Some(Cut {
        keep: k + 2,
        hit: Some((o.cx + (b.x - o.cx) / r, o.cy + (b.y - o.cy) / r)),
        stepped: true,
    })
}

/// The route with its last point on the oval.
fn clip_last(points: Vec<RoutePoint>, o: Oval) -> Vec<RoutePoint> {
    let Some(c) = cut(&points, o) else {
        return points;
    };
    let mut kept = points[..c.keep.min(points.len())].to_vec();
    let Some(hit) = c.hit else {
        return kept;
    };
    let Some(from) = kept.last().copied() else {
        return kept;
    };
    let axis = if c.stepped {
        axis_of(&from, hit)
    } else {
        points[c.keep].axis
    };
    kept.push(RoutePoint {
        x: hit.0,
        y: hit.1,
        axis,
    });
    kept
}

/// The route with its first point on the oval.
fn clip_first(points: Vec<RoutePoint>, o: Oval) -> Vec<RoutePoint> {
    let reversed: Vec<RoutePoint> = points.iter().rev().copied().collect();
    let Some(c) = cut(&reversed, o) else {
        return points;
    };
    let n = points.len();
    let first = n.saturating_sub(c.keep);
    let kept = &points[first..];
    if c.stepped {
        let Some(hit) = c.hit else {
            return points;
        };
        let b = kept[0];
        let axis = axis_of(
            &RoutePoint {
                x: hit.0,
                y: hit.1,
                axis: b.axis,
            },
            (b.x, b.y),
        );
        let mut out = vec![
            RoutePoint {
                x: hit.0,
                y: hit.1,
                axis,
            },
            RoutePoint { axis, ..b },
        ];
        out.extend_from_slice(&kept[1..]);
        return out;
    }
    let Some(hit) = c.hit else {
        let a = kept[0];
        let mut out = vec![RoutePoint {
            axis: kept.get(1).map_or(a.axis, |r| r.axis),
            ..a
        }];
        out.extend_from_slice(&kept[1..]);
        return out;
    };
    let axis = if first == 1 {
        points[0].axis
    } else {
        kept[0].axis
    };
    let mut out = vec![RoutePoint {
        x: hit.0,
        y: hit.1,
        axis,
    }];
    out.extend_from_slice(kept);
    out
}

/// The model with every edge end on an oval node moved onto the oval.
pub fn clip_to_ovals(mut model: LayoutModel, prepared: &Prepared<'_>) -> LayoutModel {
    let oval_ids: HashSet<&str> = prepared
        .nodes
        .iter()
        .filter(|v| v.is_oval())
        .map(|v| v.id.as_str())
        .collect();
    let ovals: HashMap<String, Oval> = model
        .nodes
        .iter()
        .filter(|n| oval_ids.contains(n.id.as_str()))
        .map(|n| (n.id.clone(), oval_of(n)))
        .collect();
    let ends: HashMap<&str, (&str, &str)> = prepared
        .edges
        .iter()
        .map(|e| (e.id.as_str(), (e.source.as_str(), e.target.as_str())))
        .collect();
    for placed in &mut model.edges {
        let Some(&(source, target)) = ends.get(placed.id.as_str()) else {
            continue;
        };
        let mut points = std::mem::take(&mut placed.points);
        if let Some(t) = ovals.get(target) {
            points = clip_last(points, *t);
        }
        if let Some(s) = ovals.get(source) {
            points = clip_first(points, *s);
        }
        placed.points = points;
    }
    model
}
