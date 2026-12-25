// Ported from @mermaid-js/diagram-c4 13.0.0, `src/render/render.ts`,
// `src/render/paint.ts`, `src/render/shapes.ts`, `src/render/relations.ts`,
// `src/render/text.ts` and `src/render/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out C4 diagram: the title, then `g.c4-boundaries`,
//! `g.c4-elements` and `g.c4-relations`, with v12's class names.

use std::collections::HashMap;

use naiad_core::svg::{
    Attr, Attrs, PathBuilder, Root, SvgWriter, Value, check_css_color, check_style, open_root,
};
use naiad_core::theme::Theme;
use naiad_core::theme::color::{composite, contrast_ratio, parse_color};
use naiad_core::{Diagnostic, Range};
use serde_json::Value as Json;

use crate::config::C4Config;
use crate::layout::{BoundaryOut, C4Layout, ElementOut, Placed, RelationOut};
use crate::model::{C4_RELATION_KINDS, C4Model, is_external};
use crate::shapes::{Cmd, End, Form, cap_ry, js_max, js_min, m, queue_rx, relation_path};
use naiad_core::layout::units::PX_BUILDER;
use naiad_core::shared::graph::{TagPaint, edge_label};
use naiad_core::shared::shapes::kit::{
    Barrel, cylinder_path, cylinder_rim, queue_path, queue_rim, segments,
};
use naiad_core::text::LabelBox;

/// The code of the warning for colours the render drops.
pub const C4_COLOR_INVALID: &str = "C4_COLOR_INVALID";

/// The least contrast of text on its fill: WCAG 2.1 success criterion 1.4.3, level AA.
pub(crate) const TEXT_CONTRAST: f64 = 4.5;

const ELEMENT_STROKE: f64 = 2.0;
const BOUNDARY_STROKE: f64 = 1.0;
const RELATION_STROKE: f64 = 1.0;
const BOUNDARY_DASH: &str = "7 7";
const ARROW_LENGTH: f64 = m::ARROW;
const ARROW_WIDTH: f64 = m::ARROW;

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// How a render runs.
pub struct RenderContext<'a> {
    /// The theme the colours come from.
    pub theme: &'a Theme,
    /// The `c4` config section.
    pub config: &'a C4Config,
    /// The SVG element's id.
    pub id: &'a str,
}

struct Dropped {
    where_: String,
    value: String,
    config: bool,
}

/// Checks colours, collecting what it drops; reads theme colours once.
pub(crate) struct Colours<'a> {
    pub theme: &'a Theme,
    dropped: Vec<Dropped>,
    read: HashMap<&'static str, String>,
}

impl<'a> Colours<'a> {
    /// No colour read or dropped yet.
    pub(crate) fn new(theme: &'a Theme) -> Self {
        Colours {
            theme,
            dropped: Vec::new(),
            read: HashMap::new(),
        }
    }

    /// The theme variable `name` as paint, read once.
    pub(crate) fn theme(&mut self, name: &'static str) -> String {
        if let Some(p) = self.read.get(name) {
            return p.clone();
        }
        let p = self.theme.color(name);
        self.read.insert(name, p.clone());
        p
    }

    fn theme_rgba(&self, name: &str) -> Option<[f64; 4]> {
        parse_color(&self.theme.value(name))
    }

    /// The text colour on an explicit fill: the theme's `name` when it reaches `TEXT_CONTRAST`
    /// on that fill (composited over the page's `background` when translucent), else whichever
    /// of the theme's `background` and `textColor` reads better on it (D592, D853). With no
    /// fill (or one that is not a colour that can be measured) the theme's `name` stands.
    pub(crate) fn text_on(&mut self, fill: Option<&str>, name: &'static str) -> String {
        let Some(on) = self.fill_on(fill) else {
            return self.theme(name);
        };
        if self.contrast(name, on) >= TEXT_CONTRAST {
            return self.theme(name);
        }
        let pick = if self.contrast("background", on) >= self.contrast("textColor", on) {
            "background"
        } else {
            "textColor"
        };
        self.theme(pick)
    }

    /// A legacy C4 element's text with no `fontColor`: the theme's `c4ElementTextColor`; on a
    /// fill an author chose (`chosen`) where that does not reach `TEXT_CONTRAST`, whichever of
    /// it and `c4ElementAltTextColor` reads better.
    fn element_text(&mut self, chosen: Option<&str>) -> String {
        let own = "c4ElementTextColor";
        let Some(on) = self.fill_on(chosen) else {
            return self.theme(own);
        };
        let own_ratio = self.contrast(own, on);
        if own_ratio >= TEXT_CONTRAST || own_ratio >= self.contrast("c4ElementAltTextColor", on) {
            return self.theme(own);
        }
        self.theme("c4ElementAltTextColor")
    }

    /// The colour a text sits on: `fill`, composited over the page's `background` when
    /// translucent; undefined with no fill, or one that is not a colour that can be measured.
    fn fill_on(&self, fill: Option<&str>) -> Option<[f64; 4]> {
        let given = fill.and_then(parse_color);
        // A translucent fill shows the page through it: the text sits on the two together.
        let page = given
            .filter(|g| g[3] < 1.0)
            .and_then(|_| self.theme_rgba("background"));
        match (given, page) {
            (Some(g), Some(p)) => Some(composite(g, p)),
            (g, _) => g,
        }
    }

    /// The contrast of the theme variable `name` on `on`; infinite when it is not a colour.
    fn contrast(&self, name: &str, on: [f64; 4]) -> f64 {
        self.theme_rgba(name)
            .map_or(f64::INFINITY, |c| contrast_ratio(c, on))
    }

    /// Notes a dropped value once per place.
    fn drop(&mut self, where_: String, value: String, config: bool) {
        if !self
            .dropped
            .iter()
            .any(|d| d.where_ == where_ && d.value == value)
        {
            self.dropped.push(Dropped {
                where_,
                value,
                config,
            });
        }
    }

    /// `value` if the colour check allows it. An empty value is not given: v12 reads an empty
    /// positional slot as "the default", so it draws the default with no warning.
    fn checked_str(&mut self, value: Option<&str>, where_: String) -> Option<String> {
        let value = value.filter(|v| !v.is_empty())?;
        let c = check_css_color(value);
        if c.is_none() {
            self.drop(where_, naiad_core::jsnum::json_string(value), false);
        }
        c
    }

    fn checked_json(&mut self, value: Option<&Json>, where_: String) -> Option<String> {
        // A `null` key is unset: the config merge drops it.
        let value = value.filter(|v| !v.is_null() && v.as_str() != Some(""))?;
        let c = match value {
            Json::String(v) => check_css_color(v),
            _ => None,
        };
        if c.is_none() {
            let text = match value {
                Json::String(v) => naiad_core::jsnum::json_string(v),
                Json::Number(x) => x
                    .as_f64()
                    .map_or_else(|| x.to_string(), naiad_core::jsnum::to_string),
                other => serde_json::to_string(other).unwrap_or_default(),
            };
            self.drop(where_, text, true);
        }
        c
    }
}

pub(crate) struct ElementPaint {
    pub fill: String,
    pub stroke: String,
    pub text: String,
}

pub(crate) struct BoundaryPaint {
    pub fill: String,
    pub stroke: String,
    pub text: Option<String>,
}

pub(crate) struct RelationPaint {
    pub stroke: String,
    pub head: String,
    /// The text colour and the label's background.
    pub text: Option<(String, String)>,
    /// A c4-beta `line:` key's dash.
    pub dash: Option<&'static str>,
}

/// c4-beta's legend: the text colour, and each row's swatch fill and stroke.
pub(crate) struct LegendPaint {
    pub text: String,
    pub rows: Vec<(String, String)>,
}

/// The paints a scene's items need, read before the root.
pub(crate) struct Paints {
    pub elements: HashMap<usize, ElementPaint>,
    pub boundaries: HashMap<usize, BoundaryPaint>,
    pub relations: HashMap<usize, RelationPaint>,
    pub title: Option<String>,
    pub legend: Option<LegendPaint>,
}

/// What a notation's scene is drawn as: the root's name, its sizing, its accessible texts, and
/// a relation's `<title>`.
pub(crate) struct View<'a> {
    pub name: &'static str,
    pub max_width: bool,
    pub acc_title: &'a str,
    pub acc_descr: &'a str,
    pub relation_title: &'a dyn Fn(usize) -> Option<String>,
}

fn named(name: &str, owner: &str) -> String {
    format!("${name} of {owner}")
}

/// The theme variable a kind's `part` (`bg` or `border`) is drawn with when the config sets no
/// colour for it: `c4<Group>BgColor` or `c4<Group>BorderColor`, the group being the kind's words
/// capitalised, without a `_db` or `_queue` suffix (a `_db` and a `_queue` kind take their
/// group's colours, as v12's defaults gave the three one colour).
fn palette_variable(kind: &str, part: &str) -> String {
    let base = kind
        .strip_suffix("_db")
        .or_else(|| kind.strip_suffix("_queue"))
        .unwrap_or(kind);
    let group: String = base
        .split('_')
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |f| {
                f.to_uppercase().collect::<String>() + chars.as_str()
            })
        })
        .collect();
    let suffix = if part == "bg" {
        "BgColor"
    } else {
        "BorderColor"
    };
    format!("c4{group}{suffix}")
}

fn paints(
    model: &C4Model,
    layout: &C4Layout,
    ctx: &RenderContext<'_>,
) -> (Paints, Option<Diagnostic>) {
    let mut colours = Colours::new(ctx.theme);
    let mut boundaries = HashMap::new();
    for b in &layout.boundaries {
        let bag = &model.boundaries[b.index];
        let bg = colours.checked_str(bag.field("bgColor"), named("bgColor", &bag.alias));
        let fill = bg.clone().unwrap_or_else(|| "none".to_owned());
        let stroke =
            match colours.checked_str(bag.field("borderColor"), named("borderColor", &bag.alias)) {
                Some(c) => c,
                None => colours.theme("c4BoundaryColor"),
            };
        let header = b.label.is_some() || b.type_.is_some() || b.descr.is_some();
        let text = header.then(|| colours.text_on(bg.as_deref(), "c4BoundaryColor"));
        boundaries.insert(b.index, BoundaryPaint { fill, stroke, text });
    }
    // Each kind's palette: a config key the author set wins; else the theme's colour for the kind.
    let mut palette: HashMap<&str, (String, String, Option<String>)> = HashMap::new();
    let mut elements = HashMap::new();
    for e in &layout.elements {
        let bag = &model.elements[e.index];
        let kind = bag.kind.as_str();
        if !palette.contains_key(kind) {
            let key_bg = format!("{kind}_bg_color");
            let chosen_bg =
                colours.checked_json(ctx.config.palette(&key_bg), format!("c4.{key_bg}"));
            let key_border = format!("{kind}_border_color");
            let chosen_border =
                colours.checked_json(ctx.config.palette(&key_border), format!("c4.{key_border}"));
            let bg = match &chosen_bg {
                Some(c) => c.clone(),
                None => colours.theme.color(&palette_variable(kind, "bg")),
            };
            let border = match chosen_border {
                Some(c) => c,
                None => colours.theme.color(&palette_variable(kind, "border")),
            };
            palette.insert(kind, (bg, border, chosen_bg));
        }
        let (bg, border, chosen_bg) = palette[kind].clone();
        let styled = colours.checked_str(bag.field("bgColor"), named("bgColor", &bag.alias));
        let fill = styled.clone().unwrap_or(bg);
        let stroke = colours
            .checked_str(bag.field("borderColor"), named("borderColor", &bag.alias))
            .unwrap_or(border);
        let text = match colours.checked_str(bag.field("fontColor"), named("fontColor", &bag.alias))
        {
            Some(t) => t,
            None => colours.element_text(styled.or(chosen_bg).as_deref()),
        };
        elements.insert(e.index, ElementPaint { fill, stroke, text });
    }
    let mut relations = HashMap::new();
    for r in &layout.relations {
        let bag = &model.relations[r.index];
        let owner = format!("{} -> {}", bag.from, bag.to);
        let stroke = match colours.checked_str(bag.field("lineColor"), named("lineColor", &owner)) {
            Some(c) => c,
            None => colours.theme("c4RelationColor"),
        };
        let given = colours.checked_str(bag.field("textColor"), named("textColor", &owner));
        let text = if r.label.is_some() || r.techn.is_some() {
            Some(given.unwrap_or_else(|| colours.theme("c4EdgeLabelColor")))
        } else {
            None
        };
        let head = colours.theme("textColor");
        let text = text.map(|t| (t, colours.theme("c4EdgeLabelBackground")));
        relations.insert(
            r.index,
            RelationPaint {
                stroke,
                head,
                text,
                dash: None,
            },
        );
    }
    let title = layout.title.as_ref().map(|_| colours.theme("c4TitleColor"));
    let warning = (!colours.dropped.is_empty()).then(|| {
        let _ = colours.dropped.iter().any(|d| d.config);
        Diagnostic::warning(
            C4_COLOR_INVALID,
            format!(
                "Not a colour, so the default is drawn instead: {}",
                colours
                    .dropped
                    .iter()
                    .map(|d| format!("{} {}", d.where_, d.value))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Range::default(),
        )
    });
    (
        Paints {
            elements,
            boundaries,
            relations,
            title,
            legend: None,
        },
        warning,
    )
}

struct Scene<'a> {
    w: SvgWriter,
    view: &'a View<'a>,
    paint: Paints,
    family: String,
}

/// Writes the C4 diagram as an SVG document; dropped colours warn into `warnings`.
pub fn render_c4(
    model: &C4Model,
    layout: &C4Layout,
    ctx: &RenderContext<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let (paint, warning) = paints(model, layout, ctx);
    warnings.extend(warning);
    let relation_title = |index: usize| {
        model.relations[index]
            .field("descr")
            .map(|d| naiad_core::preprocess::js_trim(d).to_owned())
            .filter(|d| !d.is_empty())
    };
    let view = View {
        name: "c4",
        max_width: ctx.config.use_max_width(),
        acc_title: naiad_core::preprocess::js_trim(&model.acc_title),
        acc_descr: naiad_core::preprocess::js_trim(&model.acc_descr),
        relation_title: &relation_title,
    };
    draw_scene(&view, layout, paint, ctx.theme, ctx.id)
}

/// Writes a c4-beta diagram as an SVG document; style colours it drops warn into `warnings`.
pub fn render_c4_beta(
    model: &crate::C4BetaModel,
    layout: &C4Layout,
    ctx: &RenderContext<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let (paint, warning) = crate::beta::beta_paints(model, layout, Colours::new(ctx.theme));
    warnings.extend(warning);
    let view = View {
        name: "c4beta",
        max_width: ctx.config.beta.use_max_width(),
        acc_title: naiad_core::preprocess::js_trim(&model.acc_title),
        acc_descr: naiad_core::preprocess::js_trim(&model.acc_descr),
        relation_title: &|_| None,
    };
    draw_scene(&view, layout, paint, ctx.theme, ctx.id)
}

/// Writes the document for a laid-out scene and the paints its items need (read before the
/// root). Legacy C4 and c4-beta both end here.
pub(crate) fn draw_scene(
    view: &View<'_>,
    layout: &C4Layout,
    paint: Paints,
    theme: &Theme,
    id: &str,
) -> String {
    let family = theme.value("fontFamily");
    let mut scene = Scene {
        w: SvgWriter::with_line_hops(theme.line_hops()),
        view,
        paint,
        family,
    };
    let width = layout.width.ceil().max(1.0);
    let height = layout.height.ceil().max(1.0);
    let font = theme.font();
    let class = format!("mermaid-{}", view.name);
    open_root(
        &mut scene.w,
        &Root {
            class: &class,
            roledescription: view.name,
            view_box: [0.0, 0.0, width, height],
            use_max_width: view.max_width,
            id,
            title: view.acc_title,
            desc: view.acc_descr,
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    if let (Some(title), Some(fill)) = (&layout.title, scene.paint.title.clone()) {
        draw_text(&mut scene, title, "c4-title", &fill, None);
    }
    if !layout.boundaries.is_empty() {
        scene.w.open("g", &[("class", s("c4-boundaries"))]);
        for b in &layout.boundaries {
            draw_boundary(&mut scene, b);
        }
        scene.w.close();
    }
    if !layout.elements.is_empty() {
        scene.w.open("g", &[("class", s("c4-elements"))]);
        for e in &layout.elements {
            draw_element(&mut scene, e);
        }
        scene.w.close();
    }
    if !layout.relations.is_empty() {
        scene.w.open("g", &[("class", s("c4-relations"))]);
        for r in &layout.relations {
            draw_relation(&mut scene, r);
        }
        scene.w.close();
    }
    draw_legend(&mut scene, layout);
    scene.w.close();
    scene.w.finish()
}

/// c4-beta's legend: `g.c4-legend` with its heading and, per row, a swatch and text.
fn draw_legend(scene: &mut Scene<'_>, layout: &C4Layout) {
    let (Some(legend), Some(paint)) = (&layout.legend, scene.paint.legend.take()) else {
        return;
    };
    scene.w.open("g", &[("class", s("c4-legend"))]);
    draw_text(scene, &legend.title, "c4-legend-title", &paint.text, None);
    for (row, (fill, stroke)) in legend.rows.iter().zip(&paint.rows) {
        let b = row.swatch;
        scene.w.leaf(
            "rect",
            &[
                ("class", s("c4-legend-swatch")),
                ("x", n(b.x)),
                ("y", n(b.y)),
                ("width", n(b.width)),
                ("height", n(b.height)),
                ("fill", s(fill.as_str())),
                ("stroke", s(stroke.as_str())),
                ("stroke-width", n(ELEMENT_STROKE)),
            ],
        );
        draw_text(scene, &row.label, "c4-legend-label", &paint.text, None);
    }
    scene.w.close();
}

/// The font attributes of a label, beside the root's family.
fn font_attrs(scene: &Scene<'_>, label: &Placed) -> [Attr; 3] {
    let font = &label.font;
    let family = if font.family == scene.family {
        None
    } else {
        check_style(&[format!("font-family:{}", font.family)], &mut Vec::new())
            .text
            .get("font-family")
            .cloned()
    };
    let weight = if font.weight >= 700.0 {
        s("bold")
    } else if font.weight != 400.0 {
        s(naiad_core::jsnum::to_string(font.weight))
    } else {
        None
    };
    [
        ("font-family", family),
        ("font-size", n(font.size)),
        ("font-weight", weight),
    ]
}

/// A label as a `<text>`, centred in its box.
fn draw_text(
    scene: &mut Scene<'_>,
    label: &Placed,
    class: &'static str,
    fill: &str,
    data_id: Option<&str>,
) {
    let [family, size, weight] = font_attrs(scene, label);
    scene.w.label(
        &label.text,
        label.x + label.width / 2.0,
        label.y + label.height / 2.0,
        &[
            ("class", s(class)),
            ("data-id", data_id.and_then(s_ref)),
            ("fill", s(fill)),
            family,
            size,
            weight,
        ],
    );
}

fn s_ref(v: &str) -> Option<Value> {
    s(v)
}

fn draw_boundary(scene: &mut Scene<'_>, b: &BoundaryOut) {
    let alias = b.alias.clone();
    let p = &scene.paint.boundaries[&b.index];
    let (fill, stroke, text) = (p.fill.clone(), p.stroke.clone(), p.text.clone());
    let (cls, dash) = if b.node_kind {
        ("c4-boundary c4-deployment-node", None)
    } else {
        ("c4-boundary", s(BOUNDARY_DASH))
    };
    scene.w.open(
        "g",
        &[
            ("class", s(cls)),
            ("data-id", s(alias.as_str())),
            ("data-ast", s(b.ast.as_str())),
        ],
    );
    scene.w.leaf(
        "rect",
        &[
            ("x", n(b.r#box.x)),
            ("y", n(b.r#box.y)),
            ("width", n(b.r#box.width)),
            ("height", n(b.r#box.height)),
            ("rx", n(m::BOUNDARY_RADIUS)),
            ("fill", s(fill)),
            ("stroke", s(stroke)),
            ("stroke-width", n(BOUNDARY_STROKE)),
            ("stroke-dasharray", dash),
        ],
    );
    if let Some(fill) = text {
        for (label, cls) in [
            (&b.label, "c4-boundary-label"),
            (&b.type_, "c4-boundary-type"),
            (&b.descr, "c4-boundary-descr"),
        ] {
            if let Some(l) = label {
                draw_text(scene, l, cls, &fill, Some(&alias));
            }
        }
    }
    scene.w.close();
}

/// v12's element classes: `node c4-shape c4-<kind>`, and `c4-external` for an external kind.
fn element_class(kind: &str) -> String {
    let ext = if is_external(kind) {
        " c4-external"
    } else {
        ""
    };
    format!("node c4-shape c4-{kind}{ext}")
}

fn draw_element(scene: &mut Scene<'_>, e: &ElementOut) {
    let p = &scene.paint.elements[&e.index];
    let (fill, stroke, text) = (p.fill.clone(), p.stroke.clone(), p.text.clone());
    scene.w.open(
        "g",
        &[
            ("class", s(element_class(&e.kind))),
            ("data-id", s(e.alias.as_str())),
            ("data-ast", s(e.ast.as_str())),
        ],
    );
    draw_shape(&mut scene.w, e, &fill, &stroke);
    scene.w.open(
        "g",
        &[("class", s("label")), ("data-id", s(e.alias.as_str()))],
    );
    for (label, cls) in [
        (&e.name, "c4-name"),
        (&e.type_, "c4-type"),
        (&e.descr, "c4-descr"),
    ] {
        if let Some(l) = label {
            draw_text(scene, l, cls, &text, None);
        }
    }
    scene.w.close();
    scene.w.close();
}

/// Draws an element's shape filling its box.
fn draw_shape(w: &mut SvgWriter, e: &ElementOut, fill: &str, stroke: &str) {
    let crate::layout::Rect {
        x,
        y,
        width: ww,
        height: hh,
    } = e.r#box;
    let outline = |rest: &[Attr]| -> Vec<Attr> {
        let mut a: Vec<Attr> = vec![
            ("class", s("label-container")),
            ("stroke", s(stroke)),
            ("stroke-width", n(ELEMENT_STROKE)),
            ("fill", s(fill)),
        ];
        a.extend_from_slice(rest);
        a
    };
    let inner = |d: String| -> Vec<Attr> {
        vec![
            ("stroke", s(stroke)),
            ("stroke-width", n(ELEMENT_STROKE)),
            ("fill", s("none")),
            ("d", s(d)),
        ]
    };
    match e.shape {
        Form::Rounded => w.outline(
            "node",
            "rect",
            &outline(&[
                ("x", n(x)),
                ("y", n(y)),
                ("width", n(ww)),
                ("height", n(hh)),
                ("rx", n(m::SHAPE_RADIUS)),
            ]),
        ),
        Form::Person => {
            let (head, body) = crate::shapes::person_parts(x, y, ww, hh, true);
            w.outline(
                "node",
                "rect",
                &outline(&[
                    ("x", n(body.x)),
                    ("y", n(body.y)),
                    ("width", n(body.width)),
                    ("height", n(body.height)),
                    ("rx", n(m::SHAPE_RADIUS)),
                ]),
            );
            w.outline(
                "node",
                "circle",
                &outline(&[("cx", n(head.cx)), ("cy", n(head.cy)), ("r", n(head.r))]),
            );
        }
        Form::Cyl => {
            let rx = ww / 2.0;
            let ry = js_min(cap_ry(ww), hh / 2.0);
            let b = Barrel {
                left: x,
                right: x + ww,
                top: y + ry,
                bottom: y + hh - ry,
                rx,
                ry,
            };
            w.outline("node", "path", &outline(&[("d", s(cylinder_path(&b)))]));
            w.outline("divider", "path", &inner(cylinder_rim(&b, 0.0)));
        }
        Form::HCyl => {
            let ry = hh / 2.0;
            let rx = js_min(queue_rx(hh), ww / 2.0);
            let b = Barrel {
                left: x + rx,
                right: x + ww - rx,
                top: y,
                bottom: y + hh,
                rx,
                ry,
            };
            w.outline("node", "path", &outline(&[("d", s(queue_path(&b)))]));
            w.outline("divider", "path", &inner(queue_rim(&b)));
        }
        Form::FrRect => {
            w.outline(
                "node",
                "rect",
                &outline(&[
                    ("x", n(x)),
                    ("y", n(y)),
                    ("width", n(ww)),
                    ("height", n(hh)),
                ]),
            );
            let left = x + m::FRAME_INSET;
            let right = x + ww - m::FRAME_INSET;
            let d = segments(&[left, y, left, y + hh, right, y, right, y + hh]);
            w.outline("divider", "path", &inner(d));
        }
        Form::Frame | Form::PersonBox | Form::Header => {}
    }
}

/// The relation's kind as its class names it: v12's, else `rel`.
fn kind_of(kind: &str) -> &str {
    if C4_RELATION_KINDS.contains(&kind) {
        kind
    } else {
        "rel"
    }
}

fn draw_relation(scene: &mut Scene<'_>, rel: &RelationOut) {
    let p = &scene.paint.relations[&rel.index];
    let (stroke, head, text, dash) = (p.stroke.clone(), p.head.clone(), p.text.clone(), p.dash);
    let data_id = format!("{}->{}", rel.from, rel.to);
    scene.w.open(
        "g",
        &[
            ("class", s("c4-relation")),
            ("data-id", s(data_id.as_str())),
        ],
    );
    if let Some(descr) = (scene.view.relation_title)(rel.index) {
        scene.w.open("title", &[]);
        scene.w.text(&descr);
        scene.w.close();
    }
    // Plain in every look, and where line hops find it.
    scene.w.plain_edge(&[
        ("class", s(format!("c4-rel c4-rel-{}", kind_of(&rel.kind)))),
        ("data-id", s(data_id.as_str())),
        ("data-ast", s(rel.ast.as_str())),
        ("d", s(line_path(rel))),
        ("fill", s("none")),
        ("stroke", s(stroke.as_str())),
        ("stroke-width", n(RELATION_STROKE)),
        ("stroke-dasharray", dash.and_then(s_ref)),
    ]);
    if rel.start_arrow {
        arrowhead(&mut scene.w, rel.start, &head);
    }
    if rel.end_arrow {
        arrowhead(&mut scene.w, rel.end, &head);
    }
    let lines: Vec<&Placed> = [&rel.label, &rel.techn]
        .into_iter()
        .filter_map(Option::as_ref)
        .collect();
    if let (Some((fill, bkg)), Some(b), Some(first)) = (text, rel.label_box, lines.first()) {
        let mut attrs = Attrs::new().with("fill", Value::Str(fill));
        for (name, v) in font_attrs(scene, first) {
            if let Some(v) = v {
                attrs = attrs.with(name, v);
            }
        }
        edge_label(
            &mut scene.w,
            &stacked(&lines),
            (b.x + b.width / 2.0, b.y + b.height / 2.0),
            &data_id,
            &TagPaint {
                fill: Some(Value::Str(bkg)),
                stroke: Some(Value::Str(stroke)),
                text: &attrs,
                patch: PX_BUILDER.label_patch,
            },
        );
    }
    scene.w.close();
}

/// The label and `[techn]` as one block, each line centred as when they were drawn apart.
fn stacked(parts: &[&Placed]) -> LabelBox {
    let first = &parts[0].text;
    let mut baselines = Vec::new();
    let mut top = 0.0;
    let mut lines = Vec::new();
    for p in parts {
        let t = &p.text;
        for i in 0..t.lines.len() {
            baselines.push(top + t.baseline_of(i));
        }
        top += t.height;
        lines.extend(t.lines.iter().cloned());
    }
    let grown = parts.iter().any(|p| p.text.baselines.is_some());
    LabelBox {
        lines,
        indents: Vec::new(),
        widths: Vec::new(),
        width: parts
            .iter()
            .map(|p| p.text.width)
            .fold(f64::NEG_INFINITY, js_max),
        height: top,
        line_height: first.line_height,
        baseline: first.baseline,
        left: false,
        baselines: grown.then_some(baselines),
        nested_link: None,
    }
}

/// The line, from outline to outline, stopped under the arrowheads at its ends.
fn line_path(rel: &RelationOut) -> String {
    let trim = |a: bool| if a { ARROW_LENGTH } else { 0.0 };
    let mut path = PathBuilder::new();
    for c in relation_path(
        &rel.points,
        rel.controls.as_ref(),
        rel.route == "loop",
        rel.start,
        rel.end,
        trim(rel.start_arrow),
        trim(rel.end_arrow),
    ) {
        path = match c {
            Cmd::Q(x1, y1, x, y) => path.quad_to(x1, y1, x, y),
            Cmd::C(x1, y1, x2, y2, x, y) => path.curve_to(x1, y1, x2, y2, x, y),
            Cmd::M(x, y) => path.move_to(x, y),
            Cmd::L(x, y) => path.line_to(x, y),
        };
    }
    path.done()
}

/// v12's arrowhead inline: its tip on the outline at `end`, pointing the way the end does.
fn arrowhead(w: &mut SvgWriter, end: End, fill: &str) {
    let half = ARROW_WIDTH / 2.0;
    let bx = end.x - end.dx * ARROW_LENGTH;
    let by = end.y - end.dy * ARROW_LENGTH;
    let d = PathBuilder::new()
        .move_to(end.x, end.y)
        .line_to(bx - end.dy * half, by + end.dx * half)
        .line_to(bx + end.dy * half, by - end.dx * half)
        .close()
        .done();
    w.leaf(
        "path",
        &[
            ("class", s("marker")),
            ("d", s(d)),
            ("fill", s(fill)),
            ("stroke", s("none")),
        ],
    );
}
