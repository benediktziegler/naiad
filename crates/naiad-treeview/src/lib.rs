//! Tree views (`treeView-beta`) for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 has no tree view yet, so there is no upstream output to match
//! byte for byte. This crate ports Mermaid 12.3.0's tree view (its box-drawing preprocessor,
//! its Langium grammar from `@mermaid-js/parser` 2.0.1, the DB, and the renderer's geometry and
//! icon choice) and draws it in Mermaid 13's SVG style. The tests check the parse model and the
//! geometry against Mermaid 12; the SVG itself is naiad's own.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod boxdraw;
mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;

pub use config::{MAX_LENGTH, TreeViewConfig};
pub use layout::{
    DESC_GAP, FONT_SIZE, ICON_GAP, ICON_PREFIX, ICON_SIZE, Line, Row, TreeViewLayout, layout_tree,
    node_icon,
};
pub use model::{Node, TreeViewModel};
pub use parser::{NODE_LIMIT, detect, parse};
pub use render::render_tree_view;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "treeView";

/// Parses, lays out and renders a tree view with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_treeview::render_svg(
///     "treeView-beta\n  src/\n    main.rs\n  Cargo.toml",
///     &naiad_treeview::TreeViewConfig::default(),
///     &TableMeasurer,
///     "files",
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
    config: &TreeViewConfig,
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
/// [`Error::Parse`] when the source or its preprocessing has errors.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &TreeViewConfig,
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
            "Tree views are experimental: Mermaid 13 does not have them yet, so naiad draws \
             Mermaid 12's diagram in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "TREEVIEW_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let family = theme.value("fontFamily");
    let laid = layout_tree(&model, config, measurer, &family);
    let svg = render_tree_view(&model, &laid, config, &theme, id);
    Ok(Rendered { svg, warnings })
}
