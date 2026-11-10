// Ported from mermaid 12.3.0, `src/utils.ts` (`formatUrl`), and @braintree/sanitize-url
// 7.1.2, `src/index.ts` and `src/constants.ts`, which it calls.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// @braintree/sanitize-url: Copyright (c) 2017 Braintree. MIT License (see THIRD_PARTY_NOTICES).

//! A `click … href` link as v12 keeps it: trimmed, then `sanitizeUrl` (the default security
//! level is `strict`). `sanitizeUrl` normalizes `http:` and `https:` links with the WHATWG URL
//! parser; naiad does the part of that common links need (scheme and host lower-cased, an
//! empty path made `/`, dot segments resolved, the characters URLs escape percent-encoded)
//! and refuses hosts the parser refuses.

use naiad_core::preprocess::{is_space, js_trim};

const BLANK_URL: &str = "about:blank";

/// `ctrlCharactersRegex`: `[\u0000-\u001F\u007F-\u009F -‍﻿]`.
fn is_ctrl(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{2000}'..='\u{200d}' | '\u{feff}')
}

/// `formatUrl(link, config)` at the `strict` security level: `undefined` for a blank link.
pub fn format_url(link: &str) -> Option<String> {
    let url = js_trim(link);
    if url.is_empty() {
        return None;
    }
    Some(sanitize_url(url))
}

/// `decodeURIComponent`, or the text as it is when it does not decode.
fn decode_uri(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = |k: usize| -> Option<u8> {
                let h = b.get(k..k + 2)?;
                u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()
            };
            let Some(first) = hex(i + 1) else {
                return s.to_owned();
            };
            let n = match first {
                0x00..=0x7f => 1,
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => return s.to_owned(),
            };
            let mut bytes = vec![first];
            for k in 1..n {
                if b.get(i + 3 * k) != Some(&b'%') {
                    return s.to_owned();
                }
                let Some(next) = hex(i + 3 * k + 1) else {
                    return s.to_owned();
                };
                bytes.push(next);
            }
            if std::str::from_utf8(&bytes).is_err() {
                return s.to_owned();
            }
            out.extend(bytes);
            i += 3 * n;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

/// `/&#(\w+)(^\w|;)?/g`: the next match at or after `from` (start, end, digits).
fn html_entity(s: &str, from: usize) -> Option<(usize, usize, &str)> {
    let mut at = from;
    while let Some(k) = s[at..].find("&#") {
        let start = at + k;
        let digits_start = start + 2;
        let n = s[digits_start..]
            .bytes()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
            .count();
        if n > 0 {
            let mut end = digits_start + n;
            if s.as_bytes().get(end) == Some(&b';') {
                end += 1;
            }
            return Some((start, end, &s[digits_start..digits_start + n]));
        }
        at = start + 1;
    }
    None
}

/// `String.fromCharCode(dec)`: the digits read as a number, wrapped to 16 bits.
fn from_char_code(dec: &str) -> String {
    let n = naiad_core::jsnum::parse_number(dec);
    let unit = if n.is_finite() {
        (n.trunc().rem_euclid(65536.0)) as u16
    } else {
        0
    };
    String::from_utf16_lossy(&[unit])
}

fn decode_html_characters(s: &str) -> String {
    let s: String = s.chars().filter(|&c| !is_ctrl(c)).collect();
    let mut out = String::with_capacity(s.len());
    let mut at = 0;
    while let Some((start, end, dec)) = html_entity(&s, at) {
        out.push_str(&s[at..start]);
        out.push_str(&from_char_code(dec));
        at = end;
    }
    out.push_str(&s[at..]);
    out
}

/// `/&(newline|tab);/gi`: the next match at or after `from`.
fn html_ctrl_entity(s: &str, from: usize) -> Option<(usize, usize)> {
    let lower = s[from..].to_ascii_lowercase();
    ["&newline;", "&tab;"]
        .iter()
        .filter_map(|p| lower.find(p).map(|k| (from + k, from + k + p.len())))
        .min()
}

fn remove_html_ctrl_entities(s: &str) -> String {
    let mut out = String::new();
    let mut at = 0;
    while let Some((a, b)) = html_ctrl_entity(s, at) {
        out.push_str(&s[at..a]);
        at = b;
    }
    out.push_str(&s[at..]);
    out
}

/// `/(\\|%5[cC])((%(6[eE]|72|74))|[nrt])/g`: the next match at or after `from`.
fn whitespace_escape(s: &str, from: usize) -> Option<(usize, usize)> {
    let b = s.as_bytes();
    let mut i = from;
    while i < b.len() {
        let lead = if b[i] == b'\\' {
            Some(1)
        } else if b[i..].len() >= 3 && b[i] == b'%' && b[i + 1] == b'5' && (b[i + 2] | 0x20) == b'c'
        {
            Some(3)
        } else {
            None
        };
        if let Some(l) = lead {
            let j = i + l;
            let r = &b[j..];
            let n = if r.len() >= 3
                && r[0] == b'%'
                && ((r[1] == b'6' && (r[2] | 0x20) == b'e')
                    || (r[1] == b'7' && (r[2] == b'2' || r[2] == b'4')))
            {
                Some(3)
            } else if matches!(r.first(), Some(b'n' | b'r' | b't')) {
                Some(1)
            } else {
                None
            };
            if let Some(n) = n {
                return Some((i, j + n));
            }
        }
        i += 1;
    }
    None
}

fn remove_whitespace_escapes(s: &str) -> String {
    let mut out = String::new();
    let mut at = 0;
    while let Some((a, b)) = whitespace_escape(s, at) {
        out.push_str(&s[at..a]);
        at = b;
    }
    out.push_str(&s[at..]);
    out
}

/// The first match of `/^.+(:|&colon;)/gim`: on the first line (in `m` mode, any line) that
/// has one, from its start to its last `:` or `&colon;`.
fn url_scheme(s: &str) -> Option<&str> {
    let mut line_start = 0;
    for (k, c) in s.char_indices().chain(std::iter::once((s.len(), '\n'))) {
        if matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            let line = &s[line_start..k];
            let lower = line.to_ascii_lowercase();
            let colon = line.rfind(':').filter(|&p| p > 0).map(|p| p + 1);
            let entity = lower
                .rfind("&colon;")
                .filter(|&p| p > 0)
                .map(|p| p + "&colon;".len());
            if let Some(end) = colon.into_iter().chain(entity).max() {
                return Some(&s[line_start..line_start + end]);
            }
            line_start = k + c.len_utf8();
        }
    }
    None
}

/// `/^([^\w]*)(javascript|data|vbscript)/im` on the scheme.
fn invalid_protocol(scheme: &str) -> bool {
    scheme
        .split(['\n', '\r', '\u{2028}', '\u{2029}'])
        .any(|line| {
            let rest = line.trim_start_matches(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
            let rest = rest.to_ascii_lowercase();
            ["javascript", "data", "vbscript"]
                .iter()
                .any(|p| rest.starts_with(p))
        })
}

/// `sanitizeUrl`.
pub fn sanitize_url(url: &str) -> String {
    if url.is_empty() {
        return BLANK_URL.into();
    }
    let mut decoded = decode_uri(js_trim(url));
    // Each pass shortens the text or leaves nothing to decode; the bound is a guard.
    for _ in 0..64 {
        decoded = decode_html_characters(&decoded);
        decoded = remove_html_ctrl_entities(&decoded);
        decoded = decoded.chars().filter(|&c| !is_ctrl(c)).collect();
        decoded = remove_whitespace_escapes(&decoded);
        decoded = js_trim(&decoded).to_owned();
        decoded = decode_uri(&decoded);
        let more = decoded.chars().any(is_ctrl)
            || html_entity(&decoded, 0).is_some()
            || html_ctrl_entity(&decoded, 0).is_some()
            || whitespace_escape(&decoded, 0).is_some();
        if !more {
            break;
        }
    }
    if decoded.is_empty() {
        return BLANK_URL.into();
    }
    if decoded.starts_with(['.', '/']) {
        return decoded;
    }
    let trimmed = decoded.trim_start_matches(is_space);
    let Some(scheme) = url_scheme(trimmed) else {
        return decoded;
    };
    let scheme = js_trim(&scheme.to_lowercase()).to_owned();
    if invalid_protocol(&scheme) {
        return BLANK_URL.into();
    }
    let back = trimmed.replace('\\', "/");
    if scheme == "mailto:" || scheme.contains("://") {
        return back;
    }
    if scheme == "http:" || scheme == "https:" {
        return whatwg(&back).unwrap_or_else(|| BLANK_URL.into());
    }
    back
}

/// The WHATWG percent-encode sets a URL's parts use.
fn encode(s: &str, set: impl Fn(char) -> bool) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() && !c.is_ascii_control() && !set(c) {
            out.push(c);
        } else {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

/// `new URL(url).toString()` for an `http:` or `https:` URL, with the scheme and host
/// lower-cased; `None` where `URL.canParse` is false.
fn whatwg(url: &str) -> Option<String> {
    // Leading and trailing C0 controls and spaces go; tabs and line breaks anywhere.
    let url: String = url
        .trim_matches(|c: char| c <= ' ')
        .chars()
        .filter(|&c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    let colon = url.find(':')?;
    let scheme = url[..colon].to_ascii_lowercase();
    let rest = url[colon + 1..].trim_start_matches('/');
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let tail = &rest[end..];
    let (userinfo, hostport) = match authority.rfind('@') {
        Some(k) => (Some(&authority[..k]), &authority[k + 1..]),
        None => (None, authority),
    };
    let (host, port) = match hostport.rfind(':') {
        Some(k) if !hostport.starts_with('[') || hostport[..k].ends_with(']') => {
            (&hostport[..k], Some(&hostport[k + 1..]))
        }
        _ => (hostport, None),
    };
    if host.is_empty() || !host.is_ascii() {
        return None;
    }
    let forbidden = |c: char| {
        c.is_ascii_control()
            || matches!(
                c,
                ' ' | '#' | '%' | '/' | ':' | '<' | '>' | '?' | '@' | '[' | '\\' | ']' | '^' | '|'
            )
    };
    if !host.starts_with('[') && host.chars().any(forbidden) {
        return None;
    }
    let host = host.to_ascii_lowercase();
    let port = match port {
        None | Some("") => None,
        Some(p) => {
            let n: u32 = p
                .parse()
                .ok()
                .filter(|_| p.bytes().all(|b| b.is_ascii_digit()))?;
            if n > 65535 {
                return None;
            }
            let default = if scheme == "http" { 80 } else { 443 };
            (n != default).then_some(n)
        }
    };
    let (path_part, after_path) = match tail.find(['?', '#']) {
        Some(k) => (&tail[..k], &tail[k..]),
        None => (tail, ""),
    };
    let (query, fragment) = match after_path.find('#') {
        Some(k) => (&after_path[..k], Some(&after_path[k + 1..])),
        None => (after_path, None),
    };
    // Dot segments.
    let mut segments: Vec<&str> = Vec::new();
    let parts: Vec<&str> = path_part.split('/').skip(1).collect();
    for (i, seg) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        match seg.to_ascii_lowercase().as_str() {
            "." | "%2e" => {
                if last {
                    segments.push("");
                }
            }
            ".." | ".%2e" | "%2e." | "%2e%2e" => {
                segments.pop();
                if last {
                    segments.push("");
                }
            }
            _ => segments.push(seg),
        }
    }
    let path_set = |c: char| matches!(c, ' ' | '"' | '#' | '<' | '>' | '?' | '`' | '{' | '}');
    let path = if segments.is_empty() {
        "/".to_owned()
    } else {
        segments
            .iter()
            .map(|s| format!("/{}", encode(s, path_set)))
            .collect()
    };
    let mut out = format!("{scheme}://");
    if let Some(u) = userinfo {
        let user_set = |c: char| {
            path_set(c)
                || matches!(
                    c,
                    '/' | ':' | ';' | '=' | '@' | '[' | '\\' | ']' | '^' | '|'
                )
        };
        let (user, pass) = match u.find(':') {
            Some(k) => (&u[..k], Some(&u[k + 1..])),
            None => (u, None),
        };
        let user = encode(user, user_set);
        let pass = pass.map(|p| encode(p, user_set)).unwrap_or_default();
        if !user.is_empty() || !pass.is_empty() {
            out.push_str(&user);
            if !pass.is_empty() {
                out.push(':');
                out.push_str(&pass);
            }
            out.push('@');
        }
    }
    out.push_str(&host);
    if let Some(p) = port {
        out.push_str(&format!(":{p}"));
    }
    out.push_str(&path);
    if !query.is_empty() {
        out.push_str(&encode(query, |c| {
            matches!(c, ' ' | '"' | '#' | '<' | '>' | '\'')
        }));
    }
    if let Some(f) = fragment {
        out.push('#');
        out.push_str(&encode(f, |c| matches!(c, ' ' | '"' | '<' | '>' | '`')));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_like_braintree() {
        assert_eq!(sanitize_url("https://example.com"), "https://example.com/");
        assert_eq!(
            sanitize_url("HTTPS://Example.COM/A b"),
            "https://example.com/A%20b"
        );
        assert_eq!(
            sanitize_url("http://localhost:8080"),
            "http://localhost:8080"
        );
        assert_eq!(sanitize_url("javascript:alert(1)"), BLANK_URL);
        assert_eq!(sanitize_url("&#106;avascript:alert(1)"), BLANK_URL);
        assert_eq!(sanitize_url("/relative"), "/relative");
        assert_eq!(sanitize_url("mailto:a@b.c"), "mailto:a@b.c");
        assert_eq!(sanitize_url("no scheme"), "no scheme");
        assert_eq!(sanitize_url("https://"), BLANK_URL);
        assert_eq!(format_url("  "), None);
    }
}
