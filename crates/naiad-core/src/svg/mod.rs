//! The typed SVG writer (`@mermaid-js/core/svg`): the only way naiad produces markup.
//!
//! Numbers are written with at most two decimals ([`num`]), text and attribute values are
//! escaped, and characters XML 1.0 cannot hold are dropped, so output is byte-identical to
//! upstream's streaming writer for the same calls.

mod escape;
mod flatten;
mod fragment;
mod hops;
mod path;
mod root;
mod style;
mod url;
mod writer;

pub use escape::{esc, esc_attr, format_duration, format_key_list, non_finite_error, num};
pub use flatten::{Flattened, flatten};
pub use fragment::{Child, Fragment};
pub use hops::{HopStyle, hop_paths};
pub use path::{PathBuilder, rotate, scale, transforms, translate};
pub use root::{Root, open_root, open_root_full, open_root_with};
pub use style::{
    CheckedStyle, check_color, check_css_color, check_filter, check_length, check_style,
    check_style_joined, hash36, is_unsafe_style, join_style, reduced_motion_style, split_top_level,
    style_property, style_scope, theme_style_sheet,
};
pub use url::{
    SecurityLevel, check_image_url, check_link_target, check_url, resolve_security_level,
};
pub use writer::{Attr, Attrs, LinearGradient, SvgWriter, Value, px, style_text};
