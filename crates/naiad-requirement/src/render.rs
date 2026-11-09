// Draws what mermaid 12.3.0's `src/diagrams/requirement/requirementRenderer.ts`,
// `src/rendering-util/rendering-elements/shapes/requirementBox.ts` and the requirement markers
// of `src/rendering-util/rendering-elements/edgeMarker.ts` / `markers.js` draw, with the look
// of `src/diagrams/requirement/styles.js`, in Mermaid 13's SVG style (`@mermaid-js/core`
// 13.0.0-alpha.1 root, theme aliases and typed writer, as `@mermaid-js/diagram-er` draws its
// boxes and lines).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out requirement diagram. Mermaid 13 has no
//! requirement diagram yet, so this output is naiad's own: the geometry is Mermaid 12's, the
//! look is Mermaid 13's (the ER diagram's boxes, lines and labels).

use naiad_core::preprocess::js_trim;
use naiad_core::svg::{
    Attrs, PathBuilder, Root, SvgWriter, Value, check_style, open_root, translate,
};
use naiad_core::text::{Font, Measurer};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use crate::config::RequirementConfig;
use crate::label::{FONT_SIZE, LINE_HEIGHT, Label};
use crate::layout::{BoxDraw, EdgeDraw, NodeDraw, RequirementLayout};
use crate::model::RequirementModel;
use naiad_core::v12::dagre::Point;

/// The dash of a relationship other than `contains`.
const DASH: &str = "8,8";
/// Room left and right of an edge label inside its background.
const LABEL_PAD: f64 = 4.0;
/// The `contains` marker: a circle of radius 9 whose centre is 10px along the line.
const CONTAINS_R: f64 = 9.0;
const CONTAINS_AT: f64 = 10.0;
/// The arrow: 20px long, 10px either side of the line.
const ARROW_LEN: f64 = 20.0;
const ARROW_HALF: f64 = 10.0;

fn s(v: impl Into<String>) -> Value {
    Value::Str(v.into())
}

fn n(v: f64) -> Value {
    Value::Num(v)
}

/// Every theme value the drawing uses, read before the root is written so the root declares
/// them.
struct Paint {
    font: String,
    fill: String,
    stroke: String,
    stroke_width: String,
    text: String,
    shadow: Option<String>,
    line: String,
    label_bkg: String,
    label_text: String,
    palette: Vec<String>,
    palette_bkg: Vec<String>,
}

fn paints(theme: &Theme) -> Paint {
    Paint {
        font: theme.font(),
        fill: theme.color("mainBkg"),
        stroke: theme.outline("nodeBorder"),
        stroke_width: theme.length("strokeWidth"),
        text: theme.color("nodeTextColor"),
        shadow: (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow")),
        line: theme.color("lineColor"),
        label_bkg: theme.color("edgeLabelBackground"),
        label_text: theme.color("textColor"),
        palette: theme.palette("borderColorArray"),
        palette_bkg: theme.palette("bkgColorArray"),
    }
}

/// How a render runs.
pub struct RenderContext<'a> {
    /// The theme the colours come from.
    pub theme: &'a Theme,
    /// The diagram's config.
    pub config: &'a RequirementConfig,
    /// The render id.
    pub id: &'a str,
    /// Measures the font's ascent, to place the text's baselines.
    pub measurer: &'a dyn Measurer,
}

/// The class attribute's names, reduced to the characters a class may hold.
fn cls(names: &[String]) -> String {
    let mut out = String::new();
    for name in names {
        let c: String = name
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

/// Writes the requirement diagram as an SVG document. Styles the SVG cannot carry are dropped
/// with a warning added to `warnings`.
pub fn render_requirement(
    model: &RequirementModel,
    layout: &RequirementLayout,
    ctx: &RenderContext<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let paint = paints(ctx.theme);
    let font = Font {
        family: paint.font.clone(),
        size: FONT_SIZE,
        weight: 400,
    };
    let m = ctx.measurer.metrics(&font);
    // The baseline of a line, below its top: the glyphs centred in the 24px line box.
    let baseline = (LINE_HEIGHT - (m.ascent + m.descent)) / 2.0 + m.ascent;
    let (x, y, width, height) = layout.view_box;
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-requirement requirementDiagram",
            roledescription: "requirement",
            view_box: [x, y, width, height],
            use_max_width: ctx.config.use_max_width,
            id: ctx.id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme: ctx.theme,
            font_family: &paint.font,
            font_size: Some("16px"),
        },
    );

    w.open(
        "g",
        &[("class", Some(s("edgePaths"))), ("fill", Some(s("none")))],
    );
    for e in &layout.edges {
        draw_edge(&mut w, e, &paint);
    }
    w.close();

    w.open("g", &[("class", Some(s("edgeLabels")))]);
    for e in &layout.edges {
        let Some(l) = &e.label else { continue };
        let lw = l.label.width + 2.0 * LABEL_PAD;
        w.open(
            "g",
            &[
                ("class", Some(s("edgeLabel"))),
                ("data-id", Some(s(e.id.clone()))),
            ],
        );
        w.leaf(
            "rect",
            &Attrs::new()
                .with("x", n(l.x - lw / 2.0))
                .with("y", n(l.y - l.label.height / 2.0))
                .with("width", n(lw))
                .with("height", n(l.label.height))
                .with("fill", s(paint.label_bkg.clone()))
                .0,
        );
        let text = Attrs::new()
            .with("class", s("relationshipLabel"))
            .with("fill", s(paint.label_text.clone()));
        draw_label(
            &mut w,
            &l.label,
            l.x - l.label.width / 2.0,
            l.y - l.label.height / 2.0,
            true,
            baseline,
            &text,
        );
        w.close();
    }
    w.close();

    w.open(
        "g",
        &[
            ("class", Some(s("nodes"))),
            ("fill", Some(s(paint.text.clone()))),
        ],
    );
    for node in &layout.nodes {
        if let NodeDraw::Box(b) = node {
            draw_box(&mut w, b, &paint, ctx.theme, baseline, warnings);
        }
    }
    w.close();

    if let Some(t) = &layout.title {
        w.open(
            "text",
            &[
                ("class", Some(s("requirementTitleText"))),
                ("x", Some(n(t.x))),
                ("y", Some(n(t.y))),
                ("text-anchor", Some(s("middle"))),
                ("fill", Some(s(paint.label_text.clone()))),
            ],
        );
        w.text(&t.text);
        w.close();
    }
    w.close();
    w.finish()
}

/// The unit vector from `a` towards `b`, or `None` when they coincide.
fn direction(a: Point, b: Point) -> Option<(f64, f64)> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len = dx.hypot(dy);
    (len > 0.0 && len.is_finite()).then(|| (dx / len, dy / len))
}

fn draw_edge(w: &mut SvgWriter, e: &EdgeDraw, paint: &Paint) {
    let dashed = if e.dashed { "dashed" } else { "solid" };
    w.open(
        "g",
        &Attrs::new()
            .with(
                "class",
                s(format!(
                    "edge relationshipLine edge-thickness-normal edge-pattern-{dashed}"
                )),
            )
            .with("data-id", s(e.id.clone()))
            .with("data-relationship", s(e.kind.clone()))
            .0,
    );
    let line = Attrs::new()
        .with("stroke", s(paint.line.clone()))
        .with("stroke-width", s(paint.stroke_width.clone()));
    w.outline(
        "edge",
        "path",
        &Attrs::new()
            .with("d", s(e.path.clone()))
            .spread(&line)
            .with("stroke-dasharray", e.dashed.then(|| s(DASH)))
            .0,
    );
    let p = &e.points;
    // The markers point along the path's first and last segments (`orient="auto"`).
    if e.contains_start
        && p.len() > 1
        && let Some((ux, uy)) = direction(p[0], p[1])
    {
        let (cx, cy) = (p[0].x + ux * CONTAINS_AT, p[0].y + uy * CONTAINS_AT);
        let r = CONTAINS_R;
        let cross = PathBuilder::new()
            .move_to(cx - ux * r, cy - uy * r)
            .line_to(cx + ux * r, cy + uy * r)
            .move_to(cx - uy * r, cy + ux * r)
            .line_to(cx + uy * r, cy - ux * r)
            .done();
        w.open("g", &[("class", Some(s("marker contains")))]);
        w.leaf(
            "circle",
            &Attrs::new()
                .with("cx", n(cx))
                .with("cy", n(cy))
                .with("r", n(r))
                .with("fill", s("none"))
                .spread(&line)
                .0,
        );
        w.leaf(
            "path",
            &Attrs::new()
                .with("d", s(cross))
                .with("fill", s("none"))
                .spread(&line)
                .0,
        );
        w.close();
    }
    if e.arrow_end
        && p.len() > 1
        && let Some((ux, uy)) = direction(p[p.len() - 2], p[p.len() - 1])
    {
        let tip = p[p.len() - 1];
        let (bx, by) = (tip.x - ux * ARROW_LEN, tip.y - uy * ARROW_LEN);
        let (px, py) = (-uy * ARROW_HALF, ux * ARROW_HALF);
        let arrow = PathBuilder::new()
            .move_to(bx + px, by + py)
            .line_to(tip.x, tip.y)
            .line_to(bx - px, by - py)
            .done();
        w.open("g", &[("class", Some(s("marker arrow")))]);
        w.leaf(
            "path",
            &Attrs::new()
                .with("d", s(arrow))
                .with("fill", s("none"))
                .spread(&line)
                .with("stroke-linejoin", s("miter"))
                .0,
        );
        w.close();
    }
    w.close();
}

fn draw_box(
    w: &mut SvgWriter,
    b: &BoxDraw,
    paint: &Paint,
    theme: &Theme,
    baseline: f64,
    warnings: &mut Vec<Diagnostic>,
) {
    let mut style = check_style(&b.css_styles, warnings);
    // The boxes are measured at 16px, so a `font-size` style would overflow them.
    style.text.0.retain(|(k, _)| *k != "font-size");
    let slot = (!paint.palette.is_empty()).then(|| b.color_index % paint.palette.len());
    let head = Attrs::new()
        .with("class", s(format!("node{}", cls(&b.classes))))
        .with("data-id", s(b.name.clone()))
        .with("data-color-id", slot.map(|i| s(format!("color-{i}"))))
        .with("transform", s(translate(b.x, b.y)));
    w.open("g", &head.0);
    let fill = slot
        .and_then(|_| {
            (!paint.palette_bkg.is_empty())
                .then(|| paint.palette_bkg[b.color_index % paint.palette_bkg.len()].clone())
        })
        .unwrap_or_else(|| paint.fill.clone());
    let stroke = slot.map_or_else(|| paint.stroke.clone(), |i| paint.palette[i].clone());
    // The author's `style` and `classDef` win over the palette.
    let outline = Attrs::new()
        .with("fill", s(fill))
        .with("stroke", s(stroke))
        .with("stroke-width", s(paint.stroke_width.clone()))
        .spread(&style.shape);
    let (left, top) = (-b.width / 2.0, -b.height / 2.0);
    w.outline(
        "node",
        "rect",
        &Attrs::new()
            .with("class", s("outer-path"))
            .with("x", n(left))
            .with("y", n(top))
            .with("width", n(b.width))
            .with("height", n(b.height))
            .with("filter", paint.shadow.clone().map(Value::Str))
            .spread(&outline)
            .0,
    );
    if let Some(y) = b.divider {
        let get = |k: &str| outline.get(k).cloned();
        w.outline(
            "divider",
            "path",
            &Attrs::new()
                .with("class", s("divider"))
                .with(
                    "d",
                    s(PathBuilder::new()
                        .move_to(left, y)
                        .line_to(left + b.width, y)
                        .done()),
                )
                .with("fill", s("none"))
                .with("stroke", get("stroke"))
                .with("stroke-width", get("stroke-width"))
                .with("stroke-dasharray", get("stroke-dasharray"))
                .with("stroke-opacity", get("stroke-opacity"))
                .with("opacity", get("opacity"))
                .0,
        );
    }
    let ink = style
        .shape
        .str("fill")
        .filter(|f| !f.is_empty())
        .and_then(|f| theme.ink(f));
    let text = Attrs::new().with("fill", ink.map(s)).spread(&style.text);
    for (i, l) in b.labels.iter().enumerate() {
        let class = match i {
            0 => "kind",
            1 => "name",
            _ => "field",
        };
        let attrs = Attrs::new().with("class", s(class)).spread(&text);
        draw_label(w, &l.label, l.x, l.y, l.centered, baseline, &attrs);
    }
    w.close();
}

/// Writes a label whose top left corner is (`x`, `y`): one `<text>`, a `<tspan>` per line,
/// each line centred in the label's width or left-aligned.
fn draw_label(
    w: &mut SvgWriter,
    label: &Label,
    x: f64,
    y: f64,
    centered: bool,
    baseline: f64,
    attrs: &Attrs,
) {
    if label.lines.iter().all(Vec::is_empty) {
        return;
    }
    let lx = if centered { x + label.width / 2.0 } else { x };
    let anchor = if centered { "middle" } else { "start" };
    let mut a = attrs.clone();
    a.set("text-anchor", s(anchor));
    let single = (label.lines.len() == 1 && label.lines[0].len() == 1).then(|| &label.lines[0][0]);
    if let Some((text, false)) = single {
        a.set("x", n(lx));
        a.set("y", n(y + baseline));
        w.open("text", &a.0);
        w.text(text);
        w.close();
        return;
    }
    a.set("xml:space", s("preserve"));
    w.open("text", &a.0);
    for (i, line) in label.lines.iter().enumerate() {
        let ly = y + i as f64 * LINE_HEIGHT + baseline;
        if line.is_empty() {
            continue;
        }
        for (j, (text, bold)) in line.iter().enumerate() {
            let mut span = Attrs::new();
            if j == 0 {
                span.set("x", n(lx));
                span.set("y", n(ly));
            }
            if *bold {
                span.set("font-weight", s("bold"));
            }
            w.open("tspan", &span.0);
            w.text(text);
            w.close();
        }
    }
    w.close();
}

/// The warning every render carries.
pub(crate) fn experimental() -> Diagnostic {
    Diagnostic::warning(
        "EXPERIMENTAL_DIAGRAM",
        "Requirement diagrams are experimental: Mermaid 13 has none yet, so naiad draws \
         Mermaid 12's diagram in its own style, which may change.",
        Range::default(),
    )
}
