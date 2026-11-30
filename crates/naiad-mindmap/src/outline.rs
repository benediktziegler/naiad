// Ported from @mermaid-js/diagram-mindmap 13.0.0-alpha.4, `src/layout/outline.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Mindmap's bang outline; the cloud and the arc geometry are the shared shapes'.

pub use naiad_core::shared::shapes::outline::{
    Arc, Bounds, Outline, arc_box, cloud_outline, from_corner, outline_box,
};

/// `bang.ts`: fourteen arcs round a `w` × `h` frame, of radius `0.15 · arc_width`
/// (`r · 0.8` mid-side).
pub fn bang_outline(w: f64, h: f64, arc_width: f64) -> Outline {
    let r = 0.15 * arc_width;
    let s = r * 0.8;
    from_corner(
        w,
        h,
        false,
        &[
            [r, r, 1.0, w * 0.25, -h * 0.1],
            [r, r, 1.0, w * 0.25, 0.0],
            [r, r, 1.0, w * 0.25, 0.0],
            [r, r, 1.0, w * 0.25, h * 0.1],
            [r, r, 1.0, w * 0.15, h * 0.33],
            [s, s, 1.0, 0.0, h * 0.34],
            [r, r, 1.0, -w * 0.15, h * 0.33],
            [r, r, 1.0, -w * 0.25, h * 0.15],
            [r, r, 1.0, -w * 0.25, 0.0],
            [r, r, 1.0, -w * 0.25, 0.0],
            [r, r, 1.0, -w * 0.25, -h * 0.15],
            [r, r, 1.0, -w * 0.1, -h * 0.33],
            [s, s, 1.0, 0.0, -h * 0.34],
            [r, r, 1.0, w * 0.1, -h * 0.33],
        ],
    )
}
