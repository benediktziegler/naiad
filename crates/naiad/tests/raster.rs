//! PNG and JPEG output (`render_image`), naiad's own: Mermaid draws SVG only, so there are no
//! upstream goldens. Every corpus and configured case must draw as an image exactly when it
//! renders as SVG, at the SVG's size; the `raster` options, the literal theme and the limits
//! are checked on the pixels.

#![cfg(all(feature = "raster", feature = "flowchart", feature = "pie"))]

use std::fs;
use std::path::{Path, PathBuf};

use naiad::{ImageFormat, Options};
use tiny_skia::Pixmap;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance")
}

const FLOWCHART: &str = "flowchart LR\n  A[Start] --> B{Ok?}\n  B -->|yes| C[Done]";

fn options(json: &str) -> Options {
    let o = Options::from_json(json).unwrap();
    assert!(o.unknown_keys().is_empty(), "{:?}", o.unknown_keys());
    o
}

fn png(src: &str, o: &Options) -> (Pixmap, Vec<naiad::Diagnostic>) {
    let r = naiad::render_image_with_warnings(src, o, ImageFormat::Png).unwrap();
    let pixmap = Pixmap::decode_png(&r.data).unwrap();
    assert_eq!((pixmap.width(), pixmap.height()), (r.width, r.height));
    (pixmap, r.warnings)
}

/// The `viewBox` size of an SVG.
fn view_box(svg: &str) -> (f64, f64) {
    let at = svg.find("viewBox=\"").unwrap() + 9;
    let nums: Vec<f64> = svg[at..svg[at..].find('"').unwrap() + at]
        .split(' ')
        .map(|n| n.parse().unwrap())
        .collect();
    (nums[2], nums[3])
}

fn pixel(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
    let c = p.pixel(x, y).unwrap().demultiply();
    [c.red(), c.green(), c.blue(), c.alpha()]
}

#[test]
fn every_case_draws_as_the_svg_does() {
    let mut checked = 0;
    let mut failures = Vec::new();
    for dir in ["corpus", "configured"] {
        let mut cases: Vec<_> = fs::read_dir(root().join(dir))
            .unwrap()
            .flat_map(|d| fs::read_dir(d.unwrap().path()).unwrap())
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "mmd"))
            .collect();
        cases.sort();
        for case in cases {
            let src = fs::read_to_string(&case).unwrap();
            let json = case.with_extension("json");
            let o = if json.exists() {
                // Options upstream rejects (a negative limit) do not read here either.
                match Options::from_json(&fs::read_to_string(json).unwrap()) {
                    Ok(o) => o,
                    Err(_) => continue,
                }
            } else {
                Options::default()
            };
            let label = case.display().to_string();
            match (
                naiad::render(&src, &o),
                naiad::render_image_with_warnings(&src, &o, ImageFormat::Png),
            ) {
                (Ok(svg), Ok(image)) => {
                    let (w, h) = view_box(&svg);
                    let side = f64::from(naiad::MAX_SIDE);
                    let large = w > side || h > side || w * h > naiad::MAX_PIXELS as f64;
                    if large {
                        // Scaled down to fit, with a warning.
                        let fits = image.width <= naiad::MAX_SIDE
                            && image.height <= naiad::MAX_SIDE
                            && image.warnings.iter().any(|d| d.code == "RASTER_TOO_LARGE");
                        if !fits {
                            failures.push(format!("{label}: not scaled down"));
                        }
                    } else if (image.width, image.height) != (w.round() as u32, h.round() as u32) {
                        failures.push(format!(
                            "{label}: {}×{} for a {w}×{h} viewBox",
                            image.width, image.height
                        ));
                    }
                    if !image.data.starts_with(b"\x89PNG\r\n\x1a\n") {
                        failures.push(format!("{label}: not a PNG"));
                    }
                    let unexpected: Vec<_> = image
                        .warnings
                        .iter()
                        .filter(|d| {
                            d.code.starts_with("RASTER_")
                                && d.code != "RASTER_IMAGE_SKIPPED"
                                && d.code != "RASTER_HTML_SKIPPED"
                                && !(large && d.code == "RASTER_TOO_LARGE")
                        })
                        .collect();
                    if !unexpected.is_empty() {
                        failures.push(format!("{label}: {unexpected:?}"));
                    }
                    checked += 1;
                }
                (Err(a), Err(b)) if a == b => {}
                // The image's SVG declares its colours literally, so its length differs.
                (
                    Err(naiad::Error::Parse { diagnostics: a }),
                    Err(naiad::Error::Parse { diagnostics: b }),
                ) if a.len() == 1
                    && b.len() == 1
                    && a[0].code == "OUTPUT_LIMIT"
                    && b[0].code == a[0].code => {}
                // A config that overflows can write an infinite or huge viewBox, as upstream
                // does; the image refuses it.
                (Ok(svg), Err(naiad::Error::Internal { message }))
                    if message.starts_with("the SVG's viewBox is too large to draw") =>
                {
                    let (w, h) = view_box(&svg);
                    if w <= f64::from(f32::MAX) && h <= f64::from(f32::MAX) {
                        failures.push(format!("{label}: {message}"));
                    }
                }
                (a, b) => failures.push(format!(
                    "{label}: SVG {:?}, image {:?}",
                    a.map(|_| ()),
                    b.map(|_| ())
                )),
            }
        }
    }
    assert!(checked > 300, "only {checked} cases drew");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn scale_and_width_size_the_image() {
    let svg = naiad::render(FLOWCHART, &Options::default()).unwrap();
    let (w, h) = view_box(&svg);
    let (p, _) = png(FLOWCHART, &options(r#"{"raster":{"scale":2}}"#));
    assert_eq!(
        (p.width(), p.height()),
        ((w * 2.0).round() as u32, (h * 2.0).round() as u32)
    );
    let (p, _) = png(FLOWCHART, &options(r#"{"raster":{"width":300,"scale":5}}"#));
    assert_eq!(
        (p.width(), p.height()),
        (300, (h * 300.0 / w).round() as u32)
    );
}

#[test]
fn backgrounds() {
    let (p, _) = png(FLOWCHART, &Options::default());
    assert_eq!(pixel(&p, 0, 0), [255, 255, 255, 255]);
    let (p, _) = png(
        FLOWCHART,
        &options(r#"{"raster":{"background":"transparent"}}"#),
    );
    assert_eq!(pixel(&p, 0, 0)[3], 0);
    let (p, _) = png(
        FLOWCHART,
        &options(r##"{"raster":{"background":"#102030"}}"##),
    );
    assert_eq!(pixel(&p, 0, 0), [0x10, 0x20, 0x30, 255]);
}

#[test]
fn draws_theme_colours() {
    // The node's fill is `var(--_mb)`: the theme variable reaches the pixels.
    let src = "flowchart LR\n  A[Some long label]";
    let (p, _) = png(
        src,
        &options(r##"{"themeVariables":{"mainBkg":"#ff0000"},"raster":{"scale":2}}"##),
    );
    let (cx, cy) = (p.width() / 2, p.height() / 2 - 12);
    assert_eq!(pixel(&p, cx - 50, cy), [255, 0, 0, 255]);
    // `auto` draws the light colours: the default theme's pale indigo node (`#f0f1fe`).
    let (p, _) = png(
        src,
        &options(r#"{"theme":"auto","raster":{"background":"transparent"}}"#),
    );
    assert_eq!(
        pixel(&p, p.width() / 2 - 40, p.height() / 2 - 6),
        [0xf0, 0xf1, 0xfe, 255]
    );
    // A dark theme's node is dark.
    let (p, _) = png(src, &options(r#"{"theme":"dark"}"#));
    let [r, g, b, _] = pixel(&p, p.width() / 2 - 40, p.height() / 2 - 6);
    assert!(
        u32::from(r) + u32::from(g) + u32::from(b) < 300,
        "{r} {g} {b}"
    );
}

#[test]
fn jpeg() {
    let o = options(r#"{"raster":{"quality":50,"background":"transparent"}}"#);
    let r = naiad::render_image_with_warnings(FLOWCHART, &o, ImageFormat::Jpeg).unwrap();
    assert!(r.data.starts_with(b"\xff\xd8\xff"));
    assert!(r.data.ends_with(b"\xff\xd9"));
    let low = r.data.len();
    let o = options(r#"{"raster":{"quality":100}}"#);
    let high = naiad::render_image(FLOWCHART, &o, ImageFormat::Jpeg).unwrap();
    assert!(high.len() > low);
}

#[test]
fn options_that_do_not_read_warn() {
    let o = options(r#"{"raster":{"scale":-1,"width":2.5,"background":"nope","quality":0}}"#);
    let (p, warnings) = png(FLOWCHART, &o);
    let codes: Vec<_> = warnings.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(codes, ["RASTER_OPTION"; 4]);
    assert_eq!(pixel(&p, 0, 0), [255, 255, 255, 255]);
    // `null` is the default, silently.
    let o = options(r#"{"raster":{"scale":null,"background":null}}"#);
    assert!(png(FLOWCHART, &o).1.is_empty());
}

#[test]
fn large_images_are_scaled_down() {
    let o = options(r#"{"raster":{"scale":1000}}"#);
    let (p, warnings) = png(FLOWCHART, &o);
    assert_eq!(warnings[0].code, "RASTER_TOO_LARGE");
    assert!(p.width() <= naiad::MAX_SIDE && p.height() <= naiad::MAX_SIDE);
    assert!(u64::from(p.width()) * u64::from(p.height()) <= naiad::MAX_PIXELS);
}

#[test]
fn images_are_not_fetched() {
    let src = "flowchart LR\n  A@{ img: \"https://example.com/x.png\", label: \"x\" }";
    let r = naiad::render_image_with_warnings(src, &Options::default(), ImageFormat::Png).unwrap();
    assert!(r.warnings.iter().any(|d| d.code == "RASTER_IMAGE_SKIPPED"));
}

#[test]
fn errors_are_the_svg_errors() {
    assert_eq!(
        naiad::render_image("nonsense", &Options::default(), ImageFormat::Png),
        Err(naiad::Error::UnknownDiagram)
    );
    assert!(matches!(
        naiad::render_image(
            "flowchart LR\n  A -->",
            &Options::default(),
            ImageFormat::Jpeg
        ),
        Err(naiad::Error::Parse { .. })
    ));
}

#[test]
fn fonts_can_be_added() {
    // A font that is not there falls back to Liberation Sans; adding fonts changes nothing
    // for families they do not have.
    let o = options(r#"{"fontFamily":"Nonexistent"}"#);
    let plain = naiad::render_image(FLOWCHART, &o, ImageFormat::Png).unwrap();
    let r =
        naiad::render_image_with_fonts(FLOWCHART, &o, ImageFormat::Png, &[b"not a font"]).unwrap();
    assert_eq!(r.data, plain);
}

#[test]
fn formats_have_names() {
    assert_eq!(ImageFormat::from_name("JPG"), Some(ImageFormat::Jpeg));
    assert_eq!(ImageFormat::from_name("png"), Some(ImageFormat::Png));
    assert_eq!(ImageFormat::from_name("gif"), None);
    assert_eq!(ImageFormat::Jpeg.mime_type(), "image/jpeg");
}
