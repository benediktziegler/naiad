// Ported from @mermaid-js/core 13.0.0-alpha.3, `src/layout/hops/hops.ts` and
// `src/layout/hops/style.ts`, and 13.0.0, `src/layout/hops/writer.ts` (`toOriginPath`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Line hops (upstream D537): where two edges cross, the one that gives way draws a small arc
//! (`arc`) or a break (`gap`). A pure function over the path data of edges drawn in one
//! coordinate frame; [`SvgWriter::set_line_hops`](super::SvgWriter::set_line_hops) applies it
//! to the edge lines a render outlines.
//!
//! Crossings are looked for on straight `L` runs only: a corner (`A`, `Q`) or a curve (`C`) is
//! drawn off its route points, so a crossing found there would be somewhere the stroke is not.
//! Only the run that carries a hop is split; the rest of the line keeps its own commands.

use super::PathBuilder;
use crate::jsnum::hypot;

/// How a line that gives way at a crossing is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HopStyle {
    /// A small half circle over the other line.
    Arc,
    /// A break in the line.
    Gap,
}

impl HopStyle {
    /// The style of a resolved `lineHops` value, or `None` for none (upstream's `hopStyle`
    /// without an engine section): any value JavaScript reads as false draws no hops, `"gap"`
    /// draws breaks and anything else (`true`, `"arc"`) arcs.
    pub fn of(value: Option<&serde_json::Value>) -> Option<HopStyle> {
        use serde_json::Value as J;
        let on = match value? {
            J::Null => false,
            J::Bool(b) => *b,
            J::Number(n) => n.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
            J::String(s) => !s.is_empty(),
            J::Array(_) | J::Object(_) => true,
        };
        if !on {
            return None;
        }
        Some(if value == Some(&J::String("gap".into())) {
            HopStyle::Gap
        } else {
            HopStyle::Arc
        })
    }

    /// Upstream's `hopStyle` for a render whose engine has a config section with its own
    /// `lineHops` (`swimlane`): `shared` is the root key and `own` the section's as the author
    /// set them (`None` when unset), `own_default` the section's default. A shared `false` the
    /// author set turns hops off; else the section's key the author set wins, then the shared
    /// key the author set, then the section's default.
    pub fn with_section(
        shared: Option<&serde_json::Value>,
        own: Option<&serde_json::Value>,
        own_default: &serde_json::Value,
    ) -> Option<HopStyle> {
        use serde_json::Value as J;
        let set = |v: Option<&J>| {
            matches!(v, Some(J::Bool(_)))
                || matches!(v, Some(J::String(s)) if s == "arc" || s == "gap")
        };
        if set(shared) && shared == Some(&J::Bool(false)) {
            return None;
        }
        let own_value = own.filter(|v| !v.is_null()).unwrap_or(own_default);
        if set(own) {
            Self::of(Some(own_value))
        } else if set(shared) {
            Self::of(shared)
        } else {
            Self::of(Some(own_value))
        }
    }
}

/// The arc's radius. Fixed: a hop reads as one because every hop is the same size.
const JUMP_RADIUS: f64 = 6.0;
/// Straight run kept between a hop and the end of its run, so it never touches a corner.
const CORNER_JUMP_CLEARANCE: f64 = 2.0;
/// A hop squeezed below this share of the radius is not drawn: it would not clear the stroke.
const MIN_USEFUL_RADIUS_RATIO: f64 = 0.6;
/// Crossings at a segment's very end are joins, not crossings.
const ENDPOINT_EPSILON: f64 = 1e-6;

/// One path command and its numbers.
#[derive(Debug, Clone)]
struct Command {
    op: u8,
    args: Vec<f64>,
}

fn arity(op: u8) -> Option<usize> {
    Some(match op {
        b'M' | b'L' => 2,
        b'C' => 6,
        b'Q' => 4,
        b'A' => 7,
        b'Z' => 0,
        _ => return None,
    })
}

/// The tokens of `d` as `/[A-Za-z]|-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/g` finds them.
fn tokens(d: &str) -> Vec<&str> {
    let b = d.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_alphabetic() {
            out.push(&d[i..=i]);
            i += 1;
            continue;
        }
        match number_at(b, i) {
            Some(end) => {
                out.push(&d[i..end]);
                i = end;
            }
            None => i += 1,
        }
    }
    out
}

/// The end of the number starting at `i`, if one does.
fn number_at(b: &[u8], i: usize) -> Option<usize> {
    let digits = |mut j: usize| {
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        j
    };
    let mut j = i;
    if b.get(j) == Some(&b'-') {
        j += 1;
    }
    let int_end = digits(j);
    let mut end = if int_end > j {
        let mut k = int_end;
        if b.get(k) == Some(&b'.') {
            k = digits(k + 1);
        }
        k
    } else if b.get(j) == Some(&b'.') {
        let k = digits(j + 1);
        if k == j + 1 {
            return None;
        }
        k
    } else {
        return None;
    };
    if b.get(end) == Some(&b'e') {
        let mut k = end + 1;
        if matches!(b.get(k), Some(b'-' | b'+')) {
            k += 1;
        }
        let e = digits(k);
        if e > k {
            end = e;
        }
    }
    Some(end)
}

/// The commands of `d`, or `None` for anything but absolute M, L, C, Q, A and Z.
fn parse_path(d: &str) -> Option<Vec<Command>> {
    let tokens = tokens(d);
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i].as_bytes();
        i += 1;
        let op = if t.len() == 1 { t[0] } else { 0 };
        let n = arity(op)?;
        let args: Vec<f64> = tokens[i..(i + n).min(tokens.len())]
            .iter()
            .map(|t| js_number(t))
            .collect();
        if args.len() != n || args.iter().any(|a| !a.is_finite()) {
            return None;
        }
        i += n;
        out.push(Command { op, args });
    }
    (!out.is_empty() && out[0].op == b'M').then_some(out)
}

/// `d` shifted so its initial point is at `(0, 0)`, as `<animateMotion path>` takes it
/// (upstream's `toOriginPath`). Path data it cannot read stays as it is.
pub(crate) fn to_origin_path(d: &str) -> String {
    let Some(commands) = parse_path(d) else {
        return d.to_owned();
    };
    let (x0, y0) = (commands[0].args[0], commands[0].args[1]);
    let mut p = super::path::PathBuilder::new();
    for Command { op, args: n } in &commands {
        p = match op {
            b'M' => p.move_to(n[0] - x0, n[1] - y0),
            b'L' => p.line_to(n[0] - x0, n[1] - y0),
            b'C' => p.curve_to(
                n[0] - x0,
                n[1] - y0,
                n[2] - x0,
                n[3] - y0,
                n[4] - x0,
                n[5] - y0,
            ),
            b'Q' => p.quad_to(n[0] - x0, n[1] - y0, n[2] - x0, n[3] - y0),
            b'A' => p.arc_to(
                n[0],
                n[1],
                n[2],
                n[3] != 0.0,
                n[4] != 0.0,
                n[5] - x0,
                n[6] - y0,
            ),
            _ => p.close(),
        };
    }
    p.done()
}

/// `Number(t)` of a token: a letter is `NaN`.
fn js_number(t: &str) -> f64 {
    if t.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) {
        return f64::NAN;
    }
    t.parse().unwrap_or(f64::NAN)
}

#[derive(Debug, Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

fn end_of(c: &Command) -> Point {
    let n = c.args.len();
    Point {
        x: c.args[n - 2],
        y: c.args[n - 1],
    }
}

/// A straight `L` run of a line.
#[derive(Debug, Clone, Copy)]
struct Run {
    edge: usize,
    index: usize,
    a: Point,
    b: Point,
}

fn runs_of(edge: usize, commands: &[Command]) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut at = Point { x: 0.0, y: 0.0 };
    let mut start = at;
    for (index, c) in commands.iter().enumerate() {
        if c.op == b'Z' {
            at = start;
            continue;
        }
        let end = end_of(c);
        if c.op == b'L' {
            runs.push(Run {
                edge,
                index,
                a: at,
                b: end,
            });
        }
        if c.op == b'M' {
            start = end;
        }
        at = end;
    }
    runs
}

/// Where two runs cross inside both, with each one's parameter; `None` for joins and
/// parallels.
fn crossing(a: &Run, b: &Run) -> Option<(Point, f64, f64)> {
    let dx_a = a.b.x - a.a.x;
    let dy_a = a.b.y - a.a.y;
    let dx_b = b.b.x - b.a.x;
    let dy_b = b.b.y - b.a.y;
    let denom = dx_a * dy_b - dy_a * dx_b;
    if denom == 0.0 {
        return None;
    }
    let dx = b.a.x - a.a.x;
    let dy = b.a.y - a.a.y;
    let t_a = (dx * dy_b - dy * dx_b) / denom;
    let t_b = (dx * dy_a - dy * dx_a) / denom;
    // Written as upstream's `<=`/`>=` tests, so NaN counts as a crossing too.
    if t_a <= ENDPOINT_EPSILON
        || t_a >= 1.0 - ENDPOINT_EPSILON
        || t_b <= ENDPOINT_EPSILON
        || t_b >= 1.0 - ENDPOINT_EPSILON
    {
        return None;
    }
    Some((
        Point {
            x: a.a.x + t_a * dx_a,
            y: a.a.y + t_a * dy_a,
        },
        t_a,
        t_b,
    ))
}

fn horizontal(r: &Run) -> bool {
    (r.b.x - r.a.x).abs() >= (r.b.y - r.a.y).abs()
}

/// A hop on a run: its distance from the run's start, the crossing and the radius it gets.
#[derive(Debug, Clone, Copy)]
struct Hop {
    d: f64,
    point: Point,
    r: f64,
    /// Half its width along the run, when a merged hop is wider than its radius.
    w: Option<f64>,
}

/// The hops of every line, by line and command index, in first-found order.
type Hops = Vec<(usize, Vec<(usize, Vec<Hop>)>)>;

/// Which line gives way at each crossing: of a horizontal and a vertical run, the horizontal
/// one hops; otherwise the later line does.
fn hops_of(lines: &[Option<Vec<Command>>]) -> Hops {
    let runs: Vec<Vec<Run>> = lines
        .iter()
        .enumerate()
        .map(|(edge, c)| c.as_deref().map(|c| runs_of(edge, c)).unwrap_or_default())
        .collect();
    let mut out: Hops = Vec::new();
    let mut add = |run: &Run, t: f64, point: Point| {
        let i = match out.iter().position(|(e, _)| *e == run.edge) {
            Some(i) => i,
            None => {
                out.push((run.edge, Vec::new()));
                out.len() - 1
            }
        };
        let by_command = &mut out[i].1;
        let j = match by_command.iter().position(|(c, _)| *c == run.index) {
            Some(j) => j,
            None => {
                by_command.push((run.index, Vec::new()));
                by_command.len() - 1
            }
        };
        by_command[j].1.push(Hop {
            d: t * hypot(run.b.x - run.a.x, run.b.y - run.a.y),
            point,
            r: JUMP_RADIUS,
            w: None,
        });
    };
    for i in 0..runs.len() {
        for j in i + 1..runs.len() {
            for a in &runs[i] {
                for b in &runs[j] {
                    let Some((point, t_a, t_b)) = crossing(a, b) else {
                        continue;
                    };
                    if horizontal(a) != horizontal(b) && horizontal(a) {
                        add(a, t_a, point);
                    } else {
                        add(b, t_b, point);
                    }
                }
            }
        }
    }
    out
}

/// The hops of one run that are worth drawing, each with the radius it has room for.
fn fitted(hops: &[Hop], length: f64) -> Vec<Hop> {
    let min = JUMP_RADIUS * MIN_USEFUL_RADIUS_RATIO;
    let mut list = hops.to_vec();
    // JavaScript's sort with `a.d - b.d`: stable, and NaN compares equal.
    list.sort_by(|a, b| {
        (a.d - b.d)
            .partial_cmp(&0.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    // Dropped before the neighbour pass, so a hop squeezed out by a run's end does not also
    // shrink its neighbours.
    let mut list: Vec<Hop> = list
        .into_iter()
        .filter_map(|mut h| {
            h.r = js_min(h.r, js_min(h.d, length - h.d) - CORNER_JUMP_CLEARANCE);
            (h.r >= min).then_some(h)
        })
        .collect();
    // The radius each has room for at the run's ends, before its neighbours squeeze it.
    let room: Vec<f64> = list.iter().map(|h| h.r).collect();
    for k in 0..list.len().saturating_sub(1) {
        let gap = list[k + 1].d - list[k].d;
        if list[k].r + list[k + 1].r > gap {
            list[k].r = js_min(list[k].r, gap / 2.0);
            list[k + 1].r = js_min(list[k + 1].r, gap / 2.0);
        }
    }
    // Neighbours too close to carry a hop each carry one hop over them all (D650, #793; v12 drew
    // none), from the first crossing less a radius to the last plus one; the hops beside the
    // cluster bound its radius.
    let mut out = Vec::new();
    let mut k = 0;
    while k < list.len() {
        let first = list[k];
        if first.r >= min {
            out.push(first);
            k += 1;
            continue;
        }
        let mut j = k;
        while j + 1 < list.len() && list[j + 1].r < min {
            j += 1;
        }
        let last = list[j];
        let before = k.checked_sub(1).map(|i| list[i]);
        let after = list.get(j + 1).copied();
        let r = js_min(
            js_min(room[k], room[j]),
            js_min(
                before.map_or(JUMP_RADIUS, |b| first.d - b.d - b.r),
                after.map_or(JUMP_RADIUS, |a| a.d - last.d - a.r),
            ),
        );
        if r >= min {
            out.push(Hop {
                d: (first.d + last.d) / 2.0,
                point: Point {
                    x: (first.point.x + last.point.x) / 2.0,
                    y: (first.point.y + last.point.y) / 2.0,
                },
                r,
                w: Some((last.d - first.d) / 2.0 + r),
            });
        }
        k = j + 1;
    }
    out
}

/// `Math.min` of two numbers: NaN if either is.
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// `commands` with the hops on their `L` runs, as path data, or `None` when none fits.
fn with_hops(commands: &[Command], hops: &[(usize, Vec<Hop>)], style: HopStyle) -> Option<String> {
    let mut b = PathBuilder::new();
    let mut drawn = 0;
    let mut at = Point { x: 0.0, y: 0.0 };
    let mut start = at;
    for (index, c) in commands.iter().enumerate() {
        let a = &c.args;
        let end = if c.op == b'Z' { start } else { end_of(c) };
        match c.op {
            b'L' => {
                let length = hypot(end.x - at.x, end.y - at.y);
                let ux = (end.x - at.x) / length;
                let uy = (end.y - at.y) / length;
                // Horizontal runs bump up and vertical runs bump right, whichever way they go.
                let sweep = if ux.abs() >= uy.abs() {
                    ux >= 0.0
                } else {
                    uy >= 0.0
                };
                let run = hops
                    .iter()
                    .find(|(i, _)| *i == index)
                    .map(|(_, h)| h.as_slice())
                    .unwrap_or(&[]);
                for h in fitted(run, length) {
                    drawn += 1;
                    let w = h.w.unwrap_or(h.r);
                    b = b.line_to(h.point.x - ux * w, h.point.y - uy * w);
                    let x = h.point.x + ux * w;
                    let y = h.point.y + uy * w;
                    // A merged hop is half an ellipse along the run, as tall as any other hop;
                    // one over crossings at the same point is a plain hop.
                    let turn = if w - h.r > ENDPOINT_EPSILON {
                        (uy / ux).atan() * 180.0 / std::f64::consts::PI
                    } else {
                        0.0
                    };
                    b = match style {
                        HopStyle::Arc => b.arc_to(w, h.r, turn, false, sweep, x, y),
                        HopStyle::Gap => b.move_to(x, y),
                    };
                }
                b = b.line_to(end.x, end.y);
            }
            b'M' => {
                b = b.move_to(a[0], a[1]);
                start = end;
            }
            b'C' => b = b.curve_to(a[0], a[1], a[2], a[3], a[4], a[5]),
            b'Q' => b = b.quad_to(a[0], a[1], a[2], a[3]),
            b'A' => b = b.arc_to(a[0], a[1], a[2], a[3] != 0.0, a[4] != 0.0, a[5], a[6]),
            _ => b = b.close(),
        }
        at = end;
    }
    (drawn > 0).then(|| b.done())
}

/// The edges' lines with their hops: one entry per line of `paths` (the path data of edges
/// drawn in one coordinate frame, in drawing order), the new path data where the line gives
/// way at a crossing, else `None` (also when no crossing on it has room for a hop). A line that
/// is not plain absolute path data neither hops nor is hopped over.
pub fn hop_paths(paths: &[&str], style: HopStyle) -> Vec<Option<String>> {
    let lines: Vec<Option<Vec<Command>>> = paths.iter().map(|d| parse_path(d)).collect();
    let mut out = vec![None; paths.len()];
    for (edge, by_command) in hops_of(&lines) {
        if let Some(commands) = &lines[edge] {
            out[edge] = with_hops(commands, &by_command, style);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_match_upstream_regex() {
        assert_eq!(
            tokens("M1,2L-3.5,.5e2"),
            ["M", "1", "2", "L", "-3.5", ".5e2"]
        );
        assert_eq!(tokens("M1e,2 - . 3."), ["M", "1", "e", "2", "3."]);
        assert!(parse_path("m1,2").is_none());
        assert!(parse_path("L1,2").is_none());
        assert!(parse_path("M1").is_none());
    }

    #[test]
    fn crossing_lines_hop() {
        let d = hop_paths(&["M0,50L100,50", "M50,0L50,100"], HopStyle::Arc);
        assert_eq!(d[0].as_deref(), Some("M0,50L44,50A6,6 0 0,1 56,50L100,50"));
        assert_eq!(d[1], None);
        let d = hop_paths(&["M0,50L100,50", "M50,0L50,100"], HopStyle::Gap);
        assert_eq!(d[0].as_deref(), Some("M0,50L44,50M56,50L100,50"));
    }

    #[test]
    fn style_reads_like_javascript() {
        use serde_json::json;
        let of = |v: serde_json::Value| HopStyle::of(Some(&v));
        assert_eq!(HopStyle::of(None), None);
        assert_eq!(of(json!(false)), None);
        assert_eq!(of(json!(0)), None);
        assert_eq!(of(json!("")), None);
        assert_eq!(of(json!(true)), Some(HopStyle::Arc));
        assert_eq!(of(json!("foo")), Some(HopStyle::Arc));
        assert_eq!(of(json!("gap")), Some(HopStyle::Gap));
    }
}
