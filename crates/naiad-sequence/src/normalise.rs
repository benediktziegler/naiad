// Ported from @mermaid-js/diagram-sequence 13.0.0-alpha.2, `src/parser/normalise.ts` and
// `src/parser/colors.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Value conversion as v12's `SequenceDB` did it: `wrap:`/`nowrap:` prefixes, message text,
//! box data and the actor menu texts. Text is otherwise kept as written.

use naiad_core::Severity;
use naiad_core::jsnum;
use naiad_core::preprocess::{is_space, js_trim};
use naiad_core::yaml::{YamlValue, get, parse_yaml};
use serde_json::{Map, Value};

use crate::model::PARTICIPANT_KINDS;

/// A text and its `wrap:`/`nowrap:` prefix.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Message {
    pub text: String,
    pub wrap: Option<bool>,
}

/// v12 `extractWrap` on trimmed text: `wrap:`/`:wrap:` → true, `nowrap:`/`:nowrap:` → false.
pub fn parse_message(s: &str) -> Message {
    let t = js_trim(s);
    let rest = t.strip_prefix(':').unwrap_or(t);
    if let Some(r) = rest.strip_prefix("wrap:") {
        return Message {
            text: js_trim(r).to_owned(),
            wrap: Some(true),
        };
    }
    if let Some(r) = rest.strip_prefix("nowrap:") {
        return Message {
            text: js_trim(r).to_owned(),
            wrap: Some(false),
        };
    }
    Message {
        text: t.to_owned(),
        wrap: None,
    }
}

/// A message or note text: the `:` token's text (trim, drop the `:`, parse).
pub fn message_text(txt: &str) -> Message {
    let t = js_trim(txt);
    let mut cs = t.chars();
    cs.next();
    parse_message(cs.as_str())
}

const NAMED: &str = "aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue \
blueviolet brown burlywood cadetblue chartreuse chocolate coral cornflowerblue cornsilk \
crimson cyan darkblue darkcyan darkgoldenrod darkgray darkgreen darkkhaki darkmagenta \
darkolivegreen darkorange darkorchid darkred darksalmon darkseagreen darkslateblue \
darkslategray darkturquoise darkviolet deeppink deepskyblue dimgray dodgerblue firebrick \
floralwhite forestgreen fuchsia gainsboro ghostwhite gold goldenrod gray green greenyellow \
honeydew hotpink indianred indigo ivory khaki lavender lavenderblush lawngreen \
lemonchiffon lightblue lightcoral lightcyan lightgoldenrodyellow lightgray lightgreen \
lightpink lightsalmon lightseagreen lightskyblue lightslategray lightsteelblue lightyellow \
lime limegreen linen magenta maroon mediumaquamarine mediumblue mediumorchid mediumpurple \
mediumseagreen mediumslateblue mediumspringgreen mediumturquoise mediumvioletred \
midnightblue mintcream mistyrose moccasin navajowhite navy oldlace olive olivedrab orange \
orangered orchid palegoldenrod palegreen paleturquoise palevioletred papayawhip peachpuff \
peru pink plum powderblue purple rebeccapurple red rosybrown royalblue saddlebrown salmon \
sandybrown seagreen seashell sienna silver skyblue slateblue slategray snow springgreen \
tan teal thistle turquoise violet wheat white whitesmoke yellow yellowgreen";

const SYSTEM: &str = "accentcolor accentcolortext activetext buttonborder buttonface buttontext canvas canvastext \
field fieldtext graytext highlight highlighttext linktext mark marktext selecteditem \
selecteditemtext visitedtext activeborder activecaption appworkspace background \
buttonhighlight buttonshadow captiontext inactiveborder inactivecaption \
inactivecaptiontext infobackground infotext menu menutext scrollbar threeddarkshadow \
threedface threedhighlight threedlightshadow threedshadow window windowframe windowtext";

const KEYWORDS: [&str; 6] = [
    "transparent",
    "currentcolor",
    "inherit",
    "initial",
    "unset",
    "revert",
];

fn is_named_color(word: &str) -> bool {
    let w = word.replace("grey", "gray");
    NAMED.split(' ').any(|n| n == w)
}

/// `^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$` (case-insensitive).
fn is_number(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    if matches!(b.first(), Some(b'+' | b'-')) {
        i = 1;
    }
    let d0 = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int = i > d0;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let f0 = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if !int && i == f0 {
            return false;
        }
    } else if !int {
        return false;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let e0 = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == e0 {
            return false;
        }
    }
    i == b.len()
}

fn is_percent(s: &str) -> bool {
    s.strip_suffix('%').is_some_and(is_number)
}

fn is_angle(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    for unit in ["deg", "grad", "rad", "turn"] {
        if let Some(head) = l.strip_suffix(unit) {
            // The lazy `(.*?)` takes the shortest head: `grad` before `rad`.
            return is_number(head);
        }
    }
    is_number(s)
}

fn split_ws(s: &str) -> Vec<&str> {
    s.split(is_space).filter(|x| !x.is_empty()).collect()
}

fn color_args(rgb: bool, body: &str) -> bool {
    let s = js_trim(body);
    if s.contains(',') {
        let a: Vec<&str> = s.split(',').map(js_trim).collect();
        if a.len() != 3 && a.len() != 4 {
            return false;
        }
        let alpha = a.get(3).is_none_or(|x| is_number(x) || is_percent(x));
        let (x, y, z) = (a[0], a[1], a[2]);
        if !rgb {
            return alpha && is_angle(x) && is_percent(y) && is_percent(z);
        }
        let all_numbers = [x, y, z].iter().all(|v| is_number(v));
        return alpha && (all_numbers || [x, y, z].iter().all(|v| is_percent(v)));
    }
    let parts: Vec<&str> = s.split('/').collect();
    if parts.len() > 2 {
        return false;
    }
    let a = split_ws(js_trim(parts[0]));
    // `'x'.trim().split(/\s+/)` of an empty string is `['']`.
    let n = if a.is_empty() { 1 } else { a.len() };
    if n != 3 {
        return false;
    }
    let value = |x: &str| x.eq_ignore_ascii_case("none") || is_number(x) || is_percent(x);
    let alpha_ok = parts.get(1).is_none_or(|al| value(js_trim(al)));
    if !rgb {
        let h = a[0];
        return alpha_ok
            && (h.eq_ignore_ascii_case("none") || is_angle(h))
            && a[1..].iter().all(|x| value(x));
    }
    alpha_ok && a.iter().all(|x| value(x))
}

/// What a browser's `CSS.supports('color', c)` answers for the colours a box line can pass.
pub fn is_css_color(c: &str) -> bool {
    let lower = c.to_lowercase();
    if KEYWORDS.contains(&lower.as_str()) || SYSTEM.split(' ').any(|s| s == lower) {
        return true;
    }
    for (prefix, rgb) in [
        ("rgba(", true),
        ("rgb(", true),
        ("hsla(", false),
        ("hsl(", false),
    ] {
        if let Some(rest) = lower.strip_prefix(prefix)
            && let Some(body) = rest.strip_suffix(')')
        {
            return color_args(rgb, body);
        }
    }
    !lower.is_empty() && lower.bytes().all(|b| b.is_ascii_lowercase()) && is_named_color(&lower)
}

fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// A box line's data.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxData {
    pub color: String,
    pub text: Option<String>,
    pub wrap: Option<bool>,
}

/// v12 `parseBoxData`: the colour first, the title after it.
pub fn parse_box_data(s: &str) -> BoxData {
    let mut color = "transparent".to_owned();
    let mut title: Option<String> = None;
    if !s.chars().any(is_line_terminator) {
        let mut split: Option<usize> = None;
        let fname = ["rgba", "rgb", "hsla", "hsl"]
            .iter()
            .find(|f| s.starts_with(**f))
            .map(|f| f.len());
        if let Some(mut j) = fname {
            while let Some(c) = s[j..].chars().next() {
                if !is_space(c) {
                    break;
                }
                j += c.len_utf8();
            }
            if let Some(close) = s.rfind(')')
                && s[j..].starts_with('(')
                && close > j
            {
                split = Some(close + 1);
            }
        }
        let split = split.unwrap_or_else(|| {
            s.bytes()
                .position(|b| !(b.is_ascii_alphanumeric() || b == b'_'))
                .unwrap_or(s.len())
        });
        let (head, tail) = s.split_at(split);
        if !head.is_empty() {
            color = js_trim(head).to_owned();
        }
        if !tail.is_empty() {
            title = Some(js_trim(tail).to_owned());
        }
    }
    if !is_css_color(&color) {
        color = "transparent".into();
        title = Some(js_trim(s).to_owned());
    }
    let Some(title) = title else {
        return BoxData {
            color,
            text: None,
            wrap: None,
        };
    };
    let m = parse_message(&title);
    BoxData {
        color,
        text: (!m.text.is_empty()).then_some(m.text),
        wrap: m.wrap,
    }
}

fn unescape_menu(text: &str) -> String {
    text.replace("&equals;", "=").replace("&amp;", "&")
}

/// v12's `encodeEntities` placeholders.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(h) = rest.find('#') {
        out.push_str(&rest[..h]);
        let after = &rest[h + 1..];
        let n = after
            .bytes()
            .position(|b| !(b.is_ascii_alphanumeric() || b == b'_'))
            .unwrap_or(after.len());
        if n > 0 && after.as_bytes().get(n) == Some(&b';') {
            let name = &after[..n];
            if name.bytes().all(|b| b.is_ascii_digit()) {
                out.push_str("ﬂ°°");
            } else {
                out.push_str("ﬂ°");
            }
            out.push_str(name);
            out.push_str("¶ß");
            rest = &after[n + 1..];
        } else {
            out.push('#');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn decode(text: &str) -> String {
    text.replace("ﬂ°°", "&#")
        .replace("ﬂ°", "&")
        .replace("¶ß", ";")
}

fn decoded(v: Value) -> Value {
    match v {
        Value::String(s) => Value::String(decode(&s)),
        Value::Array(a) => Value::Array(a.into_iter().map(decoded).collect()),
        Value::Object(o) => Value::Object(
            o.into_iter()
                .map(|(k, x)| (decode(&k), decoded(x)))
                .collect(),
        ),
        v => v,
    }
}

/// The menu type of a `links`, `link`, `properties` or `details` statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuType {
    Links,
    Link,
    Properties,
    Details,
}

/// What a menu statement carries.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MenuData {
    pub links: Option<Map<String, Value>>,
    pub properties: Option<Map<String, Value>>,
}

/// What `links`/`link`/`properties` carry, from the text after `:` as written; `None` when the
/// text is not JSON.
pub fn menu_data(kind: MenuType, written: &str) -> Option<MenuData> {
    if kind == MenuType::Details {
        return Some(MenuData::default());
    }
    let text = encode(written);
    if kind == MenuType::Link {
        let Value::Object(links) = decoded(Value::Object(menu_link(&text))) else {
            unreachable!()
        };
        return Some(MenuData {
            links: Some(links),
            properties: None,
        });
    }
    let src = if kind == MenuType::Links {
        unescape_menu(&text)
    } else {
        text
    };
    let value: Value = serde_json::from_str(&src).ok()?;
    let mut merged = Map::new();
    match value {
        Value::String(s) => {
            for (i, u) in s.encode_utf16().enumerate() {
                merged.insert(i.to_string(), Value::String(String::from_utf16_lossy(&[u])));
            }
        }
        Value::Object(o) => merged = o,
        Value::Array(a) => {
            for (i, x) in a.into_iter().enumerate() {
                merged.insert(i.to_string(), x);
            }
        }
        _ => {}
    }
    let Value::Object(out) = decoded(Value::Object(merged)) else {
        unreachable!()
    };
    Some(if kind == MenuType::Links {
        MenuData {
            links: Some(out),
            properties: None,
        }
    } else {
        MenuData {
            links: None,
            properties: Some(out),
        }
    })
}

/// JavaScript `s.slice(a, b)` in UTF-16 units, with negative `b` from the end.
fn slice16(s: &str, a: usize, b: isize) -> String {
    let u: Vec<u16> = s.encode_utf16().collect();
    let b = if b < 0 {
        u.len().saturating_sub(b.unsigned_abs())
    } else {
        (b as usize).min(u.len())
    };
    if a >= b {
        return String::new();
    }
    String::from_utf16_lossy(&u[a..b])
}

/// `link A: label @ url`, split as v12's `addALink` did (the character before `@` is dropped).
fn menu_link(text: &str) -> Map<String, Value> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let sep = units.iter().position(|&c| c == u16::from(b'@'));
    let t = unescape_menu(text);
    // `indexOf` is -1 when there is no `@`: `slice(0, -2)` and `slice(0)`.
    let (key, value) = match sep {
        Some(sep) => (
            slice16(&t, 0, sep as isize - 1),
            slice16(&t, sep + 1, isize::MAX),
        ),
        None => (slice16(&t, 0, -2), t.clone()),
    };
    let mut m = Map::new();
    m.insert(
        js_trim(&key).to_owned(),
        Value::String(js_trim(&value).to_owned()),
    );
    m
}

/// JSON.stringify of a YAML value.
fn json_of(v: &YamlValue) -> String {
    match v {
        YamlValue::Null => "null".into(),
        YamlValue::Bool(b) => b.to_string(),
        YamlValue::Number(n) if n.is_finite() => jsnum::to_string(*n),
        YamlValue::Number(_) => "null".into(),
        YamlValue::String(s) => jsnum::json_string(s),
        YamlValue::Seq(items) => format!(
            "[{}]",
            items.iter().map(json_of).collect::<Vec<_>>().join(",")
        ),
        YamlValue::Map(m) => format!(
            "{{{}}}",
            m.iter()
                .map(|(k, v)| format!("{}:{}", jsnum::json_string(k), json_of(v)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

/// The `@{ … }` data's `type` and `alias`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParticipantData {
    pub error: Option<String>,
    pub kind: Option<String>,
    pub unknown_type: Option<String>,
    pub alias: Option<String>,
}

/// The `@{ … }` data: YAML, wrapped in braces when it is one line.
pub fn participant_data(text: &str) -> ParticipantData {
    let src = if text.contains('\n') {
        format!("{text}\n")
    } else {
        format!("{{\n{text}\n}}")
    };
    let result = parse_yaml(&src);
    if let Some(e) = result
        .diagnostics
        .iter()
        .find(|d| d.severity == Severity::Error)
    {
        return ParticipantData {
            error: Some(e.message.clone()),
            ..ParticipantData::default()
        };
    }
    let YamlValue::Map(m) = &result.value else {
        return ParticipantData::default();
    };
    let mut out = ParticipantData::default();
    match get(m, "type") {
        Some(YamlValue::String(s)) if PARTICIPANT_KINDS.contains(&s.as_str()) => {
            out.kind = Some(s.clone());
        }
        None | Some(YamlValue::Null) => {}
        Some(v) => {
            out.kind = Some("participant".into());
            out.unknown_type = Some(match v {
                YamlValue::String(s) => s.clone(),
                v => json_of(v),
            });
        }
    }
    if let Some(YamlValue::String(a)) = get(m, "alias")
        && !a.is_empty()
    {
        out.alias = Some(a.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_data() {
        let d = parse_box_data("rgb(1, 2, 3) My box");
        assert_eq!(d.color, "rgb(1, 2, 3)");
        assert_eq!(d.text.as_deref(), Some("My box"));
        let d = parse_box_data("Purple Box");
        assert_eq!(d.color, "Purple");
        let d = parse_box_data("Aqua");
        assert_eq!(d.color, "Aqua");
        assert_eq!(d.text, None);
        let d = parse_box_data("Hello world");
        assert_eq!(d.color, "transparent");
        assert_eq!(d.text.as_deref(), Some("Hello world"));
    }

    #[test]
    fn messages() {
        assert_eq!(
            message_text(": wrap: hi"),
            Message {
                text: "hi".into(),
                wrap: Some(true)
            }
        );
        assert_eq!(parse_message(":nowrap:x").wrap, Some(false));
    }
}
