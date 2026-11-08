//! Flowcharts for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-flowchart`).
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. Parts of the upstream
//! flowchart are themselves based on Pele, Copyright (c) 2026 kepano, MIT License. See
//! `THIRD_PARTY_NOTICES` at the repository root.

mod lexer;
mod model;
mod names;
mod parser;
mod tokens;

pub use model::{Callback, ClassDef, Edge, FlowModel, LabelType, Link, Subgraph, Vertex};
pub use names::{SHAPE_GROUPS, is_valid_shape, shape_names};
pub use parser::{ParseOptions, detect, parse};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "flowchart";
