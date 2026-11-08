//! Render [Mermaid](https://mermaid.js.org) v13 diagrams to SVG in pure Rust, without a
//! browser, a DOM or JavaScript.
//!
//! ```
//! # #[cfg(feature = "pie")] {
//! let svg = naiad::render("pie\n  \"Dogs\" : 386\n  \"Cats\" : 85", &naiad::Options::default())
//!     .expect("a valid pie chart");
//! assert!(svg.starts_with("<svg"));
//! # }
//! ```
//!
//! Each diagram type is a crate behind a cargo feature, so a build carries only the diagrams it
//! needs. This version reproduces `mermaid@13.0.0-alpha.1` ([`UPSTREAM_MERMAID_VERSION`]).
//!
//! naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See
//! `THIRD_PARTY_NOTICES` at the repository root for Mermaid and the projects it builds on.

use serde::{Deserialize, Serialize};

pub use naiad_core::{Diagnostic, Error, Range, Severity, UPSTREAM_MERMAID_VERSION};

/// Render options. Serializable, so bindings can pass them as JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    /// The render id: the prefix of element ids inside the SVG (`<id>-title`).
    pub id: String,
    /// The `pie` config section.
    #[cfg(feature = "pie")]
    pub pie: naiad_pie::PieConfig,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            id: "naiad".into(),
            #[cfg(feature = "pie")]
            pie: naiad_pie::PieConfig::default(),
        }
    }
}

/// The diagram types upstream knows, as detected from a source's first keyword.
const KNOWN: &[(&str, &str)] = &[
    ("flowchart", "flowchart"),
    ("graph", "flowchart"),
    ("sequenceDiagram", "sequence"),
    ("classDiagram", "class"),
    ("stateDiagram", "state"),
    ("erDiagram", "er"),
    ("journey", "journey"),
    ("timeline", "timeline"),
    ("quadrantChart", "quadrant"),
    ("pie", "pie"),
];

/// The id of the diagram type `src` is written in (`pie`, `flowchart`, …), if any.
pub fn detect(src: &str) -> Option<&'static str> {
    let pre = naiad_core::preprocess::preprocess(src);
    let start = naiad_core::preprocess::diagram_start(src, &pre);
    let rest = &src[start..];
    KNOWN
        .iter()
        .find(|(keyword, _)| rest.starts_with(keyword))
        .map(|(_, id)| *id)
}

/// Renders a diagram to an SVG document with the deterministic table measurer.
///
/// # Errors
///
/// [`Error::UnknownDiagram`] when no diagram type matches, [`Error::UnsupportedDiagram`] when
/// the type is not in this build, and [`Error::Parse`] with diagnostics when the source has
/// errors.
pub fn render(src: &str, options: &Options) -> Result<String, Error> {
    let pre = naiad_core::preprocess::preprocess(src);
    #[cfg(feature = "pie")]
    if naiad_pie::detect(src, &pre) {
        return naiad_pie::render_preprocessed(
            src,
            &pre,
            &options.pie,
            &naiad_core::text::TableMeasurer,
            &options.id,
        );
    }
    let _ = (&pre, options);
    match detect(src) {
        Some(diagram) => Err(Error::UnsupportedDiagram {
            diagram: diagram.into(),
        }),
        None => Err(Error::UnknownDiagram),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "pie")]
    #[test]
    fn options_are_json() {
        let o: Options =
            serde_json::from_str(r#"{"id":"x","pie":{"legendPosition":"top"}}"#).unwrap();
        assert_eq!(o.id, "x");
        assert_eq!(o.pie.legend_position, naiad_pie::LegendPosition::Top);
        assert!(o.pie.use_max_width);
    }

    #[test]
    fn unsupported_and_unknown() {
        let o = Options::default();
        assert_eq!(
            render("flowchart LR\n A --> B", &o),
            Err(Error::UnsupportedDiagram {
                diagram: "flowchart".into()
            })
        );
        assert_eq!(render("nope", &o), Err(Error::UnknownDiagram));
    }

    #[cfg(feature = "pie")]
    #[test]
    fn errors_are_json() {
        let e = render("pie\n\"a\" : -1", &Options::default()).unwrap_err();
        let json = serde_json::to_value(&e).unwrap();
        assert_eq!(json["kind"], "parse");
        assert_eq!(json["diagnostics"][0]["code"], "PIE_NEGATIVE_VALUE");
    }
}
