//! JSON diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-json`): a JSON document after a `json` header, drawn as boxes of rows
//! (an object or array per box, a key and a value per row) joined from each row to the box of
//! its value, as SVG or as text. `direction`, `classDef`, `class`, `style`, folds
//! (`path@{ view: collapsed }`), `accTitle` and `accDescr` statements stand on lines of their
//! own around the document. A `yaml` header takes a YAML document instead, drawn the same way;
//! its `*alias` rows are joined to their anchor's box by dashed edges.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod alias_route;
mod ascii;
mod boxes;
mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod path;
mod render;
mod text;
mod values;
mod yaml;
mod yaml_reader;

pub use boxes::{CellKind, JsonBox, Row, json_boxes};
pub use config::{JsonConfig, Options};
pub use layout::{BoxView, JSON_METRICS, JsonLayout, Metrics, ROUTING_LIMIT, RowView, layout_json};
pub use model::{ClassDef, JsonModel, JsonValue, Member, Styled, ValueKind};
pub use parser::{
    JSON_DUPLICATE_KEY, JSON_FOLD_ROOT, JSON_PARSE, JSON_PATH_UNKNOWN, MAX_JSON_DEPTH, detect,
    detect_yaml, parse, parse_any, parse_yaml,
};
pub use render::render_json;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "json";

/// Parses, lays out and renders a JSON diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_json::render_svg(
///     "json\n{\"name\": \"naiad\", \"tags\": [\"rust\", \"mermaid\"]}",
///     &naiad_json::JsonConfig::default(),
///     &TableMeasurer,
///     "doc",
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
    config: &JsonConfig,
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

/// The model, or the parse's errors.
fn parsed(src: &str, pre: &Preprocessed) -> Result<(JsonModel, Vec<Diagnostic>), Error> {
    let (model, mut diagnostics) = parse_any(src, Some(pre));
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    Ok((model, diagnostics))
}

fn layout_failed(mut diagnostics: Vec<Diagnostic>, e: naiad_core::layout::LayoutError) -> Error {
    diagnostics.push(if e.message == layout::ROUTING_LIMIT {
        Diagnostic::error("LAYOUT_LIMIT", e.message, Range::default())
    } else {
        e.into_diagnostic()
    });
    Error::Parse { diagnostics }
}

/// [`render_svg`] for a source that is already preprocessed, with the warnings.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, the layout engine refuses
/// the graph, or routing its alias edges would take too long (`LAYOUT_LIMIT`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &JsonConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parsed(src, pre)?;
    let theme = Theme::with_tables(theme, &[&tables::JSON], id, &mut diagnostics);
    let options = config.options();
    let mut warnings = diagnostics.clone();
    let laid = layout_json(
        &model,
        &options,
        &theme,
        measurer,
        &JSON_METRICS,
        theme.engine(),
        None,
        &mut warnings,
    )
    .map_err(|e| layout_failed(diagnostics, e))?;
    let svg = render_json(&model, &laid, &theme, options.use_max_width, id);
    Ok(Rendered { svg, warnings })
}

/// Parses a JSON diagram and draws it as text (upstream's `format: 'ascii'`), with the
/// warnings. `ascii` holds the resolved `ascii` options; `layout` is the resolved `layout`
/// option, which text output does not use (it warns when it is not a built-in one).
///
/// # Errors
///
/// [`Error::Parse`] when the source has errors or routing its alias edges would take too long
/// (`LAYOUT_LIMIT`), [`Error::Internal`] when the layout engine refuses the graph.
pub fn render_ascii_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &JsonConfig,
    theme: &ThemeConfig,
    ascii: &naiad_core::ascii::AsciiOptions,
    layout: &str,
    id: &str,
) -> Result<naiad_core::ascii::TextRendered, Error> {
    let (model, mut diagnostics) = parsed(src, pre)?;
    diagnostics.extend(naiad_core::ascii::layout_warning(layout));
    let theme = Theme::with_tables(theme, &[&tables::JSON], id, &mut diagnostics);
    let mut warnings = diagnostics;
    let options = config.options();
    // Upstream's pipeline lays the model out in px before its text hook lays it out again in
    // cells, so the checks of the layout (the styles') warn twice.
    layout_json(
        &model,
        &options,
        &theme,
        &naiad_core::text::TableMeasurer,
        &JSON_METRICS,
        theme.engine(),
        None,
        &mut warnings,
    )
    .map_err(|e| {
        if e.message == layout::ROUTING_LIMIT {
            layout_failed(warnings.clone(), e)
        } else {
            Error::Internal { message: e.message }
        }
    })?;
    let text = ascii::ascii(
        &model,
        &options,
        &theme,
        theme.engine(),
        ascii,
        &mut warnings,
    )
    .map_err(|e| Error::Internal { message: e.message })?;
    Ok(naiad_core::ascii::TextRendered::new(text, warnings))
}
