// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/text/measurer.ts` and `src/text/table.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License.
// The table measurer is based on Pele's metricsMeasurer (https://github.com/obsidianmd/pele),
// Copyright (c) 2026 kepano. MIT License. See THIRD_PARTY_NOTICES.

//! The [`Measurer`] interface and the deterministic [`TableMeasurer`].

use std::sync::OnceLock;

use super::fonts::{family_name, family_names};
use super::metrics::{FACES, Face};

/// Style flags for a text run, as a bit set. Italic, underline and strike-through do not
/// change table widths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Style(pub u8);

impl Style {
    /// No style.
    pub const NONE: Style = Style(0);
    /// Bold.
    pub const BOLD: Style = Style(1);
    /// Italic.
    pub const ITALIC: Style = Style(2);
    /// Monospace.
    pub const MONO: Style = Style(4);
    /// Subscript.
    pub const SUB: Style = Style(8);
    /// Superscript.
    pub const SUP: Style = Style(16);
    /// Underline.
    pub const UNDERLINE: Style = Style(32);
    /// Strike-through.
    pub const STRIKE: Style = Style(64);

    /// Whether every flag of `other` is set.
    pub const fn has(self, other: Style) -> bool {
        self.0 & other.0 == other.0 && other.0 != 0
    }
}

impl std::ops::BitOr for Style {
    type Output = Style;
    fn bitor(self, rhs: Style) -> Style {
        Style(self.0 | rhs.0)
    }
}

/// Sub- and superscript text is measured at the size divided by this (CSS `smaller`).
pub const SMALLER: f64 = 1.2;

/// The font a label is measured and drawn in.
#[derive(Debug, Clone, PartialEq)]
pub struct Font {
    /// A CSS `font-family` stack.
    pub family: String,
    /// Size in px.
    pub size: f64,
    /// CSS weight (400 normal, 700 bold).
    pub weight: u16,
}

/// A font's vertical metrics in px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VerticalMetrics {
    /// Ascent above the baseline.
    pub ascent: f64,
    /// Descent below the baseline.
    pub descent: f64,
    /// Distance between baselines.
    pub line_height: f64,
}

/// Measures text. Implement it to plug in real font shaping; the default is [`TableMeasurer`].
pub trait Measurer {
    /// A stable id for the measurer (upstream: `table`, `canvas`).
    fn id(&self) -> &str;
    /// The advance width of `text` in px.
    fn width(&self, text: &str, font: &Font, style: Style) -> f64;
    /// The font's vertical metrics in px.
    fn metrics(&self, font: &Font) -> VerticalMetrics;
}

const FALLBACK: &str = "arial";
const SPACE: u32 = 0x20;
const ASCII_MAX: u32 = 0x7f;
const LATIN1_MAX: u32 = 0xff;
/// Table index of U+00A0: the printable ASCII entries come first.
const LATIN1_AT: u32 = ASCII_MAX - SPACE;

struct Unpacked {
    regular: Vec<u16>,
    bold: Vec<u16>,
    regular_default: u32,
    bold_default: u32,
    /// Ascent, descent and line height in thousandths of an em.
    vertical: [u32; 3],
}

fn unpack(packed: &str) -> Vec<u16> {
    packed
        .as_bytes()
        .chunks(2)
        .map(|pair| {
            let s = std::str::from_utf8(pair).expect("tables are ASCII");
            u16::from_str_radix(s, 36).expect("tables are base 36")
        })
        .collect()
}

/// The mean advance of `a`..=`z`, used for characters the table lacks.
fn mean_lower(table: &[u16]) -> u32 {
    let sum: u32 = (0x61..=0x7a).map(|c| u32::from(table[c - 0x20])).sum();
    (f64::from(sum) / 26.0).round() as u32
}

fn faces() -> &'static [(&'static str, Unpacked)] {
    static CELL: OnceLock<Vec<(&'static str, Unpacked)>> = OnceLock::new();
    CELL.get_or_init(|| {
        FACES
            .iter()
            .map(|f: &Face| {
                let regular = unpack(f.regular);
                let bold = unpack(f.bold);
                let unpacked = Unpacked {
                    regular_default: mean_lower(&regular),
                    bold_default: mean_lower(&bold),
                    regular,
                    bold,
                    vertical: [
                        u32::from(f.ascent),
                        u32::from(f.descent),
                        u32::from(f.ascent) + u32::from(f.descent) + u32::from(f.line_gap),
                    ],
                };
                (f.name, unpacked)
            })
            .collect()
    })
}

/// Names measured with the Courier New row (D644): Courier, the generic monospace families, and
/// the monospace fonts whose advance is within 1% of Courier New's 600/1000 em.
const MONO_ALIASES: &[&str] = &[
    "courier",
    "monospace",
    "ui-monospace",
    "andale mono",
    "dejavu sans mono",
    "liberation mono",
    "menlo",
    "monaco",
    "pt mono",
];

/// The built-in face for a family name (lower case), through the monospace aliases.
fn face(name: &str) -> Option<&'static Unpacked> {
    let name = if MONO_ALIASES.contains(&name) {
        "courier new"
    } else {
        name
    };
    faces().iter().find(|(n, _)| *n == name).map(|(_, f)| f)
}

fn face_for(stack: &str) -> &'static Unpacked {
    // The usual stack is ASCII: match it without building `family_names`.
    let found = if stack.is_ascii() {
        stack
            .split(',')
            .find_map(|name| face(&family_name(name).trim().to_ascii_lowercase()))
    } else {
        family_names(stack).iter().find_map(|name| face(name))
    };
    found
        .or_else(|| face(FALLBACK))
        .expect("the fallback face is embedded")
}

fn is_wide(c: u32) -> bool {
    (0x1100..=0x115f).contains(&c)
        || (0x2e80..=0xa4cf).contains(&c)
        || (0xac00..=0xd7a3).contains(&c)
        || (0xf900..=0xfaff).contains(&c)
        || (0xfe30..=0xfe4f).contains(&c)
        || (0xff00..=0xff60).contains(&c)
        || (0xffe0..=0xffe6).contains(&c)
        // Upstream counts UTF-16 code units: an astral character (emoji, CJK extensions) is a
        // high surrogate, one em, and a low surrogate, nothing.
        || c > 0xffff
}

fn is_zero_width(c: u32) -> bool {
    c < 0x20
        || (0x7f..0xa0).contains(&c)
        || c == 0xad
        || (0x300..=0x36f).contains(&c)
        || (0x200b..=0x200f).contains(&c)
        || (0xfe00..=0xfe0f).contains(&c)
        || c == 0xfeff
}

/// Sums advance widths from tables embedded in the crate (Trebuchet MS, Verdana and Arial,
/// regular and bold, ASCII and Latin-1). Other characters count as the mean lower-case
/// advance, or one em for wide (CJK, emoji) ones. A family that is not in the tables is
/// measured as Arial.
#[derive(Debug, Clone, Copy, Default)]
pub struct TableMeasurer;

impl Measurer for TableMeasurer {
    fn id(&self) -> &str {
        "table"
    }

    fn width(&self, text: &str, font: &Font, style: Style) -> f64 {
        let mono = style.has(Style::MONO);
        let size = if style.has(Style::SUB) || style.has(Style::SUP) {
            font.size / SMALLER
        } else {
            font.size
        };
        let f = face_for(&font.family);
        let bold = style.has(Style::BOLD) || font.weight >= 600;
        let (table, other) = if bold {
            (&f.bold, f.bold_default)
        } else {
            (&f.regular, f.regular_default)
        };
        let at = |i: u32| table.get(i as usize).map_or(other, |w| u32::from(*w));
        let mut units: u64 = 0;
        for ch in text.chars() {
            let c = u32::from(ch);
            let w = if (SPACE..ASCII_MAX).contains(&c) {
                if mono { 600 } else { at(c - SPACE) }
            } else if is_zero_width(c) {
                0
            } else if is_wide(c) {
                if mono { 1200 } else { 1000 }
            } else if mono {
                600
            } else if c <= LATIN1_MAX {
                at(c - 0xa0 + LATIN1_AT)
            } else {
                other
            };
            units += u64::from(w);
        }
        (units as f64 * size) / 1000.0
    }

    fn metrics(&self, font: &Font) -> VerticalMetrics {
        let [ascent, descent, line_height] = face_for(&font.family).vertical;
        VerticalMetrics {
            ascent: f64::from(ascent) * font.size / 1000.0,
            descent: f64::from(descent) * font.size / 1000.0,
            line_height: f64::from(line_height) * font.size / 1000.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arial(size: f64) -> Font {
        Font {
            family: "\"Recursive Variable\", arial, sans-serif".into(),
            size,
            weight: 400,
        }
    }

    #[test]
    fn tables_unpack_to_191_entries() {
        for (name, f) in faces() {
            assert_eq!(f.regular.len(), 191, "{name}");
            assert_eq!(f.bold.len(), 191, "{name}");
        }
    }

    #[test]
    fn unknown_family_falls_back_to_arial() {
        let m = TableMeasurer;
        let v = m.metrics(&arial(17.0));
        assert!((v.ascent - 15.385).abs() < 1e-9);
        assert!((v.line_height - 19.55).abs() < 1e-9);
        // Arial's space is 278 units, `A` 667.
        assert!((m.width(" A", &arial(1000.0), Style::NONE) - 945.0).abs() < 1e-9);
    }

    #[test]
    fn wide_and_zero_width() {
        let m = TableMeasurer;
        let f = arial(1000.0);
        assert_eq!(m.width("\u{4e2d}", &f, Style::NONE), 1000.0);
        assert_eq!(m.width("\u{1f600}", &f, Style::NONE), 1000.0);
        assert_eq!(m.width("\u{200b}\u{feff}", &f, Style::NONE), 0.0);
        assert_eq!(m.width("ab", &f, Style::MONO), 1200.0);
    }
}
