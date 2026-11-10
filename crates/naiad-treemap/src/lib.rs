//! Treemaps for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 ships a treemap of its own since `13.0.0-alpha.2`
//! (`@mermaid-js/diagram-treemap`), a rewrite that draws differently. Until naiad ports it, this
//! crate draws Mermaid 12's, so there is no upstream output to match byte for byte. This crate
//! ports Mermaid 12.3.0's treemap (its Langium grammar from `@mermaid-js/parser` 2.0.1, the DB,
//! d3's squarified treemap and d3-format for the values, and the renderer's geometry and label
//! fitting) and draws it in Mermaid 13's SVG style. The tests check the parse model and the
//! geometry against Mermaid 12; the SVG itself is naiad's own.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. d3: Copyright 2010-2026
//! Mike Bostock, ISC License. See `THIRD_PARTY_NOTICES` at the repository root.

mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;

pub use config::{MAX_SIZE, TreemapConfig};
pub use layout::{
    Bounds, COMPLEX_LEAVES, LeafDraw, SECTION_HEADER_HEIGHT, SECTION_INNER_PADDING,
    SECTION_LABEL_SIZE, SECTION_VALUE_SIZE, SectionDraw, TITLE_HEIGHT, TITLE_SIZE, TreemapLayout,
    ValueFormat, layout_treemap,
};
pub use model::{ClassDef, Node, TreemapModel};
pub use parser::{NODE_LIMIT, TEXT_LIMIT, detect, parse};
pub use render::render_treemap;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "treemap";

/// Parses, lays out and renders a treemap with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_treemap::render_svg(
///     "treemap\n\"Fruit\"\n  \"Apples\": 3\n  \"Pears\": 2",
///     &naiad_treemap::TreemapConfig::default(),
///     &TableMeasurer,
///     "fruit",
/// )
/// .unwrap();
/// assert!(svg.starts_with("<svg"));
/// ```
///
/// # Errors
///
/// [`Error::Parse`] when the source has errors; warnings alone do not fail.
pub fn render_svg(
    src: &str,
    config: &TreemapConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<String, Error> {
    render_preprocessed(
        src,
        &naiad_core::preprocess::preprocess(src),
        config,
        &ThemeConfig::default(),
        measurer,
        id,
    )
    .map(|r| r.svg)
}

/// [`render_svg`] for a source that is already preprocessed, with the warnings. The first
/// warning is always `EXPERIMENTAL_DIAGRAM`.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, when the values add up to
/// more than a JavaScript number holds (`TREEMAP_VALUE`), or when a `$` value format does not
/// read (`TREEMAP_VALUE_FORMAT`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &TreemapConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parse(src, Some(pre));
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    let model = match model {
        Some(m) if !diagnostics.iter().any(|d| d.severity == Severity::Error) => m,
        _ => return Err(Error::Parse { diagnostics }),
    };
    let theme = Theme::new(theme, id, &mut diagnostics);
    let mut warnings = diagnostics;
    warnings.insert(
        0,
        Diagnostic::warning(
            "EXPERIMENTAL_DIAGRAM",
            "Treemaps are experimental: naiad has not ported Mermaid 13's yet, so it draws Mermaid \
             12's diagram in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "TREEMAP_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let family = theme.value("fontFamily");
    let laid = match layout_treemap(&model, config, measurer, &family) {
        Ok(l) => l,
        Err(d) => {
            warnings.push(d);
            return Err(Error::Parse {
                diagnostics: warnings,
            });
        }
    };
    let svg = render_treemap(&model, &laid, config, &theme, id, &mut warnings);
    Ok(Rendered { svg, warnings })
}
