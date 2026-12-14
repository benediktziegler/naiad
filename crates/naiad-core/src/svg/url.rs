// Ported from @mermaid-js/core 13.0.0-beta.6, `src/svg/url.ts`. The stripping of characters
// that could hide a scheme is a port of @braintree/sanitize-url
// (https://github.com/braintree/sanitize-url, MIT, (c) 2017 Braintree) as Pele reimplements it
// (src/util/url.ts @ 3a2f075).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).
// @braintree/sanitize-url: Copyright (c) 2017 Braintree. MIT License (see THIRD_PARTY_NOTICES).

//! Link and image URL checks: control characters, entity codes and escapes that could hide a
//! scheme are stripped, the scheme must be on an allow-list (checked on the raw and the
//! percent-decoded form), and network paths are refused.

use crate::preprocess::js_trim;
use crate::{Diagnostic, Range};

/// The security level of a render.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SecurityLevel {
    /// Links may use `http`, `https` and `mailto` (or the integrator's schemes).
    #[default]
    Strict,
    /// As `Strict` for links; upstream turns click callbacks on.
    Loose,
    /// Only relative links, and relative or raster data URL images.
    Stricter,
}

const DEFAULT_SCHEMES: &[&str] = &["http", "https", "mailto"];

/// Levels that v13 retired: they act as `strict`, with a warning.
const RETIRED_LEVELS: [&str; 3] = ["antiscript", "sandbox", "default"];

/// Maps a configured `securityLevel` (upstream's `resolveSecurityLevel`) to one of the three
/// v13 levels: unset or `"strict"` is [`SecurityLevel::Strict`], `"loose"` and `"stricter"`
/// resolve as themselves, and anything else is `strict` with a `SECURITY_LEVEL` warning (the
/// retired `antiscript`, `sandbox` and `default` by name, other values as JSON).
pub fn resolve_security_level(
    value: Option<&serde_json::Value>,
    warnings: &mut Vec<Diagnostic>,
) -> SecurityLevel {
    use serde_json::Value;
    let value = match value {
        None | Some(Value::Null) => return SecurityLevel::Strict,
        Some(Value::String(s)) if s == "strict" => return SecurityLevel::Strict,
        Some(Value::String(s)) if s == "loose" => return SecurityLevel::Loose,
        Some(Value::String(s)) if s == "stricter" => return SecurityLevel::Stricter,
        Some(v) => v,
    };
    let shown = js_string(value);
    let message = if RETIRED_LEVELS.contains(&shown.as_str()) {
        format!("securityLevel \"{shown}\" is no longer supported and is treated as \"strict\".")
    } else {
        format!(
            "Unknown securityLevel {}; using \"strict\".",
            crate::jsnum::json_stringify(value)
        )
    };
    warnings.push(Diagnostic::warning(
        "SECURITY_LEVEL",
        message,
        Range::default(),
    ));
    SecurityLevel::Strict
}

/// JavaScript's `String(value)` of a JSON value.
fn js_string(value: &serde_json::Value) -> String {
    use serde_json::Value;
    match value {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => crate::jsnum::to_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .map(|v| {
                if v.is_null() {
                    String::new()
                } else {
                    js_string(v)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

fn is_ctrl(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{2000}'..='\u{200d}' | '\u{feff}' | '\u{fffe}' | '\u{ffff}')
}

fn strip_ctrl(s: &str) -> String {
    s.chars().filter(|&c| !is_ctrl(c)).collect()
}

fn code_point(n: u64) -> String {
    if n > 0 && n <= 0x10ffff {
        // A surrogate code point would be a lone half, which the control strip removes.
        char::from_u32(n as u32)
            .map(String::from)
            .unwrap_or_default()
    } else {
        String::new()
    }
}

/// JavaScript `decodeURIComponent`, or `None` where it throws.
fn decode_uri_component(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let hex = |i: usize| -> Option<u8> {
        let h = s.get(i + 1..i + 3)?;
        if h.bytes().all(|c| c.is_ascii_hexdigit()) {
            u8::from_str_radix(h, 16).ok()
        } else {
            None
        }
    };
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'%' {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let first = hex(i)?;
        i += 3;
        if first < 0x80 {
            out.push(first);
            continue;
        }
        let n = match first {
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf7 => 4,
            _ => return None,
        };
        let mut seq = vec![first];
        for _ in 1..n {
            if b.get(i) != Some(&b'%') {
                return None;
            }
            let c = hex(i)?;
            if c & 0xc0 != 0x80 {
                return None;
            }
            seq.push(c);
            i += 3;
        }
        std::str::from_utf8(&seq).ok()?;
        out.extend(seq);
    }
    String::from_utf8(out).ok()
}

fn decode_percent(uri: &str) -> String {
    decode_uri_component(uri).unwrap_or_else(|| uri.to_owned())
}

fn named(name: &str) -> Option<&'static str> {
    Some(match name {
        "colon" => ":",
        "Tab" => "\t",
        "NewLine" => "\n",
        "sol" => "/",
        "bsol" => "\\",
        "period" => ".",
        "num" => "#",
        "quest" => "?",
        "percnt" => "%",
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        _ => return None,
    })
}

fn run(b: &[u8], i: usize, max: usize, ok: fn(u8) -> bool) -> usize {
    let mut j = i;
    while j < b.len() && j - i < max && ok(b[j]) {
        j += 1;
    }
    j - i
}

/// Global replace of `&#(?:[xX]([0-9a-fA-F]{1,8})|(\d{1,10}));?`.
fn numeric_entities(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut from = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'&' && b.get(i + 1) == Some(&b'#') {
            let j = i + 2;
            let hit = if matches!(b.get(j), Some(b'x' | b'X')) {
                let n = run(b, j + 1, 8, |c| c.is_ascii_hexdigit());
                (n > 0).then(|| {
                    (
                        u64::from_str_radix(&s[j + 1..j + 1 + n], 16).unwrap_or(0),
                        j + 1 + n,
                    )
                })
            } else {
                None
            };
            let hit = hit.or_else(|| {
                let n = run(b, j, 10, |c| c.is_ascii_digit());
                (n > 0).then(|| (s[j..j + n].parse::<u64>().unwrap_or(0), j + n))
            });
            if let Some((code, mut end)) = hit {
                if b.get(end) == Some(&b';') {
                    end += 1;
                }
                out.push_str(&s[from..i]);
                out.push_str(&code_point(code));
                i = end;
                from = end;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&s[from..]);
    out
}

/// Global replace of `<lead>([a-zA-Z]{2,8});` (and `<lead>(\d{1,10});` when `digits`).
fn named_entities(s: &str, lead: u8, digits: bool) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut from = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] == lead {
            let n = run(b, i + 1, usize::MAX, |c| c.is_ascii_alphabetic());
            if (2..=8).contains(&n) && b.get(i + 1 + n) == Some(&b';') {
                let name = &s[i + 1..i + 1 + n];
                let end = i + 2 + n;
                out.push_str(&s[from..i]);
                out.push_str(named(name).unwrap_or(&s[i..end]));
                i = end;
                from = end;
                continue;
            }
            if digits && n == 0 {
                let d = run(b, i + 1, 10, |c| c.is_ascii_digit());
                if d > 0 && b.get(i + 1 + d) == Some(&b';') {
                    let code = s[i + 1..i + 1 + d].parse::<u64>().unwrap_or(0);
                    let end = i + 2 + d;
                    out.push_str(&s[from..i]);
                    out.push_str(&code_point(code));
                    i = end;
                    from = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.push_str(&s[from..]);
    out
}

/// Global removal of `(?:\\|%5[cC])(?:%(?:6[eE]|72|74)|[nrt])`.
fn ws_escapes(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut from = 0;
    let mut i = 0;
    while i < b.len() {
        let lead = if b[i] == b'\\' {
            1
        } else if b[i] == b'%'
            && b.get(i + 1) == Some(&b'5')
            && matches!(b.get(i + 2), Some(b'c' | b'C'))
        {
            3
        } else {
            0
        };
        if lead > 0 {
            let j = i + lead;
            let tail = if matches!(b.get(j), Some(b'n' | b'r' | b't')) {
                1
            } else if b.get(j) == Some(&b'%') {
                match (b.get(j + 1), b.get(j + 2)) {
                    (Some(b'6'), Some(b'e' | b'E')) | (Some(b'7'), Some(b'2' | b'4')) => 3,
                    _ => 0,
                }
            } else {
                0
            };
            if tail > 0 {
                out.push_str(&s[from..i]);
                i = j + tail;
                from = i;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&s[from..]);
    out
}

fn decode_once(text: &str, mermaid: bool) -> String {
    let mut out = named_entities(&numeric_entities(text), b'&', false);
    if mermaid {
        out = named_entities(&out, b'#', true);
    }
    ws_escapes(&strip_ctrl(&out))
}

fn unwrap(url: &str, deep: bool) -> Option<String> {
    let start = if deep {
        decode_percent(url)
    } else {
        url.to_owned()
    };
    let mut out = js_trim(&strip_ctrl(&start)).to_owned();
    for _ in 0..32 {
        let mut next = js_trim(&decode_once(&out, deep)).to_owned();
        if deep {
            next = decode_percent(&next);
        }
        if next == out {
            return Some(out);
        }
        out = next;
    }
    None
}

/// Schemes that can run script or read local files: refused even when `linkSchemes` lists them
/// (`/^(?:javascript|vbscript|data|file)$/i`).
fn forbidden(scheme: &str) -> bool {
    ["javascript", "vbscript", "data", "file"]
        .iter()
        .any(|f| scheme.eq_ignore_ascii_case(f))
}

fn allowed(url: &str, schemes: &[&str]) -> bool {
    let b = url.as_bytes();
    let slash = |c: u8| c == b'/' || c == b'\\';
    if (b.len() >= 2 && slash(b[0]) && slash(b[1])) || url.contains(['<', '>']) {
        return false;
    }
    // `^([a-zA-Z][a-zA-Z0-9+.-]*):`
    if b.first().is_some_and(u8::is_ascii_alphabetic) {
        let n = 1 + run(b, 1, usize::MAX, |c| {
            c.is_ascii_alphanumeric() || matches!(c, b'+' | b'.' | b'-')
        });
        if b.get(n) == Some(&b':') {
            let scheme = url[..n].to_ascii_lowercase();
            return !forbidden(&scheme) && schemes.contains(&scheme.as_str());
        }
    }
    true
}

fn shown(url: &str) -> String {
    crate::jsnum::json_string_prefix(url, 200)
}

/// Checks a link URL: the URL to write (control characters and entity codes removed,
/// percent escapes kept), or `None` with a `URL_REFUSED` warning.
pub fn check_url(
    url: &str,
    level: SecurityLevel,
    link_schemes: Option<&[String]>,
    warnings: &mut Vec<Diagnostic>,
) -> Option<String> {
    let custom: Vec<&str>;
    let schemes: &[&str] = match (level, link_schemes) {
        (SecurityLevel::Stricter, _) => &[],
        (_, Some(list)) => {
            custom = list
                .iter()
                .map(String::as_str)
                .filter(|s| !forbidden(s))
                .collect();
            &custom
        }
        _ => DEFAULT_SCHEMES,
    };
    let kept = unwrap(url, false);
    let decoded = unwrap(url, true);
    if let (Some(k), Some(d)) = (&kept, &decoded)
        && !k.is_empty()
        && allowed(k, schemes)
        && allowed(d, schemes)
    {
        return kept;
    }
    let why = if level == SecurityLevel::Stricter || schemes.is_empty() {
        "only relative links are allowed".to_owned()
    } else {
        format!("only {} and relative links are allowed", schemes.join(", "))
    };
    warnings.push(Diagnostic::warning(
        "URL_REFUSED",
        format!("The link {} was removed: {why}.", shown(url)),
        Range::default(),
    ));
    None
}

/// `^data:image\/(?:png|jpeg|gif|webp)(?:;base64)?,`, case-insensitive, without markup.
fn is_image_data_url(url: &str) -> bool {
    let l = url.to_ascii_lowercase();
    let Some(rest) = l.strip_prefix("data:image/") else {
        return false;
    };
    let Some(rest) = ["png", "jpeg", "gif", "webp"]
        .iter()
        .find_map(|t| rest.strip_prefix(t))
    else {
        return false;
    };
    let rest = rest.strip_prefix(";base64").unwrap_or(rest);
    rest.starts_with(',') && !url.contains(['<', '>'])
}

/// Checks an image source: relative, `http`/`https` (not under `stricter`), or a raster data
/// URL.
pub fn check_image_url(
    url: &str,
    level: SecurityLevel,
    warnings: &mut Vec<Diagnostic>,
) -> Option<String> {
    let schemes: &[&str] = if level == SecurityLevel::Stricter {
        &[]
    } else {
        &["http", "https"]
    };
    let kept = unwrap(url, false);
    let decoded = unwrap(url, true);
    if let (Some(k), Some(d)) = (&kept, &decoded)
        && !k.is_empty()
    {
        if is_image_data_url(k) && is_image_data_url(d) {
            return kept;
        }
        if allowed(k, schemes) && allowed(d, schemes) {
            return kept;
        }
    }
    let why = if level == SecurityLevel::Stricter {
        "only relative and data:image sources are allowed"
    } else {
        "only http, https, relative and data:image (png, jpeg, gif, webp) sources are allowed"
    };
    warnings.push(Diagnostic::warning(
        "URL_REFUSED",
        format!("The image {} was removed: {why}.", shown(url)),
        Range::default(),
    ));
    None
}

/// Keeps the v12 link targets; any other value is dropped with a warning.
pub fn check_link_target(target: Option<&str>, warnings: &mut Vec<Diagnostic>) -> Option<String> {
    let t = target.filter(|t| !t.is_empty())?;
    if matches!(t, "_self" | "_blank" | "_parent" | "_top") {
        return Some(t.to_owned());
    }
    warnings.push(Diagnostic::warning(
        "LINK_TARGET_DROPPED",
        format!(
            "Link target {} was dropped: use _self, _blank, _parent or _top.",
            crate::jsnum::json_string_prefix(t, 100)
        ),
        Range::default(),
    ));
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_security_levels() {
        let level = |json: &str| {
            let mut w = Vec::new();
            let v: serde_json::Value = serde_json::from_str(json).unwrap();
            let l = resolve_security_level(Some(&v), &mut w);
            (l, w.into_iter().map(|d| d.message).collect::<Vec<_>>())
        };
        assert_eq!(level(r#""strict""#), (SecurityLevel::Strict, vec![]));
        assert_eq!(level(r#""stricter""#), (SecurityLevel::Stricter, vec![]));
        assert_eq!(level(r#""loose""#), (SecurityLevel::Loose, vec![]));
        assert_eq!(level("null"), (SecurityLevel::Strict, vec![]));
        let retired =
            "securityLevel \"sandbox\" is no longer supported and is treated as \"strict\".";
        assert_eq!(level(r#""sandbox""#).1, [retired]);
        // `String(["sandbox"])` is `sandbox`, as upstream reads it.
        assert_eq!(level(r#"["sandbox"]"#).1, [retired]);
        assert_eq!(
            level(r#""default""#).1,
            ["securityLevel \"default\" is no longer supported and is treated as \"strict\"."]
        );
        assert_eq!(
            level("5.0").1,
            ["Unknown securityLevel 5; using \"strict\"."]
        );
        assert_eq!(
            level(r#""Strict""#).1,
            ["Unknown securityLevel \"Strict\"; using \"strict\"."]
        );
    }

    #[test]
    fn checks_urls() {
        let mut w = Vec::new();
        let ok = |u: &str, w: &mut Vec<Diagnostic>| check_url(u, SecurityLevel::Strict, None, w);
        assert_eq!(
            ok("https://example.com", &mut w).as_deref(),
            Some("https://example.com")
        );
        assert_eq!(ok("page.html", &mut w).as_deref(), Some("page.html"));
        assert_eq!(ok("javascript:alert(1)", &mut w), None);
        assert_eq!(ok("java&#115;cript:alert(1)", &mut w), None);
        assert_eq!(ok("jav%61script:alert(1)", &mut w), None);
        assert_eq!(ok("//evil.com", &mut w), None);
        assert_eq!(ok("java#colon;x", &mut w), None);
        assert_eq!(ok("a%ZZb#58;c", &mut w).as_deref(), Some("a%ZZb#58;c"));
        assert_eq!(w.len(), 5);
    }
}
