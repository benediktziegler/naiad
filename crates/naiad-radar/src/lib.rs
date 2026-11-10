//! Radar charts for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 ships a radar chart of its own since `13.0.0-alpha.2`
//! (`@mermaid-js/diagram-radar`), a rewrite that draws differently. Until naiad ports it, this
//! crate draws Mermaid 12's, so there is no upstream output to match byte for byte. This crate
//! ports Mermaid 12.3.0's radar chart (its Langium grammar from `@mermaid-js/parser` 2.0.1, the DB
//! and the renderer's geometry) and draws it in Mermaid 13's SVG style. The tests check the parse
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

pub use config::{MAX_FACTOR, MAX_SIZE, RadarConfig};
pub use layout::{
    AxisDraw, CurveDraw, LegendItem, RadarLayout, Ring, Shape, layout_radar, point_list, round_path,
};
pub use model::{Axis, Curve, Graticule, Options, RadarModel};
pub use parser::{MAX_TICKS, NODE_LIMIT, detect, parse};
pub use render::{LABEL_FONT_SIZE, LEGEND_BOX, render_radar};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "radar";

/// Parses, lays out and renders a radar chart with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_radar::render_svg(
///     "radar-beta\n  axis a, b, c\n  curve x{1, 2, 3}",
///     &naiad_radar::RadarConfig::default(),
///     &TableMeasurer,
///     "skills",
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
    config: &RadarConfig,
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
/// warning is always `EXPERIMENTAL_DIAGRAM`. Radar charts measure no text, so `measurer` is unused.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, or when a curve names
/// its values by axis and misses one (`RADAR_ENTRIES`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &RadarConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let _ = measurer;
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
            "Radar charts are experimental: naiad has not ported Mermaid 13's yet, so it draws \
             Mermaid 12's diagram in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "RADAR_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let laid = layout_radar(&model, config);
    let svg = render_radar(&model, &laid, config, &theme, id);
    Ok(Rendered { svg, warnings })
}
