// Ported from @mermaid-js/diagram-c4 13.0.0-alpha.4, `src/render/render.ts`,
// `src/render/paint.ts`, `src/render/shapes.ts`, `src/render/relations.ts`,
// `src/render/text.ts` and `src/render/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out C4 diagram: the title, then `g.c4-boundaries`,
//! `g.c4-elements` and `g.c4-relations`, with v12's class names.

use std::collections::HashMap;

use naiad_core::svg::{
    Attr, Attrs, PathBuilder, Root, SvgWriter, Value, check_color, check_css_color, check_style,
    open_root,
};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};
use serde_json::Value as Json;

use crate::config::{C4Config, default_color};
use crate::layout::{BoundaryOut, C4Layout, ElementOut, Placed, RelationOut};
use crate::model::{C4_RELATION_KINDS, C4Model, is_external};
use crate::shapes::{Cmd, End, Form, cap_ry, js_max, js_min, m, queue_rx, relation_path};
use naiad_core::layout::units::PX_BUILDER;
use naiad_core::shared::graph::{TagPaint, edge_label};
use naiad_core::text::LabelBox;
use naiad_core::shared::shapes::kit::{
    Barrel, cylinder_path, cylinder_rim, queue_path, queue_rim, segments,
};

/// The code of the warning for colours the render drops.
pub const C4_COLOR_INVALID: &str = "C4_COLOR_INVALID";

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
struct Colours<'a> {
    theme: &'a Theme,
    dropped: Vec<Dropped>,
    read: HashMap<&'static str, String>,
}

impl Colours<'_> {
    fn theme(&mut self, name: &'static str) -> String {
        if let Some(p) = self.read.get(name) {
            return p.clone();
        }
        let p = self.theme.color(name);
        self.read.insert(name, p.clone());
        p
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

struct ElementPaint {
    fill: String,
    stroke: String,
    text: String,
}

struct BoundaryPaint {
    fill: String,
    stroke: String,
    text: Option<String>,
}

struct RelationPaint {
    stroke: String,
    head: String,
    text: Option<(String, String)>,
}

struct Paints {
    elements: HashMap<usize, ElementPaint>,
    boundaries: HashMap<usize, BoundaryPaint>,
    relations: HashMap<usize, RelationPaint>,
    title: Option<String>,
}

fn named(name: &str, owner: &str) -> String {
    format!("${name} of {owner}")
}

fn default_paint(key: &str) -> String {
    check_color(default_color(key)).unwrap_or_else(|| default_color(key).to_owned())
}

fn paints(
    model: &C4Model,
    layout: &C4Layout,
    ctx: &RenderContext<'_>,
) -> (Paints, Option<Diagnostic>) {
    let mut colours = Colours {
        theme: ctx.theme,
        dropped: Vec::new(),
        read: HashMap::new(),
    };
    let mut boundaries = HashMap::new();
    for b in &layout.boundaries {
        let bag = &model.boundaries[b.index];
        let fill = colours
            .checked_str(bag.field("bgColor"), named("bgColor", &bag.alias))
            .unwrap_or_else(|| "none".to_owned());
        let stroke =
            match colours.checked_str(bag.field("borderColor"), named("borderColor", &bag.alias)) {
                Some(c) => c,
                None => colours.theme("c4BoundaryColor"),
            };
        let header = b.label.is_some() || b.type_.is_some() || b.descr.is_some();
        let text = header.then(|| colours.theme("c4BoundaryColor"));
        boundaries.insert(b.index, BoundaryPaint { fill, stroke, text });
    }
    let mut palette: HashMap<&str, (String, String)> = HashMap::new();
    let mut elements = HashMap::new();
    for e in &layout.elements {
        let bag = &model.elements[e.index];
        let kind = bag.kind.as_str();
        if !palette.contains_key(kind) {
            let mut paint = |part: &str| {
                let key = format!("{kind}_{part}_color");
                colours
                    .checked_json(ctx.config.palette(&key), format!("c4.{key}"))
                    .unwrap_or_else(|| default_paint(&key))
            };
            let got = (paint("bg"), paint("border"));
            palette.insert(kind, got);
        }
        let (bg, border) = palette[kind].clone();
        let fill = colours
            .checked_str(bag.field("bgColor"), named("bgColor", &bag.alias))
            .unwrap_or(bg);
        let stroke = colours
            .checked_str(bag.field("borderColor"), named("borderColor", &bag.alias))
            .unwrap_or(border);
        let text = colours
            .checked_str(bag.field("fontColor"), named("fontColor", &bag.alias))
            .unwrap_or_else(|| "#FFFFFF".to_owned());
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
            Some(given.unwrap_or_else(|| colours.theme("c4RelationColor")))
        } else {
            None
        };
        let head = colours.theme("textColor");
        let text = text.map(|t| (t, colours.theme("background")));
        relations.insert(r.index, RelationPaint { stroke, head, text });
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
        },
        warning,
    )
}

struct Scene<'a> {
    w: SvgWriter,
    model: &'a C4Model,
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
    let family = ctx.theme.value("fontFamily");
    let mut scene = Scene {
        w: SvgWriter::new(),
        model,
        paint,
        family,
    };
    let width = layout.width.ceil().max(1.0);
    let height = layout.height.ceil().max(1.0);
    let font = ctx.theme.font();
    open_root(
        &mut scene.w,
        &Root {
            class: "mermaid-c4",
            roledescription: "c4",
            view_box: [0.0, 0.0, width, height],
            use_max_width: ctx.config.use_max_width(),
            id: ctx.id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
            theme: ctx.theme,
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
    scene.w.close();
    scene.w.finish()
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
    let bag = &scene.model.boundaries[b.index];
    let alias = bag.alias.clone();
    let p = &scene.paint.boundaries[&b.index];
    let (fill, stroke, text) = (p.fill.clone(), p.stroke.clone(), p.text.clone());
    let (cls, dash) = if bag.node_kind.is_some() {
        ("c4-boundary c4-deployment-node", None)
    } else {
        ("c4-boundary", s(BOUNDARY_DASH))
    };
    scene.w.open(
        "g",
        &[
            ("class", s(cls)),
            ("data-id", s(alias.as_str())),
            ("data-ast", s(bag.ast.as_str())),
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
    let bag = &scene.model.elements[e.index];
    let p = &scene.paint.elements[&e.index];
    let (fill, stroke, text) = (p.fill.clone(), p.stroke.clone(), p.text.clone());
    scene.w.open(
        "g",
        &[
            ("class", s(element_class(&bag.kind))),
            ("data-id", s(bag.alias.as_str())),
            ("data-ast", s(bag.ast.as_str())),
        ],
    );
    draw_shape(&mut scene.w, e, &fill, &stroke);
    scene.w.open(
        "g",
        &[("class", s("label")), ("data-id", s(bag.alias.as_str()))],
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
                    ("x", n(body.x0)),
                    ("y", n(body.y0)),
                    ("width", n(ww)),
                    ("height", n(body.y1 - body.y0)),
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
        Form::Frame | Form::PersonBox => {}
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
    let bag = &scene.model.relations[rel.index];
    let p = &scene.paint.relations[&rel.index];
    let (stroke, head, text) = (p.stroke.clone(), p.head.clone(), p.text.clone());
    let data_id = format!("{}->{}", bag.from, bag.to);
    scene.w.open(
        "g",
        &[
            ("class", s("c4-relation")),
            ("data-id", s(data_id.as_str())),
        ],
    );
    if let Some(descr) = bag.field("descr") {
        let descr = naiad_core::preprocess::js_trim(descr);
        if !descr.is_empty() {
            scene.w.open("title", &[]);
            scene.w.text(descr);
            scene.w.close();
        }
    }
    // Plain in every look, and where line hops find it.
    scene.w.plain_edge(
        &[
            ("class", s(format!("c4-rel c4-rel-{}", kind_of(&bag.kind)))),
            ("data-id", s(data_id.as_str())),
            ("data-ast", s(bag.ast.as_str())),
            ("d", s(line_path(rel))),
            ("fill", s("none")),
            ("stroke", s(stroke.as_str())),
            ("stroke-width", n(RELATION_STROKE)),
        ],
    );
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
