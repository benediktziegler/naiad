// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/ascii/measurer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Upstream bases its cell text measuring on mermaid-ascii (https://github.com/AlexanderGrooff/mermaid-ascii,
// commit 5a9df15), Copyright (c) 2023 Alexander Grooff, MIT License (see THIRD_PARTY_NOTICES).

//! Text in character cells: grapheme clusters and their widths, and the cell measurer the
//! layout runs with for text output.

use unicode_segmentation::UnicodeSegmentation;

use super::tables::{EMOJI, ZERO};
use crate::text::{Font, Measurer, Style, VerticalMetrics};

fn in_table(table: &[(u32, u32)], cp: u32) -> bool {
    table
        .binary_search_by(|&(lo, hi)| {
            if hi < cp {
                std::cmp::Ordering::Less
            } else if lo > cp {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

// East Asian Wide and Fullwidth ranges, by the cluster's first code point.
const WIDE: &[(u32, u32)] = &[
    (0x1100, 0x115F),
    (0x2329, 0x2329),
    (0x232A, 0x232A),
    (0x2E80, 0x303E),
    (0x3041, 0x33FF),
    (0x3400, 0x4DBF),
    (0x4E00, 0x9FFF),
    (0xA000, 0xA4CF),
    (0xA960, 0xA97F),
    (0xAC00, 0xD7A3),
    (0xF900, 0xFAFF),
    (0xFE10, 0xFE19),
    (0xFE30, 0xFE6F),
    (0xFF00, 0xFF60),
    (0xFFE0, 0xFFE6),
    (0x16FE0, 0x16FE4),
    (0x17000, 0x18CFF),
    (0x1B000, 0x1B2FF),
    (0x1F200, 0x1F2FF),
    (0x20000, 0x3FFFD),
];

/// Width in cells of one grapheme cluster: 0 for marks, controls and format characters alone,
/// 2 for emoji and East Asian wide characters, 1 otherwise.
pub fn grapheme_width(cluster: &str) -> usize {
    if cluster.is_empty() || cluster.chars().all(|c| in_table(ZERO, c as u32)) {
        return 0;
    }
    let wide = cluster.chars().any(|c| in_table(EMOJI, c as u32))
        || cluster
            .chars()
            .next()
            .is_some_and(|c| in_table(WIDE, c as u32));
    if wide { 2 } else { 1 }
}

/// A grapheme cluster and its width in cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grapheme<'a> {
    /// The cluster.
    pub text: &'a str,
    /// Its width in cells.
    pub width: usize,
}

/// `text` split into grapheme clusters with their widths.
pub fn graphemes(text: &str) -> Vec<Grapheme<'_>> {
    text.graphemes(true)
        .map(|g| Grapheme {
            text: g,
            width: grapheme_width(g),
        })
        .collect()
}

/// Width of one line of text in cells.
pub fn cell_width(text: &str) -> usize {
    // Printable ASCII and box drawing (the bulk of text output) never join into clusters
    // (Grapheme_Cluster_Break=Other, rule GB999), so each character is its own cluster: skip
    // the segmentation, which dominates very large drawings.
    if text
        .chars()
        .all(|c| matches!(c, ' '..='~' | '\u{2500}'..='\u{257F}'))
    {
        static WIDTHS: std::sync::OnceLock<[u8; 0x80 + 0x80]> = std::sync::OnceLock::new();
        let widths = WIDTHS.get_or_init(|| {
            let mut w = [0u8; 0x100];
            let mut buf = [0u8; 4];
            for (i, c) in (' '..='~').chain('\u{2500}'..='\u{257F}').enumerate() {
                w[i] = grapheme_width(c.encode_utf8(&mut buf)) as u8;
            }
            w
        });
        return text
            .chars()
            .map(|c| {
                let i = if c <= '~' {
                    c as usize - 0x20
                } else {
                    c as usize - 0x2500 + 0x5F
                };
                usize::from(widths[i])
            })
            .sum();
    }
    text.graphemes(true).map(grapheme_width).sum()
}

/// Measures in cells, ignoring the font: each label line is one row.
#[derive(Debug, Clone, Copy, Default)]
pub struct CellMeasurer;

impl Measurer for CellMeasurer {
    fn id(&self) -> &str {
        "cell"
    }

    fn width(&self, text: &str, _font: &Font, _style: Style) -> f64 {
        cell_width(text) as f64
    }

    fn metrics(&self, _font: &Font) -> VerticalMetrics {
        VerticalMetrics {
            ascent: 1.0,
            descent: 0.0,
            line_height: 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fast_path_measures_as_the_clusters_do() {
        let simple: String = (' '..='~').chain('\u{2500}'..='\u{257F}').collect();
        let slow = |t: &str| t.graphemes(true).map(grapheme_width).sum::<usize>();
        assert_eq!(cell_width(&simple), slow(&simple));
        for c in simple.chars() {
            let t = format!("{c}{c}x");
            assert_eq!(cell_width(&t), slow(&t), "{t:?}");
        }
        // Anything else takes the cluster path.
        assert_eq!(cell_width("e\u{301}│"), 2);
        assert_eq!(cell_width("日本"), 4);
    }
}
