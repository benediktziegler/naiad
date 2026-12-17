// Ported from @mermaid-js/diagram-agentflow 13.0.0-beta.4, `src/layout/shapes.ts` and
// `src/layout/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The size, edge span, corner radius and outline of each shape agentflow draws, and the px
//! metrics they are built from.

use naiad_core::shared::shapes::kit::{TIP_STEPS, rounded_polygon};
use naiad_core::{jsmath, jsnum};

/// Agentflow's px metrics (v12's lengths, as flowchart's builder took them).
pub mod metrics {
    pub const MIN_LABEL: f64 = 12.0;
    pub const FRAME: f64 = 8.0;
    pub const DOC_RULE: f64 = 8.0;
    pub const WAVE_DEPTH: f64 = 10.0;
    pub const WAVE_CONTROL: f64 = 12.0;
    pub const LEAN_CUT: f64 = 0.25;
    pub const LEAN_GROW: f64 = 0.5;
    pub const ROUND_SPAN: f64 = 0.6;
    pub const HEX_SPAN: f64 = 0.5;
    /// How much of a slanted side ends spread along.
    pub const SLANT_SPAN: f64 = 0.75;
    pub const CORNER: f64 = 12.0;
    pub const FLOW_RADIUS: f64 = 10.0;
    pub const CARD_PAD: f64 = 8.0;
    pub const CARD_GAP: f64 = 8.0;
    pub const CARD_ROW: f64 = 20.0;
    pub const CARD_MIN_WIDTH: f64 = 80.0;
    pub const CARD_INSET: f64 = 8.0;
    pub const CARD_DOT: f64 = 2.5;
    pub const CARD_DOT_GAP: f64 = 10.0;
    pub const CURVE_STEPS: usize = 8;
    pub const ON_SIDE: f64 = 0.5;
}

use metrics as m;

/// A pair of paddings.
#[derive(Debug, Clone, Copy, Default)]
#[allow(missing_docs)]
pub struct Xy {
    pub x: f64,
    pub y: f64,
}

/// The theme's paddings, in px.
#[derive(Debug, Clone, Copy, Default)]
#[allow(missing_docs)]
pub struct Pads {
    pub node: Xy,
    pub r: f64,
    pub pad: f64,
    /// The radius of a diamond's rounded tips (`diamondRadius`); 0 draws them sharp.
    pub diamond_r: f64,
    pub hexagon: Xy,
    pub hexagon_slant: f64,
    pub subroutine: Xy,
    pub lean: Xy,
}

/// A point.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct P {
    pub x: f64,
    pub y: f64,
}

/// A shape's size and the label's offset from its centre.
#[allow(missing_docs)]
pub struct Size {
    pub w: f64,
    pub h: f64,
    pub dy: f64,
}

fn p(x: f64, y: f64) -> P {
    P { x, y }
}

/// A `W` × `H` box with corners of radius `r`, clockwise from the top left corner's arc.
fn rounded_box(w: f64, h: f64, r: f64, steps: usize) -> Vec<P> {
    let x = w / 2.0;
    let y = h / 2.0;
    if r <= 0.0 {
        return vec![p(-x, -y), p(x, -y), p(x, y), p(-x, y)];
    }
    let pi = std::f64::consts::PI;
    let corners = [
        (-x + r, -y + r, pi),
        (x - r, -y + r, -pi / 2.0),
        (x - r, y - r, 0.0),
        (-x + r, y - r, pi / 2.0),
    ];
    let mut out = Vec::new();
    for (cx, cy, start) in corners {
        for i in 0..=steps {
            let a = start + (i as f64 / steps as f64) * (pi / 2.0);
            out.push(p(cx + r * jsmath::cos(a), cy + r * jsmath::sin(a)));
        }
    }
    out
}

fn flat(w: f64, h: f64, sideways: bool) -> f64 {
    (if sideways { h } else { w }) - 2.0 * m::CORNER
}

/// The size of `shape` around a `tw` × `th` label.
pub fn shape_size(shape: &str, tw: f64, th: f64, g: &Pads) -> Size {
    let (w, h, dy) = match shape {
        "fr-rect" => (
            tw + g.subroutine.x + 2.0 * m::FRAME,
            th + g.subroutine.y,
            0.0,
        ),
        "lean-r" => {
            let h = th + g.lean.y;
            (tw + g.lean.x + m::LEAN_GROW * h, h, 0.0)
        }
        "diam" => {
            let s = tw + th + 2.0 * g.pad;
            (s, s, 0.0)
        }
        "lin-doc" => (
            tw + 2.0 * g.node.x + m::DOC_RULE,
            th + 2.0 * g.node.y + m::WAVE_DEPTH,
            -m::WAVE_DEPTH / 2.0,
        ),
        "hex" => {
            let h = th + g.hexagon.y;
            (tw + 2.0 * (h / g.hexagon_slant) + g.hexagon.x, h, 0.0)
        }
        "collapsedGroup" => (
            jsnum::max(tw + 2.0 * m::CARD_PAD, m::CARD_MIN_WIDTH),
            th + m::CARD_GAP + m::CARD_ROW + 2.0 * m::CARD_PAD,
            -(m::CARD_GAP + m::CARD_ROW) / 2.0,
        ),
        // `rounded`: the task, the connector and every removed or unsupported shape.
        _ => (
            jsnum::max(tw, m::MIN_LABEL) + 2.0 * g.pad,
            th + 2.0 * g.pad,
            0.0,
        ),
    };
    Size { w, h, dy }
}

/// How much of a side edges may spread along.
pub fn shape_span(shape: &str, w: f64, h: f64, sideways: bool) -> f64 {
    let s = match shape {
        // Its slanted sides spread ends too, an eighth of the side kept clear at each corner.
        "lean-r" => {
            if sideways {
                h * m::SLANT_SPAN
            } else {
                w - 2.0 * m::LEAN_CUT * h - 2.0 * m::CORNER
            }
        }
        "diam" => (if sideways { h } else { w }) * m::ROUND_SPAN,
        // Ends spread as on a box; one on the bottom lands on the wave.
        "hex" => {
            if sideways {
                h * m::HEX_SPAN
            } else {
                w - h / 2.0 - m::CORNER
            }
        }
        _ => flat(w, h, sideways),
    };
    jsnum::max(0.0, s)
}

/// `Math.min(a, b, c)`.
fn min3(a: f64, b: f64, c: f64) -> f64 {
    jsnum::min(jsnum::min(a, b), c)
}

/// The corner radius of a rounded shape's outline (the task box and the card), else 0.
pub fn corner_radius(shape: &str, w: f64, h: f64, g: &Pads) -> f64 {
    match shape {
        "rounded" => min3(g.r, w / 2.0, h / 2.0),
        "collapsedGroup" => min3(m::FLOW_RADIUS, w / 2.0, h / 2.0),
        _ => 0.0,
    }
}

/// The shape's outline in its own frame: a closed polygon, centre at 0, y down.
pub fn shape_outline(shape: &str, w: f64, h: f64, g: &Pads) -> Vec<P> {
    match shape {
        "fr-rect" => rounded_box(w, h, 0.0, 0),
        "lean-r" => {
            let c = m::LEAN_CUT * h;
            vec![
                p(-w / 2.0 + c, -h / 2.0),
                p(w / 2.0, -h / 2.0),
                p(w / 2.0 - c, h / 2.0),
                p(-w / 2.0, h / 2.0),
            ]
        }
        // The diamond's outline: its tips rounded by `diamondRadius` (D909), sharp at 0.
        "diam" => {
            let points = [0.0, -h / 2.0, w / 2.0, 0.0, 0.0, h / 2.0, -w / 2.0, 0.0];
            let flat = if g.diamond_r > 0.0 {
                rounded_polygon(&points, g.diamond_r, TIP_STEPS)
            } else {
                points.to_vec()
            };
            flat.as_chunks::<2>()
                .0
                .iter()
                .map(|c| p(c[0], c[1]))
                .collect()
        }
        "lin-doc" => {
            let x = w / 2.0;
            let base = h / 2.0 - m::WAVE_DEPTH;
            let k = 2.0 * m::WAVE_CONTROL;
            let n = 2 * m::CURVE_STEPS;
            let mut out = vec![p(-x, -h / 2.0), p(x, -h / 2.0)];
            for i in 0..=n {
                let t = i as f64 / n as f64;
                out.push(p(x * (1.0 - t), base - k * t * (1.0 - t)));
            }
            for i in 1..=n {
                let t = i as f64 / n as f64;
                out.push(p(-x * t, base + k * t * (1.0 - t)));
            }
            out
        }
        "hex" => {
            let c = h / g.hexagon_slant;
            let x = w / 2.0;
            let y = h / 2.0;
            vec![
                p(-x + c, -y),
                p(x - c, -y),
                p(x, 0.0),
                p(x - c, y),
                p(-x + c, y),
                p(-x, 0.0),
            ]
        }
        _ => rounded_box(w, h, corner_radius(shape, w, h, g), m::CURVE_STEPS),
    }
}
