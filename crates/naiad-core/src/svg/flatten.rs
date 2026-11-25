//! Makes naiad's SVG drawable by a renderer without CSS custom properties (naiad's own, not
//! a port).
//!
//! naiad's SVG reads its theme through CSS variables: the root's `style` declares aliases
//! (`--_pb:#28253d`, rendered with [`ThemeConfig::literal`](crate::theme::ThemeConfig)
//! so each colour is a plain value), and elements paint with `fill="var(--_pb)"`. resvg knows
//! no `var()`, so this pass substitutes them, gives the root a fixed size, and counts what the
//! raster cannot draw. `naiad-raster` draws the result with resvg, and
//! `naiad::render_flat_svg` hands it to integrators that draw SVG with usvg or resvg themselves.

use std::collections::HashMap;

use super::esc_attr;
use crate::theme::color::{format_color, parse_color};

/// Nested `var()` deeper than this is treated as a cycle.
const MAX_DEPTH: usize = 32;
/// A substituted value longer than this is dropped (fallbacks can grow exponentially).
const MAX_VALUE: usize = 16 * 1024;

/// What [`flatten`] found.
#[derive(Debug, Default)]
pub struct Flattened {
    /// The SVG, without `var()`.
    pub svg: String,
    /// The `viewBox` size: the image size at scale 1.
    pub size: Option<(f64, f64)>,
    /// `<image>` elements, which the raster does not fetch.
    pub images: usize,
    /// `<foreignObject>` elements (HTML labels), which resvg does not draw.
    pub foreign: usize,
    /// The root's `viewBox` when its size is infinite or too large for resvg's 32-bit floats.
    pub oversized: Option<String>,
}

/// Substitutes every `var()` in attributes and `style` declarations with the root's custom
/// properties, drops what does not resolve (the renderer's default applies, as a browser's
/// "invalid at computed-value time" does), and sizes the root `<svg>` to its `viewBox`.
pub fn flatten(svg: &str) -> Flattened {
    let mut out = Flattened {
        svg: String::with_capacity(svg.len()),
        ..Flattened::default()
    };
    let mut vars: HashMap<String, String> = HashMap::new();
    let mut root = true;
    let mut rest = svg;
    while let Some(lt) = rest.find('<') {
        out.svg.push_str(&rest[..lt]);
        rest = &rest[lt..];
        let is_tag = rest[1..].starts_with(|c: char| c.is_ascii_alphabetic());
        if !is_tag {
            // An end tag, comment, declaration or processing instruction: copied up to its end.
            let end = if rest.starts_with("<!--") {
                rest.find("-->").map_or(rest.len(), |i| i + 3)
            } else {
                rest.find('>').map_or(rest.len(), |i| i + 1)
            };
            out.svg.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let Some((mut tag, len)) = parse_tag(rest) else {
            out.svg.push_str(rest);
            rest = "";
            break;
        };
        rest = &rest[len..];
        match tag.name {
            "image" => out.images += 1,
            "foreignObject" => out.foreign += 1,
            _ => {}
        }
        if root {
            root = false;
            tag.root = true;
            if let Some(style) = tag.attr("style") {
                for (name, value) in declarations(&style) {
                    if name.starts_with("--") {
                        vars.insert(name.to_owned(), value.trim().to_owned());
                    }
                }
            }
            if let Some(v) = tag.attr("viewBox") {
                out.size = view_box_size(&v);
                if too_large(&v) {
                    out.size = None;
                    out.oversized = Some(v);
                }
            }
        }
        write_tag(&mut out, &tag, &vars);
    }
    out.svg.push_str(rest);
    out
}

/// A start tag: its name, its attributes (values unescaped), whether it closes itself, and
/// whether it is the document's root (nested `<svg>` icons are not).
struct Tag<'a> {
    name: &'a str,
    attrs: Vec<(&'a str, String)>,
    empty: bool,
    root: bool,
}

impl Tag<'_> {
    fn attr(&self, name: &str) -> Option<String> {
        self.attrs
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.clone())
    }
}

/// Reads the start tag at the start of `s` (which begins with `<` and a letter), returning it
/// and its length in bytes; `None` when it does not end.
fn parse_tag(s: &str) -> Option<(Tag<'_>, usize)> {
    let b = s.as_bytes();
    let mut i = 1;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' && b[i] != b'/' {
        i += 1;
    }
    let name = &s[1..i];
    let mut attrs = Vec::new();
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        match b.get(i)? {
            b'>' => {
                return Some((
                    Tag {
                        name,
                        attrs,
                        empty: false,
                        root: false,
                    },
                    i + 1,
                ));
            }
            b'/' => {
                if b.get(i + 1) != Some(&b'>') {
                    return None;
                }
                return Some((
                    Tag {
                        name,
                        attrs,
                        empty: true,
                        root: false,
                    },
                    i + 2,
                ));
            }
            _ => {}
        }
        let start = i;
        while i < b.len() && b[i] != b'=' && !b[i].is_ascii_whitespace() && b[i] != b'>' {
            i += 1;
        }
        let attr = &s[start..i];
        if b.get(i) != Some(&b'=') {
            // A bare attribute: not in naiad's output; kept as an empty value.
            attrs.push((attr, String::new()));
            continue;
        }
        i += 1;
        let quote = *b.get(i)?;
        if quote != b'"' && quote != b'\'' {
            return None;
        }
        let end = i + 1 + s[i + 1..].find(quote as char)?;
        attrs.push((attr, unescape(&s[i + 1..end])));
        i = end + 1;
    }
}

/// XML character references in an attribute value, decoded.
fn unescape(v: &str) -> String {
    if !v.contains('&') {
        return v.to_owned();
    }
    let mut out = String::with_capacity(v.len());
    let mut rest = v;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let Some(semi) = rest.find(';').filter(|&i| i <= 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..semi];
        let ch = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Writes `tag` with its `var()` substituted.
fn write_tag(out: &mut Flattened, tag: &Tag<'_>, vars: &HashMap<String, String>) {
    let svg = &mut out.svg;
    svg.push('<');
    svg.push_str(tag.name);
    for (name, value) in &tag.attrs {
        let value = if tag.root && *name == "style" {
            // The aliases are substituted; `max-width` has no meaning at a fixed size.
            continue;
        } else if tag.root && (*name == "width" || *name == "height") {
            match (out.size, *name) {
                (Some((w, _)), "width") => Some(w.to_string()),
                (Some((_, h)), _) => Some(h.to_string()),
                (None, _) => Some(value.clone()),
            }
        } else if *name == "style" {
            Some(style(value, vars))
        } else {
            substitute(value, vars, 0).map(|v| paint(name, v))
        };
        if let Some(value) = value {
            svg.push(' ');
            svg.push_str(name);
            svg.push_str("=\"");
            svg.push_str(&esc_attr(&value));
            svg.push('"');
        }
    }
    if tag.root && out.size.is_some() && tag.attr("height").is_none() {
        let (_, h) = out.size.unwrap_or_default();
        svg.push_str(" height=\"");
        svg.push_str(&h.to_string());
        svg.push('"');
    }
    svg.push_str(if tag.empty { "/>" } else { ">" });
}

/// A colour property's value as `#rrggbb[aa]` where naiad reads it, so the renderer sees a
/// syntax it knows (CSS Color 4 forms such as `rgb(0 0 0 / 0.5)`).
fn paint(name: &str, value: String) -> String {
    let colour = matches!(
        name,
        "fill" | "stroke" | "stop-color" | "flood-color" | "lighting-color" | "color"
    );
    if colour && let Some(c) = parse_color(value.trim()) {
        return format_color(c);
    }
    value
}

/// A `style` attribute with each declaration's `var()` substituted; a declaration that does
/// not resolve is dropped.
fn style(value: &str, vars: &HashMap<String, String>) -> String {
    let mut out = String::new();
    for (name, v) in declarations(value) {
        if name.starts_with("--") {
            continue;
        }
        if let Some(v) = substitute(v, vars, 0) {
            if !out.is_empty() {
                out.push(';');
            }
            out.push_str(name);
            out.push(':');
            out.push_str(&paint(name, v));
        }
    }
    out
}

/// The `name: value` declarations of a `style` attribute, split at top-level semicolons.
fn declarations(style: &str) -> Vec<(&str, &str)> {
    split_top(style, ';')
        .into_iter()
        .filter_map(|d| {
            let (name, value) = d.split_once(':')?;
            let name = name.trim();
            (!name.is_empty()).then_some((name, value))
        })
        .collect()
}

/// `s` split at each `sep` outside parentheses and quotes.
fn split_top(s: &str, sep: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut quote = None;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth = depth.saturating_sub(1),
            (None, c) if c == sep && depth == 0 => {
                parts.push(&s[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts
}

/// `value` with every `var(--name[, fallback])` replaced, as CSS substitutes it; `None` when a
/// variable is unset without a fallback, or the nesting is too deep.
fn substitute(value: &str, vars: &HashMap<String, String>, depth: usize) -> Option<String> {
    if !value.contains("var(") {
        return Some(value.to_owned());
    }
    if depth > MAX_DEPTH {
        return None;
    }
    let mut out = String::new();
    let mut rest = value;
    while let Some(at) = rest.find("var(") {
        out.push_str(&rest[..at]);
        let inner_start = at + 4;
        let close = matching_paren(&rest[inner_start..])? + inner_start;
        let inner = &rest[inner_start..close];
        let (name, fallback) = match split_top(inner, ',').as_slice() {
            [name] => (name.trim(), None),
            _ => {
                let comma = inner.find(',')?;
                (inner[..comma].trim(), Some(inner[comma + 1..].trim_start()))
            }
        };
        let resolved = match vars.get(name) {
            Some(v) => substitute(v, vars, depth + 1),
            None => None,
        };
        let resolved = match (resolved, fallback) {
            (Some(v), _) => v,
            (None, Some(f)) => substitute(f, vars, depth + 1)?,
            (None, None) => return None,
        };
        out.push_str(&resolved);
        if out.len() > MAX_VALUE {
            return None;
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// The index of the `)` that closes a group whose `(` precedes `s`.
fn matching_paren(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote = None;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') if depth == 0 => return Some(i),
            (None, ')') => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The width and height of a `viewBox`, when both are positive and finite.
fn view_box_size(v: &str) -> Option<(f64, f64)> {
    let nums: Vec<f64> = v
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|p| !p.is_empty())
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    match nums.as_slice() {
        [_, _, w, h]
            if w.abs() <= f64::from(f32::MAX)
                && h.abs() <= f64::from(f32::MAX)
                && *w > 0.0
                && *h > 0.0 =>
        {
            Some((*w, *h))
        }
        _ => None,
    }
}

/// Whether a `viewBox` has a number that is infinite or past `f32::MAX`.
fn too_large(v: &str) -> bool {
    v.split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.parse::<f64>().ok())
        .any(|n| !n.is_nan() && n.abs() > f64::from(f32::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn substitutes_nested_variables_and_fallbacks() {
        let v = vars(&[("--_a", "var(--_b)"), ("--_b", "#123456")]);
        assert_eq!(substitute("var(--_a)", &v, 0).as_deref(), Some("#123456"));
        assert_eq!(
            substitute("var(--mermaid-x,var(--_b))", &v, 0).as_deref(),
            Some("#123456")
        );
        assert_eq!(
            substitute("drop-shadow(1px 1px 0 var(--_b))", &v, 0).as_deref(),
            Some("drop-shadow(1px 1px 0 #123456)")
        );
        assert_eq!(substitute("var(--nope)", &v, 0), None);
        assert_eq!(substitute("var(--_a", &v, 0), None);
    }

    #[test]
    fn stops_on_cycles() {
        let v = vars(&[("--a", "var(--b)"), ("--b", "var(--a)")]);
        assert_eq!(substitute("var(--a)", &v, 0), None);
        let v = vars(&[("--a", "var(--x,var(--x,var(--x,var(--a))))")]);
        assert_eq!(substitute("var(--a)", &v, 0), None);
    }

    #[test]
    fn oversized_view_boxes() {
        for v in [
            "0 0 Infinity 400",
            "0 -12.67 600 1e+300",
            "0 0 -inf 1",
            "-1e300 0 10 10",
        ] {
            let f = flatten(&format!("<svg viewBox=\"{v}\"/>"));
            assert_eq!((f.size, f.oversized.as_deref()), (None, Some(v)));
        }
        for v in ["0 0 0 10", "0 0 NaN 1", "x"] {
            assert_eq!(flatten(&format!("<svg viewBox=\"{v}\"/>")).oversized, None);
        }
    }

    #[test]
    fn flattens_a_document() {
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 20 10\" width=\"100%\" \
                   style=\"max-width:20px;--_f:var(--mermaid-f,&quot;A B&quot;, sans-serif);--_c:#ff000080\" \
                   font-family=\"var(--_f)\"><rect fill=\"var(--_c)\" stroke=\"var(--_none)\" \
                   style=\"mix-blend-mode:multiply;fill:var(--_c)\"/><text>var(--_c) &amp; &lt;</text><image href=\"x.png\"/>\
                   <svg width=\"5\" height=\"6\" style=\"fill:var(--_c)\"/><foreignObject/></svg>";
        let f = flatten(svg);
        assert_eq!(f.size, Some((20.0, 10.0)));
        assert_eq!(f.oversized, None);
        assert_eq!((f.images, f.foreign), (1, 1));
        assert_eq!(
            f.svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 20 10\" width=\"20\" \
             font-family=\"&quot;A B&quot;, sans-serif\" height=\"10\"><rect fill=\"#ff000080\" \
             style=\"mix-blend-mode:multiply;fill:#ff000080\"/><text>var(--_c) &amp; &lt;</text><image href=\"x.png\"/>\
             <svg width=\"5\" height=\"6\" style=\"fill:#ff000080\"/><foreignObject/></svg>"
        );
    }

    #[test]
    fn unescapes_references() {
        assert_eq!(unescape("a&amp;b&#x41;&#66;&bogus;&"), "a&bAB&bogus;&");
    }
}
