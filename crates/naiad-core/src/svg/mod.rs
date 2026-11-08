//! The typed SVG writer (`@mermaid-js/core/svg`): the only way naiad produces markup.
//!
//! Numbers are written with at most two decimals ([`num`]), text and attribute values are
//! escaped, and characters XML 1.0 cannot hold are dropped, so output is byte-identical to
//! upstream's streaming writer for the same calls.

mod escape;
mod path;
mod writer;

pub use escape::{esc, esc_attr, num};
pub use path::{PathBuilder, scale, transforms, translate};
pub use writer::{Attr, SvgWriter, Value, px, style_text};
