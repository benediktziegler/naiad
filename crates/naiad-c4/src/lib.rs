//! C4 diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 (`13.0.0-alpha.2`, the release naiad ports) has no C4
//! diagrams yet, so there is no upstream output to match byte for byte. This crate ports
//! Mermaid 12.3.0's C4 diagrams (`C4Context`, `C4Container`, `C4Component`, `C4Dynamic` and
//! `C4Deployment`: its jison grammar, run from its own LALR tables, the DB, the renderer's
//! layout and the shapes it draws elements with) and draws them in Mermaid 13's SVG style.
//! The tests check the parse model and the geometry against Mermaid 12; the SVG itself is
//! naiad's own and may change when Mermaid 13 ships C4 diagrams.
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
mod text;

pub use config::{C4Config, ELEMENT_TYPES, ElementStyle, FontConfig, MAX_FONT_SIZE, MAX_SIZE};
pub use layout::{
    BoundaryDraw, C4Layout, DEPTH_LIMIT, DRAW_BUDGET, Item, NodeShape, Outline, RADIUS, RelDraw,
    SCREEN_WIDTH, Section, ShapeDraw, TextLine, layout_c4,
};
pub use model::{Bag, C4Model, Prop, Val};
pub use parser::{EDGE_LIMIT, NODE_LIMIT, TEXT_LIMIT, detect, parse};
pub use render::render_c4;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "c4";

/// Parses, lays out and renders a C4 diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_c4::render_svg(
///     "C4Context\nPerson(user, \"User\")\nSystem(app, \"App\")\nRel(user, app, \"Uses\")",
///     &naiad_c4::C4Config::default(),
///     &TableMeasurer,
///     "context",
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

/// [`render_svg`] for a source that is already preprocessed, with the warnings. The first
/// warning is always `EXPERIMENTAL_DIAGRAM`.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and when Mermaid 12
/// could not draw the diagram either (`C4_LAYOUT`: a relation to an element that is not
/// drawn, a `$key` attribute where text is needed; `DEPTH_LIMIT`: boundaries nested too
/// deep; `NODE_LIMIT`: boundaries whose aliases repeat or form a cycle, past
/// [`DRAW_BUDGET`]).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &C4Config,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parse(src, Some(pre), config.root_wrap);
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
            "C4 diagrams are experimental: Mermaid 13 has none yet, so naiad draws Mermaid \
             12's diagram in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "C4_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    for key in config.custom_families() {
        warnings.push(Diagnostic::warning(
            "C4_CONFIG_IGNORED",
            format!(
                "The option {key} has no effect: naiad draws C4 text in the theme's font \
                 (set fontFamily)."
            ),
            Range::default(),
        ));
    }
    let family = theme.value("fontFamily");
    let laid = match layout_c4(&model, config, measurer, &family) {
        Ok(l) => l,
        Err(d) => {
            warnings.push(d);
            return Err(Error::Parse {
                diagnostics: warnings,
            });
        }
    };
    let svg = render_c4(&model, &laid, config, &theme, id);
    Ok(Rendered { svg, warnings })
}

#[cfg(test)]
mod tests {
    use super::*;
    use naiad_core::preprocess::preprocess;
    use naiad_core::text::TableMeasurer;

    fn draw(src: &str, config: &C4Config, theme: Option<&str>) -> Rendered {
        let theme = ThemeConfig {
            theme: theme.map(str::to_owned),
            ..ThemeConfig::default()
        };
        render_preprocessed(src, &preprocess(src), config, &theme, &TableMeasurer, "t")
            .expect("renders")
    }

    #[test]
    fn lines_follow_the_theme() {
        let src = "C4Context\nBoundary(b, \"B\") {\nPerson(a, \"A\")\nSystem(s, \"S\")\n}\nRel(a, s, \"uses\", \"t\")\nRel(s, a, \"back\")\n";
        let dark = draw(src, &C4Config::default(), Some("dark")).svg;
        assert!(!dark.contains("#444444"), "{dark}");
        assert!(dark.contains("var(--_tx)"), "{dark}");
        // Colours the diagram sets stay.
        let src = format!("{src}UpdateRelStyle(a, s, $lineColor=\"red\", $textColor=\"blue\")\n");
        let svg = draw(&src, &C4Config::default(), None).svg;
        assert!(
            svg.contains("stroke=\"red\"") && svg.contains("fill=\"blue\""),
            "{svg}"
        );
    }

    #[test]
    fn custom_font_families_warn() {
        let config: C4Config =
            serde_json::from_str(r#"{"personFontFamily": "monospace", "boundaryFontFamily": "\"Open Sans\", sans-serif"}"#)
                .expect("config");
        let r = draw("C4Context\nPerson(a, \"A\")\n", &config, None);
        let ignored: Vec<_> = r
            .warnings
            .iter()
            .filter(|w| w.code == "C4_CONFIG_IGNORED")
            .map(|w| w.message.as_str())
            .collect();
        assert_eq!(ignored.len(), 1, "{ignored:?}");
        assert!(ignored[0].contains("c4.personFontFamily"));
    }
}
