// Ported from mermaid 12.3.0, `src/diagrams/venn/vennRenderer.ts` (where it places things:
// the chart venn.js draws, its second layout for the text nodes, `renderTextNodes` and
// `ensurePairwiseSubsets`), with what `VennDiagram` and `layout` of @upsetjs/venn.js 2.0.0
// compute for it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// venn.js: Copyright (c) 2013 Ben Frederickson, Copyright (c) 2021 Samuel Gratzl. MIT License.

//! The geometry of a venn diagram, as v12 computes it.
//!
//! v12 lays the sets out twice: venn.js's chart draws the circles, the intersections and
//! their labels (with venn.js's own padding of 15, and without the sets of size 0), and a
//! second `layout` call (with the config's padding, every set kept) places the text nodes.
//! Both draw from the same random numbers (see [`Random`]). The chart's labels never wrap:
//! v12 measures them in a detached element, which has no width.

use std::f64::consts::PI;

use naiad_core::{Diagnostic, Range};

use crate::config::VennConfig;
use crate::model::{Subset, VennModel, js_sort};
use crate::venn::{
    Area, Circle, JsMap, LayoutError, Point, Random, Work, intersection_area, normalize_solution,
    proto_key, scale_solution, text_centres, venn,
};

/// The width the font sizes are scaled from (the diagram's width over this).
pub const REFERENCE_WIDTH: f64 = 1600.0;

/// The seed of the random numbers venn.js starts large layouts from.
pub const SEED: u32 = 1;

/// The outline of an area.
#[derive(Debug, Clone, PartialEq)]
pub enum Outline {
    /// Nothing to draw (`M 0 0`): the sets do not all meet.
    Empty,
    /// A whole circle.
    Circle(Circle),
    /// Arcs, from `start` round to it again: each arc's radius, large-arc flag and end.
    Arcs {
        /// Where the outline starts.
        start: Point,
        /// The arcs, swept clockwise.
        arcs: Vec<(f64, bool, Point)>,
    },
}

/// A set or an intersection as the chart draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaDraw {
    /// Its sets.
    pub sets: Vec<String>,
    /// A set (a circle) rather than an intersection.
    pub circle: bool,
    /// For a set, its position among the sets (it picks the colour).
    pub index: usize,
    /// The outline.
    pub outline: Outline,
    /// The label's anchor (venn.js rounds it down to whole pixels).
    pub label_x: f64,
    /// The label's anchor.
    pub label_y: f64,
    /// The label (its words joined with single spaces).
    pub label: String,
}

/// A cell of a text node.
#[derive(Debug, Clone, PartialEq)]
pub struct TextItem {
    /// The cell (drawn with the debug layout).
    pub cell: [f64; 4],
    /// The text's box: left, top, width, height.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// The text: the label, else the id.
    pub text: String,
    /// The node's id (a style on it colours it).
    pub id: String,
}

/// The text nodes of one area.
#[derive(Debug, Clone, PartialEq)]
pub struct TextArea {
    /// The font size.
    pub font_size: f64,
    /// The circle the nodes sit in (drawn with the debug layout).
    pub debug_circle: Circle,
    /// The nodes.
    pub items: Vec<TextItem>,
}

/// A laid-out venn diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct VennLayout {
    /// The SVG's width.
    pub width: f64,
    /// The SVG's height.
    pub height: f64,
    /// The width over [`REFERENCE_WIDTH`]: the font sizes' scale.
    pub scale: f64,
    /// The title, when there is one.
    pub title: Option<String>,
    /// The height the title takes above the diagram.
    pub title_height: f64,
    /// The sets and intersections, in source order (with the pairs v12 adds for unions of
    /// three or more sets last).
    pub areas: Vec<AreaDraw>,
    /// The text nodes, by area.
    pub text_areas: Vec<TextArea>,
    /// Draw the debug outlines.
    pub debug: bool,
}

fn error(code: &'static str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error(code, message, Range::default())
}

fn layout_error(e: LayoutError) -> Diagnostic {
    match e {
        LayoutError::Thrown(message) => error("VENN_LAYOUT", message),
        LayoutError::TooMuchWork => error(
            "LAYOUT_LIMIT",
            "The diagram is too large to lay out: naiad stops the layout after a bounded \
             amount of work.",
        ),
    }
}

/// `ensurePairwiseSubsets`: a union of three or more sets also needs each pair; the pairs
/// not declared come last, sized a quarter of the smaller set.
pub fn ensure_pairwise_subsets(subsets: &[Subset]) -> Vec<Subset> {
    let mut existing: std::collections::HashSet<String> = subsets
        .iter()
        .map(|s| {
            let mut k = s.sets.clone();
            js_sort(&mut k);
            k.join("|")
        })
        .collect();
    let mut sizes: std::collections::HashMap<&str, f64> = std::collections::HashMap::new();
    for s in subsets {
        if let [one] = s.sets.as_slice() {
            sizes.insert(one, s.size);
        }
    }
    let mut out = subsets.to_vec();
    for subset in subsets.iter().filter(|s| s.sets.len() >= 3) {
        let mut members = subset.sets.clone();
        js_sort(&mut members);
        for i in 0..members.len() - 1 {
            for j in i + 1..members.len() {
                let pair = vec![members[i].clone(), members[j].clone()];
                if existing.insert(pair.join("|")) {
                    let size = match (sizes.get(pair[0].as_str()), sizes.get(pair[1].as_str())) {
                        (Some(&a), Some(&b)) => {
                            if a.is_nan() || b.is_nan() {
                                f64::NAN
                            } else {
                                a.min(b) / 4.0
                            }
                        }
                        _ => 2.5,
                    };
                    out.push(Subset {
                        sets: pair,
                        size,
                        label: Some(String::new()),
                    });
                }
            }
        }
    }
    out
}

fn areas(subsets: &[Subset]) -> Vec<Area> {
    subsets
        .iter()
        .map(|s| Area {
            sets: s.sets.clone(),
            size: s.size,
        })
        .collect()
}

/// The outline of the area the circles share (`intersectionAreaPath`).
fn outline(circles: &[Circle], work: &Work) -> Outline {
    if circles.is_empty() {
        return Outline::Empty;
    }
    let (_, arcs) = intersection_area(circles, work);
    match arcs.as_slice() {
        [] => Outline::Empty,
        [one] => Outline::Circle(one.circle),
        [first, ..] => Outline::Arcs {
            start: first.p2,
            arcs: arcs
                .iter()
                .map(|a| (a.circle.radius, a.large, a.p1))
                .collect(),
        },
    }
}

fn floor(v: f64) -> f64 {
    v.floor()
}

/// Lays the diagram out. The random numbers come from `random` (see [`SEED`]).
///
/// # Errors
///
/// A `VENN_SIZE` diagnostic where v12 draws `NaN`s (from negative sizes), `VENN_LAYOUT` where v12
/// throws (no sets at all, a set named like a member of JavaScript's `Object.prototype`
/// without a label), `VENN_COLOR` is the renderer's, and `LAYOUT_LIMIT` when the layout
/// would take too long.
pub fn layout_venn(
    model: &VennModel,
    config: &VennConfig,
    random: &mut Random,
) -> Result<VennLayout, Diagnostic> {
    let work = Work::default();
    let render_sets = ensure_pairwise_subsets(&model.subsets);
    let (width, height) = (config.width, config.height);
    let scale = width / REFERENCE_WIDTH;
    let title = (!model.title.is_empty()).then(|| model.title.clone());
    let title_height = if title.is_some() { 48.0 * scale } else { 0.0 };
    let inner_height = height - title_height;

    // The chart: the sets of size 0 left out, with every area that has one.
    let zero: Vec<&str> = render_sets
        .iter()
        .filter(|d| d.size == 0.0 && d.sets.len() == 1)
        .map(|d| d.sets[0].as_str())
        .collect();
    let data: Vec<Subset> = render_sets
        .iter()
        .filter(|d| !d.sets.iter().any(|s| zero.contains(&s.as_str())))
        .cloned()
        .collect();
    let mut labels: JsMap<String> = JsMap::default();
    for d in &data {
        if let Some(l) = d.label.as_ref().filter(|l| !l.is_empty()) {
            let key = d.sets.join(",");
            // Assigning a string to `__proto__` does nothing.
            if key != "__proto__" {
                labels.set(&key, l.clone());
            }
        }
    }
    let mut drawn = Vec::new();
    if !data.is_empty() {
        let solution = venn(&areas(&data), random, &work).map_err(layout_error)?;
        let solution = normalize_solution(&solution, PI / 2.0);
        let circles = scale_solution(&solution, width, inner_height, 15.0);
        let centres = text_centres(&circles, &areas(&data), &work).map_err(layout_error)?;
        let mut index = 0;
        for d in &data {
            let key = d.sets.join(",");
            let label = match labels.get(&key) {
                Some(l) => l.clone(),
                None if proto_key(&key) => {
                    return Err(error("VENN_LAYOUT", "label.split is not a function"));
                }
                None if d.sets.len() == 1 => d.sets[0].clone(),
                None => String::new(),
            };
            let mut cs = Vec::with_capacity(d.sets.len());
            for s in &d.sets {
                cs.push(*circles.get(s).ok_or_else(|| {
                    error(
                        "VENN_LAYOUT",
                        "Cannot read properties of undefined (reading 'radius')",
                    )
                })?);
            }
            let centre = centres.get(&key).copied().unwrap_or(Point {
                x: f64::NAN,
                y: f64::NAN,
            });
            let circle = d.sets.len() == 1;
            drawn.push(AreaDraw {
                sets: d.sets.clone(),
                circle,
                index: if circle { index } else { 0 },
                outline: outline(&cs, &work),
                label_x: floor(centre.x),
                label_y: floor(centre.y),
                label: label
                    .split(naiad_core::preprocess::is_space)
                    .filter(|w| !w.is_empty())
                    .collect::<Vec<_>>()
                    .join(" "),
            });
            if circle {
                index += 1;
            }
        }
    }

    // The second layout, for the text nodes: every set, the config's padding.
    let solution = venn(&areas(&render_sets), random, &work).map_err(layout_error)?;
    let solution = normalize_solution(&solution, PI / 2.0);
    let circles = scale_solution(&solution, width, inner_height, config.padding);
    let centres = text_centres(&circles, &areas(&render_sets), &work).map_err(layout_error)?;
    if work.exhausted() {
        return Err(layout_error(LayoutError::TooMuchWork));
    }
    // By area (the sets joined with `|`): its label centre, circles and label.
    let mut by_key: JsMap<(Point, Vec<Circle>, bool)> = JsMap::default();
    for area in &render_sets {
        let cs: Vec<Circle> = area
            .sets
            .iter()
            .filter_map(|s| circles.get(s).copied())
            .collect();
        let Some(&text) = centres.get(&area.sets.join(",")) else {
            continue;
        };
        let mut key = area.sets.clone();
        js_sort(&mut key);
        let has_label = area.label.as_ref().is_some_and(|l| !l.is_empty());
        by_key.set(&key.join("|"), (text, cs, has_label));
    }
    let text_areas = if model.text_nodes.is_empty() {
        Vec::new()
    } else {
        text_nodes(model, &by_key, scale)
    };
    let laid = VennLayout {
        width,
        height,
        scale,
        title,
        title_height,
        areas: drawn,
        text_areas,
        debug: config.use_debug_layout,
    };
    if laid.has_nan() {
        return Err(error(
            "VENN_SIZE",
            "The layout has positions that are not numbers (Mermaid 12 draws NaN); this \
             happens with negative sizes.",
        ));
    }
    Ok(laid)
}

impl VennLayout {
    /// Whether anything drawn is `NaN` (from a negative size, as in v12).
    fn has_nan(&self) -> bool {
        let circle = |c: &Circle| c.x.is_nan() || c.y.is_nan() || c.radius.is_nan();
        let point = |p: &Point| p.x.is_nan() || p.y.is_nan();
        self.areas.iter().any(|a| {
            a.label_x.is_nan()
                || a.label_y.is_nan()
                || match &a.outline {
                    Outline::Empty => false,
                    Outline::Circle(c) => circle(c),
                    Outline::Arcs { start, arcs } => {
                        point(start) || arcs.iter().any(|(r, _, p)| r.is_nan() || point(p))
                    }
                }
        }) || self.text_areas.iter().any(|t| {
            t.font_size.is_nan()
                || (self.debug && circle(&t.debug_circle))
                || t.items.iter().any(|i| {
                    [i.x, i.y, i.width, i.height].iter().any(|v| v.is_nan())
                        || (self.debug && i.cell.iter().any(|v| v.is_nan()))
                })
        })
    }
}

/// `renderTextNodes`: each area's text nodes in a grid inside the area's label circle.
fn text_nodes(
    model: &VennModel,
    by_key: &JsMap<(Point, Vec<Circle>, bool)>,
    scale: f64,
) -> Vec<TextArea> {
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, node) in model.text_nodes.iter().enumerate() {
        let key = node.sets.join("|");
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, list)) => list.push(i),
            None => groups.push((key, vec![i])),
        }
    }
    let mut out = Vec::new();
    for (key, nodes) in groups {
        let Some((centre, circles, has_label)) = by_key.get(&key) else {
            continue;
        };
        let (cx, cy) = (centre.x, centre.y);
        let min_radius = circles.iter().fold(f64::INFINITY, |acc, c| {
            if acc.is_nan() || c.radius.is_nan() {
                f64::NAN
            } else {
                acc.min(c.radius)
            }
        });
        let raw = circles.iter().fold(f64::INFINITY, |acc, c| {
            let v = c.radius - naiad_core::jsmath::hypot(cx - c.x, cy - c.y);
            if acc.is_nan() || v.is_nan() {
                f64::NAN
            } else {
                acc.min(v)
            }
        });
        let mut inner = if raw.is_finite() { raw.max(0.0) } else { 0.0 };
        if inner == 0.0 && min_radius.is_finite() {
            inner = min_radius * 0.6;
        }
        let inner_width = (80.0 * scale).max(inner * 2.0 * 0.95);
        let inner_height = (60.0 * scale).max(inner * 2.0 * 0.95);
        let label_offset_base = if *has_label {
            (32.0 * scale).min(inner * 0.25)
        } else {
            0.0
        };
        let label_offset = label_offset_base + if nodes.len() <= 2 { 30.0 * scale } else { 0.0 };
        let start_x = cx - inner_width / 2.0;
        let start_y = cy - inner_height / 2.0 + label_offset;
        let n = nodes.len() as f64;
        let cols = n.sqrt().ceil().max(1.0);
        let rows = (n / cols).ceil().max(1.0);
        let cell_width = inner_width / cols;
        let cell_height = inner_height / rows;
        let items = nodes
            .iter()
            .enumerate()
            .map(|(i, &k)| {
                let node = &model.text_nodes[k];
                let col = (i as f64) % cols;
                let row = (i as f64 / cols).floor();
                let x = start_x + cell_width * (col + 0.5);
                let y = start_y + cell_height * (row + 0.5);
                let (w, h) = (cell_width * 0.9, cell_height * 0.9);
                TextItem {
                    cell: [
                        start_x + cell_width * col,
                        start_y + cell_height * row,
                        cell_width,
                        cell_height,
                    ],
                    x: x - w / 2.0,
                    y: y - h / 2.0,
                    width: w,
                    height: h,
                    text: node.label.clone().unwrap_or_else(|| node.id.clone()),
                    id: node.id.clone(),
                }
            })
            .collect();
        out.push(TextArea {
            font_size: 40.0 * scale,
            debug_circle: Circle {
                x: cx,
                y: cy,
                radius: inner,
            },
            items,
        });
    }
    out
}
