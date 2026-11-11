//! `naiad check` and `naiad lsp` on documentation files: Mermaid blocks extracted from
//! Markdown, reStructuredText, AsciiDoc and Org, checked, and highlighted with every Monarch
//! grammar (see `naiad_cli::fuzzing`). Input: a document.
#![no_main]

use naiad_fuzz::{libfuzzer_sys::fuzz_target, source};

fuzz_target!(|data: &[u8]| {
    naiad_cli::fuzzing::document(&source(data));
});
