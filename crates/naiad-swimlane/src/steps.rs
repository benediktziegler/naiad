// Ported from mermaid 12.3.0, `src/rendering-util/rendering-elements/edgeStepAnimation.ts`
// (`getEdgeStepTiming`, `toAnimationId`, `pathStartTranslate`, `pointAlongPolyline`,
// `roomAround`, `besideThePath`, `chooseBadgePosition`, `arrowheadObstacle`,
// `collectBadgeObstacles`, `insertEdgeStepDot`, `insertEdgeStepBadge`,
// `placeQueuedStepBadges`) and `src/rendering-util/edgeStep.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Edge steps (`e1@{ step: 1 }`): a dot that runs along the edge in its turn, a highlight of
//! the edge while it runs, and (with `flowchart.stepNumbers`) a numbered badge beside it,
//! placed where it covers no node, label or arrowhead.

use naiad_core::jsnum::to_string as num;

use crate::layout::P;
use crate::scene::{El, Kind};

const FRACTIONS: [f64; 9] = [0.25, 0.35, 0.15, 0.65, 0.75, 0.5, 0.85, 0.1, 0.9];
/// `STEP_BADGE_RADIUS`.
pub const BADGE_RADIUS: f64 = 9.0;
const BADGE_GAP: f64 = 2.0;
const ARROWHEAD_LENGTH: f64 = 12.0;
const ARROWHEAD_HALF_WIDTH: f64 = 6.0;
const BADGE_OFFSET: f64 = 14.0;
const TANGENT_STEP: f64 = 0.01;
/// `STEP_DOT_RADIUS`.
pub const DOT_RADIUS: f64 = 4.0;

/// An edge's step, as the DB hands it on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    /// Its turn (a whole number from 1).
    pub step: f64,
    /// The last turn of the diagram.
    pub count: f64,
    /// The seconds a turn takes.
    pub duration: f64,
    /// Whether it gets a numbered badge.
    pub badge: bool,
}

/// A box the badge keeps clear of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Obstacle {
    x: f64,
    y: f64,
    half_width: f64,
    half_height: f64,
}

/// `toAnimationId`.
fn animation_id(value: &str) -> String {
    let mut s = String::from("step_");
    for c in value.chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else {
            s.push_str(&format!("_{:x}_", c as u32));
        }
    }
    s
}

/// `pathStartTranslate`: `translate(x,y) ` of the path's first point, as written.
fn start_translate(d: &str) -> String {
    let t = d.trim();
    let Some(rest) = t.strip_prefix(['m', 'M']) else {
        return String::new();
    };
    let rest = rest.trim_start();
    let token = |s: &str| -> usize {
        s.char_indices()
            .find(|&(i, c)| !(c.is_ascii_digit() || c == '.' || c == 'e' || (i == 0 && c == '-')))
            .map_or(s.len(), |(i, _)| i)
    };
    let a = token(rest);
    if a == 0 || rest[..a] == *"-" {
        return String::new();
    }
    let after = &rest[a..];
    let sep = after
        .char_indices()
        .find(|&(_, c)| !(c.is_whitespace() || c == ','))
        .map_or(after.len(), |(i, _)| i);
    if sep == 0 {
        return String::new();
    }
    let b_str = &after[sep..];
    let b = token(b_str);
    if b == 0 || b_str[..b] == *"-" {
        return String::new();
    }
    format!("translate({},{}) ", &rest[..a], &b_str[..b])
}

/// The dot and the highlight of a step edge (`insertEdgeStepDot`), after the edge's path.
pub fn marks(step: &Step, d: &str, diagram: &str, edge: &str, color: Option<&str>) -> Vec<El> {
    if d.is_empty() {
        return Vec::new();
    }
    let count = step.count.max(step.step);
    let (begin, dur, gap) = (
        (step.step - 1.0) * step.duration,
        step.duration,
        (count - 1.0) * step.duration,
    );
    let motion = animation_id(&format!("{diagram}-{edge}-step"));
    let parked = format!("{}scale(0)", start_translate(d));
    let fill = color.map(|c| {
        c.strip_prefix("stroke:")
            .unwrap_or(c)
            .trim_start()
            .to_owned()
    });
    let mut highlight = El::new(Kind::Path(d.to_owned()), "edge-step-highlight")
        .attr("parked", parked.clone())
        .attr("data-step", num(step.step))
        .attr("motion-id", motion.clone())
        .attr("motion-dur", format!("{}s", num(dur)));
    if let Some(f) = &fill {
        highlight.set("step-color", f.clone());
    }
    let mut dot = El::new(
        Kind::Circle {
            cx: 0.0,
            cy: 0.0,
            r: DOT_RADIUS,
        },
        "edge-step-dot",
    )
    .attr("parked", parked)
    .attr("data-step", num(step.step))
    .attr("motion-id", motion.clone())
    .attr("motion-dur", format!("{}s", num(dur)))
    .attr("motion-path", d.to_owned())
    .attr(
        "motion-begin",
        format!("{}s;{motion}.end+{}s", num(begin), num(gap)),
    );
    if let Some(f) = fill {
        dot.set("step-color", f);
    }
    vec![highlight, dot]
}

/// `pointAlongPolyline`.
fn along(points: &[P], fraction: f64) -> Option<P> {
    let valid: Vec<P> = points
        .iter()
        .copied()
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .collect();
    let last = *valid.last()?;
    let lengths: Vec<f64> = valid
        .windows(2)
        .map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y))
        .collect();
    let mut remaining = lengths.iter().sum::<f64>() * fraction;
    for (i, &l) in lengths.iter().enumerate() {
        if remaining <= l && l > 0.0 {
            let r = remaining / l;
            let (a, b) = (valid[i], valid[i + 1]);
            return Some(P::new(a.x + (b.x - a.x) * r, a.y + (b.y - a.y) * r));
        }
        remaining -= l;
    }
    Some(last)
}

fn room(p: P, obstacles: &[Obstacle]) -> f64 {
    obstacles.iter().fold(f64::INFINITY, |m, o| {
        let dx = ((p.x - o.x).abs() - o.half_width).max(0.0);
        let dy = ((p.y - o.y).abs() - o.half_height).max(0.0);
        naiad_core::jsnum::min(m, dx.hypot(dy) - BADGE_RADIUS)
    })
}

fn beside(points: &[P], fraction: f64) -> Vec<P> {
    let (Some(p), Some(before), Some(after)) = (
        along(points, fraction),
        along(points, (fraction - TANGENT_STEP).max(0.0)),
        along(points, (fraction + TANGENT_STEP).min(1.0)),
    ) else {
        return Vec::new();
    };
    let len = (after.x - before.x).hypot(after.y - before.y);
    if len == 0.0 {
        return Vec::new();
    }
    let n = P::new(-(after.y - before.y) / len, (after.x - before.x) / len);
    [1.0, -1.0]
        .iter()
        .map(|s| P::new(p.x + n.x * BADGE_OFFSET * s, p.y + n.y * BADGE_OFFSET * s))
        .collect()
}

/// `chooseBadgePosition`, sampling the edge's points.
fn position(points: &[P], obstacles: &[Obstacle]) -> Option<P> {
    let candidates = FRACTIONS.iter().map(|&f| along(points, f)).chain(
        FRACTIONS
            .iter()
            .flat_map(|&f| beside(points, f).into_iter().map(Some)),
    );
    let mut best = None;
    let mut best_room = f64::NEG_INFINITY;
    for p in candidates.flatten() {
        if !p.x.is_finite() || !p.y.is_finite() {
            continue;
        }
        let r = room(p, obstacles);
        if r >= BADGE_GAP {
            return Some(p);
        }
        if r > best_room {
            best = Some(p);
            best_room = r;
        }
    }
    best
}

/// `arrowheadObstacle`.
fn arrowhead(tip: P, from: P) -> Obstacle {
    let len = (tip.x - from.x).hypot(tip.y - from.y);
    if len == 0.0 {
        return Obstacle {
            x: tip.x,
            y: tip.y,
            half_width: ARROWHEAD_LENGTH,
            half_height: ARROWHEAD_LENGTH,
        };
    }
    let (ax, ay) = ((tip.x - from.x) / len, (tip.y - from.y) / len);
    let half = ARROWHEAD_LENGTH / 2.0;
    Obstacle {
        x: tip.x - ax * half,
        y: tip.y - ay * half,
        half_width: ax.abs() * half + ay.abs() * ARROWHEAD_HALF_WIDTH,
        half_height: ay.abs() * half + ax.abs() * ARROWHEAD_HALF_WIDTH,
    }
}

/// `collectBadgeObstacles`: the boxes of the translated nodes and edge labels in `root`
/// (offset by the translates around them), and the arrowheads of the edges (by their
/// points, `edges`, and whether each has a start and an end marker).
pub fn obstacles(root: &El, edges: &[(&[P], bool, bool)]) -> Vec<Obstacle> {
    fn walk(el: &El, offset: (f64, f64), out: &mut Vec<Obstacle>) {
        let here = el.at.map_or(offset, |(x, y)| (offset.0 + x, offset.1 + y));
        if matches!(el.kind, Kind::G)
            && (el.has_class("node") || el.has_class("edgeLabel"))
            && el.at.is_some_and(|(x, y)| x.is_finite() && y.is_finite())
            && let Some(b) = el.bbox()
        {
            let (w, h) = (b[2] - b[0], b[3] - b[1]);
            out.push(Obstacle {
                x: here.0 + b[0] + w / 2.0,
                y: here.1 + b[1] + h / 2.0,
                half_width: w / 2.0,
                half_height: h / 2.0,
            });
        }
        for c in &el.children {
            walk(c, here, out);
        }
    }
    let mut out = Vec::new();
    walk(root, (0.0, 0.0), &mut out);
    for &(points, start, end) in edges {
        let pts: Vec<P> = points
            .iter()
            .copied()
            .filter(|p| p.x.is_finite() && p.y.is_finite())
            .collect();
        let Some(last) = pts.len().checked_sub(1) else {
            continue;
        };
        if start {
            out.push(arrowhead(pts[0], pts[1.min(last)]));
        }
        if end {
            out.push(arrowhead(pts[last], pts[last.saturating_sub(1)]));
        }
    }
    out
}

/// `insertEdgeStepBadge`: the badge of a step, placed along `points` clear of `obstacles`
/// (which it then joins).
pub fn badge(
    step: &Step,
    points: &[P],
    obstacles: &mut Vec<Obstacle>,
    color: Option<&str>,
) -> Option<El> {
    if !step.badge {
        return None;
    }
    let p = position(points, obstacles)?;
    let mut g = El::g("edge-step-badge").attr("data-step", num(step.step));
    if let Some(c) = color {
        let c = c.strip_prefix("stroke:").unwrap_or(c).trim();
        if !c.is_empty() {
            g.set("step-color", c.to_owned());
        }
    }
    g.at = Some((p.x, p.y));
    g.children.push(El::new(
        Kind::Circle {
            cx: 0.0,
            cy: 0.0,
            r: BADGE_RADIUS,
        },
        "",
    ));
    g.children.push(El::new(
        Kind::Unmeasured {
            tag: "text",
            text: num(step.step),
        },
        "",
    ));
    obstacles.push(Obstacle {
        x: p.x,
        y: p.y,
        half_width: BADGE_RADIUS,
        half_height: BADGE_RADIUS,
    });
    Some(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_animations() {
        assert_eq!(
            animation_id("naiad-e 1-step"),
            "step_naiad_2d_e_20_1_2d_step"
        );
        assert_eq!(start_translate("M112,0L437,0"), "translate(112,0) ");
        assert_eq!(start_translate("  m -1.5 2e3 L"), "translate(-1.5,2e3) ");
        assert_eq!(start_translate("L1,2"), "");
    }

    #[test]
    fn places_badges_beside_obstacles() {
        let pts = [P::new(0.0, 0.0), P::new(100.0, 0.0)];
        let mut obs = Vec::new();
        let step = Step {
            step: 1.0,
            count: 1.0,
            duration: 1.0,
            badge: true,
        };
        let b = badge(&step, &pts, &mut obs, None).unwrap();
        assert_eq!(b.at, Some((25.0, 0.0)));
        let b = badge(&step, &pts, &mut obs, None).unwrap();
        assert_eq!(b.at, Some((65.0, 0.0)));
    }
}
