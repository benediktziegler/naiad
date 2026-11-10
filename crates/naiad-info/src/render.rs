// Ported from @mermaid-js/diagram-info 13.0.0-alpha.1, `src/render.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for an info diagram.

use naiad_core::preprocess::js_trim;
use naiad_core::svg::{Root, SvgWriter, Value, open_root};
use naiad_core::theme::Theme;

use crate::layout::InfoLayout;
use crate::model::InfoModel;

/// Writes the info diagram as an SVG document: `v<version>`.
pub fn render_info(model: &InfoModel, layout: &InfoLayout, theme: &Theme, id: &str) -> String {
    // Read before the root style is written, so it declares its alias.
    let fill = theme.color("textColor");
    let font = theme.font();
    let b = layout.bounds;
    let mut w = SvgWriter::new();
    // v12's `configureSvgSize(svg, 100, 400, true)`: always the full width, up to the canvas.
    open_root(
        &mut w,
        &Root {
            class: "mermaid-info",
            roledescription: "info",
            view_box: [b.x, b.y, b.width.ceil(), b.height.ceil()],
            use_max_width: true,
            id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    let s = |v: &str| Some(Value::Str(v.to_owned()));
    w.open(
        "text",
        &[
            ("class", s("version")),
            ("data-ast", s("info")),
            ("x", Some(Value::Num(layout.x))),
            ("y", Some(Value::Num(layout.y))),
            ("font-size", Some(Value::Num(layout.font_size))),
            ("text-anchor", s("middle")),
            ("fill", s(&fill)),
        ],
    );
    w.text(&layout.text);
    w.close();
    w.close();
    w.finish()
}
