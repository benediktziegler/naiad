//! Tests the C ABI through its extern functions, including the conformance corpus.

use std::ffi::{CStr, CString, c_char};
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;

use naiad_ffi::{
    NAIAD_INVALID_ARGUMENT, NAIAD_OK, NAIAD_RENDER_ERROR, naiad_bytes_free, naiad_detect,
    naiad_render, naiad_render_ascii, naiad_render_flat_svg, naiad_render_image,
    naiad_render_image_with_fonts, naiad_render_with_warnings, naiad_string_free,
    naiad_upstream_mermaid_version, naiad_version,
};

const PETS: &str = "pie title Pets\n  \"Dogs\" : 386\n  \"Cats\" : 85\n  \"Rats\" : 15";
// The render id shows up in the ids of the accessibility elements.
const ACCESSIBLE: &str = "pie\n  accTitle: Pets\n  \"Dogs\" : 386\n  \"Cats\" : 85";

fn conformance() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance")
}

/// Calls `naiad_render` and returns its code and the out string.
fn render(source: &str, options: Option<&str>) -> (i32, String) {
    let source = CString::new(source).unwrap();
    let options = options.map(|o| CString::new(o).unwrap());
    let mut out: *mut c_char = ptr::null_mut();
    // SAFETY: valid C strings and a valid out pointer.
    let code = unsafe {
        naiad_render(
            source.as_ptr(),
            options.as_ref().map_or(ptr::null(), |o| o.as_ptr()),
            &mut out,
        )
    };
    assert!(!out.is_null());
    // SAFETY: `out` is a string from naiad_render, freed right after.
    let text = unsafe { CStr::from_ptr(out) }.to_str().unwrap().to_owned();
    // SAFETY: as above.
    unsafe { naiad_string_free(out) };
    (code, text)
}

/// Calls `naiad_render_ascii` and returns its code, the out string and the warnings.
fn render_ascii(source: &str, options: Option<&str>) -> (i32, String, Option<String>) {
    let source = CString::new(source).unwrap();
    let options = options.map(|o| CString::new(o).unwrap());
    let mut out: *mut c_char = ptr::null_mut();
    let mut warnings: *mut c_char = ptr::null_mut();
    // SAFETY: valid C strings and valid out pointers.
    let code = unsafe {
        naiad_render_ascii(
            source.as_ptr(),
            options.as_ref().map_or(ptr::null(), |o| o.as_ptr()),
            &mut out,
            &mut warnings,
        )
    };
    let take = |p: *mut c_char| {
        (!p.is_null()).then(|| {
            // SAFETY: a string from naiad_render_ascii, freed right after.
            let s = unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_owned();
            // SAFETY: as above.
            unsafe { naiad_string_free(p) };
            s
        })
    };
    (code, take(out).unwrap(), take(warnings))
}

#[test]
fn renders_flat_svg() {
    let source = CString::new(PETS).unwrap();
    let options = CString::new(r#"{"theme":"dark","nope":1}"#).unwrap();
    let mut out: *mut c_char = ptr::null_mut();
    let mut warnings: *mut c_char = ptr::null_mut();
    // SAFETY: valid C strings and valid out pointers.
    let code = unsafe {
        naiad_render_flat_svg(source.as_ptr(), options.as_ptr(), &mut out, &mut warnings)
    };
    assert_eq!(code, NAIAD_OK);
    let svg = take(out).unwrap();
    assert!(svg.starts_with("<svg") && !svg.contains("var("), "{svg}");
    assert!(take(warnings).unwrap().contains("OPTION_UNKNOWN"));
    // Warnings are optional.
    // SAFETY: valid C strings and a valid out pointer.
    let code =
        unsafe { naiad_render_flat_svg(source.as_ptr(), ptr::null(), &mut out, ptr::null_mut()) };
    assert_eq!(code, NAIAD_OK);
    assert!(!take(out).unwrap().contains("var("));
}

#[test]
fn renders_text() {
    let (code, text, warnings) = render_ascii(
        "flowchart LR\n  A --> B",
        Some(r#"{"ascii":{"charset":"ascii","maxWidth":3}}"#),
    );
    assert_eq!(code, NAIAD_OK);
    assert_eq!(
        text,
        "+---+\n| A |\n+-+-+\n  |\n  |\n  v\n+---+\n| B |\n+---+"
    );
    assert!(warnings.unwrap().contains("ASCII_TOO_WIDE"));
    let (code, error, warnings) = render_ascii(PETS, None);
    assert_eq!(code, NAIAD_RENDER_ERROR);
    assert!(error.contains(r#""kind":"unsupported_format""#), "{error}");
    assert!(warnings.is_none());
}

fn detect(source: &str) -> Option<String> {
    let source = CString::new(source).unwrap();
    // SAFETY: a valid C string.
    let p = unsafe { naiad_detect(source.as_ptr()) };
    // SAFETY: a static string or null.
    (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_owned())
}

#[test]
fn renders_svg() {
    let (code, svg) = render(PETS, None);
    assert_eq!(code, NAIAD_OK);
    assert!(svg.starts_with("<svg"));
    assert!(render(ACCESSIBLE, None).1.contains(r#"id="naiad-title""#));
}

#[test]
fn applies_options() {
    let (code, svg) = render(ACCESSIBLE, Some(r#"{"id":"chart"}"#));
    assert_eq!(code, NAIAD_OK);
    assert!(svg.contains(r#"id="chart-title""#));
    let bottom = render(PETS, Some(r#"{"pie":{"legendPosition":"bottom"}}"#)).1;
    assert_ne!(bottom, render(PETS, None).1);
    let dark = render(
        PETS,
        Some(r##"{"theme":"dark","themeVariables":{"pie1":"#123456"}}"##),
    )
    .1;
    assert!(dark.contains("--mermaid-pie1,#123456"));
}

#[test]
fn render_errors_are_json() {
    let (code, json) = render("pie\n\"a\" : -1", None);
    assert_eq!(code, NAIAD_RENDER_ERROR);
    let error: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(error["kind"], "parse");
    assert_eq!(error["diagnostics"][0]["code"], "PIE_NEGATIVE_VALUE");
    // Every type has a renderer; a build without the flowchart feature (which swimlane
    // diagrams draw with) reports them as unsupported. Workspace feature unification can turn
    // `naiad/flowchart` on when this crate's feature is off, so either answer is read.
    let (code, json) = render("swimlane-beta\n  a", None);
    if code != NAIAD_OK {
        assert_eq!(code, NAIAD_RENDER_ERROR);
        assert_eq!(
            json,
            r#"{"kind":"unsupported_diagram","diagram":"swimlane"}"#
        );
    }
}

#[test]
fn unrenderable_options_are_render_errors() {
    let (code, json) = render(PETS, Some(r#"{"pie":{"textPosition":1e308}}"#));
    assert_eq!(code, NAIAD_RENDER_ERROR);
    let error: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(error["kind"], "internal");
}

#[test]
fn render_with_warnings() {
    let source =
        CString::new("flowchart TD\n  A --> B\n  click A \"javascript:alert(1)\"").unwrap();
    let options = CString::new(r#"{"flowchrt":{}}"#).unwrap();
    let mut out: *mut c_char = ptr::null_mut();
    let mut warnings: *mut c_char = ptr::null_mut();
    // SAFETY: valid C strings and out pointers.
    let code = unsafe {
        naiad_render_with_warnings(source.as_ptr(), options.as_ptr(), &mut out, &mut warnings)
    };
    assert_eq!(code, NAIAD_OK);
    // SAFETY: strings from naiad_render_with_warnings, freed right after.
    let json = unsafe { CStr::from_ptr(warnings) }
        .to_str()
        .unwrap()
        .to_owned();
    // SAFETY: as above.
    unsafe {
        naiad_string_free(out);
        naiad_string_free(warnings);
    }
    let warnings: serde_json::Value = serde_json::from_str(&json).unwrap();
    let codes: Vec<&str> = warnings
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["OPTION_UNKNOWN", "URL_REFUSED"]);

    // No warnings on errors.
    let bad = CString::new("nope").unwrap();
    let mut warnings: *mut c_char = ptr::NonNull::dangling().as_ptr();
    // SAFETY: as above.
    let code =
        unsafe { naiad_render_with_warnings(bad.as_ptr(), ptr::null(), &mut out, &mut warnings) };
    assert_eq!(code, NAIAD_RENDER_ERROR);
    assert!(warnings.is_null());
    // SAFETY: as above.
    unsafe { naiad_string_free(out) };
}

#[test]
fn limits_are_options() {
    let (code, json) = render(PETS, Some(r#"{"maxTextSize":10}"#));
    assert_eq!(code, NAIAD_RENDER_ERROR);
    assert!(json.contains(r#""code":"SOURCE_LIMIT""#), "{json}");
    let big = format!("{PETS}\n%% {}\n", "x".repeat(50_000));
    assert_eq!(render(&big, None).0, NAIAD_RENDER_ERROR);
    let (code, _) = render(&big, Some(r#"{"limits":{"maxSourceLength":null}}"#));
    assert_eq!(code, NAIAD_OK);
}

#[test]
fn security_options_apply() {
    let src = "flowchart LR\n  A --> B\n  click A \"ftp://example.com/a\"";
    let (code, svg) = render(src, None);
    assert_eq!(code, NAIAD_OK);
    assert!(!svg.contains("ftp://"));
    let (code, svg) = render(src, Some(r#"{"linkSchemes":["ftp"]}"#));
    assert_eq!(code, NAIAD_OK);
    assert!(svg.contains("ftp://example.com/a"));
}

#[test]
fn icon_packs_apply() {
    let src = "flowchart LR\n  a[\"fa:fa-my_car Car\"]";
    let packs = r#"{"iconPacks":[{"name":"fa","icons":{"icons":{"my_car":{"body":"<path d=\"M0 0h16v16H0z\"/>"}}}}]}"#;
    let (code, svg) = render(src, None);
    assert_eq!(code, NAIAD_OK);
    assert!(!svg.contains("M0 0h16v16H0z"));
    let (code, svg) = render(src, Some(packs));
    assert_eq!(code, NAIAD_OK);
    assert!(svg.contains("M0 0h16v16H0z"));
    let (code, json) = render(src, Some(r#"{"iconPacks":[{"name":"fa"}]}"#));
    assert_eq!(code, NAIAD_INVALID_ARGUMENT);
    assert!(json.contains(r#""kind":"invalid_options""#));
}

#[test]
fn invalid_arguments() {
    let (code, json) = render(PETS, Some(r#"{"pie":"top"}"#));
    assert_eq!(code, NAIAD_INVALID_ARGUMENT);
    assert!(json.contains(r#""kind":"invalid_options""#));
    assert_eq!(render(PETS, Some("not json")).0, NAIAD_INVALID_ARGUMENT);
    // A negative limit does not read, as upstream throws.
    let (code, json) = render(PETS, Some(r#"{"limits":{"maxEdges":-1}}"#));
    assert_eq!(code, NAIAD_INVALID_ARGUMENT);
    assert!(json.contains(r#""kind":"invalid_options""#));

    let mut out: *mut c_char = ptr::null_mut();
    // SAFETY: null source is allowed and reported.
    let code = unsafe { naiad_render(ptr::null(), ptr::null(), &mut out) };
    assert_eq!(code, NAIAD_INVALID_ARGUMENT);
    // SAFETY: `out` came from naiad_render.
    unsafe { naiad_string_free(out) };

    let bad = [0xffu8, 0];
    // SAFETY: a NUL-terminated byte string; a null out pointer is allowed.
    let code = unsafe { naiad_render(bad.as_ptr().cast(), ptr::null(), ptr::null_mut()) };
    assert_eq!(code, NAIAD_INVALID_ARGUMENT);
    // SAFETY: null is ignored.
    unsafe { naiad_string_free(ptr::null_mut()) };
}

#[test]
fn detects_types() {
    assert_eq!(detect(PETS).as_deref(), Some("pie"));
    assert_eq!(detect("graph TD\n A-->B").as_deref(), Some("flowchart"));
    assert_eq!(detect("nope"), None);
    assert_eq!(detect("gantt\n title x").as_deref(), Some("gantt"));
    let pie = CString::new(PETS).unwrap();
    // SAFETY: NUL-terminated strings; the ids are static, so both calls return one pointer.
    assert_eq!(unsafe { naiad_detect(pie.as_ptr()) }, unsafe {
        naiad_detect(pie.as_ptr())
    });
    // SAFETY: null is allowed.
    assert!(unsafe { naiad_detect(ptr::null()) }.is_null());
}

#[test]
fn versions() {
    let pinned = fs::read_to_string(conformance().join("UPSTREAM_VERSION")).unwrap();
    // SAFETY: static strings.
    let upstream = unsafe { CStr::from_ptr(naiad_upstream_mermaid_version()) };
    assert_eq!(upstream.to_str().unwrap(), pinned.trim());
    // SAFETY: static strings.
    let version = unsafe { CStr::from_ptr(naiad_version()) };
    assert_eq!(version.to_str().unwrap(), env!("CARGO_PKG_VERSION"));
}

#[test]
fn conformance_corpus() {
    let root = conformance();
    let mut checked = 0;
    let mut dirs: Vec<_> = fs::read_dir(root.join("corpus"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    dirs.sort();
    for dir in dirs {
        let diagram = dir.file_name().unwrap().to_str().unwrap().to_owned();
        let mut cases: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "mmd"))
            .collect();
        cases.sort();
        for case in cases {
            let name = case.file_stem().unwrap().to_str().unwrap();
            let golden = root.join("golden").join(&diagram).join(name);
            let (code, out) = render(&fs::read_to_string(&case).unwrap(), None);
            let svg = golden.with_extension("svg");
            if svg.exists() {
                let expected = fs::read_to_string(&svg).unwrap();
                assert_eq!(code, NAIAD_OK, "{diagram}/{name}: {out}");
                assert_eq!(out, expected.trim_end_matches('\n'), "{diagram}/{name}");
            } else {
                assert!(
                    golden.with_extension("error.json").exists(),
                    "{diagram}/{name}"
                );
                assert_eq!(code, NAIAD_RENDER_ERROR, "{diagram}/{name}");
            }
            let txt = golden.with_extension("txt");
            if txt.exists() {
                let expected = fs::read_to_string(&txt).unwrap();
                let (code, text, _) = render_ascii(&fs::read_to_string(&case).unwrap(), None);
                assert_eq!(code, NAIAD_OK, "{diagram}/{name}: {text}");
                assert_eq!(text, expected.strip_suffix('\n').unwrap_or(&expected));
            }
            checked += 1;
        }
    }
    assert!(checked > 0);
}

/// What `naiad_render_image` returned: the code, the image, its size, the error and warnings.
struct Image {
    code: i32,
    data: Vec<u8>,
    size: (u32, u32),
    error: Option<String>,
    warnings: Option<String>,
}

fn take(s: *mut c_char) -> Option<String> {
    if s.is_null() {
        return None;
    }
    // SAFETY: a string from naiad, freed right after.
    let text = unsafe { CStr::from_ptr(s) }.to_str().unwrap().to_owned();
    // SAFETY: as above.
    unsafe { naiad_string_free(s) };
    Some(text)
}

fn render_image(source: &str, format: &str, options: Option<&str>) -> Image {
    let source = CString::new(source).unwrap();
    let format = CString::new(format).unwrap();
    let options = options.map(|o| CString::new(o).unwrap());
    let mut data: *mut u8 = ptr::null_mut();
    let (mut len, mut width, mut height) = (0usize, 0u32, 0u32);
    let mut error: *mut c_char = ptr::null_mut();
    let mut warnings: *mut c_char = ptr::null_mut();
    // SAFETY: valid C strings and valid out pointers.
    let code = unsafe {
        naiad_render_image(
            source.as_ptr(),
            format.as_ptr(),
            options.as_ref().map_or(ptr::null(), |o| o.as_ptr()),
            &mut data,
            &mut len,
            &mut width,
            &mut height,
            &mut error,
            &mut warnings,
        )
    };
    let bytes = if data.is_null() {
        assert_eq!(len, 0);
        Vec::new()
    } else {
        // SAFETY: `data` and `len` are an image from naiad, freed right after.
        let v = unsafe { std::slice::from_raw_parts(data, len) }.to_vec();
        // SAFETY: as above.
        unsafe { naiad_bytes_free(data, len) };
        v
    };
    Image {
        code,
        data: bytes,
        size: (width, height),
        error: take(error),
        warnings: take(warnings),
    }
}

#[test]
fn renders_images() {
    let png = render_image(PETS, "png", Some(r#"{"raster":{"width":120}}"#));
    assert_eq!(png.code, NAIAD_OK);
    assert!(png.data.starts_with(b"\x89PNG"));
    assert_eq!(png.size.0, 120);
    assert_eq!(png.error, None);
    assert_eq!(png.warnings.as_deref(), Some("[]"));
    let jpeg = render_image(PETS, "JPG", Some(r#"{"raster":{"quality":0}}"#));
    assert_eq!(jpeg.code, NAIAD_OK);
    assert!(jpeg.data.starts_with(b"\xff\xd8\xff"));
    assert!(jpeg.warnings.unwrap().contains("RASTER_OPTION"));
}

#[test]
fn image_errors() {
    let bad = render_image(PETS, "gif", None);
    assert_eq!(bad.code, NAIAD_INVALID_ARGUMENT);
    assert!(bad.data.is_empty());
    assert!(bad.error.unwrap().contains("invalid_argument"));
    let parse = render_image("nope", "png", None);
    assert_eq!(parse.code, NAIAD_RENDER_ERROR);
    assert_eq!(
        parse.error.as_deref(),
        Some(r#"{"kind":"unknown_diagram"}"#)
    );
    assert_eq!(parse.warnings, None);
    let options = render_image(PETS, "png", Some(r#"{"pie": "top"}"#));
    assert_eq!(options.code, NAIAD_INVALID_ARGUMENT);
    // Null out pointers are allowed: the image is freed.
    let source = CString::new(PETS).unwrap();
    let format = CString::new("png").unwrap();
    // SAFETY: valid C strings; every out pointer is null.
    let code = unsafe {
        naiad_render_image(
            source.as_ptr(),
            format.as_ptr(),
            ptr::null(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    assert_eq!(code, NAIAD_OK);
    // SAFETY: null is ignored.
    unsafe { naiad_bytes_free(ptr::null_mut(), 0) };
}

#[test]
fn image_errors_clear_every_out_pointer() {
    let source = CString::new(PETS).unwrap();
    let format = CString::new("gif").unwrap();
    // Out values left over from earlier calls, which naiad must overwrite.
    let mut stale = [0u8; 2];
    let mut data: *mut u8 = stale.as_mut_ptr();
    let (mut len, mut width, mut height) = (7usize, 7u32, 7u32);
    let mut error: *mut c_char = ptr::null_mut();
    let mut warnings: *mut c_char = stale.as_mut_ptr().cast();
    // SAFETY: valid C strings and valid out pointers.
    let code = unsafe {
        naiad_render_image(
            source.as_ptr(),
            format.as_ptr(),
            ptr::null(),
            &mut data,
            &mut len,
            &mut width,
            &mut height,
            &mut error,
            &mut warnings,
        )
    };
    assert_eq!(code, NAIAD_INVALID_ARGUMENT);
    assert!(data.is_null());
    assert!(warnings.is_null());
    assert_eq!((len, width, height), (0, 0, 0));
    assert!(take(error).unwrap().contains("invalid_argument"));
}

#[test]
fn renders_images_with_fonts() {
    let source = CString::new(PETS).unwrap();
    let format = CString::new("png").unwrap();
    // Bytes that are not a font are ignored, and a null entry is skipped.
    let junk = b"not a font".as_slice();
    let fonts = [junk.as_ptr(), ptr::null()];
    let lens = [junk.len(), 5];
    let mut data: *mut u8 = ptr::null_mut();
    let mut len = 0usize;
    // SAFETY: valid C strings, two fonts with their lengths, valid out pointers.
    let code = unsafe {
        naiad_render_image_with_fonts(
            source.as_ptr(),
            format.as_ptr(),
            ptr::null(),
            fonts.as_ptr(),
            lens.as_ptr(),
            fonts.len(),
            &mut data,
            &mut len,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    assert_eq!(code, NAIAD_OK);
    // SAFETY: an image from naiad, freed right after.
    assert!(unsafe { std::slice::from_raw_parts(data, len) }.starts_with(b"\x89PNG"));
    // SAFETY: as above.
    unsafe { naiad_bytes_free(data, len) };
}
