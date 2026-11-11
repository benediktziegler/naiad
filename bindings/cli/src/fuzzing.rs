//! What the `docs` fuzz target runs (`fuzz/fuzz_targets/docs.rs`); not a public API.
//!
//! Extracts the diagrams of `src` read as every documentation format, checks them as
//! `naiad check` does (with diagram files unreadable), and highlights `src` with every
//! grammar, failing on a panic or on a result that breaks what the reports and the language
//! server rely on: offsets outside the source or inside a character, runs out of order.

use std::io;
use std::sync::OnceLock;

use crate::check::Checker;
use crate::extract::{self, Format};
use crate::highlight::{self, Grammar};

/// Runs the checks on `src`.
///
/// # Panics
///
/// When a result is inconsistent.
pub fn document(src: &str) {
    let inside = |o: usize| o <= src.len() && src.is_char_boundary(o);
    let checker = Checker::default();
    for format in Format::ALL {
        for block in extract::blocks(src, format) {
            let (a, b) = block.opening;
            assert!(
                a <= b && inside(a) && inside(b),
                "{format:?}: opening {a}..{b}"
            );
            for (at, _) in block.text.char_indices().chain([(block.text.len(), ' ')]) {
                let host = block.to_host(at);
                assert!(inside(host), "{format:?}: {at} in the block is {host}");
            }
        }
        let checked = checker.document(src, format, None, &mut |_| {
            Err(io::ErrorKind::NotFound.into())
        });
        for f in checked.findings.iter().filter(|f| f.file.is_none()) {
            let r = f.diagnostic.range;
            assert!(
                r.start <= r.end && inside(r.start) && inside(r.end),
                "{format:?}: {r:?}"
            );
        }
    }
    // Compiled once: compiling the grammars takes longer than running them.
    static GRAMMARS: OnceLock<Vec<(String, Grammar)>> = OnceLock::new();
    let grammars = GRAMMARS.get_or_init(|| {
        highlight::ids()
            .into_iter()
            .filter_map(|id| Grammar::of(&id).map(|g| (id, g)))
            .collect()
    });
    for (id, grammar) in grammars {
        let mut last = 0;
        for run in highlight::runs(grammar, src) {
            assert!(last <= run.start && run.start < run.end, "{id}: {run:?}");
            assert!(inside(run.start) && inside(run.end), "{id}: {run:?}");
            assert!(!src[run.start..run.end].contains('\n'), "{id}: {run:?}");
            last = run.end;
        }
    }
}
