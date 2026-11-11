// Ported from @mermaid-js/diagram-venn 13.0.0-alpha.2, `src/render/render.ts` and
// `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws a laid-out venn diagram, in v12's order and with v12's classes: `text.venn-title`,
//! then one group translated by the title row holding each area's `g.venn-area` (a `path` and
//! its `text.label`), then `g.venn-text-nodes` holding a `g.venn-text-area` of
//! `text.venn-text-node`s.
//!
//! Paints come from the theme and from each area's and text node's merged `style`. A set's
//! colour is v12's `themeColors[i % n]`: the slot colours `venn1`–`venn8` that have a value, in
//! order (an author's own `venn<k>`, else with a palette (`borderColorArray`) its entry
//! `(k - 1) mod length`, else the theme's), and `primaryColor` when there are none. A set's
//! label is its colour lightened by 30 HSL points on a dark background, darkened otherwise.

use std::cell::Cell;
use std::collections::HashMap;

use naiad_core::Diagnostic;
use naiad_core::svg::{
    Attr, PathBuilder, Root, SvgWriter, Value, check_color, check_style, open_root, translate,
};
use naiad_core::text::LabelBox;
use naiad_core::theme::Theme;
use naiad_core::theme::color::{Rgba, format_color, parse_color};

use crate::colour::{is_dark, shift_lightness};
use crate::layout::{AreaKind, AreaLayout, Placed, VENN_SLOTS, VennLayout};
use crate::model::{Properties, VennModel};
use crate::solver::Outline;

const CIRCLE_FILL_OPACITY: f64 = 0.1;
const CIRCLE_STROKE_OPACITY: f64 = 0.95;
const OVERLAP_FILL_OPACITY: f64 = 1.0;
const LABEL_SHIFT: f64 = 30.0;
/// v12's background when the theme has none it can read.
const BACKGROUND: &str = "#f4f4f4";
const DEBUG_CIRCLE: &str = "purple";
const DEBUG_CELL: &str = "teal";
const DEBUG_CIRCLE_DASH: [f64; 2] = [6.0, 4.0];
const DEBUG_CELL_DASH: [f64; 2] = [4.0, 3.0];
const READ: [&str; 4] = ["fill", "fill-opacity", "stroke", "color"];

/// The paints a style gives.
#[derive(Debug, Clone, Default)]
struct Styled {
    fill: Option<String>,
    fill_opacity: Option<Value>,
    stroke: Option<String>,
    color: Option<String>,
}

/// A paint and its channels.
#[derive(Debug, Clone)]
struct Paint {
    paint: String,
    rgba: Option<Rgba>,
}

/// A set circle's paints.
struct CirclePaint {
    fill: String,
    fill_opacity: Value,
    stroke: String,
    label: String,
}

/// An overlap's paints.
struct OverlapPaint {
    fill: Option<String>,
    label: String,
}

enum AreaPaint {
    Circle(CirclePaint),
    Overlap(OverlapPaint),
}

/// A merged style and the target it is keyed by.
type Style<'a> = Option<(&'a Vec<String>, &'a Properties)>;

/// The paints under the theme.
struct Paints<'a> {
    theme: &'a Theme,
    /// Checked styles by target (`None`: no style), as upstream caches them by object.
    checked: HashMap<Option<Vec<String>>, Styled>,
    written: Vec<Paint>,
    shift: f64,
    ink: Option<String>,
}

impl<'a> Paints<'a> {
    fn new(theme: &'a Theme, authored: &dyn Fn(&str) -> bool) -> Self {
        let palette = theme.palette("borderColorArray");
        let mut written = Vec::new();
        for k in 0..VENN_SLOTS {
            let name = format!("venn{}", k + 1);
            if !palette.is_empty() && !authored(&name) {
                let c = palette[k % palette.len()].clone();
                let rgba = parse_color(&c);
                written.push(Paint { paint: c, rgba });
                continue;
            }
            // A slot neither the theme nor the author writes reads `currentColor`.
            if theme.value(&name) == "currentColor" {
                continue;
            }
            written.push(Paint {
                paint: theme.color(&name),
                rgba: theme.rgba(&name),
            });
        }
        let background = theme
            .rgba("background")
            .or_else(|| parse_color(BACKGROUND))
            .unwrap_or([244.0, 244.0, 244.0, 1.0]);
        let shift = if is_dark(background) {
            LABEL_SHIFT
        } else {
            -LABEL_SHIFT
        };
        Self {
            theme,
            checked: HashMap::new(),
            written,
            shift,
            ink: None,
        }
    }

    /// One check per merged style, so a dropped value warns once.
    fn styled(&mut self, style: Style<'_>, warnings: &mut Vec<Diagnostic>) -> Styled {
        let key = style.map(|(k, _)| k.clone());
        if let Some(s) = self.checked.get(&key) {
            return s.clone();
        }
        let style = style.map(|(_, p)| p);
        let decls: Vec<String> = match style {
            Some(p) => READ
                .iter()
                .filter_map(|k| p.get(k).map(|v| format!("{k}:{v}")))
                .collect(),
            None => Vec::new(),
        };
        let checked = check_style(&decls, warnings);
        let out = Styled {
            fill: checked.shape.str("fill").map(str::to_owned),
            fill_opacity: checked.shape.get("fill-opacity").cloned(),
            stroke: checked.shape.str("stroke").map(str::to_owned),
            color: checked.text.str("fill").map(str::to_owned),
        };
        self.checked.insert(key, out.clone());
        out
    }

    fn set_colour(&self, index: usize) -> Paint {
        if self.written.is_empty() {
            Paint {
                paint: self.theme.color("primaryColor"),
                rgba: self.theme.rgba("primaryColor"),
            }
        } else {
            self.written[index % self.written.len()].clone()
        }
    }

    fn set_text(&mut self) -> String {
        if self.ink.is_none() {
            self.ink = Some(self.theme.color("vennSetTextColor"));
        }
        self.ink.clone().unwrap_or_default()
    }

    /// v12's label ink on a circle of colour `rgba`; the set ink where it cannot be computed.
    fn label_on(&mut self, rgba: Option<Rgba>) -> String {
        rgba.and_then(|c| check_color(&format_color(shift_lightness(c, self.shift))))
            .unwrap_or_else(|| self.set_text())
    }

    fn circle(
        &mut self,
        style: Style<'_>,
        index: usize,
        warnings: &mut Vec<Diagnostic>,
    ) -> CirclePaint {
        let st = self.styled(style, warnings);
        let base = match &st.fill {
            Some(f) => Paint {
                paint: f.clone(),
                rgba: parse_color(f),
            },
            None => self.set_colour(index),
        };
        let label = match st.color {
            Some(c) => c,
            None => self.label_on(base.rgba),
        };
        CirclePaint {
            fill: base.paint.clone(),
            fill_opacity: st.fill_opacity.unwrap_or(Value::Num(CIRCLE_FILL_OPACITY)),
            stroke: st.stroke.unwrap_or(base.paint),
            label,
        }
    }

    fn overlap(&mut self, style: Style<'_>, warnings: &mut Vec<Diagnostic>) -> OverlapPaint {
        let st = self.styled(style, warnings);
        let label = match st.color {
            Some(c) => c,
            None => self.set_text(),
        };
        OverlapPaint {
            fill: st.fill,
            label,
        }
    }

    fn text_node(&mut self, style: Style<'_>, warnings: &mut Vec<Diagnostic>) -> String {
        match self.styled(style, warnings).color {
            Some(c) => c,
            None => self.set_text(),
        }
    }
}

/// The first number that is not finite, in the order the SVG writes them.
#[derive(Default)]
struct Finite(Cell<Option<f64>>);

impl Finite {
    fn check(&self, v: f64) -> f64 {
        if !v.is_finite() && self.0.get().is_none() {
            self.0.set(Some(v));
        }
        v
    }

    fn label(&self, p: &Placed) {
        for v in [p.rect.x, p.rect.y, p.rect.width, p.rect.height] {
            self.check(v);
        }
    }
}

fn num(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn s(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

/// Draws `layout` as an SVG document. `authored` says whether the author's `themeVariables`
/// set a name. Fails with the first number that is not finite, as upstream does.
pub fn render_venn(
    model: &VennModel,
    layout: &VennLayout,
    theme: &Theme,
    authored: &dyn Fn(&str) -> bool,
    use_max_width: bool,
    id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> Result<String, naiad_core::Error> {
    // Every theme variable is read before the root, so its style declares them.
    let mut paints = Paints::new(theme, authored);
    let areas: Vec<(&AreaLayout, AreaPaint)> = layout
        .areas
        .iter()
        .filter(|a| a.path.is_some())
        .map(|a| {
            let p = match &a.kind {
                AreaKind::Set { index, .. } => AreaPaint::Circle(paints.circle(
                    a.style.as_ref().map(|p| (&a.sets, p)),
                    *index,
                    warnings,
                )),
                AreaKind::Overlap => AreaPaint::Overlap(
                    paints.overlap(a.style.as_ref().map(|p| (&a.sets, p)), warnings),
                ),
            };
            (a, p)
        })
        .collect();
    let text_nodes: Vec<Vec<String>> = layout
        .text_areas
        .iter()
        .map(|t| {
            t.nodes
                .iter()
                .map(|n| {
                    let key = vec![n.id.clone()];
                    paints.text_node(n.style.as_ref().map(|p| (&key, p)), warnings)
                })
                .collect()
        })
        .collect();
    let title_ink = layout
        .title
        .as_ref()
        .map(|_| theme.color("vennTitleTextColor"));

    let bad = Finite::default();
    let b = layout.bounds;
    let width = js_max(1.0, b.width.ceil());
    let height = js_max(1.0, b.height.ceil());
    for v in [b.x, b.y, width, height] {
        bad.check(v);
    }
    let title = model.title.as_deref().map(naiad_core::preprocess::js_trim);
    let font = theme.font();
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-venn",
            roledescription: "venn",
            view_box: [b.x, b.y, width, height],
            use_max_width,
            id,
            title: title.unwrap_or(""),
            desc: "",
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    if let (Some(t), Some(ink)) = (&layout.title, &title_ink) {
        bad.label(t);
        label(
            &mut w,
            t,
            &[
                ("class", s("venn-title")),
                ("data-id", s("title")),
                ("font-size", num(bad.check(layout.fonts.title.size))),
                ("fill", s(ink)),
            ],
        );
    }
    w.open(
        "g",
        &[(
            "transform",
            s(&translate(
                bad.check(layout.offset.x),
                bad.check(layout.offset.y),
            )),
        )],
    );
    for (area, paint) in &areas {
        // `areas` holds only areas with an outline.
        if let Some(path) = &area.path {
            draw_area(&mut w, layout, area, path, paint, &bad);
        }
    }
    if !model.text_nodes.is_empty() {
        draw_text_nodes(&mut w, layout, &text_nodes, &bad);
    }
    w.close();
    w.close();
    if let Some(v) = bad.0.get() {
        return Err(naiad_core::svg::non_finite_error(v));
    }
    Ok(w.finish())
}

/// A region's outline as path data.
fn path_data(p: &Outline, bad: &Finite) -> String {
    let mut b = PathBuilder::new().move_to(bad.check(p.start.x), bad.check(p.start.y));
    for &(r, large, sweep, to) in &p.arcs {
        bad.check(r);
        b = b.arc_to(r, r, 0.0, large, sweep, bad.check(to.x), bad.check(to.y));
    }
    b.done()
}

/// One `g.venn-area`: the outline, then the label.
fn draw_area(
    w: &mut SvgWriter,
    layout: &VennLayout,
    area: &AreaLayout,
    path: &Outline,
    paint: &AreaPaint,
    bad: &Finite,
) {
    let id = area.sets.join("_");
    let class = match &area.kind {
        AreaKind::Set { slot, .. } => format!("venn-area venn-circle venn-set-{slot}"),
        AreaKind::Overlap => "venn-area venn-intersection".to_owned(),
    };
    w.open(
        "g",
        &[
            ("class", Some(Value::Str(class))),
            ("data-venn-sets", s(&id)),
            ("data-id", s(&id)),
            ("data-ast", area.ast.as_deref().and_then(s)),
        ],
    );
    let d = path_data(path, bad);
    let ink = match (paint, &area.kind) {
        (AreaPaint::Circle(c), AreaKind::Set { circle, .. }) => {
            w.outline(
                "node",
                "path",
                &[
                    ("d", s(&d)),
                    ("fill", s(&c.fill)),
                    ("fill-opacity", Some(c.fill_opacity.clone())),
                    ("stroke", s(&c.stroke)),
                    ("stroke-width", num(bad.check(circle.stroke_width))),
                    ("stroke-opacity", num(CIRCLE_STROKE_OPACITY)),
                ],
            );
            c.label.clone()
        }
        (AreaPaint::Overlap(o), _) => {
            if let Some(fill) = &o.fill {
                w.outline(
                    "node",
                    "path",
                    &[
                        ("d", s(&d)),
                        ("fill", s(fill)),
                        ("fill-opacity", num(OVERLAP_FILL_OPACITY)),
                    ],
                );
            } else {
                w.leaf(
                    "path",
                    &[
                        ("d", s(&d)),
                        ("fill", s("transparent")),
                        ("fill-opacity", num(0.0)),
                    ],
                );
            }
            o.label.clone()
        }
        (AreaPaint::Circle(c), _) => c.label.clone(),
    };
    if let Some(l) = &area.label {
        bad.label(l);
        label(
            w,
            l,
            &[
                ("class", s("label")),
                ("data-id", s(&id)),
                ("font-size", num(bad.check(layout.fonts.label.size))),
                ("fill", s(&ink)),
            ],
        );
    }
    w.close();
}

/// v12 `renderTextNodes`: each area's text nodes, with `useDebugLayout`'s shapes.
fn draw_text_nodes(w: &mut SvgWriter, layout: &VennLayout, inks: &[Vec<String>], bad: &Finite) {
    let dash = |d: [f64; 2]| {
        d.iter()
            .map(|n| naiad_core::jsnum::to_string(n * layout.scale))
            .collect::<Vec<_>>()
            .join(" ")
    };
    w.open("g", &[("class", s("venn-text-nodes"))]);
    for (k, t) in layout.text_areas.iter().enumerate() {
        w.open(
            "g",
            &[
                ("class", s("venn-text-area")),
                ("font-size", num(bad.check(layout.fonts.text.size))),
            ],
        );
        if let Some(debug) = &layout.debug {
            w.leaf(
                "circle",
                &[
                    ("class", s("venn-text-debug-circle")),
                    ("cx", num(bad.check(t.inner.x))),
                    ("cy", num(bad.check(t.inner.y))),
                    ("r", num(bad.check(t.inner.radius))),
                    ("fill", s("none")),
                    ("stroke", check_color(DEBUG_CIRCLE).and_then(|c| s(&c))),
                    ("stroke-width", num(bad.check(debug.circle_stroke))),
                    ("stroke-dasharray", s(&dash(DEBUG_CIRCLE_DASH))),
                ],
            );
        }
        for (i, n) in t.nodes.iter().enumerate() {
            if let Some(debug) = &layout.debug {
                w.leaf(
                    "rect",
                    &[
                        ("class", s("venn-text-debug-cell")),
                        ("x", num(bad.check(n.cell.x))),
                        ("y", num(bad.check(n.cell.y))),
                        ("width", num(bad.check(n.cell.width))),
                        ("height", num(bad.check(n.cell.height))),
                        ("fill", s("none")),
                        ("stroke", check_color(DEBUG_CELL).and_then(|c| s(&c))),
                        ("stroke-width", num(bad.check(debug.cell_stroke))),
                        ("stroke-dasharray", s(&dash(DEBUG_CELL_DASH))),
                    ],
                );
            }
            bad.label(&n.label);
            label(
                w,
                &n.label,
                &[
                    ("class", s("venn-text-node")),
                    ("data-id", s(&n.id)),
                    ("data-ast", s(&n.ast)),
                    ("fill", s(&inks[k][i])),
                ],
            );
        }
        w.close();
    }
    w.close();
}

/// A placed label, centred in its box.
fn label(w: &mut SvgWriter, p: &Placed, attrs: &[Attr]) {
    let text: &LabelBox = &p.text;
    w.label(
        text,
        p.rect.x + p.rect.width / 2.0,
        p.rect.y + p.rect.height / 2.0,
        attrs,
    );
}

fn js_max(a: f64, b: f64) -> f64 {
    naiad_core::jsnum::max(a, b)
}
