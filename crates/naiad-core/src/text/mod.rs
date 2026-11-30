//! Text measurement and label layout (`@mermaid-js/core/text`).
//!
//! Core never touches a font rasterizer or the DOM: diagram code measures through a
//! [`Measurer`]. The default [`TableMeasurer`] sums advance widths from tables embedded in the
//! crate, which is what upstream uses in Node and with `deterministic: true`, so output is the
//! same on every platform.

mod fonts;
pub mod inline;
mod label;
mod measurer;
mod metrics;
mod unicode;
mod v12_label;

pub use fonts::{DEFAULT_FONT_FAMILY, family_names, font_size_px};
pub use inline::{Inline, InlineBox};
pub use label::{LabelBox, LabelOptions, Markup, Run, layout_label, layout_label_with};
pub use label::{decode_entities, entity_at, plain_lines};
pub use measurer::{Font, Measurer, SMALLER, Style, TableMeasurer, VerticalMetrics};
pub use v12_label::v12_label;
