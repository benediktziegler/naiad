// Draws what mermaid 12.3.0's `src/diagrams/venn/vennRenderer.ts` draws (its classic look),
// with the presentation of `src/diagrams/venn/styles.ts` and the themes' venn colours, in
// Mermaid 13's SVG style (`@mermaid-js/core` 13.0.0-alpha.1 root, theme aliases and typed
// writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a venn diagram. Mermaid 13 has no venn diagram yet, so
//! this output is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's.
//!
//! The sets take the theme's `borderColorArray` (as v12's redux themes do), their labels the
//! colour 30 points darker (lighter in dark themes). A text node is drawn as SVG text,
//! wrapped to its cell, where v12 writes an HTML `<span>` (which image output cannot draw).

use naiad_core::svg::{PathBuilder, Root, SvgWriter, Value, check_style, open_root};
use naiad_core::text::{Font, Measurer, Style};
use naiad_core::theme::Theme;
use naiad_core::theme::color::{format_color, hsl_to_rgb, parse_color, rgb_to_hsl, shift_hsl};
use naiad_core::v12::display_entities;
use naiad_core::{Diagnostic, Range};

use crate::config::VennConfig;
use crate::layout::{Outline, TextItem, VennLayout};
use crate::model::VennModel;

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn px(v: f64) -> Option<Value> {
    s(naiad_core::svg::px(v))
}

/// The declarations of the `style` statements, by target (the sets or a text node's id
/// joined with `|`), merged as `buildStyleByKey` merges them.
fn styles_by_key(model: &VennModel) -> Vec<(String, Vec<(String, String)>)> {
    let mut out: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for entry in &model.styles {
        let key = entry.targets.join("|");
        let slot = match out.iter().position(|(k, _)| *k == key) {
            Some(i) => &mut out[i].1,
            None => {
                out.push((key, Vec::new()));
                &mut out.last_mut().expect("just pushed").1
            }
        };
        for (k, v) in &entry.styles {
            match slot.iter_mut().find(|(name, _)| name == k) {
                Some(d) => d.1.clone_from(v),
                None => slot.push((k.clone(), v.clone())),
            }
        }
    }
    out
}

/// A target's style: each property's value, checked as Mermaid styles are (unsafe values
/// dropped with a warning).
struct Custom {
    fill: Option<String>,
    fill_opacity: Option<String>,
    stroke: Option<String>,
    stroke_width: Option<String>,
    color: Option<String>,
}

fn custom(
    styles: &[(String, Vec<(String, String)>)],
    key: &str,
    warnings: &mut Vec<Diagnostic>,
) -> Custom {
    let decls = styles
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, d)| d.as_slice())
        .unwrap_or_default();
    let mut read = |prop: &str| -> Option<String> {
        let (_, v) = decls.iter().find(|(k, _)| k == prop)?;
        if v.is_empty() {
            return None;
        }
        let checked = check_style(&[format!("{prop}:{v}")], warnings);
        let attrs = if prop == "color" {
            &checked.text
        } else {
            &checked.shape
        };
        let name = if prop == "color" { "fill" } else { prop };
        attrs.str(name).map(str::to_owned)
    };
    Custom {
        fill: read("fill"),
        fill_opacity: read("fill-opacity"),
        stroke: read("stroke"),
        stroke_width: read("stroke-width"),
        color: read("color"),
    }
}

/// `lighten(c, 30)` in dark themes, else `darken(c, 30)` (khroma: HSL lightness).
fn label_shade(c: [f64; 4], dark: bool) -> String {
    let dl = if dark { 30.0 } else { -30.0 };
    format_color(hsl_to_rgb(shift_hsl(rgb_to_hsl(c), 0.0, dl), c[3]))
}

fn outline_path(o: &Outline) -> Option<String> {
    match o {
        Outline::Empty => None,
        Outline::Circle(c) => Some(
            PathBuilder::new()
                .move_to(c.x - c.radius, c.y)
                .arc_to(c.radius, c.radius, 0.0, true, false, c.x + c.radius, c.y)
                .arc_to(c.radius, c.radius, 0.0, true, false, c.x - c.radius, c.y)
                .close()
                .done(),
        ),
        Outline::Arcs { start, arcs } => {
            let mut p = PathBuilder::new().move_to(start.x, start.y);
            for &(r, large, end) in arcs {
                p = p.arc_to(r, r, 0.0, large, true, end.x, end.y);
            }
            Some(p.close().done())
        }
    }
}

/// Words joined into lines no wider than `width` (an HTML `<span>` with `white-space:
/// normal`: lines break between words only).
fn wrap(text: &str, font: &Font, width: f64, measurer: &dyn Measurer) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text
        .split(naiad_core::preprocess::is_space)
        .filter(|w| !w.is_empty())
    {
        if let Some(last) = lines.last_mut() {
            let joined = format!("{last} {word}");
            if measurer.width(&joined, font, Style::NONE) <= width {
                *last = joined;
                continue;
            }
        }
        lines.push(word.to_owned());
    }
    lines
}

/// Writes the venn diagram as an SVG document. Style values that are not safe are dropped
/// with a warning in `warnings`.
///
/// # Errors
///
/// `VENN_COLOR` when a set's `fill` is not a colour and it has no `color` for its label
/// (v12 cannot shade the label then, and fails).
#[allow(clippy::too_many_arguments)]
pub fn render_venn(
    model: &VennModel,
    layout: &VennLayout,
    config: &VennConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> Result<String, Diagnostic> {
    let styles = styles_by_key(model);
    let mut palette = theme.palette("borderColorArray");
    let mut rgba = theme.palette_rgba("borderColorArray");
    if palette.is_empty() {
        palette = theme.palette("cScale");
        rgba = theme.palette_rgba("cScale");
    }
    palette.truncate(8);
    rgba.truncate(8);
    let text_colour = theme.color("textColor");
    let title_colour = theme.color("titleColor");
    let primary = theme.color("primaryColor");
    let dark = theme.dark();
    let font = theme.font();
    let family = theme.value("fontFamily");
    let scale = layout.scale;

    // Paint every set first: the theme's aliases must all be read before the root.
    struct Paint {
        fill: String,
        fill_opacity: String,
        stroke: String,
        stroke_width: String,
        label: String,
    }
    let mut paints = Vec::with_capacity(layout.areas.len());
    for area in &layout.areas {
        let c = custom(&styles, &area.sets.join("|"), warnings);
        if !area.circle {
            paints.push(Paint {
                fill: c.fill.unwrap_or_default(),
                fill_opacity: String::new(),
                stroke: String::new(),
                stroke_width: String::new(),
                label: c.color.unwrap_or_else(|| text_colour.clone()),
            });
            continue;
        }
        let k = area.index % palette.len().max(1);
        let (base, base_rgba) = match &c.fill {
            Some(f) => (f.clone(), parse_color(f)),
            None => (
                palette.get(k).cloned().unwrap_or_else(|| primary.clone()),
                rgba.get(k).copied().flatten(),
            ),
        };
        let label = match (&c.color, base_rgba) {
            (Some(colour), _) => colour.clone(),
            (None, Some(rgba)) => label_shade(rgba, dark),
            (None, None) if c.fill.is_some() => {
                return Err(Diagnostic::error(
                    "VENN_COLOR",
                    format!("Unsupported color format: \"{base}\""),
                    Range::default(),
                ));
            }
            (None, None) => text_colour.clone(),
        };
        paints.push(Paint {
            stroke: c.stroke.unwrap_or_else(|| base.clone()),
            fill: base,
            fill_opacity: c.fill_opacity.unwrap_or_else(|| "0.1".to_owned()),
            stroke_width: c
                .stroke_width
                .unwrap_or_else(|| naiad_core::jsnum::to_string(5.0 * scale)),
            label,
        });
    }
    let node_colours: Vec<Vec<String>> = layout
        .text_areas
        .iter()
        .map(|a| {
            a.items
                .iter()
                .map(|item| {
                    custom(&styles, &item.id, warnings)
                        .color
                        .unwrap_or_else(|| text_colour.clone())
                })
                .collect()
        })
        .collect();

    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-venn",
            roledescription: "venn",
            view_box: [0.0, 0.0, layout.width, layout.height],
            use_max_width: config.use_max_width,
            id,
            title: "",
            desc: "",
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    if let Some(title) = &layout.title {
        w.open(
            "text",
            &[
                ("class", s("venn-title")),
                ("x", n(layout.width / 2.0)),
                ("y", n(32.0 * scale)),
                ("text-anchor", s("middle")),
                ("dominant-baseline", s("middle")),
                ("font-size", px(32.0 * scale)),
                ("fill", s(&title_colour)),
            ],
        );
        w.text(&display_entities(title));
        w.close();
    }
    w.open(
        "g",
        &[(
            "transform",
            s(format!(
                "translate(0,{})",
                naiad_core::jsnum::to_string(layout.title_height)
            )),
        )],
    );
    for (area, paint) in layout.areas.iter().zip(&paints) {
        let class = if area.circle {
            format!("venn-area venn-circle venn-set-{}", area.index % 8)
        } else {
            "venn-area venn-intersection".to_owned()
        };
        w.open(
            "g",
            &[
                ("class", s(class)),
                ("data-venn-sets", s(display_entities(&area.sets.join("_")))),
            ],
        );
        if let Some(d) = outline_path(&area.outline) {
            if area.circle {
                w.leaf(
                    "path",
                    &[
                        ("d", s(d)),
                        ("fill", s(&paint.fill)),
                        ("fill-opacity", s(&paint.fill_opacity)),
                        ("stroke", s(&paint.stroke)),
                        ("stroke-width", s(&paint.stroke_width)),
                        ("stroke-opacity", n(0.95)),
                    ],
                );
            } else if !paint.fill.is_empty() {
                w.leaf("path", &[("d", s(d)), ("fill", s(&paint.fill))]);
            }
        }
        w.open(
            "text",
            &[
                ("class", s("label")),
                ("x", n(area.label_x)),
                ("y", n(area.label_y)),
                ("text-anchor", s("middle")),
                ("dominant-baseline", s("central")),
                ("font-size", px(48.0 * scale)),
                ("fill", s(&paint.label)),
            ],
        );
        w.text(&display_entities(&area.label));
        w.close();
        w.close();
    }
    if !layout.text_areas.is_empty() {
        w.open("g", &[("class", s("venn-text-nodes"))]);
        for (area, colours) in layout.text_areas.iter().zip(&node_colours) {
            w.open(
                "g",
                &[
                    ("class", s("venn-text-area")),
                    ("font-size", px(area.font_size)),
                ],
            );
            if layout.debug {
                let c = &area.debug_circle;
                w.leaf(
                    "circle",
                    &[
                        ("class", s("venn-text-debug-circle")),
                        ("cx", n(c.x)),
                        ("cy", n(c.y)),
                        ("r", n(c.radius)),
                        ("fill", s("none")),
                        ("stroke", s("purple")),
                        ("stroke-width", n(1.5 * scale)),
                        (
                            "stroke-dasharray",
                            s(format!(
                                "{} {}",
                                naiad_core::jsnum::to_string(6.0 * scale),
                                naiad_core::jsnum::to_string(4.0 * scale)
                            )),
                        ),
                    ],
                );
            }
            let font = Font {
                family: family.clone(),
                size: area.font_size,
                weight: 400,
            };
            for (item, colour) in area.items.iter().zip(colours) {
                if layout.debug {
                    debug_cell(&mut w, item, scale);
                }
                text_node(&mut w, item, &font, colour, measurer);
            }
            w.close();
        }
        w.close();
    }
    w.close();
    w.close();
    Ok(w.finish())
}

fn debug_cell(w: &mut SvgWriter, item: &TextItem, scale: f64) {
    let [x, y, width, height] = item.cell;
    w.leaf(
        "rect",
        &[
            ("class", s("venn-text-debug-cell")),
            ("x", n(x)),
            ("y", n(y)),
            ("width", n(width)),
            ("height", n(height)),
            ("fill", s("none")),
            ("stroke", s("teal")),
            ("stroke-width", n(scale)),
            (
                "stroke-dasharray",
                s(format!(
                    "{} {}",
                    naiad_core::jsnum::to_string(4.0 * scale),
                    naiad_core::jsnum::to_string(3.0 * scale)
                )),
            ),
        ],
    );
}

/// A text node: its words wrapped to its box, centred in it.
fn text_node(w: &mut SvgWriter, item: &TextItem, font: &Font, fill: &str, m: &dyn Measurer) {
    let text = display_entities(&item.text);
    let lines = wrap(&text, font, item.width, m);
    let line_height = font.size * 1.2;
    let cx = item.x + item.width / 2.0;
    let top = item.y + item.height / 2.0 - line_height * lines.len() as f64 / 2.0;
    w.open(
        "text",
        &[
            ("class", s("venn-text-node")),
            ("text-anchor", s("middle")),
            ("dominant-baseline", s("central")),
            ("fill", s(fill)),
        ],
    );
    for (i, line) in lines.iter().enumerate() {
        w.open(
            "tspan",
            &[("x", n(cx)), ("y", n(top + line_height * (i as f64 + 0.5)))],
        );
        w.text(line);
        w.close();
    }
    w.close();
}
