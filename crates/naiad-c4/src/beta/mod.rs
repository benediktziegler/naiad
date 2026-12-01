//! c4-beta (spec #730): the second C4 notation, parsed into its own model and laid out with
//! core's layered engine, then drawn by C4's painters.

mod build;
mod layout;
mod lexer;
mod model;
mod paint;
mod parser;

pub use layout::{BetaSetup, LegendOut, LegendRow, LegendTag, layout_c4_beta};
pub use model::{BetaElement, BetaRelation, BetaStyle, C4BetaModel};
pub(crate) use paint::beta_paints;
pub use parser::{detect_beta, parse_beta, parse_beta_with_limits};
