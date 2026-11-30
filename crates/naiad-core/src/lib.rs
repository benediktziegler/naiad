//! DOM-free core of naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13.
//!
//! This crate mirrors `@mermaid-js/core`: the preprocessor (front matter, directives,
//! comments), deterministic text measurement, the typed SVG writer and the theme. Diagram
//! crates such as `naiad-pie` build on it, and the `naiad` facade crate ties them together.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. Parts of the upstream core
//! are themselves based on Pele, Copyright (c) 2026 kepano, MIT License. See
//! `THIRD_PARTY_NOTICES` at the repository root.

pub mod ascii;
pub mod config;
pub mod error;
pub mod hash;
pub mod icons;
pub mod jsmath;
pub mod jsnum;
pub mod layout;
pub mod limits;
pub mod parser_kit;
pub mod preprocess;
pub mod shared;
pub mod svg;
pub mod text;
pub mod theme;
pub mod v12;
pub mod yaml;

pub use error::{Diagnostic, Error, Range, Rendered, Severity};

/// The upstream Mermaid release this version of naiad reproduces, byte for byte where it can.
///
/// It is written into every SVG as `data-mermaid-version`, as upstream does. Bump it together
/// with `conformance/UPSTREAM_VERSION` and the goldens.
pub const UPSTREAM_MERMAID_VERSION: &str = "13.0.0-alpha.4";
