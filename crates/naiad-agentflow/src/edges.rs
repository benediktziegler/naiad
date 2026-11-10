// Ported from mermaid 12.3.0, `src/rendering-util/rendering-elements/edges.js` (`insertEdge`
// for the dagre layout: `outsideNode`, `intersection`, `cutPathAtIntersect`, `fixCorners`,
// `generateDashArray`, `generateRoundedPath`, `applyMarkerOffsetsToPoints`,
// `resolveEdgeLabelPosition`), `edgeMarker.ts` (`addEdgeMarker`), `src/utils.ts`
// (`calcLabelPosition`, `isLabelCoordinateInPath`) and `src/utils/lineWithOffset.ts`
// (`markerOffsets`, `markerOffsets2`), as `naiad-swimlane` and `naiad-usecase` port them.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws an edge as v12's `insertEdge` does after dagre: the routed points met with the
//! outlines of its ends, cut at the frames of the flows it was redirected from or to, the path
//! through them (one of d3's curves, or rounded corners), its classes, style and markers.

use naiad_core::jsnum::{self, to_string as num};
use naiad_core::v12::curve::{self, Curve, Seg};
use naiad_core::v12::dagre::Point as P;
use naiad_core::yaml::YamlValue;

use crate::model::EdgeData;
use crate::shapes::Intersect;
use crate::shapes::intersect::Bounds;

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
    /// The marker's id (`<diagram id>_agentflow-pointEnd-margin`, with a colour suffix).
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
    let original = format!("{id}_agentflow-{name}");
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
        P { x, y }
    }
}

/// `outsideNode`.
fn outside(node: Bounds, p: P) -> bool {
    let dx = (p.x - node.x).abs();
    let dy = (p.y - node.y).abs();
    dx >= node.width / 2.0 || dy >= node.height / 2.0
}

/// `intersection`: where the line from `outside` to `inside` crosses the node's box.
fn intersection(node: Bounds, outside: P, inside: P) -> P {
    let (x, y) = (node.x, node.y);
    let w = node.width / 2.0;
    let h = node.height / 2.0;
    let q_all = (outside.y - inside.y).abs();
    let r_all = (outside.x - inside.x).abs();
    if (y - outside.y).abs() * w > (x - outside.x).abs() * h {
        let q = if inside.y < outside.y {
            outside.y - h - y
        } else {
            y - h - outside.y
        };
        let r = r_all * q / q_all;
        let mut res = P {
            x: if inside.x < outside.x {
                inside.x + r
            } else {
                inside.x - r_all + r
            },
            y: if inside.y < outside.y {
                inside.y + q_all - q
            } else {
                inside.y - q_all + q
            },
        };
        if r == 0.0 {
            res = outside;
        }
        if r_all == 0.0 {
            res.x = outside.x;
        }
        if q_all == 0.0 {
            res.y = outside.y;
        }
        res
    } else {
        let r = if inside.x < outside.x {
            outside.x - w - x
        } else {
            x - w - outside.x
        };
        let q = q_all * r / r_all;
        let mut px = if inside.x < outside.x {
            inside.x + r_all - r
        } else {
            inside.x - r_all + r
        };
        let mut py = if inside.y < outside.y {
            inside.y + q
        } else {
            inside.y - q
        };
        if r == 0.0 {
            px = outside.x;
            py = outside.y;
        }
        if r_all == 0.0 {
            px = outside.x;
        }
        if q_all == 0.0 {
            py = outside.y;
        }
        P { x: px, y: py }
    }
}

/// `cutPathAtIntersect`: the points up to where the path enters `node`'s box, that point
/// included.
pub fn cut(points: &[P], node: Bounds) -> Vec<P> {
    let mut out: Vec<P> = Vec::new();
    let Some(&first) = points.first() else {
        return out;
    };
    let mut last_outside = first;
    let mut inside = false;
    for &p in points {
        if !outside(node, p) && !inside {
            let inter = intersection(node, last_outside, p);
            if !out.iter().any(|e| e.x == inter.x && e.y == inter.y) {
                out.push(inter);
            }
            inside = true;
        } else {
            last_outside = p;
            if !inside {
                out.push(p);
            }
        }
    }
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

/// `calcLabelPosition`: the point halfway along `points`.
pub fn label_position(points: &[P]) -> Option<P> {
    if points.len() == 1 {
        return Some(points[0]);
    }
    let dist = |a: P, b: P| ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
    let total: f64 = points.windows(2).map(|w| dist(w[1], w[0])).sum();
    let mut remaining = total / 2.0;
    let mut prev: Option<P> = None;
    for &p in points {
        if let Some(q) = prev {
            let d = dist(p, q);
            if d == 0.0 {
                return Some(q);
            }
            if d < remaining {
                remaining -= d;
            } else {
                let ratio = remaining / d;
                if ratio <= 0.0 {
                    return Some(q);
                }
                if ratio >= 1.0 {
                    return Some(p);
                }
                if ratio > 0.0 && ratio < 1.0 {
                    let r = |v: f64| jsnum::round(v * 1e5) / 1e5;
                    return Some(P {
                        x: r((1.0 - ratio) * q.x + ratio * p.x),
                        y: r((1.0 - ratio) * q.y + ratio * p.y),
                    });
                }
            }
        }
        prev = Some(p);
    }
    None
}

/// `isLabelCoordinateInPath`: whether the path's text, numbers rounded, contains the point's
/// rounded x or y.
fn label_coordinate_in_path(point: P, d: &str) -> bool {
    let rounded_x = num(jsnum::round(point.x));
    let rounded_y = num(jsnum::round(point.y));
    let b = d.as_bytes();
    let mut s = String::with_capacity(d.len());
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let mut j = i;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j + 1 < b.len() && b[j] == b'.' && b[j + 1].is_ascii_digit() {
                let mut k = j + 1;
                while k < b.len() && b[k].is_ascii_digit() {
                    k += 1;
                }
                s.push_str(&num(jsnum::round(jsnum::parse_float(&d[i..k]))));
                i = k;
            } else {
                s.push_str(&d[i..j]);
                i = j;
            }
            continue;
        }
        s.push(b[i] as char);
        i += 1;
    }
    s.contains(&rounded_x) || s.contains(&rounded_y)
}

/// A drawn edge.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    /// The points met with the ends' outlines (`data-points`).
    pub points: Vec<P>,
    /// The path.
    pub d: String,
    /// The classes (with v12's leading space).
    pub class: String,
    /// The `style` attribute.
    pub style: String,
    /// The markers at the start and the end.
    pub markers: [Option<MarkerRef>; 2],
    /// Where the label goes (`resolveEdgeLabelPosition`), from where dagre put it.
    pub label_at: P,
}

/// What `insertEdge` reads from an edge.
pub struct EdgeIn<'a> {
    /// The routed points (`edge.points`).
    pub points: &'a [P],
    /// Where dagre put the label (`edge.x`, `edge.y`).
    pub label: P,
    /// The marker at the start.
    pub arrow_start: &'a str,
    /// The marker at the end.
    pub arrow_end: &'a str,
    /// The flow the edge was redirected from (`edge.fromCluster`): its painted box.
    pub from_cluster: Option<Bounds>,
    /// The flow the edge was redirected to.
    pub to_cluster: Option<Bounds>,
    /// `flowchart.curve`, for an edge without a curve of its own.
    pub default_curve: &'a str,
    /// The parse data.
    pub data: &'a EdgeData,
    /// `edge.look`.
    pub look: &'a str,
}

/// `insertEdge` for an edge of an agentflow diagram with diagram id `id`; the path length is
/// measured with `length` (a browser's `getTotalLength`).
pub fn draw(
    e: &EdgeIn<'_>,
    tail: Option<End<'_>>,
    head: Option<End<'_>>,
    id: &str,
    length: &dyn Fn(&str) -> f64,
) -> Drawn {
    let mut points: Vec<P> = e.points.to_vec();
    if let (Some(tail), Some(head)) = (tail, head)
        && points.len() >= 2
    {
        let inner = &e.points[1..e.points.len() - 1];
        let mut met = Vec::with_capacity(inner.len() + 2);
        if let (Some(&first), Some(&last)) = (inner.first(), inner.last()) {
            met.push(tail.meet(first));
            met.extend_from_slice(inner);
            met.push(head.meet(last));
        } else {
            // `points[0]` of an empty slice is undefined: the intersections are NaN.
            let nan = P {
                x: f64::NAN,
                y: f64::NAN,
            };
            met.push(nan);
            met.push(nan);
        }
        points = met;
    }
    let data_points = points.clone();
    let mut changed = false;
    if let Some(b) = e.to_cluster {
        points = cut(e.points, b);
        changed = true;
    }
    if let Some(b) = e.from_cluster {
        points.reverse();
        points = cut(&points, b);
        points.reverse();
        changed = true;
    }
    let line: Vec<(f64, f64)> = points
        .iter()
        .filter(|p| !p.y.is_nan())
        .map(|p| (p.x, p.y))
        .collect();
    let d = e.data;
    let curve_name = match &d.curve {
        Some(YamlValue::String(s)) => s.clone(),
        _ => e.default_curve.to_owned(),
    };
    let path = if curve_name == "rounded" {
        let start = marker_offset(e.arrow_start).filter(|v| *v != 0.0);
        let end = marker_offset(e.arrow_end).filter(|v| *v != 0.0);
        rounded_d(&curve::marker_offsets(&line, start, end))
    } else {
        let line = curve::fix_corners(&line);
        let data = curve::offset_points(
            &line,
            marker_offset(e.arrow_start),
            marker_offset(e.arrow_end),
        );
        d3_d(&curve::segments(&data, Curve::from_name(Some(&curve_name))))
    };
    let thickness = match d.thickness.as_deref() {
        Some("thick") => "edge-thickness-thick",
        Some("invisible") => "edge-thickness-invisible",
        _ => "edge-thickness-normal",
    };
    let pattern = match d.pattern.as_deref() {
        Some("dotted") => "edge-pattern-dotted",
        Some("dashed") => "edge-pattern-dashed",
        _ => "edge-pattern-solid",
    };
    let mut animation = String::new();
    if truthy(d.animate.as_ref()) {
        animation = "edge-animation-fast".into();
    }
    if let Some(a) = d.animation.as_ref().filter(|a| a.truthy()) {
        animation = format!("edge-animation-{}", a.to_js_string());
    }
    let class = format!(
        " {thickness} {pattern}{}{}",
        if d.classes.is_empty() {
            String::new()
        } else {
            format!(" {}", d.classes)
        },
        if animation.is_empty() {
            String::new()
        } else {
            format!(" {animation}")
        }
    );
    let from_classes = d.css_compiled_styles.join(";");
    let joined: String = d.style.iter().map(|s| format!("{s};")).collect();
    let tail_styles: String = d.style.iter().map(|s| format!(";{s}")).collect();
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
    let animated = matches!(d.animate, Some(YamlValue::Bool(true)))
        || truthy(d.animation.as_ref())
        || from_classes.contains("animation");
    if e.look == "neo" && !animated {
        let len = length(&path);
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
    // The label: moved by as much as the path's middle moved, when the path changed.
    if let Some(&mid) = points.get(points.len() / 2)
        && !label_coordinate_in_path(mid, &path)
    {
        changed = true;
    }
    let mut label_at = e.label;
    if changed {
        let nan = P {
            x: f64::NAN,
            y: f64::NAN,
        };
        let updated = label_position(&points).unwrap_or(nan);
        let original = label_position(e.points).unwrap_or(nan);
        label_at = P {
            x: e.label.x + (updated.x - original.x),
            y: e.label.y + (updated.y - original.y),
        };
    }
    Drawn {
        points: data_points,
        d: path,
        class,
        style,
        markers,
        label_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_paths_at_frames() {
        let frame = Bounds {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 100.0,
        };
        let pts = [
            P { x: 10.0, y: 100.0 },
            P { x: 10.0, y: 70.0 },
            P { x: 0.0, y: 0.0 },
        ];
        assert_eq!(
            cut(&pts, frame),
            vec![
                P { x: 10.0, y: 100.0 },
                P { x: 10.0, y: 70.0 },
                P {
                    x: 10.0 * 20.0 / 70.0,
                    y: 50.0
                }
            ]
        );
        // Straight down the middle, v12 takes the last point outside (`r === 0`), which is
        // there already.
        let pts = [
            P { x: 0.0, y: 100.0 },
            P { x: 0.0, y: 70.0 },
            P { x: 0.0, y: 0.0 },
        ];
        assert_eq!(cut(&pts, frame), pts[..2].to_vec());
    }

    #[test]
    fn writes_dash_arrays_as_v12() {
        assert_eq!(dash_array(0.0, 0.0, 4.0), "0 0  4");
        assert_eq!(dash_array(12.0, 0.0, 4.0), "0 0 2 2 2 2 4");
    }

    #[test]
    fn names_markers() {
        let m = marker("end", "arrow_point", "naiad", true, Some("red")).unwrap();
        assert_eq!(m.id, "naiad_agentflow-pointEnd-margin_red");
        assert!(marker("end", "none", "naiad", true, None).is_none());
    }
}
