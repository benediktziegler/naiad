// Ported from @mermaid-js/diagram-pie 13.0.0-alpha.1, `src/render/render.ts` and
// `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the whole `<svg>` document for a laid-out pie chart.

use std::collections::BTreeMap;

use naiad_core::svg::{Attr, SvgWriter, Value, scale, translate};
use naiad_core::theme::Theme;

use crate::arc::slice_path;
use crate::layout::{PieLayout, m};
use crate::model::{PieConfig, PieModel};

/// A highlighted slice is opaque.
const OPAQUE: f64 = 1.0;

/// Every paint the chart uses, read before the root is written so that it declares their
/// aliases in upstream's order.
struct Paints {
    slots: BTreeMap<usize, String>,
    stroke: String,
    outer_stroke: String,
    opacity: f64,
    title: String,
    section: String,
    legend: String,
}

fn paints(theme: &Theme, slots: impl Iterator<Item = usize>, title: bool) -> Paints {
    let mut fills = BTreeMap::new();
    for s in slots {
        fills
            .entry(s)
            .or_insert_with(|| theme.color(&format!("pie{}", s % m::COLOURS + 1)));
    }
    Paints {
        slots: fills,
        stroke: theme.color("pieStrokeColor"),
        outer_stroke: theme.color("pieOuterStrokeColor"),
        opacity: theme.number("pieOpacity"),
        title: if title {
            theme.color("pieTitleTextColor")
        } else {
            "currentColor".into()
        },
        section: theme.color("pieSectionTextColor"),
        legend: theme.color("pieLegendTextColor"),
    }
}

fn a(name: &'static str, v: impl Into<Value>) -> Attr {
    (name, Some(v.into()))
}

/// Writes the pie chart as an SVG document. `id` prefixes the ids of `<title>` and `<desc>`.
pub fn render(
    model: &PieModel,
    layout: &PieLayout,
    config: &PieConfig,
    theme: &Theme,
    id: &str,
) -> String {
    let mut w = SvgWriter::new();
    let p = paints(
        theme,
        layout.legend.iter().map(|r| r.colour),
        layout.title.is_some(),
    );
    open_root(model, layout, config, theme, id, &mut w);
    draw_pie(layout, &p, &mut w);
    if let Some(t) = &layout.title {
        let (cx, cy) = t.centre();
        w.label(
            &t.text,
            cx,
            cy,
            &[
                a("class", "pieTitleText"),
                a("fill", &p.title),
                a("font-size", layout.fonts.title.size),
            ],
        );
    }
    for row in &layout.legend {
        w.open(
            "g",
            &[
                a("class", "legend"),
                a("data-id", &row.ast),
                a("data-ast", &row.ast),
            ],
        );
        let fill = &p.slots[&row.colour];
        let s = row.swatch;
        w.leaf(
            "rect",
            &[
                a("x", s.x),
                a("y", s.y),
                a("width", s.width),
                a("height", s.height),
                a("fill", fill),
                a("stroke", fill),
            ],
        );
        // Left-aligned at the row's text start, as v12's start-anchored text.
        let mut text = row.label.text.clone();
        text.left = true;
        let (cx, cy) = row.label.centre();
        w.label(
            &text,
            cx,
            cy,
            &[
                a("fill", &p.legend),
                a("font-size", layout.fonts.legend.size),
            ],
        );
        w.close();
    }
    w.close();
    w.finish()
}

/// The outer circle, the slices and the percentages, in a group at the pie's centre.
fn draw_pie(layout: &PieLayout, p: &Paints, w: &mut SvgWriter) {
    let (cx, cy) = layout.center;
    w.open("g", &[a("transform", translate(cx, cy))]);
    w.leaf(
        "circle",
        &[
            a("class", "pieOuterCircle"),
            a("cx", 0.0),
            a("cy", 0.0),
            a("r", layout.outer_radius),
            a("fill", "none"),
            a("stroke", &p.outer_stroke),
            a("stroke-width", layout.outer_stroke_width),
        ],
    );
    let marked = if layout.hover {
        "pieCircle highlightedOnHover"
    } else {
        "pieCircle highlighted"
    };
    for s in &layout.slices {
        let class = if layout.hover || s.highlighted {
            marked
        } else {
            "pieCircle"
        };
        w.leaf(
            "path",
            &[
                a("class", class),
                a("data-id", &s.ast),
                a(
                    "d",
                    slice_path(s.angles, layout.inner_radius, layout.radius),
                ),
                (
                    "transform",
                    s.highlighted
                        .then(|| scale(m::HIGHLIGHT_SCALE, m::HIGHLIGHT_SCALE).into()),
                ),
                a("fill", &p.slots[&s.colour]),
                a("stroke", &p.stroke),
                a("stroke-width", layout.stroke_width),
                a("opacity", if s.highlighted { OPAQUE } else { p.opacity }),
            ],
        );
    }
    for s in &layout.slices {
        let (x, y) = s.percent.centre();
        w.label(
            &s.percent.text,
            x - cx,
            y - cy,
            &[
                a("class", "slice"),
                a("data-id", &s.ast),
                a("fill", &p.section),
                a("font-size", layout.fonts.section.size),
            ],
        );
    }
    w.close();
}

/// The `<svg>` root with its title and description.
fn open_root(
    model: &PieModel,
    layout: &PieLayout,
    config: &PieConfig,
    theme: &Theme,
    id: &str,
    w: &mut SvgWriter,
) {
    let b = layout.bounds;
    // Read before the root style is written, so it declares its alias.
    let font = theme.font();
    let root_style = theme.root_style_text();
    naiad_core::svg::open_root(
        w,
        &naiad_core::svg::Root {
            class: "mermaid-pie",
            roledescription: "pie",
            view_box: [b.x, b.y, b.width.ceil().max(1.0), b.height.ceil().max(1.0)],
            use_max_width: config.use_max_width,
            id,
            title: model.acc_title.trim(),
            desc: model.acc_descr.trim(),
            root_style: &root_style,
            font_family: &font,
            font_size: None,
        },
    );
}
