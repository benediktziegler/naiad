// Ported from @mermaid-js/diagram-radar 13.0.0-alpha.1, `src/render/render.ts` and
// `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out radar chart.

use naiad_core::jsnum;
use naiad_core::preprocess::js_trim;
use naiad_core::svg::{Attr, PathBuilder, Root, SvgWriter, Value, open_root};
use naiad_core::theme::Theme;

use crate::layout::{CurveLayout, Placed, Point, RadarLayout};
use crate::model::{Graticule, RadarModel};

/// `currentColor`: past the end of a palette, and for a paint nothing drawn uses.
const CURRENT_COLOR: &str = "currentColor";

/// Every paint the chart uses, read before the root is written so that it declares them.
struct Paints {
    scale: Vec<String>,
    axis: String,
    graticule: String,
    curve_opacity: f64,
    graticule_opacity: f64,
    text: String,
}

impl Paints {
    fn read(theme: &Theme, layout: &RadarLayout) -> Self {
        let scale = theme.palette("cScale");
        let any_text =
            layout.title.is_some() || !layout.spokes.is_empty() || !layout.legend.is_empty();
        Self {
            scale,
            axis: if layout.spokes.is_empty() {
                CURRENT_COLOR.into()
            } else {
                theme.color("radarAxisColor")
            },
            graticule: if layout.rings.is_empty() {
                CURRENT_COLOR.into()
            } else {
                theme.color("radarGraticuleColor")
            },
            curve_opacity: theme.number("radarCurveOpacity"),
            graticule_opacity: theme.number("radarGraticuleOpacity"),
            text: if any_text {
                theme.color("textColor")
            } else {
                CURRENT_COLOR.into()
            },
        }
    }

    fn slot(&self, s: usize) -> &str {
        self.scale.get(s).map_or(CURRENT_COLOR, String::as_str)
    }
}

fn s(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn flat(points: &[Point]) -> Option<Value> {
    Some(Value::Points(
        points.iter().flat_map(|p| [p.x, p.y]).collect(),
    ))
}

/// Writes the radar chart as an SVG document.
pub fn render_radar(
    model: &RadarModel,
    layout: &RadarLayout,
    theme: &Theme,
    use_max_width: bool,
    id: &str,
) -> String {
    let paint = Paints::read(theme, layout);
    let b = layout.bounds;
    let width = jsnum::max(1.0, b.width.ceil());
    let height = jsnum::max(1.0, b.height.ceil());
    // Read before the root style is written, so it declares its alias.
    let font = theme.font();
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-radar",
            roledescription: "radar",
            view_box: [b.x, b.y, width, height],
            use_max_width,
            id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    draw_rings(&mut w, layout, &paint);
    draw_spokes(&mut w, layout, &paint);
    draw_curves(&mut w, layout, &paint);
    draw_legend(&mut w, layout, &paint);
    if let Some(t) = &layout.title {
        let ast = model.title_ast.as_deref();
        label(
            &mut w,
            t,
            false,
            &[
                ("class", s("radarTitle")),
                ("data-id", ast.and_then(s)),
                ("data-ast", ast.and_then(s)),
                ("fill", s(&paint.text)),
                ("font-size", n(layout.fonts.title.size)),
            ],
        );
    }
    w.close();
    w.finish()
}

/// A placed label, centred in its box (or from its left edge).
fn label(w: &mut SvgWriter, p: &Placed, left: bool, attrs: &[Attr]) {
    let c = p.rect.centre();
    if left {
        let mut text = p.text.clone();
        text.left = true;
        w.label(&text, c.x, c.y, attrs);
    } else {
        w.label(&p.text, c.x, c.y, attrs);
    }
}

/// v12 `drawGraticule`: a circle or a polygon per ring.
fn draw_rings(w: &mut SvgWriter, layout: &RadarLayout, paint: &Paints) {
    let c = layout.center;
    for ring in &layout.rings {
        let mut attrs: Vec<Attr> = vec![
            ("class", s("radarGraticule")),
            ("fill", s(&paint.graticule)),
            ("fill-opacity", n(paint.graticule_opacity)),
            ("stroke", s(&paint.graticule)),
            ("stroke-width", n(layout.strokes.graticule)),
        ];
        if ring.points.is_empty() {
            attrs.extend([("cx", n(c.x)), ("cy", n(c.y)), ("r", n(ring.radius))]);
            w.leaf("circle", &attrs);
        } else {
            attrs.push(("points", flat(&ring.points)));
            w.leaf("polygon", &attrs);
        }
    }
}

/// v12 `drawAxes`: per axis a `<g>` with its line from the centre and its label.
fn draw_spokes(w: &mut SvgWriter, layout: &RadarLayout, paint: &Paints) {
    let c = layout.center;
    for spoke in &layout.spokes {
        w.open(
            "g",
            &[("data-id", s(&spoke.ast)), ("data-ast", s(&spoke.ast))],
        );
        w.leaf(
            "line",
            &[
                ("class", s("radarAxisLine")),
                ("x1", n(c.x)),
                ("y1", n(c.y)),
                ("x2", n(spoke.end.x)),
                ("y2", n(spoke.end.y)),
                ("stroke", s(&paint.axis)),
                ("stroke-width", n(layout.strokes.axis)),
            ],
        );
        label(
            w,
            &spoke.label,
            false,
            &[
                ("class", s("radarAxisLabel")),
                ("fill", s(&paint.text)),
                ("font-size", n(layout.fonts.axis.size)),
            ],
        );
        w.close();
    }
}

/// The path data of a closed round curve: `M` to the first point, one `C` per segment, `Z`.
fn curve_path(curve: &CurveLayout) -> String {
    let first = curve.points[0];
    let mut b = PathBuilder::new().move_to(first.x, first.y);
    for seg in &curve.segments {
        b = b.curve_to(seg.c1.x, seg.c1.y, seg.c2.x, seg.c2.y, seg.to.x, seg.to.y);
    }
    b.close().done()
}

/// v12 `drawCurves`: each drawn curve as a closed round path or a polygon.
fn draw_curves(w: &mut SvgWriter, layout: &RadarLayout, paint: &Paints) {
    for curve in &layout.curves {
        let fill = paint.slot(curve.slot);
        let class = format!("radarCurve-{}", curve.slot);
        let mut attrs: Vec<Attr> = vec![
            ("class", s(&class)),
            ("data-id", s(&curve.ast)),
            ("data-ast", s(&curve.ast)),
            ("fill", s(fill)),
            ("fill-opacity", n(paint.curve_opacity)),
            ("stroke", s(fill)),
            ("stroke-width", n(layout.strokes.curve)),
        ];
        match layout.graticule {
            Graticule::Circle => {
                attrs.push(("d", s(&curve_path(curve))));
                w.leaf("path", &attrs);
            }
            Graticule::Polygon => {
                attrs.push(("points", flat(&curve.points)));
                w.leaf("polygon", &attrs);
            }
        }
    }
}

/// v12 `drawLegend`: one row per curve, a swatch and its left-aligned label.
fn draw_legend(w: &mut SvgWriter, layout: &RadarLayout, paint: &Paints) {
    for row in &layout.legend {
        let fill = paint.slot(row.slot);
        w.open("g", &[("data-id", s(&row.ast))]);
        // v12 strokes the swatch at the default width, 1.
        w.leaf(
            "rect",
            &[
                ("class", s(&format!("radarLegendBox-{}", row.slot))),
                ("data-id", s(&row.ast)),
                ("x", n(row.swatch.x)),
                ("y", n(row.swatch.y)),
                ("width", n(row.swatch.width)),
                ("height", n(row.swatch.height)),
                ("fill", s(fill)),
                ("fill-opacity", n(paint.curve_opacity)),
                ("stroke", s(fill)),
            ],
        );
        label(
            w,
            &row.label,
            true,
            &[
                ("class", s("radarLegendText")),
                ("fill", s(&paint.text)),
                ("font-size", n(layout.fonts.legend.size)),
            ],
        );
        w.close();
    }
}
