// Ported from @mermaid-js/diagram-flowchart 13.0.0, `src/render/step.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Step edges (`@{ step }`): the highlight and the travelling dot of an edge drawn step by
//! step, and the numbered badges of `flowchart.stepNumbers` placed beside the edges.

use naiad_core::svg::{Attrs, PathBuilder, SvgWriter, Value, format_key_list, translate};
use naiad_core::text::{Font, Measurer, Style};
use naiad_core::theme::Theme;

use naiad_core::layout::{LayoutModelEdge, LayoutModelNode, RoutePoint};

use super::{EdgeGeom, Prepared};
use crate::model::FlowModel;
use std::collections::HashMap;

/// `flowchart.stepDuration` when unset or not a positive number, in seconds.
const STEP_DURATION_DEFAULT: f64 = 1.0;
const STEP_HIGHLIGHT_WIDTH: f64 = 4.0;
const STEP_HIGHLIGHT_OPACITY: f64 = 0.6;
const STEP_DOT_RADIUS: f64 = 4.0;
const STEP_BADGE_RADIUS: f64 = 9.0;
/// The badge number's font size in px.
pub const STEP_BADGE_FONT_SIZE: f64 = 11.0;
const STEP_BADGE_TEXT_PAD: f64 = 2.5;
const STEP_BADGE_PILL_PAD: f64 = 4.0;
const STEP_BADGE_GAP: f64 = 2.0;
const STEP_BADGE_OFFSETS: [f64; 4] = [14.0, 24.0, 34.0, 44.0];
const STEP_ARROWHEAD_LENGTH: f64 = 12.0;
const STEP_ARROWHEAD_HALF_WIDTH: f64 = 6.0;
const STEP_TANGENT_STEP: f64 = 0.01;
const STEP_BADGE_FRACTIONS: [f64; 9] = [0.25, 0.35, 0.15, 0.65, 0.75, 0.5, 0.85, 0.1, 0.9];

/// The largest integer a JavaScript number holds exactly (`Number.isSafeInteger`).
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

/// A step as the model keeps it: a safe integer above 0.
pub fn safe_step(step: Option<f64>) -> Option<u64> {
    let s = step?;
    (s.fract() == 0.0 && s > 0.0 && s <= MAX_SAFE).then_some(s as u64)
}

/// The highest step across the model's edges, or 0 (`stepCountOf`).
pub fn step_count(model: &FlowModel) -> u64 {
    model
        .edges
        .iter()
        .filter_map(|e| safe_step(e.step))
        .max()
        .unwrap_or(0)
}

/// `flowchart.stepDuration` in seconds (`stepDurationOf`).
pub fn step_duration(value: Option<&serde_json::Value>) -> f64 {
    match value.and_then(serde_json::Value::as_f64) {
        Some(v) if v.is_finite() && v > 0.0 => v,
        _ => STEP_DURATION_DEFAULT,
    }
}

/// The animation timing of one step among `count` steps.
struct Timing {
    dur: f64,
    motion: Option<(Vec<f64>, Vec<f64>)>,
    opacity: Option<(Vec<f64>, Vec<f64>)>,
}

fn timing(step: u64, count: u64, step_duration: f64) -> Timing {
    let n = count.max(step);
    let raw = n as f64 * step_duration;
    let dur = if raw.is_finite() && raw > 0.0 {
        raw
    } else {
        n as f64
    };
    if n == 1 {
        return Timing {
            dur,
            motion: None,
            opacity: None,
        };
    }
    let nf = n as f64;
    let t0 = (step as f64 - 1.0) / nf;
    let t1 = step as f64 / nf;
    if step == 1 {
        return Timing {
            dur,
            motion: Some((vec![0.0, 1.0, 1.0], vec![0.0, t1, 1.0])),
            opacity: Some((vec![1.0, 0.0], vec![0.0, t1])),
        };
    }
    if step == n {
        return Timing {
            dur,
            motion: Some((vec![0.0, 0.0, 1.0], vec![0.0, t0, 1.0])),
            opacity: Some((vec![0.0, 1.0], vec![0.0, t0])),
        };
    }
    Timing {
        dur,
        motion: Some((vec![0.0, 0.0, 1.0, 1.0], vec![0.0, t0, t1, 1.0])),
        opacity: Some((vec![0.0, 1.0, 0.0], vec![0.0, t0, t1])),
    }
}

/// `;`-joined numbers, as the SVG lists of `values`, `keyTimes` and `keyPoints` are written:
/// upstream's `formatKeyList`.
fn list(values: &[f64]) -> Value {
    Value::Str(format_key_list(values))
}

/// The numbers of one path command's argument list (`RE_NUM`).
fn numbers(text: &str) -> Vec<f64> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_digit() || (c == b'-' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let start = i;
            if c == b'-' {
                i += 1;
            }
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < b.len() && b[i] == b'.' && b[i + 1].is_ascii_digit() {
                i += 1;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if i < b.len() && b[i] == b'e' {
                let mut j = i + 1;
                if j < b.len() && (b[j] == b'-' || b[j] == b'+') {
                    j += 1;
                }
                if j < b.len() && b[j].is_ascii_digit() {
                    while j < b.len() && b[j].is_ascii_digit() {
                        j += 1;
                    }
                    i = j;
                }
            }
            out.push(naiad_core::jsnum::parse_number(&text[start..i]));
        } else {
            i += 1;
        }
    }
    out
}

/// The path translated so it starts at (0, 0), and the origin it was moved by (`relativePath`).
fn relative_path(d: &str) -> (f64, f64, String) {
    let mut segs: Vec<(u8, Vec<f64>)> = Vec::new();
    let bytes = d.as_bytes();
    let mut starts: Vec<usize> = bytes
        .iter()
        .enumerate()
        .filter(|(_, c)| b"MLCQAZ".contains(*c))
        .map(|(i, _)| i)
        .collect();
    starts.push(d.len());
    for w in starts.windows(2) {
        let cmd = bytes[w[0]];
        segs.push((cmd, numbers(&d[w[0] + 1..w[1]])));
    }
    let (mut x0, mut y0) = (0.0, 0.0);
    if let Some((_, n)) = segs.first()
        && n.len() >= 2
    {
        x0 = n[0];
        y0 = n[1];
    }
    let mut p = PathBuilder::new();
    for (cmd, n) in &segs {
        let g = |i: usize| n.get(i).copied().unwrap_or(f64::NAN);
        match cmd {
            b'M' => p = p.move_to(g(0) - x0, g(1) - y0),
            b'L' => p = p.line_to(g(0) - x0, g(1) - y0),
            b'C' => {
                p = p.curve_to(
                    g(0) - x0,
                    g(1) - y0,
                    g(2) - x0,
                    g(3) - y0,
                    g(4) - x0,
                    g(5) - y0,
                );
            }
            b'Q' => p = p.quad_to(g(0) - x0, g(1) - y0, g(2) - x0, g(3) - y0),
            b'A' => {
                p = p.arc_to(
                    g(0),
                    g(1),
                    g(2),
                    g(3) != 0.0,
                    g(4) != 0.0,
                    g(5) - x0,
                    g(6) - y0,
                );
            }
            _ => p = p.close(),
        }
    }
    (x0, y0, p.done())
}

/// An opacity attribute's value, clamped to 0..1 (`parseOpacity`).
fn parse_opacity(value: Option<&str>) -> Option<f64> {
    let s = value?.trim();
    let n = match s.strip_suffix('%') {
        Some(p) => naiad_core::jsnum::parse_number(p) / 100.0,
        None => naiad_core::jsnum::parse_number(s),
    };
    n.is_finite().then(|| n.clamp(0.0, 1.0))
}

/// One step edge: its highlight and travelling dot, written inside the edge's group.
pub struct StepMarks<'a> {
    pub step: u64,
    pub count: u64,
    pub step_duration: f64,
    pub d: &'a str,
    pub color: &'a str,
    pub scope: &'a str,
    pub opacity: Option<&'a str>,
    pub stroke_opacity: Option<&'a str>,
}

/// Writes the highlight stroke and travelling dot for a step edge (`drawStepMarks`).
pub fn draw_step_marks(w: &mut SvgWriter, m: &StepMarks<'_>) {
    let (x0, y0, path) = relative_path(m.d);
    let t = timing(m.step, m.count, m.step_duration);
    let op = parse_opacity(m.opacity);
    let sop = parse_opacity(m.stroke_opacity);
    let group = (op.is_some() || sop.is_some()).then(|| op.unwrap_or(1.0) * sop.unwrap_or(1.0));
    if let Some(o) = group {
        w.open("g", &[("opacity", Some(Value::Num(o)))]);
    }
    let fade = t.opacity.as_ref().map(|(values, key_times)| {
        Attrs::new()
            .with("attributeName", Value::from("opacity"))
            .with("values", list(values))
            .with("keyTimes", list(key_times))
            .with("calcMode", Value::from("discrete"))
            .with("dur", Value::Num(t.dur))
            .with("repeatCount", Value::from("indefinite"))
    });
    let step = Value::Num(m.step as f64);
    let scope = Value::Str(m.scope.to_owned());
    let hidden = fade.is_some().then_some(Value::Num(0.0));
    let highlight = Attrs::new()
        .with("class", Value::from("edge-step-highlight"))
        .with("aria-hidden", Value::from("true"))
        .with("d", Value::from(m.d))
        .with("fill", Value::from("none"))
        .with("stroke", Value::from(m.color))
        .with("stroke-width", Value::Num(STEP_HIGHLIGHT_WIDTH))
        .with("stroke-linecap", Value::from("round"))
        .with("stroke-opacity", Value::Num(STEP_HIGHLIGHT_OPACITY))
        .with("opacity", hidden.clone())
        .with("pointer-events", Value::from("none"))
        .with("data-step", step.clone())
        .with("data-p", scope.clone());
    match &fade {
        Some(f) => {
            w.open("path", &highlight.0);
            w.leaf("animate", &f.0);
            w.close();
        }
        None => w.leaf("path", &highlight.0),
    }
    let dot = Attrs::new()
        .with("class", Value::from("edge-step-dot"))
        .with("aria-hidden", Value::from("true"))
        .with("cx", Value::Num(x0))
        .with("cy", Value::Num(y0))
        .with("r", Value::Num(STEP_DOT_RADIUS))
        .with("fill", Value::from(m.color))
        .with("stroke", Value::from("none"))
        .with("opacity", hidden)
        .with("data-step", step)
        .with("data-p", scope);
    w.open("circle", &dot.0);
    let mut motion = Attrs::new().with("path", Value::Str(path));
    if let Some((key_points, key_times)) = &t.motion {
        motion = motion
            .with("keyPoints", list(key_points))
            .with("keyTimes", list(key_times))
            .with("calcMode", Value::from("linear"));
    }
    let motion = motion
        .with("dur", Value::Num(t.dur))
        .with("repeatCount", Value::from("indefinite"));
    w.leaf("animateMotion", &motion.0);
    if let Some(f) = &fade {
        w.leaf("animate", &f.0);
    }
    w.close();
    if group.is_some() {
        w.close();
    }
}

/// A point of the drawing, in px.
#[derive(Debug, Clone, Copy)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

/// A box the badges keep clear of: its centre and half sizes.
#[derive(Debug, Clone, Copy)]
struct Obstacle {
    x: f64,
    y: f64,
    half_w: f64,
    half_h: f64,
}

/// A badge: its step, centre, the half width of its pill and its colours.
#[derive(Debug, Clone)]
pub struct Badge {
    pub step: u64,
    pub x: f64,
    pub y: f64,
    pub half_w: f64,
    pub fill: String,
    pub text_color: String,
}

/// The point a fraction of the way along a polyline (`pointAlong`).
fn point_along(pts: &[Pt], fraction: f64) -> Option<Pt> {
    match pts {
        [] => None,
        [p] => Some(*p),
        _ => {
            let lens: Vec<f64> = pts
                .windows(2)
                .map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y))
                .collect();
            let total: f64 = lens.iter().sum();
            let mut rem = total * fraction;
            for (i, len) in lens.iter().enumerate() {
                if rem <= *len && *len > 0.0 {
                    let ratio = rem / len;
                    let (a, b) = (pts[i], pts[i + 1]);
                    return Some(Pt {
                        x: a.x + (b.x - a.x) * ratio,
                        y: a.y + (b.y - a.y) * ratio,
                    });
                }
                rem -= len;
            }
            pts.last().copied()
        }
    }
}

/// The clear room around a point for a badge of `half_w`: the smallest gap to any obstacle.
fn room_around(p: Pt, half_w: f64, obstacles: &[Obstacle]) -> f64 {
    let mut best = f64::INFINITY;
    for o in obstacles {
        let dx = (p.x - o.x).abs() - o.half_w - half_w;
        let dy = (p.y - o.y).abs() - o.half_h - STEP_BADGE_RADIUS;
        let dist = if dx > 0.0 && dy > 0.0 {
            dx.hypot(dy)
        } else {
            dx.max(dy)
        };
        if dist < best {
            best = dist;
        }
    }
    best
}

/// The two points beside the route at a fraction, `offset` px to either side (`besidePath`).
fn beside_path(pts: &[Pt], fraction: f64, offset: f64) -> Vec<Pt> {
    let (Some(p), Some(before), Some(after)) = (
        point_along(pts, fraction),
        point_along(pts, (fraction - STEP_TANGENT_STEP).max(0.0)),
        point_along(pts, (fraction + STEP_TANGENT_STEP).min(1.0)),
    ) else {
        return Vec::new();
    };
    let len = (after.x - before.x).hypot(after.y - before.y);
    if len == 0.0 {
        return Vec::new();
    }
    let nx = -(after.y - before.y) / len;
    let ny = (after.x - before.x) / len;
    vec![
        Pt {
            x: p.x + nx * offset,
            y: p.y + ny * offset,
        },
        Pt {
            x: p.x - nx * offset,
            y: p.y - ny * offset,
        },
    ]
}

/// The badge position: the first candidate with room, else the one with the most room if it
/// has none to spare (`chooseBadgePosition`).
fn choose_badge_position(pts: &[Pt], half_w: f64, obstacles: &[Obstacle]) -> Option<Pt> {
    let candidates = STEP_BADGE_FRACTIONS
        .iter()
        .map(|f| point_along(pts, *f).into_iter().collect::<Vec<_>>())
        .chain(STEP_BADGE_OFFSETS.iter().flat_map(|off| {
            STEP_BADGE_FRACTIONS
                .iter()
                .map(move |f| beside_path(pts, *f, *off))
        }))
        .flatten();
    let mut best: Option<Pt> = None;
    let mut best_room = f64::NEG_INFINITY;
    for pt in candidates {
        if !pt.x.is_finite() || !pt.y.is_finite() {
            continue;
        }
        let room = room_around(pt, half_w, obstacles);
        if room >= STEP_BADGE_GAP {
            return Some(pt);
        }
        if room > best_room {
            best = Some(pt);
            best_room = room;
        }
    }
    if best_room >= 0.0 { best } else { None }
}

/// The box an arrowhead at `tip` pointing along `dir` takes up (`headObstacle`).
fn head_obstacle(tip: Pt, dir: Pt) -> Obstacle {
    let half = STEP_ARROWHEAD_LENGTH / 2.0;
    Obstacle {
        x: tip.x - dir.x * half,
        y: tip.y - dir.y * half,
        half_w: dir.x.abs() * half + dir.y.abs() * STEP_ARROWHEAD_HALF_WIDTH,
        half_h: dir.y.abs() * half + dir.x.abs() * STEP_ARROWHEAD_HALF_WIDTH,
    }
}

/// The half width of a step's badge, measured before layout (`measureStepBadgeHalfWidth`).
pub fn measure_badge_half_width(
    step: Option<u64>,
    font: Option<&Font>,
    measurer: &dyn Measurer,
) -> Option<f64> {
    let (font, step) = (font?, step?);
    let text_width = measurer.width(&step.to_string(), font, Style(0));
    Some(
        if text_width + 2.0 * STEP_BADGE_TEXT_PAD <= STEP_BADGE_RADIUS * 2.0 {
            STEP_BADGE_RADIUS
        } else {
            (text_width / 2.0 + STEP_BADGE_PILL_PAD).ceil()
        },
    )
}

/// Where a badge goes, and what it looks like, for every step edge drawn (`placeStepBadges`).
/// `routes` holds each drawn edge's route points, by edge id.
pub fn place_badges(
    flow: &Prepared<'_>,
    boxes: &HashMap<&str, &LayoutModelNode>,
    edge_boxes: &HashMap<&str, &LayoutModelEdge>,
    routes: &HashMap<String, EdgeGeom>,
    default_line: &str,
    theme: &Theme,
    label_patch: (f64, f64),
) -> Vec<Badge> {
    let mut obstacles = Vec::new();
    for view in &flow.nodes {
        if let Some(b) = boxes.get(view.id.as_str()) {
            obstacles.push(Obstacle {
                x: b.x,
                y: b.y,
                half_w: b.width / 2.0,
                half_h: b.height / 2.0,
            });
        }
    }
    for e in &flow.edges {
        if let Some(at) = edge_boxes.get(e.id.as_str()).and_then(|r| r.label)
            && e.label.width > 0.0
        {
            obstacles.push(Obstacle {
                x: at.x,
                y: at.y,
                half_w: (e.label.width + label_patch.0) / 2.0,
                half_h: (e.label.height + label_patch.1) / 2.0,
            });
        }
        let Some(geom) = routes.get(&e.id) else {
            continue;
        };
        if e.start != "none" {
            obstacles.push(head_obstacle(
                Pt {
                    x: geom.path.sx,
                    y: geom.path.sy,
                },
                Pt {
                    x: geom.path.sdx,
                    y: geom.path.sdy,
                },
            ));
        }
        if e.end != "none" {
            obstacles.push(head_obstacle(
                Pt {
                    x: geom.path.ex,
                    y: geom.path.ey,
                },
                Pt {
                    x: geom.path.edx,
                    y: geom.path.edy,
                },
            ));
        }
    }
    let mut badges = Vec::new();
    for e in &flow.edges {
        let Some(step) = safe_step(e.edge.step) else {
            continue;
        };
        let Some(geom) = routes.get(&e.id) else {
            continue;
        };
        let half_w = e.step_badge_half_width.unwrap_or(STEP_BADGE_RADIUS);
        let points: Vec<Pt> = geom
            .points
            .iter()
            .map(|p: &RoutePoint| Pt { x: p.x, y: p.y })
            .collect();
        let Some(pos) = choose_badge_position(&points, half_w, &obstacles) else {
            continue;
        };
        let own = e.style.shape.str("stroke");
        let fill = own.unwrap_or(default_line).to_owned();
        let text_color = match own {
            None => theme.color("background"),
            Some(stroke) => theme
                .ink(stroke)
                .map_or_else(|| theme.color("nodeTextColor"), str::to_owned),
        };
        badges.push(Badge {
            step,
            x: pos.x,
            y: pos.y,
            half_w,
            fill,
            text_color,
        });
        obstacles.push(Obstacle {
            x: pos.x,
            y: pos.y,
            half_w,
            half_h: STEP_BADGE_RADIUS,
        });
    }
    badges
}

/// The view box grown to take in any badge that reaches past it (`expandViewBoxForBadges`).
pub fn expand_view_box(view_box: [f64; 4], badges: &[Badge]) -> [f64; 4] {
    if badges.is_empty() {
        return view_box;
    }
    let [vx, vy, vw, vh] = view_box;
    let (mut x0, mut y0) = (vx, vy);
    let (mut x1, mut y1) = (x0 + vw, y0 + vh);
    for b in badges {
        if b.x - b.half_w < x0 {
            x0 = (b.x - b.half_w).floor();
        }
        if b.y - STEP_BADGE_RADIUS < y0 {
            y0 = (b.y - STEP_BADGE_RADIUS).floor();
        }
        if b.x + b.half_w > x1 {
            x1 = (b.x + b.half_w).ceil();
        }
        if b.y + STEP_BADGE_RADIUS > y1 {
            y1 = (b.y + STEP_BADGE_RADIUS).ceil();
        }
    }
    [x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0)]
}

/// Writes the top-level `<g class="edge-step-badges">` layer above the nodes (`drawStepBadges`).
pub fn draw_badges(w: &mut SvgWriter, badges: &[Badge]) {
    if badges.is_empty() {
        return;
    }
    w.open("g", &[("class", Some(Value::from("edge-step-badges")))]);
    for b in badges {
        let group = Attrs::new()
            .with("class", Value::from("edge-step-badge"))
            .with("transform", Value::Str(translate(b.x, b.y)))
            .with("pointer-events", Value::from("none"))
            .with("data-step", Value::Num(b.step as f64));
        w.open("g", &group.0);
        if b.half_w <= STEP_BADGE_RADIUS {
            w.leaf(
                "circle",
                &Attrs::new()
                    .with("r", Value::Num(STEP_BADGE_RADIUS))
                    .with("fill", Value::Str(b.fill.clone()))
                    .0,
            );
        } else {
            w.leaf(
                "rect",
                &Attrs::new()
                    .with("x", Value::Num(-b.half_w))
                    .with("y", Value::Num(-STEP_BADGE_RADIUS))
                    .with("width", Value::Num(b.half_w * 2.0))
                    .with("height", Value::Num(STEP_BADGE_RADIUS * 2.0))
                    .with("rx", Value::Num(STEP_BADGE_RADIUS))
                    .with("fill", Value::Str(b.fill.clone()))
                    .0,
            );
        }
        let text = Attrs::new()
            .with("text-anchor", Value::from("middle"))
            .with("dominant-baseline", Value::from("central"))
            .with("font-size", Value::Num(STEP_BADGE_FONT_SIZE))
            .with("fill", Value::Str(b.text_color.clone()));
        w.open("text", &text.0);
        w.text(&b.step.to_string());
        w.close();
        w.close();
    }
    w.close();
}
