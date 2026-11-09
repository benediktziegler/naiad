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
#[pyfunction]
#[pyo3(signature = (source, options=None))]
fn render(py: Python<'_>, source: &str, options: Option<&str>) -> PyResult<(String, String)> {
    let options = read_options(options)?;
    let mut result = py.detach(|| naiad::render_with_warnings(source, &options));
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
#[pymodule]
fn _naiad(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(render, m)?)?;
    m.add_function(wrap_pyfunction!(render_ascii, m)?)?;
    m.add_function(wrap_pyfunction!(detect, m)?)?;
    m.add("RenderError", m.py().get_type::<RenderError>())?;
    m.add("UPSTREAM_MERMAID_VERSION", naiad::UPSTREAM_MERMAID_VERSION)?;
    m.add("VERSION", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
