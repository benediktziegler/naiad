//! Swimlane diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org): Mermaid 12's
//! `swimlane-beta`.
//!
//! **Experimental.** Mermaid 13 (`13.0.0-alpha.2`, the release naiad ports) has no swimlane
//! diagrams yet, so there is no upstream output to match byte for byte. This crate ports
//! Mermaid 12.3.0's: swimlane diagrams are flowcharts whose subgraphs are lanes, read by v12's
//! flowchart grammar (its jison tables) into its flowchart DB, and laid out by v12's swimlane
//! layout ([`layout`]: lanes, a layered layout, an orthogonal edge router and its clean-up
//! passes). Nodes are sized by drawing them as v12 does ([`shapes`], [`measure`]: v12's
//! flowchart shapes, with the outlines roughjs draws at roughness 0). The tests check the parse
//! model, the node sizes and the layout against Mermaid 12.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod db;
mod label;
pub mod layout;
mod lexer;
pub mod measure;
mod model;
mod parser;
pub mod scene;
pub mod shapes;
mod tables;
mod url;

pub use config::SwimlaneConfig;
pub use db::{EDGE_LIMIT, NODE_LIMIT, SUBGRAPH_LIMIT};
pub use model::{DroppedMember, EdgeData, LabelType, NodeData, Other, SwimlaneData, SwimlaneModel};
pub use parser::{detect, parse};

/// The diagram id of `swimlane-beta`, as Mermaid names it.
pub const ID: &str = "swimlane";
