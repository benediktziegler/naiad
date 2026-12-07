//! Tree views for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-treeview`): a file tree, one row per name, indented by depth, with
//! connectors, optional icons, descriptions and highlighted rows. Pasted `tree(1)` output reads
//! as it is.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod ascii;
mod boxdraw;
mod config;
mod convert;
mod icons;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod text;
mod tokens;

pub use config::{TREEVIEW_CONFIG_INVALID, TreeViewConfig, TreeViewOptions};
pub use icons::resolve_icon;
pub use layout::{
    Icon, Line, LineKind, Rect, Row, Text, TreeViewLayout, layout_tree_view, metrics,
};
pub use model::{TreeNode, TreeViewModel, highlighted};
pub use parser::{
    TREEVIEW_ANNOTATION_NEXT_LINE, TREEVIEW_NAME_READ_AS_TITLE, TREEVIEW_NODES_ON_ONE_LINE,
    TREEVIEW_TRAILING_BLANK, detect, parse, parse_with_limits,
};
pub use render::{ICON_NOT_RENDERED, render_tree_view};

use naiad_core::ascii::{AsciiOptions, CellMeasurer, TextRendered};
use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "treeView";

/// Parses, lays out and renders a treeView with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_treeview::render_svg(
///     "treeView-beta\n  src/\n    main.rs\n  README.md",
///     &naiad_treeview::TreeViewConfig::default(),
///     &TableMeasurer,
///     "tree",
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

/// Parses `src` and builds the render's theme; the warnings so far.
fn prepare(
    src: &str,
    pre: &Preprocessed,
    theme: &ThemeConfig,
    id: &str,
) -> Result<(TreeViewModel, Theme, Vec<Diagnostic>), Error> {
    let (model, mut diagnostics) = parser::parse_with_limits(src, Some(pre), &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(theme, &[&tables::TREEVIEW], id, &mut diagnostics);
    Ok((model, theme, diagnostics))
}

/// [`render_svg`] for a source that is already preprocessed, with the warnings.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and [`Error::Internal`]
/// when a length is not finite (upstream's `Cannot write the number Infinity into SVG`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &TreeViewConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, theme, mut warnings) = prepare(src, pre, theme, id)?;
    let options = config.options(Some(&mut warnings));
    let family = theme.value("fontFamily");
    let size = theme.number("treeViewLabelFontSize");
    let laid = layout_tree_view(&model, &options, &theme, &family, size, measurer);
    // The labels' warnings, before the render's.
    warnings.extend(theme.inline().take());
    let b = laid.bounds;
    if let Some(bad) = [b.x, b.y, b.width, b.height]
        .into_iter()
        .find(|v| !v.is_finite())
    {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    let svg = render_tree_view(
        &model,
        &laid,
        &theme,
        config.use_max_width(),
        id,
        &mut warnings,
    );
    Ok(Rendered { svg, warnings })
}

/// Parses a treeView and draws it as text (upstream's `format: 'ascii'`), with the warnings.
/// `ascii` holds the resolved `ascii` options.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors.
pub fn render_ascii_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &TreeViewConfig,
    theme: &ThemeConfig,
    ascii: &AsciiOptions,
    id: &str,
) -> Result<TextRendered, Error> {
    let (model, theme, mut warnings) = prepare(src, pre, theme, id)?;
    let options = config.options(Some(&mut warnings));
    // Upstream lays the tree out in cells before the text hook, which does not read the layout;
    // the layout's label reading warns there (#1368).
    let family = theme.value("fontFamily");
    let size = theme.number("treeViewLabelFontSize");
    layout_tree_view(&model, &options, &theme, &family, size, &CellMeasurer);
    warnings.extend(theme.inline().take());
    let (text, dropped) = ascii::ascii(&model, config, ascii);
    warnings.extend(dropped);
    Ok(TextRendered::new(text, warnings))
}
