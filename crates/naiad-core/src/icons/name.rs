// Ported from @mermaid-js/plugin-icons 13.0.0-alpha.3, `src/name.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// `name.ts` is ported from Iconify's utilities (https://github.com/iconify/iconify,
// `@iconify/utils` 3.1.7, `stringToIcon`), Copyright (c) 2021-PRESENT Vjacheslav Trushkin.
// MIT License (see THIRD_PARTY_NOTICES).

//! Icon names as written (`fa:bell`, `mdi-fire`, `@provider:fa:bell`) split into a pack and an
//! icon, as v12 split them for shapes. The provider is dropped, as v12 never read it.

/// `value` as `prefix:name` (or `@provider:prefix:name`), else `prefix-name`; a name with
/// neither takes `fallback` when one is given. `None` when no non-empty prefix and name come
/// out of it.
pub fn icon_name<'a>(value: &'a str, fallback: Option<&'a str>) -> Option<(&'a str, &'a str)> {
    let mut parts: Vec<&str> = value.split(':').collect();
    // `@provider:…`: v12 dropped the provider, but a simple name needs it empty (`@:bell`).
    let mut provider = "";
    if value.starts_with('@') {
        if parts.len() < 2 || parts.len() > 3 {
            return None;
        }
        provider = &parts.remove(0)[1..];
    }
    if parts.len() > 3 {
        return None;
    }
    let (prefix, name) = if parts.len() > 1 {
        let name = parts.pop()?;
        (parts.pop()?, name)
    } else {
        let only = parts[0];
        match only.find('-') {
            Some(dash) => (&only[..dash], &only[dash + 1..]),
            None => {
                // A simple name: only with a fallback, and never after a non-empty provider.
                let fallback = fallback?;
                if !provider.is_empty() || only.is_empty() || fallback.is_empty() {
                    return None;
                }
                return Some((fallback, only));
            }
        }
    };
    (!prefix.is_empty() && !name.is_empty()).then_some((prefix, name))
}

#[cfg(test)]
mod tests {
    use super::icon_name;

    #[test]
    fn splits_names() {
        assert_eq!(icon_name("fa:bell", None), Some(("fa", "bell")));
        assert_eq!(icon_name("mdi-fire-alt", None), Some(("mdi", "fire-alt")));
        assert_eq!(icon_name("@p:fa:bell", None), Some(("fa", "bell")));
        assert_eq!(icon_name("@:bell", Some("x")), Some(("x", "bell")));
        assert_eq!(icon_name("@p:bell", Some("x")), None);
        assert_eq!(icon_name("bell", None), None);
        assert_eq!(icon_name("bell", Some("")), None);
        assert_eq!(icon_name("a:b:c:d", None), None);
        assert_eq!(icon_name("a:b:c", None), Some(("b", "c")));
        assert_eq!(icon_name(":bell", None), None);
    }
}
