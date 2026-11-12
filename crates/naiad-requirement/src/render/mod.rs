// Ported from @mermaid-js/diagram-requirement 13.0.0-alpha.1, `src/render/render.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out requirement diagram: the relation lines and
//! their markers, their labels, the boxes, then the front-matter title.

pub(crate) mod markers;
pub(crate) mod route;

use std::collections::HashMap;

use naiad_core::layout::{LayoutModelEdge, LayoutModelNode};
use naiad_core::preprocess::js_trim;
use naiad_core::svg::{Attrs, PathBuilder, SvgWriter, Value, translate};
use naiad_core::text::LabelBox;
use naiad_core::theme::Theme;

use crate::layout::{BoxView, Prepared, RelationView, RequirementLayout, metrics as m};
use crate::model::RequirementModel;
use markers::{End, draw_marker};
use route::{Curve, route_path};

fn cls(names: &[String]) -> String {
    let mut out = String::new();
    for n in names {
        let c: String = n
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if !c.is_empty() {
            out.push(' ');
            out.push_str(&c);
        }
    }
    out
}

fn s(v: impl Into<String>) -> Value {
    Value::Str(v.into())
}

fn n(v: f64) -> Value {
    Value::Num(v)
}

struct Slot {
    id: String,
    stroke: String,
    fill: Option<String>,
}

struct BoxPaint {
    fill: String,
    stroke: String,
    stroke_width: String,
    text: String,
    shadow: Option<String>,
    lift: f64,
}

struct Paint {
    font: String,
    font_size: String,
    boxes: BoxPaint,
    line: Option<(String, String)>,
    label: Option<(String, String)>,
    title: Option<String>,
    border: Vec<String>,
    bkg: Vec<String>,
}

impl Paint {
    /// Per-box palette colour: on only when the theme carries a `borderColorArray`.
    fn slot_of(&self, n: usize) -> Option<Slot> {
        if self.border.is_empty() {
            return None;
        }
        let slot = n % self.border.len();
        Some(Slot {
            id: format!("color-{slot}"),
            stroke: self.border[slot].clone(),
            fill: (!self.bkg.is_empty()).then(|| self.bkg[n % self.bkg.len()].clone()),
        })
    }
}

/// Every theme variable the body uses, looked up before the root is written, in upstream's
/// order (the root `style` declares them in that order).
fn paints(theme: &Theme, p: &Prepared<'_>) -> Paint {
    let relations = !p.relations.is_empty();
    let font = theme.font();
    let font_size = theme.length("fontSize");
    let boxes = BoxPaint {
        fill: theme.color("requirementBackground"),
        stroke: theme.outline("requirementBorderColor"),
        stroke_width: theme.length("requirementBorderSize"),
        text: theme.color("requirementTextColor"),
        shadow: (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow")),
        lift: if theme.gradient() {
            m::DIVIDER_LIFT
        } else {
            0.0
        },
    };
    let line = relations.then(|| {
        (
            theme.color("relationColor"),
            theme.length("relationStrokeWidth"),
        )
    });
    let label = relations.then(|| {
        (
            theme.color("relationLabelBackground"),
            theme.color("relationLabelColor"),
        )
    });
    let title = p.title.as_ref().map(|_| theme.color("textColor"));
    let border = theme.palette("borderColorArray");
    let bkg = theme.palette("bkgColorArray");
    Paint {
        font,
        font_size,
        boxes,
        line,
        label,
        title,
        border,
        bkg,
    }
}

/// How a render runs.
pub struct RenderContext<'a> {
    /// The theme the styles come from.
    pub theme: &'a Theme,
    /// `requirement.useMaxWidth`.
    pub use_max_width: bool,
    /// The SVG element's id, which scopes the styles.
    pub id: &'a str,
}

struct Scene<'a, 'b> {
    w: SvgWriter,
    p: &'b Prepared<'a>,
    ctx: &'b RenderContext<'b>,
    paint: Paint,
    nodes: HashMap<&'b str, &'b LayoutModelNode>,
    edges: HashMap<&'b str, &'b LayoutModelEdge>,
}

struct Frame {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    title: Option<(f64, f64)>,
}

/// v12 writes the title centred over the drawing with its baseline `TITLE_MARGIN` above the
/// layout's origin, then fits the viewBox to everything with 8 around it.
fn frame_of(width: f64, height: f64, title: Option<&LabelBox>) -> Frame {
    let w = width.max(1.0);
    let h = height.max(1.0);
    let Some(t) = title else {
        return Frame {
            x: 0.0,
            y: 0.0,
            width: w,
            height: h,
            title: None,
        };
    };
    let cx = width / 2.0;
    let top = -m::TITLE_MARGIN - t.baseline;
    let pad = m::VIEW_BOX_PADDING;
    let x0 = 0.0f64.min(cx - t.width / 2.0 - pad);
    let x1 = w.max(cx + t.width / 2.0 + pad);
    let y0 = 0.0f64.min(top - pad);
    Frame {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: h - y0,
        title: Some((cx, top + t.height / 2.0)),
    }
}

/// Writes the whole `<svg>` document for a laid-out requirement diagram.
pub fn render_requirement(
    model: &RequirementModel,
    laid: &RequirementLayout<'_>,
    ctx: &RenderContext<'_>,
) -> String {
    let p = &laid.prepared;
    let paint = paints(ctx.theme, p);
    let mut sc = Scene {
        w: SvgWriter::with_line_hops(ctx.theme.line_hops()),
        p,
        ctx,
        paint,
        nodes: laid
            .model
            .nodes
            .iter()
            .map(|b| (b.id.as_str(), b))
            .collect(),
        edges: laid
            .model
            .edges
            .iter()
            .map(|r| (r.id.as_str(), r))
            .collect(),
    };
    let frame = frame_of(laid.model.width, laid.model.height, p.title.as_ref());
    open_root(&mut sc, model, &frame);
    sc.w.open(
        "g",
        &[("class", Some(s("edgePaths"))), ("fill", Some(s("none")))],
    );
    for r in &p.relations {
        draw_relation(&mut sc, r);
    }
    sc.w.close();
    sc.w.open("g", &[("class", Some(s("edgeLabels")))]);
    for r in &p.relations {
        draw_relation_label(&mut sc, r);
    }
    sc.w.close();
    let text = sc.paint.boxes.text.clone();
    sc.w.open("g", &[("class", Some(s("nodes"))), ("fill", Some(s(text)))]);
    for view in &p.boxes {
        draw_box(&mut sc, view);
    }
    sc.w.close();
    if let (Some(t), Some((x, y))) = (&p.title, frame.title) {
        let attrs = Attrs::new()
            .with("class", s("requirementDiagramTitleText"))
            .with("fill", sc.paint.title.clone().map(Value::Str));
        sc.w.label(t, x, y, &attrs);
    }
    sc.w.close();
    sc.w.finish()
}

fn open_root(sc: &mut Scene<'_, '_>, model: &RequirementModel, frame: &Frame) {
    let x = frame.x.floor();
    let y = frame.y.floor();
    let width = ((frame.x + frame.width).ceil() - x).max(1.0);
    let height = ((frame.y + frame.height).ceil() - y).max(1.0);
    naiad_core::svg::open_root(
        &mut sc.w,
        &naiad_core::svg::Root {
            class: "mermaid-requirement requirementDiagram",
            roledescription: "requirement",
            view_box: [x, y, width, height],
            use_max_width: sc.ctx.use_max_width,
            id: sc.ctx.id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme: sc.ctx.theme,
            font_family: &sc.paint.font,
            font_size: Some(&sc.paint.font_size),
        },
    );
}

fn draw_relation(sc: &mut Scene<'_, '_>, r: &RelationView<'_>) {
    let Some(route) = sc.edges.get(r.id.as_str()).copied() else {
        return;
    };
    if route.points.len() < 2 {
        return;
    }
    let Some((stroke, width)) = sc.paint.line.clone() else {
        return;
    };
    // A self-loop's legs are short: rounded corners, whatever the curve.
    let curve = if r.source == r.target {
        Curve::Rounded
    } else {
        sc.p.curve
    };
    let path = route_path(&route.points, curve, 0.0, 0.0);
    let attrs = Attrs::new()
        .with(
            "class",
            s(format!(
                "edge-thickness-normal edge-pattern-{} relationshipLine",
                if r.contains { "solid" } else { "dashed" }
            )),
        )
        .with("data-id", s(r.data_id.clone()))
        .with("data-ast", s(r.id.clone()))
        .with("d", s(path.d.clone()))
        .with("stroke", s(stroke.clone()))
        .with("stroke-width", s(width))
        .with("stroke-dasharray", (!r.contains).then(|| s(m::DASH)));
    sc.w.outline("edge", "path", &attrs);
    let end = if r.contains {
        End {
            x: path.sx,
            y: path.sy,
            ux: -path.sdx,
            uy: -path.sdy,
        }
    } else {
        End {
            x: path.ex,
            y: path.ey,
            ux: -path.edx,
            uy: -path.edy,
        }
    };
    if let Some(g) = sc.p.markers {
        draw_marker(&mut sc.w, r.contains, &end, &stroke, g, &r.data_id);
    }
}

fn draw_relation_label(sc: &mut Scene<'_, '_>, r: &RelationView<'_>) {
    let Some(at) = sc.edges.get(r.id.as_str()).and_then(|e| e.label) else {
        return;
    };
    if r.label.width == 0.0 {
        return;
    }
    let Some((fill, text)) = sc.paint.label.clone() else {
        return;
    };
    let lw = r.label.width + 2.0 * m::LABEL_PAD;
    sc.w.open(
        "g",
        &[
            ("class", Some(s("edgeLabel"))),
            ("data-id", Some(s(r.data_id.clone()))),
        ],
    );
    let rect = Attrs::new()
        .with("class", s("labelBkg"))
        .with("x", n(at.x - lw / 2.0))
        .with("y", n(at.y - r.label.height / 2.0))
        .with("width", n(lw))
        .with("height", n(r.label.height))
        .with("fill", s(fill));
    sc.w.leaf("rect", &rect);
    sc.w.label(&r.label, at.x, at.y, &Attrs::new().with("fill", s(text)));
    sc.w.close();
}

fn draw_box(sc: &mut Scene<'_, '_>, view: &BoxView<'_>) {
    let Some(placed) = sc.nodes.get(view.id.as_str()).copied() else {
        return;
    };
    let slot = sc.paint.slot_of(view.item.slot);
    let bp = &sc.paint.boxes;
    let shape = &view.style.shape;
    let head = Attrs::new()
        .with("class", s(format!("node{}", cls(&view.item.classes))))
        .with("data-id", s(view.item.name.clone()))
        .with("data-ast", s(view.id.clone()))
        .with("data-color-id", slot.as_ref().map(|x| s(x.id.clone())))
        .with("transform", s(translate(placed.x, placed.y)));
    sc.w.open("g", &head);
    let left = -view.width / 2.0;
    let top = -view.height / 2.0;
    // The author's `style` / `classDef` wins over the palette (spread after).
    let outline = Attrs::new()
        .with(
            "fill",
            s(slot
                .as_ref()
                .and_then(|x| x.fill.clone())
                .unwrap_or_else(|| bp.fill.clone())),
        )
        .with(
            "stroke",
            s(slot
                .as_ref()
                .map_or_else(|| bp.stroke.clone(), |x| x.stroke.clone())),
        )
        .with("stroke-width", s(bp.stroke_width.clone()))
        .spread(shape);
    let rect = Attrs::new()
        .with("class", s("basic label-container outer-path"))
        .with("x", n(left))
        .with("y", n(top))
        .with("width", n(view.width))
        .with("height", n(view.height))
        .with("filter", bp.shadow.clone().map(Value::Str))
        .spread(&outline);
    let lift = if outline.str("stroke") == Some(bp.stroke.as_str()) {
        bp.lift
    } else {
        0.0
    };
    sc.w.outline("node", "rect", &rect);
    let ink = shape
        .str("fill")
        .filter(|f| !f.is_empty())
        .and_then(|f| sc.ctx.theme.ink(f));
    let text = Attrs::new()
        .with("fill", ink.map(s))
        .spread(&view.style.text);
    for line in &view.lines {
        let mut label = line.label.clone();
        if !line.centred {
            label.left = true;
        }
        let attrs = Attrs::new()
            .with("class", s(format!("label {}", line.part.class())))
            .spread(&text);
        sc.w.label(
            &label,
            left + line.x + label.width / 2.0,
            top + line.y + label.height / 2.0,
            &attrs,
        );
    }
    if let Some(divider) = view.divider {
        let y = top + divider;
        let rule = PathBuilder::new()
            .move_to(left, y)
            .line_to(left + view.width, y - lift)
            .done();
        sc.w.open("g", &[("class", Some(s("divider")))]);
        let get = |k: &str| outline.get(k).cloned();
        let attrs = Attrs::new()
            .with("d", s(rule))
            .with("fill", s("none"))
            .with("stroke", get("stroke"))
            .with("stroke-width", get("stroke-width"))
            .with("stroke-dasharray", get("stroke-dasharray"))
            .with("stroke-opacity", get("stroke-opacity"))
            .with("opacity", get("opacity"));
        sc.w.outline("divider", "path", &attrs);
        sc.w.close();
    }
    sc.w.close();
}
