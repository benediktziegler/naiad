//! PNG and JPEG output for naiad: draws the SVG naiad renders with
//! [resvg](https://github.com/linebender/resvg) and encodes it.
//!
//! This is naiad's own output, not a port: Mermaid draws only SVG and leaves images to the
//! browser. The SVG is rendered with [`ThemeConfig::literal`](naiad_core::theme::ThemeConfig)
//! so that its colours are plain values; [`rasterize`] substitutes the remaining CSS
//! variables, draws text with the embedded Liberation Sans (metric-compatible with Arial,
//! which naiad measures text with) plus any fonts the caller adds, and never reads files or
//! the network: `<image>` elements are left out with a `RASTER_IMAGE_SKIPPED` warning.
//!
//! naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. The
//! embedded Liberation Sans fonts are under the SIL Open Font License 1.1 (`fonts/OFL.txt`).
//! See `THIRD_PARTY_NOTICES` at the repository root.

mod flatten;

use std::sync::Arc;

use naiad_core::theme::color::{Rgba, parse_color};
use naiad_core::{Diagnostic, Error, Range};
use resvg::{tiny_skia, usvg};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The embedded fonts: Liberation Sans regular, bold, italic and bold italic.
const FONTS: [&[u8]; 4] = [
    include_bytes!("../fonts/LiberationSans-Regular.ttf"),
    include_bytes!("../fonts/LiberationSans-Bold.ttf"),
    include_bytes!("../fonts/LiberationSans-Italic.ttf"),
    include_bytes!("../fonts/LiberationSans-BoldItalic.ttf"),
];

/// The family every generic family and unknown font falls back to.
const FALLBACK_FAMILY: &str = "Liberation Sans";

/// The largest image side, in pixels.
pub const MAX_SIDE: u32 = 16_384;

/// The start of the [`Error::Internal`] message for an SVG whose `viewBox` is too large to draw.
pub const OVERSIZED: &str = "the SVG's viewBox is too large to draw";
/// The most pixels an image may have (128 MiB of RGBA).
pub const MAX_PIXELS: u64 = 32 * 1024 * 1024;

/// An image file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum ImageFormat {
    /// PNG, with an alpha channel.
    Png,
    /// JPEG (baseline, 4:4:4), opaque: a transparent background becomes white.
    Jpeg,
}

impl ImageFormat {
    /// The format named `name`: `png`, or `jpeg` / `jpg` (any case).
    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "png" => Some(Self::Png),
            "jpeg" | "jpg" => Some(Self::Jpeg),
            _ => None,
        }
    }

    /// The format's name: `png` or `jpeg`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
        }
    }

    /// The format's media type.
    pub fn mime_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
        }
    }
}

impl std::fmt::Display for ImageFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// The `raster` options (naiad's own; Mermaid has none). Read leniently: `null`, values of the
/// wrong type and values out of range fall back to the default with a `RASTER_OPTION` warning.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RasterConfig {
    /// Pixels per SVG unit, above 0 (default 1; 2 for a sharp image on high-density screens).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<Value>,
    /// The image width in pixels; wins over `scale` and keeps the aspect ratio.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<Value>,
    /// The background, a CSS colour (default `white`); `transparent` keeps PNG transparent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Value>,
    /// JPEG quality from 1 to 100 (default 90).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<Value>,
}

/// [`RasterConfig`] resolved to values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RasterOptions {
    /// Pixels per SVG unit.
    pub scale: f64,
    /// The image width in pixels, when set.
    pub width: Option<u32>,
    /// The background colour, straight (not premultiplied) RGBA, channels 0–255, alpha 0–1.
    pub background: Rgba,
    /// JPEG quality, 1–100.
    pub quality: u8,
}

impl Default for RasterOptions {
    fn default() -> Self {
        Self {
            scale: 1.0,
            width: None,
            background: [255.0, 255.0, 255.0, 1.0],
            quality: 90,
        }
    }
}

impl RasterConfig {
    /// The options this config sets, with a `RASTER_OPTION` warning for each value that does
    /// not read, which keeps its default.
    pub fn resolve(&self, warnings: &mut Vec<Diagnostic>) -> RasterOptions {
        let mut o = RasterOptions::default();
        let mut warn = |key: &str, value: &Value, expected: &str| {
            warnings.push(Diagnostic::warning(
                "RASTER_OPTION",
                format!(
                    "raster.{key} must be {expected}; got {}. The default is used.",
                    short(value)
                ),
                Range::default(),
            ));
        };
        match &self.scale {
            None | Some(Value::Null) => {}
            Some(v) => match v.as_f64() {
                Some(s) if s.is_finite() && s > 0.0 => o.scale = s,
                _ => warn("scale", v, "a number above 0"),
            },
        }
        match &self.width {
            None | Some(Value::Null) => {}
            Some(v) => match v.as_f64() {
                Some(w) if w >= 1.0 && w.fract() == 0.0 && w <= f64::from(MAX_SIDE) => {
                    o.width = Some(w as u32);
                }
                _ => warn("width", v, &format!("a whole number from 1 to {MAX_SIDE}")),
            },
        }
        match &self.background {
            None | Some(Value::Null) => {}
            Some(v) => match v.as_str().and_then(|s| parse_color(s.trim())) {
                Some(c) => o.background = c,
                None => warn("background", v, "a CSS colour"),
            },
        }
        match &self.quality {
            None | Some(Value::Null) => {}
            Some(v) => match v.as_f64() {
                Some(q) if (1.0..=100.0).contains(&q) && q.fract() == 0.0 => o.quality = q as u8,
                _ => warn("quality", v, "a whole number from 1 to 100"),
            },
        }
        o
    }
}

/// A value for a message, cut to 40 characters.
fn short(v: &Value) -> String {
    let s = v.to_string();
    match s.char_indices().nth(40) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s,
    }
}

/// An encoded image and its size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// The file's bytes.
    pub data: Vec<u8>,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

/// Draws `svg`, an SVG naiad rendered with
/// [`ThemeConfig::literal`](naiad_core::theme::ThemeConfig), as a `format` image. `fonts`
/// are more font files (TrueType, OpenType or collections) to draw text with, tried before
/// the embedded Liberation Sans. Warnings go to `warnings`: `RASTER_IMAGE_SKIPPED` for
/// `<image>` elements, `RASTER_HTML_SKIPPED` for `<foreignObject>` (HTML labels), and `RASTER_TOO_LARGE` when the image is scaled down to fit
/// [`MAX_SIDE`] and [`MAX_PIXELS`].
///
/// # Errors
///
/// [`Error::Internal`] when the SVG does not parse, its `viewBox` is too large to draw (an
/// infinite size, or one past 32-bit floats, as a diagram whose config overflows writes), or
/// the image cannot be encoded.
pub fn rasterize(
    svg: &str,
    format: ImageFormat,
    options: &RasterOptions,
    fonts: &[&[u8]],
    warnings: &mut Vec<Diagnostic>,
) -> Result<Image, Error> {
    let flat = flatten::flatten(svg);
    if let Some(v) = &flat.oversized {
        return Err(Error::Internal {
            message: format!("{OVERSIZED} (viewBox {v})"),
        });
    }
    if flat.images > 0 {
        warnings.push(Diagnostic::warning(
            "RASTER_IMAGE_SKIPPED",
            format!(
                "{} image{} not drawn: images are not fetched for PNG or JPEG output.",
                flat.images,
                if flat.images == 1 { " was" } else { "s were" }
            ),
            Range::default(),
        ));
    }
    if flat.foreign > 0 {
        warnings.push(Diagnostic::warning(
            "RASTER_HTML_SKIPPED",
            format!(
                "{} HTML label{} not drawn: PNG and JPEG output draws SVG only.",
                flat.foreign,
                if flat.foreign == 1 { " was" } else { "s were" }
            ),
            Range::default(),
        ));
    }

    let mut db = usvg::fontdb::Database::new();
    for font in fonts {
        db.load_font_data(font.to_vec());
    }
    for font in FONTS {
        // Static data is shared, not copied.
        db.load_font_source(usvg::fontdb::Source::Binary(Arc::new(font)));
    }
    db.set_serif_family(FALLBACK_FAMILY);
    db.set_sans_serif_family(FALLBACK_FAMILY);
    db.set_monospace_family(FALLBACK_FAMILY);
    db.set_cursive_family(FALLBACK_FAMILY);
    db.set_fantasy_family(FALLBACK_FAMILY);
    let opt = usvg::Options {
        font_family: FALLBACK_FAMILY.into(),
        fontdb: Arc::new(db),
        // No files and no network: nothing outside the SVG is read.
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_str(&flat.svg, &opt).map_err(|e| Error::Internal {
        message: format!("the SVG could not be read for rasterizing: {e}"),
    })?;

    let size = tree.size();
    let (w, h) = (f64::from(size.width()), f64::from(size.height()));
    let mut scale = match options.width {
        Some(px) => f64::from(px) / w,
        None => options.scale,
    };
    let fit = (f64::from(MAX_SIDE) / w)
        .min(f64::from(MAX_SIDE) / h)
        .min((MAX_PIXELS as f64 / (w * h)).sqrt());
    if scale > fit {
        warnings.push(Diagnostic::warning(
            "RASTER_TOO_LARGE",
            format!(
                "A {}×{} image is too large; it was scaled down to fit {MAX_SIDE} pixels a side \
                 and {MAX_PIXELS} pixels.",
                (w * scale).ceil(),
                (h * scale).ceil()
            ),
            Range::default(),
        ));
        scale = fit;
    }
    let mut width = ((w * scale).round() as u32).clamp(1, MAX_SIDE);
    let mut height = ((h * scale).round() as u32).clamp(1, MAX_SIDE);
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        // Rounding up both sides of a fitted image can pass the pixel limit.
        width = ((w * scale).floor() as u32).max(1);
        height = ((h * scale).floor() as u32).max(1);
    }
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or_else(|| Error::Internal {
        message: format!("a {width}×{height} image could not be allocated"),
    })?;

    let mut bg = options.background;
    if format == ImageFormat::Jpeg {
        // JPEG has no alpha: a see-through background is drawn over white.
        bg = naiad_core::theme::color::composite(bg, [255.0, 255.0, 255.0, 1.0]);
    }
    pixmap.fill(tiny_skia::Color::from_rgba8(
        channel(bg[0]),
        channel(bg[1]),
        channel(bg[2]),
        channel(bg[3] * 255.0),
    ));
    let transform = tiny_skia::Transform::from_scale(
        (f64::from(width) / w) as f32,
        (f64::from(height) / h) as f32,
    );
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let data = match format {
        ImageFormat::Png => pixmap.encode_png().map_err(|e| Error::Internal {
            message: format!("the PNG could not be encoded: {e}"),
        })?,
        ImageFormat::Jpeg => jpeg(&pixmap, options.quality)?,
    };
    Ok(Image {
        data,
        width,
        height,
    })
}

/// A colour channel as a byte.
fn channel(v: f64) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// The pixmap, opaque, as a JPEG.
fn jpeg(pixmap: &tiny_skia::Pixmap, quality: u8) -> Result<Vec<u8>, Error> {
    // The background is opaque, so premultiplied and straight colours agree.
    let mut out = Vec::new();
    let encoder = jpeg_encoder::Encoder::new(&mut out, quality);
    let size = |v: u32| {
        u16::try_from(v).map_err(|_| Error::Internal {
            message: format!("a JPEG cannot be {v} pixels wide or high"),
        })
    };
    encoder
        .encode(
            pixmap.data(),
            size(pixmap.width())?,
            size(pixmap.height())?,
            jpeg_encoder::ColorType::Rgba,
        )
        .map_err(|e| Error::Internal {
            message: format!("the JPEG could not be encoded: {e}"),
        })?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(json: &str) -> (RasterOptions, Vec<String>) {
        let config: RasterConfig = serde_json::from_str(json).unwrap();
        let mut warnings = Vec::new();
        let o = config.resolve(&mut warnings);
        (o, warnings.into_iter().map(|d| d.message).collect())
    }

    #[test]
    fn resolves_options_leniently() {
        assert_eq!(resolve("{}"), (RasterOptions::default(), vec![]));
        let (o, w) =
            resolve(r#"{"scale":2.5,"width":640,"background":"rgb(0 0 0 / 0.5)","quality":75}"#);
        assert!(w.is_empty());
        assert_eq!(o.scale, 2.5);
        assert_eq!(o.width, Some(640));
        assert_eq!(o.background, [0.0, 0.0, 0.0, 0.5]);
        assert_eq!(o.quality, 75);
        let (o, w) = resolve(r#"{"scale":0,"width":99999,"background":3,"quality":101}"#);
        assert_eq!(o, RasterOptions::default());
        assert_eq!(
            w[0],
            "raster.scale must be a number above 0; got 0. The default is used."
        );
        assert_eq!(w.len(), 4);
        let (_, w) = resolve(&format!(r#"{{"background":"{}"}}"#, "x".repeat(100)));
        assert!(w[0].contains('…'));
    }

    #[test]
    fn draws_a_document() {
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 4 2\" width=\"100%\" \
                   style=\"--_c:#ff0000\"><rect width=\"2\" height=\"2\" fill=\"var(--_c)\"/></svg>";
        let mut warnings = Vec::new();
        let options = RasterOptions {
            scale: 2.0,
            ..RasterOptions::default()
        };
        let png = rasterize(svg, ImageFormat::Png, &options, &[], &mut warnings).unwrap();
        assert_eq!((png.width, png.height), (8, 4));
        let pixmap = tiny_skia::Pixmap::decode_png(&png.data).unwrap();
        let px = |x, y| {
            let c = pixmap.pixel(x, y).unwrap();
            [c.red(), c.green(), c.blue(), c.alpha()]
        };
        assert_eq!(px(1, 1), [255, 0, 0, 255]);
        assert_eq!(px(6, 1), [255, 255, 255, 255]);
        let jpeg = rasterize(svg, ImageFormat::Jpeg, &options, &[], &mut warnings).unwrap();
        assert!(jpeg.data.starts_with(&[0xff, 0xd8, 0xff]));
        assert!(warnings.is_empty());
        assert!(matches!(
            rasterize("<svg", ImageFormat::Png, &options, &[], &mut warnings),
            Err(Error::Internal { .. })
        ));
    }
}
