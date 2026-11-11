//! Checking diagrams: what `naiad check` reports and the language server publishes.
//!
//! A diagram is checked by rendering it with [`naiad::render_with_warnings`], so a check
//! reports exactly what a render would: preprocessing, detection, source config, parse
//! errors and warnings, layout problems.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use naiad::{Diagnostic, Error, Options, Range, Severity};

use crate::extract::{self, Block, Format};

/// The largest diagram file a document may name, and the largest document the language
/// server checks.
pub const MAX_DOCUMENT_BYTES: u64 = 4 * 1024 * 1024;

/// Reads the file at `path` as UTF-8 if it is a regular file of at most `max` bytes, and
/// never reads more than that, even from a file that grows while it is read.
///
/// # Errors
///
/// The I/O error, or one that says the file is not a regular file or is too large.
pub fn read_bounded(path: &Path, max: u64) -> io::Result<String> {
    // Looked at before opening: opening a FIFO waits for a writer.
    regular(&fs::metadata(path)?, max)?;
    let file = File::open(path)?;
    regular(&file.metadata()?, max)?;
    let mut bytes = Vec::new();
    file.take(max.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(too_large(max));
    }
    String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Fails unless `meta` is a regular file's of at most `max` bytes.
fn regular(meta: &fs::Metadata, max: u64) -> io::Result<()> {
    if !meta.is_file() {
        return Err(io::Error::other("it is not a regular file"));
    }
    if meta.len() > max {
        return Err(too_large(max));
    }
    Ok(())
}

fn too_large(max: u64) -> io::Error {
    io::Error::other(format!(
        "it is larger than {} MiB",
        max.div_ceil(1024 * 1024)
    ))
}

/// Reads the diagram files documents name (`.. mermaid:: flow.mmd`, `mermaid::flow.mmd[]`)
/// for `naiad check` and the language server alike: only regular files of at most
/// [`MAX_DOCUMENT_BYTES`] inside the project folder, so a document cannot make naiad read
/// `/dev/zero` or report on files outside the project.
pub struct NamedFiles {
    /// The folder named files must be in (canonical); `None` when it cannot be resolved.
    root: Option<PathBuf>,
}

impl NamedFiles {
    /// The reader for a document in folder `dir` (`None` for standard input, whose named
    /// files are relative to the working folder) checked with the settings rooted at
    /// `root`. A document outside `root` may name files in its own folder and below.
    pub fn new(root: &Path, dir: Option<&Path>) -> Self {
        let resolve = |p: &Path| {
            let p = if p.as_os_str().is_empty() {
                Path::new(".")
            } else {
                p
            };
            p.canonicalize().ok()
        };
        let root = resolve(root);
        let dir = resolve(dir.unwrap_or(Path::new(".")));
        let root = match (root, dir) {
            (Some(root), Some(dir)) if !dir.starts_with(&root) => Some(dir),
            (root, dir) => root.or(dir),
        };
        NamedFiles { root }
    }

    /// Reads a named file, `path` being the document's folder joined with the name.
    ///
    /// # Errors
    ///
    /// The I/O error, or one that says the file is outside the project, not a regular file
    /// or larger than [`MAX_DOCUMENT_BYTES`].
    pub fn read(&self, path: &Path) -> io::Result<String> {
        let resolved = path.canonicalize()?;
        match &self.root {
            Some(root) if resolved.starts_with(root) => {}
            Some(root) => {
                return Err(io::Error::other(format!(
                    "it is outside the project ({})",
                    root.display()
                )));
            }
            None => return Err(io::Error::other("the project folder cannot be resolved")),
        }
        read_bounded(&resolved, MAX_DOCUMENT_BYTES)
    }
}

/// What to check with.
#[derive(Clone, Default)]
pub struct Checker {
    /// Render options.
    pub options: Options,
    /// Warning codes not to report.
    pub allow: BTreeSet<String>,
}

/// One problem, with its range in [`Finding::file`] (the checked file when `None`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// A diagram file the checked file names (`.. mermaid:: flow.mmd`), where the problem is,
    /// resolved against the checked file's folder; `None` for the checked file itself.
    pub file: Option<PathBuf>,
    /// Which diagram of the checked file (0-based, in source order).
    pub diagram: usize,
    /// The problem; its range is in bytes of the file it is in.
    pub diagnostic: Diagnostic,
}

/// The result of checking one file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    /// How many diagrams it holds.
    pub diagrams: usize,
    /// What was found, in source order per diagram.
    pub findings: Vec<Finding>,
    /// The diagram files it names, and their text (`None` when unreadable), for printing.
    pub files: Vec<(PathBuf, Option<String>)>,
    /// Each diagram's opening line in the checked file (the fence, the directive), in bytes.
    pub openings: Vec<Range>,
}

impl Checker {
    /// The problems of one diagram source, with ranges in `src`.
    pub fn diagram(&self, src: &str) -> Vec<Diagnostic> {
        let first_line = Range::new(0, src.find('\n').unwrap_or(src.len()));
        let rendered = catch_unwind(AssertUnwindSafe(|| {
            naiad::render_with_warnings(src, &self.options)
        }));
        let mut found = match rendered {
            Ok(Ok(r)) => r.warnings,
            Ok(Err(Error::Parse { diagnostics })) => diagnostics,
            Ok(Err(Error::UnknownDiagram)) => vec![Diagnostic::error(
                "UNKNOWN_DIAGRAM",
                "No diagram type detected.",
                first_line,
            )],
            Ok(Err(Error::UnsupportedDiagram { diagram })) => vec![Diagnostic::error(
                "UNSUPPORTED_DIAGRAM",
                format!("This build of naiad does not draw {diagram} diagrams."),
                first_line,
            )],
            Ok(Err(e)) => vec![Diagnostic::error("INTERNAL", e.to_string(), first_line)],
            Err(_) => vec![Diagnostic::error(
                "INTERNAL",
                "naiad crashed on this diagram; please report it.",
                first_line,
            )],
        };
        // Option warnings are about the options, not this diagram: see `option_warnings`.
        found.retain(|d| {
            !d.code.starts_with("OPTION_")
                && !(d.severity == Severity::Warning && self.allow.contains(&d.code))
        });
        found
    }

    /// The warnings about the options themselves (unknown keys), reported once per run.
    pub fn option_warnings(&self) -> Vec<Diagnostic> {
        self.options
            .unknown_keys()
            .iter()
            .filter(|_| !self.allow.contains("OPTION_UNKNOWN"))
            .map(|key| {
                Diagnostic::warning(
                    "OPTION_UNKNOWN",
                    format!("naiad does not know the option `{key}`; it was ignored."),
                    Range::default(),
                )
            })
            .collect()
    }

    /// Checks a file's text, read as `format`. `dir` is the file's folder, which diagram
    /// files its blocks name are relative to; `read` reads them.
    pub fn document(
        &self,
        src: &str,
        format: Format,
        dir: Option<&Path>,
        read: &mut dyn FnMut(&Path) -> std::io::Result<String>,
    ) -> Checked {
        let mut out = Checked::default();
        for (diagram, block) in extract::blocks(src, format).into_iter().enumerate() {
            out.diagrams += 1;
            out.openings
                .push(Range::new(block.opening.0, block.opening.1));
            let Some(name) = &block.file else {
                for d in self.diagram(&block.text) {
                    out.findings.push(Finding {
                        file: None,
                        diagram,
                        diagnostic: to_host(&block, d),
                    });
                }
                continue;
            };
            let path = dir.map_or_else(|| PathBuf::from(name), |d| d.join(name));
            let opening = Range::new(block.opening.0, block.opening.1);
            match read(&path) {
                Ok(text) => {
                    for d in self.diagram(&text) {
                        out.findings.push(Finding {
                            file: Some(path.clone()),
                            diagram,
                            diagnostic: d,
                        });
                    }
                    out.files.push((path, Some(text)));
                }
                Err(e) => {
                    out.findings.push(Finding {
                        file: None,
                        diagram,
                        diagnostic: Diagnostic::error(
                            "FILE_UNREADABLE",
                            format!("Cannot read the diagram file {}: {e}.", path.display()),
                            opening,
                        ),
                    });
                    out.files.push((path, None));
                }
            }
        }
        out
    }
}

/// `d` with its range moved from the block into the host file.
fn to_host(block: &Block, mut d: Diagnostic) -> Diagnostic {
    d.range = Range::new(block.to_host(d.range.start), block.to_host(d.range.end));
    d
}

/// Counts of errors and warnings.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Counts {
    /// Errors.
    pub errors: usize,
    /// Warnings.
    pub warnings: usize,
}

impl Counts {
    /// Adds a diagnostic.
    pub fn add(&mut self, d: &Diagnostic) {
        match d.severity {
            Severity::Error => self.errors += 1,
            Severity::Warning => self.warnings += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_files(_: &Path) -> std::io::Result<String> {
        Err(std::io::ErrorKind::NotFound.into())
    }

    #[test]
    fn reports_unknown_diagrams_on_the_first_line() {
        let found = Checker::default().diagram("nonsense\nmore");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, "UNKNOWN_DIAGRAM");
        assert_eq!(found[0].range, Range::new(0, 8));
    }

    #[test]
    fn unreadable_diagram_files_are_errors_on_the_directive() {
        let src = "Title\n\n.. mermaid:: missing.mmd\n";
        let checked = Checker::default().document(src, Format::Rst, None, &mut no_files);
        assert_eq!(checked.diagrams, 1);
        let d = &checked.findings[0].diagnostic;
        assert_eq!(d.code, "FILE_UNREADABLE");
        assert_eq!(&src[d.range.start..d.range.end], ".. mermaid:: missing.mmd");
    }

    #[test]
    fn named_files_stay_inside_the_project_and_are_bounded() {
        let base = std::env::temp_dir().join(format!("naiad-named-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("project/docs")).unwrap();
        let base = base.canonicalize().unwrap();
        let root = base.join("project");
        let docs = root.join("docs");
        fs::write(docs.join("flow.mmd"), "pie\n").unwrap();
        fs::write(root.join("up.mmd"), "pie\n").unwrap();
        fs::write(base.join("secret.mmd"), "pie\n").unwrap();
        let big = usize::try_from(MAX_DOCUMENT_BYTES).unwrap() + 1;
        fs::write(docs.join("big.mmd"), "x".repeat(big)).unwrap();
        let files = NamedFiles::new(&root, Some(&docs));
        let err = |name: &str| files.read(&docs.join(name)).unwrap_err().to_string();

        assert_eq!(files.read(&docs.join("flow.mmd")).unwrap(), "pie\n");
        assert_eq!(files.read(&docs.join("../up.mmd")).unwrap(), "pie\n");
        assert!(err("../../secret.mmd").contains("outside the project"));
        let absolute = base.join("secret.mmd");
        assert!(err(absolute.to_str().unwrap()).contains("outside the project"));
        assert!(err("big.mmd").contains("larger than 4 MiB"));
        assert!(err(".").contains("not a regular file"));
        assert_eq!(
            files.read(&docs.join("missing.mmd")).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        #[cfg(unix)]
        {
            let files = NamedFiles::new(Path::new("/"), Some(Path::new("/dev")));
            let e = files.read(Path::new("/dev/zero")).unwrap_err();
            assert!(e.to_string().contains("not a regular file"), "{e}");
        }
        // A document outside the settings root may name files next to it.
        let outside = NamedFiles::new(&docs, Some(&base));
        assert_eq!(outside.read(&base.join("secret.mmd")).unwrap(), "pie\n");
        assert!(outside.read(&root.join("up.mmd")).is_ok());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn allowed_warnings_are_dropped() {
        let mut checker = Checker {
            options: Options::from_json(r#"{"nonsense": 1}"#).unwrap(),
            ..Checker::default()
        };
        assert_eq!(checker.option_warnings().len(), 1);
        checker.allow.insert("OPTION_UNKNOWN".into());
        assert!(checker.option_warnings().is_empty());
    }
}
