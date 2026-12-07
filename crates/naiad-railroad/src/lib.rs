//! Railroad diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-railroad`): grammars drawn as railroad tracks, written in one of four
//! notations, `railroad-beta` (function calls), `railroad-ebnf-beta`, `railroad-abnf-beta` and
//! `railroad-peg-beta`. One plugin reads all four onto one model and draws them alike; the four
//! read the one `railroad` config section.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod ascii;
mod config;
mod convert;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tokens;

pub use ascii::{TooLarge, ascii_warnings, draw_railroad};
pub use config::{
    COLOUR_KEYS, Checked, DEFAULTS, LENGTH_KEYS, Lengths, MAX_LENGTH, RAILROAD_CONFIG_INVALID,
    RailroadConfig, config_length,
};
pub use layout::{
    BOLD_WEIGHT, CELL_METRICS, Fonts, LeafBox, Marker, Metrics, NORMAL_WEIGHT, PX_METRICS, Placed,
    Point, RailroadLayout, Rect, RuleLayout, Segment, Text, Track, cell_lengths, cell_text,
    layout_railroad,
};
pub use model::{Node, Notation, RailroadModel, Rule};
pub use parser::{MAX_DEPTH, ParseOptions, detect, parse};
pub use render::render_railroad;

use naiad_core::ascii::{AsciiOptions, CellMeasurer, TextRendered};
use naiad_core::preprocess::Preprocessed;
use naiad_core::text::{Font, Measurer};
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id of `railroad-beta`, upstream's plugin id.
pub const ID: &str = "railroad";
/// The diagram id of `railroad-ebnf-beta` (an alias of the plugin).
pub const EBNF_ID: &str = "railroadEbnf";
/// The diagram id of `railroad-abnf-beta` (an alias of the plugin).
pub const ABNF_ID: &str = "railroadAbnf";
/// The diagram id of `railroad-peg-beta` (an alias of the plugin).
pub const PEG_ID: &str = "railroadPeg";

/// Parses and renders a railroad diagram (in any notation) with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_railroad::render_svg(
///     "railroad-ebnf-beta\n  digits = digit, { digit } ;",
///     &naiad_railroad::RailroadConfig::default(),
///     &TableMeasurer,
///     "rr",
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
    config: &RailroadConfig,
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

fn prepare(
    src: &str,
    pre: &Preprocessed,
    theme: &ThemeConfig,
    id: &str,
) -> Result<(RailroadModel, Theme, Vec<Diagnostic>), Error> {
    let (model, mut diagnostics) = parse(src, Some(pre), &ParseOptions::with_limits(&theme.limits));
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(theme, &[&tables::RAILROAD], id, &mut diagnostics);
    Ok((model, theme, diagnostics))
}

fn fonts(checked: &Checked, theme: &Theme) -> Fonts {
    let text = Font {
        family: checked
            .family
            .clone()
            .unwrap_or_else(|| theme.value("fontFamily")),
        size: checked.size.unwrap_or_else(|| theme.number("fontSize")),
        weight: NORMAL_WEIGHT,
    };
    Fonts {
        rule_name: Font {
            weight: BOLD_WEIGHT,
            ..text.clone()
        },
        text,
    }
}

/// [`render_svg`] for a source that is already preprocessed, with the warnings. A length,
/// colour or font the renderer cannot use warns `RAILROAD_CONFIG_INVALID`.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and [`Error::Internal`]
/// when a length is not finite.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &RailroadConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, theme, mut warnings) = prepare(src, pre, theme, id)?;
    let checked = config.checked();
    if let Some((message, _path)) = checked.warning() {
        warnings.push(Diagnostic::warning(
            RAILROAD_CONFIG_INVALID,
            message,
            Range::default(),
        ));
    }
    let laid = layout_railroad(
        &model,
        &checked,
        &fonts(&checked, &theme),
        measurer,
        None,
        &theme,
    );
    warnings.extend(theme.inline().take());
    if let Some(bad) = laid.first_non_finite() {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    let svg = render_railroad(&model, &laid, &theme, id);
    Ok(Rendered { svg, warnings })
}

/// Parses a railroad diagram and draws it as text (upstream's `format: 'ascii'`), with the
/// warnings. `ascii` holds the resolved `ascii` options.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, [`Error::Internal`] when
/// the drawing is too large to draw as text.
pub fn render_ascii_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &RailroadConfig,
    theme: &ThemeConfig,
    ascii: &AsciiOptions,
    id: &str,
) -> Result<TextRendered, Error> {
    let (model, theme, mut warnings) = prepare(src, pre, theme, id)?;
    let checked = config.checked();
    let laid = layout_railroad(
        &model,
        &checked,
        &fonts(&checked, &theme),
        &CellMeasurer,
        Some(ascii.roomy),
        &theme,
    );
    warnings.extend(theme.inline().take());
    warnings.extend(ascii_warnings(&model, config));
    let text = draw_railroad(&laid, ascii.glyphs()).map_err(|_| Error::Internal {
        message: "the drawing is too large to draw as text".into(),
    })?;
    Ok(TextRendered::new(text, warnings))
}
