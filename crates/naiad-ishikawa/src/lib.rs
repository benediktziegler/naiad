//! Ishikawa (fishbone) diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 (`13.0.0-alpha.2`, the release naiad ports) has no ishikawa
//! diagram yet, so there is no upstream output to match byte for byte. This crate ports
//! Mermaid 12.3.0's ishikawa diagram (its jison grammar, run from its own LALR tables, the DB,
//! and the renderer's geometry) and draws it in Mermaid 13's SVG style. The tests check the
//! parse model and the geometry against Mermaid 12; the SVG itself is naiad's own and may
//! change when Mermaid 13 ships its ishikawa diagram.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. jison: Copyright (c)
//! 2009-2014 Zachary Carter, MIT License. See `THIRD_PARTY_NOTICES` at the repository root.

mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tables;

pub use config::{DEFAULT_FONT_SIZE, IshikawaConfig, MAX_FONT_SIZE, MAX_PADDING};
pub use layout::{
    Baseline, Bounds, Fonts, HEAD_FONT_SIZE, Head, IshikawaLayout, Item, LineDraw, TextDraw,
    layout_ishikawa, split_lines, wrap_text,
};
pub use model::{IshikawaModel, IshikawaNode};
pub use parser::{DEPTH_LIMIT, NODE_LIMIT, detect, parse};
pub use render::render_ishikawa;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "ishikawa";

/// Parses, lays out and renders an ishikawa diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_ishikawa::render_svg(
///     "ishikawa\nLate delivery\n  People\n    Training\n  Process\n",
///     &naiad_ishikawa::IshikawaConfig::default(),
///     &TableMeasurer,
///     "fish",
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
    config: &IshikawaConfig,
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
    config: &IshikawaConfig,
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
            "Ishikawa diagrams are experimental: Mermaid 13 has none yet, so naiad draws \
             Mermaid 12's diagram in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "ISHIKAWA_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let family = theme.value("fontFamily");
    let fonts = Fonts {
        measurer,
        family: &family,
        size: theme.number("fontSize"),
    };
    let laid = layout_ishikawa(&model, config, &fonts);
    let svg = render_ishikawa(&laid, config, &theme, id);
    Ok(Rendered { svg, warnings })
}
