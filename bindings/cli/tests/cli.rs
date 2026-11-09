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
    let out = naiad(
        &["render", "--error-format", "json"],
        "venn-beta\n  title T",
    );
    assert_eq!(out.status.code(), Some(1));
    let e: serde_json::Value = serde_json::from_str(&text(&out.stderr)).unwrap();
    assert_eq!(e["kind"], "unsupported_diagram");
    assert_eq!(e["diagram"], "venn");
}

#[test]
fn bad_options_are_a_usage_error() {
    let out = naiad(&["render", "--options", "{"], PIE);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn detects() {
    let out = naiad(&["detect"], "%% hi\nsequenceDiagram\n");
    assert_eq!(text(&out.stdout), "sequence\n");
    assert_eq!(naiad(&["detect"], "nope").status.code(), Some(1));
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
