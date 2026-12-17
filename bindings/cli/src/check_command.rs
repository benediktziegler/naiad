//! `naiad check`: reads files, folders and standard input, checks every diagram in them and
//! prints what it finds.

use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::cache::{Cache, FileKey, Hit};
use crate::check::{Checked, Counts, NamedFiles, read_bounded};
use crate::extract::Format;
use crate::position::LineIndex;
use crate::report::{self, OutputFormat};
use crate::settings::Settings;
use crate::{EXIT_INVALID_DIAGRAM, EXIT_USAGE};

/// The arguments of `naiad check`.
pub struct Args {
    /// Files and folders; empty or `-` for standard input.
    pub inputs: Vec<PathBuf>,
    /// How to print.
    pub output_format: OutputFormat,
    /// The format of standard input, and of files whose extension says nothing.
    pub lang: Option<Format>,
    /// The name of standard input in output (its extension picks its format).
    pub stdin_filename: Option<PathBuf>,
    /// Render options as JSON or `@path`; replaces the settings file's.
    pub options: Option<String>,
    /// A settings file to use instead of the nearest one.
    pub config: Option<PathBuf>,
    /// Use no settings file.
    pub isolated: bool,
    /// More warning codes not to report.
    pub allow: Vec<String>,
    /// Warnings fail the check.
    pub deny_warnings: bool,
    /// No summary line.
    pub quiet: bool,
    /// Do not read or write the cache.
    pub no_cache: bool,
    /// Where the cache lives, instead of the settings' `cache-dir`.
    pub cache_dir: Option<PathBuf>,
}

/// Files to check larger than this are reported unreadable rather than read.
const MAX_INPUT_BYTES: u64 = 64 * 1024 * 1024;

/// A file to check.
struct Input {
    /// Its name in output.
    name: String,
    /// Its path; `None` for standard input.
    path: Option<PathBuf>,
    format: Format,
}

/// Runs `naiad check` and returns the exit code.
pub fn run(args: Args) -> u8 {
    let cwd = std::env::current_dir().unwrap_or_default();
    let settings = if args.isolated {
        Ok(Settings::defaults(cwd.clone()))
    } else if let Some(path) = &args.config {
        Settings::load(path)
    } else {
        Settings::discover(&cwd)
    };
    let mut settings = match settings {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: invalid settings: {e}");
            return EXIT_USAGE;
        }
    };
    if let Some(options) = args.options.as_deref() {
        match crate::parse_options(Some(options)) {
            Ok(o) => settings.checker.options = o,
            Err(code) => return code,
        }
    }
    settings.checker.allow.extend(args.allow.iter().cloned());
    settings.deny_warnings |= args.deny_warnings;

    let mut out = io::stdout().lock();
    let mut counts = Counts::default();
    let mut failed_io = false;
    let mut print = |line: String| {
        // A closed standard output (`naiad check | head`) leaves nothing to report to.
        let _ = writeln!(out, "{line}");
    };
    for d in settings.checker.option_warnings() {
        counts.add(&d);
        print(report::option_warning(args.output_format, &d));
    }

    let (inputs, mut missing) = collect(&args, &settings);
    let cache_dir = args
        .cache_dir
        .clone()
        .or_else(|| std::env::var_os("NAIAD_CACHE_DIR").map(PathBuf::from))
        .unwrap_or_else(|| settings.cache_dir.clone());
    let mut cache = (!args.no_cache).then(|| Cache::open(&cache_dir, &settings));
    let mut diagrams = 0;
    // Files are checked a chunk at a time, on as many threads as the machine has, and printed
    // in order once their chunk is done; a chunk bounds what is held before it is printed.
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    for chunk in inputs.chunks(threads * CHUNK_PER_THREAD) {
        // Cache hits first: looking one up reads the file, but checks nothing.
        let hits: Vec<Option<Hit>> = chunk
            .iter()
            .map(|input| match (cache.as_mut(), &input.path) {
                (Some(cache), Some(path)) => cache.get(path, input.format),
                _ => None,
            })
            .collect();
        let todo: Vec<&Input> = chunk
            .iter()
            .zip(&hits)
            .filter(|(input, hit)| hit.is_none() && input.path.is_some())
            .map(|(input, _)| input)
            .collect();
        let mut fresh = check_files(&todo, &settings, threads).into_iter();
        for (input, hit) in chunk.iter().zip(hits) {
            if let (Some(hit), Some(path)) = (hit, &input.path) {
                diagrams += print_hit(
                    hit,
                    path,
                    input,
                    &settings,
                    args.output_format,
                    &mut print,
                    &mut counts,
                );
                continue;
            }
            let Fresh { key, text, checked } = match input.path {
                Some(_) => fresh.next().expect("one result per file checked"),
                None => check_file(input, &settings),
            };
            let text = match text {
                Ok(t) => t,
                Err(e) => {
                    failed_io = true;
                    print(report::unreadable(args.output_format, &input.name, &e));
                    continue;
                }
            };
            diagrams += checked.diagrams;
            if let (Some(cache), Some(path)) = (cache.as_mut(), &input.path) {
                cache.set(path, key, input.format, &checked);
            }
            print_checked(
                &checked,
                input,
                &text,
                args.output_format,
                &mut |line| {
                    print(line);
                },
                &mut counts,
            );
        }
    }
    if let Some(cache) = cache
        && let Err(e) = cache.persist()
        && !args.quiet
    {
        eprintln!("warning: {e}");
    }
    for (name, e) in missing.drain(..) {
        failed_io = true;
        print(report::unreadable(args.output_format, &name, &e));
    }
    if !args.quiet {
        let files = inputs.len();
        eprintln!(
            "{files} file{}, {diagrams} diagram{}: {} error{}, {} warning{}",
            plural(files),
            plural(diagrams),
            counts.errors,
            plural(counts.errors),
            counts.warnings,
            plural(counts.warnings),
        );
    }
    if failed_io {
        EXIT_USAGE
    } else if counts.errors > 0 || (settings.deny_warnings && counts.warnings > 0) {
        EXIT_INVALID_DIAGRAM
    } else {
        0
    }
}

/// Files a chunk holds per thread (see [`run`]).
const CHUNK_PER_THREAD: usize = 16;

/// A file read and checked.
struct Fresh {
    /// Its size and time before it was read, for the cache.
    key: Option<FileKey>,
    /// Its text, or why it could not be read.
    text: io::Result<String>,
    /// What the check found (nothing when the file could not be read).
    checked: Checked,
}

/// Reads and checks one file, or standard input.
fn check_file(input: &Input, settings: &Settings) -> Fresh {
    let key = input.path.as_deref().and_then(FileKey::of);
    let text = match &input.path {
        None => {
            let mut s = String::new();
            io::stdin().read_to_string(&mut s).map(|_| s)
        }
        Some(p) => read_bounded(p, MAX_INPUT_BYTES),
    };
    let checked = match &text {
        Ok(text) => {
            let dir = input.path.as_deref().and_then(Path::parent);
            let files = NamedFiles::new(&settings.root, dir);
            settings
                .checker
                .document(text, input.format, dir, &mut |p| files.read(p))
        }
        Err(_) => Checked::default(),
    };
    Fresh { key, text, checked }
}

/// Reads and checks `inputs` on up to `threads` threads, and returns the results in order.
/// Each check is independent and deterministic, so the results do not depend on the threads.
fn check_files(inputs: &[&Input], settings: &Settings, threads: usize) -> Vec<Fresh> {
    let threads = threads.min(inputs.len());
    if threads <= 1 {
        return inputs.iter().map(|i| check_file(i, settings)).collect();
    }
    let next = AtomicUsize::new(0);
    let mut done: Vec<(usize, Fresh)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                std::thread::Builder::new()
                    .stack_size(crate::STACK_SIZE)
                    .spawn_scoped(scope, || {
                        let mut done = Vec::new();
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            let Some(input) = inputs.get(i) else {
                                return done;
                            };
                            done.push((i, check_file(input, settings)));
                        }
                    })
                    .expect("start a check thread")
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, f)| f).collect()
}

/// Prints a cached file's findings and returns how many diagrams it holds.
fn print_hit(
    hit: Hit,
    path: &Path,
    input: &Input,
    settings: &Settings,
    format: OutputFormat,
    print: &mut dyn FnMut(String),
    counts: &mut Counts,
) -> usize {
    let mut checked = hit.checked;
    // Read what the findings are in, to print their lines and columns.
    let text = if checked.findings.iter().any(|f| f.file.is_none()) {
        read_bounded(path, MAX_INPUT_BYTES).unwrap_or_default()
    } else {
        String::new()
    };
    let files = NamedFiles::new(&settings.root, path.parent());
    for (p, t) in &mut checked.files {
        if checked.findings.iter().any(|f| f.file.as_ref() == Some(p)) {
            *t = files.read(p).ok();
        }
    }
    print_checked(&checked, input, &text, format, print, counts);
    checked.diagrams
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// Prints a file's findings in source order.
fn print_checked(
    checked: &Checked,
    input: &Input,
    text: &str,
    format: OutputFormat,
    print: &mut dyn FnMut(String),
    counts: &mut Counts,
) {
    let documentation = input.format != Format::Mermaid;
    // One line index per source, however many findings it has.
    let index = LineIndex::new(text);
    let files: Vec<LineIndex<'_>> = checked
        .files
        .iter()
        .map(|(_, t)| LineIndex::new(t.as_deref().unwrap_or("")))
        .collect();
    let empty = LineIndex::new("");
    for f in &checked.findings {
        counts.add(&f.diagnostic);
        let diagram = documentation.then_some(f.diagram);
        match &f.file {
            None => print(report::finding(
                format,
                &input.name,
                &index,
                &f.diagnostic,
                diagram,
            )),
            Some(path) => {
                let src = checked
                    .files
                    .iter()
                    .position(|(p, _)| p == path)
                    .map_or(&empty, |i| &files[i]);
                print(report::finding(
                    format,
                    &path.display().to_string(),
                    src,
                    &f.diagnostic,
                    None,
                ));
            }
        }
    }
}

/// The files to check, in order, and the paths that do not exist.
fn collect(args: &Args, settings: &Settings) -> (Vec<Input>, Vec<(String, io::Error)>) {
    let mut inputs = Vec::new();
    let mut missing = Vec::new();
    let mut seen = BTreeSet::new();
    let stdin_only = args.inputs.is_empty();
    for arg in args
        .inputs
        .iter()
        .map(PathBuf::as_path)
        .chain(stdin_only.then_some(Path::new("-")))
    {
        if arg.as_os_str() == "-" {
            let name = args
                .stdin_filename
                .as_deref()
                .map_or_else(|| "<stdin>".to_owned(), |p| p.display().to_string());
            let format = args
                .lang
                .or_else(|| {
                    args.stdin_filename
                        .as_deref()
                        .and_then(|p| settings.format_of(p))
                })
                .unwrap_or(Format::Mermaid);
            inputs.push(Input {
                name,
                path: None,
                format,
            });
            continue;
        }
        if arg.is_dir() {
            let mut found = Vec::new();
            let walk = ignore::WalkBuilder::new(arg)
                .require_git(false)
                .sort_by_file_path(Ord::cmp)
                .build();
            for entry in walk.flatten() {
                let path = entry.path();
                let absolute = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
                if entry.file_type().is_some_and(|t| t.is_file()) && settings.walks(&absolute) {
                    found.push(path.to_path_buf());
                }
            }
            for path in found {
                push_file(&mut inputs, &mut seen, path, settings, args.lang);
            }
        } else if arg.exists() {
            push_file(
                &mut inputs,
                &mut seen,
                arg.to_path_buf(),
                settings,
                args.lang,
            );
        } else {
            missing.push((
                arg.display().to_string(),
                io::Error::from(io::ErrorKind::NotFound),
            ));
        }
    }
    (inputs, missing)
}

fn push_file(
    inputs: &mut Vec<Input>,
    seen: &mut BTreeSet<PathBuf>,
    path: PathBuf,
    settings: &Settings,
    lang: Option<Format>,
) {
    let key = path.canonicalize().unwrap_or_else(|_| path.clone());
    if !seen.insert(key) {
        return;
    }
    let format = settings
        .format_of(&path)
        .or(lang)
        .unwrap_or(Format::Mermaid);
    inputs.push(Input {
        name: path.display().to_string(),
        path: Some(path),
        format,
    });
}
