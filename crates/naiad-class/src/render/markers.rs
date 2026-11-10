// Ported from @mermaid-js/diagram-class 13.0.0-alpha.2, `src/render/markers.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The relationship end markers: diamonds, the extension triangle, the dependency arrow and
//! the lollipop.

use naiad_core::svg::{Attrs, PathBuilder, SvgWriter, Value};
use naiad_core::theme::Theme;

/// Every marker is at most 12 px across, outline included.
pub const MARKER_ACROSS: f64 = 12.0;
/// Tip to far end of the diamonds.
const DIAMOND: f64 = 17.0;
/// Tip to far end of the dependency arrow.
const ARROW: f64 = 9.0;
/// The dependency arrow's notch.
const NOTCH: f64 = 4.0;
/// The lollipop's diameter.
const LOLLIPOP: f64 = 12.0;
/// The lollipop's gap.
const LOLLIPOP_GAP: f64 = 1.5;
/// The aggregation diamond's gap.
const DIAMOND_GAP: f64 = 0.25;

/// The marker variables of one render's theme.
pub struct Markers {
    /// The line colour.
    pub line: String,
    /// The fill of hollow markers.
    pub hollow: String,
    hollow_width: f64,
    filled_width: f64,
    extension_length: f64,
    composition_gap: f64,
    extension_gap: f64,
    dependency_gap: f64,
}

/// Reads the marker variables of one render's theme.
pub fn markers(theme: &Theme, line: String, hollow: String) -> Markers {
    let n = |name: &str| theme.number(name).max(0.0);
    Markers {
        line,
        hollow,
        hollow_width: n("classMarkerStrokeWidth").min(4.0),
        filled_width: n("classFilledMarkerStrokeWidth").min(4.0),
        extension_length: n("extensionMarkerLength").min(24.0),
        composition_gap: n("compositionMarkerGap"),
        extension_gap: n("extensionMarkerGap"),
        dependency_gap: n("dependencyMarkerGap"),
    }
}

impl Markers {
    fn length(&self, kind: &str) -> f64 {
        match kind {
            "aggregation" | "composition" => DIAMOND,
            "extension" => self.extension_length,
            "dependency" => ARROW,
            "lollipop" => LOLLIPOP,
            _ => 0.0,
        }
    }

    fn gap(&self, kind: &str) -> f64 {
        match kind {
            "aggregation" => DIAMOND_GAP,
            "composition" => self.composition_gap,
            "extension" => self.extension_gap,
            "dependency" => self.dependency_gap,
            "lollipop" => LOLLIPOP_GAP,
            _ => 0.0,
        }
    }
}

/// How far a marker shortens the line from the node outline: to its back (or the dependency
/// arrow's notch), so the line never shows inside a hollow marker.
pub fn marker_trim(kind: &str, m: &Markers) -> f64 {
    match kind {
        "none" => 0.0,
        "dependency" => m.gap(kind) + NOTCH,
        _ => m.gap(kind) + m.length(kind),
    }
}

/// Where a marker goes: the line meets the outline at (`x`, `y`) travelling along (`dx`, `dy`).
pub struct End {
    /// Across.
    pub x: f64,
    /// Down.
    pub y: f64,
    /// Direction across.
    pub dx: f64,
    /// Direction down.
    pub dy: f64,
}

/// Draws the marker for a line that meets the outline at `end`.
pub fn marker(w: &mut SvgWriter, kind: &str, end: &End, m: &Markers) {
    if !matches!(
        kind,
        "aggregation" | "composition" | "extension" | "dependency" | "lollipop"
    ) {
        return;
    }
    let End { x, y, dx, dy } = *end;
    let filled = kind == "composition" || kind == "dependency";
    let sw = if filled {
        m.filled_width
    } else {
        m.hollow_width
    };
    let half = MARKER_ACROSS / 2.0 - sw / 2.0;
    let ax = -dy * half;
    let ay = dx * half;
    let gap = m.gap(kind);
    let back = |n: f64| (x - dx * (gap + n), y - dy * (gap + n));
    if kind == "lollipop" {
        let (cx, cy) = back(LOLLIPOP / 2.0);
        let attrs = Attrs::new()
            .with("class", Value::from("marker lollipop"))
            .with("cx", Value::Num(cx))
            .with("cy", Value::Num(cy))
            .with("r", Value::Num(half))
            .with("fill", Value::from(&m.hollow))
            .with("stroke", Value::from(&m.line))
            .with("stroke-width", Value::Num(sw));
        w.leaf("circle", &attrs);
        return;
    }
    let len = m.length(kind);
    let (tx, ty) = back(sw / 2.0);
    let mut b = PathBuilder::new().move_to(tx, ty);
    if kind == "dependency" {
        let (bx, by) = back(ARROW);
        let (nx, ny) = back(NOTCH);
        b = b
            .line_to(bx + ax, by + ay)
            .line_to(nx, ny)
            .line_to(bx - ax, by - ay);
    } else if kind == "extension" {
        let (bx, by) = back(len);
        b = b.line_to(bx + ax, by + ay).line_to(bx - ax, by - ay);
    } else {
        let (mx, my) = back((len + sw / 2.0) / 2.0);
        let (fx, fy) = back(len);
        b = b
            .line_to(mx + ax, my + ay)
            .line_to(fx, fy)
            .line_to(mx - ax, my - ay);
    }
    let attrs = Attrs::new()
        .with("class", Value::Str(format!("marker {kind}")))
        .with("d", Value::Str(b.close().done()))
        .with(
            "fill",
            Value::from(if filled { m.line.as_str() } else { "none" }),
        )
        .with(
            "stroke",
            Value::from(if sw > 0.0 { m.line.as_str() } else { "none" }),
        )
        .with("stroke-width", (sw > 0.0).then_some(Value::Num(sw)))
        .with("stroke-linejoin", Value::from("miter"));
    w.leaf("path", &attrs);
}
