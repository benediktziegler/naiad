//! Image output (`render_image_with_warnings`), as the bindings call it, with options read from
//! JSON: the SVG drawn with the literal theme, `var()` substitution, resvg and the PNG and
//! JPEG encoders. Input: `<options JSON>\0<source>`, or a source alone (see
//! `options_and_source`). The scale is pinned low so that one input stays fast; the size
//! limits have their own tests.
#![no_main]

use naiad::{ImageFormat, OffsetUnit};
use naiad_fuzz::{check_image, libfuzzer_sys::fuzz_target, options_and_source};

fuzz_target!(|data: &[u8]| {
    let (mut options, src) = options_and_source(data);
    options.raster.scale = Some(0.25.into());
    options.raster.width = None;
    let format = if data.len().is_multiple_of(2) {
        ImageFormat::Png
    } else {
        ImageFormat::Jpeg
    };
    let result = naiad::render_image_with_warnings(&src, &options, format);
    check_image(&src, format, &result);
    let mut converted = result.clone();
    naiad::convert_result_ranges(&src, &mut converted, OffsetUnit::Utf16);
});
