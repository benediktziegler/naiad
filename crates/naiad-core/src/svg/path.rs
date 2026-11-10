// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/svg/path.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Path data and transforms built from numbers, so they never carry free text.

use super::escape::num_into;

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

    /// Appends `cmd` and then each point as `x,y`, the points separated by spaces.
    fn cmd(mut self, cmd: char, points: &[(f64, f64)]) -> Self {
        self.d.push(cmd);
        for (i, &(x, y)) in points.iter().enumerate() {
            if i > 0 {
                self.d.push(' ');
            }
            pair(&mut self.d, x, y);
        }
        self
    }

    /// `M x,y`.
    pub fn move_to(self, x: f64, y: f64) -> Self {
        self.cmd('M', &[(x, y)])
    }

    /// `L x,y`.
    pub fn line_to(self, x: f64, y: f64) -> Self {
        self.cmd('L', &[(x, y)])
    }

    /// `C x1,y1 x2,y2 x,y`.
    pub fn curve_to(self, x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64) -> Self {
        self.cmd('C', &[(x1, y1), (x2, y2), (x, y)])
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
        let d = &mut self.d;
        d.push('A');
        pair(d, rx, ry);
        d.push(' ');
        num_into(d, rotation);
        d.push(' ');
        d.push(if large { '1' } else { '0' });
        d.push(',');
        d.push(if sweep { '1' } else { '0' });
        d.push(' ');
        pair(d, x, y);
        self
    }

    /// `Q x1,y1 x,y`.
    pub fn quad_to(self, x1: f64, y1: f64, x: f64, y: f64) -> Self {
        self.cmd('Q', &[(x1, y1), (x, y)])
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

/// `x,y` appended to `out`.
fn pair(out: &mut String, x: f64, y: f64) {
    num_into(out, x);
    out.push(',');
    num_into(out, y);
}

/// `name(a,b,…)`.
fn call(name: &str, args: &[f64]) -> String {
    let mut out = String::with_capacity(name.len() + 2 + 8 * args.len());
    out.push_str(name);
    out.push('(');
    for (i, &a) in args.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        num_into(&mut out, a);
    }
    out.push(')');
    out
}

/// `translate(x,y)`.
pub fn translate(x: f64, y: f64) -> String {
    call("translate", &[x, y])
}

/// `rotate(angle)`, or `rotate(angle,cx,cy)` about a centre.
pub fn rotate(angle: f64, centre: Option<(f64, f64)>) -> String {
    match centre {
        None => call("rotate", &[angle]),
        Some((cx, cy)) => call("rotate", &[angle, cx, cy]),
    }
}

/// `scale(sx,sy)`.
pub fn scale(sx: f64, sy: f64) -> String {
    call("scale", &[sx, sy])
}

/// Several transforms applied in order, as one attribute value.
pub fn transforms(parts: &[&str]) -> String {
    parts.join(" ")
}
