//! Venn diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-venn`): area-proportional circles for sets (`venn-beta`), their
//! overlaps, labels, text nodes placed inside the areas and per-area styles.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. venn.js: Copyright (c)
//! 2013 Ben Frederickson, Copyright (c) 2021 Samuel Gratzl, MIT License. fmin: Copyright (c)
//! 2016, Ben Frederickson, BSD-3-Clause License. See `THIRD_PARTY_NOTICES` at the repository
//! root.

mod colour;
mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
pub mod solver;
mod text;
mod tokens;

pub use config::{Options, VennConfig};
pub use layout::{
    AreaKind, AreaLayout, Debug, Fonts, Placed, REFERENCE_WIDTH, Rect, SetCircle, TextArea,
    TextNodeLayout, VENN_SLOTS, VENN_ZERO_SET, VennLayout, layout_venn,
};
pub use model::{Properties, Style, Subset, TextNode, VennModel};
pub use parser::{
    VENN_DUPLICATE, VENN_EMPTY, VENN_INVALID_SIZE, VENN_UNION_ONE_SET, VENN_UNKNOWN_SET,
    VENN_UNKNOWN_TARGET, detect, parse, parse_with_limits,
};
pub use render::render_venn;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "venn";

/// Parses, lays out and renders a venn diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_venn::render_svg(
///     "venn-beta\n  set A[\"Apples\"]:10\n  set B:8\n  union A,B:3\n",
///     &naiad_venn::VennConfig::default(),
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
    config: &VennConfig,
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

/// [`render_svg`] for a source that is already preprocessed, with the warnings.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, or when the circles would
/// take too long to lay out (`LAYOUT_LIMIT`, naiad's own), and [`Error::Internal`] when a
/// number is not finite (upstream's `Cannot write the number Infinity into SVG`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &VennConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parser::parse_with_limits(src, Some(pre), &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let authored = |name: &str| {
        theme
            .variables
            .as_ref()
            .and_then(|v| v.get(name))
            .and_then(|v| v.as_str())
            .is_some_and(|v| naiad_core::svg::check_css_color(v).is_some())
    };
    let theme = Theme::with_tables(theme, &[&tables::VENN], id, &mut diagnostics);
    let options = config.options();
    let laid = match layout_venn(
        &model,
        &options,
        &theme.value("fontFamily"),
        measurer,
        theme.inline(),
        &mut diagnostics,
    ) {
        Ok(l) => l,
        Err(solver::LayoutError::Thrown(message)) => return Err(Error::Internal { message }),
        Err(solver::LayoutError::TooMuchWork) => {
            diagnostics.push(Diagnostic::error(
                "LAYOUT_LIMIT",
                "The diagram is too large to lay out: naiad stops the layout after a bounded \
                 amount of work.",
                Range::default(),
            ));
            return Err(Error::Parse { diagnostics });
        }
    };
    diagnostics.extend(theme.inline().take());
    let svg = render_venn(
        &model,
        &laid,
        &theme,
        &authored,
        options.use_max_width,
        id,
        &mut diagnostics,
    )?;
    Ok(Rendered {
        svg,
        warnings: diagnostics,
    })
}
