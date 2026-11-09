//! Tests the C ABI through its extern functions, including the conformance corpus.

use std::ffi::{CStr, CString, c_char};
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;

use naiad_ffi::{
    NAIAD_INVALID_ARGUMENT, NAIAD_OK, NAIAD_RENDER_ERROR, naiad_detect, naiad_render,
    naiad_render_ascii, naiad_render_with_warnings, naiad_string_free,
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
    let (code, json) = render("venn-beta\n  title T", None);
    assert_eq!(code, NAIAD_RENDER_ERROR);
    assert_eq!(json, r#"{"kind":"unsupported_diagram","diagram":"venn"}"#);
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
fn invalid_arguments() {
    let (code, json) = render(PETS, Some(r#"{"pie":"top"}"#));
    assert_eq!(code, NAIAD_INVALID_ARGUMENT);
    assert!(json.contains(r#""kind":"invalid_options""#));
    assert_eq!(render(PETS, Some("not json")).0, NAIAD_INVALID_ARGUMENT);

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
