// Ported from @mermaid-js/shared 13.0.0-beta.5, `src/svg/arrowheads.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The v12 end markers (`arrow_point`, `arrow_circle`, `arrow_cross`) and the room they take.

use crate::svg::{Attrs, PathBuilder, SvgWriter, Value};
use crate::theme::Theme;

/// The arrowhead variables, as numbers.
#[derive(Debug, Clone, Copy)]
#[allow(missing_docs)]
pub struct Heads {
    pub gap: f64,
    pub length: f64,
    pub width: f64,
    pub circle_size: f64,
    pub circle_gap: f64,
    pub cross_size: f64,
    pub cross_gap: f64,
    pub cross_stroke_width: f64,
}

/// Reads the arrowhead variables as numbers (they never become CSS variables).
pub fn arrowheads(theme: &Theme) -> Heads {
    Heads {
        gap: theme.number("arrowheadGap"),
        length: theme.number("arrowheadLength"),
        width: theme.number("arrowheadWidth"),
        circle_size: theme.number("circleArrowheadSize"),
        circle_gap: theme.number("circleArrowheadGap"),
        cross_size: theme.number("crossArrowheadSize"),
        cross_gap: theme.number("crossArrowheadGap"),
        cross_stroke_width: theme.number("crossArrowheadStrokeWidth"),
    }
}

/// How far an end marker of this v12 type (any other has no head) shortens the line from the
/// node outline: past the gap and under the arrowhead, so the line never shows between the tip
/// and the node.
pub fn marker_trim(kind: &str, g: &Heads) -> f64 {
    match kind {
        "arrow_point" => point_trim(g.gap, g.length),
        "arrow_circle" => g.circle_gap + g.circle_size / 2.0,
        "arrow_cross" => g.cross_gap + g.cross_size / 2.0,
        _ => 0.0,
    }
}

/// The box an end marker of this v12 type is drawn in (as [`marker`] draws it): from the node
/// outline `back` along the line and `side` to each side of it. Empty for a type with no head.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Reach {
    /// Along the line, from the outline.
    pub back: f64,
    /// To each side of the line.
    pub side: f64,
}

/// [`Reach`] of an end marker of this v12 type.
pub fn marker_reach(kind: &str, g: &Heads) -> Reach {
    match kind {
        "arrow_point" => Reach {
            back: g.gap + g.length,
            side: g.width / 2.0,
        },
        "arrow_circle" => Reach {
            back: g.circle_gap + g.circle_size,
            side: g.circle_size / 2.0,
        },
        "arrow_cross" => {
            // The arms reach half the square's side along and across the line, plus half the
            // stroke.
            let half = g.cross_size / 2.0 + g.cross_stroke_width / 2.0;
            Reach {
                back: g.cross_gap + g.cross_size / 2.0 + half,
                side: half,
            }
        }
        _ => Reach::default(),
    }
}

/// [`marker_trim`] of a point head, from its gap and length alone.
pub fn point_trim(gap: f64, length: f64) -> f64 {
    gap + 0f64.max(length - 1.0)
}

/// Where a marker goes: the line meets the outline at (`x`, `y`) heading along (`dx`, `dy`).
#[derive(Debug, Clone, Copy)]
#[allow(missing_docs)]
pub struct End {
    pub x: f64,
    pub y: f64,
    pub dx: f64,
    pub dy: f64,
}

/// Draws a v12 end marker. The marker sits its gap before the outline; `paint` gives its colour
/// as `fill`. With `fade`, the stroked cross head also takes the paint's `opacity`, and its
/// `fill-opacity` as `stroke-opacity`.
pub fn marker(w: &mut SvgWriter, kind: &str, end: &End, paint: &Attrs, g: &Heads, fade: bool) {
    let End { x, y, dx, dy } = *end;
    let get = |name: &str| paint.get(name).cloned();
    match kind {
        "arrow_point" => {
            let tip_x = x - dx * g.gap;
            let tip_y = y - dy * g.gap;
            let base_x = tip_x - dx * g.length;
            let base_y = tip_y - dy * g.length;
            // Half the base, across the line.
            let across_x = -dy * (g.width / 2.0);
            let across_y = dx * (g.width / 2.0);
            let d = PathBuilder::new()
                .move_to(tip_x, tip_y)
                .line_to(base_x + across_x, base_y + across_y)
                .line_to(base_x - across_x, base_y - across_y)
                .close()
                .done();
            let attrs = Attrs::new()
                .with("class", Value::from("marker"))
                .with("d", Value::Str(d))
                .with("fill", get("fill"))
                .with("opacity", get("opacity"))
                .with("fill-opacity", get("fill-opacity"))
                .with("stroke", Value::from("none"));
            w.leaf("path", &attrs);
        }
        "arrow_circle" => {
            let r = g.circle_size / 2.0;
            let back = g.circle_gap + r;
            let attrs = Attrs::new()
                .with("class", Value::from("marker"))
                .with("cx", Value::Num(x - dx * back))
                .with("cy", Value::Num(y - dy * back))
                .with("r", Value::Num(r))
                .spread(paint)
                .with("stroke", Value::from("none"));
            w.leaf("circle", &attrs);
        }
        "arrow_cross" => {
            // The arms are the diagonals of a square of side `crossSize`, `crossGap` from the
            // outline.
            let half = g.cross_size / 2.0;
            let cx = x - dx * (g.cross_gap + half);
            let cy = y - dy * (g.cross_gap + half);
            // Half of each diagonal: along the line plus or minus across it.
            let ux = (dx - dy) * half;
            let uy = (dy + dx) * half;
            let vx = (dx + dy) * half;
            let vy = (dy - dx) * half;
            let d = PathBuilder::new()
                .move_to(cx - ux, cy - uy)
                .line_to(cx + ux, cy + uy)
                .move_to(cx - vx, cy - vy)
                .line_to(cx + vx, cy + vy)
                .done();
            let mut attrs = Attrs::new()
                .with("class", Value::from("marker"))
                .with("d", Value::Str(d))
                .with("stroke", get("fill"))
                .with("stroke-width", Value::Num(g.cross_stroke_width));
            if fade {
                attrs = attrs
                    .with("opacity", get("opacity"))
                    .with("stroke-opacity", get("fill-opacity"));
            }
            w.leaf("path", &attrs);
        }
        _ => {}
    }
}
