// Generated from @mermaid-js/core 13.0.0-beta.6, `src/text/metrics.ts`, which upstream
// generates from font files with `tools/gen-metrics`. Do not edit by hand.
//
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License.
// See THIRD_PARTY_NOTICES at the repository root.

//! Embedded advance-width tables used by the deterministic [`TableMeasurer`](super::TableMeasurer).

/// One font face's vertical metrics and packed advance widths.
///
/// Vertical metrics are thousandths of an em (from `hhea`). `regular` and `bold` hold the
/// advance widths for U+0020..=U+007E followed by U+00A0..=U+00FF, two base-36 digits each.
pub(crate) struct Face {
    pub name: &'static str,
    pub ascent: u16,
    pub descent: u16,
    pub line_gap: u16,
    pub regular: &'static str,
    pub bold: &'static str,
}

pub(crate) static FACES: &[Face] = &[
    Face {
        name: "arimo",
        ascent: 905,
        descent: 212,
        line_gap: 33,
        regular: "7q7q9vfgfgopij5b9999atg87q997q7qfgfgfgfgfgfgfgfgfgfg7q7qg8g8g8fgs7ijijk2k2ijgzlmk27qdwijfgn5k2lmijlmk2ijgzk2ijq8ijijgz7q7q7qd1fg99fgfgdwfgfg7qfgfg6666dw66n5fgfgfgfg99dw7qfgdwk2dwdwdw9a789ag87q99fgfgfgfg78fg99khaafgg800khfcb4f9999999g0ex999999a5fgn6n6n6gzijijijijijijrsk2ijijijij7q7q7q7qk2k2lmlmlmlmlmg8lmk2k2k2k2ijijgzfgfgfgfgfgfgopdwfgfgfgfg7q7q7q7qfgfgfgfgfgfgfgf9gzfgfgfgfgdwfgdw",
        bold: "7q99d6fgfgopk26m9999atg87q997q7qfgfgfgfgfgfgfgfgfgfg9999g8g8g8gzr3k2k2k2k2ijgzlmk27qfgk2gzn5k2lmijlmk2ijgzk2ijq8ijijgz997q99g8fg99fggzfggzfg99gzgz7q7qfg7qopgzgzgzgzatfg99gzfglmfgfgdwat7satg87q99fgfgfgfg7sfg99khaafgg800khfcb4f9999999gofg999999a5fgn6n6n6gzk2k2k2k2k2k2rsk2ijijijij7q7q7q7qk2k2lmlmlmlmlmg8lmk2k2k2k2ijijgzfgfgfgfgfgfgopfgfgfgfgfg7q7q7q7qgzgzgzgzgzgzgzf9gzgzgzgzgzfggzfg",
    },
    Face {
        name: "courier new",
        ascent: 833,
        descent: 300,
        line_gap: 0,
        regular: "gogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogo00gogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogo",
        bold: "gogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogo00gogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogogo",
    },
];
