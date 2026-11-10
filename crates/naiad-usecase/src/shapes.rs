// Ported from mermaid 12.3.0, the shapes use case diagrams draw with:
// `src/rendering-util/rendering-elements/shapes/usecaseActor.ts`, `usecaseActorAwesome.ts`,
// `usecaseActorHollow.ts`, `usecaseActorIcon.ts`, `usecaseEllipse.ts`, `usecaseBusiness.ts`,
// `usecaseJsonTable.ts`, `note.ts`, `squareRect.ts` (`drawRect`), `labelRect.ts`, and the
// `usecaseSystemBoundary` cluster of `src/rendering-util/rendering-elements/clusters.js`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The nodes and boundaries, drawn as v12 draws them, with how edges meet them.

use naiad_core::text::Measurer;
use naiad_marked::Marked;

use crate::label;
use crate::model::{LabelType, NodeData};
use crate::scene::{El, Kind, Text};

/// How an edge meets a node's outline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Isect {
    /// Its bounding box (`intersect.rect`).
    Rect,
    /// An ellipse of these radii (`intersect.ellipse`).
    Ellipse(f64, f64),
}

/// What labels are measured with.
pub struct Fonts<'a> {
    /// The font family the measurer reads.
    pub family: &'a str,
    /// The measurer.
    pub measurer: &'a dyn Measurer,
    /// `actorFontSize`.
    pub actor: f64,
    /// `usecaseFontSize`.
    pub usecase: f64,
    /// marked, for markdown labels.
    pub marked: &'a mut Marked,
}

/// Whether `word` is in `class` between word boundaries (JavaScript's `\b`).
fn has_word(class: &str, word: &str) -> bool {
    let is_word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let b = class.as_bytes();
    class.match_indices(word).any(|(i, _)| {
        let end = i + word.len();
        (i == 0 || !is_word(b[i - 1])) && (end == b.len() || !is_word(b[end]))
    })
}

impl Fonts<'_> {
    /// The size the style sheet gives a label inside a node with these classes.
    pub fn size_in(&self, class: &str) -> f64 {
        if has_word(class, "usecase-actor") {
            self.actor
        } else if has_word(class, "usecase-element") {
            self.usecase
        } else {
            16.0
        }
    }

    /// A label element (a `g` with the label's `<foreignObject>`), and its width and height.
    fn text(&self, html: String, size: f64, width: f64, min_width: f64) -> El {
        let label = label::layout(&html, size, width, min_width, self.family, self.measurer);
        El::new(Kind::Text(Box::new(Text { html, label })), "")
    }
}

/// `flowchart.wrappingWidth`'s default, the width labels fall back to.
const FLOWCHART_WRAPPING_WIDTH: f64 = 120.0;

/// JavaScript's `||` on a number: `fallback` for 0 and `NaN`.
pub fn or(v: f64, fallback: f64) -> f64 {
    if v == 0.0 || v.is_nan() { fallback } else { v }
}

/// A label group: `g.label` holding `text`, at `translate(-w/2, -h/2)` (`centerLabel`).
fn label_group(class: &str, text: El) -> (El, f64, f64) {
    let (w, h) = text_size(&text);
    let mut g = El::g(class);
    // `labelEl.insert("rect", ":first-child")`: a rect with no size.
    g.children.push(El::new(
        Kind::Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        "",
    ));
    g.children.push(text);
    g.at = Some((-w / 2.0, -h / 2.0));
    (g, w, h)
}

fn text_size(text: &El) -> (f64, f64) {
    match &text.kind {
        Kind::Text(t) => (t.label.width, t.label.height),
        _ => (0.0, 0.0),
    }
}

/// `labelHelper`: the node's label, its width and height.
fn helper(node: &NodeData, size: f64, fonts: &mut Fonts<'_>) -> (El, f64, f64) {
    let markdown = node.label_type == LabelType::Markdown;
    let html = label::helper_text(&node.label, markdown, fonts.marked);
    let min = if node.label.is_empty() {
        0.0
    } else {
        node.min_width.unwrap_or(0.0)
    };
    let text = fonts.text(
        html,
        size,
        or(node.wrapping_width, FLOWCHART_WRAPPING_WIDTH),
        min,
    );
    let (mut g, w, h) = label_group("label", text);
    let (_, label_styles) = styles(node);
    if !label_styles.is_empty() {
        g.set("style", label_styles);
    }
    (g, w, h)
}

/// `insertLabel` (markdown, `centerLabel`).
fn insert_label(text: &str, size: f64, width: f64, fonts: &mut Fonts<'_>) -> (El, f64, f64) {
    let html = label::helper_text(text, true, fonts.marked);
    let t = fonts.text(html, size, or(width, FLOWCHART_WRAPPING_WIDTH), 0.0);
    label_group("label", t)
}

fn rect(x: f64, y: f64, w: f64, h: f64, class: &str) -> El {
    El::new(Kind::Rect { x, y, w, h }, class)
}

fn path(d: &str, class: &str) -> El {
    El::new(Kind::Path(d.to_owned()), class)
}

/// The node's `g`, with the classes `getNodeClasses` gives it.
fn shape_g(node: &NodeData, extra: &str) -> El {
    El::g(format!("node {} {extra}", node.css_classes))
}

/// The `style` v12 writes on a node's shapes (`styles2String`'s `nodeStyles`) and on its
/// labels (`labelStyles`).
pub fn styles(node: &NodeData) -> (String, String) {
    let mut map: Vec<(String, String)> = Vec::new();
    for s in node.css_compiled_styles.iter().chain(&node.css_styles) {
        let mut parts = s.split(':');
        let key = parts.next().unwrap_or("").trim().to_owned();
        let value = parts.next().map(|v| v.trim().to_owned());
        let value = value.unwrap_or_else(|| "undefined".to_owned());
        if let Some(e) = map.iter_mut().find(|e| e.0 == key) {
            e.1 = value;
        } else {
            map.push((key, value));
        }
    }
    let label_keys = [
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
    let mut node_styles = Vec::new();
    let mut label_styles = Vec::new();
    for (k, v) in &map {
        let s = format!("{k}:{v} !important");
        if label_keys.contains(&k.as_str()) {
            label_styles.push(s);
        } else {
            node_styles.push(s);
        }
    }
    (node_styles.join(";"), label_styles.join(";"))
}

/// The value of `key` in a node's compiled styles (`compileStyles`'s `stylesMap`).
fn style_value<'a>(node: &'a NodeData, key: &str) -> Option<&'a str> {
    let mut out = None;
    for s in node.css_compiled_styles.iter().chain(&node.css_styles) {
        let mut parts = s.split(':');
        if parts.next().map(str::trim) == Some(key) {
            out = parts.next().map(str::trim);
        }
    }
    out
}

/// The `positionLabel`s: a label centred at `(cx, cy)`.
fn place(label: &mut El, w: f64, h: f64, cx: f64, cy: f64) {
    label.at = Some((cx - w / 2.0, cy - h / 2.0));
}

const STICK: &str = "M 0 -12 C 6.627 -12 12 -17.373 12 -24 C 12 -30.627 6.627 -36 0 -36 C -6.627 -36 -12 -30.627 -12 -24 C -12 -17.373 -6.627 -12 0 -12 Z M 0 -12 V 8 M -17 -5 H 17 M 0 8 L -15 28 M 0 8 L 15 28";
const AWESOME: &str = "M 0 -34 C 7.18 -34 13 -28.18 13 -21 C 13 -13.82 7.18 -8 0 -8 C -7.18 -8 -13 -13.82 -13 -21 C -13 -28.18 -7.18 -34 0 -34 Z M -24 25 C -24 7 -14 -3 0 -3 C 14 -3 24 7 24 25 C 24 28 21 30 18 30 H -18 C -21 30 -24 28 -24 25 Z";
const HOLLOW_BODY: &str =
    "M -22 -10 H 22 V 0 H 6 L 22 17 L 13 28 L 0 13 L -13 28 L -22 17 L -6 0 H -22 Z";

/// `businessMarkerPathForCircle`.
fn business_marker(center_y: f64, radius: f64) -> String {
    let ratio = 0.6;
    let angle = std::f64::consts::PI / 3.0;
    let center_offset = radius * ratio;
    let half_chord = radius * (1.0 - ratio * ratio).sqrt();
    let dx = angle.cos();
    let dy = -angle.sin();
    let cx = center_offset * -dy;
    let my = center_y + center_offset * dx;
    let (ddx, ddy) = (half_chord * dx, half_chord * dy);
    let n = naiad_core::jsnum::to_string;
    format!(
        "M {} {} L {} {}",
        n(cx - ddx),
        n(my - ddy),
        n(cx + ddx),
        n(my + ddy)
    )
}

/// A node drawn: its `g` (at the origin) and how edges meet it.
pub struct Drawn {
    /// The node's group.
    pub el: El,
    /// How edges meet it.
    pub isect: Isect,
}

/// The variant of an actor shape.
fn variant(shape: &str) -> &'static str {
    match shape {
        "usecaseActorHollow" => "hollow",
        "usecaseActorAwesome" => "awesome",
        "usecaseActorIcon" => "icon",
        _ => "normal",
    }
}

/// `renderUsecaseActor`.
fn actor(node: &NodeData, fonts: &mut Fonts<'_>) -> Drawn {
    let v = variant(node.shape);
    let mut g = shape_g(node, &format!("usecase-actor-variant usecase-actor-{v}"));
    let size = fonts.size_in(&g.class);
    let (mut label, lw, lh) = helper(node, size, fonts);
    label.class = "label actor-label usecase-actor-label".into();
    let (node_styles, _) = styles(node);
    let stereotype = node
        .stereotype
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|s| {
            let (mut l, w, h) = insert_label(&format!("«{s}»"), size, node.wrapping_width, fonts);
            l.class = "label usecase-stereotype".into();
            (l, w, h)
        });
    let class = match v {
        "hollow" => "usecase-actor-hollow",
        "awesome" => "usecase-actor-awesome",
        "icon" => "usecase-actor-icon",
        _ => "usecase-actor-shape usecase-actor-normal",
    };
    let mut glyph = El::g(format!("usecase-actor-glyph {class}"));
    if !node_styles.is_empty() {
        glyph.set("style", node_styles);
    }
    match v {
        "hollow" => {
            glyph.children.push(
                El::new(
                    Kind::Circle {
                        cx: 0.0,
                        cy: -23.0,
                        r: 9.0,
                    },
                    "usecase-actor-hollow-head",
                )
                .attr("fill", "none"),
            );
            glyph
                .children
                .push(path(HOLLOW_BODY, "usecase-actor-hollow-body").attr("fill", "none"));
        }
        "awesome" => glyph
            .children
            .push(path(AWESOME, "usecase-actor-awesome-silhouette")),
        "icon" => {
            glyph.children.push(
                rect(-26.0, -28.0, 52.0, 52.0, "usecase-actor-icon-frame")
                    .attr("rx", "4")
                    .attr("ry", "4"),
            );
            let mut symbol = El::g("usecase-actor-icon-symbol usecase-actor-icon-fallback")
                .attr("aria-hidden", "true");
            symbol.children.push(El::new(Kind::Icon, ""));
            symbol.at = Some((-40.0, -2.0 - 40.0));
            glyph.children.push(symbol);
        }
        _ => glyph.children.push(path(STICK, "usecase-actor-stick")),
    }
    if node.business == Some(true) {
        let d = match v {
            "hollow" => business_marker(-23.0, 9.0),
            "awesome" => business_marker(-21.0, 13.0),
            "icon" => "M 12 -8 L 26 -26".to_owned(),
            _ => business_marker(-24.0, 12.0),
        };
        glyph.children.push(
            path(&d, "usecase-business-marker usecase-actor-business-marker")
                .attr("fill", "none")
                .attr(
                    "style",
                    "stroke: inherit !important; stroke-width: inherit !important",
                ),
        );
    }
    let padding = node.padding;
    let st_h = stereotype.as_ref().map_or(0.0, |s| s.2);
    let content_h = 72.0
        + 8.0
        + lh
        + if stereotype.is_some() {
            st_h + 2.0
        } else {
            0.0
        };
    let total_w = naiad_core::jsnum::max(
        naiad_core::jsnum::max(56.0, lw),
        stereotype.as_ref().map_or(0.0, |s| s.1),
    ) + padding * 2.0;
    let total_h = content_h + padding * 2.0;
    let top = -content_h / 2.0;
    glyph.at = Some((0.0, top + 36.0));
    let mut next = top + 80.0;
    let mut st_el = None;
    if let Some((mut l, w, h)) = stereotype {
        next += h / 2.0;
        place(&mut l, w, h, 0.0, next);
        next += h / 2.0 + 2.0;
        st_el = Some(l);
    }
    place(&mut label, lw, lh, 0.0, next + lh / 2.0);
    g.children.push(
        rect(
            -total_w / 2.0,
            -total_h / 2.0,
            total_w,
            total_h,
            "usecase-actor-outline",
        )
        .attr("opacity", "0")
        .attr("aria-hidden", "true"),
    );
    g.children.push(label);
    g.children.extend(st_el);
    g.children.push(glyph);
    Drawn {
        el: g,
        isect: Isect::Rect,
    }
}

/// `usecaseEllipse`.
fn ellipse(node: &NodeData, fonts: &mut Fonts<'_>) -> Drawn {
    let mut g = shape_g(node, "");
    let size = fonts.size_in(&g.class);
    let (label, w, h) = helper(node, size, fonts);
    let (node_styles, _) = styles(node);
    let half = node.padding / 2.0;
    let rx = w / 2.0 + half * 2.0;
    let ry = h / 2.0 + half * 2.0;
    g.children.push(
        El::new(
            Kind::Ellipse {
                cx: 0.0,
                cy: 0.0,
                rx,
                ry,
            },
            "basic label-container",
        )
        .attr("style", node_styles),
    );
    g.children.push(label);
    Drawn {
        el: g,
        isect: Isect::Ellipse(rx, ry),
    }
}

/// `usecaseBusiness`.
fn business(node: &NodeData, fonts: &mut Fonts<'_>) -> Drawn {
    let mut g = shape_g(node, "usecase-business-shape");
    let size = fonts.size_in(&g.class);
    let (mut label, lw, lh) = helper(node, size, fonts);
    label.class = "label usecase-label".into();
    let (node_styles, _) = styles(node);
    let stereotype = node
        .stereotype
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|s| {
            let (mut l, w, h) = insert_label(&format!("«{s}»"), size, node.wrapping_width, fonts);
            l.class = "label usecase-stereotype".into();
            (l, w, h)
        });
    let gap = if stereotype.is_some() { 2.0 } else { 0.0 };
    let label_h = lh + stereotype.as_ref().map_or(0.0, |s| s.2) + gap;
    let label_w = naiad_core::jsnum::max(lw, stereotype.as_ref().map_or(0.0, |s| s.1));
    let padding = node.padding / 2.0;
    let rx = label_w / 2.0 + padding * 2.0;
    let ry = label_h / 2.0 + padding * 2.0;
    let inset = naiad_core::jsnum::min(naiad_core::jsnum::max(padding / 5.0, 1.0), padding / 2.0);
    let sx = label_w / 2.0 + inset;
    let ex = rx - inset;
    let (nsx, nex) = (sx / rx, ex / rx);
    let sy = ry * naiad_core::jsnum::max(0.0, 1.0 - nsx * nsx).sqrt();
    let ey = -ry * naiad_core::jsnum::max(0.0, 1.0 - nex * nex).sqrt();
    let st_el = stereotype.map(|(mut l, w, h)| {
        place(&mut l, w, h, 0.0, -label_h / 2.0 + h / 2.0);
        l
    });
    place(&mut label, lw, lh, 0.0, label_h / 2.0 - lh / 2.0);
    g.children.push(
        El::new(
            Kind::Ellipse {
                cx: 0.0,
                cy: 0.0,
                rx,
                ry,
            },
            "basic label-container usecase-business-ellipse",
        )
        .attr("style", node_styles.clone()),
    );
    g.children.push(label);
    g.children.extend(st_el);
    let n = naiad_core::jsnum::to_string;
    let mut marker = path(
        &format!("M {} {} L {} {}", n(sx), n(sy), n(ex), n(ey)),
        "usecase-business-marker",
    )
    .attr("fill", "none");
    if !node_styles.is_empty() {
        marker.set("style", node_styles);
    }
    g.children.push(marker);
    Drawn {
        el: g,
        isect: Isect::Ellipse(rx, ry),
    }
}

/// `squareRect` under the neo look (`drawRect` with label paddings 16 and 12).
fn square(node: &NodeData, fonts: &mut Fonts<'_>) -> Drawn {
    let mut g = shape_g(node, "");
    let size = fonts.size_in(&g.class);
    let (label, w, h) = helper(node, size, fonts);
    let (node_styles, _) = styles(node);
    let tw = w + 32.0;
    let th = h + 24.0;
    g.children.push(
        rect(-tw / 2.0, -th / 2.0, tw, th, "basic label-container").attr("style", node_styles),
    );
    g.children.push(label);
    Drawn {
        el: g,
        isect: Isect::Rect,
    }
}

/// `note` (a rough rectangle with roughness 0, drawn here as a rectangle).
fn note(node: &NodeData, fonts: &mut Fonts<'_>) -> Drawn {
    let mut g = shape_g(node, "");
    let size = fonts.size_in(&g.class);
    let (mut label, w, h) = helper(node, size, fonts);
    label.class = "label noteLabel".into();
    let (node_styles, _) = styles(node);
    let tw = w + node.padding * 2.0;
    let th = h + node.padding * 2.0;
    g.children.push(
        rect(
            -tw / 2.0,
            -th / 2.0,
            tw,
            th,
            "basic label-container outer-path",
        )
        .attr("style", node_styles),
    );
    g.children.push(label);
    Drawn {
        el: g,
        isect: Isect::Rect,
    }
}

/// A JSON row's key and value labels, with their widths and heights.
type JsonRowLabels = ((El, f64, f64), (El, f64, f64));

/// `usecaseJsonTable`.
fn json_table(node: &NodeData, fonts: &mut Fonts<'_>) -> Drawn {
    let mut g = shape_g(node, "usecase-json-table");
    let size = fonts.size_in(&g.class);
    let (mut title, tw, th) = helper(node, size, fonts);
    title.class = "label usecase-json-title".into();
    let (node_styles, _) = styles(node);
    let rows: Vec<_> = node
        .json_rows
        .iter()
        .flatten()
        .map(|r| {
            let (mut k, kw, kh) = insert_label(&r.key, size, 0.0, fonts);
            k.class = "label usecase-json-key".into();
            let (mut v, vw, vh) = insert_label(&r.value, size, 0.0, fonts);
            v.class = "label usecase-json-value".into();
            ((k, kw, kh), (v, vw, vh))
        })
        .collect();
    let max =
        |f: &dyn Fn(&JsonRowLabels) -> f64| rows.iter().map(f).fold(0.0, naiad_core::jsnum::max);
    let key_w = max(&|r| r.0.1) + 16.0;
    let measured_value_w = max(&|r| r.1.1) + 16.0;
    let title_w = tw + 16.0;
    let inner_w = naiad_core::jsnum::max(title_w, key_w + measured_value_w);
    let value_w =
        measured_value_w + naiad_core::jsnum::max(0.0, inner_w - key_w - measured_value_w);
    let title_h = th + 8.0;
    let heights: Vec<f64> = rows
        .iter()
        .map(|r| naiad_core::jsnum::max(r.0.2, r.1.2) + 8.0)
        .collect();
    let inner_h = title_h + heights.iter().sum::<f64>();
    let border = style_value(node, "stroke-width")
        .map(naiad_core::jsnum::parse_float)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(1.0);
    let total_w = inner_w + border * 2.0;
    let total_h = inner_h + border * 2.0;
    let left = -inner_w / 2.0;
    let top = -inner_h / 2.0;
    let cell = |x, y, w, h, class: &str| rect(x, y, w, h, class).attr("style", node_styles.clone());
    g.children.push(cell(
        -total_w / 2.0,
        -total_h / 2.0,
        total_w,
        total_h,
        "label-container usecase-json-border",
    ));
    let mut grid = El::g("usecase-json-table-grid");
    grid.children.push(cell(
        left,
        top,
        inner_w,
        title_h,
        "usecase-json-cell usecase-json-title-cell",
    ));
    place(&mut title, tw, th, 0.0, top + title_h / 2.0);
    grid.children.push(title);
    let mut row_top = top + title_h;
    for (i, ((mut k, kw, kh), (mut v, vw, vh))) in rows.into_iter().enumerate() {
        let rh = heights[i];
        let mut row = El::g("usecase-json-row").attr("data-row-index", i.to_string());
        row.at = Some((0.0, row_top));
        row.children.push(cell(
            left + key_w,
            0.0,
            value_w,
            rh,
            "usecase-json-cell usecase-json-value-cell",
        ));
        row.children.push(cell(
            left,
            0.0,
            key_w,
            rh,
            "usecase-json-cell usecase-json-key-cell",
        ));
        place(&mut k, kw, kh, left + key_w / 2.0, rh / 2.0);
        place(&mut v, vw, vh, left + key_w + value_w / 2.0, rh / 2.0);
        row.children.push(k);
        row.children.push(v);
        grid.children.push(row);
        row_top += rh;
    }
    g.children.push(grid);
    Drawn {
        el: g,
        isect: Isect::Rect,
    }
}

/// `labelRect`: the helper nodes of a self-loop.
pub fn label_rect() -> Drawn {
    let mut g = El::g("label edgeLabel");
    g.children.push(rect(0.0, 0.0, 0.1, 0.1, ""));
    let mut l = El::g("label");
    l.children.push(rect(0.0, 0.0, 0.0, 0.0, ""));
    g.children.push(l);
    Drawn {
        el: g,
        isect: Isect::Rect,
    }
}

/// Whether v12 draws `shape` as an actor.
pub fn is_actor(shape: &str) -> bool {
    matches!(
        shape,
        "usecaseActor" | "usecaseActorHollow" | "usecaseActorAwesome" | "usecaseActorIcon"
    )
}

/// Draws a node (`insertNode`); `None` for a shape v12 has no node for (a boundary).
pub fn draw(node: &NodeData, fonts: &mut Fonts<'_>) -> Option<Drawn> {
    Some(match node.shape {
        s if is_actor(s) => actor(node, fonts),
        "usecaseEllipse" => ellipse(node, fonts),
        "usecaseBusiness" => business(node, fonts),
        "rect" => square(node, fonts),
        "note" => note(node, fonts),
        "usecaseJsonTable" => json_table(node, fonts),
        _ => return None,
    })
}

/// A system boundary drawn (`usecaseSystemBoundary`) at its laid-out centre and size: its
/// group, the size it takes and its `diff`.
pub fn boundary(
    node: &NodeData,
    (cx, cy, nw, nh): (f64, f64, f64, f64),
    fonts: &mut Fonts<'_>,
) -> (El, f64) {
    let kind = node.boundary_type.as_deref().unwrap_or("rect");
    let mut g = El::g(format!(
        "cluster usecase-system-boundary usecase-system-boundary-{kind} {}",
        node.css_classes
    ))
    .attr("data-boundary-type", kind)
    .attr("data-look", "neo");
    let (node_styles, label_styles) = styles(node);
    let markdown = true;
    let html = label::create_text(&node.label, markdown, fonts.marked);
    let text = fonts.text(html, 16.0, 200.0, 0.0);
    let (bw, bh) = text_size(&text);
    let package = kind == "package";
    let hpad = if package { 20.0 } else { node.padding };
    let tab_h = if package { bh + 10.0 } else { 0.0 };
    let width = naiad_core::jsnum::max(nw, bw + hpad);
    let height = if package {
        naiad_core::jsnum::max(nh, tab_h + node.padding * 2.0)
    } else {
        nh
    };
    let x = cx - width / 2.0;
    let y = cy - height / 2.0;
    let tab_w = if package {
        naiad_core::jsnum::min(width, naiad_core::jsnum::max(80.0, bw + 20.0))
    } else {
        0.0
    };
    let diff = if nw <= bw + node.padding {
        (width - nw) / 2.0 - node.padding
    } else {
        -node.padding
    };
    if package {
        g.children.push(
            rect(
                x,
                y,
                tab_w,
                tab_h,
                "boundary-tab system-boundary-package-tab label-container",
            )
            .attr("style", node_styles.clone()),
        );
    }
    g.children.push(
        rect(
            x,
            y + tab_h,
            width,
            height - tab_h,
            "boundary-body label-container",
        )
        .attr("style", node_styles),
    );
    let mut title = El::g("cluster-label system-boundary-title");
    if !label_styles.is_empty() {
        title.set("style", label_styles);
    }
    title.children.push(text);
    title.at = Some(if package {
        (x + (tab_w - bw) / 2.0, y + (tab_h - bh) / 2.0)
    } else {
        (cx - bw / 2.0, y)
    });
    g.children.push(title);
    (g, diff)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_words_as_javascript() {
        assert!(has_word(
            "node default usecase-actor-normal",
            "usecase-actor"
        ));
        assert!(!has_word("node usecase-actorX", "usecase-actor"));
        assert!(has_word("usecase-element", "usecase-element"));
    }

    #[test]
    fn draws_business_markers() {
        assert_eq!(business_marker(-24.0, 12.0), business_marker(-24.0, 12.0));
        assert!(business_marker(-24.0, 12.0).starts_with("M "));
    }
}
