//! Diagnostics and the error type every render returns.

use serde::{Deserialize, Serialize};

/// A half-open byte range `[start, end)` into the original diagram source.
///
/// Both ends are within the source and on character boundaries, but a range can end before
/// it starts where upstream's does: the ER parser's error at the end of a source that ends
/// in a comment, for one. Slice with `src.get(r.start..r.end)` or `r.start.min(r.end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Range {
    /// First byte.
    pub start: usize,
    /// One past the last byte.
    pub end: usize,
}

impl Range {
    /// A range from `start` to `end`.
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }
}

/// How serious a diagnostic is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// The diagram cannot be drawn as written.
    Error,
    /// The diagram is drawn, but something was ignored or changed.
    Warning,
}

/// One problem found in a diagram source, with a stable machine-readable `code`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    /// Upstream's diagnostic code, such as `UNEXPECTED` or `PIE_NEGATIVE_VALUE`.
    pub code: String,
    /// A message for people.
    pub message: String,
    /// Error or warning.
    pub severity: Severity,
    /// Where in the source.
    pub range: Range,
}

impl Diagnostic {
    /// An error diagnostic.
    pub fn error(code: &str, message: impl Into<String>, range: Range) -> Self {
        Self {
            code: code.to_owned(),
            message: message.into(),
            severity: Severity::Error,
            range,
        }
    }

    /// A warning diagnostic.
    pub fn warning(code: &str, message: impl Into<String>, range: Range) -> Self {
        Self {
            code: code.to_owned(),
            message: message.into(),
            severity: Severity::Warning,
            range,
        }
    }
}

/// A zero-width range at the end of `src` moved to the end of the last line with text, before
/// its line break, instead of a line after it (upstream's `clampEofRange`, D947). Blank input
/// clamps to `0..0`; a source without a trailing break is unchanged.
pub fn clamp_eof_range(src: &str, range: Range) -> Range {
    if range.start != src.len() || range.end != src.len() {
        return range;
    }
    let text = src.trim_end_matches(crate::preprocess::is_space);
    if text.is_empty() {
        return Range::new(0, 0);
    }
    let end = crate::preprocess::line_end(src, text.len());
    if end == src.len() {
        range
    } else {
        Range::new(end, end)
    }
}

/// [`clamp_eof_range`] on every diagnostic (upstream's `clampDiagnosticEof`).
pub fn clamp_eof(src: &str, diagnostics: &mut [Diagnostic]) {
    for d in diagnostics {
        d.range = clamp_eof_range(src, d.range);
    }
}

/// Why a render failed. Serializable so bindings can pass it on as JSON.
///
/// New kinds of failure may be added, so match it with a wildcard arm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Error {
    /// No diagram type matched the source.
    #[error("no diagram type detected")]
    UnknownDiagram,
    /// A diagram type was detected that this build does not include.
    #[error("the {diagram} diagram type is not supported by this build")]
    UnsupportedDiagram {
        /// The detected diagram id, such as `flowchart`.
        diagram: String,
    },
    /// The diagram type cannot be drawn in the requested output format (upstream's
    /// `UNSUPPORTED_FORMAT`): naiad's text output covers flowcharts, sequence
    /// diagrams and ER diagrams, as upstream's does.
    #[error("the {diagram} diagram type cannot be rendered as {format}")]
    UnsupportedFormat {
        /// The detected diagram id, such as `pie`.
        diagram: String,
        /// The format asked for: `ascii`.
        format: String,
    },
    /// The source has syntax or semantic errors.
    #[error("{}", .diagnostics.first().map_or("parse error", |d| d.message.as_str()))]
    Parse {
        /// Every error and warning found, in source order.
        diagnostics: Vec<Diagnostic>,
    },
    /// The diagram could not be drawn for a reason that is not a problem in the source, such
    /// as options that move a coordinate to infinity. Upstream reports these as `INTERNAL`.
    #[error("{message}")]
    Internal {
        /// What went wrong.
        message: String,
    },
}

/// A rendered diagram: the SVG document and the warnings found on the way (dropped styles,
/// refused links, and the like), in the order they were found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rendered {
    /// The `<svg>` document.
    pub svg: String,
    /// Warnings only; errors fail the render instead.
    pub warnings: Vec<Diagnostic>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_of_text_ranges_move_onto_the_last_line_with_text() {
        let at = |src: &str| clamp_eof_range(src, Range::new(src.len(), src.len()));
        assert_eq!(at("pie\n  \n\n"), Range::new(3, 3));
        assert_eq!(at("pie"), Range::new(3, 3));
        assert_eq!(at(" \n\n"), Range::new(0, 0));
        assert_eq!(at("a\r\nb \r\n"), Range::new(5, 5));
        // Only a zero-width range at the very end moves.
        assert_eq!(clamp_eof_range("pie\n", Range::new(0, 4)), Range::new(0, 4));
    }
}
