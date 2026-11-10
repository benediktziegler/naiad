// Ported from mermaid 12.3.0, `src/rendering-util/rendering-elements/edges.js` (`insertEdge`
// with its swimlane branch: `sharesColumn`, `sharesRow`, `keepsArrivalAxis`, `arrivalSegment`,
// `runsAgainstHeading`, `snapToArrivalAxis`, `dockFinalPoint`, `markerPullBack`,
// `finalDockPoint`, `orthogonalizeToLabelClippedPoints`, `generateDashArray`,
// `generateRoundedPath`, `applyMarkerOffsetsToPoints`), `edgeMarker.ts` (`addEdgeMarker`) and
// `src/utils/lineWithOffset.ts` (`markerOffsets`, `markerOffsets2`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws an edge as v12's `insertEdge` does for the swimlane layout: the routed points docked
//! onto the outlines of its ends, the path through them (rounded corners, or one of d3's
//! curves), its classes, style and markers.

use naiad_core::jsnum::to_string as num;
use naiad_core::v12::curve::{self, Curve, Seg};
use naiad_core::yaml::YamlValue;

use crate::layout::P;
use crate::model::EdgeData;
use crate::shapes::Intersect;
use crate::shapes::intersect::Bounds;
use crate::steps::Step;

/// `AXIS_TOLERANCE`.
const AXIS_TOLERANCE: f64 = 0.5;

/// `markerOffsets`: how far a marker pulls an end of the line back.
pub fn marker_offset(kind: &str) -> Option<f64> {
    Some(match kind {
        "aggregation" | "extension" | "composition" => 17.25,
        "dependency" => 6.0,
        "lollipop" => 13.5,
        "arrow_point" => 4.0,
        "arrow_barb" => 0.0,
        "arrow_barb_neo" => 5.5,
        _ => return None,
    })
}

/// `markerOffsets2`: how much of a line's ends its markers cover, for the dash array.
fn marker_cover(kind: &str) -> f64 {
    match kind {
        "arrow_point" | "arrow_open_head" => 4.0,
        "arrow_cross" | "arrow_circle" => 12.5,
        "arrow_hollow_circle" => 8.0,
        _ => 0.0,
    }
}

/// `arrowTypesMap`: a marker's type and whether a coloured copy fills it.
fn arrow_type(kind: &str) -> Option<(&'static str, bool)> {
    Some(match kind {
        "arrow_cross" => ("cross", false),
        "arrow_point" => ("point", true),
        "arrow_barb" | "arrow_barb_neo" => ("barb", true),
        "arrow_circle" => ("circle", false),
        "arrow_open_head" => ("openArrow", false),
        "arrow_hollow_circle" => ("hollowCircle", false),
        "arrow_hierarchy" => ("hierarchy", false),
        "aggregation" => ("aggregation", false),
        "extension" => ("extension", false),
        "composition" => ("composition", true),
        "dependency" => ("dependency", true),
        "lollipop" => ("lollipop", false),
        "only_one" => ("onlyOne", false),
        "zero_or_one" => ("zeroOrOne", false),
        "one_or_more" => ("oneOrMore", false),
        "zero_or_more" => ("zeroOrMore", false),
        "requirement_arrow" => ("requirement_arrow", false),
        "requirement_contains" => ("requirement_contains", false),
        _ => return None,
    })
}

/// `arrowTypesWithMarginSupport`.
fn margin_support(ty: &str) -> bool {
    matches!(
        ty,
        "cross"
            | "point"
            | "circle"
            | "lollipop"
            | "aggregation"
            | "extension"
            | "composition"
            | "dependency"
            | "barb"
    )
}

/// A marker an edge refers to.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkerRef {
    /// The marker's id (`<diagram id>_swimlane-pointEnd-margin`, with a colour suffix).
    pub id: String,
    /// Its name in `markers.js` (`pointEnd-margin`).
    pub name: String,
    /// The edge's stroke colour, for a coloured copy (and whether the copy is filled).
    pub color: Option<(String, bool)>,
}

/// `addEdgeMarker`: the marker an end refers to, if any.
fn marker(
    position: &str,
    kind: &str,
    id: &str,
    use_margin: bool,
    stroke: Option<&str>,
) -> Option<MarkerRef> {
    if kind.is_empty() || kind == "none" {
        return None;
    }
    let (ty, fill) = arrow_type(kind)?;
    let suffix = if position == "start" { "Start" } else { "End" };
    let offset = if use_margin && margin_support(ty) {
        "-margin"
    } else {
        ""
    };
    let name = format!("{ty}{suffix}{offset}");
    let original = format!("{id}_swimlane-{name}");
    Some(match stroke.filter(|s| !s.trim().is_empty()) {
        Some(color) => {
            let color_id: String = color
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            MarkerRef {
                id: format!("{original}_{color_id}"),
                name,
                color: Some((color.to_owned(), fill)),
            }
        }
        None => MarkerRef {
            id: original,
            name,
            color: None,
        },
    })
}

fn shares_column(a: P, b: P) -> bool {
    (a.x - b.x).abs() < AXIS_TOLERANCE
}

fn shares_row(a: P, b: P) -> bool {
    (a.y - b.y).abs() < AXIS_TOLERANCE
}

fn coincides(a: P, b: P) -> bool {
    shares_column(a, b) && shares_row(a, b)
}

fn keeps_arrival_axis(original_last: P, last_inner: P, candidate: P) -> bool {
    if shares_column(original_last, last_inner) && !shares_row(original_last, last_inner) {
        return shares_column(candidate, last_inner);
    }
    if shares_row(original_last, last_inner) && !shares_column(original_last, last_inner) {
        return shares_row(candidate, last_inner);
    }
    shares_column(candidate, last_inner) || shares_row(candidate, last_inner)
}

/// `arrivalSegment`: `(heading, from)`.
fn arrival_segment(original_last: P, last_inner: P, before: P) -> (P, P) {
    if coincides(original_last, last_inner) {
        (last_inner, before)
    } else {
        (original_last, last_inner)
    }
}

fn runs_against_heading((heading, from): (P, P), last_inner: P, candidate: P) -> bool {
    (heading.x - from.x) * (candidate.x - last_inner.x)
        + (heading.y - from.y) * (candidate.y - last_inner.y)
        < 0.0
}

fn snap_to_arrival_axis((heading, from): (P, P), last_inner: P, candidate: P) -> P {
    if shares_row(heading, from) && !shares_column(heading, from) {
        return P::new(candidate.x, last_inner.y);
    }
    if shares_column(heading, from) && !shares_row(heading, from) {
        return P::new(last_inner.x, candidate.y);
    }
    candidate
}

fn dock_final_point(original_last: P, last_inner: P, before: P, candidate: P) -> P {
    let was_orthogonal =
        shares_column(original_last, last_inner) || shares_row(original_last, last_inner);
    if was_orthogonal && !keeps_arrival_axis(original_last, last_inner, candidate) {
        return original_last;
    }
    let arrival = arrival_segment(original_last, last_inner, before);
    if runs_against_heading(arrival, last_inner, candidate) {
        return last_inner;
    }
    snap_to_arrival_axis(arrival, last_inner, candidate)
}

/// `markerPullBack`.
fn marker_pull_back(kind: &str) -> f64 {
    marker_offset(kind).filter(|v| v.is_finite()).unwrap_or(0.0)
}

fn final_dock_point(original_last: P, last_inner: P, new_last: P, min_length: f64) -> Option<P> {
    let turned = !coincides(original_last, last_inner);
    let length = (new_last.x - last_inner.x).hypot(new_last.y - last_inner.y);
    if length >= AXIS_TOLERANCE.max(min_length) {
        return Some(new_last);
    }
    (turned && length >= AXIS_TOLERANCE).then_some(original_last)
}

/// An end of an edge: the node's box and outline.
#[derive(Debug, Clone, Copy)]
pub struct End<'a> {
    /// The node's centre and size.
    pub bounds: Bounds,
    /// `node.intersect`.
    pub intersect: &'a Intersect,
}

impl End<'_> {
    fn meet(&self, p: P) -> P {
        let (x, y) = self.intersect.at(self.bounds, (p.x, p.y));
        P::new(x, y)
    }
}

/// The swimlane branch of `insertEdge`: the routed points docked onto the ends' outlines.
pub fn dock(points: &[P], tail: Option<End<'_>>, head: Option<End<'_>>, arrow_end: &str) -> Vec<P> {
    let (Some(tail), Some(head)) = (tail, head) else {
        return points.to_vec();
    };
    if points.len() < 2 {
        return points.to_vec();
    }
    if points.len() == 2 {
        let (first, last) = (points[0], points[1]);
        return if shares_column(first, last) || shares_row(first, last) {
            vec![tail.meet(first), head.meet(last)]
        } else {
            vec![tail.meet(last), head.meet(first)]
        };
    }
    let inner = &points[1..points.len() - 1];
    let first_inner = inner[0];
    let last_inner = inner[inner.len() - 1];
    let new_first = tail.meet(first_inner);
    let original_last = points[points.len() - 1];
    let candidate_last = head.meet(last_inner);
    let before = if inner.len() >= 2 {
        inner[inner.len() - 2]
    } else {
        points[0]
    };
    let new_last = dock_final_point(original_last, last_inner, before, candidate_last);
    let final_point = final_dock_point(
        original_last,
        last_inner,
        new_last,
        marker_pull_back(arrow_end),
    );
    let first_is_duplicate = (new_first.x - first_inner.x).abs() < AXIS_TOLERANCE
        && (new_first.y - first_inner.y).abs() < AXIS_TOLERANCE;
    let mut out = Vec::with_capacity(points.len());
    if !first_is_duplicate {
        out.push(new_first);
    }
    out.extend_from_slice(inner);
    out.extend(final_point);
    out
}

/// `generateRoundedPath` as the string it builds.
fn rounded_d(points: &[(f64, f64)]) -> String {
    let mut d = String::new();
    for s in curve::rounded(points, 5.0) {
        match s {
            Seg::M(x, y) => d.push_str(&format!("M{},{}", num(x), num(y))),
            Seg::L(x, y) => d.push_str(&format!("L{},{}", num(x), num(y))),
            Seg::Q([a, b, x, y]) => {
                d.push_str(&format!("Q{},{} {},{}", num(a), num(b), num(x), num(y)));
            }
            Seg::C(_) | Seg::Z => {}
        }
    }
    d
}

/// d3-path's string for `segments`, with d3-shape's default of 3 digits (`appendRound`).
fn d3_d(segs: &[Seg]) -> String {
    let r = |v: f64| num(((v * 1e3) + 0.5).floor() / 1e3);
    let mut d = String::new();
    for s in segs {
        match *s {
            Seg::M(x, y) => d.push_str(&format!("M{},{}", r(x), r(y))),
            Seg::L(x, y) => d.push_str(&format!("L{},{}", r(x), r(y))),
            Seg::C(c) => d.push_str(&format!(
                "C{},{},{},{},{},{}",
                r(c[0]),
                r(c[1]),
                r(c[2]),
                r(c[3]),
                r(c[4]),
                r(c[5])
            )),
            Seg::Q([a, b, x, y]) => {
                d.push_str(&format!("Q{},{},{},{}", r(a), r(b), r(x), r(y)));
            }
            Seg::Z => d.push('Z'),
        }
    }
    d
}

/// `generateDashArray`.
fn dash_array(len: f64, start: f64, end: f64) -> String {
    let middle = len - start - end;
    let pairs = (middle / 4.0).floor();
    let pairs = if pairs.is_finite() {
        pairs.max(0.0) as usize
    } else {
        0
    };
    let pattern = vec!["2 2"; pairs.min(1 << 16)].join(" ");
    format!("0 {} {pattern} {}", num(start), num(end))
}

/// The JavaScript truthiness of a shape-data value.
fn truthy(v: Option<&YamlValue>) -> bool {
    v.is_some_and(YamlValue::truthy)
}

/// A drawn edge.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    /// The points after docking (`data-points`).
    pub points: Vec<P>,
    /// The path.
    pub d: String,
    /// The classes (with v12's leading space).
    pub class: String,
    /// The `style` attribute.
    pub style: String,
    /// The markers at the start and the end.
    pub markers: [Option<MarkerRef>; 2],
    /// The curve `insertEdge` drew with (`rounded`, `linear`, …).
    pub curve: String,
    /// The points the path goes through (`lineData`).
    pub line: Vec<P>,
    /// The path before line hops, which a step's dot runs along.
    pub original_d: String,
    /// The edge's own stroke colour (`stroke:` of its style).
    pub stroke: Option<String>,
    /// The edge's step.
    pub step: Option<Step>,
}

/// What `insertEdge` reads from an edge.
pub struct EdgeIn<'a> {
    /// The routed points.
    pub points: &'a [P],
    /// `edge.curve`.
    pub curve: Option<&'a str>,
    /// `flowchart.curve`, for an edge without one.
    pub default_curve: &'a str,
    /// The marker at the start.
    pub arrow_start: &'a str,
    /// The marker at the end.
    pub arrow_end: &'a str,
    /// The parse data.
    pub data: Option<&'a EdgeData>,
    /// `edge.look`.
    pub look: &'a str,
}

/// `insertEdge` for an edge of a swimlane diagram with diagram id `id`; the path length is
/// measured with `length` (a browser's `getTotalLength`).
pub fn draw(
    e: &EdgeIn<'_>,
    tail: Option<End<'_>>,
    head: Option<End<'_>>,
    id: &str,
    length: &dyn Fn(&str) -> f64,
) -> Drawn {
    let points = dock(e.points, tail, head, e.arrow_end);
    let line_pts: Vec<P> = points.iter().copied().filter(|p| !p.y.is_nan()).collect();
    let line: Vec<(f64, f64)> = points
        .iter()
        .filter(|p| !p.y.is_nan())
        .map(|p| (p.x, p.y))
        .collect();
    let curve_name = e.curve.unwrap_or(e.default_curve).to_owned();
    let mut line_data = line_pts;
    let d = if curve_name == "rounded" {
        let start = marker_offset(e.arrow_start).filter(|v| *v != 0.0);
        let end = marker_offset(e.arrow_end).filter(|v| *v != 0.0);
        rounded_d(&curve::marker_offsets(&line, start, end))
    } else {
        let line = curve::fix_corners(&line);
        line_data = line.iter().map(|&(x, y)| P::new(x, y)).collect();
        let data = curve::offset_points(
            &line,
            marker_offset(e.arrow_start),
            marker_offset(e.arrow_end),
        );
        d3_d(&curve::segments(&data, Curve::from_name(Some(&curve_name))))
    };
    let data = e.data;
    let thickness = match data.and_then(|d| d.thickness.as_deref()) {
        Some("thick") => "edge-thickness-thick",
        Some("invisible") => "edge-thickness-invisible",
        _ => "edge-thickness-normal",
    };
    let pattern = match data.and_then(|d| d.pattern.as_deref()) {
        Some("dotted") => "edge-pattern-dotted",
        Some("dashed") => "edge-pattern-dashed",
        _ => "edge-pattern-solid",
    };
    let mut animation = String::new();
    if truthy(data.and_then(|d| d.animate.as_ref())) {
        animation = "edge-animation-fast".into();
    }
    if let Some(a) = data
        .and_then(|d| d.animation.as_ref())
        .filter(|a| a.truthy())
    {
        animation = format!("edge-animation-{}", a.to_js_string());
    }
    let classes = data.map(|d| d.classes.as_str()).unwrap_or("");
    let class = format!(
        " {thickness} {pattern}{}{}",
        if classes.is_empty() {
            String::new()
        } else {
            format!(" {classes}")
        },
        if animation.is_empty() {
            String::new()
        } else {
            format!(" {animation}")
        }
    );
    let styles: &[String] = data.map(|d| d.style.as_slice()).unwrap_or(&[]);
    let from_classes = data
        .map(|d| d.css_compiled_styles.join(";"))
        .unwrap_or_default();
    let joined: String = styles.iter().map(|s| format!("{s};")).collect();
    let tail_styles: String = styles.iter().map(|s| format!(";{s}")).collect();
    let mut style = if from_classes.is_empty() {
        format!("{joined};{tail_styles}")
    } else {
        format!("{from_classes};{joined};;{tail_styles}")
    };
    let stroke = style.find("stroke:").map(|i| {
        let rest = &style[i + 7..];
        rest[..rest.find(';').unwrap_or(rest.len())].to_owned()
    });
    let stroke = stroke.filter(|s| !s.is_empty());
    let animated = data.is_some_and(|d| {
        matches!(d.animate, Some(YamlValue::Bool(true)))
            || truthy(d.animation.as_ref())
            || from_classes.contains("animation")
    });
    if e.look == "neo" && !animated {
        let len = length(&d);
        let (s, t) = (marker_cover(e.arrow_start), marker_cover(e.arrow_end));
        let dashes = if pattern == "edge-pattern-dotted" || pattern == "edge-pattern-dashed" {
            dash_array(len, s, t)
        } else {
            format!("0 {} {} {}", num(s), num(len - s - t), num(t))
        };
        style = format!("stroke-dasharray: {dashes}; stroke-dashoffset: 0;{style}");
    }
    let use_margin = !animated && e.look == "neo";
    let markers = [
        marker("start", e.arrow_start, id, use_margin, stroke.as_deref()),
        marker("end", e.arrow_end, id, use_margin, stroke.as_deref()),
    ];
    let step = data.and_then(|d| {
        let n = d.step.filter(|s| s.fract() == 0.0 && *s > 0.0)?;
        Some(Step {
            step: n,
            count: d.step_count.unwrap_or(n),
            duration: d
                .step_duration
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(1.0),
            badge: d.show_step_number == Some(true),
        })
    });
    Drawn {
        points,
        original_d: d.clone(),
        d,
        class,
        style,
        markers,
        curve: curve_name,
        line: line_data,
        stroke,
        step,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docks_edges_on_both_outlines() {
        let r = Intersect::Rect;
        let a = End {
            bounds: Bounds {
                x: 0.0,
                y: 0.0,
                width: 20.0,
                height: 10.0,
            },
            intersect: &r,
        };
        let b = End {
            bounds: Bounds {
                x: 100.0,
                y: 0.0,
                width: 20.0,
                height: 10.0,
            },
            intersect: &r,
        };
        let pts = dock(
            &[P::new(10.0, 0.0), P::new(90.0, 0.0)],
            Some(a),
            Some(b),
            "arrow_point",
        );
        assert_eq!(pts, vec![P::new(10.0, 0.0), P::new(90.0, 0.0)]);
        // A bend: the first point docks towards the first inner point.
        let pts = dock(
            &[
                P::new(0.0, 0.0),
                P::new(0.0, 40.0),
                P::new(100.0, 40.0),
                P::new(100.0, 0.0),
            ],
            Some(a),
            Some(b),
            "arrow_point",
        );
        assert_eq!(pts[0], P::new(0.0, 5.0));
        assert_eq!(pts[pts.len() - 1], P::new(100.0, 5.0));
    }

    #[test]
    fn writes_dash_arrays_as_v12() {
        assert_eq!(dash_array(0.0, 0.0, 4.0), "0 0  4");
        assert_eq!(dash_array(12.0, 0.0, 4.0), "0 0 2 2 2 2 4");
    }

    #[test]
    fn names_markers() {
        let m = marker("end", "arrow_point", "naiad", true, Some("red")).unwrap();
        assert_eq!(m.id, "naiad_swimlane-pointEnd-margin_red");
        assert!(marker("end", "none", "naiad", true, None).is_none());
    }
}
