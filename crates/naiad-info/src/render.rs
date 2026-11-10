// Draws what mermaid 12.3.0's `src/diagrams/info/infoRenderer.ts` draws, in Mermaid 13's SVG
// style (`@mermaid-js/core` 13.0.0-alpha.2 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for an info diagram. Mermaid 13 has no info diagram yet, so this
//! output is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's.

use naiad_core::svg::{Root, SvgWriter, Value, open_root};
use naiad_core::theme::Theme;

use crate::model::InfoModel;

/// The diagram's size: v12 sizes the SVG 400 wide and 100 high (`configureSvgSize(svg, 100,
/// 400, true)`), with no viewBox; naiad gives it that viewBox.
pub const SIZE: [f64; 2] = [400.0, 100.0];

/// Where v12 draws the version: centred on this point (`x`, `y`).
pub const VERSION_AT: [f64; 2] = [100.0, 40.0];

/// The version's font size.
pub const VERSION_FONT_SIZE: f64 = 32.0;

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// Writes the info diagram as an SVG document: `v<version>`.
pub fn render_info(model: &InfoModel, theme: &Theme, id: &str) -> String {
    let font = theme.font();
    // Asked for before `open_root`, which defines the aliases the diagram has used.
    let fill = theme.color("textColor");
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-info",
            roledescription: "info",
            view_box: [0.0, 0.0, SIZE[0], SIZE[1]],
            use_max_width: true,
            id,
            title: "",
            desc: "",
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    w.open("g", &[]);
    w.open(
        "text",
        &[
            ("x", n(VERSION_AT[0])),
            ("y", n(VERSION_AT[1])),
            ("class", s("version")),
            ("font-size", n(VERSION_FONT_SIZE)),
            ("text-anchor", s("middle")),
            ("fill", s(fill)),
        ],
    );
    w.text(&format!("v{}", model.version()));
    w.close();
    w.close();
    w.close();
    w.finish()
}
