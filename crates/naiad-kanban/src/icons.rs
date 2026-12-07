// Ported from @mermaid-js/diagram-kanban 13.0.0-beta.5, `src/icons.ts` and
// `@mermaid-js/shared/src/svg/icons.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The glyph name of a kanban `::icon(…)` or `@{ icon }` reference.

/// Whether `s` is one word: no blank and no colon (`[^\s:]+`).
fn word(s: &str) -> bool {
    !s.is_empty() && !s.chars().any(|c| c == ':' || is_js_space(c))
}

/// JavaScript's `\s`.
fn is_js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// The glyph name of an `::icon(…)` or `@{ icon }` reference, or `None` when it is in neither accepted form:
/// `mdi:fire` as written; `<pack> <x>-<name>` as `<pack>:<name>` when `<x>` is the pack
/// (`mdi mdi-fire`) or `fa` after a Font Awesome pack (`fa fa-book`, `fab fa-github`). Any
/// other reference is never looked up: it is shown as written.
pub fn kanban_icon_name(reference: &str) -> Option<String> {
    let text = naiad_core::preprocess::js_trim(reference);
    // `^[^\s:]+:[^\s:]+$`
    if let Some((a, b)) = text.split_once(':')
        && word(a)
        && word(b)
    {
        return Some(text.to_owned());
    }
    // `^(\S+)[ \t]+([^\s-]+)-(\S+)$`: the first word ends at the first blank, which must be a
    // run of spaces and tabs followed by the class.
    let end = text.find(is_js_space)?;
    let pack = &text[..end];
    let rest = &text[end..];
    let class = rest.trim_start_matches([' ', '\t']);
    if class.len() == rest.len() || class.is_empty() || class.contains(is_js_space) {
        return None;
    }
    // `([^\s-]+)-(\S+)`: the prefix ends at the class's first `-` (greedy `[^\s-]+` stops there).
    let (prefix, name) = class.split_once('-')?;
    if prefix.is_empty() || name.is_empty() {
        return None;
    }
    let font_awesome = matches!(pack, "fa" | "fab" | "fad" | "fak" | "fal" | "far" | "fas");
    (prefix == pack || (prefix == "fa" && font_awesome)).then(|| format!("{pack}:{name}"))
}

#[cfg(test)]
mod tests {
    use super::kanban_icon_name;

    #[test]
    fn forms() {
        assert_eq!(kanban_icon_name(" mdi:fire ").as_deref(), Some("mdi:fire"));
        assert_eq!(
            kanban_icon_name("mdi mdi-fire").as_deref(),
            Some("mdi:fire")
        );
        assert_eq!(
            kanban_icon_name("fab fa-github").as_deref(),
            Some("fab:github")
        );
        assert_eq!(kanban_icon_name("fa \t fa-a-b").as_deref(), Some("fa:a-b"));
        for no in [
            "fa-book",
            "bomb",
            "mdi fa-book",
            "a:b:c",
            "x y-z w",
            "fa fa-",
            "fa -x",
        ] {
            assert_eq!(kanban_icon_name(no), None, "{no}");
        }
    }
}
