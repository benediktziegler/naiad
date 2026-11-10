//! Kanban diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 ships a kanban diagram of its own since `13.0.0-alpha.2`
//! (`@mermaid-js/diagram-kanban`), a rewrite that draws differently. Until naiad ports it, this
//! crate draws Mermaid 12's, so there is no upstream output to match byte for byte. This crate
//! ports Mermaid 12.3.0's kanban diagram (its jison grammar, run from its own LALR tables, the DB,
//! the markdown labels through [`naiad_marked`], and the renderer's geometry) and draws it in
//! Mermaid 13's SVG style. The tests check the parse model and the geometry against Mermaid 12; the
//! SVG itself is naiad's own.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. jison: Copyright (c)
//! 2009-2014 Zachary Carter, MIT License. marked: Copyright (c) 2018+, MarkedJS; Copyright (c)
//! 2011-2018, Christopher Jeffrey, MIT License. See `THIRD_PARTY_NOTICES` at the repository
//! root.

mod config;
mod layout;
mod lexer;
mod markdown;
mod model;
mod parser;
mod render;
mod tables;

pub use config::{KanbanConfig, MAX_SECTION_WIDTH};
pub use layout::{ItemDraw, KanbanLayout, LabelDraw, SectionDraw, layout_kanban};
pub use model::{KanbanModel, KanbanNode};
pub use parser::{DRAW_LIMIT, NODE_LIMIT, TEXT_LIMIT, detect, parse};
pub use render::render_kanban;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::{Font, Measurer};
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "kanban";

/// Parses, lays out and renders a kanban diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_kanban::render_svg(
///     "kanban\n  todo[To do]\n    a[Write the docs]\n  done[Done]\n    b[Ship it]",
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

/// [`render_svg`] for a source that is already preprocessed, with the warnings. The first
/// warning is always `EXPERIMENTAL_DIAGRAM`.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, or when Mermaid 12 could
/// not draw the diagram either.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &KanbanConfig,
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
            "Kanban diagrams are experimental: naiad has not ported Mermaid 13's yet, so it draws \
             Mermaid 12's diagram in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "KANBAN_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let font = Font {
        family: theme.value("fontFamily"),
        size: theme.number("fontSize"),
        weight: 400,
    };
    let laid = match layout_kanban(&model, config, &font, measurer) {
        Ok(l) => l,
        Err(d) => {
            warnings.push(d);
            return Err(Error::Parse {
                diagnostics: warnings,
            });
        }
    };
    let svg = render_kanban(&laid, &theme, id, &mut warnings);
    Ok(Rendered { svg, warnings })
}
