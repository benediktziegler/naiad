//! Mermaid 12's markdown labels: marked's lexer and `markdownToHTML` (`naiad-marked`), with
//! a small work budget so that running out of it is exercised too, and the label HTML
//! pipeline (`naiad_marked::html`) on both the source and marked's HTML.
#![no_main]

use naiad_marked::html;

naiad_fuzz::libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let src = naiad_fuzz::source(data);
    let mut marked = naiad_marked::Marked::new(200_000);
    let clean = html::purify(&src);
    let markup = marked.to_html(&clean, true).unwrap_or(clean);
    let _ = html::to_label(&html::purify(&html::replace_icons(&markup)));
    let _ = html::to_label(&src);
    let _ = marked.to_html(&src, false);
});
