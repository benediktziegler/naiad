//! XY charts for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 ships an XY chart of its own since `13.0.0-alpha.2`
//! (`@mermaid-js/diagram-xychart`), a rewrite that draws differently. Until naiad ports it, this
//! crate draws Mermaid 12's, so there is no upstream output to match byte for byte. This crate
//! ports Mermaid 12.3.0's XY chart (its jison grammar, run from the tables jison generated, its DB
//! and its chart builder) and draws it in Mermaid 13's SVG style. The tests check the parse model
//! and the geometry against Mermaid 12; the SVG itself is naiad's own.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tables;

pub use config::{AxisConfig, Orientation, XyChartConfig};
pub use layout::{
    DataLabel, Fonts, HPos, Node, Paint, Path, Rect, Text, VPos, XyChartLayout, layout_xychart,
};
pub use model::{Axis, Plot, PlotKind, XyChartModel};
pub use parser::{NODE_LIMIT, detect, parse};
pub use render::{PALETTE, render_xychart};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "xychart";

/// Parses, lays out and renders an XY chart with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_xychart::render_svg(
///     "xychart\n  x-axis [a, b, c]\n  bar [1, 3, 2]",
///     &naiad_xychart::XyChartConfig::default(),
///     &TableMeasurer,
///     "xy",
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
    config: &XyChartConfig,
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
/// not draw the chart (`XYCHART_LAYOUT`: no plots, or data labels it cannot write).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &XyChartConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parse(src, Some(pre), config);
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
            "XY charts are experimental: naiad has not ported Mermaid 13's yet, so it draws \
             Mermaid 12's chart in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "XYCHART_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let family = theme.value("fontFamily");
    let fonts = Fonts {
        measurer,
        family: &family,
    };
    let laid = layout_xychart(&model, config, &fonts).map_err(|d| {
        let mut diagnostics: Vec<Diagnostic> = warnings
            .iter()
            .filter(|w| w.code != "EXPERIMENTAL_DIAGRAM")
            .cloned()
            .collect();
        diagnostics.push(d);
        Error::Parse { diagnostics }
    })?;
    let svg = render_xychart(&model, &laid, config, &theme, id);
    Ok(Rendered { svg, warnings })
}
