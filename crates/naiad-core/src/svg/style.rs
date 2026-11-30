// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/svg/style.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The style allow-list: `style`, `classDef` and `linkStyle` declarations are checked per
//! property and come out as presentation attributes; anything else is dropped with a warning.

use super::escape::is_invalid_xml;
use super::writer::{Attrs, Value};
use crate::Diagnostic;
use crate::preprocess::{is_space, js_trim};

/// `url\s*\(|expression\s*\(|javascript:|@import|image-set|\/\*|[<>{};\\]`, case-insensitive.
pub fn is_unsafe_style(v: &str) -> bool {
    if v.contains(['<', '>', '{', '}', ';', '\\']) || v.contains("/*") {
        return true;
    }
    // Each pattern below needs one of these (lower-casing makes none of them), so plain
    // values such as `#f4a8ff` or `red` skip the lower-cased copy.
    if !v.contains([':', '@', '-', '(']) {
        return false;
    }
    let l = v.to_lowercase();
    if l.contains("javascript:") || l.contains("@import") || l.contains("image-set") {
        return true;
    }
    ["url", "expression"].iter().any(|f| {
        l.match_indices(f).any(|(i, _)| {
            l[i + f.len()..]
                .trim_start_matches(is_space)
                .starts_with('(')
        })
    })
}

fn has_invalid_xml(v: &str) -> bool {
    v.chars().any(is_invalid_xml)
}

const COLOR_FUNCS: &[&str] = &[
    "rgb",
    "rgba",
    "hsl",
    "hsla",
    "hwb",
    "lab",
    "lch",
    "oklab",
    "oklch",
    "color",
    "color-mix",
    "light-dark",
    "var",
];

/// A colour from user styles or theme variables, or `None` when it is not allowed.
pub fn check_color(value: &str) -> Option<String> {
    let v = js_trim(value);
    if v.is_empty() || v.encode_utf16().count() > 200 || is_unsafe_style(v) || has_invalid_xml(v) {
        return None;
    }
    let hex = v.strip_prefix('#').is_some_and(|h| {
        matches!(h.len(), 3 | 4 | 6 | 8) && h.bytes().all(|c| c.is_ascii_hexdigit())
    });
    if hex || ((3..=30).contains(&v.len()) && v.bytes().all(|c| c.is_ascii_alphabetic())) {
        return Some(v.to_owned());
    }
    // `^[a-z0-9_#.,%()\s+\-/]+$`
    if !v
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "_#.,%()+-/".contains(c) || is_space(c))
    {
        return None;
    }
    let mut depth = 0i32;
    for (i, c) in v.char_indices() {
        if c == '(' {
            let before = v[..i].trim_end_matches(is_space);
            let start = before
                .char_indices()
                .rfind(|&(_, ch)| !(ch.is_ascii_alphabetic() || ch == '-'))
                .map_or(0, |(k, ch)| k + ch.len_utf8());
            let name = before[start..].to_ascii_lowercase();
            if !COLOR_FUNCS.contains(&name.as_str()) {
                return None;
            }
            if name == "var" && !var_arg(&v[i + 1..]) {
                return None;
            }
            depth += 1;
            if depth > 8 {
                return None;
            }
        } else if c == ')' {
            depth -= 1;
            if depth < 0 {
                return None;
            }
        }
    }
    (depth == 0).then(|| v.to_owned())
}

/// The words besides the named colours and `transparent` that CSS reads as a colour, or as the
/// paint of a shape (`none`), lower case: the CSS-wide keywords, `currentColor` and the system
/// colours of CSS Color 4, deprecated ones included.
const COLOR_KEYWORDS: &[&str] = &[
    "none",
    "currentcolor",
    "inherit",
    "initial",
    "unset",
    "revert",
    "revert-layer",
    "accentcolor",
    "accentcolortext",
    "activetext",
    "buttonborder",
    "buttonface",
    "buttontext",
    "canvas",
    "canvastext",
    "field",
    "fieldtext",
    "graytext",
    "highlight",
    "highlighttext",
    "linktext",
    "mark",
    "marktext",
    "selecteditem",
    "selecteditemtext",
    "visitedtext",
    "activeborder",
    "activecaption",
    "appworkspace",
    "background",
    "buttonhighlight",
    "buttonshadow",
    "captiontext",
    "inactiveborder",
    "inactivecaption",
    "inactivecaptiontext",
    "infobackground",
    "infotext",
    "menu",
    "menutext",
    "scrollbar",
    "threeddarkshadow",
    "threedface",
    "threedhighlight",
    "threedlightshadow",
    "threedshadow",
    "window",
    "windowframe",
    "windowtext",
];

/// A colour an author gives, in a style statement, the config or `themeVariables` (D690): what
/// [`check_color`] allows, less the words and hex digits CSS does not know.
pub fn check_css_color(value: &str) -> Option<String> {
    let v = js_trim(value);
    let known = COLOR_KEYWORDS.contains(&v.to_lowercase().as_str())
        || re_func(v)
        || crate::theme::color::parse_color(v).is_some();
    if known { check_color(v) } else { None }
}

/// `^[a-z-]+\s*\(.*\)$`i (`.` stops at line terminators).
fn re_func(v: &str) -> bool {
    let name = v
        .bytes()
        .take_while(|c| c.is_ascii_alphabetic() || *c == b'-')
        .count();
    if name == 0 {
        return false;
    }
    let rest = v[name..].trim_start_matches(is_space);
    rest.starts_with('(')
        && rest.ends_with(')')
        && !rest.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
}

/// `^\s*--(?:mermaid-|_)[\w-]`
fn var_arg(s: &str) -> bool {
    let t = s.trim_start_matches(is_space);
    let rest = t
        .strip_prefix("--mermaid-")
        .or_else(|| t.strip_prefix("--_"));
    rest.and_then(|r| r.chars().next())
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Splits on white space or commas outside parentheses; parts trimmed, empty ones dropped.
/// `None` when the parentheses don't balance.
pub fn split_top_level(text: &str, comma: bool) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut part = String::new();
    let flush = |part: &mut String, out: &mut Vec<String>| {
        let t = js_trim(part);
        if !t.is_empty() {
            out.push(t.to_owned());
        }
        part.clear();
    };
    for c in text.chars() {
        if c == '(' {
            depth += 1;
        } else if c == ')' {
            depth -= 1;
            if depth < 0 {
                return None;
            }
        }
        if depth == 0 && (if comma { c == ',' } else { is_space(c) }) {
            flush(&mut part, &mut out);
        } else {
            part.push(c);
        }
    }
    if depth != 0 {
        return None;
    }
    flush(&mut part, &mut out);
    Some(out)
}

/// `^(-?)(\d{1,6}(?:\.\d{1,6})?|\.\d{1,6})(px|em|rem)?$`, case-insensitive: the sign, the
/// number and whether the unit is an em.
fn shadow_length(word: &str) -> Option<(bool, f64, bool)> {
    let l = word.to_ascii_lowercase();
    let (neg, body) = match l.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, l.as_str()),
    };
    let (n, em) = if let Some(n) = body.strip_suffix("rem") {
        (n, true)
    } else if let Some(n) = body.strip_suffix("em") {
        (n, true)
    } else if let Some(n) = body.strip_suffix("px") {
        (n, false)
    } else {
        (body, false)
    };
    let digits = |s: &str| (1..=6).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_digit());
    let ok = match n.split_once('.') {
        Some((i, f)) => digits(f) && (i.is_empty() || digits(i)),
        None => digits(n),
    };
    ok.then(|| (neg, crate::jsnum::parse_number(n), em))
}

/// The largest shadow offset or blur, in px (an em or rem counted as 16px).
const MAX_SHADOW_PX: f64 = 100.0;

/// `drop-shadow(<x> <y> [<blur>] [<colour>])`, checked.
fn check_shadow(f: &str) -> Option<String> {
    const HEAD: &str = "drop-shadow(";
    if !f.to_lowercase().starts_with(HEAD) || !f.ends_with(')') || f.len() < HEAD.len() + 1 {
        return None;
    }
    let args = split_top_level(&f[HEAD.len()..f.len() - 1], false)?;
    let mut lengths = 0;
    while lengths < args.len() && lengths < 3 {
        let Some((neg, n, em)) = shadow_length(&args[lengths]) else {
            break;
        };
        if (lengths == 2 && neg) || n * if em { 16.0 } else { 1.0 } > MAX_SHADOW_PX {
            return None;
        }
        lengths += 1;
    }
    if lengths < 2 || args.len() > lengths + 1 {
        return None;
    }
    if let Some(colour) = args.get(lengths)
        && check_color(colour).is_none()
    {
        return None;
    }
    Some(format!("drop-shadow({})", args.join(" ")))
}

/// A CSS `filter` value for the theme's drop shadow, or `None` when it is not allowed: `none`,
/// or one to four `drop-shadow(…)` functions with every length within 100px and the colour
/// through [`check_color`].
pub fn check_filter(value: &str) -> Option<String> {
    let v = js_trim(value);
    if v.is_empty() || v.encode_utf16().count() > 400 || is_unsafe_style(v) || has_invalid_xml(v) {
        return None;
    }
    if v.to_lowercase() == "none" {
        return Some("none".into());
    }
    let fns = split_top_level(v, false)?;
    if fns.is_empty() || fns.len() > 4 {
        return None;
    }
    let out: Option<Vec<String>> = fns.iter().map(|f| check_shadow(f)).collect();
    Some(out?.join(" "))
}

/// `^--[A-Za-z0-9_-]{1,64}$`
fn is_custom_prop(p: &str) -> bool {
    p.strip_prefix("--").is_some_and(|n| {
        (1..=64).contains(&n.len())
            && n.bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
    })
}

fn sheet_block(scope: &str, decls: &[(String, String)]) -> String {
    let mut body = String::new();
    for (prop, value) in decls {
        assert!(
            is_custom_prop(prop)
                && !js_trim(value).is_empty()
                && !is_unsafe_style(value)
                && !has_invalid_xml(value)
                && !value.contains(['"', '\'', '&']),
            "{prop:?} cannot go in a theme style sheet"
        );
        if !body.is_empty() {
            body.push(';');
        }
        body += prop;
        body.push(':');
        body += value;
    }
    format!("svg[data-p={scope}]{{{body}}}")
}

/// The only `<style>` content a diagram writes: custom property declarations scoped to
/// `svg[data-p=<scope>]`, once for light and once under `prefers-color-scheme: dark`.
///
/// # Panics
///
/// On a declaration that is not a custom property with a safe value: declarations come from
/// the theme engine, which checks every value an author sets.
pub fn theme_style_sheet(
    scope: &str,
    light: &[(String, String)],
    dark: &[(String, String)],
) -> String {
    format!(
        "{}@media (prefers-color-scheme:dark){{{}}}",
        sheet_block(scope, light),
        sheet_block(scope, dark)
    )
}

/// `^-?(?:\d{1,10}(?:\.\d{1,10})?|\.\d{1,10})(?:px|em|…|%)?$`, case-insensitive.
fn is_length(v: &str) -> bool {
    let l = v.to_ascii_lowercase();
    let body = l.strip_prefix('-').unwrap_or(&l);
    let units = [
        "px", "em", "rem", "ex", "ch", "pt", "pc", "cm", "mm", "in", "vw", "vh", "%",
    ];
    let num_part = units
        .iter()
        .find_map(|u| body.strip_suffix(u).filter(|n| is_decimal(n)))
        .unwrap_or(body);
    is_decimal(num_part)
}

/// `\d{1,10}(?:\.\d{1,10})?|\.\d{1,10}`
fn is_decimal(n: &str) -> bool {
    let digits = |s: &str| (1..=10).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_digit());
    match n.split_once('.') {
        Some((i, f)) => digits(f) && (i.is_empty() || digits(i)),
        None => digits(n),
    }
}

/// A CSS length or plain number, or `None`.
pub fn check_length(value: &str) -> Option<String> {
    let v = js_trim(value);
    is_length(v).then(|| v.to_owned())
}

#[derive(Clone, Copy, PartialEq)]
enum Check {
    Color,
    Length,
    Size,
    Spacing,
    Opacity,
    Dash,
    Weight,
    FontStyle,
    Family,
    Decoration,
    Cap,
    Join,
}

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Shape,
    Text,
    Both,
}

const PROPERTIES: &[(&str, Check, Target)] = &[
    ("fill", Check::Color, Target::Shape),
    ("stroke", Check::Color, Target::Shape),
    ("stroke-width", Check::Length, Target::Shape),
    ("rx", Check::Length, Target::Shape),
    ("ry", Check::Length, Target::Shape),
    ("stroke-dasharray", Check::Dash, Target::Shape),
    ("stroke-dashoffset", Check::Length, Target::Shape),
    ("stroke-opacity", Check::Opacity, Target::Shape),
    ("stroke-linecap", Check::Cap, Target::Shape),
    ("stroke-linejoin", Check::Join, Target::Shape),
    ("fill-opacity", Check::Opacity, Target::Shape),
    ("opacity", Check::Opacity, Target::Both),
    ("color", Check::Color, Target::Text),
    ("font-size", Check::Size, Target::Text),
    ("font-family", Check::Family, Target::Text),
    ("font-weight", Check::Weight, Target::Text),
    ("font-style", Check::FontStyle, Target::Text),
    ("text-decoration", Check::Decoration, Target::Text),
    ("letter-spacing", Check::Spacing, Target::Text),
];

const FONT_SIZES: &[&str] = &[
    "xx-small", "x-small", "small", "medium", "large", "x-large", "xx-large", "smaller", "larger",
];
const WEIGHTS: &[&str] = &[
    "normal", "bold", "bolder", "lighter", "100", "200", "300", "400", "500", "600", "700", "800",
    "900",
];

fn check_value(kind: Check, v: &str) -> Option<String> {
    let lower = v.to_lowercase();
    match kind {
        Check::Color => check_css_color(v),
        Check::Length => check_length(v),
        Check::Size => {
            if FONT_SIZES.contains(&lower.as_str()) {
                Some(lower)
            } else {
                check_length(v)
            }
        }
        Check::Spacing => {
            if lower == "normal" {
                Some(lower)
            } else {
                check_length(v)
            }
        }
        Check::Opacity => {
            let n = v.strip_suffix('%').unwrap_or(v);
            (is_decimal(n) && !n.starts_with('-')).then(|| v.to_owned())
        }
        Check::Dash => {
            if lower == "none" {
                return Some(lower);
            }
            let parts: Vec<&str> = v
                .split(|c: char| c == ',' || is_space(c))
                .filter(|p| !p.is_empty())
                .collect();
            (!parts.is_empty() && parts.len() <= 32 && parts.iter().all(|p| is_length(p)))
                .then(|| parts.join(" "))
        }
        Check::Weight => WEIGHTS.contains(&lower.as_str()).then_some(lower),
        Check::FontStyle => {
            matches!(lower.as_str(), "normal" | "italic" | "oblique").then_some(lower)
        }
        Check::Family => {
            let n = v.chars().count();
            ((1..=200).contains(&n)
                && v.chars()
                    .all(|c| c.is_alphanumeric() || is_space(c) || ",'\"_.-".contains(c)))
            .then(|| v.to_owned())
        }
        Check::Decoration => {
            let words: Vec<&str> = lower.split(is_space).filter(|w| !w.is_empty()).collect();
            (words.len() <= 3
                && words
                    .iter()
                    .all(|w| matches!(*w, "none" | "underline" | "overline" | "line-through")))
            .then(|| words.join(" "))
        }
        Check::Cap => matches!(lower.as_str(), "butt" | "round" | "square").then_some(lower),
        Check::Join => matches!(lower.as_str(), "miter" | "round" | "bevel").then_some(lower),
    }
}

/// Checked style declarations as presentation attributes: those for shapes and those for text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CheckedStyle {
    /// Attributes for the shape.
    pub shape: Attrs,
    /// Attributes for the text (`color` becomes `fill`).
    pub text: Attrs,
}

/// Whether `name` is a property [`check_style`] keeps as a presentation attribute (upstream's
/// `STYLE_PROPERTIES`), as the static name.
pub fn style_property(name: &str) -> Option<&'static str> {
    PROPERTIES
        .iter()
        .find(|(p, _, _)| *p == name)
        .map(|(p, _, _)| *p)
}

/// Checks Mermaid style declarations (`["fill:#f9f", "stroke-width:4px"]`). Unknown properties
/// and unsafe values are dropped with a warning. Later declarations win.
pub fn check_style(declarations: &[String], warnings: &mut Vec<Diagnostic>) -> CheckedStyle {
    let mut out = CheckedStyle::default();
    for decl in declarations {
        let at = decl.find(':');
        let prop = js_trim(at.map_or(decl.as_str(), |a| &decl[..a])).to_lowercase();
        if prop.is_empty() {
            continue;
        }
        let entry = PROPERTIES.iter().find(|(p, _, _)| *p == prop);
        let (Some(&(name, kind, target)), Some(at)) = (entry, at) else {
            warnings.push(Diagnostic::warning(
                "STYLE_PROPERTY_DROPPED",
                format!(
                    "Style property {} is not supported and was dropped.",
                    crate::jsnum::json_string_prefix(&prop, 60)
                ),
                crate::Range::default(),
            ));
            continue;
        };
        let raw = remove_important(&decl[at + 1..]);
        let raw = js_trim(&raw);
        let value = if raw.is_empty() || is_unsafe_style(raw) || has_invalid_xml(raw) {
            None
        } else {
            check_value(kind, raw)
        };
        let Some(value) = value else {
            warnings.push(Diagnostic::warning(
                "STYLE_VALUE_DROPPED",
                format!(
                    "Value {} for {prop} is not allowed and was dropped.",
                    crate::jsnum::json_string_prefix(raw, 60)
                ),
                crate::Range::default(),
            ));
            continue;
        };
        if target != Target::Text {
            out.shape.set(name, Value::Str(value.clone()));
        }
        if target != Target::Shape {
            let key = if name == "color" { "fill" } else { name };
            out.text.set(key, Value::Str(value));
        }
    }
    out
}

/// `replace(/!important/gi, '')`.
fn remove_important(s: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if lower[i..].starts_with("!important") {
            i += "!important".len();
            continue;
        }
        let c = s[i..].chars().next().expect("in bounds");
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// A style-sheet scope for a render id: the id itself when it already is one, else a hash
/// of it (`p-<base36>`).
/// Diagrams use it for the `data-p` attribute and the scoped light/dark style sheet of the
/// `auto` theme, and the theme for its gradient's id.
pub fn style_scope(id: &str) -> String {
    let b = id.as_bytes();
    let ok = (1..=64).contains(&b.len())
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b[1..]
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-');
    if ok {
        return id.to_owned();
    }
    format!("p-{}", hash36(id))
}

/// FNV-1a (32-bit) of `text`'s UTF-16 units, in base 36: a short, stable id part, not a
/// secure hash (upstream's `hash36`).
pub fn hash36(text: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for u in text.encode_utf16() {
        h ^= u32::from(u);
        h = h.wrapping_mul(0x0100_0193);
    }
    to_base36(h)
}

fn to_base36(mut n: u32) -> String {
    if n == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).expect("ascii")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_functions_after_non_ascii_blanks() {
        // U+FEFF is white space to JavaScript; the name before `(` starts after it.
        assert_eq!(check_color("r\u{feff}gba(0, 0, 255, .1)"), None);
        assert_eq!(
            check_color("\u{feff}rgba(0, 0, 255, .1)").as_deref(),
            Some("rgba(0, 0, 255, .1)")
        );
    }

    #[test]
    fn checks_declarations() {
        let mut w = Vec::new();
        let s = check_style(
            &[
                "fill:#f9f".into(),
                "stroke:#333 !important".into(),
                "color:red".into(),
                "stroke-width:4px".into(),
                "fill:#fff".into(),
                "bogus:1".into(),
                "fill:url(#x)".into(),
            ],
            &mut w,
        );
        assert_eq!(s.shape.get("fill"), Some(&Value::Str("#fff".into())));
        assert_eq!(s.shape.0[0].0, "fill");
        assert_eq!(s.text.get("fill"), Some(&Value::Str("red".into())));
        assert_eq!(w.len(), 2);
        assert!(check_color("rgb(0 0 0 / 0.5)").is_some());
        assert!(check_color("var(--evil)").is_none());
        assert_eq!(style_scope("mermaid"), "mermaid");
    }
}
