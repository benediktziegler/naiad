// Ported from @mermaid-js/shared 13.0.0-alpha.4, `src/parser/generic-types.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! v12's `parseGenericTypes` (`diagrams/common/common.ts`), which class and ER diagrams both ran
//! over a type's text: `List~int~` → `List<int>`, `Map~K, V~` → `Map<K, V>`.

/// `<` and `>`, as v12's text had them.
pub const LITERAL: (&str, &str) = ("<", ">");

/// `&lt;` and `&gt;`, for text that goes to core's label layout: `List~Data~` is then drawn
/// `List<Data>` and never read as a `<data>` tag (D619).
pub const REFERENCES: (&str, &str) = ("&lt;", "&gt;");

fn tildes(s: &str) -> usize {
    s.matches('~').count()
}

/// v12 `processSet`: the `~`s paired from both ends inwards become `open` … `close`.
fn process_set(input: &str, (open, close): (&str, &str)) -> String {
    let count = tildes(input);
    if count <= 1 {
        return input.to_owned();
    }
    let mut text = input;
    let lead = !count.is_multiple_of(2) && text.starts_with('~');
    if lead {
        text = &text[1..];
    }
    let at: Vec<usize> = text.match_indices('~').map(|(i, _)| i).collect();
    let mut swap: Vec<(usize, &str)> = Vec::new();
    let mut k = 0;
    while k + 1 + k < at.len() {
        swap.push((at[k], open));
        swap.push((at[at.len() - 1 - k], close));
        k += 1;
    }
    swap.sort_unstable_by_key(|&(i, _)| i);
    let mut out = String::with_capacity(text.len() + 8 * swap.len() + 1);
    if lead {
        out.push('~');
    }
    let mut from = 0;
    for (i, with) in swap {
        out.push_str(&text[from..i]);
        out.push_str(with);
        from = i + 1;
    }
    out.push_str(&text[from..]);
    out
}

/// v12 `parseGenericTypes`, with each generic's `~ … ~` as `brackets`. Commas split the text into
/// sets, joined again when the sets on both sides of a comma hold one `~` each.
pub fn parse_generic_types(input: &str, brackets: (&str, &str)) -> String {
    let mut sets: Vec<&str> = Vec::new();
    for (i, part) in input.split(',').enumerate() {
        if i > 0 {
            sets.push(",");
        }
        sets.push(part);
    }
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < sets.len() {
        let joins = sets[i] == "," && i > 0 && i + 1 < sets.len();
        if joins && tildes(sets[i - 1]) == 1 && tildes(sets[i + 1]) == 1 {
            out.pop();
            out.push(process_set(
                &format!("{},{}", sets[i - 1], sets[i + 1]),
                brackets,
            ));
            i += 1;
        } else {
            out.push(process_set(sets[i], brackets));
        }
        i += 1;
    }
    out.concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generics() {
        assert_eq!(parse_generic_types("Map~K, V~", LITERAL), "Map<K, V>");
        assert_eq!(
            parse_generic_types("List~Data~", REFERENCES),
            "List&lt;Data&gt;"
        );
        assert_eq!(parse_generic_types("~a~b~", LITERAL), "~a<b>");
        assert_eq!(parse_generic_types("a~b~c~d~", LITERAL), "a<b<c>d>");
        assert_eq!(parse_generic_types("x~a,b~,c~d~", LITERAL), "x<a,b>,c<d>");
    }
}
