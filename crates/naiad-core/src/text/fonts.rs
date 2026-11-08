// Ported from @mermaid-js/core 13.0.0-alpha.1, `src/text/fonts.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Font family resolution.

/// v12's default `fontFamily`, which upstream's measurer falls back to.
pub const DEFAULT_FONT_FAMILY: &str = "\"trebuchet ms\", verdana, arial, sans-serif";

/// Lower-case family names of a CSS `font-family` stack, without quotes.
pub fn family_names(stack: &str) -> Vec<String> {
    stack
        .split(',')
        .map(|name| {
            let name = name.trim().trim_end_matches(';');
            let unquoted = ['"', '\'']
                .iter()
                .find_map(|q| {
                    name.strip_prefix(*q)
                        .and_then(|rest| rest.strip_suffix(*q))
                        .filter(|_| name.len() >= 2)
                })
                .unwrap_or(name);
            unquoted.trim().to_lowercase()
        })
        .filter(|name| !name.is_empty())
        .collect()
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
