// Ported from @mermaid-js/core 13.0.0-beta.6, `src/text/fonts.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Font family resolution.

/// The default font stack of every built-in theme and of the `fontFamily` config (D895): fonts
/// with Arial's advances, Arimo first, measured with one table.
pub const DEFAULT_FONT_FAMILY: &str = "Arimo, Arial, \"Liberation Sans\", Helvetica, sans-serif";

/// Lower-case family names of a CSS `font-family` stack, without quotes.
pub fn family_names(stack: &str) -> Vec<String> {
    stack
        .split(',')
        .map(|name| family_name(name).trim().to_lowercase())
        .filter(|name| !name.is_empty())
        .collect()
}

/// A checked `font-size` in px, measured as the browser draws it: units and keywords resolved
/// against `base`. `None` for what has no fixed size here (`vw`, `vh`).
pub fn font_size_px(value: &str, base: f64) -> Option<f64> {
    let v = crate::preprocess::js_trim(value).to_lowercase();
    match v.as_str() {
        "smaller" => return Some(base / 1.2),
        "larger" => return Some(base * 1.2),
        "xx-small" => return Some(9.0),
        "x-small" => return Some(10.0),
        "small" => return Some(13.0),
        "medium" => return Some(16.0),
        "large" => return Some(18.0),
        "x-large" => return Some(24.0),
        "xx-large" => return Some(32.0),
        _ => {}
    }
    // `^(\d+(?:\.\d+)?|\.\d+)([a-z%]*)$`
    let split = v
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(v.len());
    let (n, unit) = v.split_at(split);
    let ok_num = match n.split_once('.') {
        Some((i, f)) => {
            !f.is_empty()
                && f.bytes().all(|c| c.is_ascii_digit())
                && i.bytes().all(|c| c.is_ascii_digit())
        }
        None => !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()),
    };
    if !ok_num || !unit.bytes().all(|c| c.is_ascii_lowercase() || c == b'%') {
        return None;
    }
    let n: f64 = n.parse().ok()?;
    let px = match unit {
        "" | "px" => 1.0,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "rem" => 16.0,
        "em" => return Some(n * base),
        "ex" | "ch" => return Some(n * 0.5 * base),
        "%" => return Some(n * 0.01 * base),
        _ => return None,
    };
    Some(n * px)
}

/// One entry of a font stack, trimmed and unquoted (not yet trimmed inside the quotes).
pub(crate) fn family_name(name: &str) -> &str {
    let name = name.trim().trim_end_matches(';');
    ['"', '\'']
        .iter()
        .find_map(|q| {
            name.strip_prefix(*q)
                .and_then(|rest| rest.strip_suffix(*q))
                .filter(|_| name.len() >= 2)
        })
        .unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_unquotes() {
        assert_eq!(
            family_names("\"Recursive Variable\", arial, sans-serif"),
            ["recursive variable", "arial", "sans-serif"]
        );
        // As upstream: the `;` goes, but the blank before it keeps the quotes.
        assert_eq!(family_names(" 'Trebuchet MS' ;, ,"), ["'trebuchet ms'"]);
        assert_eq!(family_names("'Trebuchet MS';"), ["trebuchet ms"]);
    }
}
