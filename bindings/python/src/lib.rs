//! The native half of the `naiad` Python package (PyPI: `pynaiad`).
//!
//! It exposes two functions and leaves the Python-facing API (keyword arguments, exception
//! classes, type hints) to `python/naiad/__init__.py`. Options come in and errors go out as
//! JSON, using the serde forms of [`naiad::Options`] and [`naiad::Error`], so this file stays
//! thin and the Python API follows the Rust one without hand-written conversions.

use pyo3::create_exception;
use pyo3::exceptions::{PyException, PyValueError};
use pyo3::prelude::*;

create_exception!(
    _naiad,
    RenderError,
    PyException,
    "A failed render; the only argument is the naiad error as JSON."
);

/// Renders `source` to SVG. `options` is a JSON object in the form of `naiad::Options`.
///
/// Raises `RenderError(json)` when the render fails and `ValueError` when `options` is not
/// valid. The GIL is released while rendering.
#[pyfunction]
#[pyo3(signature = (source, options=None))]
fn render(py: Python<'_>, source: &str, options: Option<&str>) -> PyResult<String> {
    let options: naiad::Options = match options {
        Some(json) => serde_json::from_str(json)
            .map_err(|e| PyValueError::new_err(format!("invalid naiad options: {e}")))?,
        None => naiad::Options::default(),
    };
    py.detach(|| naiad::render(source, &options))
        .map_err(|e| RenderError::new_err(serde_json::to_string(&e).unwrap_or_default()))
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
    m.add_function(wrap_pyfunction!(detect, m)?)?;
    m.add("RenderError", m.py().get_type::<RenderError>())?;
    m.add("UPSTREAM_MERMAID_VERSION", naiad::UPSTREAM_MERMAID_VERSION)?;
    m.add("VERSION", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
