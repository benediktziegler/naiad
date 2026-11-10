//! Use case diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org): Mermaid 12's
//! `usecase-beta`.
//!
//! **Experimental.** Mermaid 13 (`13.0.0-alpha.2`, the release naiad ports) has no use case
//! diagrams yet, so there is no upstream output to match byte for byte. This crate ports
//! Mermaid 12.3.0's (the Chevrotain lexer and parser, the visitor and model builder, the DB's
//! `getData`, and the geometry of the unified renderer's use case shapes laid out with dagre)
//! and draws them in Mermaid 13's SVG style. The tests check the parse model and the geometry
//! against Mermaid 12; the SVG itself is naiad's own and may change when Mermaid 13 ships use
//! case diagrams.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod json;
mod label;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod scene;
mod shapes;

pub use config::{MAX_SIZE, UsecaseConfig};
pub use json::{DEPTH_LIMIT, JsonRow};
pub use layout::{DRAW_LIMIT, UsecaseLayout, layout_usecase};
pub use model::{EDGE_LIMIT, EdgeData, LabelType, NODE_LIMIT, NodeData, UsecaseData, UsecaseModel};
pub use parser::{detect, parse};
pub use render::render_usecase;
pub use scene::{El, Kind, Text};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id of `usecase-beta`, as Mermaid names it.
pub const ID: &str = "usecase";

/// Parses, lays out and renders a use case diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_usecase::render_svg(
///     "usecase-beta\nactor User\nUser --> Login",
///     &naiad_usecase::UsecaseConfig::default(),
///     &TableMeasurer,
///     "uc",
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
    config: &UsecaseConfig,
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
/// warning is always `EXPERIMENTAL_DIAGRAM`; refused config values warn
/// `USECASE_CONFIG_IGNORED`.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and when Mermaid 12
/// could not draw the diagram either (`USECASE_LAYOUT`: an empty system boundary, an element
/// without a name) or naiad's drawing limits stop it.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &UsecaseConfig,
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
    // v12 colours actors as sequence diagrams do (`actorBkg`, `actorBorder`, `actorTextColor`).
    let theme = Theme::with_tables(
        theme,
        &[&naiad_core::theme::tables::SEQUENCE],
        id,
        &mut diagnostics,
    );
    let mut warnings = diagnostics;
    warnings.insert(0, render::experimental());
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "USECASE_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let family = theme.value("fontFamily");
    let data = model.data(config, &|s| naiad_marked::html::purify(s));
    let laid = match layout_usecase(data, measurer, &family, id) {
        Ok(l) => l,
        Err(d) => {
            warnings.push(d);
            return Err(Error::Parse {
                diagnostics: warnings,
            });
        }
    };
    let svg = render_usecase(&model, &laid, config, &theme, id, &mut warnings);
    Ok(Rendered { svg, warnings })
}
