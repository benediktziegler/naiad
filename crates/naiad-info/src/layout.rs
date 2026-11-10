// Ported from @mermaid-js/diagram-info 13.0.0-alpha.1, `src/layout.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Lays out the version line on v12's canvas.

use naiad_core::text::{Font, Measurer, Style};
use naiad_core::theme::Theme;

/// v12's canvas width (`infoRenderer.ts`), in px.
pub const WIDTH: f64 = 400.0;
/// v12's canvas height.
pub const HEIGHT: f64 = 100.0;
/// Where the version is centred.
pub const X: f64 = 100.0;
/// The version's baseline.
pub const Y: f64 = 40.0;
/// The version's font size.
pub const FONT_SIZE: f64 = 32.0;
/// The version's weight: v12 sets none.
pub const WEIGHT: u16 = 400;

/// A box in px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// The laid-out version line.
#[derive(Debug, Clone, PartialEq)]
pub struct InfoLayout {
    /// `v<version>`.
    pub text: String,
    /// The centre of the text.
    pub x: f64,
    /// Its baseline.
    pub y: f64,
    /// Its font size.
    pub font_size: f64,
    /// The canvas, grown to hold the text.
    pub bounds: Bounds,
}

/// Lays out the version line for `version` (the `mermaid` release that renders it).
pub fn layout_info(theme: &Theme, measurer: &dyn Measurer, version: &str) -> InfoLayout {
    let text = format!("v{version}");
    let font = Font {
        family: theme.value("fontFamily"),
        size: FONT_SIZE,
        weight: WEIGHT,
    };
    let half = measurer.width(&text, &font, Style::NONE) / 2.0;
    let m = measurer.metrics(&font);
    let left = 0f64.min(X - half);
    let top = 0f64.min(Y - m.ascent);
    let right = WIDTH.max(X + half);
    let bottom = HEIGHT.max(Y + m.descent);
    InfoLayout {
        text,
        x: X,
        y: Y,
        font_size: FONT_SIZE,
        bounds: Bounds {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        },
    }
}
