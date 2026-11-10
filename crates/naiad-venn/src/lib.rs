//! Venn diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 ships a venn diagram of its own since `13.0.0-alpha.2`
//! (`@mermaid-js/diagram-venn`), a rewrite that draws differently. Until naiad ports it, this crate
//! draws Mermaid 12's, so there is no upstream output to match byte for byte. This crate ports
//! Mermaid 12.3.0's venn diagram (`venn-beta`: its jison grammar, run from its own LALR tables, the
//! DB, and the renderer's geometry, laid out with a port of @upsetjs/venn.js) and draws it in
//! Mermaid 13's SVG style. The tests check the parse model and the geometry against Mermaid 12; the
//! SVG itself is naiad's own.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. jison: Copyright (c)
//! 2009-2014 Zachary Carter, MIT License. venn.js: Copyright (c) 2013 Ben Frederickson,
//! Copyright (c) 2021 Samuel Gratzl, MIT License. fmin: Copyright (c) 2016, Ben Frederickson,
//! BSD-3-Clause License. See `THIRD_PARTY_NOTICES` at the repository root.

mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tables;
pub mod venn;

pub use config::{MAX_SIZE, VennConfig};
pub use layout::{
    AreaDraw, Outline, REFERENCE_WIDTH, SEED, TextArea, TextItem, VennLayout,
    ensure_pairwise_subsets, layout_venn,
};
pub use model::{StyleEntry, Subset, TextNode, VennModel};
pub use parser::{NAME_LIMIT, NODE_LIMIT, detect, parse};
pub use render::render_venn;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "venn";

/// Parses, lays out and renders a venn diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_venn::render_svg(
///     "venn-beta\n  set A[\"Apples\"]:10\n  set B:8\n  union A,B:3\n",
///     &naiad_venn::VennConfig::default(),
///     &TableMeasurer,
///     "fruit",
/// )
/// .unwrap();
/// assert!(svg.starts_with("<svg"));
/// ```
///
/// # Errors
///
/// [`Error::Parse`] when the source has errors or cannot be laid out; warnings alone do not
/// fail.
pub fn render_svg(
    src: &str,
    config: &VennConfig,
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
/// [`Error::Parse`] when the source or its preprocessing has errors, and when the diagram
/// cannot be laid out or painted where Mermaid 12 fails too (no sets, a `fill` that is not a
/// colour, …), or would take too long to lay out (`LAYOUT_LIMIT`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &VennConfig,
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
            "Venn diagrams are experimental: naiad has not ported Mermaid 13's yet, so it draws \
             Mermaid 12's diagram in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "VENN_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let fail = |d: Diagnostic, mut warnings: Vec<Diagnostic>| {
        warnings.push(d);
        Error::Parse {
            diagnostics: warnings,
        }
    };
    let laid = match layout_venn(&model, config, &mut venn::Random::new(SEED)) {
        Ok(l) => l,
        Err(d) => return Err(fail(d, warnings)),
    };
    let svg = match render_venn(&model, &laid, config, &theme, measurer, id, &mut warnings) {
        Ok(svg) => svg,
        Err(d) => return Err(fail(d, warnings)),
    };
    Ok(Rendered { svg, warnings })
}
