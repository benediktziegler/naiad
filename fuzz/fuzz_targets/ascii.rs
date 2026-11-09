//! Text output (`render_ascii_with_warnings`), as the bindings call it, with options read from
//! JSON. Input: `<options JSON>\0<source>`, or a source alone (see `options_and_source`).
#![no_main]

use naiad::OffsetUnit;
use naiad_fuzz::{check_text, libfuzzer_sys::fuzz_target, options_and_source};

fuzz_target!(|data: &[u8]| {
    let (options, src) = options_and_source(data);
    let result = naiad::render_ascii_with_warnings(&src, &options);
    check_text(&src, &result);
    for unit in [OffsetUnit::Utf16, OffsetUnit::Char] {
        let mut converted = result.clone();
        naiad::convert_result_ranges(&src, &mut converted, unit);
    }
});
