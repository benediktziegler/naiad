// Draws what mermaid 12.3.0's `src/diagrams/treemap/renderer.ts` draws, with the colours of
// `src/diagrams/treemap/styles.ts` and the themes' `cScale` variables, in Mermaid 13's SVG
// style (`@mermaid-js/core` 13.0.0-alpha.2 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out treemap. Mermaid 13 has no treemap yet, so this
//! output is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's. What v12
//! hides (the root section, labels that do not fit) is left out.

use std::collections::HashMap;

use naiad_core::Diagnostic;
use naiad_core::jsnum::to_string as js;
use naiad_core::svg::{
    Attr, Attrs, CheckedStyle, Root, SvgWriter, Value, check_style, open_root, style_scope,
};
use naiad_core::theme::Theme;
use naiad_core::theme::color::{format_color, hsl_to_rgb, rgb_to_hsl, shift_hsl};
use naiad_core::v12::{decode_entities, display_entities};

use crate::config::TreemapConfig;
use crate::layout::{SECTION_HEADER_HEIGHT, TITLE_SIZE, TreemapLayout};
use crate::model::TreemapModel;

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn px(v: f64) -> Option<Value> {
    s(format!("{}px", js(v)))
}

/// `attrs` with the class's declarations spread over them (the font size stays naiad's,
/// which already reads the class's).
fn with_class(attrs: Vec<Attr>, class: &Attrs) -> Attrs {
    let mut a = Attrs(attrs);
    for (name, value) in class.iter() {
        if *name != "font-size" {
            a.set(name, value.clone());
        }
    }
    a
}

/// Writes the treemap as an SVG document. Unsupported class styles are dropped with a
/// warning in `warnings`.
pub fn render_treemap(
    model: &TreemapModel,
    layout: &TreemapLayout,
    config: &TreemapConfig,
    theme: &Theme,
    id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let scale = theme.palette("cScale");
    let labels = theme.palette("cScaleLabel");
    // v13 has no `cScalePeer`; v12's themes derive it from `cScale`, 10 points darker (lighter
    // in dark themes).
    let peers: Vec<String> = theme
        .palette_rgba("cScale")
        .into_iter()
        .zip(&scale)
        .map(|(rgba, written)| match rgba {
            Some(c) => {
                let dl = if theme.dark() { 10.0 } else { -10.0 };
                format_color(hsl_to_rgb(shift_hsl(rgb_to_hsl(c), 0.0, dl), c[3]))
            }
            None => written.clone(),
        })
        .collect();
    let pick = |list: &[String], i: usize| {
        list.get(i % list.len().max(1))
            .cloned()
            .unwrap_or_else(|| "currentColor".to_owned())
    };
    let fill = |k: usize| {
        if k == 0 {
            "transparent".to_owned()
        } else {
            pick(&scale, k - 1)
        }
    };
    let peer = |k: usize| {
        if k == 0 {
            "transparent".to_owned()
        } else {
            format!("var(--mermaid-cScalePeer{},{})", k - 1, pick(&peers, k - 1))
        }
    };
    let title_colour = theme.color("titleColor");
    let font = theme.font();
    // Each class's declarations, checked once.
    let mut classes: HashMap<&str, CheckedStyle> = HashMap::new();
    let mut class_of = |node: Option<usize>| -> CheckedStyle {
        let Some(node) = node.map(|i| &model.nodes[i]) else {
            return CheckedStyle::default();
        };
        let Some(name) = node.class_selector.as_deref() else {
            return CheckedStyle::default();
        };
        classes
            .entry(name)
            .or_insert_with(|| {
                let styles: Vec<String> = node.styles.iter().map(|s| decode_entities(s)).collect();
                check_style(&styles, warnings)
            })
            .clone()
    };
    let scope = style_scope(id);
    // Every theme variable is referenced before the root writes their declarations.
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-treemap",
            roledescription: "treemap",
            view_box: layout.view_box,
            use_max_width: config.use_max_width,
            id,
            title: &display_entities(naiad_core::preprocess::js_trim(&model.acc_title)),
            desc: &display_entities(naiad_core::preprocess::js_trim(&model.acc_descr)),
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    if layout.title_height > 0.0 {
        w.open(
            "text",
            &[
                ("x", n(layout.width / 2.0)),
                ("y", n(layout.title_height / 2.0)),
                ("class", s("treemapTitle")),
                ("text-anchor", s("middle")),
                ("dominant-baseline", s("middle")),
                ("fill", s(&title_colour)),
                ("font-size", px(TITLE_SIZE)),
            ],
        );
        w.text(&display_entities(&model.title));
        w.close();
    }
    w.open(
        "g",
        &[
            (
                "transform",
                s(format!("translate(0, {})", js(layout.title_height))),
            ),
            ("class", s("treemapContainer")),
        ],
    );
    for (i, sec) in layout.sections.iter().enumerate() {
        if sec.depth == 0 {
            continue;
        }
        let class = class_of(sec.node);
        let clip = format!("{scope}-clip-section-{i}");
        w.open(
            "g",
            &[
                ("class", s("treemapSection")),
                (
                    "transform",
                    s(format!("translate({},{})", js(sec.x), js(sec.y))),
                ),
            ],
        );
        w.leaf(
            "rect",
            &[
                ("width", n(sec.width)),
                ("height", n(SECTION_HEADER_HEIGHT)),
                ("class", s("treemapSectionHeader")),
                ("fill", s("none")),
            ],
        );
        w.open("clipPath", &[("id", s(&clip))]);
        w.leaf(
            "rect",
            &[
                ("width", n(f64::max(0.0, sec.width - 12.0))),
                ("height", n(SECTION_HEADER_HEIGHT)),
            ],
        );
        w.close();
        let rect = with_class(
            vec![
                ("width", n(sec.width)),
                ("height", n(sec.height)),
                ("class", s(format!("treemapSection section{i}"))),
                ("fill", s(fill(sec.fill))),
                ("fill-opacity", n(0.6)),
                ("stroke", s(peer(sec.peer))),
                ("stroke-width", n(2.0)),
                ("stroke-opacity", n(0.4)),
            ],
            &class.shape,
        );
        w.leaf("rect", &rect);
        let label = with_class(
            vec![
                ("class", s("treemapSectionLabel")),
                ("x", n(6.0)),
                ("y", n(SECTION_HEADER_HEIGHT / 2.0)),
                ("dominant-baseline", s("middle")),
                ("font-weight", s("bold")),
                ("font-size", px(sec.label_size)),
                ("fill", s(pick(&labels, sec.label_colour))),
                ("clip-path", s(format!("url(#{clip})"))),
            ],
            &class.text,
        );
        w.open("text", &label);
        w.text(&display_entities(&sec.label));
        w.close();
        if config.show_values && !sec.value.is_empty() {
            let value = with_class(
                vec![
                    ("class", s("treemapSectionValue")),
                    ("x", n(sec.width - 10.0)),
                    ("y", n(SECTION_HEADER_HEIGHT / 2.0)),
                    ("text-anchor", s("end")),
                    ("dominant-baseline", s("middle")),
                    ("font-style", s("italic")),
                    ("font-size", px(sec.value_size)),
                    ("fill", s(pick(&labels, sec.label_colour))),
                ],
                &class.text,
            );
            w.open("text", &value);
            w.text(&sec.value);
            w.close();
        }
        w.close();
    }
    for (i, leaf) in layout.leaves.iter().enumerate() {
        let class = class_of(leaf.node);
        let selector = leaf
            .node
            .and_then(|k| model.nodes[k].class_selector.as_deref())
            .map(|c| format!(" {c}"))
            .unwrap_or_default();
        let clip = format!("{scope}-clip-{i}");
        w.open(
            "g",
            &[
                (
                    "class",
                    s(format!("treemapNode treemapLeafGroup leaf{i}{selector}")),
                ),
                (
                    "transform",
                    s(format!("translate({},{})", js(leaf.x), js(leaf.y))),
                ),
            ],
        );
        let colour = fill(leaf.fill);
        let rect = with_class(
            vec![
                ("width", n(leaf.width)),
                ("height", n(leaf.height)),
                ("class", s("treemapLeaf")),
                ("fill", s(&colour)),
                ("fill-opacity", n(0.3)),
                ("stroke", s(&colour)),
                ("stroke-width", n(3.0)),
            ],
            &class.shape,
        );
        w.leaf("rect", &rect);
        if leaf.label_shown {
            w.open("clipPath", &[("id", s(&clip))]);
            w.leaf(
                "rect",
                &[
                    ("width", n(f64::max(0.0, leaf.width - 4.0))),
                    ("height", n(f64::max(0.0, leaf.height - 4.0))),
                ],
            );
            w.close();
            let label = with_class(
                vec![
                    ("class", s("treemapLabel")),
                    ("x", n(leaf.width / 2.0)),
                    ("y", n(leaf.height / 2.0)),
                    ("text-anchor", s("middle")),
                    ("dominant-baseline", s("middle")),
                    ("font-size", px(leaf.label_size)),
                    ("fill", s(pick(&labels, leaf.label_colour))),
                    ("clip-path", s(format!("url(#{clip})"))),
                ],
                &class.text,
            );
            w.open("text", &label);
            w.text(&display_entities(&leaf.label));
            w.close();
            if leaf.value_shown {
                let value = with_class(
                    vec![
                        ("class", s("treemapValue")),
                        ("x", n(leaf.width / 2.0)),
                        ("y", n(leaf.value_y)),
                        ("text-anchor", s("middle")),
                        ("dominant-baseline", s("hanging")),
                        ("font-size", px(leaf.value_size)),
                        ("fill", s(pick(&labels, leaf.label_colour))),
                        ("clip-path", s(format!("url(#{clip})"))),
                    ],
                    &class.text,
                );
                w.open("text", &value);
                w.text(&leaf.value);
                w.close();
            }
        }
        w.close();
    }
    w.close();
    w.close();
    w.finish()
}
