//! End-to-end tests of the `naiad` binary.

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn naiad(args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_naiad"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The CLI may exit before it reads stdin (a usage error), closing the pipe.
    if let Err(e) = child.stdin.take().unwrap().write_all(stdin.as_bytes()) {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe, "{e}");
    }
    child.wait_with_output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

const PIE: &str = "pie\n  \"Dogs\" : 386\n  \"Cats\" : 85\n";

#[test]
fn renders_stdin_to_stdout_like_the_library() {
    let out = naiad(&["render"], PIE);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let expected = naiad::render(PIE, &naiad::Options::default()).unwrap();
    assert_eq!(text(&out.stdout), expected + "\n");
}

#[test]
fn renders_a_conformance_case_to_its_golden() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../conformance");
    let dir = std::env::temp_dir().join(format!("naiad-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let svg = dir.join("title.svg");
    let out = naiad(
        &[
            "render",
            &format!("{root}/corpus/pie/title.mmd"),
            "-o",
            svg.to_str().unwrap(),
            "--id",
            "naiad",
        ],
        "",
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    let golden = std::fs::read_to_string(format!("{root}/golden/pie/title.svg")).unwrap();
    assert_eq!(std::fs::read_to_string(&svg).unwrap(), golden);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn options_apply() {
    let out = naiad(
        &[
            "render",
            "--options",
            r#"{"id":"x","pie":{"useMaxWidth":false}}"#,
        ],
        "pie\n  accTitle: T\n  \"A\" : 1\n",
    );
    let svg = text(&out.stdout);
    assert!(svg.contains(r#"aria-labelledby="x-title""#), "{svg}");
    assert!(!svg.contains("max-width"), "{svg}");
}

#[test]
fn reports_diagnostics_with_positions() {
    let out = naiad(&["render", "-"], "pie\n  \"A\" : -1\n");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(text(&out.stdout), "");
    let err = text(&out.stderr);
    assert!(
        err.starts_with("<stdin>:2:9: error[PIE_NEGATIVE_VALUE]: "),
        "{err}"
    );
}

#[test]
fn reports_json_errors() {
    let out = naiad(&["render", "--error-format", "json"], "pie\n\"a\" : -1");
    assert_eq!(out.status.code(), Some(1));
    let e: serde_json::Value = serde_json::from_str(&text(&out.stderr)).unwrap();
    assert_eq!(e["kind"], "parse");
    assert_eq!(e["diagnostics"][0]["code"], "PIE_NEGATIVE_VALUE");
    // Every type has a renderer; a build without the flowchart feature (which swimlane
    // diagrams draw with) reports them as unsupported. Workspace feature unification can turn
    // `naiad/flowchart` on for this binary when this crate's feature is off, so either answer
    // is read.
    let out = naiad(&["render", "--error-format", "json"], "swimlane-beta\n  a");
    if out.status.code() != Some(0) {
        assert_eq!(out.status.code(), Some(1));
        let e: serde_json::Value = serde_json::from_str(&text(&out.stderr)).unwrap();
        assert_eq!(e["kind"], "unsupported_diagram");
        assert_eq!(e["diagram"], "swimlane");
    }
}

#[test]
fn bad_options_are_a_usage_error() {
    let out = naiad(&["render", "--options", "{"], PIE);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn limits_are_options() {
    // Over the default source limit, then raised (`null` is no limit).
    let big = format!("{PIE}%% {}\n", "x".repeat(50_000));
    let out = naiad(&["render", "--error-format", "json"], &big);
    assert_eq!(out.status.code(), Some(1));
    let e: serde_json::Value = serde_json::from_str(&text(&out.stderr)).unwrap();
    assert_eq!(e["diagnostics"][0]["code"], "SOURCE_LIMIT");
    let out = naiad(
        &[
            "render",
            "--options",
            r#"{"limits":{"maxSourceLength":null}}"#,
        ],
        &big,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    let out = naiad(&["render", "--options", r#"{"maxTextSize":10}"#], PIE);
    assert_eq!(out.status.code(), Some(1));
    // A negative limit does not read, as upstream throws.
    let out = naiad(
        &["render", "--options", r#"{"limits":{"maxEdges":-1}}"#],
        PIE,
    );
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn security_options_apply() {
    let src = "flowchart LR\n  A --> B\n  click A \"https://example.com\"\n";
    let out = naiad(&["render"], src);
    assert!(text(&out.stdout).contains("https://example.com"));
    let out = naiad(
        &["render", "--options", r#"{"securityLevel":"stricter"}"#],
        src,
    );
    assert!(out.status.success());
    assert!(!text(&out.stdout).contains("https://example.com"));
    assert!(
        text(&out.stderr).contains("URL_REFUSED"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn detects() {
    let out = naiad(&["detect"], "%% hi\nsequenceDiagram\n");
    assert_eq!(text(&out.stdout), "sequence\n");
    assert_eq!(naiad(&["detect"], "nope").status.code(), Some(1));
}

/// Runs naiad with its standard output closed before it writes (`naiad … | head -0`).
fn naiad_closed_stdout(args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_naiad"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    if let Err(e) = child.stdin.take().unwrap().write_all(stdin.as_bytes()) {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe, "{e}");
    }
    child.wait_with_output().unwrap()
}

#[test]
fn a_closed_standard_output_is_no_panic() {
    let out = naiad_closed_stdout(&["detect"], "pie\n");
    assert_eq!(out.status.code(), Some(2));
    assert!(
        !text(&out.stderr).contains("panicked"),
        "{}",
        text(&out.stderr)
    );
    let out = naiad_closed_stdout(&["check", "--no-cache", "--isolated"], "nope\n");
    assert_eq!(out.status.code(), Some(1));
    assert!(
        !text(&out.stderr).contains("panicked"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn explains_removed_theme_css() {
    // Mermaid v13 removed `themeCSS`: the option and the source config both say so, and the
    // stylesheet stays out of the SVG.
    let css = ".task1 { fill: #93c5fd; }";
    let src = format!("%%{{init: {{\"themeCSS\": \"{css}\"}}}}%%\npie\n\"a\" : 1\n");
    let options = serde_json::json!({ "themeCSS": css }).to_string();
    let out = naiad(&["render", "--options", &options], &src);
    assert_eq!(out.status.code(), Some(0));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains(
            "<options>: warning[CONFIG_REMOVED_KEY]: Config key \"themeCSS\" was removed in 13.0.0"
        ),
        "{stderr}"
    );
    assert!(
        stderr.contains("<stdin>:1:1: warning[CONFIG_REMOVED_KEY]: Config key \"themeCSS\""),
        "{stderr}"
    );
    assert!(!text(&out.stdout).contains("93c5fd"));
}

#[test]
fn prints_warnings_unless_quiet() {
    let src = "%%{init: {\"bogus\": 1}}%%\npie\n\"a\" : 1\n";
    let args = ["render", "--options", r#"{"pie":{"legendPositon":"top"}}"#];
    let out = naiad(&args, src);
    assert_eq!(out.status.code(), Some(0));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains(
            "<options>: warning[OPTION_UNKNOWN]: naiad does not know the option `pie.legendPositon`"
        ),
        "{stderr}"
    );
    assert!(
        stderr.contains("<stdin>:1:1: warning[CONFIG_UNKNOWN_KEY]"),
        "{stderr}"
    );
    assert!(text(&out.stdout).starts_with("<svg"));

    let quiet = naiad(&[&args[..], &["--quiet"]].concat(), src);
    assert_eq!(text(&quiet.stderr), "");
    assert_eq!(quiet.stdout, out.stdout);

    let json = naiad(&[&args[..], &["--error-format", "json"]].concat(), src);
    let lines: Vec<serde_json::Value> = text(&json.stderr)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines[1]["kind"], "warning");
    assert_eq!(lines[1]["code"], "CONFIG_UNKNOWN_KEY");
    assert_eq!(lines[1]["range"]["end"], 24);
}

#[test]
fn renders_text_to_its_golden() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../conformance");
    let src = std::fs::read_to_string(format!("{root}/corpus/flowchart/basic.mmd")).unwrap();
    let out = naiad(&["render", "--format", "ascii"], &src);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let golden = std::fs::read_to_string(format!("{root}/golden/flowchart/basic.txt")).unwrap();
    assert_eq!(text(&out.stdout), golden);
}

#[test]
fn text_flags_win_over_options() {
    let src = "flowchart LR\n  A --> B\n";
    let out = naiad(
        &[
            "render",
            "-f",
            "ascii",
            "--charset",
            "ascii",
            "--options",
            r#"{"ascii":{"charset":"unicode"}}"#,
        ],
        src,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "+---+      +---+\n| A +----->| B |\n+---+      +---+\n"
    );
    let out = naiad(&["render", "-f", "ascii", "--width", "3"], src);
    assert!(text(&out.stderr).contains("warning[ASCII_TOO_WIDE]"));
}

#[test]
fn text_flags_need_text_output() {
    let out = naiad(
        &["render", "--charset", "ascii"],
        "flowchart LR\n  A --> B\n",
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("--format ascii"));
}

#[test]
fn text_of_a_type_without_one_fails() {
    let out = naiad(
        &["render", "--format", "ascii", "--error-format", "json"],
        PIE,
    );
    assert_eq!(out.status.code(), Some(1));
    let err: serde_json::Value = serde_json::from_str(text(&out.stderr).trim()).unwrap();
    assert_eq!(err["kind"], "unsupported_format");
    assert_eq!(err["format"], "ascii");
}

#[test]
fn renders_images_like_the_library() {
    let options = naiad::Options::from_json(r#"{"raster":{"scale":2}}"#).unwrap();
    let png = naiad::render_image(PIE, &options, naiad::ImageFormat::Png).unwrap();
    let out = naiad(&["render", "--format", "png", "--scale", "2"], PIE);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(out.stdout, png);
    let jpeg = naiad::render_image(PIE, &naiad::Options::default(), naiad::ImageFormat::Jpeg);
    let out = naiad(&["render", "-f", "jpg"], PIE);
    assert_eq!(out.stdout, jpeg.unwrap());
}

#[test]
fn renders_flat_svg_like_the_library() {
    let flat = naiad::render_flat_svg(PIE, &naiad::Options::default()).unwrap();
    let out = naiad(&["render", "--flat"], PIE);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), flat + "\n");
    for format in ["ascii", "png"] {
        let out = naiad(&["render", "-f", format, "--flat"], PIE);
        assert_eq!(out.status.code(), Some(2), "{format}");
    }
}

#[test]
fn the_output_extension_picks_the_format() {
    let dir = std::env::temp_dir().join(format!("naiad-cli-img-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, magic) in [
        ("a.png", &b"\x89PNG"[..]),
        ("a.JPG", b"\xff\xd8\xff"),
        ("a.jpeg", b"\xff\xd8\xff"),
        ("a.svg", b"<svg"),
        ("a.whatever", b"<svg"),
    ] {
        let path = dir.join(name);
        let out = naiad(&["render", "-o", path.to_str().unwrap()], PIE);
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert!(std::fs::read(&path).unwrap().starts_with(magic), "{name}");
    }
    // `.txt` keeps writing SVG, as before images: text output needs `-f ascii`.
    let path = dir.join("a.txt");
    let out = naiad(&["render", "-o", path.to_str().unwrap()], PIE);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(std::fs::read_to_string(&path).unwrap().starts_with("<svg"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn image_flags_win_over_options_and_warn_about_values() {
    let out = naiad(
        &[
            "render",
            "-f",
            "png",
            "--width",
            "100",
            "--background",
            "transparent",
            "--options",
            r#"{"raster":{"width":900,"quality":0}}"#,
        ],
        PIE,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    // The PNG's IHDR width.
    assert_eq!(&out.stdout[16..20], &100u32.to_be_bytes());
    assert!(text(&out.stderr).contains("<options>: warning[RASTER_OPTION]"));
}

#[test]
fn image_flags_need_image_output() {
    for args in [
        &["render", "--scale", "2"][..],
        &["render", "-f", "ascii", "--background", "red"],
        &["render", "-f", "png", "--quality", "50"],
        &["render", "-f", "png", "--scale", "0"],
        &["render", "--width", "10"],
        &["render", "-f", "png", "--charset", "ascii"],
    ] {
        let out = naiad(args, PIE);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn missing_fonts_are_a_usage_error() {
    let out = naiad(&["render", "-f", "png", "--font", "/nonexistent.ttf"], PIE);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("cannot read font"));
}

/// Reporting each diagnostic with its line and column takes time in proportion to the source,
/// not to the source before it: this input has one error per line.
#[test]
fn reports_many_diagnostics_in_linear_time() {
    let n = 20_000;
    let mut src = String::from("agentflow-beta\n");
    for i in 0..n {
        src.push_str(&format!("subgraph s{i}\n"));
    }
    src.push_str("A\n");
    for _ in 0..n {
        src.push_str("end\n");
    }
    let started = std::time::Instant::now();
    // The text is longer than the default source limit.
    let options = r#"{"limits": {"maxSourceLength": null}}"#;
    let out = naiad(&["render", "--options", options], &src);
    let took = started.elapsed();
    assert!(!out.status.success());
    let err = text(&out.stderr);
    assert!(err.lines().count() >= n, "{} lines", err.lines().count());
    assert!(err.contains("<stdin>:2:"), "{}", &err[..200.min(err.len())]);
    assert!(took < std::time::Duration::from_secs(8), "took {took:?}");
}
