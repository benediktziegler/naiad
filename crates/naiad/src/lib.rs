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

pub use naiad_core::{Diagnostic, Error, Range, Rendered, Severity, UPSTREAM_MERMAID_VERSION};

/// Render options. Serializable, so bindings can pass them as JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    /// The render id: the prefix of element ids inside the SVG (`<id>-title`).
    pub id: String,
    /// The `pie` config section.
    #[cfg(feature = "pie")]
    #[serde(deserialize_with = "null_is_default")]
    pub pie: naiad_pie::PieConfig,
    /// The `flowchart` config section.
    #[cfg(feature = "flowchart")]
    #[serde(deserialize_with = "null_is_default")]
    pub flowchart: naiad_flowchart::FlowchartConfig,
    /// The `sequence` config section.
    #[cfg(feature = "sequence")]
    #[serde(deserialize_with = "null_is_default")]
    pub sequence: naiad_sequence::SequenceConfig,
    /// The `class` config section. Class edges are drawn with `flowchart.curve`, as upstream
    /// draws them.
    #[cfg(feature = "class")]
    #[serde(deserialize_with = "null_is_default")]
    pub class: naiad_class::ClassConfig,
}

/// A `null` config section is the defaults, as upstream's config merge reads it.
#[allow(dead_code)]
fn null_is_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

impl Default for Options {
    fn default() -> Self {
        Self {
            id: "naiad".into(),
            #[cfg(feature = "pie")]
            pie: naiad_pie::PieConfig::default(),
            #[cfg(feature = "flowchart")]
            flowchart: naiad_flowchart::FlowchartConfig::default(),
            #[cfg(feature = "sequence")]
            sequence: naiad_sequence::SequenceConfig::default(),
            #[cfg(feature = "class")]
            class: naiad_class::ClassConfig::default(),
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
    render_with_warnings(src, options).map(|r| r.svg)
}

/// [`render`], with the warnings found on the way: dropped styles, refused links, icons that
/// were not drawn, and the like.
///
/// # Errors
///
/// As [`render`].
pub fn render_with_warnings(src: &str, options: &Options) -> Result<Rendered, Error> {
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
    #[cfg(feature = "flowchart")]
    if naiad_flowchart::detect(src, &pre).is_some() {
        return naiad_flowchart::render_preprocessed(
            src,
            &pre,
            &options.flowchart,
            &naiad_core::text::TableMeasurer,
            &options.id,
        );
    }
    #[cfg(feature = "sequence")]
    if naiad_sequence::detect(src, &pre) {
        return naiad_sequence::render_preprocessed(
            src,
            &pre,
            &options.sequence,
            &naiad_core::text::TableMeasurer,
            &options.id,
        );
    }
    #[cfg(feature = "class")]
    if naiad_class::detect(src, &pre) {
        let mut config = options.class.clone();
        #[cfg(feature = "flowchart")]
        {
            config.curve.clone_from(&options.flowchart.curve);
        }
        return naiad_class::render_preprocessed(
            src,
            &pre,
            &config,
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

    #[cfg(all(
        feature = "pie",
        feature = "flowchart",
        feature = "sequence",
        feature = "class"
    ))]
    #[test]
    fn null_sections_mean_the_defaults() {
        let o: Options =
            serde_json::from_str(r#"{"pie":null,"flowchart":null,"sequence":null,"class":null}"#)
                .unwrap();
        assert_eq!(o, Options::default());
    }

    #[test]
    fn unsupported_and_unknown() {
        let o = Options::default();
        assert_eq!(
            render("stateDiagram-v2\n [*] --> A", &o),
            Err(Error::UnsupportedDiagram {
                diagram: "state".into()
            })
        );
        assert_eq!(render("nope", &o), Err(Error::UnknownDiagram));
    }

    #[cfg(feature = "flowchart")]
    #[test]
    fn flowchart_warnings_are_returned() {
        let r = render_with_warnings(
            "flowchart TD\n  A --> B\n  click A \"javascript:alert(1)\"\n  style B behavior:url",
            &Options::default(),
        )
        .unwrap();
        let codes: Vec<&str> = r.warnings.iter().map(|w| w.code.as_str()).collect();
        assert_eq!(codes, ["STYLE_PROPERTY_DROPPED", "URL_REFUSED"]);
        assert!(r.warnings.iter().all(|w| w.severity == Severity::Warning));
        assert!(!r.svg.contains("javascript"));
    }

    #[cfg(feature = "class")]
    #[test]
    fn class_options_read_leniently() {
        let o: Options = serde_json::from_str(r#"{"class":null}"#).unwrap();
        assert_eq!(o.class, naiad_class::ClassConfig::default());
        let o: Options = serde_json::from_str(
            r#"{"class":{"padding":"8px","nodeSpacing":-1,"rankSpacing":1e300,"useMaxWidth":null}}"#,
        )
        .unwrap();
        assert_eq!(o.class.padding, Some(8.0));
        assert_eq!(o.class.node_spacing, None);
        assert_eq!(o.class.rank_spacing, None);
        assert!(o.class.use_max_width);
    }

    #[cfg(feature = "flowchart")]
    #[test]
    fn null_flowchart_options_mean_the_defaults() {
        let o: Options = serde_json::from_str(
            r#"{"flowchart":{"curve":null,"minNodeWidth":null,"useMaxWidth":null}}"#,
        )
        .unwrap();
        assert_eq!(o.flowchart, naiad_flowchart::FlowchartConfig::default());
        let o: Options = serde_json::from_str(r#"{"flowchart":{"curve":"linear"}}"#).unwrap();
        assert_eq!(o.flowchart.curve.as_deref(), Some("linear"));
        assert_eq!(o.flowchart.node_spacing, Some(50.0));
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
