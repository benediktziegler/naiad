//! Agentflow diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org): Mermaid 12's
//! `agentflow-beta`.
//!
//! **Experimental.** Mermaid 13 (`13.0.0-alpha.2`, the release naiad ports) has no agentflow
//! diagrams yet, so there is no upstream output to match byte for byte. This crate ports
//! Mermaid 12.3.0's: agentflow diagrams are a fork of flowcharts for describing agent
//! workflows (`flow … end` containers, `connector` declarations, `global … end` blocks, the
//! `-->`, `--x` and `-.-` links and a handful of shapes that say what each step is), read by
//! v12's agentflow grammar (its jison tables) into its agentflow DB. The tests check the parse
//! model against Mermaid 12.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod db;
mod edges;
mod label;
mod layout;
mod lexer;
mod model;
mod parser;
mod scene;
mod shapes;
mod tables;
mod url;

pub use config::{AgentflowConfig, AgentflowSection};
pub use db::{EDGE_LIMIT, NODE_LIMIT, SUBGRAPH_LIMIT};
pub use layout::{AgentflowLayout, DRAW_LIMIT, layout};
pub use model::{
    AgentflowData, AgentflowDiagnostic, AgentflowModel, Connector, EdgeData, LabelType, NodeData,
    Other,
};
pub use parser::{detect, parse};

/// The diagram id of `agentflow-beta`, as Mermaid names it.
pub const ID: &str = "agentflow";
