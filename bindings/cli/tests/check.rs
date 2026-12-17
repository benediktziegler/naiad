//! End-to-end tests of `naiad check`.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

fn naiad_in(dir: &Path, args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_naiad"))
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Err(e) = child.stdin.take().unwrap().write_all(stdin.as_bytes()) {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe, "{e}");
    }
    child.wait_with_output().unwrap()
}

/// Output text with Windows' path separators written as `/`, so one expectation fits every
/// platform: naiad check prints paths with the platform's separator.
fn text(bytes: &[u8]) -> String {
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text
    }
}

/// A fresh, empty folder.
fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("naiad-check-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

/// The JSON findings `naiad check --output-format json` prints.
/// Their `file` paths have `/` separators on every platform, as in [`text`].
fn findings(out: &Output) -> Vec<Value> {
    String::from_utf8(out.stdout.clone())
        .unwrap()
        .lines()
        .map(|l| {
            let mut f: Value = serde_json::from_str(l).unwrap();
            if let Some(file) = f["file"].as_str().filter(|_| cfg!(windows)) {
                f["file"] = Value::from(file.replace('\\', "/"));
            }
            f
        })
        .collect()
}

const PIE: &str = "pie\n  \"Dogs\" : 386\n";
const BAD: &str = "pie\n  \"Dogs\" 386\n";
/// The message of `BAD`'s error.
const MSG: &str = "Expected `:` and a value, got `386`; write a section as `\"label\" : value`, e.g. `\"Dogs\" : 42`.";

#[test]
fn checks_stdin_and_sets_exit_codes() {
    let dir = temp("stdin");
    let ok = naiad_in(&dir, &["check"], PIE);
    assert_eq!(ok.status.code(), Some(0), "{}", text(&ok.stderr));
    assert_eq!(text(&ok.stdout), "");
    assert_eq!(
        text(&ok.stderr),
        "1 file, 1 diagram: 0 errors, 0 warnings\n"
    );

    let bad = naiad_in(&dir, &["check", "-q"], BAD);
    assert_eq!(bad.status.code(), Some(1));
    assert_eq!(
        text(&bad.stdout),
        format!("<stdin>:2:10: error[UNEXPECTED]: {MSG}\n")
    );
    assert_eq!(text(&bad.stderr), "");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stdin_takes_a_name_and_a_format() {
    let dir = temp("stdin-name");
    let md = format!("# Pets\n\n```mermaid\n{BAD}```\n");
    let out = naiad_in(&dir, &["check", "--stdin-filename", "docs/pets.md"], &md);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stdout).starts_with("docs/pets.md:5:10: error[UNEXPECTED]"),
        "{}",
        text(&out.stdout)
    );
    let out = naiad_in(&dir, &["check", "--lang", "markdown", "-q"], &md);
    assert!(text(&out.stdout).starts_with("<stdin>:5:10:"));
    let out = naiad_in(&dir, &["check", "--lang", "word"], &md);
    assert_eq!(out.status.code(), Some(2));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn walks_folders_in_order_and_respects_gitignore() {
    let dir = temp("walk");
    fs::create_dir_all(dir.join("docs/sub")).unwrap();
    fs::create_dir_all(dir.join("build")).unwrap();
    fs::write(dir.join(".gitignore"), "build/\n").unwrap();
    fs::write(dir.join("docs/b.md"), format!("```mermaid\n{BAD}```\n")).unwrap();
    fs::write(
        dir.join("docs/sub/a.rst"),
        format!(".. mermaid::\n\n   {}", BAD.replace('\n', "\n   ")),
    )
    .unwrap();
    fs::write(
        dir.join("docs/c.adoc"),
        format!("[mermaid]\n....\n{PIE}....\n"),
    )
    .unwrap();
    fs::write(
        dir.join("docs/d.org"),
        format!("#+begin_src mermaid\n{PIE}#+end_src\n"),
    )
    .unwrap();
    fs::write(dir.join("docs/notes.txt"), BAD).unwrap();
    fs::write(dir.join("build/x.mmd"), BAD).unwrap();
    let out = naiad_in(&dir, &["check", "."], "");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        text(&out.stdout),
        format!(
            "./docs/b.md:3:10: error[UNEXPECTED]: {MSG}\n\
             ./docs/sub/a.rst:4:13: error[UNEXPECTED]: {MSG}\n"
        )
    );
    assert_eq!(
        text(&out.stderr),
        "4 files, 4 diagrams: 2 errors, 0 warnings\n"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn prints_files_in_order_however_many_threads_check_them() {
    // More files than a chunk holds on most machines, a large one first, and standard input
    // between them: the output is in the order of the arguments all the same.
    let dir = temp("order");
    let slices: String = (0..3_000).map(|i| format!("  \"x{i}\" : 1\n")).collect();
    let big = format!("pie\n{slices}  \"Dogs\" 386\n");
    fs::write(dir.join("000.mmd"), big).unwrap();
    let mut want = vec![format!("000.mmd:3002:10: error[UNEXPECTED]: {MSG}")];
    let mut args = vec!["check".to_string(), "000.mmd".to_string()];
    for i in 1..300 {
        let name = format!("{i:03}.mmd");
        if i % 3 == 0 {
            fs::write(dir.join(&name), BAD).unwrap();
            want.push(format!("{name}:2:10: error[UNEXPECTED]: {MSG}"));
        } else {
            fs::write(dir.join(&name), PIE).unwrap();
        }
        args.push(name);
        if i == 150 {
            args.push("-".into());
            want.push(format!("<stdin>:2:10: error[UNEXPECTED]: {MSG}"));
        }
    }
    args.push("--no-cache".into());
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = naiad_in(&dir, &args, BAD);
    assert_eq!(text(&out.stdout), want.join("\n") + "\n");
    assert_eq!(
        text(&out.stderr),
        "301 files, 301 diagrams: 101 errors, 0 warnings\n"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reads_diagram_files_that_documents_name() {
    let dir = temp("files");
    fs::write(dir.join("flow.mmd"), BAD).unwrap();
    fs::write(
        dir.join("a.rst"),
        ".. mermaid:: flow.mmd\n\n.. mermaid:: gone.mmd\n",
    )
    .unwrap();
    let out = naiad_in(&dir, &["check", "a.rst"], "");
    assert_eq!(out.status.code(), Some(1));
    let stdout = text(&out.stdout);
    let lines: Vec<_> = stdout.lines().collect();
    assert_eq!(lines[0], format!("flow.mmd:2:10: error[UNEXPECTED]: {MSG}"));
    assert!(
        lines[1].starts_with(
            "a.rst:3:1: error[FILE_UNREADABLE]: Cannot read the diagram file gone.mmd: "
        ),
        "{stdout}"
    );
    assert_eq!(lines.len(), 2);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reads_only_bounded_files_inside_the_project() {
    let base = temp("confined");
    let project = base.join("project");
    let docs = project.join("docs");
    fs::create_dir_all(&docs).unwrap();
    fs::write(project.join("naiad.toml"), "").unwrap();
    fs::write(docs.join("flow.mmd"), BAD).unwrap();
    fs::write(project.join("up.mmd"), BAD).unwrap();
    fs::write(base.join("secret.mmd"), BAD).unwrap();
    // Sparse: one byte over the limit without writing 4 MiB.
    fs::File::create(docs.join("big.mmd"))
        .unwrap()
        .set_len(4 * 1024 * 1024 + 1)
        .unwrap();
    let secret = base.join("secret.mmd");
    let mut rst = format!(
        ".. mermaid:: flow.mmd\n\n.. mermaid:: ../up.mmd\n\n.. mermaid:: ../../secret.mmd\n\n\
         .. mermaid:: {}\n\n.. mermaid:: big.mmd\n\n.. mermaid:: .\n",
        secret.display()
    );
    if cfg!(unix) {
        rst.push_str("\n.. mermaid:: /dev/zero\n");
    }
    fs::write(docs.join("a.rst"), rst).unwrap();
    let out = naiad_in(&project, &["check", "--no-cache", "docs/a.rst"], "");
    assert_eq!(out.status.code(), Some(1));
    let stdout = text(&out.stdout);
    let lines: Vec<_> = stdout.lines().collect();
    assert_eq!(
        lines[0],
        format!("docs/flow.mmd:2:10: error[UNEXPECTED]: {MSG}")
    );
    assert_eq!(
        lines[1],
        format!("docs/../up.mmd:2:10: error[UNEXPECTED]: {MSG}")
    );
    let unreadable = |line: &str, name: &str, why: &str| {
        assert!(
            line.contains(&format!(
                "error[FILE_UNREADABLE]: Cannot read the diagram file {name}: {why}"
            )),
            "{line}"
        );
    };
    unreadable(
        lines[2],
        "docs/../../secret.mmd",
        "it is outside the project",
    );
    unreadable(
        lines[3],
        &text(secret.display().to_string().as_bytes()),
        "it is outside the project",
    );
    unreadable(lines[4], "docs/big.mmd", "it is larger than 4 MiB");
    unreadable(lines[5], "docs/.", "it is not a regular file");
    if cfg!(unix) {
        // Refused without being opened, so it neither hangs nor fills memory.
        unreadable(lines[6], "/dev/zero", "it is outside the project");
        assert_eq!(lines.len(), 7, "{stdout}");
    } else {
        assert_eq!(lines.len(), 6, "{stdout}");
    }

    // AsciiDoc's file blocks are read the same way.
    fs::write(docs.join("b.adoc"), "mermaid::../../secret.mmd[]\n").unwrap();
    let out = naiad_in(&project, &["check", "--no-cache", "docs/b.adoc"], "");
    assert_eq!(out.status.code(), Some(1));
    unreadable(
        &text(&out.stdout),
        "docs/../../secret.mmd",
        "it is outside the project",
    );
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn reports_inputs_that_are_not_regular_or_too_large() {
    let dir = temp("inputs");
    fs::File::create(dir.join("huge.mmd"))
        .unwrap()
        .set_len(64 * 1024 * 1024 + 1)
        .unwrap();
    fs::write(dir.join("ok.mmd"), PIE).unwrap();
    let out = naiad_in(&dir, &["check", "--no-cache", "huge.mmd", "ok.mmd"], "");
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        text(&out.stdout),
        "error: cannot read huge.mmd: it is larger than 64 MiB\n"
    );
    if cfg!(unix) {
        let out = naiad_in(&dir, &["check", "--no-cache", "/dev/zero"], "");
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(
            text(&out.stdout),
            "error: cannot read /dev/zero: it is not a regular file\n"
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn keeps_a_settings_cache_dir_inside_the_project() {
    let dir = temp("cache-outside");
    let project = dir.join("project");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("naiad.toml"), "cache-dir = \"../cache\"\n").unwrap();
    fs::write(project.join("a.mmd"), PIE).unwrap();
    let out = naiad_in(&project, &["check", "a.mmd"], "");
    assert_eq!(out.status.code(), Some(2));
    assert!(
        text(&out.stderr).contains("outside the project"),
        "{}",
        text(&out.stderr)
    );
    assert!(!dir.join("cache").exists());
    // The command line may put it anywhere.
    fs::write(project.join("naiad.toml"), "").unwrap();
    let out = naiad_in(&project, &["check", "--cache-dir", "../cache", "a.mmd"], "");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(dir.join("cache/CACHEDIR.TAG").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn prints_json_and_github_annotations() {
    let dir = temp("formats");
    fs::write(
        dir.join("a.md"),
        format!("text\n\n```mermaid\n{PIE}```\n\n```mermaid\n{BAD}```\n"),
    )
    .unwrap();
    let out = naiad_in(&dir, &["check", "--output-format", "json", "a.md"], "");
    let found = findings(&out);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["file"], "a.md");
    assert_eq!(found[0]["diagram"], 1);
    assert_eq!(found[0]["code"], "UNEXPECTED");
    assert_eq!(
        found[0]["start"],
        serde_json::json!({"line": 10, "column": 10})
    );
    assert_eq!(
        found[0]["end"],
        serde_json::json!({"line": 10, "column": 13})
    );

    let out = naiad_in(&dir, &["check", "--output-format", "github", "a.md"], "");
    assert_eq!(
        text(&out.stdout),
        format!(
            "::error file=a.md,line=10,col=10,endLine=10,endColumn=13,title=UNEXPECTED::{MSG}\n"
        )
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn warnings_fail_only_when_denied_and_can_be_allowed() {
    let dir = temp("warnings");
    // A repeated pie slice warns PIE_DUPLICATE_SLICE.
    let src = "pie\n  \"a\" : 1\n  \"a\" : 2\n";
    let out = naiad_in(&dir, &["check", "-q"], src);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stdout));
    assert!(text(&out.stdout).contains("warning[PIE_DUPLICATE_SLICE]"));
    let out = naiad_in(&dir, &["check", "-q", "--deny-warnings"], src);
    assert_eq!(out.status.code(), Some(1));
    let out = naiad_in(
        &dir,
        &[
            "check",
            "-q",
            "--deny-warnings",
            "--allow",
            "PIE_DUPLICATE_SLICE",
        ],
        src,
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stdout));
    assert_eq!(text(&out.stdout), "");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reads_settings_files() {
    let dir = temp("settings");
    fs::create_dir_all(dir.join("docs/old")).unwrap();
    fs::write(
        dir.join("naiad.toml"),
        "exclude = [\"docs/old/**\"]\ndeny-warnings = true\n[extensions]\ntxt = \"markdown\"\n[options]\nnonsense = 1\n",
    )
    .unwrap();
    fs::write(dir.join("docs/old/a.mmd"), BAD).unwrap();
    fs::write(dir.join("docs/a.txt"), format!("```mermaid\n{PIE}```\n")).unwrap();
    let out = naiad_in(&dir.join("docs"), &["check", "."], "");
    // The unknown option is a warning, and warnings are denied.
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        text(&out.stdout),
        "<options>: warning[OPTION_UNKNOWN]: naiad does not know the option `nonsense`; it was ignored.\n"
    );
    assert_eq!(
        text(&out.stderr),
        "1 file, 1 diagram: 0 errors, 1 warning\n"
    );
    // --isolated ignores the file; --config names another.
    let out = naiad_in(&dir.join("docs"), &["check", "--isolated", "-q", "."], "");
    assert_eq!(out.status.code(), Some(1), "old/a.mmd is checked");
    fs::write(dir.join("bad.toml"), "deny-warnings = \"yes\"\n").unwrap();
    let out = naiad_in(&dir, &["check", "--config", "bad.toml", "."], "");
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).starts_with("error: invalid settings: bad.toml"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_files_are_usage_errors_after_the_rest() {
    let dir = temp("missing");
    fs::write(dir.join("a.mmd"), BAD).unwrap();
    let out = naiad_in(&dir, &["check", "-q", "nope.md", "a.mmd"], "");
    assert_eq!(out.status.code(), Some(2));
    let stdout = text(&out.stdout);
    let lines: Vec<_> = stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{stdout}");
    assert!(lines[0].starts_with("a.mmd:2:10: error[UNEXPECTED]"));
    assert!(lines[1].starts_with("error: cannot read nope.md:"));
    fs::remove_dir_all(dir).unwrap();
}

fn conformance() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance")
}

/// Every corpus case: `check` passes the cases upstream draws and fails the ones it
/// rejects, with upstream's error codes.
#[test]
fn checks_the_corpus_as_upstream_renders_it() {
    let root = conformance();
    let corpus = root.join("corpus");
    let out = naiad_in(
        &corpus,
        &[
            "check",
            "--isolated",
            "--no-cache",
            "-q",
            "--output-format",
            "json",
            ".",
        ],
        "",
    );
    assert_ne!(out.status.code(), Some(2), "{}", text(&out.stderr));
    let mut by_file: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for f in findings(&out) {
        by_file
            .entry(
                f["file"]
                    .as_str()
                    .unwrap()
                    .trim_start_matches("./")
                    .to_owned(),
            )
            .or_default()
            .push(f);
    }
    let mut failures = Vec::new();
    let mut checked = 0;
    for diagram in fs::read_dir(&corpus).unwrap() {
        let diagram = diagram.unwrap().path();
        let name = diagram.file_name().unwrap().to_str().unwrap().to_owned();
        for case in fs::read_dir(&diagram).unwrap() {
            let case = case.unwrap().path();
            if case.extension().is_none_or(|e| e != "mmd") {
                continue;
            }
            checked += 1;
            let stem = case.file_stem().unwrap().to_str().unwrap();
            let file = format!("{name}/{stem}.mmd");
            let found = by_file.get(&file).cloned().unwrap_or_default();
            let errors: Vec<&str> = found
                .iter()
                .filter(|f| f["severity"] == "error")
                .map(|f| f["code"].as_str().unwrap())
                .collect();
            // A type this build does not draw.
            if errors == ["UNSUPPORTED_DIAGRAM"] {
                let src = fs::read_to_string(&case).unwrap();
                let drawn = naiad::detect(&src)
                    .is_some_and(|id| naiad::DIAGRAMS.iter().any(|d| d.id == id && d.supported()));
                if !drawn {
                    continue;
                }
            }
            let golden = root.join("golden").join(&name);
            let err = golden.join(format!("{stem}.error.json"));
            if golden.join(format!("{stem}.svg")).exists() {
                if !errors.is_empty() {
                    failures.push(format!("{file}: expected no errors, got {errors:?}"));
                }
                continue;
            }
            let Ok(err) = fs::read_to_string(&err) else {
                continue;
            };
            let expected: Value = serde_json::from_str(&err).unwrap();
            let want: Vec<&str> = expected["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c.as_str().unwrap())
                .collect();
            let ok = match expected["code"].as_str().unwrap() {
                "SYNTAX" | "SEMANTIC" => errors == want,
                "LIMIT" if want.is_empty() => errors.len() == 1 && errors[0].ends_with("_LIMIT"),
                "LIMIT" => errors == want,
                "INTERNAL" => errors == ["INTERNAL"],
                // Unknown, or a type this build draws from Mermaid 12 (it renders with a
                // warning, or fails to parse as Mermaid 12 does).
                "UNSUPPORTED_DIAGRAM" => {
                    errors == ["UNKNOWN_DIAGRAM"]
                        || errors == ["UNSUPPORTED_DIAGRAM"]
                        || !errors.is_empty()
                        || found.iter().any(|f| f["code"] == "EXPERIMENTAL_DIAGRAM")
                }
                other => panic!("{file}: unknown golden code {other}"),
            };
            if !ok {
                failures.push(format!("{file}: expected {expected}, got {errors:?}"));
            }
        }
    }
    assert!(checked > 500, "the corpus is too small: {checked}");
    assert!(
        failures.is_empty(),
        "{} of {checked} cases differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// How a corpus case is embedded in a documentation file: the text before and after it, and
/// the prefix of each of its lines.
struct Wrapper {
    ext: &'static str,
    head: &'static str,
    prefix: &'static str,
    tail: &'static str,
    /// Whether the format dedents the block (so the case must start a line at column 0).
    dedents: bool,
    /// Lines the case must not contain (they would end the block).
    stop: &'static [&'static str],
}

const WRAPPERS: &[Wrapper] = &[
    Wrapper {
        ext: "md",
        head: "# Title\n\nSome text.\n\n````mermaid\n",
        prefix: "",
        tail: "````\n",
        dedents: false,
        stop: &["````"],
    },
    Wrapper {
        ext: "md",
        head: "- A list item\n\n  > A quote\n  >\n  > ~~~~ mermaid\n",
        prefix: "  > ",
        tail: "  > ~~~~\n",
        dedents: false,
        stop: &["~~~~"],
    },
    Wrapper {
        ext: "md",
        head: "::: mermaid\n",
        prefix: "",
        tail: ":::\n",
        dedents: false,
        stop: &[":::"],
    },
    Wrapper {
        ext: "rst",
        head: "Title\n=====\n\n.. mermaid::\n   :caption: A diagram\n\n",
        prefix: "   ",
        tail: "\nAfter.\n",
        dedents: true,
        stop: &[],
    },
    Wrapper {
        ext: "adoc",
        head: "= Title\n\n[mermaid,diagram,svg]\n....\n",
        prefix: "",
        tail: "....\n",
        dedents: false,
        stop: &["...."],
    },
    Wrapper {
        ext: "org",
        head: "* Heading\n  #+begin_src mermaid\n",
        prefix: "  ",
        tail: "  #+end_src\n",
        dedents: true,
        stop: &["#+end_src"],
    },
];

/// Every corpus case embedded in each documentation format reports the same problems at the
/// same places, moved by where the block is.
#[test]
fn finds_the_same_problems_in_documentation_files() {
    let corpus = conformance().join("corpus");
    let dir = temp("embedded");
    let mut cases = Vec::new();
    for diagram in fs::read_dir(&corpus).unwrap() {
        let diagram = diagram.unwrap().path();
        for case in fs::read_dir(&diagram).unwrap() {
            let case = case.unwrap().path();
            if case.extension().is_some_and(|e| e == "mmd") {
                let mut src = fs::read_to_string(&case).unwrap();
                if !src.ends_with('\n') {
                    src.push('\n');
                }
                cases.push(src);
            }
        }
    }
    let mut written = Vec::new();
    for (i, src) in cases.iter().enumerate() {
        fs::write(dir.join(format!("{i}.mmd")), src).unwrap();
        for (w, wrapper) in WRAPPERS.iter().enumerate() {
            let lines: Vec<&str> = src.lines().collect();
            if lines
                .iter()
                .any(|l| wrapper.stop.iter().any(|s| l.trim_start().starts_with(s)))
                || src.contains('\r')
                || (wrapper.dedents
                    && (lines.first().is_none_or(|l| l.trim().is_empty())
                        || lines.last().is_none_or(|l| l.trim().is_empty())
                        || !lines
                            .iter()
                            .any(|l| !l.is_empty() && !l.starts_with([' ', '\t']))))
            {
                continue;
            }
            let mut doc = wrapper.head.to_owned();
            for line in &lines {
                doc.push_str(wrapper.prefix);
                doc.push_str(line);
                doc.push('\n');
            }
            doc.push_str(wrapper.tail);
            fs::write(dir.join(format!("{i}-{w}.{}", wrapper.ext)), doc).unwrap();
            written.push((i, w));
        }
    }
    let out = naiad_in(
        &dir,
        &[
            "check",
            "--isolated",
            "--no-cache",
            "-q",
            "--output-format",
            "json",
            ".",
        ],
        "",
    );
    let mut by_file: BTreeMap<String, Vec<(u64, u64, String)>> = BTreeMap::new();
    for f in findings(&out) {
        let at = &f["start"];
        by_file
            .entry(
                f["file"]
                    .as_str()
                    .unwrap()
                    .trim_start_matches("./")
                    .to_owned(),
            )
            .or_default()
            .push((
                at["line"].as_u64().unwrap(),
                at["column"].as_u64().unwrap(),
                f["code"].as_str().unwrap().to_owned(),
            ));
    }
    let mut failures = Vec::new();
    for &(i, w) in &written {
        let wrapper = &WRAPPERS[w];
        let lines_before = wrapper.head.matches('\n').count() as u64;
        let last_line = cases[i].lines().count() as u64;
        let prefix = wrapper.prefix.chars().count() as u64;
        let plain = by_file
            .get(&format!("{i}.mmd"))
            .cloned()
            .unwrap_or_default();
        let expected: Vec<_> = plain
            .iter()
            // A problem at the very end of the case sits on the closing line instead.
            .filter(|(line, _, _)| *line <= last_line)
            .map(|(line, column, code)| (line + lines_before, column + prefix, code.clone()))
            .collect();
        let name = format!("{i}-{w}.{}", wrapper.ext);
        let got: Vec<_> = by_file
            .get(&name)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|(line, _, _)| *line <= last_line + lines_before)
            .collect();
        if got != expected {
            failures.push(format!(
                "{name}: expected {expected:?}, got {got:?}\n{}",
                cases[i]
            ));
        }
    }
    assert!(
        written.len() > 3000,
        "too few embedded cases: {}",
        written.len()
    );
    fs::remove_dir_all(dir).unwrap();
    assert!(
        failures.is_empty(),
        "{} of {} embedded cases differ:\n{}",
        failures.len(),
        written.len(),
        failures
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn a_cached_run_prints_the_same_and_sees_changes() {
    let dir = temp("cache");
    fs::write(dir.join("a.md"), format!("```mermaid\n{BAD}```\n")).unwrap();
    fs::write(dir.join("b.rst"), ".. mermaid:: flow.mmd\n").unwrap();
    fs::write(dir.join("flow.mmd"), BAD).unwrap();
    let first = naiad_in(&dir, &["check", "a.md", "b.rst"], "");
    assert!(dir.join(".naiad_cache/CACHEDIR.TAG").exists());
    let second = naiad_in(&dir, &["check", "a.md", "b.rst"], "");
    assert_eq!(text(&second.stdout), text(&first.stdout));
    assert_eq!(text(&second.stderr), text(&first.stderr));
    assert_eq!(second.status.code(), Some(1));
    assert_eq!(text(&first.stdout).lines().count(), 2);
    // Fixing the named diagram file invalidates the document that names it.
    fs::write(dir.join("flow.mmd"), PIE).unwrap();
    let third = naiad_in(&dir, &["check", "-q", "b.rst"], "");
    assert_eq!(third.status.code(), Some(0), "{}", text(&third.stdout));
    fs::write(dir.join("a.md"), format!("```mermaid\n{PIE}```\n")).unwrap();
    let fourth = naiad_in(&dir, &["check", "-q", "a.md", "b.rst"], "");
    assert_eq!(fourth.status.code(), Some(0), "{}", text(&fourth.stdout));
    fs::remove_dir_all(dir).unwrap();
}
