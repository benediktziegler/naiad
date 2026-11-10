// Ported from mermaid 12.3.0, `src/rendering-util/layout-algorithms/common/index.ts`
// (`paintLayoutData`, `paintLayoutNode`, `paintLayoutEdge`), `createGraph.ts`
// (`createLayoutElementGroups`), `src/rendering-util/rendering-elements/nodes.ts`
// (`insertNode`'s link, `positionNode`), `clusters.js` (`rect`, `insertCluster`),
// `clusters/swimlane.js` (`swimlane`, `pool`), `src/diagrams/common/colorThemeGate.ts`
// (`stampColorSlot`), `src/diagrams/flowchart/flowRenderer-v3-unified.ts` (`draw`: the title
// and the view box), `src/utils.ts` (`insertTitle`) and `setupViewPortForSVG.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Paints a laid-out swimlane diagram as v12 does: the lanes and groups, the nodes moved to
//! their places, the edges docked onto their ends with line hops where they cross, the title,
//! and the view box around it all.

use std::collections::HashMap;

use naiad_core::text::Measurer;
use naiad_core::{Diagnostic, Range};
use naiad_marked::Marked;

use crate::config::{LineHops, SwimlaneConfig};
use crate::edges::{self, EdgeIn, End, MarkerRef};
use crate::label;
use crate::layout::{LNode, Layout, P};
use crate::line_jump::{self, EdgeGeom};
use crate::measure::Drawn;
use crate::model::{LabelType, NodeData, SwimlaneModel};
use crate::scene::{El, Kind, Text, path_length};
use crate::shapes::intersect::Bounds;
use crate::shapes::{self, Intersect, N};
use crate::steps;

/// A painted diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct Painted {
    /// `g.root`: `g.clusters`, `g.edgePaths`, `g.edgeLabels` and `g.nodes`.
    pub root: El,
    /// The title, outside the root (v12 does not count it in the view box).
    pub title: Option<El>,
    /// The view box.
    pub view_box: (f64, f64, f64, f64),
    /// The drawn edges, by index into the layout's edges (`None` for layout-only edges).
    pub edges: Vec<Option<edges::Drawn>>,
    /// The markers the edges refer to, in order of first use.
    pub markers: Vec<MarkerRef>,
}

fn error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("SWIMLANE_LAYOUT", message, Range::default())
}

/// What a group's painter reads from it.
struct Group<'a> {
    id: &'a str,
    node: &'a LNode,
    data: &'a NodeData,
    look: &'a str,
    direction: &'a str,
}

/// The DOM id `render` gives a node of the parse data: `<diagram id>-<domId || id>`.
fn dom_id(id: &str, d: &NodeData) -> String {
    let own = d
        .dom_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or(&d.id);
    format!("{id}-{own}")
}

/// `createText(label, { width })` measured as the generator measures HTML labels: the label's
/// `<foreignObject>` element and its size.
fn text_el(
    text: &str,
    markdown: bool,
    width: f64,
    marked: &mut Marked,
    family: &str,
    measurer: &dyn Measurer,
) -> (El, f64, f64) {
    let html = label::create_text(text, markdown, marked);
    let lb = label::layout(&html, 16.0, width, 0.0, family, measurer);
    let (w, h) = (lb.width, lb.height);
    (
        El::new(Kind::Text(Box::new(Text { html, label: lb })), ""),
        w,
        h,
    )
}

/// The colour slot attribute (`stampColorSlot`; the renderer takes it modulo the palette).
fn stamp(el: &mut El, color_index: Option<f64>) {
    if let Some(c) = color_index.filter(|c| c.is_finite() && *c >= 0.0) {
        el.set("data-color-id", format!("color-{}", c as u64));
    }
}

/// `swimlane` (and `pool`): a lane's title band and body. Returns the group and the lane's
/// painted width.
fn lane(
    g: &Group<'_>,
    pool: bool,
    marked: &mut Marked,
    family: &str,
    measurer: &dyn Measurer,
) -> (El, f64) {
    let n = g.node;
    let (group_class, label_class, title_class, body_class) = if pool {
        (
            "pool swimlane",
            "pool-label swimlane-label",
            "pool-title swimlane-title",
            "pool-body swimlane-body",
        )
    } else {
        (
            "swimlane",
            "swimlane-label",
            "swimlane-title",
            "swimlane-body",
        )
    };
    let node = N::of(g.data);
    let (label_styles, node_styles) = shapes::styles(&node);
    let mut el = El::g(format!("cluster {group_class} {}", g.data.css_classes))
        .attr(
            "id",
            if n.data.is_some() {
                dom_id(g.id, g.data)
            } else {
                n.id.clone()
            },
        )
        .attr("data-id", n.id.clone())
        .attr("data-et", "cluster")
        .attr("data-look", g.look);
    stamp(&mut el, n.color_index);
    let node_width = n.width.unwrap_or(f64::NAN);
    let (text, bw, bh) = text_el(&g.data.label, true, node_width, marked, family, measurer);
    let mut label = El::g(format!("cluster-label {label_class}"));
    if !label_styles.is_empty() {
        label.set("span-style", label_styles);
    }
    label.children.push(text);
    let padding = n.padding.unwrap_or(0.0);
    // `node.width <= bbox.width + padding` (false for an undefined width).
    let width = if node_width <= bw + padding {
        bw + padding
    } else {
        node_width
    };
    let height = n.height.unwrap_or(f64::NAN);
    let (x, y) = (n.x.unwrap_or(f64::NAN), n.y.unwrap_or(f64::NAN));
    let lane_top = y - height / 2.0;
    let lane_bottom = y + height / 2.0;
    let lane_left = x - width / 2.0;
    let content_top = n.swimlane_content_top.unwrap_or(lane_top + height / 3.0);
    let lr = g.direction == "LR";
    let title_pad = if lr { 4.0 } else { 0.0 };
    let desired = bh + 2.0 * title_pad;
    let rect = |x: f64, y: f64, w: f64, h: f64, class: &str| {
        shapes::rect(x, y, w, h, class).attr("style", node_styles.clone())
    };
    let (title, body) = if lr {
        let title_w = desired.max(bh + 2.0 * title_pad);
        let body_x = lane_left + title_w;
        let body_w = (width - title_w).max(0.0);
        label.at = Some((lane_left + title_w / 2.0, y));
        label.set("rotate", format!("{},{}", -bw / 2.0, -bh / 2.0));
        (
            rect(lane_left, lane_top, title_w, height, title_class),
            rect(body_x, lane_top, body_w, height, body_class),
        )
    } else {
        let title_h = desired.min((content_top - lane_top).max(0.0));
        let body_y = lane_top + title_h;
        let content_h = (lane_bottom - body_y).max(0.0);
        label.at = Some((x - bw / 2.0, lane_top + (title_h - bh) / 2.0));
        (
            rect(lane_left, lane_top, width, title_h, title_class),
            rect(lane_left, body_y, width, content_h, body_class),
        )
    };
    // Inserted as first children: the body ends up first.
    el.children.push(body);
    el.children.push(title);
    el.children.push(label);
    (el, width)
}

/// `rect` (`clusters.js`): a group inside a lane. Returns the group and its painted size.
fn rect_cluster(
    g: &Group<'_>,
    marked: &mut Marked,
    family: &str,
    measurer: &dyn Measurer,
) -> (El, f64, f64) {
    let n = g.node;
    let node = N::of(g.data);
    let (label_styles, node_styles) = shapes::styles(&node);
    let mut el = El::g(format!("cluster {}", g.data.css_classes)).attr("data-look", g.look);
    if n.data.is_some() {
        el.set("id", dom_id(g.id, g.data));
    }
    stamp(&mut el, n.color_index);
    let node_width = n.width.unwrap_or(f64::NAN);
    let markdown = g.data.label_type == LabelType::Markdown;
    let wrap = if markdown { node_width } else { f64::INFINITY };
    let (text, bw, bh) = text_el(&g.data.label, markdown, wrap, marked, family, measurer);
    let _ = bh;
    let mut label = El::g("cluster-label ");
    if !label_styles.is_empty() {
        label.set("span-style", label_styles);
    }
    label.children.push(text);
    let padding = n.padding.unwrap_or(f64::NAN);
    let width = if node_width <= bw + padding {
        bw + padding
    } else {
        node_width
    };
    let height = n.height.unwrap_or(f64::NAN);
    let (x, y) = (n.x.unwrap_or(f64::NAN), n.y.unwrap_or(f64::NAN));
    let r = shapes::rect(x - width / 2.0, y - height / 2.0, width, height, "")
        .attr("style", node_styles);
    let (_, _, rw, rh) = r.bbox_size();
    label.at = Some((x - bw / 2.0, y - height / 2.0));
    el.children.push(r);
    el.children.push(label);
    (el, rw, rh)
}

/// The `{x, y, width, height}` of a node.
fn bounds(n: &LNode) -> Bounds {
    Bounds {
        x: n.x.unwrap_or(f64::NAN),
        y: n.y.unwrap_or(f64::NAN),
        width: n.width.unwrap_or(f64::NAN),
        height: n.height.unwrap_or(f64::NAN),
    }
}

/// Paints a laid-out diagram whose nodes `measure` drew (`drawn`, by node index).
///
/// # Errors
///
/// `SWIMLANE_LAYOUT` where v12 fails to draw: an edge the router left without a route.
#[allow(clippy::too_many_arguments)]
pub fn paint(
    layout: &mut Layout,
    mut drawn: Vec<Option<Drawn>>,
    model: &SwimlaneModel,
    config: &SwimlaneConfig,
    measurer: &dyn Measurer,
    family: &str,
    id: &str,
) -> Result<Painted, Diagnostic> {
    let look = config.look.as_str();
    let mut marked = Marked::default();
    let default_data = NodeData::default();
    let mut clusters = El::g("clusters");
    let mut nodes = El::g("nodes");
    // `node.intersect` after painting: groups get a box once their painter sized them.
    let mut intersects: Vec<Option<Intersect>> = drawn
        .iter()
        .map(|d| d.as_ref().and_then(|d| d.intersect.clone()))
        .collect();
    // The loop borrows `layout.nodes[i]` mutably part way through, so it walks indices.
    #[allow(clippy::needless_range_loop)]
    for i in 0..layout.nodes.len() {
        let n = &layout.nodes[i];
        if n.is_group {
            let data = n
                .data
                .and_then(|d| model.data.nodes.get(d))
                .unwrap_or(&default_data);
            let g = Group {
                id,
                node: n,
                data,
                look,
                direction: &layout.direction,
            };
            let (el, w, h) = match n.shape.as_str() {
                "swimlane" | "pool" => {
                    let (el, w) = lane(&g, n.shape == "pool", &mut marked, family, measurer);
                    (el, w, n.height.unwrap_or(f64::NAN))
                }
                _ => rect_cluster(&g, &mut marked, family, measurer),
            };
            clusters.children.push(el);
            let n = &mut layout.nodes[i];
            n.width = Some(w);
            n.height = Some(h);
            intersects[i] = Some(Intersect::Rect);
            continue;
        }
        let Some(d) = drawn.get_mut(i).and_then(Option::take) else {
            continue;
        };
        let mut el = d.el;
        let data = n.data.and_then(|d| model.data.nodes.get(d));
        if let Some(d) = data {
            el.set("id", dom_id(id, d));
        }
        el.set("data-look", look);
        if let Some(t) = data.and_then(|d| d.tooltip.as_ref()) {
            el.set("title", t.clone());
        }
        let at = Some((n.x.unwrap_or(f64::NAN), n.y.unwrap_or(f64::NAN)));
        if let Some(link) = data.and_then(|d| d.link.as_ref()) {
            // `insertNode`: the shape inside an `<a>`.
            let mut a = El::g("").attr("href", link.clone());
            if let Some(t) = data.and_then(|d| d.link_target.as_ref()) {
                a.set("target", t.clone());
            }
            a.at = at;
            a.set("data-look", look);
            a.children.push(el);
            nodes.children.push(a);
        } else {
            el.at = at;
            nodes.children.push(el);
        }
    }
    // Edges.
    let index = layout.index();
    let end = |id: &str| -> Option<End<'_>> {
        let &i = index.get(id)?;
        Some(End {
            bounds: bounds(&layout.nodes[i]),
            intersect: intersects[i].as_ref()?,
        })
    };
    let mut edge_paths = El::g("edges edgePaths");
    let mut painted: Vec<Option<edges::Drawn>> = Vec::with_capacity(layout.edges.len());
    for e in &layout.edges {
        if e.is_layout_only {
            painted.push(None);
            continue;
        }
        let Some(points) = e.points.as_deref() else {
            return Err(error(format!(
                "edge '{}' has no route (Mermaid 12 fails to draw it)",
                e.id
            )));
        };
        let input = EdgeIn {
            points,
            curve: e.curve.as_deref(),
            default_curve: &config.curve,
            arrow_start: &e.arrow_type_start,
            arrow_end: &e.arrow_type_end,
            data: e.data.and_then(|d| model.data.edges.get(d)),
            look,
        };
        let d = edges::draw(&input, end(&e.start), end(&e.end), id, &path_length);
        painted.push(Some(d));
    }
    // Line hops (`applySwimlaneLineJumps`).
    if let Some(style) = match config.line_hops {
        LineHops::Off => None,
        LineHops::Arc => Some(line_jump::Style::Arc),
        LineHops::Gap => Some(line_jump::Style::Gap),
    } {
        // The first path of each id (`pathByDataId`).
        let mut first: HashMap<&str, usize> = HashMap::new();
        for (k, e) in layout.edges.iter().enumerate() {
            if painted[k].is_some() {
                first.entry(e.id.as_str()).or_insert(k);
            }
        }
        let mut owners = Vec::new();
        let mut geoms = Vec::new();
        for e in &layout.edges {
            if e.is_layout_only || e.points.as_ref().is_none_or(|p| p.len() < 2) {
                continue;
            }
            let Some(&k) = first.get(e.id.as_str()) else {
                continue;
            };
            let Some(p) = painted[k].as_ref() else {
                continue;
            };
            let valid = p.points.iter().all(|p| p.x.is_finite() && p.y.is_finite());
            let points: &[P] = if valid && p.points.len() >= 2 {
                &p.points
            } else {
                e.points.as_deref().unwrap_or(&[])
            };
            owners.push(k);
            geoms.push(EdgeGeom {
                points,
                curve: e.curve.as_deref().unwrap_or("rounded"),
                arrow_start: &e.arrow_type_start,
                arrow_end: &e.arrow_type_end,
            });
        }
        let rewrites = line_jump::apply(&geoms, style);
        drop(geoms);
        for (g, d) in rewrites {
            let Some(p) = painted[owners[g]].as_mut() else {
                continue;
            };
            if let Some((s, t)) = kept_dashes(&p.style) {
                let on = (path_length(&d) - s - t).max(0.0);
                let num = naiad_core::jsnum::to_string;
                let dashes = format!("0 {} {} {}", num(s), num(on), num(t));
                p.style = rewrite_dasharray(&p.style, &dashes);
            }
            p.d = d;
        }
    }
    let mut markers: Vec<MarkerRef> = Vec::new();
    for (k, p) in painted.iter().enumerate() {
        let Some(p) = p else { continue };
        let e = &layout.edges[k];
        let mut el = El::new(Kind::Path(p.d.clone()), p.class.clone())
            .attr("id", format!("{id}-{}", e.id))
            .attr("style", p.style.clone())
            .attr("data-edge", "true")
            .attr("data-et", "edge")
            .attr("data-id", e.id.clone())
            .attr("data-look", look);
        for (m, attr) in p.markers.iter().zip(["marker-start", "marker-end"]) {
            if let Some(m) = m {
                el.set(attr, format!("url(#{})", m.id));
                if !markers.iter().any(|x| x.id == m.id) {
                    markers.push(m.clone());
                }
            }
        }
        edge_paths.children.push(el);
        if let Some(step) = &p.step {
            edge_paths.children.extend(steps::marks(
                step,
                &p.original_d,
                id,
                &e.id,
                p.stroke.as_deref(),
            ));
        }
    }
    let mut root = El::g("root");
    root.children = vec![clusters, edge_paths, El::g("edgeLabels"), nodes];
    // `placeQueuedStepBadges`.
    if painted
        .iter()
        .flatten()
        .any(|p| p.step.is_some_and(|s| s.badge))
    {
        let arrows: Vec<(&[P], bool, bool)> = painted
            .iter()
            .flatten()
            .map(|p| {
                (
                    p.points.as_slice(),
                    p.markers[0].is_some(),
                    p.markers[1].is_some(),
                )
            })
            .collect();
        let mut obstacles = steps::obstacles(&root, &arrows);
        let mut layer = El::g("edge-step-badges");
        for p in painted.iter().flatten() {
            if let Some(step) = &p.step
                && let Some(b) = steps::badge(step, &p.line, &mut obstacles, p.stroke.as_deref())
            {
                layer.children.push(b);
            }
        }
        if !layer.children.is_empty() {
            root.children.push(layer);
        }
    }
    let (bx, by, bw, bh) = root.bbox_size();
    let title = (!model.title.is_empty()).then(|| {
        let mut t = El::new(
            Kind::Unmeasured {
                tag: "text",
                text: model.title.clone(),
            },
            "flowchartTitleText",
        );
        t.set("x", naiad_core::jsnum::to_string(bx + bw / 2.0));
        t.set("y", naiad_core::jsnum::to_string(-config.title_top_margin));
        t
    });
    let pad = config.diagram_padding;
    let view_box = (bx - pad, by - pad, bw + pad * 2.0, bh + pad * 2.0);
    Ok(Painted {
        root,
        title,
        view_box,
        edges: painted,
        markers,
    })
}

/// `/stroke-dasharray\s*:\s*0\s+([\d.]+)\s+[\d.]+\s+([\d.]+)/.exec(style)`: the dashes a
/// style keeps over its ends, read with `parseFloat`.
fn kept_dashes(style: &str) -> Option<(f64, f64)> {
    let b = style.as_bytes();
    let ws = |i: &mut usize| {
        let s = *i;
        while *i < b.len() && b[*i].is_ascii_whitespace() {
            *i += 1;
        }
        *i > s
    };
    let num = |i: &mut usize| {
        let s = *i;
        while *i < b.len() && (b[*i].is_ascii_digit() || b[*i] == b'.') {
            *i += 1;
        }
        (*i > s).then(|| &style[s..*i])
    };
    let float = |t: &str| {
        // `parseFloat`: the longest prefix that reads as a number.
        let mut end = 0;
        let mut dot = false;
        for (k, c) in t.char_indices() {
            if c == '.' && !dot {
                dot = true;
            } else if !c.is_ascii_digit() {
                break;
            }
            end = k + 1;
        }
        t[..end].parse::<f64>().unwrap_or(f64::NAN)
    };
    let mut from = 0;
    while let Some(k) = style[from..].find("stroke-dasharray") {
        let start = from + k;
        from = start + 1;
        let mut i = start + "stroke-dasharray".len();
        ws(&mut i);
        if b.get(i) != Some(&b':') {
            continue;
        }
        i += 1;
        ws(&mut i);
        if b.get(i) != Some(&b'0') {
            continue;
        }
        i += 1;
        // Backtracking is not needed: `[\d.]+` and `\s+` cannot overlap.
        if !ws(&mut i) {
            continue;
        }
        let Some(s) = num(&mut i) else { continue };
        if !ws(&mut i) || num(&mut i).is_none() || !ws(&mut i) {
            continue;
        }
        let Some(e) = num(&mut i) else { continue };
        return Some((float(s), float(e)));
    }
    None
}

/// The style with its `stroke-dasharray` replaced, as `applyLineJumpsToSvg` rewrites it.
fn rewrite_dasharray(style: &str, dashes: &str) -> String {
    // `style.replace(/stroke-dasharray\s*:[^;]*;?/g, …)`.
    let mut out = String::new();
    let mut rest = style;
    while let Some(i) = rest.find("stroke-dasharray") {
        let after = &rest[i + "stroke-dasharray".len()..];
        let trimmed = after.trim_start();
        if let Some(value) = trimmed.strip_prefix(':') {
            out.push_str(&rest[..i]);
            let end = value.find(';').map_or(value.len(), |k| k + 1);
            out.push_str(&format!("stroke-dasharray: {dashes};"));
            rest = &value[end..];
        } else {
            out.push_str(&rest[..i + "stroke-dasharray".len()]);
            rest = after;
        }
    }
    out.push_str(rest);
    // `.replace(/;\s*;+/g, ';')`.
    let b = out.as_bytes();
    let mut s = String::with_capacity(out.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b';' {
            let mut j = i + 1;
            while j < b.len() && (b[j] as char).is_whitespace() {
                j += 1;
            }
            if j < b.len() && b[j] == b';' {
                while j < b.len() && b[j] == b';' {
                    j += 1;
                }
                s.push(';');
                i = j;
                continue;
            }
        }
        let ch = out[i..].chars().next().unwrap_or(' ');
        s.push(ch);
        i += ch.len_utf8();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_the_dash_array() {
        assert_eq!(
            rewrite_dasharray(
                "stroke-dasharray: 0 0 10 4; stroke-dashoffset: 0;;",
                "0 0 20 4"
            ),
            "stroke-dasharray: 0 0 20 4; stroke-dashoffset: 0;"
        );
    }
}
