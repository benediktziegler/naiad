// Writes what mermaid 12.3.0's `src/diagrams/architecture/svgDraw.ts` draws, with the look of
// `src/diagrams/architecture/architectureStyles.ts` and the theme variables v12 gives it
// (`archEdgeColor`, `archEdgeArrowColor`, `archEdgeWidth`, `archGroupBorderColor`,
// `archGroupBorderWidth`), in Mermaid 13's SVG style (`@mermaid-js/core` 13.0.0-alpha.2 root,
// theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a drawn architecture diagram. Mermaid 13 has no
//! architecture diagram yet, so this output is naiad's own: the geometry is Mermaid 12's, the
//! look is Mermaid 13's. v12 styles the drawing with a stylesheet; naiad writes the same
//! paint on the elements.

use naiad_core::svg::{Attr, Root, SvgWriter, Value, num, open_root};
use naiad_core::theme::Theme;

use crate::config::ArchitectureConfig;
use crate::draw::{ArchitectureDrawing, Element, Piece};
use crate::model::ArchitectureModel;

/// The paint v12's stylesheet gives the drawing.
struct Paint {
    edge: String,
    arrow: String,
    border: String,
    edge_width: String,
    border_width: String,
    text: String,
}

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

/// An attribute as naiad writes numbers.
fn value(v: &crate::draw::AttrValue) -> String {
    v.0.iter()
        .map(|p| match p {
            Piece::Text(t) => t.clone(),
            Piece::Num(n) => num(*n),
        })
        .collect()
}

/// The inline style of `.node-icon-text > div`.
const ICON_TEXT_DIV: &str = "color: #fff; margin: 1px; height: fit-content; text-align: center; \
                             overflow: hidden; display: -webkit-box; -webkit-box-orient: vertical; ";

fn write(w: &mut SvgWriter, e: &Element, paint: &Paint, in_icon: bool) {
    let class = e.attr("class");
    let class = class.as_deref();
    // Only there for v12's text boxes: an empty rect.
    if e.tag == "rect" && class == Some("background") {
        return;
    }
    let mut attrs: Vec<Attr> = Vec::with_capacity(e.attrs.len() + 4);
    for (name, v) in &e.attrs {
        if *name == "data-icon" {
            continue;
        }
        let mut text = value(v);
        if e.tag == "div" && *name == "style" {
            text = if class == Some("node-icon-text") {
                format!("display: flex; align-items: center; {text}")
            } else {
                format!("{ICON_TEXT_DIV}{text}")
            };
        }
        attrs.push((name, s(text)));
    }
    match (e.tag, class) {
        ("path", Some("edge")) => {
            attrs.extend([
                ("stroke", s(&paint.edge)),
                ("stroke-width", s(&paint.edge_width)),
                ("fill", s("none")),
            ]);
        }
        ("polygon", Some("arrow")) => attrs.push(("fill", s(&paint.arrow))),
        ("path" | "rect", Some("node-bkg")) => {
            attrs.extend([
                ("fill", s("none")),
                ("stroke", s(&paint.border)),
                ("stroke-width", s(&paint.border_width)),
                ("stroke-dasharray", s("8")),
            ]);
        }
        ("text", _) if !in_icon => attrs.push(("fill", s(&paint.text))),
        ("div", Some("node-icon-text")) => {
            attrs.insert(0, ("xmlns", s("http://www.w3.org/1999/xhtml")));
        }
        _ => {}
    }
    let in_icon = in_icon || e.tag == "svg";
    if e.children.is_empty() && e.text.as_deref().is_none_or(str::is_empty) {
        w.leaf(e.tag, &attrs);
        return;
    }
    w.open(e.tag, &attrs);
    if let Some(t) = &e.text {
        w.text(t);
    }
    for c in &e.children {
        write(w, c, paint, in_icon);
    }
    w.close();
}

/// Writes the drawing as an SVG document.
pub fn render_architecture(
    model: &ArchitectureModel,
    drawing: &ArchitectureDrawing,
    config: &ArchitectureConfig,
    theme: &Theme,
    id: &str,
) -> String {
    let var = |name: &str, fallback: &str| format!("var(--mermaid-{name},{fallback})");
    let line = theme.color("lineColor");
    let paint = Paint {
        edge: var("archEdgeColor", &line),
        arrow: var("archEdgeArrowColor", &line),
        border: var("archGroupBorderColor", &theme.color("nodeBorder")),
        edge_width: var("archEdgeWidth", "3"),
        border_width: var("archGroupBorderWidth", "2px"),
        text: theme.color("textColor"),
    };
    let font = theme.font();
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-architecture",
            roledescription: "architecture",
            view_box: drawing.view_box,
            use_max_width: config.use_max_width,
            id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
            theme,
            font_family: &font,
            font_size: Some("16px"),
        },
    );
    for layer in &drawing.layers {
        write(&mut w, layer, &paint, false);
    }
    w.close();
    w.finish()
}
