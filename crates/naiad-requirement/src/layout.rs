// Ported from mermaid 12.3.0, `src/diagrams/requirement/requirementDb.ts` (`getData`),
// `src/diagrams/requirement/requirementRenderer.ts`,
// `src/rendering-util/rendering-elements/shapes/requirementBox.ts`,
// `src/rendering-util/layout-algorithms/dagre/index.js` (self loops, `nodesep`, `ranksep`),
// `src/rendering-util/rendering-elements/edges.js` (`insertEdge`, `fixCorners`,
// `positionEdgeLabel`), `src/rendering-util/rendering-elements/intersect/intersect-rect.js`,
// `src/utils.ts` (`calcLabelPosition`, `isLabelCoordinateInPath`, `insertTitle`) and
// `src/rendering-util/setupViewPortForSVG.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The geometry of a requirement diagram, as Mermaid 12 lays it out with `layout: dagre`.

use std::collections::{HashMap, HashSet};

use naiad_core::jsnum;
use naiad_core::text::{Font, Measurer, Style};
use naiad_core::v12::d3::line_basis;
use naiad_core::v12::dagre::graph::{Graph, Ids};
use naiad_core::v12::dagre::{self, EdgeInput, LabelPos, NodeInput, Point, RankDir};
use naiad_core::{Diagnostic, Range};

use crate::config::RequirementConfig;
use crate::label::{self, FONT_SIZE, Label};
use crate::model::RequirementModel;

/// Padding inside a box, and the gap below its name.
const PADDING: f64 = 20.0;
const GAP: f64 = 20.0;
/// The margins dagre leaves around the graph.
const MARGIN: f64 = 8.0;
/// The padding of the view box.
const VIEW_PADDING: f64 = 8.0;
/// The size Mermaid 12 measures the helper nodes of a self loop at.
const HELPER_SIZE: f64 = 0.1;

/// A label in a box, placed relative to the box's centre.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxLabel {
    /// Its lines.
    pub label: Label,
    /// Its top left corner.
    pub x: f64,
    /// Its top left corner.
    pub y: f64,
    /// Its style makes it bold (the name, or a `font-weight` style).
    pub bold: bool,
    /// Centred (the kind and the name) rather than left-aligned.
    pub centered: bool,
}

/// A requirement or element box.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxDraw {
    /// Its name.
    pub name: String,
    /// A requirement (or an element).
    pub requirement: bool,
    /// Its centre.
    pub x: f64,
    /// Its centre.
    pub y: f64,
    /// Its width.
    pub width: f64,
    /// Its height.
    pub height: f64,
    /// Its labels.
    pub labels: Vec<BoxLabel>,
    /// The divider's y relative to the centre, when the box has a body.
    pub divider: Option<f64>,
    /// Its classes, `default` first.
    pub classes: Vec<String>,
    /// Its styles (`style`, `classDef`, `class`), as `key:value`.
    pub css_styles: Vec<String>,
    /// Its colour slot: its position among the boxes.
    pub color_index: usize,
}

/// A node Mermaid 12 lays out: a box, or a helper of a self loop (not drawn).
#[derive(Debug, Clone, PartialEq)]
pub enum NodeDraw {
    /// A box.
    Box(BoxDraw),
    /// A helper of a self loop: its id and top left corner.
    Helper {
        /// Its id (`<name>---<name>---1` or `---2`).
        id: String,
        /// Its position.
        x: f64,
        /// Its position.
        y: f64,
    },
}

/// An edge's label, centred at `x`, `y`.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeLabelDraw {
    /// Its lines.
    pub label: Label,
    /// Its centre.
    pub x: f64,
    /// Its centre.
    pub y: f64,
}

/// An edge (a relationship, or a third of a self loop).
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeDraw {
    /// Its id: `<src>-<dst>-<n>`, or `<name>-cyclic-special-1`, `-mid`, `-2`.
    pub id: String,
    /// The relationship: `contains`, `satisfies`, ….
    pub kind: String,
    /// The points the path goes through, ends on the boxes' borders.
    pub points: Vec<Point>,
    /// The path (`d`).
    pub path: String,
    /// Starts with the `contains` marker.
    pub contains_start: bool,
    /// Ends with an arrow.
    pub arrow_end: bool,
    /// Dashed (all but `contains`).
    pub dashed: bool,
    /// Its label, when it has one.
    pub label: Option<EdgeLabelDraw>,
}

/// The title above the drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct TitleDraw {
    /// The text.
    pub text: String,
    /// Its centre.
    pub x: f64,
    /// Its baseline.
    pub y: f64,
}

/// A laid-out requirement diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct RequirementLayout {
    /// The nodes, in Mermaid 12's order (names that are array indices first).
    pub nodes: Vec<NodeDraw>,
    /// The edges, in Mermaid 12's order.
    pub edges: Vec<EdgeDraw>,
    /// The title.
    pub title: Option<TitleDraw>,
    /// The view box: x, y, width, height.
    pub view_box: (f64, f64, f64, f64),
}

/// The styles of `css` that style labels (`styles2String`), keyed and in order.
fn label_styles(css: &[String]) -> Vec<(String, String)> {
    let mut map: Vec<(String, String)> = Vec::new();
    for style in css {
        let mut parts = style.split(':');
        let key = parts.next().unwrap_or("").trim().to_owned();
        let value = parts
            .next()
            .map(|v| v.trim().to_owned())
            .unwrap_or_default();
        match map.iter_mut().find(|(k, _)| *k == key) {
            Some(entry) => entry.1 = value,
            None => map.push((key, value)),
        }
    }
    const LABEL_KEYS: [&str; 18] = [
        "color",
        "font-size",
        "font-family",
        "font-weight",
        "font-style",
        "text-decoration",
        "text-align",
        "text-transform",
        "line-height",
        "letter-spacing",
        "word-spacing",
        "text-shadow",
        "text-overflow",
        "white-space",
        "word-wrap",
        "word-break",
        "overflow-wrap",
        "hyphens",
    ];
    map.retain(|(k, _)| LABEL_KEYS.contains(&k.as_str()));
    map
}

/// Whether label styles make text bold, as a browser (and the fixtures' measurer) reads
/// `font-weight`.
fn bold_styles(styles: &[(String, String)]) -> bool {
    styles.iter().any(|(k, v)| {
        k == "font-weight"
            && (v.starts_with("bold")
                || (v.len() >= 3 && matches!(v.as_bytes()[0], b'6'..=b'9') && &v[1..3] == "00"))
    })
}

/// What a box shows: its texts (empty ones are not drawn), first the kind, then the name.
fn box_texts(model: &RequirementModel, index: usize) -> (bool, Vec<String>) {
    let opt = |label: &str, v: &str| {
        if v.is_empty() {
            String::new()
        } else {
            format!("{label}: {v}")
        }
    };
    if let Some(r) = model.requirements.get(index) {
        (
            true,
            vec![
                format!("&lt;&lt;{}&gt;&gt;", r.kind),
                r.name.clone(),
                opt("ID", &r.requirement_id),
                opt("Text", &r.text),
                opt("Risk", &r.risk),
                opt("Verification", &r.verify_method),
            ],
        )
    } else {
        let e = &model.elements[index - model.requirements.len()];
        (
            false,
            vec![
                "&lt;&lt;Element&gt;&gt;".to_owned(),
                e.name.clone(),
                opt("Type", &e.kind),
                opt("Doc Ref", &e.doc_ref),
            ],
        )
    }
}

/// `requirementBox`: the box's labels, size and divider (centred at 0, 0).
fn layout_box(
    model: &RequirementModel,
    index: usize,
    measurer: &dyn Measurer,
    family: &str,
) -> BoxDraw {
    let (requirement, texts) = box_texts(model, index);
    let (name, classes, css) = if requirement {
        let r = &model.requirements[index];
        (&r.name, &r.classes, &r.css_styles)
    } else {
        let e = &model.elements[index - model.requirements.len()];
        (&e.name, &e.classes, &e.css_styles)
    };
    let style_bold = bold_styles(&label_styles(css));
    // (label, top-left x, y before the move), in the order they are added.
    let mut placed: Vec<(Label, f64, f64, bool)> = Vec::new();
    let mut heights = [0.0; 6];
    let mut acc = 0.0;
    for (i, text) in texts.iter().enumerate() {
        let y_offset = match i {
            0 => 0.0,
            1 => heights[0],
            2 => heights[0] + heights[1] + GAP,
            _ => acc,
        };
        if text.is_empty() {
            heights[i] = 0.0;
        } else {
            let bold = style_bold || i == 1;
            let l = label::layout(text, bold, measurer, family);
            heights[i] = l.height;
            placed.push((l.clone(), -l.width / 2.0, -l.height / 2.0 + y_offset, bold));
        }
        if i == 1 {
            acc = heights[0] + heights[1] + GAP;
        } else if i >= 2 {
            acc += heights[i];
        }
    }
    // The last body line's height is not added (Mermaid 12 drops it).
    let last = texts.len() - 1;
    let body = acc - heights[last];
    // The union of the labels' boxes.
    let mut bounds: Option<(f64, f64, f64, f64)> = None;
    for (l, x, y, _) in &placed {
        if l.width == 0.0 && l.height == 0.0 {
            continue;
        }
        let b = (*x, *y, x + l.width, y + l.height);
        bounds = Some(match bounds {
            None => b,
            Some(a) => (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)),
        });
    }
    let (bw, bh) = bounds.map_or((0.0, 0.0), |b| (b.2 - b.0, b.3 - b.1));
    let width = bw + PADDING;
    let height = bh + PADDING;
    let x = -width / 2.0;
    let y = -height / 2.0;
    let labels = placed
        .into_iter()
        .enumerate()
        .map(|(i, (label, lx, ly, bold))| BoxLabel {
            x: if i < 2 { lx } else { x + PADDING / 2.0 },
            y: ly - height / 2.0 + PADDING,
            label,
            bold,
            centered: i < 2,
        })
        .collect();
    let divider = (body > heights[0] + heights[1] + GAP).then(|| y + heights[0] + heights[1] + GAP);
    BoxDraw {
        name: name.clone(),
        requirement,
        x: 0.0,
        y: 0.0,
        width,
        height,
        labels,
        divider,
        classes: classes.clone(),
        css_styles: css.clone(),
        color_index: index,
    }
}

/// `intersect.rect`: where the line from `point` to the node's centre meets its border.
fn intersect_rect(x: f64, y: f64, width: f64, height: f64, point: Point) -> Point {
    let dx = point.x - x;
    let dy = point.y - y;
    let mut w = width / 2.0;
    let mut h = height / 2.0;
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
    Point {
        x: x + sx,
        y: y + sy,
    }
}

/// `fixCorners`: right-angle corners get cut.
fn fix_corners(points: &[Point]) -> Vec<Point> {
    let mut corners = Vec::new();
    for i in 1..points.len().saturating_sub(1) {
        let (prev, curr, next) = (points[i - 1], points[i], points[i + 1]);
        if (prev.x == curr.x
            && curr.y == next.y
            && (curr.x - next.x).abs() > 5.0
            && (curr.y - prev.y).abs() > 5.0)
            || (prev.y == curr.y
                && curr.x == next.x
                && (curr.x - prev.x).abs() > 5.0
                && (curr.y - next.y).abs() > 5.0)
        {
            corners.push(i);
        }
    }
    let adjacent = |a: Point, b: Point, d: f64| {
        let (xd, yd) = (b.x - a.x, b.y - a.y);
        let len = (xd * xd + yd * yd).sqrt();
        let ratio = d / len;
        Point {
            x: b.x - ratio * xd,
            y: b.y - ratio * yd,
        }
    };
    let mut out = Vec::with_capacity(points.len() + corners.len() * 2);
    for i in 0..points.len() {
        if !corners.contains(&i) {
            out.push(points[i]);
            continue;
        }
        let (prev, next, corner) = (points[i - 1], points[i + 1], points[i]);
        let new_prev = adjacent(prev, corner, 5.0);
        let new_next = adjacent(next, corner, 5.0);
        let x_diff = new_next.x - new_prev.x;
        let y_diff = new_next.y - new_prev.y;
        out.push(new_prev);
        let a = 2.0_f64.sqrt() * 2.0;
        let mut new_corner = corner;
        if (next.x - prev.x).abs() > 10.0 && (next.y - prev.y).abs() >= 10.0 {
            let r = 5.0;
            new_corner = if corner.x == new_prev.x {
                Point {
                    x: if x_diff < 0.0 {
                        new_prev.x - r + a
                    } else {
                        new_prev.x + r - a
                    },
                    y: if y_diff < 0.0 {
                        new_prev.y - a
                    } else {
                        new_prev.y + a
                    },
                }
            } else {
                Point {
                    x: if x_diff < 0.0 {
                        new_prev.x - a
                    } else {
                        new_prev.x + a
                    },
                    y: if y_diff < 0.0 {
                        new_prev.y - r + a
                    } else {
                        new_prev.y + r - a
                    },
                }
            };
        }
        out.push(new_corner);
        out.push(new_next);
    }
    out
}

/// `calcLabelPosition`: the point halfway along `points`.
fn calc_label_position(points: &[Point]) -> Option<Point> {
    if points.len() == 1 {
        return Some(points[0]);
    }
    let dist = |a: Point, b: Point| ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
    let total: f64 = points.windows(2).map(|w| dist(w[1], w[0])).sum();
    let mut remaining = total / 2.0;
    let mut prev: Option<Point> = None;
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
                    return Some(Point {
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
fn label_coordinate_in_path(point: Point, d: &str) -> bool {
    let rounded_x = jsnum::to_string(jsnum::round(point.x));
    let rounded_y = jsnum::to_string(jsnum::round(point.y));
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
                let v = jsnum::parse_float(&d[i..k]);
                s.push_str(&jsnum::to_string(jsnum::round(v)));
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

/// The numbers of a path, as a box measurer reads them.
fn path_numbers(d: &str) -> Vec<f64> {
    d.split(|c: char| c.is_ascii_alphabetic() || c == ',')
        .filter(|s| !s.is_empty())
        .map(jsnum::parse_float)
        .collect()
}

/// A growing bounding box.
#[derive(Default)]
struct Bounds(Option<(f64, f64, f64, f64)>);

impl Bounds {
    fn add(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.0 = Some(match self.0 {
            None => (x0, y0, x1, y1),
            Some(a) => (
                jsnum::min(a.0, x0),
                jsnum::min(a.1, y0),
                jsnum::max(a.2, x1),
                jsnum::max(a.3, y1),
            ),
        });
    }
}

/// An edge as Mermaid 12 hands it to dagre.
struct GraphEdge {
    id: String,
    name: String,
    v: String,
    w: String,
    /// The relationship's ends (a self loop's helpers end at its box).
    start: String,
    end: String,
    kind: String,
    label: String,
    contains_start: bool,
    arrow_end: bool,
    dashed: bool,
}

/// Lays out `model`: Mermaid 12's boxes, dagre's layout, its edges and the view box.
///
/// # Errors
///
/// An error diagnostic where Mermaid 12 fails: a relationship with a box that does not
/// exist (`REQUIREMENT_UNKNOWN_BOX`), or a layout dagre cannot finish
/// (`REQUIREMENT_LAYOUT`); and `NODE_LIMIT` where naiad stops: a layout that would need more
/// than [`dagre::MAX_NODES`] nodes, or more work than dagre's work limits.
pub fn layout_requirement(
    model: &RequirementModel,
    config: &RequirementConfig,
    measurer: &dyn Measurer,
    family: &str,
) -> Result<RequirementLayout, Diagnostic> {
    // `getData`: the requirements, then the elements; one node per name (a later box of
    // the same name replaces an earlier one where it was).
    let count = model.requirements.len() + model.elements.len();
    let mut boxes: Vec<BoxDraw> = Vec::new();
    let mut by_name: HashMap<String, usize> = HashMap::new();
    for i in 0..count {
        let b = layout_box(model, i, measurer, family);
        match by_name.get(&b.name) {
            Some(&k) => boxes[k] = b,
            None => {
                by_name.insert(b.name.clone(), boxes.len());
                boxes.push(b);
            }
        }
    }
    // The edges, with each self loop as two helper nodes and three edges.
    let mut helpers: Vec<String> = Vec::new();
    let mut helper_set: HashSet<String> = HashSet::new();
    let mut edges: Vec<GraphEdge> = Vec::new();
    let mut edge_at: HashMap<(String, String, String), usize> = HashMap::new();
    let mut push_edge = |edges: &mut Vec<GraphEdge>, e: GraphEdge| {
        let key = (e.v.clone(), e.w.clone(), e.name.clone());
        match edge_at.get(&key) {
            Some(&k) => edges[k] = e,
            None => {
                edge_at.insert(key, edges.len());
                edges.push(e);
            }
        }
    };
    for (counter, rel) in model.relations.iter().enumerate() {
        let id = format!("{}-{}-{counter}", rel.src, rel.dst);
        // An unknown end is `undefined`, which names a node only when a box has that name.
        let end = |name: &str| {
            let name = if by_name.contains_key(name) {
                name
            } else {
                "undefined"
            };
            by_name.contains_key(name).then(|| name.to_owned())
        };
        let (Some(start), Some(finish)) = (end(&rel.src), end(&rel.dst)) else {
            let missing =
                if !by_name.contains_key(rel.src.as_str()) && !by_name.contains_key("undefined") {
                    &rel.src
                } else {
                    &rel.dst
                };
            return Err(Diagnostic::error(
                "REQUIREMENT_UNKNOWN_BOX",
                format!(
                    "The relationship {id} names {missing}, which is not a requirement or an \
                     element (Mermaid 12 cannot draw it)."
                ),
                Range::default(),
            ));
        };
        let contains = rel.kind == "contains";
        let label = format!("&lt;&lt;{}&gt;&gt;", rel.kind);
        if start == finish {
            let n = &start;
            let h1 = format!("{n}---{n}---1");
            let h2 = format!("{n}---{n}---2");
            for h in [&h1, &h2] {
                if helper_set.insert(h.clone()) {
                    helpers.push(h.clone());
                }
            }
            let part = |id: String, name: String, v: &str, w: &str| GraphEdge {
                id,
                name,
                v: v.to_owned(),
                w: w.to_owned(),
                start: n.clone(),
                end: n.clone(),
                kind: rel.kind.clone(),
                label: String::new(),
                contains_start: false,
                arrow_end: false,
                dashed: !contains,
            };
            let mut first = part(
                format!("{n}-cyclic-special-1"),
                format!("{n}-cyclic-special-0"),
                n,
                &h1,
            );
            first.contains_start = contains;
            let mut mid = part(
                format!("{n}-cyclic-special-mid"),
                format!("{n}-cyclic-special-1"),
                &h1,
                &h2,
            );
            mid.label = label;
            let mut last = part(
                format!("{n}-cyclic-special-2"),
                format!("{n}-cyclic-special-2"),
                &h2,
                n,
            );
            last.arrow_end = !contains;
            push_edge(&mut edges, first);
            push_edge(&mut edges, mid);
            push_edge(&mut edges, last);
        } else {
            push_edge(
                &mut edges,
                GraphEdge {
                    name: id.clone(),
                    id,
                    v: start.clone(),
                    w: finish.clone(),
                    start,
                    end: finish,
                    kind: rel.kind.clone(),
                    label,
                    contains_start: contains,
                    arrow_end: !contains,
                    dashed: !contains,
                },
            );
        }
    }

    // dagre.
    let mut nodes_in: Vec<NodeInput> = boxes
        .iter()
        .map(|b| NodeInput {
            id: b.name.clone(),
            width: b.width,
            height: b.height,
            parent: None,
        })
        .collect();
    nodes_in.extend(helpers.iter().map(|h| NodeInput {
        id: h.clone(),
        width: HELPER_SIZE,
        height: HELPER_SIZE,
        parent: None,
    }));
    let labels: Vec<Option<Label>> = edges
        .iter()
        .map(|e| (!e.label.is_empty()).then(|| label::layout(&e.label, false, measurer, family)))
        .collect();
    let edges_in: Vec<EdgeInput> = edges
        .iter()
        .zip(&labels)
        .map(|(e, l)| EdgeInput {
            width: l.as_ref().map_or(0.0, |l| l.width),
            height: l.as_ref().map_or(0.0, |l| l.height),
            labelpos: LabelPos::C,
            ..EdgeInput::new(e.v.clone(), e.w.clone(), Some(e.name.clone()))
        })
        .collect();
    let spacing = |v: f64| if v == 0.0 { 50.0 } else { v };
    let dagre_config = dagre::Config {
        rankdir: match model.direction.as_str() {
            "BT" => RankDir::BT,
            "LR" => RankDir::LR,
            "RL" => RankDir::RL,
            _ => RankDir::TB,
        },
        nodesep: spacing(config.node_spacing),
        ranksep: spacing(config.rank_spacing),
        marginx: MARGIN,
        marginy: MARGIN,
        ..dagre::Config::default()
    };
    let laid = dagre::layout(&dagre_config, &nodes_in, &edges_in).map_err(|e| match e {
        dagre::Error::TooLarge => Diagnostic::error(
            "NODE_LIMIT",
            "The requirement diagram is too large to lay out.",
            Range::default(),
        ),
        e => Diagnostic::error(
            "REQUIREMENT_LAYOUT",
            format!("Mermaid 12 cannot lay this diagram out: {e}."),
            Range::default(),
        ),
    })?;
    let mut centre: HashMap<&str, (f64, f64, f64, f64)> = HashMap::new();
    for (n, p) in nodes_in.iter().zip(&laid.nodes) {
        centre.insert(&n.id, (p.x, p.y, n.width, n.height));
    }
    for (b, p) in boxes.iter_mut().zip(&laid.nodes) {
        b.x = p.x;
        b.y = p.y;
    }

    let mut bounds = Bounds::default();
    // The nodes, in the graph's order.
    let order = {
        let mut ids = Ids::default();
        let mut g: Graph<(), ()> = Graph::new(true, true, true);
        let names: Vec<_> = nodes_in.iter().map(|n| ids.intern(&n.id)).collect();
        for &id in &names {
            g.ensure_node(id);
        }
        let index: HashMap<_, usize> = names.iter().enumerate().map(|(i, &n)| (n, i)).collect();
        g.nodes()
            .into_iter()
            .filter_map(|id| index.get(&id).copied())
            .collect::<Vec<_>>()
    };
    let mut nodes = Vec::with_capacity(order.len());
    for i in order {
        if i < boxes.len() {
            let b = boxes[i].clone();
            bounds.add(
                b.x - b.width / 2.0,
                b.y - b.height / 2.0,
                b.x + b.width / 2.0,
                b.y + b.height / 2.0,
            );
            nodes.push(NodeDraw::Box(b));
        } else {
            let p = laid.nodes[i];
            bounds.add(p.x, p.y, p.x + HELPER_SIZE, p.y + HELPER_SIZE);
            nodes.push(NodeDraw::Helper {
                id: nodes_in[i].id.clone(),
                x: p.x,
                y: p.y,
            });
        }
    }

    // The edges.
    let mut drawn = Vec::with_capacity(edges.len());
    let unplaced = || {
        Diagnostic::error(
            "REQUIREMENT_LAYOUT",
            "Mermaid 12 cannot place an edge label: Could not find a suitable point for the \
             given distance."
                .to_owned(),
            Range::default(),
        )
    };
    for ((e, out), l) in edges.iter().zip(&laid.edges).zip(labels) {
        let original = &out.points;
        if original.len() < 3 {
            return Err(Diagnostic::error(
                "REQUIREMENT_LAYOUT",
                "Mermaid 12 cannot draw an edge between ranks that touch.".to_owned(),
                Range::default(),
            ));
        }
        let (tx, ty, tw, th) = centre[e.start.as_str()];
        let (hx, hy, hw, hh) = centre[e.end.as_str()];
        let mut points: Vec<Point> = original[1..original.len() - 1].to_vec();
        let first = intersect_rect(tx, ty, tw, th, points[0]);
        let last = intersect_rect(hx, hy, hw, hh, *points.last().expect("not empty"));
        points.insert(0, first);
        points.push(last);
        let line: Vec<Point> = points.iter().copied().filter(|p| !p.y.is_nan()).collect();
        let line = fix_corners(&line);
        let pairs: Vec<(f64, f64)> = line.iter().map(|p| (p.x, p.y)).collect();
        let path = line_basis(&pairs).unwrap_or_default();
        for pair in path_numbers(&path).chunks(2) {
            if let [x, y] = pair {
                bounds.add(*x, *y, *x, *y);
            }
        }
        let mid = points[points.len() / 2];
        let updated = !label_coordinate_in_path(mid, &path);
        let label = match l {
            Some(label) => {
                let (mut x, mut y) = out.label.map_or((f64::NAN, f64::NAN), |p| (p.x, p.y));
                if updated {
                    let a = calc_label_position(&points).ok_or_else(unplaced)?;
                    let b = calc_label_position(original).ok_or_else(unplaced)?;
                    x += a.x - b.x;
                    y += a.y - b.y;
                }
                if label.width != 0.0 || label.height != 0.0 {
                    bounds.add(
                        x - label.width / 2.0,
                        y - label.height / 2.0,
                        x + label.width / 2.0,
                        y + label.height / 2.0,
                    );
                }
                Some(EdgeLabelDraw { label, x, y })
            }
            None => None,
        };
        drawn.push(EdgeDraw {
            id: e.id.clone(),
            kind: e.kind.clone(),
            points,
            path,
            contains_start: e.contains_start,
            arrow_end: e.arrow_end,
            dashed: e.dashed,
            label,
        });
    }

    // The title, centred over what is drawn, and the view box.
    let title = (!model.title.is_empty()).then(|| {
        let (x0, _, x1, _) = bounds.0.unwrap_or((0.0, 0.0, 0.0, 0.0));
        let x = x0 + (x1 - x0) / 2.0;
        let y = -config.title_top_margin;
        let text: String = collapse_spaces(&model.title);
        let font = Font {
            family: family.to_owned(),
            size: FONT_SIZE,
            weight: 400,
        };
        let w = measurer.width(&text, &font, Style::NONE);
        let m = measurer.metrics(&font);
        if !text.is_empty() {
            bounds.add(x - w / 2.0, y - m.ascent, x + w / 2.0, y + m.descent);
        }
        TitleDraw {
            text: model.title.clone(),
            x,
            y,
        }
    });
    let (x0, y0, x1, y1) = bounds.0.unwrap_or((0.0, 0.0, 0.0, 0.0));
    let view_box = (
        x0 - VIEW_PADDING,
        y0 - VIEW_PADDING,
        x1 - x0 + 2.0 * VIEW_PADDING,
        y1 - y0 + 2.0 * VIEW_PADDING,
    );
    Ok(RequirementLayout {
        nodes,
        edges: drawn,
        title,
        view_box,
    })
}

/// Runs of white space as one space, as the box measurer reads a `<text>`.
fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\r') {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_label_coordinates_as_v12() {
        let p = Point { x: 82.48, y: 157.0 };
        assert!(label_coordinate_in_path(p, "M82.48,120L82.48,126.167"));
        assert!(!label_coordinate_in_path(
            Point { x: 3.4, y: 9.0 },
            "M1.6,2L5,7"
        ));
        assert_eq!(
            path_numbers("M1,2C3,-4.5,5,6L7,8"),
            [1.0, 2.0, 3.0, -4.5, 5.0, 6.0, 7.0, 8.0]
        );
    }

    #[test]
    fn halves_paths() {
        let pts = [Point { x: 0.0, y: 0.0 }, Point { x: 0.0, y: 10.0 }];
        assert_eq!(calc_label_position(&pts), Some(Point { x: 0.0, y: 5.0 }));
        assert_eq!(calc_label_position(&[]), None);
    }
}
