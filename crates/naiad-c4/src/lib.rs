//! C4 diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-c4`): C4 context, container, component, dynamic and deployment
//! diagrams, laid out in rows inside their boundaries with routed relations.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod ascii;
mod beta;
mod builder;
mod channels;
mod config;
mod gaps;
mod label_text;
mod labels;
mod layout;
mod lexer;
mod model;
mod pairs;
mod parser;
mod render;
mod route;
mod shapes;
mod tokens;

pub use ascii::{
    MAX_TEXT_CELLS, ROUTE_BUDGET, ascii_warnings, ascii_warnings_beta, draw_c4, draw_c4_drawn,
};
pub use beta::{
    BetaElement, BetaRelation, BetaSetup, BetaStyle, C4BetaModel, LegendOut, LegendRow, LegendTag,
    detect_beta, layout_c4_beta, parse_beta, parse_beta_with_limits,
};
pub use config::{
    C4BetaConfig, C4Config, C4Font, ELEMENT_KINDS, Fonts, LayoutConfig, default_color,
};
pub use layout::{
    BoundaryOut, C4Layout, CellUnits, ElementOut, Placed, Rect, RelationOut, layout_c4,
};
pub use model::{Bag, C4Model, ItemType};
pub use parser::{ParseOptions, detect, parse, parse_with_limits};
pub use render::{C4_COLOR_INVALID, RenderContext, render_c4, render_c4_beta};
pub use shapes::{End, Form, Point};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Rendered, Severity};

/// The diagram id, upstream's plugin id.
pub const ID: &str = "c4";

/// c4-beta's type, upstream's `c4beta` detector row (the `c4` plugin draws it).
pub const BETA_ID: &str = "c4beta";

/// Parses, lays out and renders a C4 diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_c4::render_svg(
///     "C4Context\nPerson(a, \"A\")\nSystem(b, \"B\")\nRel(a, b, \"Uses\")",
///     &naiad_c4::C4Config::default(),
///     &TableMeasurer,
///     "c4",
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
    config: &C4Config,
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
) -> Result<(C4Model, Theme, Vec<Diagnostic>), Error> {
    let (model, mut diagnostics) = parser::parse_with_limits(src, Some(pre), &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(theme, &[&tables::C4], id, &mut diagnostics);
    Ok((model, theme, diagnostics))
}

fn prepare_beta(
    src: &str,
    pre: &Preprocessed,
    theme: &ThemeConfig,
    id: &str,
) -> Result<(C4BetaModel, Theme, Vec<Diagnostic>), Error> {
    let (model, mut diagnostics) = beta::parse_beta_with_limits(src, Some(pre), &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(theme, &[&tables::C4], id, &mut diagnostics);
    Ok((model, theme, diagnostics))
}

fn beta_setup(config: &C4Config, available_width: Option<f64>) -> BetaSetup<'_> {
    BetaSetup {
        c4: config,
        beta: &config.beta,
        layout: config.root_layout.as_deref(),
        available_width,
    }
}

/// [`render_svg`] for a source that is already preprocessed, with the warnings.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and [`Error::Internal`]
/// when the layout is not finite.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &C4Config,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    if detect_beta(src, pre) {
        let (model, theme, mut warnings) = prepare_beta(src, pre, theme, id)?;
        let laid = layout_c4_beta(
            &model,
            &beta_setup(config, None),
            &theme,
            measurer,
            None,
            &mut warnings,
        )?;
        warnings.extend(theme.inline().take());
        if let Some(bad) = laid.first_non_finite() {
            return Err(naiad_core::svg::non_finite_error(bad));
        }
        let ctx = RenderContext {
            theme: &theme,
            config,
            id,
        };
        let svg = render_c4_beta(&model, &laid, &ctx, &mut warnings);
        return Ok(Rendered { svg, warnings });
    }
    let (model, theme, mut warnings) = prepare(src, pre, theme, id)?;
    let laid = layout_c4(
        &model,
        config,
        config.root_wrap,
        &theme,
        measurer,
        None,
        &mut warnings,
    );
    warnings.extend(theme.inline().take());
    if let Some(bad) = laid.first_non_finite() {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    let ctx = RenderContext {
        theme: &theme,
        config,
        id,
    };
    let svg = render_c4(&model, &laid, &ctx, &mut warnings);
    Ok(Rendered { svg, warnings })
}

/// Draws a C4 diagram as text in character cells (upstream's `format: 'ascii'`): the layout
/// runs on the cell profile.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and [`Error::Internal`]
/// when the drawing is too large or not finite.
pub fn render_ascii_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &C4Config,
    theme: &ThemeConfig,
    ascii: &naiad_core::ascii::AsciiOptions,
    id: &str,
) -> Result<naiad_core::ascii::TextRendered, Error> {
    let profile = naiad_core::layout::units::cell_profile(ascii.roomy);
    // Capped by the integrator's limit, as the SVG layout's budget is.
    let budget = |theme: &Theme| (ROUTE_BUDGET as f64).min(theme.limits().max_layout_work) as i64;
    let too_large = |_| Error::Internal {
        message: "the drawing is too large to draw as text".into(),
    };
    if detect_beta(src, pre) {
        let (model, theme, mut warnings) = prepare_beta(src, pre, theme, id)?;
        let laid = layout_c4_beta(
            &model,
            &beta_setup(config, ascii.max_width.map(f64::from)),
            &theme,
            &naiad_core::ascii::CellMeasurer,
            Some(&profile),
            &mut warnings,
        )?;
        warnings.extend(theme.inline().take());
        if let Some(bad) = laid.first_non_finite() {
            return Err(naiad_core::svg::non_finite_error(bad));
        }
        warnings.extend(ascii_warnings_beta(&model, &laid));
        let drawn = draw_c4_drawn(&laid, ascii.glyphs(), budget(&theme)).map_err(too_large)?;
        warnings.extend(ascii::truncated_labels_warning(drawn.truncated));
        return Ok(naiad_core::ascii::TextRendered::new(drawn.text, warnings));
    }
    let (model, theme, mut warnings) = prepare(src, pre, theme, id)?;
    let units = CellUnits {
        size: profile.px_per_unit,
        node_pad_y: profile.builder.node_pad.1,
    };
    let laid = layout_c4(
        &model,
        config,
        config.root_wrap,
        &theme,
        &naiad_core::ascii::CellMeasurer,
        Some(units),
        &mut warnings,
    );
    warnings.extend(theme.inline().take());
    if let Some(bad) = laid.first_non_finite() {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    warnings.extend(ascii_warnings(&model, &laid));
    let drawn = draw_c4_drawn(&laid, ascii.glyphs(), budget(&theme)).map_err(too_large)?;
    warnings.extend(ascii::truncated_labels_warning(drawn.truncated));
    Ok(naiad_core::ascii::TextRendered::new(drawn.text, warnings))
}
