// Ported from @mermaid-js/diagram-sankey 13.0.0-beta.5, `src/render/render.ts` and
// `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out sankey diagram.

use naiad_core::jsnum;
use naiad_core::svg::{
    LinearGradient, PathBuilder, Root, SvgWriter, Value, open_root, style_text, translate,
};
use naiad_core::text::LabelBox;
use naiad_core::theme::Theme;

use crate::config::{LabelStyle, LinkColor};
use crate::layout::{LINK_OPACITY, Label, LinkLayout, OUTLINE_WIDTH, SankeyLayout};
use crate::model::SankeyModel;

fn s(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// Writes the sankey diagram as an SVG document.
pub fn render_sankey(
    model: &SankeyModel,
    layout: &SankeyLayout,
    theme: &Theme,
    id: &str,
) -> String {
    // Every theme variable is read before the root, so its style declares them.
    let text = theme.color("textColor");
    let halo = (layout.label_style == LabelStyle::Outlined).then(|| theme.color("mainBkg"));
    let font = theme.font();
    let b = layout.bounds;
    let width = jsnum::max(1.0, b.width.ceil());
    let height = jsnum::max(1.0, b.height.ceil());
    let title = model
        .title
        .as_deref()
        .map(naiad_core::preprocess::js_trim)
        .unwrap_or("");
    let mut w = SvgWriter::new();
    // Sankey has no `accTitle`/`accDescr` syntax: the front matter's title is the accessible
    // name, as a `<title>`; it is never drawn.
    open_root(
        &mut w,
        &Root {
            class: "mermaid-sankey",
            roledescription: "sankey",
            view_box: [b.x, b.y, width, height],
            use_max_width: layout.use_max_width,
            id,
            title,
            desc: "",
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    // v12 L154–172: one `g.node` per node at its corner, holding its rect.
    w.open("g", &[("class", s("nodes"))]);
    for node in &layout.nodes {
        w.open(
            "g",
            &[
                ("class", s("node")),
                ("data-id", s(&node.ast)),
                ("data-ast", s(&node.ast)),
                ("transform", s(&translate(node.x0, node.y0))),
            ],
        );
        w.leaf(
            "rect",
            &[
                ("width", n(node.x1 - node.x0)),
                ("height", n(node.y1 - node.y0)),
                ("fill", s(&node.fill)),
            ],
        );
        w.close();
    }
    w.close();
    // v12 L206–225: `g.node-labels` in `textColor`, one `text` per node (`legacy`), or every
    // `sankey-label-bg` then every `sankey-label-fg` (`outlined`).
    w.open(
        "g",
        &[
            ("class", s("node-labels")),
            ("font-size", n(layout.font.size)),
            ("fill", s(&text)),
        ],
    );
    match &halo {
        Some(halo) => {
            let bg = [
                ("class", s("sankey-label-bg")),
                ("stroke", s(halo)),
                ("stroke-width", n(OUTLINE_WIDTH)),
                ("stroke-linejoin", s("round")),
            ];
            for node in &layout.nodes {
                label(&mut w, &node.ast, &node.label, &bg);
            }
            for node in &layout.nodes {
                label(
                    &mut w,
                    &node.ast,
                    &node.label,
                    &[("class", s("sankey-label-fg"))],
                );
            }
        }
        None => {
            for node in &layout.nodes {
                label(&mut w, &node.ast, &node.label, &[]);
            }
        }
    }
    w.close();
    // v12 L228–279: `g.links` holding one blended `g.link` per link, each with its path.
    w.open(
        "g",
        &[
            ("class", s("links")),
            ("fill", s("none")),
            ("stroke-opacity", n(LINK_OPACITY)),
        ],
    );
    let blend = style_text(&[("mix-blend-mode", "multiply".to_owned())], "");
    for link in &layout.links {
        w.open(
            "g",
            &[
                ("class", s("link")),
                ("data-id", s(&link.ast)),
                ("data-ast", s(&link.ast)),
                ("style", s(&blend)),
            ],
        );
        let [from, c1, c2, to] = link.path;
        let d = PathBuilder::new()
            .move_to(from.x, from.y)
            .curve_to(c1.x, c1.y, c2.x, c2.y, to.x, to.y)
            .done();
        let stroke = stroke(&mut w, layout, link, theme.scope());
        w.leaf(
            "path",
            &[
                ("d", s(&d)),
                ("stroke", s(&stroke)),
                ("stroke-width", n(link.stroke_width)),
            ],
        );
        w.close();
    }
    w.close();
    w.close();
    w.finish()
}

/// A label (D395, #1368). One line of one unstyled run is v12's `text` at the label's anchor,
/// `dy` below the node's centre. Any other label (tags, a markdown string, line breaks) is the
/// writer's block of lines and runs, aligned left inside the label's box.
fn label(w: &mut SvgWriter, ast: &str, label: &Label, attrs: &[(&'static str, Option<Value>)]) {
    let mut all = attrs.to_vec();
    let Some(line) = &label.line else {
        let b = &label.bbox;
        let text = LabelBox {
            left: true,
            ..label.text.clone()
        };
        all.push(("data-id", s(ast)));
        w.label(&text, b.x + b.width / 2.0, b.y + text.height / 2.0, &all);
        return;
    };
    all.extend([
        ("data-id", s(ast)),
        ("x", n(label.x)),
        ("y", n(label.y)),
        ("dy", n(label.dy)),
        ("text-anchor", s(if label.end { "end" } else { "start" })),
    ]);
    w.open("text", &all);
    w.text(line);
    w.close();
}

/// A link's stroke by `linkColor`: its source's or target's fill, one colour for all, or a
/// user-space gradient from the source's colour at its start to the target's at its end.
fn stroke(w: &mut SvgWriter, layout: &SankeyLayout, link: &LinkLayout, scope: &str) -> String {
    match &layout.link_color {
        LinkColor::Source => link.source_fill.clone(),
        LinkColor::Target => link.target_fill.clone(),
        LinkColor::Color(c) => c.clone(),
        LinkColor::Gradient => w.linear_gradient(
            scope,
            &LinearGradient {
                x1: link.path[0].x,
                x2: link.path[3].x,
                y: 0.0,
                from: &link.source_fill,
                to: &link.target_fill,
            },
        ),
    }
}
