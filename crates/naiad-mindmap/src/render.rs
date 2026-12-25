// Ported from @mermaid-js/diagram-mindmap 13.0.0-beta.5, `src/render/render.ts`,
// `src/render/paint.ts`, `src/render/shapes.ts`, `src/render/edges.ts` and
// `src/render/assets.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out mindmap: the edges under the nodes, each node a
//! `g.mindmap-node` holding its outline, the rule under a plain node, the icon (as written)
//! and the label. Coordinates are absolute; nothing has a transform.

use std::collections::HashMap;

use naiad_core::icons::Glyph;
use naiad_core::layout::{LayoutModelEdge, RoutePoint, Side};
use naiad_core::svg::{Attr, PathBuilder, Root, SvgWriter, Value, open_root, translate};
use naiad_core::theme::Theme;

use crate::layout::{IconView, MindmapLayout, NodeView};
use crate::model::{MindmapModel, Shape};

/// v12 `MAX_SECTIONS`: slot 0 is the root's, sections take 1–11.
const SLOTS: usize = 12;
/// v12 `.section-<n> line { stroke-width: 3 }`.
const RULE_WIDTH: f64 = 3.0;
/// v12 `.edge { stroke-width: 3 }`, where no `.edge-depth-<d>` rule gives a width.
const EDGE_WIDTH: f64 = 3.0;
/// v12 writes `.edge-depth-<d>` for `d` up to 10.
const LAST_DEPTH: usize = SLOTS - 2;
/// v12 `defaultMindmapNode.ts`: the corner of the plain node.
const PLAIN_CORNER: f64 = 5.0;

/// The warning for icons shown as written.
pub const ICON_NOT_RENDERED: &str = "ICON_NOT_RENDERED";

/// v12's edge widths for `.edge-depth-<d>`: classic `17 − 3i` at `i = d + 1`, neo
/// `max(10 − 2d, 2)`; `.edge`'s 3 past depth 10.
fn edge_width(outlined: bool, depth: usize) -> f64 {
    if depth > LAST_DEPTH {
        return EDGE_WIDTH;
    }
    let d = depth as f64;
    let w = if outlined {
        (10.0 - 2.0 * d).max(2.0)
    } else {
        14.0 - 3.0 * d
    };
    if w > 0.0 { w } else { EDGE_WIDTH }
}

/// The palette slot of the root (`None`) or a section.
fn slot_of(section: Option<usize>) -> usize {
    section.map_or(0, |s| ((s % (SLOTS - 1)) + 1) % SLOTS)
}

/// One node's paints.
#[derive(Clone)]
struct NodePaint {
    fill: String,
    stroke: Option<String>,
    stroke_width: Option<String>,
    filter: Option<String>,
    text: String,
    rule: Option<String>,
    /// The root label's weight, when it is not the normal one.
    font_weight: Option<String>,
}

/// Every paint the mindmap uses, read before the root so that its style declares them.
struct Paints {
    /// Per palette slot; under the tint only the root's and the slots in use are read.
    nodes: Vec<Option<NodePaint>>,
    edges: Vec<String>,
    radius: f64,
    outlined: bool,
}

impl Paints {
    /// The paint of a node in `section`, when it was read.
    fn node(&self, section: Option<usize>) -> Option<&NodePaint> {
        self.nodes[slot_of(section)].as_ref()
    }
}

/// Reads theme colours once each, in upstream's order.
struct Reader<'a> {
    theme: &'a Theme,
    named: HashMap<&'static str, String>,
    lists: HashMap<&'static str, Vec<String>>,
}

impl Reader<'_> {
    fn named(&mut self, name: &'static str) -> String {
        if let Some(c) = self.named.get(name) {
            return c.clone();
        }
        let c = self.theme.color(name);
        self.named.insert(name, c.clone());
        c
    }

    fn slot(&mut self, name: &'static str, k: usize, fallback: &'static str) -> String {
        if !self.lists.contains_key(name) {
            let list = self.theme.palette(name);
            self.lists.insert(name, list);
        }
        let list = &self.lists[name];
        if list.is_empty() {
            self.named(fallback)
        } else {
            list[k % list.len()].clone()
        }
    }
}

impl Paints {
    /// Reads the paints in upstream's order. `sections` lists the section of every node drawn.
    fn read(theme: &Theme, sections: &[Option<usize>]) -> Self {
        let flag = |name: &str| theme.value(name) == "true";
        let rounded = flag("mindmapRoundedNodes");
        let outlined = flag("mindmapOutlinedNodes");
        let border_edges = outlined && flag("mindmapBorderEdges");
        let gradient = theme.gradient();
        // v12 redux and redux-dark exactly: the redux rules where the theme colours nothing
        // per item.
        let mono = outlined && rounded && theme.palette("borderColorArray").is_empty();
        // Tint and outline (D909): over the redux rules, and only where the theme colours per item.
        let tinted = outlined && rounded && !mono && !gradient && flag("mindmapTintedNodes");
        // The weight the layout measured the root's label at; no attribute at the normal weight.
        let root_weight = (crate::layout::root_font_weight(theme) != crate::layout::FONT_WEIGHT)
            .then(|| theme.font_named("mindmapRootFontWeight"));
        let mut r = Reader {
            theme,
            named: HashMap::new(),
            lists: HashMap::new(),
        };
        let outline = (outlined && gradient).then(|| theme.outline("nodeBorder"));
        let stroke_width = outlined.then(|| theme.length("strokeWidth"));
        let filter =
            (outlined && theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow"));
        // Under the tint, a node's slot is read only where a node draws with it.
        let used: Vec<usize> = sections.iter().map(|&s| slot_of(s)).collect();
        let mut nodes = Vec::with_capacity(SLOTS);
        for k in 0..SLOTS {
            if tinted && k != 0 && !used.contains(&k) {
                nodes.push(None);
                continue;
            }
            let root = k == 0;
            let rule = (!gradient).then(|| r.slot("cScaleInv", k, "nodeBorder"));
            if !outlined {
                let fill = if root {
                    r.slot("git", 0, "mainBkg")
                } else {
                    r.slot("cScale", k, "mainBkg")
                };
                let text = if root {
                    r.slot("gitBranchLabel", 0, "nodeBorder")
                } else {
                    r.slot("cScaleLabel", k, "nodeBorder")
                };
                nodes.push(Some(NodePaint {
                    fill,
                    stroke: None,
                    stroke_width: None,
                    filter: None,
                    text,
                    rule,
                    font_weight: None,
                }));
                continue;
            }
            if tinted {
                let fill = if root {
                    r.named("mainBkg")
                } else {
                    r.named(section_fill(k))
                };
                let stroke = if root {
                    r.named("lineColor")
                } else {
                    r.named(section_border(k))
                };
                let width = if root {
                    theme.length("mindmapRootStrokeWidth")
                } else {
                    stroke_width.clone().unwrap_or_default()
                };
                let text = r.named("textColor");
                nodes.push(Some(NodePaint {
                    fill,
                    stroke: Some(stroke),
                    stroke_width: Some(width),
                    filter: filter.clone(),
                    text,
                    rule,
                    font_weight: None,
                }));
                continue;
            }
            let plain = if root { rounded } else { mono };
            let fill = if gradient || plain {
                r.named("mainBkg")
            } else if root {
                r.slot("git", 0, "mainBkg")
            } else {
                r.slot("cScale", k, "mainBkg")
            };
            let stroke = match &outline {
                Some(o) => o.clone(),
                None if mono => r.named("nodeBorder"),
                None => r.slot("cScale", k, "mainBkg"),
            };
            let text = if plain {
                r.named("nodeBorder")
            } else {
                r.slot("cScaleLabel", k, "nodeBorder")
            };
            nodes.push(Some(NodePaint {
                fill,
                stroke: Some(stroke),
                stroke_width: stroke_width.clone(),
                filter: filter.clone(),
                text,
                rule,
                font_weight: None,
            }));
        }
        if let Some(Some(root)) = nodes.first_mut() {
            root.font_weight = root_weight;
        }
        let edges = (0..SLOTS)
            .map(|k| {
                if tinted {
                    r.named("lineColor")
                } else if border_edges {
                    r.named("nodeBorder")
                } else {
                    r.slot("cScale", k, "mainBkg")
                }
            })
            .collect();
        Self {
            nodes,
            edges,
            radius: theme.number("radius"),
            outlined,
        }
    }
}

/// The fill variable of section slot `k` under the tint (D909).
fn section_fill(k: usize) -> &'static str {
    SECTION_FILLS[k - 1]
}

/// The outline variable of section slot `k` under the tint (D909).
fn section_border(k: usize) -> &'static str {
    SECTION_BORDERS[k - 1]
}

/// `mindmapSectionFill1` to `mindmapSectionFill11`, and the borders, by slot.
const SECTION_FILLS: [&str; SLOTS - 1] = [
    "mindmapSectionFill1",
    "mindmapSectionFill2",
    "mindmapSectionFill3",
    "mindmapSectionFill4",
    "mindmapSectionFill5",
    "mindmapSectionFill6",
    "mindmapSectionFill7",
    "mindmapSectionFill8",
    "mindmapSectionFill9",
    "mindmapSectionFill10",
    "mindmapSectionFill11",
];
const SECTION_BORDERS: [&str; SLOTS - 1] = [
    "mindmapSectionBorder1",
    "mindmapSectionBorder2",
    "mindmapSectionBorder3",
    "mindmapSectionBorder4",
    "mindmapSectionBorder5",
    "mindmapSectionBorder6",
    "mindmapSectionBorder7",
    "mindmapSectionBorder8",
    "mindmapSectionBorder9",
    "mindmapSectionBorder10",
    "mindmapSectionBorder11",
];

fn s(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// An author's `:::` classes as class names: characters outside `[\w-]` dropped.
fn user_classes(names: &[String]) -> String {
    let mut out = String::new();
    for name in names {
        let c: String = name
            .chars()
            .filter(|&c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            .collect();
        if !c.is_empty() {
            out.push(' ');
            out.push_str(&c);
        }
    }
    out
}

/// Writes the mindmap as an SVG document, and the warning about icons shown as written.
pub fn render_mindmap(
    model: &MindmapModel,
    layout: &MindmapLayout,
    theme: &Theme,
    use_max_width: bool,
    id: &str,
) -> (String, Option<String>) {
    let sections: Vec<Option<usize>> = model.nodes.iter().map(|n| n.section).collect();
    let paint = Paints::read(theme, &sections);
    let width = jsmax1(layout.laid.width.ceil());
    let height = jsmax1(layout.laid.height.ceil());
    let font = theme.font();
    let font_size = theme.length("fontSize");
    let mut w = SvgWriter::with_line_hops(theme.line_hops());
    open_root(
        &mut w,
        &Root {
            class: "mermaid-mindmap",
            roledescription: "mindmap",
            view_box: [0.0, 0.0, width, height],
            use_max_width,
            id,
            title: "",
            desc: "",
            theme,
            font_family: &font,
            font_size: Some(&font_size),
        },
    );
    draw_edges(&mut w, model, layout, &paint);
    let shown = draw_nodes(&mut w, model, layout, &paint, theme);
    w.close();
    let warning = (!shown.is_empty()).then(|| icons_not_rendered(&shown, theme));
    (w.finish(), warning)
}

/// How many references the warning names, and how long each may be.
const LISTED: usize = 8;
const LONGEST: usize = 60;

/// The message of the render's one `ICON_NOT_RENDERED`, for the references shown as written
/// that no extension warned about.
fn icons_not_rendered(references: &[String], theme: &Theme) -> String {
    if theme.inline().icons().is_none() {
        return "Icons are not rendered without an icons extension: mindmap ::icon() references are shown as written.".to_owned();
    }
    let quoted: Vec<String> = references
        .iter()
        .take(LISTED)
        .map(|r| naiad_core::jsnum::json_string_prefix(naiad_core::preprocess::js_trim(r), LONGEST))
        .collect();
    let more = if references.len() > LISTED {
        format!(" and {} more", references.len() - LISTED)
    } else {
        String::new()
    };
    format!(
        "Icons not rendered: {}{more}. Mindmap ::icon() references no icons extension draws, or not written as pack:name or \"<pack> <pack>-<name>\", are shown as written.",
        quoted.join(", ")
    )
}

/// `Math.max(1, v)`.
fn jsmax1(v: f64) -> f64 {
    naiad_core::jsnum::max(1.0, v)
}

fn draw_edges(w: &mut SvgWriter, model: &MindmapModel, layout: &MindmapLayout, paint: &Paints) {
    if layout.edges.is_empty() {
        return;
    }
    let routes: HashMap<&str, &LayoutModelEdge> = layout
        .laid
        .edges
        .iter()
        .map(|e| (e.id.as_str(), e))
        .collect();
    w.open("g", &[("class", s("mindmap-edges"))]);
    for e in &layout.edges {
        let Some(route) = routes.get(e.id.as_str()) else {
            continue;
        };
        if route.points.len() < 2 {
            continue;
        }
        let child = &model.nodes[e.child];
        let section = child.section.unwrap_or(0);
        // v12 `edge-depth-<parent.level + 1>`: the raw indent, not the tree depth.
        let depth = child.parent.map_or(0, |p| model.nodes[p].level) + 1;
        let stroke = &paint.edges[slot_of(child.section)];
        let class = format!("edge section-edge-{section} edge-depth-{depth}");
        w.outline(
            "edge",
            "path",
            &[
                ("d", s(&edge_path(route))),
                ("fill", s("none")),
                ("class", s(&class)),
                ("data-id", s(&e.id)),
                ("stroke", s(stroke)),
                ("stroke-width", n(edge_width(paint.outlined, depth))),
            ],
        );
    }
    w.close();
}

fn across(side: Side) -> bool {
    matches!(side, Side::Left | Side::Right)
}

/// d3 `curveBasis` through `pts` (three or more).
fn basis(pts: &[RoutePoint]) -> PathBuilder {
    let (a, b) = (pts[0], pts[1]);
    let mut p = PathBuilder::new()
        .move_to(a.x, a.y)
        .line_to((5.0 * a.x + b.x) / 6.0, (5.0 * a.y + b.y) / 6.0);
    for i in 2..=pts.len() {
        let p0 = pts[i - 2];
        let p1 = pts[i - 1];
        let p2 = pts[i.min(pts.len() - 1)];
        p = p.curve_to(
            (2.0 * p0.x + p1.x) / 3.0,
            (2.0 * p0.y + p1.y) / 3.0,
            (p0.x + 2.0 * p1.x) / 3.0,
            (p0.y + 2.0 * p1.y) / 3.0,
            (p0.x + 4.0 * p1.x + p2.x) / 6.0,
            (p0.y + 4.0 * p1.y + p2.y) / 6.0,
        );
    }
    let last = pts[pts.len() - 1];
    p.line_to(last.x, last.y)
}

/// The `d` of a routed edge.
fn edge_path(route: &LayoutModelEdge) -> String {
    // The curve the layout asks for (grid, D878) draws the route as it is.
    if let Some(curve) = route.curve {
        return naiad_core::shared::route::edge_path(route, curve, 0.0, 0.0).d;
    }
    let pts = &route.points;
    if pts.len() > 2 {
        return basis(pts).done();
    }
    let a = pts[0];
    let b = pts[pts.len() - 1];
    let mx = (a.x + b.x) / 2.0;
    let my = (a.y + b.y) / 2.0;
    let (c1x, c1y) = if across(route.ports.0) {
        (mx, a.y)
    } else {
        (a.x, my)
    };
    let (c2x, c2y) = if across(route.ports.1) {
        (mx, b.y)
    } else {
        (b.x, my)
    };
    PathBuilder::new()
        .move_to(a.x, a.y)
        .curve_to(c1x, c1y, c2x, c2y, b.x, b.y)
        .done()
}

/// Draws the nodes; the icon references shown as written that no extension warned about.
fn draw_nodes(
    w: &mut SvgWriter,
    model: &MindmapModel,
    layout: &MindmapLayout,
    paint: &Paints,
    theme: &Theme,
) -> Vec<String> {
    let places: HashMap<&str, (f64, f64)> = layout
        .laid
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), (n.x, n.y)))
        .collect();
    let mut shown = Vec::new();
    w.open("g", &[("class", s("mindmap-nodes"))]);
    for v in &layout.nodes {
        let Some(&(x, y)) = places.get(v.id.as_str()) else {
            continue;
        };
        shown.extend(draw_node(
            w,
            model,
            v,
            x + v.frame.dx,
            y + v.frame.dy,
            paint,
            theme,
        ));
    }
    w.close();
    shown
}

/// One node, its frame centred at (`x`, `y`); its icon reference when that is shown as written
/// and no extension warned about it.
fn draw_node(
    w: &mut SvgWriter,
    model: &MindmapModel,
    v: &NodeView,
    x: f64,
    y: f64,
    paint: &Paints,
    theme: &Theme,
) -> Option<String> {
    let node = &model.nodes[v.index];
    let section = node.section.map_or(-1, |s| s as i64);
    let p = paint.node(node.section)?;
    let class = format!(
        "mindmap-node {}section-{section}{}",
        if node.section.is_none() {
            "section-root "
        } else {
            ""
        },
        user_classes(&node.classes)
    );
    w.open(
        "g",
        &[
            ("class", s(&class)),
            ("data-id", s(&v.id)),
            ("data-ast", s(&node.ast)),
        ],
    );
    let bkg = format!("node-bkg node-{}", v.shape.as_str());
    let style: Vec<Attr> = vec![
        ("class", s(&bkg)),
        ("fill", s(&p.fill)),
        ("stroke", p.stroke.as_deref().and_then(s)),
        ("stroke-width", p.stroke_width.as_deref().and_then(s)),
        ("filter", p.filter.as_deref().and_then(s)),
    ];
    node_outline(w, v, x, y, &style, paint);
    if v.shape == Shape::Default
        && let Some(rule) = &p.rule
    {
        let bottom = y + v.frame.height / 2.0;
        w.outline(
            "divider",
            "line",
            &[
                ("class", s(&format!("node-line-{section}"))),
                ("x1", n(x - v.frame.width / 2.0)),
                ("y1", n(bottom)),
                ("x2", n(x + v.frame.width / 2.0)),
                ("y2", n(bottom)),
                ("stroke", s(rule)),
                ("stroke-width", n(RULE_WIDTH)),
            ],
        );
    }
    let mut as_written = None;
    if let (Some(icon), Some(written)) = (&v.icon, &node.icon)
        && draw_icon(
            w,
            theme,
            &written.text,
            icon,
            x + icon.at.x,
            y + icon.at.y,
            &p.text,
        )
    {
        as_written = Some(written.text.clone());
    }
    w.label(
        &v.label,
        x + v.label_at.x,
        y + v.label_at.y,
        &[
            ("class", s("mindmap-node-label")),
            ("fill", s(&p.text)),
            ("font-weight", p.font_weight.as_deref().and_then(s)),
        ],
    );
    w.close();
    as_written
}

/// Draws the icon `reference` in its slot centred at (`x`, `y`): the glyph, or it as written.
/// True when it is shown as written and no extension warned about it.
fn draw_icon(
    w: &mut SvgWriter,
    theme: &Theme,
    reference: &str,
    icon: &IconView,
    x: f64,
    y: f64,
    paint: &str,
) -> bool {
    let glyph = crate::icons::mindmap_icon_name(reference).map_or(Glyph::None, |name| {
        theme.icon(&name, icon.glyph, None, Some(paint))
    });
    if let Glyph::Drawn(g) = &glyph {
        let half = icon.glyph / 2.0;
        w.open(
            "g",
            &[
                ("class", s("mindmap-icon")),
                ("transform", s(&translate(x - half, y - half))),
            ],
        );
        w.fragment(g);
        w.close();
        return false;
    }
    w.label(
        &icon.text,
        x,
        y,
        &[
            ("class", s("mindmap-icon")),
            ("fill", s(paint)),
            ("font-size", n(icon.size)),
        ],
    );
    !matches!(glyph, Glyph::Unresolved)
}

/// The plain node: rounded corners, the bottom ones square when `flat`.
fn plain_path(x0: f64, y0: f64, x1: f64, y1: f64, flat: bool) -> String {
    let r = naiad_core::jsnum::max(
        0.0,
        naiad_core::jsnum::min(
            PLAIN_CORNER,
            naiad_core::jsnum::min((x1 - x0) / 2.0, (y1 - y0) / 2.0),
        ),
    );
    let p = PathBuilder::new()
        .move_to(x0, y1 - r)
        .line_to(x0, y0 + r)
        .quad_to(x0, y0, x0 + r, y0)
        .line_to(x1 - r, y0)
        .quad_to(x1, y0, x1, y0 + r);
    let p = if flat {
        p.line_to(x1, y1).line_to(x0, y1)
    } else {
        p.line_to(x1, y1 - r)
            .quad_to(x1, y1, x1 - r, y1)
            .line_to(x0 + r, y1)
            .quad_to(x0, y1, x0, y1 - r)
    };
    p.close().done()
}

/// A cloud's or a bang's arcs, moved to the frame's centre.
fn arc_path(v: &NodeView, x: f64, y: f64) -> String {
    let Some(o) = &v.outline else {
        return String::new();
    };
    let mut p = PathBuilder::new().move_to(x + o.start.x, y + o.start.y);
    for a in &o.arcs {
        p = p.arc_to(a.rx, a.ry, a.rotation, a.large, a.sweep, x + a.x, y + a.y);
    }
    p.close().done()
}

/// Draws node `v`'s shape centred at (`x`, `y`) with `style` (class, fill, stroke, filter).
fn node_outline(w: &mut SvgWriter, v: &NodeView, x: f64, y: f64, style: &[Attr], paint: &Paints) {
    let (width, height) = (v.frame.width, v.frame.height);
    let x0 = x - width / 2.0;
    let y0 = y - height / 2.0;
    let with = |geometry: Vec<Attr>| [geometry.as_slice(), style].concat();
    match v.shape {
        Shape::Circle => w.outline(
            "node",
            "circle",
            &with(vec![("cx", n(x)), ("cy", n(y)), ("r", n(width / 2.0))]),
        ),
        Shape::Rect => w.outline(
            "node",
            "rect",
            &with(vec![
                ("x", n(x0)),
                ("y", n(y0)),
                ("width", n(width)),
                ("height", n(height)),
            ]),
        ),
        Shape::Rounded => w.outline(
            "node",
            "rect",
            &with(vec![
                ("x", n(x0)),
                ("y", n(y0)),
                ("width", n(width)),
                ("height", n(height)),
                ("rx", n(paint.radius)),
            ]),
        ),
        Shape::Hexagon => {
            let m = v.point.unwrap_or(0.0);
            let x1 = x0 + width;
            let y1 = y0 + height;
            let points = vec![x0 + m, y0, x1 - m, y0, x1, y, x1 - m, y1, x0 + m, y1, x0, y];
            w.outline(
                "node",
                "polygon",
                &with(vec![("points", Some(Value::Points(points)))]),
            );
        }
        Shape::Cloud | Shape::Bang => {
            w.outline("node", "path", &with(vec![("d", s(&arc_path(v, x, y)))]));
        }
        Shape::Default => w.outline(
            "node",
            "path",
            &with(vec![(
                "d",
                s(&plain_path(x0, y0, x0 + width, y0 + height, paint.outlined)),
            )]),
        ),
    }
}
