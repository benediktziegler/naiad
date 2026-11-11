// Ported from @mermaid-js/diagram-venn 13.0.0-alpha.2, `src/render/colour.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The colour maths of v12's set labels: khroma's `isDark` of the background and its
//! `lighten` / `darken` of a circle's colour by 30 HSL points.

use naiad_core::jsnum;
use naiad_core::theme::color::{Rgba, luminance};

fn round10(n: f64) -> f64 {
    jsnum::round(n * 1e10) / 1e10
}

/// `c` as khroma's HSL channels: hue in degrees, saturation and lightness 0–100.
fn rgb_to_hsl(c: Rgba) -> [f64; 3] {
    let (r, g, b) = (c[0] / 255.0, c[1] / 255.0, c[2] / 255.0);
    let max = jsnum::max(jsnum::max(r, g), b);
    let min = jsnum::min(jsnum::min(r, g), b);
    let l = (max + min) / 2.0;
    let d = max - min;
    let mut h = 0.0;
    let mut s = 0.0;
    if d > 0.0 {
        s = d / (1.0 - (2.0 * l - 1.0).abs());
        h = if max == r {
            ((g - b) / d + 6.0) % 6.0
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
    }
    [h * 60.0, s * 100.0, l * 100.0]
}

/// HSL channels back to sRGB, as a browser converts `hsl()`.
fn hsl_to_rgb(c: [f64; 3], alpha: f64) -> Rgba {
    let lt = c[2] / 100.0;
    let k = (c[1] / 100.0) * jsnum::min(lt, 1.0 - lt);
    let hue = c[0] / 30.0;
    let ch = |o: f64| {
        let t = (o + hue) % 12.0;
        (lt - k * jsnum::max(-1.0, jsnum::min(jsnum::min(t - 3.0, 9.0 - t), 1.0))) * 255.0
    };
    [ch(0.0), ch(8.0), ch(4.0), alpha]
}

/// khroma's `lighten(c, dl)` (`darken` for a negative `dl`): lightness moved, clamped 0–100.
pub fn shift_lightness(c: Rgba, dl: f64) -> Rgba {
    let [h, s, l] = rgb_to_hsl(c);
    hsl_to_rgb(
        [
            round10(h),
            round10(s),
            round10(jsnum::min(jsnum::max(l + dl, 0.0), 100.0)),
        ],
        c[3],
    )
}

/// khroma's `isDark`: relative luminance below one half.
pub fn is_dark(c: Rgba) -> bool {
    luminance(c) < 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shifts_lightness() {
        let c = shift_lightness([255.0, 0.0, 0.0, 1.0], 30.0);
        assert!((c[0] - 255.0).abs() < 1e-9 && (c[1] - 153.0).abs() < 1e-9);
        assert!(!is_dark([255.0, 255.0, 255.0, 1.0]));
    }
}
