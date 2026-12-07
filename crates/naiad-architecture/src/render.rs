// Ported from @mermaid-js/diagram-architecture 13.0.0-beta.5, `src/render/render.ts`,
// `src/render/edges.ts`, `src/render/assets.ts` and `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws a laid-out architecture diagram in v12's order: `g.architecture-edges`, then
//! `g.architecture-services` (services, then junctions), then `g.architecture-groups`, drawn
//! last with no fill so the edges and services show through. Services and junctions are
//! translated to their corner; everything else has absolute coordinates.

use std::collections::HashMap;

use naiad_core::jsnum;
use naiad_core::layout::{LayoutModelEdge, LayoutModelNode, Side as LSide};
use naiad_core::svg::{
    Attr, PathBuilder, Root, SvgWriter, Value, open_root, rotate, scale, transforms, translate,
};
use naiad_core::text::{Font, Inline, LabelBox, LabelOptions, Measurer, layout_label_with};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use crate::builtins::{ART_SIZE, BUILTIN_PACK, WHITE, builtin, draw_builtin};
use crate::layout::{
    ArchitectureLayout, METRICS, NodeKind, NodeView, Sizes, read_architecture_label,
};
use crate::model::{ArchitectureModel, Edge, Side};
use naiad_core::icons::Glyph;

/// Icons drawn as v12's `?` square.
pub const ICON_NOT_RENDERED: &str = "ICON_NOT_RENDERED";
/// An arrowhead shrunk to fit its line.
pub const ARCHITECTURE_ARROW_SHRUNK: &str = "ARCHITECTURE_ARROW_SHRUNK";
/// An edge the engine routed no line for.
pub const ARCHITECTURE_EDGE_NOT_DRAWN: &str = "ARCHITECTURE_EDGE_NOT_DRAWN";

/// How many names a warning lists, and how long each may be, before it says "and n more".
const LISTED: usize = 8;
const LONGEST: usize = 60;
const ELLIPSIS: &str = "…";

#[derive(Clone, Copy, Debug, PartialEq)]
struct P {
    x: f64,
    y: f64,
}

/// The theme paints, read before the root so that its style declares them.
struct Paints {
    edge: String,
    edge_width: String,
    arrow: String,
    border: String,
    border_width: String,
    dash: String,
    text: String,
}

impl Paints {
    fn read(theme: &Theme, dash: f64) -> Self {
        Self {
            edge: theme.color("archEdgeColor"),
            edge_width: theme.length("archEdgeWidth"),
            arrow: theme.color("archEdgeArrowColor"),
            border: theme.color("archGroupBorderColor"),
            border_width: theme.length("archGroupBorderWidth"),
            // A plain number: v12's `stroke-dasharray: 8`.
            dash: naiad_core::svg::num(dash),
            text: theme.color("textColor"),
        }
    }
}

/// A placed edge label.
struct PlacedLabel {
    label: LabelBox,
    at: P,
    angle: f64,
    about: P,
    extent: (f64, f64, f64, f64),
}

/// Where an edge's line, heads and label go.
struct EdgeScene {
    ast: String,
    points: Vec<P>,
    heads: Vec<Vec<f64>>,
    shrunk: bool,
    label: Option<PlacedLabel>,
}

fn s(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn side_of(side: LSide) -> Side {
    match side {
        LSide::Left => Side::Left,
        LSide::Right => Side::Right,
        LSide::Top => Side::Top,
        LSide::Bottom => Side::Bottom,
    }
}

/// v12's arrowhead for an end on `side` at `end`, `size` across, its tip `tip` past the end,
/// into the node.
fn arrowhead(side: Side, end: P, size: f64, tip: f64) -> Vec<f64> {
    let h = size / 2.0;
    let (x, y, pts) = match side {
        Side::Left => (
            end.x - size + tip,
            end.y - h,
            [size, h, 0.0, size, 0.0, 0.0],
        ),
        Side::Right => (end.x - tip, end.y - h, [0.0, h, size, 0.0, size, size]),
        Side::Top => (
            end.x - h,
            end.y - size + tip,
            [0.0, 0.0, size, 0.0, h, size],
        ),
        Side::Bottom => (end.x - h, end.y - tip, [h, 0.0, size, size, 0.0, size]),
    };
    pts.iter()
        .enumerate()
        .map(|(i, v)| v + if i % 2 == 0 { x } else { y })
        .collect()
}

/// An edge end: its box and whether it is a junction.
struct End<'a> {
    node: &'a LayoutModelNode,
    junction: bool,
}

/// `p` run on along its side's axis to where v12 ended the edge on `end`.
fn end_point(p: P, side: Side, group: bool, end: Option<&End<'_>>, sizes: &Sizes) -> P {
    let Some(end) = end else { return p };
    if group {
        return p;
    }
    let b = end.node;
    if end.junction {
        return if side.horizontal() {
            P { x: b.x, y: p.y }
        } else {
            P { x: p.x, y: b.y }
        };
    }
    if side.horizontal() && b.width > sizes.icon_size {
        let half = sizes.icon_size / 2.0;
        return P {
            x: if side == Side::Left {
                b.x - half
            } else {
                b.x + half
            },
            y: p.y,
        };
    }
    p
}

/// The route without repeated points or points in the middle of a straight run.
fn corners(points: &[P]) -> Vec<P> {
    let mut out: Vec<P> = Vec::new();
    for &p in points {
        let len = out.len();
        if let Some(last) = out.last()
            && last.x == p.x
            && last.y == p.y
        {
            continue;
        }
        if len >= 2 {
            let before = out[len - 2];
            let last = out[len - 1];
            if (before.x == last.x && last.x == p.x) || (before.y == last.y && last.y == p.y) {
                out.pop();
            }
        }
        out.push(p);
    }
    out
}

fn length_of(points: &[P]) -> f64 {
    let mut sum = 0.0;
    for i in 1..points.len() {
        sum += jsnum::hypot(points[i].x - points[i - 1].x, points[i].y - points[i - 1].y);
    }
    sum
}

/// The box a `width` × `height` label centred on `at` covers once turned `angle` degrees.
fn turned_extent(at: P, width: f64, height: f64, angle: f64) -> (f64, f64, f64, f64) {
    let r = (angle * std::f64::consts::PI) / 180.0;
    let c = r.cos().abs();
    let sn = r.sin().abs();
    let hw = (width * c + height * sn) / 2.0;
    let hh = (width * sn + height * c) / 2.0;
    (at.x - hw, at.y - hh, at.x + hw, at.y + hh)
}

/// v12's `getArchitectureDirectionXYFactors`: which way from the corner a bend's label goes.
fn bend_factors(lhs: Side, rhs: Side) -> (f64, f64) {
    let has = |s: Side| lhs == s || rhs == s;
    if has(Side::Left) {
        return if has(Side::Top) {
            (1.0, 1.0)
        } else {
            (1.0, -1.0)
        };
    }
    if has(Side::Bottom) {
        (-1.0, -1.0)
    } else {
        (-1.0, 1.0)
    }
}

fn distance(a: P, b: P) -> f64 {
    jsnum::hypot(b.x - a.x, b.y - a.y)
}

/// Each head's size: `arrow`, but no more than keeps its base on its own end segment.
fn head_sizes(edge: &Edge, points: &[P], sizes: &Sizes) -> (f64, f64) {
    let k = points.len();
    let first = distance(points[0], points[1]);
    let last = distance(points[k - 2], points[k - 1]);
    let shared = k == 2 && edge.lhs_into && edge.rhs_into;
    let fit = |leg: f64| {
        jsnum::max(
            0.0,
            jsnum::min(
                sizes.arrow,
                (if shared { leg / 2.0 } else { leg }) + sizes.arrow_tip,
            ),
        )
    };
    (fit(first), fit(last))
}

#[derive(Clone, Copy, PartialEq)]
enum Axis {
    X,
    Y,
    Xy,
}

fn axis_of(lhs: Side, rhs: Side) -> Axis {
    if lhs.horizontal() != rhs.horizontal() {
        return Axis::Xy;
    }
    if lhs.horizontal() { Axis::X } else { Axis::Y }
}

/// v12's wrap width: the line, two thirds of it on Y, half on a bend.
fn wrap_width(axis: Axis, dx: f64, dy: f64) -> f64 {
    match axis {
        Axis::X => dx,
        Axis::Y => dy / METRICS.vertical_label_wrap,
        Axis::Xy => dx / 2.0,
    }
}

/// The point halfway along `points`.
fn middle_of(points: &[P]) -> P {
    let half = length_of(points) / 2.0;
    let mut walked = 0.0;
    for i in 1..points.len() {
        let a = points[i - 1];
        let b = points[i];
        let step = jsnum::hypot(b.x - a.x, b.y - a.y);
        if walked + step >= half && step > 0.0 {
            let t = (half - walked) / step;
            return P {
                x: a.x + (b.x - a.x) * t,
                y: a.y + (b.y - a.y) * t,
            };
        }
        walked += step;
    }
    points[0]
}

struct Ctx<'a> {
    font: &'a Font,
    measurer: &'a dyn Measurer,
    sizes: &'a Sizes,
    inline: &'a Inline,
    theme: &'a Theme,
}

#[allow(clippy::too_many_arguments)]
fn place_label(
    ctx: &Ctx<'_>,
    edge: &Edge,
    route: &LayoutModelEdge,
    measured: &LabelBox,
    lhs: Side,
    rhs: Side,
    points: &[P],
) -> Option<PlacedLabel> {
    let raw = &route.points;
    let bends = points.len().saturating_sub(2);
    let route_label = route.label.map(|l| P { x: l.x, y: l.y });
    if bends > 1 {
        // `compass`'s router: flat, where the engine made room for it.
        let at = route_label.unwrap_or_else(|| middle_of(points));
        return Some(PlacedLabel {
            label: measured.clone(),
            at,
            angle: 0.0,
            about: at,
            extent: turned_extent(at, measured.width, measured.height, 0.0),
        });
    }
    let start = points[0];
    let end = points[points.len() - 1];
    let mid = if bends == 1 {
        points[1]
    } else {
        route_label.unwrap_or_else(|| {
            let (a, b) = (&raw[0], &raw[raw.len() - 1]);
            P {
                x: (a.x + b.x) / 2.0,
                y: (a.y + b.y) / 2.0,
            }
        })
    };
    let dx = (start.x - end.x).abs();
    let dy = (start.y - end.y).abs();
    let axis = axis_of(lhs, rhs);
    let wrap = wrap_width(axis, dx, dy);
    let title = edge.title.as_deref().unwrap_or("");
    // Read by core's label handler (#1368), as every other architecture label.
    let source = read_architecture_label(title, edge.title_markdown, ctx.theme);
    let label = layout_label_with(
        &source.text,
        ctx.font,
        if wrap > 0.0 { wrap } else { f64::INFINITY },
        ctx.measurer,
        LabelOptions {
            inline: Some(ctx.inline),
            markup: source.markup,
            ..LabelOptions::default()
        },
    );
    if label.lines.is_empty() {
        return None;
    }
    if axis == Axis::Xy {
        let (fx, fy) = bend_factors(lhs, rhs);
        let angle = -fx * fy * METRICS.bend_label_turn;
        // The turned label's box is square, (w + h) / √2 a side.
        let side = (label.width + label.height) / std::f64::consts::SQRT_2;
        let at = P {
            x: mid.x + (fx * side) / 2.0,
            y: mid.y + (fy * side) / 2.0,
        };
        let extent = turned_extent(at, label.width, label.height, angle);
        return Some(PlacedLabel {
            label,
            at,
            angle,
            about: at,
            extent,
        });
    }
    // v12's text hung from the midpoint: the first line's middle 1em below it.
    let drop = ctx.font.size + (label.height - label.line_height) / 2.0;
    let at = P {
        x: mid.x,
        y: mid.y + drop,
    };
    if axis == Axis::X {
        let extent = turned_extent(at, label.width, label.height, 0.0);
        return Some(PlacedLabel {
            label,
            at,
            angle: 0.0,
            about: mid,
            extent,
        });
    }
    // Turned −90° about the midpoint: the hang becomes a step to the right of the line.
    let centre = P {
        x: mid.x + drop,
        y: mid.y,
    };
    let extent = turned_extent(
        centre,
        label.width,
        label.height,
        METRICS.vertical_label_turn,
    );
    Some(PlacedLabel {
        label,
        at,
        angle: METRICS.vertical_label_turn,
        about: mid,
        extent,
    })
}

#[allow(clippy::too_many_arguments)]
fn edge_scene(
    ctx: &Ctx<'_>,
    edge: &Edge,
    route: &LayoutModelEdge,
    source: Option<&End<'_>>,
    target: Option<&End<'_>>,
    label: Option<&LabelBox>,
) -> EdgeScene {
    let sizes = ctx.sizes;
    let raw: Vec<P> = route.points.iter().map(|p| P { x: p.x, y: p.y }).collect();
    let lhs = side_of(route.ports.0);
    let rhs = side_of(route.ports.1);
    let start = end_point(raw[0], lhs, edge.lhs_group, source, sizes);
    let end = end_point(raw[raw.len() - 1], rhs, edge.rhs_group, target, sizes);
    let mut all = Vec::with_capacity(raw.len());
    all.push(start);
    all.extend_from_slice(&raw[1..raw.len() - 1]);
    all.push(end);
    let points = corners(&all);
    let line = if points.len() > 1 {
        points
    } else {
        vec![start, end]
    };
    let (start_head, end_head) = head_sizes(edge, &line, sizes);
    let mut heads = Vec::new();
    if edge.lhs_into {
        heads.push(arrowhead(lhs, start, start_head, sizes.arrow_tip));
    }
    if edge.rhs_into {
        heads.push(arrowhead(rhs, end, end_head, sizes.arrow_tip));
    }
    let shrunk =
        (edge.lhs_into && start_head < sizes.arrow) || (edge.rhs_into && end_head < sizes.arrow);
    let placed = label.and_then(|l| place_label(ctx, edge, route, l, lhs, rhs, &line));
    EdgeScene {
        ast: edge.ast_id.clone(),
        points: line,
        heads,
        shrunk,
        label: placed,
    }
}

/// `names` for a warning: the first few quoted, each cut to its longest, then "and n more".
fn list_names(names: &[String]) -> String {
    let quoted: Vec<String> = names
        .iter()
        .take(LISTED)
        .map(|n| {
            let units: Vec<u16> = n.encode_utf16().take(LONGEST).collect();
            jsnum::json_string(&String::from_utf16_lossy(&units))
        })
        .collect();
    let quoted = quoted.join(", ");
    if names.len() > LISTED {
        format!("{quoted} and {} more", names.len() - LISTED)
    } else {
        quoted
    }
}

/// Writes the art of a built-in icon in a `size` square with its corner at `at`.
fn draw_art(w: &mut SvgWriter, name: &str, size: f64, at: P) {
    let k = size / ART_SIZE;
    let mut parts = Vec::new();
    if at.x != 0.0 || at.y != 0.0 {
        parts.push(translate(at.x, at.y));
    }
    if k != 1.0 {
        parts.push(scale(k, k));
    }
    let t = if parts.is_empty() {
        None
    } else {
        let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
        Some(transforms(&refs))
    };
    draw_builtin(w, name, t);
}

/// Draws the icon `name` in a `size` square with its corner at `at`: a built-in, the icons
/// extension's glyph, or v12's `?` square. True when it drew the `?` for a name no extension
/// warned about (the render's one `ICON_NOT_RENDERED` lists it).
fn draw_icon(w: &mut SvgWriter, inline: &Inline, name: &str, size: f64, at: P) -> bool {
    if let Some(own) = builtin(name) {
        draw_art(w, own, size, at);
        return false;
    }
    let glyph = naiad_core::icons::glyph(inline, name, size, Some(BUILTIN_PACK), None);
    if let Glyph::Drawn(g) = &glyph {
        w.open(
            "g",
            &[("transform", Some(Value::Str(translate(at.x, at.y))))],
        );
        w.fragment(g);
        w.close();
        return false;
    }
    draw_art(w, "unknown", size, at);
    !matches!(glyph, Glyph::Unresolved)
}

/// A text icon's text: laid out as a label wrapped to the square less v12's 1 px margin, cut
/// to the lines that fit and to the width, the last kept line ending in an ellipsis where
/// anything was cut. `None` when not one line fits.
fn fit_text_icon(text: &str, markdown: bool, ctx: &Ctx<'_>) -> Option<LabelBox> {
    let sizes = ctx.sizes;
    let room = sizes.icon_size - 2.0 * sizes.icon_text_margin;
    if room.is_nan() || room <= 0.0 {
        return None;
    }
    // Read by core's label handler (#1368), as every other architecture label.
    let source = read_architecture_label(text, markdown, ctx.theme);
    let label = layout_label_with(
        &source.text,
        ctx.font,
        room,
        ctx.measurer,
        LabelOptions {
            inline: Some(ctx.inline),
            markup: source.markup,
            ..LabelOptions::default()
        },
    );
    let bottoms = line_bottoms(&label);
    let mut most = 0;
    while most < bottoms.len() && bottoms[most] <= room {
        most += 1;
    }
    if most < 1 {
        return None;
    }
    let cut = label.lines.len() > most;
    if !cut && label.width <= room {
        return Some(label);
    }
    let mut lines = Vec::new();
    let mut widths = Vec::new();
    let mut indents = Vec::new();
    for i in 0..most {
        let mut runs = label.lines[i].clone();
        let mut width = label.widths[i];
        if width > room || (cut && i == most - 1) {
            (runs, width) = with_ellipsis(&runs, room, ctx);
        }
        lines.push(runs);
        widths.push(width);
        indents.push(label.indents.get(i).copied().unwrap_or(0.0));
    }
    let width = widths.iter().copied().fold(0.0, jsnum::max);
    Some(LabelBox {
        lines,
        widths,
        indents,
        width,
        height: bottoms[most - 1],
        baselines: label
            .baselines
            .as_ref()
            .map(|b| b[..most.min(b.len())].to_vec()),
        ..label
    })
}

/// Where each line of `label` ends, down from its top: `lineHeight` apart, or as far as an
/// inline box grew a line (a line is as tall as its tallest box above and below the baseline).
fn line_bottoms(label: &LabelBox) -> Vec<f64> {
    label
        .lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let Some(baselines) = &label.baselines else {
                return (i + 1) as f64 * label.line_height;
            };
            let mut below = label.line_height - label.baseline;
            for b in line.iter().filter_map(|r| r.inline.as_ref()) {
                below = jsnum::max(below, b.height - b.baseline);
            }
            baselines[i] + below
        })
        .collect()
}

/// `runs` cut from the end until it and an ellipsis fit in `room`, and its width.
fn with_ellipsis(
    runs: &[naiad_core::text::Run],
    room: f64,
    ctx: &Ctx<'_>,
) -> (Vec<naiad_core::text::Run>, f64) {
    let mut out = runs.to_vec();
    let mut width: f64 = out.iter().map(|r| r.width).sum();
    loop {
        let Some(last) = out.pop() else {
            let style = naiad_core::text::Style::NONE;
            let dots = ctx.measurer.width(ELLIPSIS, ctx.font, style);
            return (
                vec![naiad_core::text::Run {
                    inline: None,
                    text: ELLIPSIS.into(),
                    style,
                    width: dots,
                    attrs: Default::default(),
                }],
                dots,
            );
        };
        let rest = width - last.width;
        let dots = ctx.measurer.width(ELLIPSIS, ctx.font, last.style);
        if !last.is_box() && rest + dots <= room {
            // The longest head of this run that fits with the ellipsis (whole code points).
            let chars: Vec<char> = last.text.chars().collect();
            let text_of = |k: usize| {
                let head: String = chars[..k].iter().collect();
                format!("{}{ELLIPSIS}", head.trim_end_matches(is_js_space))
            };
            let width_of = |k: usize| ctx.measurer.width(&text_of(k), ctx.font, last.style);
            let (mut lo, mut hi) = (0usize, chars.len());
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                if rest + width_of(mid) <= room {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            let text = text_of(lo);
            let w = width_of(lo);
            out.push(naiad_core::text::Run {
                text,
                width: w,
                ..last
            });
            return (out, rest + w);
        }
        width = rest;
    }
}

fn is_js_space(c: char) -> bool {
    naiad_core::parser_kit::is_space(c as u32)
}

/// Writes the architecture diagram as an SVG document, and the render's warnings (codes and
/// messages) in upstream's order.
pub fn render_architecture(
    model: &ArchitectureModel,
    layout: &ArchitectureLayout,
    theme: &Theme,
    measurer: &dyn Measurer,
    use_max_width: bool,
    id: &str,
) -> (String, Vec<Diagnostic>) {
    let sizes = &layout.sizes;
    let paint = Paints::read(theme, sizes.group_dash);
    let ctx = Ctx {
        font: &layout.font,
        measurer,
        sizes,
        inline: theme.inline(),
        theme,
    };
    let nodes: HashMap<&str, &LayoutModelNode> = layout
        .laid
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n))
        .collect();
    let routes: HashMap<&str, &LayoutModelEdge> = layout
        .laid
        .edges
        .iter()
        .map(|e| (e.id.as_str(), e))
        .collect();
    let junctions: std::collections::HashSet<&str> =
        model.junctions.iter().map(|j| j.id.as_str()).collect();
    let end_of = |id: &str| {
        nodes.get(id).map(|node| End {
            node,
            junction: junctions.contains(id),
        })
    };
    let edges: Vec<EdgeScene> = layout
        .edges
        .iter()
        .map(|v| {
            let edge = &model.edges[v.index];
            match routes.get(v.id.as_str()) {
                Some(route) if route.points.len() >= 2 => {
                    let source = end_of(&edge.lhs_id);
                    let target = end_of(&edge.rhs_id);
                    edge_scene(
                        &ctx,
                        edge,
                        route,
                        source.as_ref(),
                        target.as_ref(),
                        v.label.as_ref(),
                    )
                }
                _ => EdgeScene {
                    ast: edge.ast_id.clone(),
                    points: Vec::new(),
                    heads: Vec::new(),
                    shrunk: false,
                    label: None,
                },
            }
        })
        .collect();
    // The layout's box, grown to hold every edge label and arrowhead.
    let (mut x0, mut y0, mut x1, mut y1) = (0.0, 0.0, layout.laid.width, layout.laid.height);
    let mut take = |x: f64, y: f64| {
        x0 = jsnum::min(x0, x);
        y0 = jsnum::min(y0, y);
        x1 = jsnum::max(x1, x);
        y1 = jsnum::max(y1, y);
    };
    for e in &edges {
        for head in &e.heads {
            for &[x, y] in head.as_chunks::<2>().0 {
                take(x, y);
            }
        }
        if let Some(l) = &e.label {
            take(l.extent.0, l.extent.1);
            take(l.extent.2, l.extent.3);
        }
    }
    let (x0, y0, x1, y1) = (x0.floor(), y0.floor(), x1.ceil(), y1.ceil());
    let width = jsnum::max(1.0, x1 - x0);
    let height = jsnum::max(1.0, y1 - y0);
    let font = theme.font();
    let font_size = theme.length("fontSize");
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-architecture",
            roledescription: "architecture",
            view_box: [x0, y0, width, height],
            use_max_width,
            id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
            theme,
            font_family: &font,
            font_size: Some(&font_size),
        },
    );
    let mut unresolved: Vec<String> = Vec::new();
    draw_edges(&mut w, &paint, &edges);
    draw_nodes(&mut w, model, layout, &ctx, &paint, &nodes, &mut unresolved);
    draw_groups(&mut w, model, layout, &paint, ctx.inline, &mut unresolved);
    w.close();
    if !unresolved.is_empty() {
        let mut names: Vec<String> = Vec::new();
        for u in unresolved {
            if !names.contains(&u) {
                names.push(u);
            }
        }
        // Through the inline spans: it is the render's icon warning.
        ctx.inline.warn(Diagnostic::warning(
            ICON_NOT_RENDERED,
            format!(
                "Icons not rendered: {}. Architecture draws database, server, disk, internet, cloud, blank and unknown itself; any other icon needs an icons extension with its pack (logos:aws or logos-aws). Each is drawn as a \"?\" square.",
                list_names(&names)
            ),
            Range::default(),
        ));
    }
    let mut warnings = ctx.inline.take();
    let missing: Vec<String> = edges
        .iter()
        .filter(|e| e.points.len() < 2)
        .map(|e| e.ast.clone())
        .collect();
    if !missing.is_empty() {
        warnings.push(Diagnostic::warning(
            ARCHITECTURE_EDGE_NOT_DRAWN,
            format!(
                "The layout engine routed no line for {}; {} left out of the drawing.",
                list_names(&missing),
                if missing.len() == 1 {
                    "it is"
                } else {
                    "they are"
                }
            ),
            Range::default(),
        ));
    }
    let shrunk = edges.iter().filter(|e| e.shrunk).count();
    if shrunk > 0 {
        warnings.push(Diagnostic::warning(
            ARCHITECTURE_ARROW_SHRUNK,
            format!(
                "The arrowheads of {shrunk} edge{} were shrunk to fit their line: at architecture.iconSize {} they are longer than the line's end.",
                if shrunk == 1 { "" } else { "s" },
                jsnum::to_string(sizes.icon_size)
            ),
            Range::default(),
        ));
    }
    (w.finish(), warnings)
}

/// A label in v12's `architecture-service-label` group, `data-id` its owner's AST id.
fn draw_label(
    w: &mut SvgWriter,
    paint: &Paints,
    owner: &str,
    label: &LabelBox,
    x: f64,
    y: f64,
    turn: Option<(f64, P)>,
) {
    let transform = turn
        .filter(|(angle, _)| *angle != 0.0)
        .map(|(angle, about)| rotate(angle, Some((about.x, about.y))));
    w.open(
        "g",
        &[
            ("class", s("architecture-service-label")),
            ("data-id", s(owner)),
            ("transform", transform.map(Value::Str)),
        ],
    );
    w.label(label, x, y, &[("fill", s(&paint.text))]);
    w.close();
}

/// `g.architecture-edges`: per edge a `g` with its `path.edge`, `polygon.arrow` heads and label.
fn draw_edges(w: &mut SvgWriter, paint: &Paints, edges: &[EdgeScene]) {
    w.open("g", &[("class", s("architecture-edges"))]);
    for e in edges {
        w.open("g", &[]);
        if e.points.len() < 2 {
            // Not routed: its element stays, with no line.
            w.leaf(
                "path",
                &[
                    ("class", s("edge")),
                    ("data-id", s(&e.ast)),
                    ("data-ast", s(&e.ast)),
                ],
            );
            w.close();
            continue;
        }
        let mut d = PathBuilder::new();
        for (k, p) in e.points.iter().enumerate() {
            d = if k == 0 {
                d.move_to(p.x, p.y)
            } else {
                d.line_to(p.x, p.y)
            };
        }
        // Plain in every look, and where line hops find it.
        w.plain_edge(&[
            ("class", s("edge")),
            ("data-id", s(&e.ast)),
            ("data-ast", s(&e.ast)),
            ("d", s(&d.done())),
            ("fill", s("none")),
            ("stroke", s(&paint.edge)),
            ("stroke-width", s(&paint.edge_width)),
        ]);
        for head in &e.heads {
            w.leaf(
                "polygon",
                &[
                    ("class", s("arrow")),
                    ("data-id", s(&e.ast)),
                    ("points", Some(Value::Points(head.clone()))),
                    ("fill", s(&paint.arrow)),
                ],
            );
        }
        if let Some(l) = &e.label {
            draw_label(
                w,
                paint,
                &e.ast,
                &l.label,
                l.at.x,
                l.at.y,
                Some((l.angle, l.about)),
            );
        }
        w.close();
    }
    w.close();
}

/// `g.architecture-services`: every service in model order, then every junction.
fn draw_nodes(
    w: &mut SvgWriter,
    model: &ArchitectureModel,
    layout: &ArchitectureLayout,
    ctx: &Ctx<'_>,
    paint: &Paints,
    nodes: &HashMap<&str, &LayoutModelNode>,
    unresolved: &mut Vec<String>,
) {
    w.open("g", &[("class", s("architecture-services"))]);
    for v in layout.nodes.iter().filter(|v| v.kind == NodeKind::Service) {
        draw_service(w, model, ctx, paint, nodes, v, unresolved);
    }
    for v in layout.nodes.iter().filter(|v| v.kind == NodeKind::Junction) {
        let Some(b) = nodes.get(v.id.as_str()) else {
            continue;
        };
        let junction = &model.junctions[v.index];
        let size = ctx.sizes.icon_size;
        w.open(
            "g",
            &[
                ("class", s("architecture-junction")),
                ("data-id", s(&junction.ast_id)),
                ("data-ast", s(&junction.ast_id)),
                (
                    "transform",
                    s(&translate(b.x - size / 2.0, b.y - size / 2.0)),
                ),
            ],
        );
        w.leaf(
            "rect",
            &[
                ("width", n(size)),
                ("height", n(size)),
                ("fill-opacity", n(0.0)),
            ],
        );
        w.close();
    }
    w.close();
}

/// One service, translated to its icon's corner: its label under the icon, then its icon, its
/// text icon, or v12's dashed outline when it has neither.
fn draw_service(
    w: &mut SvgWriter,
    model: &ArchitectureModel,
    ctx: &Ctx<'_>,
    paint: &Paints,
    nodes: &HashMap<&str, &LayoutModelNode>,
    v: &NodeView,
    unresolved: &mut Vec<String>,
) {
    let Some(b) = nodes.get(v.id.as_str()) else {
        return;
    };
    let service = &model.services[v.index];
    let sizes = ctx.sizes;
    let size = sizes.icon_size;
    w.open(
        "g",
        &[
            ("class", s("architecture-service")),
            ("data-id", s(&service.ast_id)),
            ("data-ast", s(&service.ast_id)),
            (
                "transform",
                s(&translate(b.x - size / 2.0, b.y - b.height / 2.0)),
            ),
        ],
    );
    if let Some(label) = &v.label {
        draw_label(
            w,
            paint,
            &service.ast_id,
            label,
            sizes.label_at.0,
            sizes.label_at.1 + label.height / 2.0,
            None,
        );
    }
    let corner = P { x: 0.0, y: 0.0 };
    if let Some(icon) = &service.icon {
        if draw_icon(w, ctx.inline, icon, size, corner) {
            unresolved.push(icon.clone());
        }
    } else if let Some(text) = service.icon_text.as_deref().filter(|t| !t.is_empty()) {
        let fitted = fit_text_icon(text, service.icon_text_markdown, ctx);
        draw_art(w, "blank", size, corner);
        if let Some(label) = fitted {
            w.label(
                &label,
                corner.x + size / 2.0,
                corner.y + size / 2.0,
                &[("class", s("node-icon-text")), ("fill", s(WHITE))],
            );
        }
    } else {
        let r = sizes.service_corner;
        let d = PathBuilder::new()
            .move_to(0.0, size)
            .line_to(0.0, r)
            .quad_to(0.0, 0.0, r, 0.0)
            .line_to(size - r, 0.0)
            .quad_to(size, 0.0, size, r)
            .line_to(size, size)
            .close()
            .done();
        w.leaf(
            "path",
            &[
                ("class", s("node-bkg")),
                ("d", s(&d)),
                ("fill", s("none")),
                ("stroke", s(&paint.border)),
                ("stroke-width", s(&paint.border_width)),
                ("stroke-dasharray", s(&paint.dash)),
            ],
        );
    }
    w.close();
}

/// `g.architecture-groups`, after everything else: per group its dashed `rect.node-bkg`, then
/// its title band: the icon, then the label, start-anchored.
fn draw_groups(
    w: &mut SvgWriter,
    model: &ArchitectureModel,
    layout: &ArchitectureLayout,
    paint: &Paints,
    inline: &Inline,
    unresolved: &mut Vec<String>,
) {
    let sizes = &layout.sizes;
    let boxes: HashMap<&str, _> = layout
        .laid
        .groups
        .iter()
        .map(|g| (g.id.as_str(), g))
        .collect();
    w.open("g", &[("class", s("architecture-groups"))]);
    for v in &layout.groups {
        let Some(b) = boxes.get(v.id.as_str()) else {
            continue;
        };
        let group = &model.groups[v.index];
        w.open(
            "g",
            &[
                ("class", s("architecture-group")),
                ("data-id", s(&group.ast_id)),
                ("data-ast", s(&group.ast_id)),
            ],
        );
        let attrs: Vec<Attr> = vec![
            ("class", s("node-bkg")),
            ("x", n(b.x - b.width / 2.0)),
            ("y", n(b.y - b.height / 2.0)),
            ("width", n(b.width)),
            ("height", n(b.height)),
            ("fill", s("none")),
            ("stroke", s(&paint.border)),
            ("stroke-width", s(&paint.border_width)),
            ("stroke-dasharray", s(&paint.dash)),
        ];
        w.leaf("rect", &attrs);
        if let Some(title) = &v.title {
            let left = b.title.x - title.width / 2.0;
            let middle = b.title.y;
            let icon = if group.icon.is_some() {
                sizes.group_icon
            } else {
                0.0
            };
            if let Some(name) = &group.icon {
                let at = P {
                    x: left,
                    y: middle - icon / 2.0,
                };
                if draw_icon(w, inline, name, icon, at) {
                    unresolved.push(name.clone());
                }
            }
            if let Some(label) = &v.label {
                let x = left + icon + sizes.group_label_gap;
                let mut start = label.clone();
                start.left = true;
                draw_label(
                    w,
                    paint,
                    &group.ast_id,
                    &start,
                    x + label.width / 2.0,
                    middle,
                    None,
                );
            }
        }
        w.close();
    }
    w.close();
}
