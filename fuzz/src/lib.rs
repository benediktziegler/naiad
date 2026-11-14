//! Helpers for naiad's fuzz targets (`fuzz/fuzz_targets/`), run with cargo-fuzz.
//!
//! Besides the absence of panics, hangs and unbounded allocation, every target checks the
//! invariants of a render result that the bindings rely on: see [`check`].
//!
//! naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See
//! `THIRD_PARTY_NOTICES` at the repository root.

use naiad::{Diagnostic, Error, ImageFormat, ImageRendered, Rendered, Severity, TextRendered};

pub use libfuzzer_sys;

/// The render id the targets use.
pub const ID: &str = "fuzz";

/// The fuzz input as a diagram source. Invalid UTF-8 is replaced rather than skipped, so that
/// no input is wasted.
pub fn source(data: &[u8]) -> std::borrow::Cow<'_, str> {
    String::from_utf8_lossy(data)
}

/// Splits a `render` input into its options and its source: the bytes before the first NUL
/// are the options as JSON (as the bindings pass them), the rest is the source. Without a NUL
/// the whole input is the source, rendered with the default options. Options that do not read
/// fall back to the defaults, so that the source is still rendered.
pub fn options_and_source(data: &[u8]) -> (naiad::Options, std::borrow::Cow<'_, str>) {
    match data.iter().position(|&b| b == 0) {
        Some(nul) => {
            let options = std::str::from_utf8(&data[..nul])
                .ok()
                .and_then(|json| naiad::Options::from_json(json).ok())
                .unwrap_or_default();
            (within_default_limits(options), source(&data[nul + 1..]))
        }
        None => (naiad::Options::default(), source(data)),
    }
}

/// `options` with no limit above upstream's default: an integrator may lift a limit (`null`)
/// and accept slow renders, which a fuzzer would report as hangs. Lower limits stay.
pub fn within_default_limits(mut options: naiad::Options) -> naiad::Options {
    let set = options.resolved_limits();
    let d = naiad::DEFAULT_LIMITS;
    let capped = |value: f64, default: f64| naiad::Limit::new(value.min(default));
    options.limits = naiad::LimitOptions {
        max_source_length: capped(set.max_source_length, d.max_source_length),
        max_edges: capped(set.max_edges, d.max_edges),
        max_nodes: capped(set.max_nodes, d.max_nodes),
        max_depth: capped(set.max_depth, d.max_depth),
        max_output_length: capped(set.max_output_length, d.max_output_length),
        max_layout_work: capped(set.max_layout_work, d.max_layout_work),
    };
    options
}

/// Checks the invariants of a render result:
///
/// - both ends of every diagnostic range lie inside `src`, on character boundaries (the
///   bindings convert and slice with them). A range may end before it starts where upstream's
///   does (see `naiad_core::Range`);
/// - a successful render returns an `<svg>` document (self-closed when empty, as upstream
///   draws an empty packet diagram) and warnings only;
/// - a parse error carries at least one error diagnostic.
///
/// # Panics
///
/// When an invariant does not hold, so that libFuzzer reports the input.
pub fn check(src: &str, result: &Result<Rendered, Error>) {
    if let Ok(rendered) = result {
        let svg = &rendered.svg;
        // An empty root closes itself: no `>` before its final `/>`.
        let self_closed = svg.ends_with("/>") && !svg[..svg.len() - 2].contains('>');
        assert!(
            svg.starts_with("<svg") && (svg.ends_with("</svg>") || self_closed),
            "not an <svg> document"
        );
    }
    check_diagnostics(src, result.as_ref().map(|r| r.warnings.as_slice()));
}

/// [`check`] for a text render: the same invariants for its diagnostics.
///
/// # Panics
///
/// When an invariant does not hold, so that libFuzzer reports the input.
pub fn check_text(src: &str, result: &Result<TextRendered, Error>) {
    check_diagnostics(src, result.as_ref().map(|r| r.warnings.as_slice()));
}

/// [`check`] for an image: the same invariants for its diagnostics, and a PNG or JPEG file
/// (by its signature) of at least one pixel.
///
/// # Panics
///
/// When an invariant does not hold, so that libFuzzer reports the input.
pub fn check_image(src: &str, format: ImageFormat, result: &Result<ImageRendered, Error>) {
    if let Ok(image) = result {
        let signature: &[u8] = match format {
            ImageFormat::Png => b"\x89PNG\r\n\x1a\n",
            _ => b"\xff\xd8\xff",
        };
        assert!(image.data.starts_with(signature), "not a {format} file");
        assert!(image.width >= 1 && image.height >= 1, "an empty image");
    }
    check_diagnostics(src, result.as_ref().map(|r| r.warnings.as_slice()));
}

fn check_diagnostics(src: &str, result: Result<&[Diagnostic], &Error>) {
    match result {
        Ok(warnings) => {
            check_ranges(src, warnings);
            assert!(
                warnings.iter().all(|d| d.severity == Severity::Warning),
                "an error diagnostic in a successful render: {warnings:?}"
            );
        }
        Err(Error::Parse { diagnostics }) => {
            check_ranges(src, diagnostics);
            assert!(
                diagnostics.iter().any(|d| d.severity == Severity::Error),
                "a parse error without an error diagnostic: {diagnostics:?}"
            );
        }
        Err(_) => {}
    }
}

fn check_ranges(src: &str, diagnostics: &[Diagnostic]) {
    for d in diagnostics {
        let r = d.range;
        assert!(
            r.start <= src.len()
                && r.end <= src.len()
                && src.is_char_boundary(r.start)
                && src.is_char_boundary(r.end),
            "range {}..{} out of bounds or inside a character (source of {} bytes): {d:?}",
            r.start,
            r.end,
            src.len()
        );
    }
}

/// A fuzz target for one diagram crate: renders the input with the crate's
/// `render_preprocessed` and default config and theme, bypassing detection so that the fuzzer spends
/// its time in the diagram's lexer, parser, layout and renderer. Each file in
/// `fuzz/fuzz_targets/` that names a diagram is one line of this macro.
#[macro_export]
macro_rules! diagram_target {
    ($krate:ident) => {
        $crate::libfuzzer_sys::fuzz_target!(|data: &[u8]| {
            let src = $crate::source(data);
            let pre = naiad_core::preprocess::preprocess(&src);
            let result = $krate::render_preprocessed(
                &src,
                &pre,
                &Default::default(),
                &naiad_core::theme::ThemeConfig::default(),
                &naiad_core::text::TableMeasurer,
                $crate::ID,
            );
            $crate::check(&src, &result);
        });
    };
}
