// Ported from @mermaid-js/diagram-quadrant 13.0.0-alpha.1, `src/parser/styles.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Point styles (`radius: 10`, `color: #ff0000`, …), checked as v12's `parseStyles` did.

use naiad_core::preprocess::{is_space, js_trim};

use crate::model::PointStyles;

/// A style v12 refused: the diagnostic code and message.
pub type Problem = (&'static str, String);

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// `^#?([\dA-Fa-f]{6}|[\dA-Fa-f]{3})$`.
fn is_hex(s: &str) -> bool {
    let h = s.strip_prefix('#').unwrap_or(s);
    (h.len() == 6 || h.len() == 3) && h.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `^\d+px$`.
fn is_pixels(s: &str) -> bool {
    s.strip_suffix("px").is_some_and(all_digits)
}

/// JavaScript `Number.parseInt(v, 10)` on a run of ASCII digits (and what follows them).
fn parse_int(s: &str) -> f64 {
    let digits: String = s.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().unwrap_or(f64::NAN)
}

/// `style.trim().split(/\s*:\s*/)`: the key and the value (the parts before and after the
/// first `:`, without the blanks around it; anything after a second `:` is dropped).
fn split(style: &str) -> (&str, &str) {
    let s = js_trim(style);
    let mut parts = s.splitn(3, ':');
    let key = parts.next().unwrap_or("").trim_end_matches(is_space);
    let v = parts.next().map_or("", |v| {
        v.trim_start_matches(is_space).trim_end_matches(is_space)
    });
    // `a:b:c`: a third part exists only past a second `:`, so `v` ends right before it.
    (key, v)
}

/// Applies one style to `out`; the problem when v12 refused it.
pub fn apply_style(style: &str, out: &mut PointStyles) -> Option<Problem> {
    let (key, v) = split(style);
    let example = match key {
        "radius" => "a whole number, e.g. `radius: 10`",
        "color" => "a hex colour, e.g. `color: #ff0000` or `color: #f00`",
        "stroke-color" => "a hex colour, e.g. `stroke-color: #ff0000`",
        "stroke-width" => "a size in pixels, e.g. `stroke-width: 2px`",
        "" => {
            return Some((
                "QUADRANT_STYLE_UNKNOWN",
                "Empty point style: write styles as `radius: 10, color: #ff0000`, separated by `,`."
                    .into(),
            ));
        }
        _ => {
            return Some((
                "QUADRANT_STYLE_UNKNOWN",
                format!(
                    "`{key}` is not a point style: use `radius`, `color`, `stroke-color` or `stroke-width`."
                ),
            ));
        }
    };
    let ok = match key {
        "radius" => all_digits(v),
        "stroke-width" => is_pixels(v),
        _ => is_hex(v),
    };
    if !ok {
        let got = if v.is_empty() {
            "it has no value".to_owned()
        } else {
            format!("`{v}` is not valid")
        };
        return Some((
            "QUADRANT_STYLE_VALUE",
            format!("`{key}` takes {example}; {got}."),
        ));
    }
    match key {
        "radius" => out.radius = Some(parse_int(v)),
        "color" => out.color = Some(v.to_owned()),
        "stroke-color" => out.stroke_color = Some(v.to_owned()),
        _ => out.stroke_width = Some(parse_int(v)),
    }
    None
}
