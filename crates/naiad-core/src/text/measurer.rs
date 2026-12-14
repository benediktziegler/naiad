// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/text/measurer.ts` and `src/text/table.ts`,
// 13.0.0-beta.6 (the sans table is Arimo's, glyphs are measured as one, D895, D901).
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

/// The sans table, read from Arimo (D895): the fallback for a family with no table.
const SANS_FACE: &str = "arimo";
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

/// Names measured with Arimo's row, which has Arial's advances (D895, D897): Arial, Liberation
/// Sans and Helvetica.
const SANS_ALIASES: &[&str] = &["arial", "liberation sans", "helvetica"];

/// The built-in face for a family name (lower case), through the aliases.
fn face(name: &str) -> Option<&'static Unpacked> {
    let name = if MONO_ALIASES.contains(&name) {
        "courier new"
    } else if SANS_ALIASES.contains(&name) {
        SANS_FACE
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
        .or_else(|| face(SANS_FACE))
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
}

const ZWJ: u32 = 0x200d;
const VS16: u32 = 0xfe0f;
const KEYCAP: u32 = 0x20e3;

fn is_regional(cp: u32) -> bool {
    (0x1f1e6..=0x1f1ff).contains(&cp)
}

fn is_tone(cp: u32) -> bool {
    (0x1f3fb..=0x1f3ff).contains(&cp)
}

/// The symbols (♀ ⚕ ❤ ✈ ☝) that emoji sequences use.
fn is_symbol(cp: u32) -> bool {
    (0x2100..=0x2bff).contains(&cp)
}

/// An emoji: a pictograph (astral, neither half a flag nor a skin tone), or one of the symbols.
fn is_emoji(cp: u32) -> bool {
    ((0x1f000..=0x1ffff).contains(&cp) && !is_regional(cp) && !is_tone(cp)) || is_symbol(cp)
}

/// The UTF-8 length of `cp`.
fn char_len(cp: u32) -> usize {
    char::from_u32(cp).map_or(0, char::len_utf8)
}

/// Whether `cp` at `end` joins the glyph that starts at `i` in `s` (upstream's `joins`).
/// `prev` is the code point before `end`, and `before_zwj` whether the glyph ended in an emoji
/// before its last ZWJ.
fn joins(s: &str, i: usize, end: usize, cp: u32, prev: u32, before_zwj: bool) -> bool {
    if is_tone(cp) {
        return is_emoji(prev);
    }
    if cp == KEYCAP {
        // A keycap joins a key (a digit, `#` or `*`) with at most one U+FE0F after it.
        let want = if prev == VS16 { 2 } else { 1 };
        let key = s[i..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit() || c == '#' || c == '*');
        return key && s[i..end].chars().count() == want;
    }
    if is_emoji(cp) {
        return prev == ZWJ && before_zwj;
    }
    if cp > 0xffff {
        cp >> 12 == 0xe0
    } else {
        is_zero_width(cp)
    }
}

/// Where the glyph that starts at `i` ends within `text[..to]` (upstream's `glyphEnd`, D895,
/// D901): a code point, or a pair of regional indicators (a flag), and what joins it: zero-width
/// characters and tags, a keycap mark after its key, a skin tone right after an emoji, and an
/// emoji after a ZWJ that follows an emoji (past one skin tone and one U+FE0F). Label wrapping
/// breaks between glyphs, so an emoji sequence is never broken.
pub(crate) fn glyph_end(text: &str, i: usize, to: usize) -> usize {
    let s = &text[..to];
    let cp_at = |p: usize| s[p..].chars().next().map(u32::from);
    let mut cp = cp_at(i).expect("a glyph starts inside the text");
    let mut end = i + char_len(cp);
    if is_regional(cp) && end < to && cp_at(end).is_some_and(is_regional) {
        end += char_len(cp_at(end).unwrap_or(0));
    }
    // The code point before `end`; whether the glyph so far ends in an emoji, past one skin tone
    // and one U+FE0F; and whether it did before the last ZWJ.
    let mut prev = cp;
    let mut emoji = is_emoji(cp);
    let mut before_zwj = false;
    while end < to {
        cp = cp_at(end).expect("end is inside the text");
        if !joins(s, i, end, cp, prev, before_zwj) {
            break;
        }
        if cp == ZWJ {
            before_zwj = emoji;
        }
        emoji = is_emoji(cp) || ((is_tone(cp) || (cp == VS16 && prev != VS16)) && emoji);
        end += char_len(cp);
        prev = cp;
    }
    end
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

/// Sums advance widths from tables embedded in the crate (Arimo, which has Arial's advances,
/// and Courier New; regular and bold, ASCII and Latin-1). Other characters count as the mean
/// lower-case advance, or one em for wide (CJK, emoji) ones, and an emoji sequence as one glyph.
/// A family that is not in the tables is measured as Arimo (the sans table).
#[derive(Debug, Clone, Copy, Default)]
pub struct TableMeasurer;

/// The advance of `table`'s entry for code point `c` (`other` past the table), in units.
fn at(table: &[u16], other: u32, c: u32) -> u32 {
    table.get(c as usize).map_or(other, |w| u32::from(*w))
}

/// The advance of a wide glyph: one em, or two monospace cells.
fn wide_units(mono: bool) -> u64 {
    if mono { 1200 } else { 1000 }
}

/// The advance of `c` on its own, outside the zero-width characters (upstream's `charAdvance`).
fn char_advance(c: u32, mono: bool, table: &[u16], other: u32) -> u64 {
    if is_wide(c) {
        wide_units(mono)
    } else if mono {
        600
    } else if c < ASCII_MAX {
        u64::from(at(table, other, c.wrapping_sub(SPACE)))
    } else if c <= LATIN1_MAX {
        u64::from(at(table, other, c.wrapping_sub(0xa0) + LATIN1_AT))
    } else {
        u64::from(other)
    }
}

/// The advances of `text[from..]`, glyph by glyph (upstream's `glyphsUnits`): each glyph's
/// first character's advance, or one wide glyph for an emoji, a flag, a key with its keycap
/// mark, or a symbol with U+FE0F or a skin tone after it. A zero-width glyph counts nothing.
fn glyphs_units(text: &str, from: usize, mono: bool, table: &[u16], other: u32) -> u64 {
    let mut units = 0;
    let mut i = from;
    while i < text.len() {
        let end = glyph_end(text, i, text.len());
        let cp = text[i..].chars().next().map_or(0, u32::from);
        // The code point after the first, when the glyph is longer than it.
        let first = i + char_len(cp);
        let next = if end > first {
            text[first..].chars().next().map_or(0, u32::from)
        } else {
            0
        };
        // Where the code point after `cp` (past one U+FE0F) is: a keycap there makes a wide glyph.
        let mark = if next == VS16 { first + 3 } else { first };
        let zero = if cp > 0xffff {
            cp >> 12 == 0xe0
        } else {
            is_zero_width(cp)
        };
        if !zero {
            let keycap = mark < end && text[mark..].chars().next().map(u32::from) == Some(KEYCAP);
            let wide = cp > 0xffff || (is_symbol(cp) && (next == VS16 || is_tone(next))) || keycap;
            units += if wide {
                wide_units(mono)
            } else {
                char_advance(cp, mono, table, other)
            };
        }
        i = end;
    }
    units
}

/// The advance units `text` sums to, in thousandths of an em (upstream's `tableUnits`): printable
/// ASCII by its table entry, and from the first other character on, glyph by glyph. The
/// character before it is measured with it, as a keycap's key.
fn table_units(text: &str, mono: bool, table: &[u16], other: u32) -> u64 {
    let mut units = 0;
    let mut last = 0;
    for (i, &c) in text.as_bytes().iter().enumerate() {
        if (SPACE as u8..ASCII_MAX as u8).contains(&c) {
            last = if mono {
                600
            } else {
                u64::from(at(table, other, u32::from(c) - SPACE))
            };
            units += last;
        } else {
            let from = i.saturating_sub(1);
            return units - last + glyphs_units(text, from, mono, table, other);
        }
    }
    units
}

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
        let units = table_units(text, mono, table, other);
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
