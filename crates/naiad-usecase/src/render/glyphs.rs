// Ported from @mermaid-js/diagram-usecase 13.0.0-alpha.1, `src/render/glyphs.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The actor figures (v12's shapes), drawn about the glyph box's centre.

use naiad_core::svg::PathBuilder;

/// One path command.
#[derive(Debug, Clone, Copy)]
pub enum Op {
    /// Move to.
    M(f64, f64),
    /// Line to.
    L(f64, f64),
    /// Cubic curve to.
    C(f64, f64, f64, f64, f64, f64),
    /// Close.
    Z,
}

use Op::{C, L, M, Z};

/// The stick figure.
pub const STICK_FIGURE: &[Op] = &[
    M(0.0, -12.0),
    C(6.627, -12.0, 12.0, -17.373, 12.0, -24.0),
    C(12.0, -30.627, 6.627, -36.0, 0.0, -36.0),
    C(-6.627, -36.0, -12.0, -30.627, -12.0, -24.0),
    C(-12.0, -17.373, -6.627, -12.0, 0.0, -12.0),
    Z,
    M(0.0, -12.0),
    L(0.0, 8.0),
    M(-17.0, -5.0),
    L(17.0, -5.0),
    M(0.0, 8.0),
    L(-15.0, 28.0),
    M(0.0, 8.0),
    L(15.0, 28.0),
];

/// The hollow figure's body.
pub const HOLLOW_BODY: &[Op] = &[
    M(-22.0, -10.0),
    L(22.0, -10.0),
    L(22.0, 0.0),
    L(6.0, 0.0),
    L(22.0, 17.0),
    L(13.0, 28.0),
    L(0.0, 13.0),
    L(-13.0, 28.0),
    L(-22.0, 17.0),
    L(-6.0, 0.0),
    L(-22.0, 0.0),
    Z,
];

/// The hollow figure's head: centre y and radius.
pub const HOLLOW_HEAD: (f64, f64) = (-23.0, 9.0);

/// The awesome silhouette.
pub const AWESOME_SILHOUETTE: &[Op] = &[
    M(0.0, -34.0),
    C(7.18, -34.0, 13.0, -28.18, 13.0, -21.0),
    C(13.0, -13.82, 7.18, -8.0, 0.0, -8.0),
    C(-7.18, -8.0, -13.0, -13.82, -13.0, -21.0),
    C(-13.0, -28.18, -7.18, -34.0, 0.0, -34.0),
    Z,
    M(-24.0, 25.0),
    C(-24.0, 7.0, -14.0, -3.0, 0.0, -3.0),
    C(14.0, -3.0, 24.0, 7.0, 24.0, 25.0),
    C(24.0, 28.0, 21.0, 30.0, 18.0, 30.0),
    L(-18.0, 30.0),
    C(-21.0, 30.0, -24.0, 28.0, -24.0, 25.0),
    Z,
];

/// `glyph` as path data.
pub fn glyph_path(glyph: &[Op]) -> String {
    let mut b = PathBuilder::new();
    for op in glyph {
        b = match *op {
            M(x, y) => b.move_to(x, y),
            L(x, y) => b.line_to(x, y),
            C(a, c, d, e, f, g) => b.curve_to(a, c, d, e, f, g),
            Z => b.close(),
        };
    }
    b.done()
}

/// A head's business chord: the end points of a chord 0.6 r off its centre, at 60°.
fn chord(cy: f64, r: f64) -> [f64; 4] {
    let angle = std::f64::consts::PI / 3.0;
    let offset = 0.6f64;
    let off = r * offset;
    let half = r * (1.0 - offset.powi(2)).sqrt();
    let dx = angle.cos();
    let dy = -angle.sin();
    let cx = off * -dy;
    let my = cy + off * dx;
    [
        cx - half * dx,
        my - half * dy,
        cx + half * dx,
        my + half * dy,
    ]
}

/// The business mark of an actor kind, as a line's end points.
pub fn business_mark(kind: &str) -> [f64; 4] {
    match kind {
        "hollow" => chord(HOLLOW_HEAD.0, HOLLOW_HEAD.1),
        "awesome" => chord(-21.0, 13.0),
        "icon" => [12.0, -8.0, 26.0, -26.0],
        _ => chord(-24.0, 12.0),
    }
}

/// v12's glyph class per kind.
pub fn glyph_class(kind: &str) -> &'static str {
    match kind {
        "hollow" => "usecase-actor-hollow",
        "awesome" => "usecase-actor-awesome",
        "icon" => "usecase-actor-icon",
        _ => "usecase-actor-shape usecase-actor-normal",
    }
}
