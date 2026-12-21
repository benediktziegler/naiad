// Ported from the root `<svg>` element that every @mermaid-js/diagram-* 13.0.0-alpha.2 plugin
// writes in `dist/render/render.js` (the same attributes, title and desc in each), and from
// @mermaid-js/shared 13.0.0, `src/svg/document.ts` (`openSvgRoot`: the `id`, `reducedMotion`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The root `<svg>` element with its accessible title and description.

use super::style::{reduced_motion_style, theme_style_sheet};
use super::writer::{Attr, SvgWriter, Value, px, style_text};
use crate::theme::Theme;

/// What a diagram's root `<svg>` element carries. Each diagram fills it from its layout,
/// config and theme; [`open_root`] writes the attributes in upstream's order.
#[derive(Debug, Clone, Copy)]
pub struct Root<'a> {
    /// The diagram's class after `mermaid`: `mermaid-pie`, `mermaid-flowchart`, …
    pub class: &'a str,
    /// `aria-roledescription`: `pie`, `flowchart`, `classDiagram`, …
    pub roledescription: &'a str,
    /// The `viewBox`: x, y, width and height, the size already rounded up.
    pub view_box: [f64; 4],
    /// `useMaxWidth`: `width="100%"` and a `max-width` style instead of a fixed size.
    pub use_max_width: bool,
    /// The render id, the prefix of the title and desc ids.
    pub id: &'a str,
    /// `accTitle`, trimmed; empty writes no `<title>`.
    pub title: &'a str,
    /// `accDescr`, trimmed; empty writes no `<desc>`.
    pub desc: &'a str,
    /// The render's theme. Its root style (the aliases read so far) goes on the root, so open
    /// the root after the diagram has read its fonts and paints; under `auto` the colours go
    /// to a scoped style sheet, and the theme's gradient goes to the writer.
    pub theme: &'a Theme,
    /// `font-family`.
    pub font_family: &'a str,
    /// `font-size`, where the diagram writes one.
    pub font_size: Option<&'a str>,
}

/// Opens the root `<svg>` and writes its `<title>` and `<desc>`; close it with
/// [`SvgWriter::close`] after the diagram.
pub fn open_root(w: &mut SvgWriter, root: &Root<'_>) {
    open_root_with(w, root, &[]);
}

/// [`open_root`] with `extra` attributes after `font-size` (packet's inherited `fill`,
/// `font-size` and `stroke-width`).
pub fn open_root_with(w: &mut SvgWriter, root: &Root<'_>, extra: &[Attr]) {
    open_root_full(w, root, extra, false);
}

/// [`open_root_with`] for a diagram that animates its edges step by step (upstream's
/// `reducedMotion`, D948): the root gets its style scope and a `<style>` that stops the
/// animation under `prefers-reduced-motion`.
pub fn open_root_full(w: &mut SvgWriter, root: &Root<'_>, extra: &[Attr], reduced_motion: bool) {
    let [_, _, width, height] = root.view_box;
    let max_width = root.use_max_width;
    let size = if max_width {
        vec![("max-width", px(width))]
    } else {
        vec![]
    };
    let s = |v: &str| Some(Value::Str(v.to_owned()));
    let auto = root.theme.auto_declarations();
    w.set_gradient(root.theme.gradient_def());
    let attrs: Vec<Attr> = vec![
        ("xmlns", s("http://www.w3.org/2000/svg")),
        ("id", s(root.id)),
        ("class", Some(Value::Str(format!("mermaid {}", root.class)))),
        ("viewBox", Some(Value::Nums(root.view_box.to_vec()))),
        (
            "width",
            Some(if max_width {
                Value::Str("100%".into())
            } else {
                Value::Num(width)
            }),
        ),
        ("height", (!max_width).then_some(Value::Num(height))),
        ("role", s("img")),
        ("aria-roledescription", s(root.roledescription)),
        (
            "aria-labelledby",
            (!root.title.is_empty()).then(|| Value::Str(format!("{}-title", root.id))),
        ),
        (
            "aria-describedby",
            (!root.desc.is_empty()).then(|| Value::Str(format!("{}-desc", root.id))),
        ),
        ("data-mermaid-version", s(crate::UPSTREAM_MERMAID_VERSION)),
        (
            "data-p",
            (auto.is_some() || reduced_motion).then(|| Value::Str(root.theme.scope().to_owned())),
        ),
        (
            "style",
            Some(Value::Str(style_text(&size, &root.theme.root_style_text()))),
        ),
        ("font-family", s(root.font_family)),
        ("font-size", root.font_size.and_then(s)),
    ];
    let attrs = [attrs.as_slice(), extra].concat();
    w.open("svg", &attrs);
    let scope = root.theme.scope();
    match &auto {
        Some((light, dark)) => {
            let mut css = theme_style_sheet(scope, light, dark);
            if reduced_motion {
                css.push_str(&reduced_motion_style(scope));
            }
            w.style_sheet(&css);
        }
        None if reduced_motion => w.style_sheet(&reduced_motion_style(scope)),
        None => {}
    }
    for (tag, text) in [("title", root.title), ("desc", root.desc)] {
        if !text.is_empty() {
            w.open(
                tag,
                &[("id", Some(Value::Str(format!("{}-{tag}", root.id))))],
            );
            w.text(text);
            w.close();
        }
    }
}
