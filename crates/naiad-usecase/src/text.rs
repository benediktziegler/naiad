// Ported from @mermaid-js/diagram-usecase 13.0.0-alpha.1, `src/parser/text.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Text as v12 drew it. v12's lexer read every `#name;` / `#123;` code as a placeholder
//! (`ﬂ°name¶ß`, `ﬂ°°123¶ß`), kept it in labels and ids, and turned it into `&name;` / `&#123;`
//! in the SVG markup, so the page showed the character. The parser keeps v12's text (ids are
//! made from it, conflicts compare it) and the model shows it with [`shown`].

use naiad_core::text::entity_at;

const OPEN: &str = "ﬂ°";
const CLOSE: &str = "¶ß";

/// `raw` with each placeholder as the character its code stands for. A code core cannot decode
/// is as the author wrote it: `#name;` for a name (D561; v12 drew `&name;`), and v12's `&#…;`
/// for a number.
pub fn shown(raw: &str) -> String {
    if !raw.contains(OPEN) {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut from = 0;
    let mut search = 0;
    while let Some(k) = raw[search..].find(OPEN) {
        let i = search + k;
        let after = i + OPEN.len();
        let numeric = raw[after..].starts_with('°');
        let name_at = after + if numeric { '°'.len_utf8() } else { 0 };
        let close = name_at
            + raw[name_at..]
                .bytes()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                .count();
        if close == name_at || !raw[close..].starts_with(CLOSE) {
            search = i + 1;
            while !raw.is_char_boundary(search) {
                search += 1;
            }
            continue;
        }
        let name = &raw[name_at..close];
        let r = format!("&{}{name};", if numeric { "#" } else { "" });
        let hit = entity_at(&r, 0);
        out.push_str(&raw[from..i]);
        match hit {
            Some((text, len)) if len == r.len() => out.push_str(&text),
            // A number core cannot decode is v12's `&#…;`.
            _ if numeric => out.push_str(&r),
            // A name core cannot decode is as the author wrote it (D561).
            _ => {
                out.push('#');
                out.push_str(name);
                out.push(';');
            }
        }
        from = close + CLOSE.len();
        search = from;
    }
    out.push_str(&raw[from..]);
    out
}

/// v12's `generateId`: a quoted name's id is its label with every non-word character as `_`.
pub fn generated_id(label: &str) -> String {
    label
        .encode_utf16()
        .map(|u| {
            if u < 128 && ((u as u8).is_ascii_alphanumeric() || u == u16::from(b'_')) {
                char::from(u as u8)
            } else {
                '_'
            }
        })
        .collect()
}

/// `%`, `>`, `@` and `#` in a name, percent-encoded (core's AST id rule).
pub fn esc(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '%' => out.push_str("%25"),
            '>' => out.push_str("%3E"),
            '@' => out.push_str("%40"),
            '#' => out.push_str("%23"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_codes() {
        assert_eq!(shown("a ﬂ°°35¶ß b ﬂ°amp¶ß c ﬂ°nope¶ß"), "a # b & c &nope;");
        assert_eq!(shown("ﬂ° x"), "ﬂ° x");
    }

    #[test]
    fn generates_ids() {
        assert_eq!(generated_id("a b-ü"), "a_b__");
        assert_eq!(generated_id("😀"), "__");
    }
}
