//! Mutation regression test: every corpus input (and every experimental diagram's case), mangled in
//! deterministic ways, must render (as SVG and as text) or fail with an [`naiad::Error`], never
//! panic, and finish quickly. Upstream defines no output
//! for these inputs, so only the absence of panics and hangs is checked.
//!
//! The mutations come from a fixed-seed generator, so a failure names a case that reproduces.
//! `NAIAD_MUTATIONS=<n>` raises the number of mutants per input (default 50).

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A small xorshift generator: deterministic, no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Fragments that stress lexers, parsers and limits.
const FRAGMENTS: &[&str] = &[
    "\n",
    " ",
    "\t",
    "\r\n",
    "-->",
    "---",
    ":::",
    "%%",
    "%%{init: {}}%%",
    "\"",
    "'",
    "`",
    "[",
    "]",
    "(",
    ")",
    "{",
    "}",
    "<",
    ">",
    "|",
    ";",
    ":",
    ",",
    "&",
    "#",
    "\\",
    "subgraph",
    "end",
    "click",
    "style",
    "classDef",
    "loop",
    "alt",
    "else",
    "opt",
    "par",
    "note",
    "participant",
    "accTitle:",
    "accDescr {",
    "<br/>",
    "javascript:",
    "1e308",
    "-0",
    "NaN",
    "\u{0}",
    "\u{feff}",
    "\u{1F600}",
    "é",
    "\u{202e}",
    "after ",
    "until ",
    "excludes weekends",
    "dateFormat X",
    "99999y",
    "tickInterval 1millisecond",
];

fn mutate(src: &str, rng: &mut Rng) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = chars.clone();
    for _ in 0..1 + rng.below(4) {
        let at = rng.below(out.len() + 1);
        match rng.below(6) {
            // Truncate.
            0 => out.truncate(at),
            // Delete a span.
            1 => {
                let end = (at + 1 + rng.below(8)).min(out.len());
                if at < end {
                    out.drain(at..end);
                }
            }
            // Insert a fragment.
            2 | 3 => {
                let f = FRAGMENTS[rng.below(FRAGMENTS.len())];
                out.splice(at..at, f.chars());
            }
            // Duplicate a span, which deepens nesting and grows lists.
            4 => {
                let end = (at + 1 + rng.below(40)).min(out.len());
                if at < end {
                    let span: Vec<char> = out[at..end].to_vec();
                    for _ in 0..1 + rng.below(3) {
                        out.splice(at..at, span.iter().copied());
                    }
                }
            }
            // Swap in a character from elsewhere in the source.
            _ => {
                if at < out.len() && !chars.is_empty() {
                    out[at] = chars[rng.below(chars.len())];
                }
            }
        }
    }
    out.into_iter().collect()
}

/// The corpus and the experimental diagrams' cases.
fn corpus() -> Vec<PathBuf> {
    let conformance = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
    let roots = [
        conformance.join("corpus"),
        conformance.join("experimental/cases"),
    ];
    let mut files = Vec::new();
    for dir in roots.iter().flat_map(|root| fs::read_dir(root).unwrap()) {
        let dir = dir.unwrap().path();
        if !dir.is_dir() {
            continue;
        }
        for f in fs::read_dir(&dir).unwrap() {
            let f = f.unwrap().path();
            if f.extension().is_some_and(|e| e == "mmd") {
                files.push(f);
            }
        }
    }
    files.sort();
    files
}

#[test]
fn mutated_corpus_never_panics() {
    let per_input: usize = std::env::var("NAIAD_MUTATIONS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(50);
    // Generous: a debug build on a slow CI machine. Release renders take milliseconds.
    let limit = Duration::from_secs(10);
    let options = naiad::Options::default();
    let ascii = naiad::Options::from_json(r#"{"ascii": {"charset": "ascii", "maxWidth": 30}}"#)
        .expect("valid options");
    let mut failures = Vec::new();
    let mut renders = 0;
    for (i, path) in corpus().iter().enumerate() {
        let src = fs::read_to_string(path).unwrap();
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (i as u64 + 1));
        for m in 0..per_input {
            let mutant = mutate(&src, &mut rng);
            let start = Instant::now();
            let result = catch_unwind(AssertUnwindSafe(|| {
                let _ = naiad::render_with_warnings(&mutant, &options);
                let _ = naiad::render_ascii_with_warnings(&mutant, &ascii);
                let _ = naiad::detect(&mutant);
            }));
            renders += 1;
            let name = format!("{} mutant {m}", path.display());
            if result.is_err() {
                failures.push(format!("{name} panicked on {mutant:?}"));
            } else if start.elapsed() > limit {
                failures.push(format!("{name} took {:?} on {mutant:?}", start.elapsed()));
            }
        }
    }
    assert!(renders > 0, "no corpus inputs found");
    assert!(
        failures.is_empty(),
        "{} of {renders} mutants failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
