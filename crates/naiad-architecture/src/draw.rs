// Ported from mermaid 12.3.0, `src/diagrams/architecture/svgDraw.ts` (`drawEdges`,
// `drawGroups`, `drawServices`, `drawJunctions`), `architectureRenderer.ts` (`positionNodes`,
// the call of `setupGraphViewbox`), `architectureTypes.ts` (the arrows) and
// `architectureIcons.ts`, with `src/rendering-util/icons.ts` (`getIconSVG`, the unknown icon)
// and `src/rendering-util/createText.ts` (`createFormattedText`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The elements Mermaid 12 draws for an architecture diagram, in its structure, with their
//! geometry; and their bounds, as the generator of naiad's fixtures measures them in v12.

use naiad_core::jsnum::to_string as js;
use naiad_core::text::{Font, Measurer, Style};
use naiad_core::{Diagnostic, Range};

use crate::config::ArchitectureConfig;
use crate::layout::ArchitectureLayout;
use crate::model::{ArchitectureModel, Dir, NodeKind, is_xy, pair, xy_factors};
use crate::text::{WordKind, collapse, decode_html, wrap};
use naiad_marked::Marked;

/// A piece of an attribute value: literal text or a number.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// Text.
    Text(String),
    /// A number (written as JavaScript writes it in v12's document).
    Num(f64),
}

/// An attribute value.
#[derive(Debug, Clone, PartialEq)]
pub struct AttrValue(pub Vec<Piece>);

impl AttrValue {
    /// The value as v12 writes it.
    pub fn v12(&self) -> String {
        self.0
            .iter()
            .map(|p| match p {
                Piece::Text(t) => t.clone(),
                Piece::Num(n) => js(*n),
            })
            .collect()
    }

    /// The single number this value is, if it is one.
    pub fn number(&self) -> Option<f64> {
        match self.0.as_slice() {
            [Piece::Num(n)] => Some(*n),
            _ => None,
        }
    }
}

/// An element of the drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    /// The tag.
    pub tag: &'static str,
    /// The attributes, in the order v12 sets them.
    pub attrs: Vec<(&'static str, AttrValue)>,
    /// The children.
    pub children: Vec<Element>,
    /// Text content.
    pub text: Option<String>,
}

impl Element {
    fn new(tag: &'static str) -> Self {
        Element {
            tag,
            attrs: Vec::new(),
            children: Vec::new(),
            text: None,
        }
    }

    fn a(mut self, name: &'static str, value: impl IntoAttr) -> Self {
        self.attrs.push((name, value.into_attr()));
        self
    }

    fn child(mut self, c: Element) -> Self {
        self.children.push(c);
        self
    }

    fn text(mut self, t: impl Into<String>) -> Self {
        self.text = Some(t.into());
        self
    }

    /// An attribute's value as v12 writes it.
    pub fn attr(&self, name: &str) -> Option<String> {
        self.attrs
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.v12())
    }

    /// The text content of the element and its descendants.
    pub fn text_content(&self) -> String {
        let mut s = self.text.clone().unwrap_or_default();
        for c in &self.children {
            s.push_str(&c.text_content());
        }
        s
    }
}

/// Converts into an attribute value.
trait IntoAttr {
    fn into_attr(self) -> AttrValue;
}

impl IntoAttr for f64 {
    fn into_attr(self) -> AttrValue {
        AttrValue(vec![Piece::Num(self)])
    }
}

impl IntoAttr for &str {
    fn into_attr(self) -> AttrValue {
        AttrValue(vec![Piece::Text(self.to_owned())])
    }
}

impl IntoAttr for String {
    fn into_attr(self) -> AttrValue {
        AttrValue(vec![Piece::Text(self)])
    }
}

impl IntoAttr for AttrValue {
    fn into_attr(self) -> AttrValue {
        self
    }
}

/// Builds an attribute value from text and numbers.
macro_rules! fmt {
    ($($p:expr),* $(,)?) => {
        AttrValue(vec![$(Piece::from($p)),*])
    };
}

impl From<&str> for Piece {
    fn from(s: &str) -> Self {
        Piece::Text(s.to_owned())
    }
}

impl From<f64> for Piece {
    fn from(n: f64) -> Self {
        Piece::Num(n)
    }
}

/// The drawing: the three layers v12 draws (edges, services and junctions, groups) and the
/// view box around them.
#[derive(Debug, Clone, PartialEq)]
pub struct ArchitectureDrawing {
    /// `architecture-edges`, `architecture-services` and `architecture-groups`.
    pub layers: Vec<Element>,
    /// The `viewBox`: the bounds of everything, with the padding around.
    pub view_box: [f64; 4],
}

/// The built-in icons, `mermaid-architecture` (80 by 80), and the unknown icon.
const ICONS: [(&str, &str); 7] = [
    (
        "database",
        r##"<path id="b" data-name="4" d="m20,57.86c0,3.94,8.95,7.14,20,7.14s20-3.2,20-7.14" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><path id="c" data-name="3" d="m20,45.95c0,3.94,8.95,7.14,20,7.14s20-3.2,20-7.14" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><path id="d" data-name="2" d="m20,34.05c0,3.94,8.95,7.14,20,7.14s20-3.2,20-7.14" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><ellipse id="e" data-name="1" cx="40" cy="22.14" rx="20" ry="7.14" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><line x1="20" y1="57.86" x2="20" y2="22.14" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><line x1="60" y1="57.86" x2="60" y2="22.14" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/>"##,
    ),
    (
        "server",
        r##"<rect x="17.5" y="17.5" width="45" height="45" rx="2" ry="2" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><line x1="17.5" y1="32.5" x2="62.5" y2="32.5" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><line x1="17.5" y1="47.5" x2="62.5" y2="47.5" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><g><path d="m56.25,25c0,.27-.45.5-1,.5h-10.5c-.55,0-1-.23-1-.5s.45-.5,1-.5h10.5c.55,0,1,.23,1,.5Z" style="fill: #fff; stroke-width: 0px;"/><path d="m56.25,25c0,.27-.45.5-1,.5h-10.5c-.55,0-1-.23-1-.5s.45-.5,1-.5h10.5c.55,0,1,.23,1,.5Z" style="fill: none; stroke: #fff; stroke-miterlimit: 10;"/></g><g><path d="m56.25,40c0,.27-.45.5-1,.5h-10.5c-.55,0-1-.23-1-.5s.45-.5,1-.5h10.5c.55,0,1,.23,1,.5Z" style="fill: #fff; stroke-width: 0px;"/><path d="m56.25,40c0,.27-.45.5-1,.5h-10.5c-.55,0-1-.23-1-.5s.45-.5,1-.5h10.5c.55,0,1,.23,1,.5Z" style="fill: none; stroke: #fff; stroke-miterlimit: 10;"/></g><g><path d="m56.25,55c0,.27-.45.5-1,.5h-10.5c-.55,0-1-.23-1-.5s.45-.5,1-.5h10.5c.55,0,1,.23,1,.5Z" style="fill: #fff; stroke-width: 0px;"/><path d="m56.25,55c0,.27-.45.5-1,.5h-10.5c-.55,0-1-.23-1-.5s.45-.5,1-.5h10.5c.55,0,1,.23,1,.5Z" style="fill: none; stroke: #fff; stroke-miterlimit: 10;"/></g><g><circle cx="32.5" cy="25" r=".75" style="fill: #fff; stroke: #fff; stroke-miterlimit: 10;"/><circle cx="27.5" cy="25" r=".75" style="fill: #fff; stroke: #fff; stroke-miterlimit: 10;"/><circle cx="22.5" cy="25" r=".75" style="fill: #fff; stroke: #fff; stroke-miterlimit: 10;"/></g><g><circle cx="32.5" cy="40" r=".75" style="fill: #fff; stroke: #fff; stroke-miterlimit: 10;"/><circle cx="27.5" cy="40" r=".75" style="fill: #fff; stroke: #fff; stroke-miterlimit: 10;"/><circle cx="22.5" cy="40" r=".75" style="fill: #fff; stroke: #fff; stroke-miterlimit: 10;"/></g><g><circle cx="32.5" cy="55" r=".75" style="fill: #fff; stroke: #fff; stroke-miterlimit: 10;"/><circle cx="27.5" cy="55" r=".75" style="fill: #fff; stroke: #fff; stroke-miterlimit: 10;"/><circle cx="22.5" cy="55" r=".75" style="fill: #fff; stroke: #fff; stroke-miterlimit: 10;"/></g>"##,
    ),
    (
        "disk",
        r##"<rect x="20" y="15" width="40" height="50" rx="1" ry="1" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><ellipse cx="24" cy="19.17" rx=".8" ry=".83" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><ellipse cx="56" cy="19.17" rx=".8" ry=".83" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><ellipse cx="24" cy="60.83" rx=".8" ry=".83" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><ellipse cx="56" cy="60.83" rx=".8" ry=".83" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><ellipse cx="40" cy="33.75" rx="14" ry="14.58" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><ellipse cx="40" cy="33.75" rx="4" ry="4.17" style="fill: #fff; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><path d="m37.51,42.52l-4.83,13.22c-.26.71-1.1,1.02-1.76.64l-4.18-2.42c-.66-.38-.81-1.26-.33-1.84l9.01-10.8c.88-1.05,2.56-.08,2.09,1.2Z" style="fill: #fff; stroke-width: 0px;"/>"##,
    ),
    (
        "internet",
        r##"<circle cx="40" cy="40" r="22.5" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><line x1="40" y1="17.5" x2="40" y2="62.5" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><line x1="17.5" y1="40" x2="62.5" y2="40" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><path d="m39.99,17.51c-15.28,11.1-15.28,33.88,0,44.98" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><path d="m40.01,17.51c15.28,11.1,15.28,33.88,0,44.98" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><line x1="19.75" y1="30.1" x2="60.25" y2="30.1" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/><line x1="19.75" y1="49.9" x2="60.25" y2="49.9" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/>"##,
    ),
    (
        "cloud",
        r##"<path d="m65,47.5c0,2.76-2.24,5-5,5H20c-2.76,0-5-2.24-5-5,0-1.87,1.03-3.51,2.56-4.36-.04-.21-.06-.42-.06-.64,0-2.6,2.48-4.74,5.65-4.97,1.65-4.51,6.34-7.76,11.85-7.76.86,0,1.69.08,2.5.23,2.09-1.57,4.69-2.5,7.5-2.5,6.1,0,11.19,4.38,12.28,10.17,2.14.56,3.72,2.51,3.72,4.83,0,.03,0,.07-.01.1,2.29.46,4.01,2.48,4.01,4.9Z" style="fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px;"/>"##,
    ),
    ("blank", ""),
    (
        "unknown",
        r##"<text transform="translate(21.16 64.67)" style="fill: #fff; font-family: ArialMT, Arial; font-size: 67.75px;"><tspan x="0" y="0">?</tspan></text>"##,
    ),
];

/// `getIconSVG`'s choice of icon: a name of the built-in set (with no prefix or the
/// `mermaid-architecture` one), else the unknown icon.
fn icon_name(name: &str) -> &'static str {
    const PACK: &str = "mermaid-architecture";
    let parts: Vec<&str> = name.split(':').collect();
    // stringToIcon.
    let (prefix, icon) = if name.starts_with('@') {
        if parts.len() < 2 || parts.len() > 3 {
            return "unknown";
        }
        (parts[parts.len() - 2], parts[parts.len() - 1])
    } else if parts.len() > 3 {
        return "unknown";
    } else if parts.len() > 1 {
        (parts[parts.len() - 2], parts[parts.len() - 1])
    } else if let Some((p, n)) = name.split_once('-') {
        (p, n)
    } else {
        (PACK, name)
    };
    if prefix.is_empty() || icon.is_empty() || prefix != PACK {
        return "unknown";
    }
    ICONS
        .iter()
        .find(|(n, _)| *n == icon)
        .map_or("unknown", |(n, _)| n)
}

/// Parses an icon's body (trusted, well-formed markup) into elements.
fn parse_markup(src: &str) -> Vec<Element> {
    fn tag_name(name: &str) -> &'static str {
        match name {
            "path" => "path",
            "ellipse" => "ellipse",
            "line" => "line",
            "rect" => "rect",
            "g" => "g",
            "circle" => "circle",
            "text" => "text",
            _ => "tspan",
        }
    }
    fn attr_name(name: &str) -> &'static str {
        const NAMES: [&str; 17] = [
            "id",
            "data-name",
            "d",
            "style",
            "cx",
            "cy",
            "rx",
            "ry",
            "x",
            "y",
            "x1",
            "y1",
            "x2",
            "y2",
            "width",
            "height",
            "transform",
        ];
        NAMES.iter().find(|n| **n == name).copied().unwrap_or("r")
    }
    let mut stack: Vec<Element> = vec![Element::new("g")];
    let mut rest = src;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix("</") {
            let end = r.find('>').unwrap_or(r.len());
            rest = &r[(end + 1).min(r.len())..];
            if stack.len() > 1 {
                let done = stack.pop().expect("open element");
                stack.last_mut().expect("parent").children.push(done);
            }
        } else if let Some(r) = rest.strip_prefix('<') {
            let end = r.find('>').unwrap_or(r.len());
            let inner = &r[..end];
            rest = &r[(end + 1).min(r.len())..];
            let closed = inner.ends_with('/');
            let inner = inner.trim_end_matches('/');
            let (name, mut attrs) = inner.split_once(' ').unwrap_or((inner, ""));
            let mut el = Element::new(tag_name(name));
            while let Some(eq) = attrs.find("=\"") {
                let key = attrs[..eq].trim();
                let after = &attrs[eq + 2..];
                let close = after.find('"').unwrap_or(after.len());
                el.attrs.push((attr_name(key), after[..close].into_attr()));
                attrs = &after[(close + 1).min(after.len())..];
            }
            if closed {
                stack.last_mut().expect("parent").children.push(el);
            } else {
                stack.push(el);
            }
        } else {
            let end = rest.find('<').unwrap_or(rest.len());
            let last = stack.last_mut().expect("parent");
            last.text = Some(rest[..end].to_owned());
            rest = &rest[end..];
        }
    }
    while stack.len() > 1 {
        let done = stack.pop().expect("open element");
        stack.last_mut().expect("parent").children.push(done);
    }
    stack.pop().map(|g| g.children).unwrap_or_default()
}

/// `<svg>` of an icon at a size, wrapped in the `<g>` v12 wraps it in.
fn icon(name: &str, size: f64) -> Element {
    let name = icon_name(name);
    let body = ICONS
        .iter()
        .find(|(n, _)| *n == name)
        .map_or("", |(_, b)| b);
    // `wrapIcon` (the unknown icon has the same background).
    let mut g = Element::new("g").child(
        Element::new("rect")
            .a("width", "80")
            .a("height", "80")
            .a("style", "fill: #087ebf; stroke-width: 0px;"),
    );
    g.children.extend(parse_markup(body));
    Element::new("g").child(
        Element::new("svg")
            .a("width", size)
            .a("height", size)
            .a("viewBox", "0 0 80 80")
            .a("data-icon", name)
            .child(g),
    )
}

/// What the drawing measures with.
struct Measure<'a> {
    measurer: &'a dyn Measurer,
    family: &'a str,
    /// The markdown lexer, its work budget shared by every label.
    marked: std::cell::RefCell<Marked>,
    /// Whether a label could not be wrapped, as v12's `splitLineToFitWidth` throws.
    failed: std::cell::Cell<bool>,
}

/// The font size the fixtures measure text at (v12's stylesheet's size).
pub const TEXT_SIZE: f64 = 16.0;

impl Measure<'_> {
    fn font(&self) -> Font {
        Font {
            family: self.family.to_owned(),
            size: TEXT_SIZE,
            weight: 400,
        }
    }

    fn width(&self, text: &str) -> f64 {
        self.measurer.width(text, &self.font(), Style::NONE)
    }
}

/// `createText(el, text, { useHtmlLabels: false, width })`: the label group v12 adds to the
/// `<g>` it is given.
fn create_text(m: &Measure<'_>, text: &str, width: f64) -> Element {
    let lines =
        wrap(text, width, &|s| m.width(s), &mut m.marked.borrow_mut()).unwrap_or_else(|_| {
            m.failed.set(true);
            Vec::new()
        });
    let mut t = Element::new("text").a("y", "-10.1");
    for (i, line) in lines.iter().enumerate() {
        let i = i as f64;
        let mut tspan = Element::new("tspan")
            .a("class", "text-outer-tspan row")
            .a("x", 0.0)
            .a("y", fmt!(i * 1.1 - 0.1, "em"))
            .a("dy", "1.1em");
        for (k, w) in line.iter().enumerate() {
            let content = decode_html(&w.content);
            let content = if k == 0 {
                content
            } else {
                format!(" {content}")
            };
            tspan = tspan.child(
                Element::new("tspan")
                    .a(
                        "font-style",
                        if w.kind == WordKind::Em {
                            "italic"
                        } else {
                            "normal"
                        },
                    )
                    .a("class", "text-inner-tspan")
                    .a(
                        "font-weight",
                        if w.kind == WordKind::Strong {
                            "bold"
                        } else {
                            "normal"
                        },
                    )
                    .text(content),
            );
        }
        t = t.child(tspan);
    }
    Element::new("g")
        .child(
            Element::new("rect")
                .a("class", "background")
                .a("style", "stroke: none"),
        )
        .child(t)
}

/// The arrow at an end (`ArchitectureDirectionArrow`).
fn arrow_points(dir: Dir, s: f64) -> AttrValue {
    match dir {
        Dir::L => fmt!(s, ",", s / 2.0, " 0,", s, " 0,0"),
        Dir::R => fmt!("0,", s / 2.0, " ", s, ",0 ", s, ",", s),
        Dir::T => fmt!("0,0 ", s, ",0 ", s / 2.0, ",", s),
        Dir::B => fmt!(s / 2.0, ",0 ", s, ",", s, " 0,", s),
    }
}

/// `ArchitectureDirectionArrowShift`.
fn arrow_shift(dir: Dir, orig: f64, size: f64) -> f64 {
    match dir {
        Dir::L | Dir::T => orig - size + 2.0,
        Dir::R | Dir::B => orig - 2.0,
    }
}

/// Draws the laid-out diagram as v12 does.
///
/// # Errors
///
/// `ARCHITECTURE_LABEL` when a title cannot be wrapped, where v12's render throws.
pub fn draw_architecture(
    model: &ArchitectureModel,
    layout: &ArchitectureLayout,
    config: &ArchitectureConfig,
    measurer: &dyn Measurer,
    family: &str,
    id: &str,
) -> Result<ArchitectureDrawing, Diagnostic> {
    let m = Measure {
        measurer,
        family,
        marked: std::cell::RefCell::new(Marked::new(naiad_marked::DEFAULT_BUDGET)),
        failed: std::cell::Cell::new(false),
    };
    let icon_size = config.icon_size;
    let half = icon_size / 2.0;
    let arrow_size = icon_size / 6.0;
    let half_arrow = arrow_size / 2.0;

    let mut edges = Element::new("g").a("class", "architecture-edges");
    for (e, p) in model.edges.iter().zip(&layout.edges) {
        let (sx, sy) = p.start;
        let (mx, my) = p.mid;
        let (ex, ey) = p.end;
        let mut g = Element::new("g").child(
            Element::new("path")
                .a(
                    "d",
                    fmt!(
                        "M ", sx, ",", sy, " L ", mx, ",", my, " L", ex, ",", ey, " "
                    ),
                )
                .a("class", "edge")
                .a("id", format!("{id}-L_{}_{}_0", e.lhs_id, e.rhs_id)),
        );
        for (into, dir, x, y) in [
            (e.lhs_into, e.lhs_dir, sx, sy),
            (e.rhs_into, e.rhs_dir, ex, ey),
        ] {
            if into {
                let xs = if dir.is_x() {
                    arrow_shift(dir, x, arrow_size)
                } else {
                    x - half_arrow
                };
                let ys = if dir.is_y() {
                    arrow_shift(dir, y, arrow_size)
                } else {
                    y - half_arrow
                };
                g = g.child(
                    Element::new("polygon")
                        .a("points", arrow_points(dir, arrow_size))
                        .a("transform", fmt!("translate(", xs, ",", ys, ")"))
                        .a("class", "arrow"),
                );
            }
        }
        if let Some(label) = e.title.as_deref().filter(|t| !t.is_empty()) {
            let xy = is_xy(e.lhs_dir, e.rhs_dir);
            let width = if xy {
                (sx - ex).abs() / 2.0
            } else if e.lhs_dir.is_x() {
                (sx - ex).abs()
            } else {
                (sy - ey).abs() / 1.5
            };
            let mut t = Element::new("g")
                .child(create_text(&m, label, width))
                .a("dy", "1em")
                .a("alignment-baseline", "middle")
                .a("dominant-baseline", "middle")
                .a("text-anchor", "middle");
            if !xy && e.lhs_dir.is_x() {
                t = t.a("transform", fmt!("translate(", mx, ", ", my, ")"));
            } else if !xy {
                t = t.a(
                    "transform",
                    fmt!("translate(", mx, ", ", my, ") rotate(-90)"),
                );
            } else if let Some(pr) = pair(e.lhs_dir, e.rhs_dir) {
                let orig = client_box(&t, &m);
                let (x, y) = xy_factors(pr);
                let angle = -x * y * 45.0;
                set(&mut t, "dominant-baseline", "auto".into_attr());
                t = t.a("transform", fmt!("rotate(", angle, ")"));
                let new = client_box(&t, &m);
                let orig_h = orig.map_or(0.0, |b| b[3] - b[1]);
                let (new_w, new_h) = new.map_or((0.0, 0.0), |b| (b[2] - b[0], b[3] - b[1]));
                set(
                    &mut t,
                    "transform",
                    fmt!(
                        "translate(",
                        mx,
                        ", ",
                        my - orig_h / 2.0,
                        ") translate(",
                        x * new_w / 2.0,
                        ", ",
                        y * new_h / 2.0,
                        ") rotate(",
                        angle,
                        ", 0, ",
                        orig_h / 2.0,
                        ")"
                    ),
                );
            }
            g = g.child(t);
        }
        edges = edges.child(g);
    }

    let mut services = Element::new("g").a("class", "architecture-services");
    let positions: std::collections::HashMap<&str, (f64, f64)> = layout
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), (or0(n.x), or0(n.y))))
        .collect();
    let placed = |node_id: &str| positions.get(node_id).copied().unwrap_or((0.0, 0.0));
    for node in &model.nodes {
        let NodeKind::Service {
            icon: service_icon,
            icon_text,
            title,
        } = &node.kind
        else {
            continue;
        };
        let mut g = Element::new("g");
        if let Some(title) = title.as_deref().filter(|t| !t.is_empty()) {
            g = g.child(
                Element::new("g")
                    .child(create_text(&m, title, icon_size * 1.5))
                    .a("dy", "1em")
                    .a("alignment-baseline", "middle")
                    .a("dominant-baseline", "middle")
                    .a("text-anchor", "middle")
                    .a("transform", fmt!("translate(", half, ", ", icon_size, ")")),
            );
        }
        let mut bkg = Element::new("g");
        if let Some(name) = service_icon {
            bkg = bkg.child(icon(name, icon_size));
        } else if let Some(text) = icon_text {
            bkg = bkg.child(icon("blank", icon_size));
            let lines = ((icon_size - 2.0) / TEXT_SIZE).floor();
            let mut div = Element::new("div").a("style", fmt!("-webkit-line-clamp: ", lines, ";"));
            let html = naiad_core::v12::sanitize_text(text);
            for (k, part) in html.replace("<br/>", "<br>").split("<br>").enumerate() {
                if k > 0 {
                    div = div.child(Element::new("br"));
                }
                div = div
                    .child(Element::new("span").text(decode_html(&part.replace("&equals;", "="))));
            }
            bkg = bkg.child(
                Element::new("g").child(
                    Element::new("foreignObject")
                        .a("width", icon_size)
                        .a("height", icon_size)
                        .child(
                            Element::new("div")
                                .a("class", "node-icon-text")
                                .a("style", fmt!("height: ", icon_size, "px;"))
                                .child(div),
                        ),
                ),
            );
        } else {
            bkg = bkg.child(
                Element::new("path")
                    .a("class", "node-bkg")
                    .a("id", format!("{id}-node-{}", node.id))
                    .a(
                        "d",
                        fmt!(
                            "M0,",
                            icon_size,
                            " V5 Q0,0 5,0 H",
                            icon_size - 5.0,
                            " Q",
                            icon_size,
                            ",0 ",
                            icon_size,
                            ",5 V",
                            icon_size,
                            " Z"
                        ),
                    ),
            );
        }
        let (x, y) = placed(&node.id);
        g = g
            .child(bkg)
            .a("id", format!("{id}-service-{}", node.id))
            .a("class", "architecture-service")
            .a("transform", fmt!("translate(", x, ",", y, ")"));
        services = services.child(g);
    }
    for node in &model.nodes {
        if !matches!(node.kind, NodeKind::Junction) {
            continue;
        }
        let (x, y) = placed(&node.id);
        services = services.child(
            Element::new("g")
                .child(
                    Element::new("g").child(
                        Element::new("rect")
                            .a("id", format!("{id}-node-{}", node.id))
                            .a("fill-opacity", "0")
                            .a("width", icon_size)
                            .a("height", icon_size),
                    ),
                )
                .a("class", "architecture-junction")
                .a("transform", fmt!("translate(", x, ",", y, ")")),
        );
    }

    let mut groups = Element::new("g").a("class", "architecture-groups");
    let group_icon_size = config.padding * 0.75;
    for (group, placed) in model.groups.iter().zip(&layout.groups) {
        let b = placed.bounds;
        let (x1, y1, w, h) = (b.x1, b.y1, b.w(), b.h());
        groups = groups.child(
            Element::new("rect")
                .a("id", format!("{id}-group-{}", group.id))
                .a("x", x1 + half)
                .a("y", y1 + half)
                .a("width", w)
                .a("height", h)
                .a("class", "node-bkg"),
        );
        let mut container = Element::new("g");
        let (mut sx, mut sy) = (x1, y1);
        if let Some(name) = &group.icon {
            container = container.child(Element::new("g").child(icon(name, group_icon_size)).a(
                "transform",
                fmt!("translate(", sx + half + 1.0, ", ", sy + half + 1.0, ")"),
            ));
            sx += group_icon_size;
            sy += config.font_size / 2.0 - 1.0 - 2.0;
        }
        if let Some(title) = group.title.as_deref().filter(|t| !t.is_empty()) {
            container = container.child(
                Element::new("g")
                    .child(create_text(&m, title, w))
                    .a("dy", "1em")
                    .a("alignment-baseline", "middle")
                    .a("dominant-baseline", "start")
                    .a("text-anchor", "start")
                    .a(
                        "transform",
                        fmt!("translate(", sx + half + 4.0, ", ", sy + half + 2.0, ")"),
                    ),
            );
        }
        groups = groups.child(container);
    }

    if m.failed.get() {
        return Err(Diagnostic::error(
            "ARCHITECTURE_LABEL",
            "A title is too wide to fit and holds a line break from a markdown block (a list, \
             heading or quote), which Mermaid 12 cannot wrap.",
            Range::default(),
        ));
    }
    let layers = vec![edges, services, groups];
    let mut acc = None;
    for l in &layers {
        acc = union(
            acc,
            through(transform_of(l), element_box(l, &m, &mut Vec::new())),
        );
    }
    let b = acc.unwrap_or([0.0; 4]);
    let padding = config.padding;
    Ok(ArchitectureDrawing {
        layers,
        view_box: [
            b[0] - padding,
            b[1] - padding,
            b[2] - b[0] + 2.0 * padding,
            b[3] - b[1] + 2.0 * padding,
        ],
    })
}

/// `data.x || 0`.
fn or0(v: f64) -> f64 {
    if v.is_nan() { 0.0 } else { v }
}

fn set(el: &mut Element, name: &'static str, value: AttrValue) {
    match el.attrs.iter_mut().find(|(n, _)| *n == name) {
        Some(a) => a.1 = value,
        None => el.attrs.push((name, value)),
    }
}

// The box model of the fixtures' generator (`tools/geometry/architecture.mjs`), which stands
// in for the browser's `getBBox` and `getBoundingClientRect`.

type BoxF = [f64; 4];

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

fn union(a: Option<BoxF>, b: Option<BoxF>) -> Option<BoxF> {
    match (a, b) {
        (None, b) => b,
        (a, None) => a,
        (Some(a), Some(b)) => Some([
            js_min(a[0], b[0]),
            js_min(a[1], b[1]),
            js_max(a[2], b[2]),
            js_max(a[3], b[3]),
        ]),
    }
}

/// `parseFloat(v) || 0`.
fn parse_num(v: &str) -> f64 {
    let n = naiad_core::jsnum::parse_float(v);
    if n.is_nan() { 0.0 } else { n }
}

/// The numbers the generator reads from a `d` or `points` attribute.
fn numbers(src: &str) -> Vec<f64> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if src[i..].len() >= 3 && src[i..i + 3].eq_ignore_ascii_case("nan") {
            out.push(f64::NAN);
            i += 3;
            continue;
        }
        let start = i;
        let mut j = i;
        if b[j] == b'-' {
            j += 1;
        }
        let digits = |k: usize| {
            let mut k = k;
            while k < b.len() && b[k].is_ascii_digit() {
                k += 1;
            }
            k
        };
        let int_end = digits(j);
        let mut end;
        if int_end > j {
            end = int_end;
            if end < b.len() && b[end] == b'.' {
                end = digits(end + 1);
            }
        } else if j < b.len() && b[j] == b'.' && digits(j + 1) > j + 1 {
            end = digits(j + 1);
        } else {
            i += 1;
            continue;
        }
        if end < b.len() && (b[end] == b'e' || b[end] == b'E') {
            let mut k = end + 1;
            if k < b.len() && (b[k] == b'+' || b[k] == b'-') {
                k += 1;
            }
            let e = digits(k);
            if e > k {
                end = e;
            }
        }
        out.push(src[start..end].parse::<f64>().unwrap_or(f64::NAN));
        i = end;
    }
    out
}

/// The transform list of an element, as a function on points.
fn transform_of(el: &Element) -> Option<Vec<(bool, Vec<f64>)>> {
    let t = el.attr("transform")?;
    let mut ops = Vec::new();
    let mut rest = t.as_str();
    loop {
        let tr = rest.find("translate");
        let ro = rest.find("rotate");
        let (at, is_translate, len) = match (tr, ro) {
            (Some(a), Some(b)) if a < b => (a, true, 9),
            (Some(a), None) => (a, true, 9),
            (_, Some(b)) => (b, false, 6),
            (None, None) => break,
        };
        let after = rest[at + len..].trim_start_matches([' ', '\t', '\n', '\r']);
        let Some(args) = after.strip_prefix('(') else {
            rest = &rest[at + len..];
            continue;
        };
        let Some(close) = args.find(')') else { break };
        let nums = args[..close]
            .split([' ', ',', '\t', '\n', '\r'])
            .filter(|s| !s.is_empty())
            .map(naiad_core::jsnum::parse_number)
            .collect();
        ops.push((is_translate, nums));
        rest = &args[close + 1..];
    }
    Some(ops)
}

fn apply(ops: &[(bool, Vec<f64>)], (mut x, mut y): (f64, f64)) -> (f64, f64) {
    let arg = |a: &Vec<f64>, i: usize| {
        let v = a.get(i).copied().unwrap_or(0.0);
        if v.is_nan() || v == 0.0 { 0.0 } else { v }
    };
    for (translate, a) in ops.iter().rev() {
        if *translate {
            x += arg(a, 0);
            y += arg(a, 1);
        } else {
            let r = (arg(a, 0) * std::f64::consts::PI) / 180.0;
            let (cx, cy) = (arg(a, 1), arg(a, 2));
            let (dx, dy) = (x - cx, y - cy);
            x = cx + dx * r.cos() - dy * r.sin();
            y = cy + dx * r.sin() + dy * r.cos();
        }
    }
    (x, y)
}

fn through(ops: Option<Vec<(bool, Vec<f64>)>>, b: Option<BoxF>) -> Option<BoxF> {
    let (Some(ops), Some(b)) = (ops, b) else {
        return b;
    };
    let pts = [
        apply(&ops, (b[0], b[1])),
        apply(&ops, (b[2], b[1])),
        apply(&ops, (b[0], b[3])),
        apply(&ops, (b[2], b[3])),
    ];
    let min = |f: &dyn Fn(&(f64, f64)) -> f64| pts.iter().map(f).fold(f64::INFINITY, js_min);
    let max = |f: &dyn Fn(&(f64, f64)) -> f64| pts.iter().map(f).fold(f64::NEG_INFINITY, js_max);
    Some([min(&|p| p.0), min(&|p| p.1), max(&|p| p.0), max(&|p| p.1)])
}

/// `getBoundingClientRect` of an element: its box through its own transform.
fn client_box(el: &Element, m: &Measure<'_>) -> Option<BoxF> {
    through(transform_of(el), element_box(el, m, &mut Vec::new()))
}

/// The attributes the children of an element inherit (`text-anchor`, `dominant-baseline`).
type Inherited<'a> = Vec<&'a Element>;

fn inherited(chain: &[&Element], el: &Element, name: &str) -> Option<String> {
    el.attr(name)
        .or_else(|| chain.iter().rev().find_map(|e| e.attr(name)))
}

fn element_box<'a>(el: &'a Element, m: &Measure<'_>, chain: &mut Inherited<'a>) -> Option<BoxF> {
    match el.tag {
        "text" => {
            chain.push(el);
            let mut acc = None;
            let size = TEXT_SIZE;
            let length = |v: Option<String>| {
                v.map_or(0.0, |v| {
                    let n = parse_num(&v);
                    if v.trim().ends_with("em") {
                        n * size
                    } else {
                        n
                    }
                })
            };
            for line in el.children.iter().filter(|c| c.tag == "tspan") {
                let y = length(line.attr("y")) + length(line.attr("dy"));
                let x = length(line.attr("x"));
                let text = collapse(&line.text_content());
                if text.is_empty() {
                    continue;
                }
                let w = m.width(&text);
                let metrics = m.measurer.metrics(&m.font());
                let (ascent, descent) = (metrics.ascent, metrics.descent);
                let left = match inherited(chain, line, "text-anchor").as_deref() {
                    Some("middle") => x - w / 2.0,
                    Some("end") => x - w,
                    _ => x,
                };
                let top =
                    if inherited(chain, line, "dominant-baseline").as_deref() == Some("middle") {
                        y - (ascent + descent) / 2.0
                    } else {
                        y - ascent
                    };
                acc = union(acc, Some([left, top, left + w, top + ascent + descent]));
            }
            chain.pop();
            acc
        }
        "rect" => {
            let f = |n: &str| el.attr(n).map_or(0.0, |v| parse_num(&v));
            let (w, h) = (f("width"), f("height"));
            if w == 0.0 && h == 0.0 {
                return None;
            }
            let (x, y) = (f("x"), f("y"));
            Some([x, y, x + w, y + h])
        }
        "foreignObject" | "svg" => {
            let f = |n: &str| el.attr(n).map_or(0.0, |v| parse_num(&v));
            let (x, y) = (f("x"), f("y"));
            Some([x, y, x + f("width"), y + f("height")])
        }
        "path" | "polygon" => {
            let src = el.attr(if el.tag == "path" { "d" } else { "points" })?;
            let n = numbers(&src);
            if n.len() < 2 {
                return None;
            }
            let xs = n.iter().step_by(2).copied();
            let ys = n.iter().skip(1).step_by(2).copied();
            Some([
                xs.clone().fold(f64::INFINITY, js_min),
                ys.clone().fold(f64::INFINITY, js_min),
                xs.fold(f64::NEG_INFINITY, js_max),
                ys.fold(f64::NEG_INFINITY, js_max),
            ])
        }
        _ => {
            chain.push(el);
            let mut acc = None;
            for c in &el.children {
                acc = union(acc, through(transform_of(c), element_box(c, m, chain)));
            }
            chain.pop();
            acc
        }
    }
}
