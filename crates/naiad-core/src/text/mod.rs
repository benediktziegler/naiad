//! Text measurement and label layout (`@mermaid-js/core/text`).
//!
//! Core never touches a font rasterizer or the DOM: diagram code measures through a
//! [`Measurer`]. The default [`TableMeasurer`] sums advance widths from tables embedded in the
//! crate, which is what upstream uses in Node and with `deterministic: true`, so output is the
//! same on every platform.

mod ellipsis;
mod fonts;
pub mod inline;
mod label;
mod label_source;
mod link_label;
mod measurer;
mod metrics;
mod v12_label;

pub use ellipsis::{ELLIPSIS, truncate_line_with_ellipsis};
pub use fonts::{DEFAULT_FONT_FAMILY, family_names, font_size_px};
pub use inline::{Inline, InlineBox, NestedLink};
pub use label::{LabelBox, LabelOptions, Markup, Run, RunAttrs, layout_label, layout_label_with};
pub use label::{decode_entities, decode_xml_entities, entity_at, plain_lines, xml_entity_at};
pub use label_source::{
    LabelSource, MARKDOWN_NOT_READ, MARKDOWN_NOT_READ_MESSAGE, label_source, markdown_outside,
    read_label, without_end_breaks,
};
pub use link_label::Link;
pub use measurer::{Font, Measurer, SMALLER, Style, TableMeasurer, VerticalMetrics};
pub use v12_label::v12_label;
