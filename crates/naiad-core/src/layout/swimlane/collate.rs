// naiad's own: a stand-in for the ICU collator behind V8's `String.prototype.localeCompare`,
// which v12's swimlane layout sorts node and edge ids with.

//! `a.localeCompare(b)` as V8 answers it in its default (root) locale, for the strings
//! diagrams use as ids: the Unicode collation algorithm at tertiary strength, with CLDR's root
//! order for ASCII (white space, then punctuation and symbols in CLDR's order, then digits,
//! then letters, case-insensitively at first), Latin letters with diacritics after their base
//! letters (a secondary difference), lower case before upper case (a tertiary difference), and
//! control characters ignored. Characters it does not know sort after the Latin letters, by
//! code point.

use std::cmp::Ordering;

/// CLDR root's order of the ASCII white space, punctuation and symbols.
const PUNCTUATION: &str = "\t\n\u{b}\u{c}\r _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

/// Latin-1 letters with diacritics: the base letter and the diacritic's rank.
fn latin1(c: char) -> Option<(char, u8)> {
    const TABLE: &[(char, char, u8)] = &[
        ('À', 'a', 1),
        ('Á', 'a', 2),
        ('Â', 'a', 3),
        ('Ã', 'a', 4),
        ('Ä', 'a', 5),
        ('Å', 'a', 6),
        ('Ç', 'c', 7),
        ('È', 'e', 1),
        ('É', 'e', 2),
        ('Ê', 'e', 3),
        ('Ë', 'e', 5),
        ('Ì', 'i', 1),
        ('Í', 'i', 2),
        ('Î', 'i', 3),
        ('Ï', 'i', 5),
        ('Ñ', 'n', 4),
        ('Ò', 'o', 1),
        ('Ó', 'o', 2),
        ('Ô', 'o', 3),
        ('Õ', 'o', 4),
        ('Ö', 'o', 5),
        ('Ø', 'o', 8),
        ('Ù', 'u', 1),
        ('Ú', 'u', 2),
        ('Û', 'u', 3),
        ('Ü', 'u', 5),
        ('Ý', 'y', 2),
    ];
    let lower = c.to_lowercase().next().unwrap_or(c);
    if lower == 'ÿ' {
        return Some(('y', 5));
    }
    TABLE.iter().find_map(|&(upper, base, rank)| {
        let l = upper.to_lowercase().next().unwrap_or(upper);
        (l == lower).then_some((base, rank))
    })
}

/// A character's collation element: primary, secondary and tertiary weights, or `None` for an
/// ignorable one.
fn element(c: char) -> Option<(u32, u8, u8)> {
    if let Some(i) = PUNCTUATION.chars().position(|p| p == c) {
        return Some((1 + i as u32, 0, 0));
    }
    if c.is_control() {
        return None;
    }
    if c.is_ascii_digit() {
        return Some((100 + (c as u32 - '0' as u32), 0, 0));
    }
    let upper = u8::from(c.is_uppercase());
    if c.is_ascii_alphabetic() {
        return Some((200 + (c.to_ascii_lowercase() as u32 - 'a' as u32), 0, upper));
    }
    if let Some((base, rank)) = latin1(c) {
        return Some((200 + (base as u32 - 'a' as u32), rank, upper));
    }
    let lower = c.to_lowercase().next().unwrap_or(c);
    Some((0x1000 + lower as u32, 0, upper))
}

/// `a.localeCompare(b) < 0`, `== 0` or `> 0`.
pub fn locale_cmp(a: &str, b: &str) -> Ordering {
    let ka: Vec<(u32, u8, u8)> = a.chars().filter_map(element).collect();
    let kb: Vec<(u32, u8, u8)> = b.chars().filter_map(element).collect();
    let level = |k: &[(u32, u8, u8)], l: usize| -> Vec<u32> {
        k.iter()
            .map(|e| match l {
                0 => e.0,
                1 => u32::from(e.1),
                _ => u32::from(e.2),
            })
            .collect()
    };
    for l in 0..3 {
        let o = level(&ka, l).cmp(&level(&kb, l));
        if o != Ordering::Equal {
            return o;
        }
    }
    Ordering::Equal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_as_v8() {
        let mut v = vec![
            "a", "A", "á", "Á", "b", "ab", "aB", "Ab", "a-b", "ab-", "a_b", "a b", "a1", "a10",
            "a2", "é", "e", "f", "東", "Ä", "ä", "az", "äb", "L_A_B_0", "L_A_B_1", "L_a_b",
        ];
        v.sort_by(|a, b| locale_cmp(a, b));
        assert_eq!(
            v.join(" "),
            "a A á Á ä Ä a b a_b a-b a1 a10 a2 ab aB Ab äb ab- az b e é f L_a_b L_A_B_0 L_A_B_1 東"
        );
        assert_eq!(locale_cmp("\u{0}", ""), Ordering::Equal);
    }
}
