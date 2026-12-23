//! The native half of the `naiad` Python package (PyPI: `pynaiad`).
//!
//! It exposes a few functions and leaves the Python-facing API (keyword arguments, exception
//! classes, type hints) to `python/naiad/__init__.py`. Options come in and errors go out as
//! JSON, using the serde forms of [`naiad::Options`] and [`naiad::Error`], so this file stays
//! thin and the Python API follows the Rust one without hand-written conversions.

use naiad::OffsetUnit;
use pyo3::create_exception;
use pyo3::exceptions::PyException;
use pyo3::prelude::*;

/// The allocator of this library's own allocations, not of its host's: a render makes many
/// small, short-lived ones, which mimalloc serves faster than the system's allocator.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

create_exception!(
    _naiad,
    RenderError,
    PyException,
    "A failed render; the only argument is the naiad error as JSON."
);

/// Renders `source` to SVG. `options` is a JSON object in the form of `naiad::Options`.
///
/// Returns the SVG and the warnings as a JSON array. Raises `RenderError(json)` when the
/// render fails or `options` is not valid (kind `invalid_options`). Diagnostic ranges are
/// code point offsets, as Python indexes strings. The GIL is released while rendering.
/// `flat` renders the flat SVG (`naiad::render_flat_svg`): literal colours and a fixed size.
#[pyfunction]
#[pyo3(signature = (source, options=None, flat=false))]
fn render(
    py: Python<'_>,
    source: &str,
    options: Option<&str>,
    flat: bool,
) -> PyResult<(String, String)> {
    let options = read_options(options)?;
    let mut result = py.detach(|| {
        if flat {
            naiad::render_flat_svg_with_warnings(source, &options)
        } else {
            naiad::render_with_warnings(source, &options)
        }
    });
    naiad::convert_result_ranges(source, &mut result, OffsetUnit::Char);
    match result {
        Ok(rendered) => {
            let warnings = serde_json::to_string(&rendered.warnings).unwrap_or_default();
            Ok((rendered.svg, warnings))
        }
        Err(e) => Err(RenderError::new_err(
            serde_json::to_string(&e).unwrap_or_default(),
        )),
    }
}

/// Draws `source` as text. Returns the text, its columns and rows, and the warnings as a JSON
/// array; raises `RenderError(json)` as `render` does.
#[pyfunction]
#[pyo3(signature = (source, options=None))]
fn render_ascii(
    py: Python<'_>,
    source: &str,
    options: Option<&str>,
) -> PyResult<(String, usize, usize, String)> {
    let options = read_options(options)?;
    let mut result = py.detach(|| naiad::render_ascii_with_warnings(source, &options));
    naiad::convert_result_ranges(source, &mut result, OffsetUnit::Char);
    match result {
        Ok(rendered) => {
            let warnings = serde_json::to_string(&rendered.warnings).unwrap_or_default();
            Ok((rendered.text, rendered.columns, rendered.rows, warnings))
        }
        Err(e) => Err(RenderError::new_err(
            serde_json::to_string(&e).unwrap_or_default(),
        )),
    }
}

/// Draws `source` as a PNG or JPEG image (`format` is `"png"`, `"jpeg"` or `"jpg"`), with
/// `fonts` (font file bytes) added to the embedded Liberation Sans. Returns the image, its
/// width and height in pixels, and the warnings as a JSON array; raises `RenderError(json)` as
/// `render` does, and with kind `invalid_options` for an unknown format.
#[pyfunction]
#[pyo3(signature = (source, format, options=None, fonts=None))]
fn render_image(
    py: Python<'_>,
    source: &str,
    format: &str,
    options: Option<&str>,
    fonts: Option<Vec<Vec<u8>>>,
) -> PyResult<(Py<pyo3::types::PyBytes>, u32, u32, String)> {
    let options = read_options(options)?;
    let format = naiad::ImageFormat::from_name(format).ok_or_else(|| {
        let data = serde_json::json!({
            "kind": "invalid_options",
            "message": format!("unknown image format {format:?}; use \"png\" or \"jpeg\""),
        });
        RenderError::new_err(data.to_string())
    })?;
    let fonts = fonts.unwrap_or_default();
    let mut result = py.detach(|| {
        let fonts: Vec<&[u8]> = fonts.iter().map(Vec::as_slice).collect();
        naiad::render_image_with_fonts(source, &options, format, &fonts)
    });
    naiad::convert_result_ranges(source, &mut result, OffsetUnit::Char);
    match result {
        Ok(image) => {
            let warnings = serde_json::to_string(&image.warnings).unwrap_or_default();
            let data = pyo3::types::PyBytes::new(py, &image.data).unbind();
            Ok((data, image.width, image.height, warnings))
        }
        Err(e) => Err(RenderError::new_err(
            serde_json::to_string(&e).unwrap_or_default(),
        )),
    }
}

fn read_options(options: Option<&str>) -> PyResult<naiad::Options> {
    match options {
        Some(json) => naiad::Options::from_json(json).map_err(|e| {
            let data = serde_json::json!({
                "kind": "invalid_options",
                "message": format!("invalid naiad options: {e}"),
            });
            RenderError::new_err(data.to_string())
        }),
        None => Ok(naiad::Options::default()),
    }
}

/// The diagram type `source` is written in (`"pie"`, `"flowchart"`, …), or `None`.
#[pyfunction]
fn detect(source: &str) -> Option<&'static str> {
    naiad::detect(source)
}

/// The native module, imported as `naiad._naiad`.
/// Runs the `naiad` command line (the CLI crate's code) on `args`, the program name first,
/// and returns its exit code. It reads standard input and writes standard output and error
/// directly, not through `sys.stdin` and `sys.stdout`. The GIL is released while it runs.
#[pyfunction]
fn cli(py: Python<'_>, args: Vec<std::ffi::OsString>) -> u8 {
    py.detach(|| naiad_cli::run(args))
}

#[pymodule]
fn _naiad(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(render, m)?)?;
    m.add_function(wrap_pyfunction!(render_ascii, m)?)?;
    m.add_function(wrap_pyfunction!(render_image, m)?)?;
    m.add_function(wrap_pyfunction!(detect, m)?)?;
    m.add_function(wrap_pyfunction!(cli, m)?)?;
    m.add("RenderError", m.py().get_type::<RenderError>())?;
    m.add("UPSTREAM_MERMAID_VERSION", naiad::UPSTREAM_MERMAID_VERSION)?;
    m.add("VERSION", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
