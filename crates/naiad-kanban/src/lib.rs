//! Kanban boards for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-kanban`): columns of cards, each card with an optional ticket,
//! assignee and priority.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod ascii;
mod config;
mod icons;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tokens;

pub use ascii::TooLarge;
pub use config::{
    Ignored, KANBAN_CONFIG_IGNORED, KanbanConfig, MAX_LENGTH, MIN_SECTION_WIDTH, PADDING,
    SECTION_WIDTH,
};
pub use icons::kanban_icon_name;
pub use layout::{
    Bar, CardLayout, ColumnLayout, FONT_WEIGHT, KanbanLayout, Placed, Rect, layout_kanban,
};
pub use model::{
    BAR_PRIORITIES, Column, Item, KanbanModel, NO_BAR_PRIORITY, PriorityKind, is_bar_priority,
    is_known_priority,
};
pub use parser::{
    KANBAN_DATA_EMPTY, KANBAN_DECORATION_BEFORE_ITEM, KANBAN_ITEM_WITHOUT_COLUMN, KANBAN_SHAPE,
    ParseOptions, detect, parse, parse_with,
};
pub use render::{KANBAN_PRIORITY, render_kanban};

use naiad_core::ascii::{AsciiOptions, CellMeasurer, TextRendered};
use naiad_core::preprocess::Preprocessed;
use naiad_core::text::{Font, Measurer};
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "kanban";

/// Parses, lays out and renders a kanban board with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_kanban::render_svg(
///     "kanban\n  todo[Todo]\n    t1[Write the docs]@{ assigned: knsv, priority: High }",
///     &naiad_kanban::KanbanConfig::default(),
///     &TableMeasurer,
///     "board",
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
    config: &KanbanConfig,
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
) -> Result<(KanbanModel, Theme, Vec<Diagnostic>), Error> {
    let (model, mut diagnostics) =
        parse_with(src, Some(pre), &ParseOptions::with_limits(&theme.limits));
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(theme, &[&tables::KANBAN], id, &mut diagnostics);
    Ok((model, theme, diagnostics))
}

/// Lays `model` out in px or in cells, adding the config warnings.
fn laid_out(
    model: &KanbanModel,
    config: &KanbanConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    cells: bool,
    warnings: &mut Vec<Diagnostic>,
) -> KanbanLayout {
    let font = Font {
        family: theme.value("fontFamily"),
        size: theme.number("fontSize"),
        weight: FONT_WEIGHT,
    };
    let (laid, ignored) = layout_kanban(model, config, font, measurer, cells, theme);
    warnings.extend(
        ignored
            .into_iter()
            .map(|(_, m)| Diagnostic::warning(KANBAN_CONFIG_IGNORED, m, Range::default())),
    );
    warnings.extend(theme.inline().take());
    laid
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
    config: &KanbanConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, theme, mut warnings) = prepare(src, pre, theme, id)?;
    let laid = laid_out(&model, config, &theme, measurer, false, &mut warnings);
    if let Some(bad) = laid.first_non_finite() {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    let svg = render_kanban(&model, &laid, &theme, config, id, &mut warnings);
    Ok(Rendered { svg, warnings })
}

/// Parses a kanban board and draws it as text (upstream's `format: 'ascii'`), with the
/// warnings. `ascii` holds the resolved `ascii` options.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, [`Error::Internal`] when
/// the drawing is too large to draw as text.
pub fn render_ascii_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &KanbanConfig,
    theme: &ThemeConfig,
    ascii: &AsciiOptions,
    id: &str,
) -> Result<TextRendered, Error> {
    let (model, theme, mut warnings) = prepare(src, pre, theme, id)?;
    let laid = laid_out(&model, config, &theme, &CellMeasurer, true, &mut warnings);
    let (text, dropped) =
        ascii::ascii(&model, &laid, config, &theme, ascii).map_err(|_| Error::Internal {
            message: "the drawing is too large to draw as text".into(),
        })?;
    warnings.extend(dropped);
    Ok(TextRendered::new(text, warnings))
}
