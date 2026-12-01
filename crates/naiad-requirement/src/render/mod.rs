// Ported from @mermaid-js/diagram-requirement 13.0.0-alpha.1, `src/render/render.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out requirement diagram: the relation lines and
//! their markers, their labels, the boxes, then the front-matter title.

pub(crate) mod markers;

use std::collections::HashMap;

use naiad_core::layout::{LayoutModelEdge, LayoutModelNode};
use naiad_core::preprocess::js_trim;
use naiad_core::svg::{Attrs, PathBuilder, SvgWriter, Value, translate};
use naiad_core::theme::Theme;

use crate::layout::{BoxView, Prepared, RelationView, RequirementLayout, metrics as m};
use crate::model::RequirementModel;
use markers::{End, draw_marker};
use naiad_core::shared::document::{
    Palette, PaletteSlot, palette_slots, title_at, titled_view_box,
};
use naiad_core::shared::graph::{TagPaint, edge_label};
use naiad_core::shared::route::{Curve, route_path};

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
    palette: Palette,
}

impl Paint {
    /// Per-box palette colour: on only when the theme carries a `borderColorArray`.
    fn slot_of(&self, n: usize) -> Option<PaletteSlot> {
        self.palette.slot(n)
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
    let palette = palette_slots(theme, false);
    Paint {
        font,
        font_size,
        boxes,
        line,
        label,
        title,
        palette,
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
    // v12 writes the title centred over the drawing with its baseline `titleTopMargin` (25)
    // above the layout's origin, then fits the viewBox to everything with 8 around it.
    let title = p
        .title
        .clone()
        .map(|t| title_at(t, laid.model.width, m::TITLE_MARGIN));
    let view_box = titled_view_box(
        laid.model.width,
        laid.model.height,
        title.as_ref(),
        m::VIEW_BOX_PADDING,
    );
    open_root(&mut sc, model, view_box);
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
    if let Some(t) = &title {
        let attrs = Attrs::new()
            .with("class", s("requirementDiagramTitleText"))
            .with("fill", sc.paint.title.clone().map(Value::Str));
        sc.w.label(&t.label, t.x, t.y, &attrs);
    }
    sc.w.close();
    sc.w.finish()
}

fn open_root(sc: &mut Scene<'_, '_>, model: &RequirementModel, view_box: [f64; 4]) {
    naiad_core::svg::open_root(
        &mut sc.w,
        &naiad_core::svg::Root {
            class: "mermaid-requirement requirementDiagram",
            roledescription: "requirement",
            view_box,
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

/// A relation's label as the shared tag (D626–D628): bordered 1 px solid in the relation
/// colour, solid on dashed lines too, and as large as the room the layout reserved.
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
    let Some((line, _)) = &sc.paint.line else {
        return;
    };
    let text = Attrs::new().with("fill", s(text));
    let paint = TagPaint {
        fill: Some(s(fill)),
        stroke: Some(s(line.clone())),
        text: &text,
        patch: naiad_core::layout::units::PX_BUILDER.label_patch,
    };
    edge_label(&mut sc.w, &r.label, (at.x, at.y), &r.data_id, &paint);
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
