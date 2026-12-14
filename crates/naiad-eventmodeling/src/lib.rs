//! Event models (`eventmodeling`) for naiad, a Rust port of [Mermaid](https://mermaid.js.org)
//! v13 (`@mermaid-js/diagram-eventmodeling`): time frames of UI, processor, command, read
//! model and event boxes in swimlanes, with the relations between them.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod convert;
mod detour;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod self_loop;
mod structure;
mod tokens;
mod under;
mod view;

pub use config::{DEFAULT_PADDING, EVENTMODELING_CONFIG_INVALID, EventModelingConfig};
pub use layout::{
    BoxLayout, EventModelLayout, LaneLayout, Look, PlacedLabel, Point, Rect, RelationLayout, Route,
    Weighted, layout_event_model, metrics,
};
pub use model::{Data, DataBlock, Entity, EventModel, Frame, Gwt, Note, Step};
pub use parser::{
    EVENTMODELING_DUPLICATE_FRAME, EVENTMODELING_INVALID_SOURCE, EVENTMODELING_UNKNOWN_DATA,
    EVENTMODELING_UNKNOWN_FRAME, EVENTMODELING_UNKNOWN_SOURCE, detect, parse, parse_with_limits,
};
pub use render::render_event_model;
pub use structure::Band;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Error, Rendered, Severity};

/// The curve every relation but a self relation is drawn with, or `None` for today's look:
/// neither `eventmodeling.curve` nor the root `curve` is set (D760). An unknown name draws
/// `rounded` and warns `CURVE_UNKNOWN` once.
fn relation_curve(
    config: &config::EventModelingConfig,
    theme: &Theme,
    warnings: &mut Vec<naiad_core::Diagnostic>,
) -> Option<naiad_core::shared::route::Curve> {
    let own = config.curve_name();
    let root = theme.curve();
    if own.is_none() && root.is_none() {
        return None;
    }
    let mut curves = naiad_core::shared::route::CurveResolver::new(
        root,
        naiad_core::shared::route::DEFAULT_CURVE,
    );
    let curve = curves.curve(&[own]);
    warnings.append(&mut curves.reporter.warnings);
    Some(curve)
}

/// The diagram id, as upstream's plugin names it.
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
///     "em",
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

/// [`render_svg`] for a source that is already preprocessed, with the warnings.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and [`Error::Internal`]
/// when a length is not finite (upstream's `Cannot write the number Infinity into SVG`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &EventModelingConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parser::parse_with_limits(src, Some(pre), &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(theme, &[&tables::EVENTMODELING], id, &mut diagnostics);
    let padding = config.padding(&mut diagnostics);
    let laid = layout_event_model(
        &model,
        &theme.value("fontFamily"),
        theme.number("fontSize"),
        padding,
        measurer,
        Some(theme.inline()),
        &layout::Look::of(&theme),
    );
    let b = laid.bounds;
    if let Some(bad) = [b.x, b.y, b.width.ceil(), b.height.ceil()]
        .into_iter()
        .find(|v| !v.is_finite())
    {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    let use_max_width = config.use_max_width(&mut diagnostics);
    let curve = relation_curve(config, &theme, &mut diagnostics);
    let svg = render_event_model(&model, &laid, &theme, use_max_width, curve, id);
    Ok(Rendered {
        svg,
        warnings: diagnostics,
    })
}
