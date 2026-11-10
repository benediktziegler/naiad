//! Architecture diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 (`13.0.0-alpha.2`, the release naiad ports) has no
//! architecture diagram yet, so there is no upstream output to match byte for byte. This crate
//! ports Mermaid 12.3.0's architecture diagram (its Langium grammar from `@mermaid-js/parser`
//! 2.0.1, the DB, and the renderer with its cytoscape and fcose layout) and draws it in
//! Mermaid 13's SVG style.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod cyto;
mod draw;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod text;

pub use config::{ArchitectureConfig, MAX_FACTOR, MAX_ITERATIONS, MAX_SIZE};
pub use cyto::Bounds;
pub use draw::{ArchitectureDrawing, Element, draw_architecture};
pub use layout::{ArchitectureLayout, PlacedEdge, PlacedGroup, PlacedNode, layout_architecture};
pub use model::*;
pub use parser::{EDGE_LIMIT, NODE_LIMIT, detect, parse};
pub use render::render_architecture;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "architecture";

/// Renders an architecture diagram to SVG with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
/// let svg = naiad_architecture::render_svg(
///     "architecture-beta\n  service db(database)[Database]\n  service api(server)[API]\n  db:L -- R:api",
///     &naiad_architecture::ArchitectureConfig::default(),
///     &TableMeasurer,
///     "arch",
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
    config: &ArchitectureConfig,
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
/// [`Error::Parse`] when the source or its preprocessing has errors, and when Mermaid 12
/// could not lay the diagram out either: an edge whose id is taken
/// (`ARCHITECTURE_DUPLICATE_ID`), contradicting directions (`ARCHITECTURE_LAYOUT`), or a
/// diagram past the layout's limit (`LAYOUT_LIMIT`), or a title Mermaid 12 cannot wrap
/// (`ARCHITECTURE_LABEL`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &ArchitectureConfig,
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
            "Architecture diagrams are experimental: Mermaid 13 has none yet, so naiad draws \
             Mermaid 12's diagram in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "ARCHITECTURE_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    if config.randomize {
        warnings.push(Diagnostic::warning(
            "ARCHITECTURE_RANDOMIZE_IGNORED",
            "naiad does not port the layout's random start (`randomize`), so it lays the \
             diagram out from its fixed start.",
            Range::default(),
        ));
    }
    let family = theme.value("fontFamily");
    let laid = match layout_architecture(&model, config, measurer, &family) {
        Ok(l) => l,
        Err(d) => {
            warnings.push(d);
            return Err(Error::Parse {
                diagnostics: warnings,
            });
        }
    };
    let drawing = match draw_architecture(&model, &laid, config, measurer, &family, id) {
        Ok(d) => d,
        Err(d) => {
            warnings.push(d);
            return Err(Error::Parse {
                diagnostics: warnings,
            });
        }
    };
    let svg = render_architecture(&model, &drawing, config, &theme, id);
    Ok(Rendered { svg, warnings })
}
