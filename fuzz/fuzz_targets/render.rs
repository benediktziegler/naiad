//! The whole pipeline, as the bindings call it: options from JSON, detection, rendering with
//! warnings, and the conversion of ranges to UTF-16 and code point offsets.
//! Input: `<options JSON>\0<source>`, or a source alone (see `options_and_source`).
#![no_main]

use naiad::OffsetUnit;
use naiad_fuzz::{check, libfuzzer_sys::fuzz_target, options_and_source};

fuzz_target!(|data: &[u8]| {
    let (options, src) = options_and_source(data);
    let _ = naiad::detect(&src);
    let result = naiad::render_with_warnings(&src, &options);
    check(&src, &result);
    for unit in [OffsetUnit::Utf16, OffsetUnit::Char] {
        let mut converted = result.clone();
        naiad::convert_result_ranges(&src, &mut converted, unit);
    }
});
