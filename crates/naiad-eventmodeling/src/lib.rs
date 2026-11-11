//! Event models (`eventmodeling`) for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 has no event models yet, so there is no upstream output to
//! match byte for byte. This crate ports Mermaid 12.3.0's event model (its Langium grammar from
//! `@mermaid-js/parser` 2.0.1, the DB that places swimlanes, boxes and relations, and the
//! renderer's geometry) and draws it in Mermaid 13's SVG style. The tests check the parse
//! model and the geometry against Mermaid 12; the SVG itself is naiad's own.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod text;

pub use config::{EventModelingConfig, MAX_PADDING};
pub use layout::{EventModelLayout, FrameBox, Relation, Swimlane, layout_event_model};
pub use model::{DataEntity, EventModel, Frame, Gwt, Note};
pub use parser::{NODE_LIMIT, TEXT_LIMIT, detect, parse};
pub use render::render_event_model;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "eventmodeling";

/// Parses, lays out and renders an event model with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_eventmodeling::render_svg(
///     "eventmodeling\n  tf 01 ui Cart\n  tf 02 cmd AddItem\n  tf 03 evt ItemAdded",
///     &naiad_eventmodeling::EventModelingConfig::default(),
///     &TableMeasurer,
///     "shop",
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
    config: &EventModelingConfig,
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
    config: &EventModelingConfig,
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
            "Event models are experimental: Mermaid 13 does not have them yet, so naiad draws \
             Mermaid 12's diagram in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "EVENTMODELING_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let laid = layout_event_model(&model, config, measurer);
    let svg = render_event_model(&model, &laid, config, &theme, id);
    Ok(Rendered { svg, warnings })
}
