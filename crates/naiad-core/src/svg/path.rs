// Ported from @mermaid-js/core 13.0.0-alpha.1, `src/svg/path.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Path data and transforms built from numbers, so they never carry free text.

use super::escape::num;

/// Builds SVG path data.
#[derive(Debug, Default, Clone)]
pub struct PathBuilder {
    d: String,
}

impl PathBuilder {
    /// An empty path.
    pub fn new() -> Self {
        Self::default()
    }

    /// `M x,y`.
    pub fn move_to(mut self, x: f64, y: f64) -> Self {
        self.d += &format!("M{},{}", num(x), num(y));
        self
    }

    /// `L x,y`.
    pub fn line_to(mut self, x: f64, y: f64) -> Self {
        self.d += &format!("L{},{}", num(x), num(y));
        self
    }

    /// `C x1,y1 x2,y2 x,y`.
    pub fn curve_to(mut self, x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64) -> Self {
        self.d += &format!(
            "C{},{} {},{} {},{}",
            num(x1),
            num(y1),
            num(x2),
            num(y2),
            num(x),
            num(y)
        );
        self
    }

    /// `A rx,ry rotation large,sweep x,y`.
    #[allow(clippy::too_many_arguments)]
    pub fn arc_to(
        mut self,
        rx: f64,
        ry: f64,
        rotation: f64,
        large: bool,
        sweep: bool,
        x: f64,
        y: f64,
    ) -> Self {
        self.d += &format!(
            "A{},{} {} {},{} {},{}",
            num(rx),
            num(ry),
            num(rotation),
            u8::from(large),
            u8::from(sweep),
            num(x),
            num(y)
        );
        self
    }

    /// `Q x1,y1 x,y`.
    pub fn quad_to(mut self, x1: f64, y1: f64, x: f64, y: f64) -> Self {
        self.d
            .push_str(&format!("Q{},{} {},{}", num(x1), num(y1), num(x), num(y)));
        self
    }

    /// `Z`.
    pub fn close(mut self) -> Self {
        self.d.push('Z');
        self
    }

    /// The path data.
    pub fn done(self) -> String {
        self.d
    }
}

/// `translate(x,y)`.
pub fn translate(x: f64, y: f64) -> String {
    format!("translate({},{})", num(x), num(y))
}

/// `rotate(angle)`, or `rotate(angle,cx,cy)` about a centre.
pub fn rotate(angle: f64, centre: Option<(f64, f64)>) -> String {
    match centre {
        None => format!("rotate({})", num(angle)),
        Some((cx, cy)) => format!("rotate({},{},{})", num(angle), num(cx), num(cy)),
    }
}

/// `scale(sx,sy)`.
pub fn scale(sx: f64, sy: f64) -> String {
    format!("scale({},{})", num(sx), num(sy))
}

/// Several transforms applied in order, as one attribute value.
pub fn transforms(parts: &[&str]) -> String {
    parts.join(" ")
}
