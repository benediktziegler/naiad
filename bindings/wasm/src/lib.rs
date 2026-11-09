//! WebAssembly bindings for naiad, published to npm as `@naiad/web`.
//!
//! The JavaScript API mirrors the Rust facade: `render(source, options?)` returns an SVG
//! string and throws a `NaiadError`, and `detect(source)` returns the diagram type. Options
//! take the serde form of [`naiad::Options`] (camelCase keys, as in Mermaid's config) and
//! errors carry the serde form of [`naiad::Error`], so nothing is converted by hand.

use serde::Serialize;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(typescript_custom_section)]
const TS_TYPES: &'static str = r#"
/** Render options, in the camelCase form of Mermaid's config. */
export interface Options {
  /** The render id: the prefix of element ids inside the SVG. Default `"naiad"`. */
  id?: string;
  /** The `pie` config section. */
  pie?: {
    textPosition?: number;
    useMaxWidth?: boolean;
    legendPosition?: "left" | "right" | "top" | "bottom";
    [key: string]: unknown;
  };
  /** The `class` config section. Class edges are drawn with `flowchart.curve` (in builds with flowcharts). */
  class?: {
    useMaxWidth?: boolean;
    /** Room around class box parts, notes and namespaces, px. */
    padding?: number | string;
    nodeSpacing?: number | string;
    rankSpacing?: number | string;
    diagramPadding?: number | string;
    hideEmptyMembersBox?: boolean;
    hierarchicalNamespaces?: boolean;
    [key: string]: unknown;
  };
  [section: string]: unknown;
}

/** A half-open range `[start, end)` of UTF-8 byte offsets into the source. */
export interface Range {
  start: number;
  end: number;
}

/** One problem found in a diagram source. */
export interface Diagnostic {
  /** Upstream's stable code, such as `"UNEXPECTED"` or `"PIE_NEGATIVE_VALUE"`. */
  code: string;
  message: string;
  severity: "error" | "warning";
  range: Range;
}

/**
 * The error `render` throws: an `Error` whose `name` is `"NaiadError"`.
 * `kind` is `"parse"` (see `diagnostics`), `"unknown_diagram"`, `"unsupported_diagram"`
 * (see `diagram`), `"invalid_options"` or `"internal"` (the diagram cannot be drawn for a
 * reason outside the source, such as options that move a coordinate to infinity).
 */
export interface NaiadError extends Error {
  name: "NaiadError";
  kind: "parse" | "unknown_diagram" | "unsupported_diagram" | "invalid_options" | "internal";
  diagnostics?: Diagnostic[];
  diagram?: string;
}

/**
 * Renders a Mermaid diagram to an SVG document.
 *
 * Throws a `NaiadError` when the source cannot be rendered or `options` is invalid.
 */
export function render(source: string, options?: Options | null): string;
"#;

/// Renders a Mermaid diagram to an SVG document.
///
/// Throws a `NaiadError` when the source cannot be rendered or `options` is invalid. Its
/// TypeScript signature is in `TS_TYPES`, which wasm-bindgen cannot express (an optional
/// parameter with a custom type).
#[wasm_bindgen(skip_typescript)]
pub fn render(source: &str, options: Option<JsValue>) -> Result<String, JsValue> {
    let options: naiad::Options = match options.filter(|o| !o.is_null()) {
        None => naiad::Options::default(),
        Some(options) => serde_wasm_bindgen::from_value(options).map_err(|e| {
            naiad_error(
                &format!("invalid naiad options: {e}"),
                &InvalidOptions {
                    kind: "invalid_options",
                },
            )
        })?,
    };
    naiad::render(source, &options).map_err(|e| naiad_error(&e.to_string(), &e))
}

/// The diagram type `source` is written in (`"pie"`, `"flowchart"`, …), or `undefined`.
///
/// A type can be detected even when this build cannot render it yet.
#[wasm_bindgen]
pub fn detect(source: &str) -> Option<String> {
    naiad::detect(source).map(str::to_owned)
}

/// The Mermaid release whose output naiad reproduces, such as `"13.0.0-alpha.1"`.
#[wasm_bindgen(js_name = upstreamMermaidVersion)]
pub fn upstream_mermaid_version() -> String {
    naiad::UPSTREAM_MERMAID_VERSION.to_owned()
}

/// The version of naiad.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// An `Error` named `NaiadError` with the fields of `data` (`kind`, `diagnostics`, …) on it.
fn naiad_error(message: &str, data: &impl Serialize) -> JsValue {
    let error = js_sys::Error::new(message);
    error.set_name("NaiadError");
    let serializer = serde_wasm_bindgen::Serializer::json_compatible();
    if let Ok(fields) = data.serialize(&serializer) {
        // Copies `kind`, `diagnostics` and `diagram` onto the error object.
        let _ = js_sys::Object::assign(error.as_ref(), &fields.unchecked_into());
    }
    error.into()
}

/// The error data for options that do not deserialize.
#[derive(Serialize)]
struct InvalidOptions {
    kind: &'static str,
}
