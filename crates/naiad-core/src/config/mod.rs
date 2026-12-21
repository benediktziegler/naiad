// Ported from @mermaid-js/core 13.0.0, `src/config/resolve.ts`, and from mermaid
// 13.0.0-alpha.2, `src/config-snapshot.ts` (`directiveConfig`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Config from the diagram text: the front matter's `config` and the `%%{init}%%` directives,
//! checked and merged as upstream merges them over a render's config.
//!
//! Merge order, lowest first: the defaults, the render options (upstream's `initialize()`),
//! the front matter `config`, then each `init` directive in source order. Diagram text cannot
//! set secure keys and loses its unknown keys, values with markup or data URLs, and theme
//! variables with characters outside v12's allowed set, each with a warning.
//!
//! Config is plain JSON here ([`serde_json::Value`]); the facade turns the merged result into
//! its typed options.

mod keys;
pub mod length;

pub use length::{ConfigLength, ConfigLengths};

use crate::error::{Diagnostic, Range};
use crate::preprocess::{Preprocessed, js_insert, js_number};
use crate::yaml::YamlValue;
use serde_json::{Map, Value};

/// A JSON object, in JavaScript's key order.
pub type Object = Map<String, Value>;

/// A node of the schema's key tree.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Node {
    /// A key with a value of any shape.
    Key,
    /// A key whose object takes any keys.
    Open,
    /// A key removed in v13.
    Removed,
    /// A key that moved to another package (the schema has none yet).
    #[allow(dead_code)]
    Moved,
    /// An object with these keys, sorted by name.
    Tree(&'static [(&'static str, Node)]),
}

/// What a removed or moved key turned into.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Note {
    since: Option<&'static str>,
    reason: Option<&'static str>,
    replacement: Option<&'static str>,
    moved_to: Option<&'static str>,
}

/// The keys of `Object.prototype`: a JavaScript object finds them on any key tree, so
/// upstream's schema check takes them as known keys taking any value.
const PROTOTYPE_KEYS: [&str; 10] = [
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
];

/// Never copied from any source: they would reach `Object.prototype` on assignment.
const POLLUTION_KEYS: [&str; 3] = ["__proto__", "constructor", "prototype"];

/// Keys whose value is CSS: braces must balance.
const CSS_KEYS: [&str; 3] = ["themeCSS", "fontFamily", "altFontFamily"];

impl Node {
    fn child(self, key: &str) -> Option<Node> {
        match self {
            Node::Tree(keys) => keys
                .binary_search_by(|(k, _)| k.cmp(&key))
                .ok()
                .map(|i| keys[i].1)
                .or_else(|| PROTOTYPE_KEYS.contains(&key).then_some(Node::Open)),
            _ => Some(Node::Open),
        }
    }
}

/// Where diagram text config comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The front matter's `config`.
    FrontMatter,
    /// A `%%{init}%%` or `%%{wrap}%%` directive.
    Directive,
}

/// One piece of diagram text config, in merge order.
#[derive(Debug, Clone, PartialEq)]
pub struct TextConfig {
    /// The config object, as written.
    pub value: Object,
    /// Where it comes from.
    pub source: Source,
    /// Where it is in the source: the front matter's YAML or the directive. Warnings about it
    /// point here.
    pub range: Range,
}

/// A YAML value as JSON, in JavaScript's key order (numbers JSON cannot hold are `null`).
pub fn yaml_to_json(value: &YamlValue) -> Value {
    match value {
        YamlValue::Null => Value::Null,
        YamlValue::Bool(b) => Value::Bool(*b),
        YamlValue::Number(n) => js_number(*n),
        YamlValue::String(s) => Value::String(s.clone()),
        YamlValue::Seq(items) => Value::Array(items.iter().map(yaml_to_json).collect()),
        YamlValue::Map(map) => {
            let mut out = Object::new();
            for (k, v) in map {
                js_insert(&mut out, k.clone(), yaml_to_json(v));
            }
            Value::Object(out)
        }
    }
}

/// The diagram text config of a preprocessed source, in merge order: the front matter's
/// `config`, then each `init` directive's object and `{"wrap": true}` for each `wrap`
/// directive (v12's `detectInit`). An `init` object's `config` key moves into `section`, the
/// diagram's config section.
pub fn text_config(pre: &Preprocessed, section: Option<&str>) -> Vec<TextConfig> {
    text_config_in(pre, section.as_slice())
}

/// [`text_config`] for a type that reads a chain of config sections, highest first
/// (`["swimlane", "flowchart"]`, D534): each key of an `init` object's `config` goes to the
/// first section when that section's schema has it, else to the last.
pub fn text_config_in(pre: &Preprocessed, sections: &[&str]) -> Vec<TextConfig> {
    let mut out = Vec::new();
    if let Some(fm) = &pre.front_matter
        && let Some(config) = &fm.config
        && let Value::Object(value) = yaml_to_json(&YamlValue::Map(config.clone()))
    {
        out.push(TextConfig {
            value,
            source: Source::FrontMatter,
            range: fm.yaml_range,
        });
    }
    for d in &pre.directives {
        let value = if d.name == "wrap" {
            let mut wrap = Object::new();
            wrap.insert("wrap".into(), Value::Bool(true));
            wrap
        } else if d.is_init()
            && let Some(Value::Object(args)) = &d.args
        {
            let mut args = args.clone();
            if let (Some(config), Some(&first)) = (args.get("config").cloned(), sections.first()) {
                args.shift_remove("config");
                let parts: Vec<(&str, Value)> = match (sections.get(1), &config) {
                    (Some(&last), Value::Object(entries)) => {
                        let own = keys::KEY_TREE.child(first);
                        entries
                            .iter()
                            .map(|(k, v)| {
                                let to = if own.and_then(|o| o.child(k)).is_some() {
                                    first
                                } else {
                                    last
                                };
                                let mut one = Object::new();
                                one.insert(k.clone(), v.clone());
                                (to, Value::Object(one))
                            })
                            .collect()
                    }
                    _ => vec![(first, config)],
                };
                for (section, value) in parts {
                    let moved = match (args.get(section), &value) {
                        (Some(Value::Object(own)), Value::Object(extra)) => {
                            let mut own = own.clone();
                            merge_into(&mut own, extra);
                            Value::Object(own)
                        }
                        _ => value,
                    };
                    js_insert(&mut args, section.to_owned(), moved);
                }
            }
            args
        } else {
            continue;
        };
        out.push(TextConfig {
            value,
            source: Source::Directive,
            range: d.range,
        });
    }
    out
}

/// `mergeInto` of mermaid's config snapshot: objects merge, anything else (arrays and
/// `null` too) replaces.
fn merge_into(target: &mut Object, source: &Object) {
    for (k, v) in source {
        if POLLUTION_KEYS.contains(&k.as_str()) {
            continue;
        }
        let next = match v {
            Value::Object(src) => {
                let mut into = match target.get(k) {
                    Some(Value::Object(t)) => t.clone(),
                    _ => Object::new(),
                };
                merge_into(&mut into, src);
                Value::Object(into)
            }
            v => v.clone(),
        };
        js_insert(target, k.clone(), next);
    }
}

/// Merges diagram text config into one object, checked as upstream checks it (`resolveText`
/// without the layering): secure keys, unknown, removed and unsafe keys and values are
/// dropped with warnings, and a text `fontFamily` also sets `themeVariables.fontFamily`.
/// Merge the result over the render's config with [`merge`].
pub fn resolve_text(sources: &[TextConfig], warnings: &mut Vec<Diagnostic>) -> Object {
    let mut text = Object::new();
    let mut look_warned = false;
    for source in sources {
        // Secure keys go before `look` is stripped (13.0.0), so a secured key warns first.
        let mut allowed = Object::new();
        for (key, value) in &source.value {
            if POLLUTION_KEYS.contains(&key.as_str()) {
                continue;
            }
            if keys::SECURE_KEYS.binary_search(&key.as_str()).is_ok() {
                warnings.push(Diagnostic::warning(
                    "CONFIG_SECURE_KEY",
                    format!(
                        "Config key \"{key}\" can only be set by the integrator, not by diagram text; ignored."
                    ),
                    source.range,
                ));
            } else {
                allowed.insert(key.clone(), value.clone());
            }
        }
        strip_look(&mut allowed, source.range, &mut look_warned, warnings);
        let checked = Checker {
            range: source.range,
            warnings: &mut *warnings,
        }
        .object(&allowed, keys::KEY_TREE, "");
        merge(&mut text, &checked);
    }
    if let Some(Value::String(family)) = text.get("fontFamily") {
        let mut vars = match text.get("themeVariables") {
            Some(Value::Object(vars)) => vars.clone(),
            _ => Object::new(),
        };
        if !vars.contains_key("fontFamily") {
            vars.insert("fontFamily".into(), Value::String(family.clone()));
            js_insert(&mut text, "themeVariables".into(), Value::Object(vars));
        }
    }
    text
}

/// Removes `look` (removed in v13) from `config` and its sections, warning `LOOK_REMOVED` the
/// first time.
fn strip_look(
    config: &mut Object,
    range: Range,
    warned: &mut bool,
    warnings: &mut Vec<Diagnostic>,
) {
    let mut report = |path: &str| {
        if !*warned {
            *warned = true;
            warnings.push(Diagnostic::warning(
                "LOOK_REMOVED",
                format!(
                    "Config key \"{path}\" is ignored: `look` was removed in v13. For handDrawn, register @mermaid-js/plugin-hand-drawn."
                ),
                range,
            ));
        }
    };
    if config.shift_remove("look").is_some() {
        report("look");
    }
    for (key, value) in config.iter_mut() {
        if key != "themeVariables"
            && let Value::Object(section) = value
            && section.shift_remove("look").is_some()
        {
            report(&format!("{key}.look"));
        }
    }
}

/// The code and message for a removed (or moved) config key at the dotted `path`: upstream's
/// `CONFIG_REMOVED_KEY` / `CONFIG_MOVED_KEY` text with the key's note.
fn removed_key_warning(path: &str, moved: bool) -> (&'static str, String) {
    let note = keys::KEY_NOTES
        .binary_search_by(|(k, _)| k.cmp(&path))
        .ok()
        .map(|i| keys::KEY_NOTES[i].1);
    let head = if moved {
        format!(
            "Config key \"{path}\" moved to {}.",
            note.and_then(|n| n.moved_to).unwrap_or("another package")
        )
    } else {
        format!(
            "Config key \"{path}\" was removed in {} and has no effect.",
            note.and_then(|n| n.since).unwrap_or("v13")
        )
    };
    let mut message = vec![head];
    if let Some(reason) = note.and_then(|n| n.reason) {
        message.push(reason.to_owned());
    }
    if let Some(replacement) = note.and_then(|n| n.replacement) {
        message.push(format!("Replacement: {replacement}."));
    }
    let code = if moved {
        "CONFIG_MOVED_KEY"
    } else {
        "CONFIG_REMOVED_KEY"
    };
    (code, message.join(" "))
}

/// The `CONFIG_REMOVED_KEY` (or `CONFIG_MOVED_KEY`) warning's code and message for the dotted
/// config `path` (such as `themeCSS` or `flowchart.htmlLabels`), when v13 removed or moved that
/// key; `None` for any other path. Integrators that read config outside the source (the
/// facade's options) use it to explain a removed key rather than call it unknown.
#[must_use]
pub fn removed_key(path: &str) -> Option<(&'static str, String)> {
    let mut node = keys::KEY_TREE;
    let mut parts = path.split('.').peekable();
    while let Some(part) = parts.next() {
        let child = node.child(part)?;
        match (child, parts.peek()) {
            (Node::Removed, None) => return Some(removed_key_warning(path, false)),
            (Node::Moved, None) => return Some(removed_key_warning(path, true)),
            (_, None) => return None,
            (next, Some(_)) => node = next,
        }
    }
    None
}

/// `check` of diagram text: copies an object, checking every key against the key tree.
struct Checker<'a> {
    range: Range,
    warnings: &'a mut Vec<Diagnostic>,
}

impl Checker<'_> {
    fn warn(&mut self, code: &str, message: String) {
        self.warnings
            .push(Diagnostic::warning(code, message, self.range));
    }

    fn object(&mut self, value: &Object, node: Node, path: &str) -> Object {
        let mut out = Object::new();
        for (key, child) in value {
            if POLLUTION_KEYS.contains(&key.as_str()) || child.is_null() {
                continue;
            }
            let at = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            match node.child(key) {
                None => self.warn(
                    "CONFIG_UNKNOWN_KEY",
                    format!("Unknown config key \"{at}\"; ignored."),
                ),
                Some(kind @ (Node::Removed | Node::Moved)) => {
                    let moved = matches!(kind, Node::Moved);
                    let (code, message) = removed_key_warning(&at, moved);
                    self.warn(code, message);
                    if moved {
                        out.insert(key.clone(), child.clone());
                    }
                }
                Some(child_node) => {
                    if let Some(kept) = self.value(child, child_node, &at, key) {
                        out.insert(key.clone(), kept);
                    }
                }
            }
        }
        out
    }

    /// v12 `sanitizeDirective`: blanks diagram-text `themeVariables` outside its character
    /// set. A colour function warns `THEME_VARIABLE_DROPPED` instead of falling back silently.
    fn sanitize_theme_variables(&mut self, out: &mut Object) {
        for (name, v) in out.iter_mut() {
            let Value::String(s) = v else { continue };
            if theme_variable_value(s) {
                continue;
            }
            if is_color_function(s) {
                let units: Vec<u16> = s.encode_utf16().take(60).collect();
                let shown = String::from_utf16_lossy(&units);
                self.warn(
                    "THEME_VARIABLE_DROPPED",
                    format!(
                        "themeVariables.{name} value {} is not allowed and was dropped.",
                        serde_json::to_string(&shown).unwrap_or_default()
                    ),
                );
            }
            s.clear();
        }
    }

    fn value(&mut self, value: &Value, node: Node, path: &str, key: &str) -> Option<Value> {
        match value {
            Value::Object(obj) => {
                let mut out = self.object(obj, node, path);
                if path == "themeVariables" {
                    self.sanitize_theme_variables(&mut out);
                }
                Some(Value::Object(out))
            }
            Value::Array(items) => Some(Value::Array(
                items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| {
                        self.value(item, node, &format!("{path}.{i}"), key)
                            .unwrap_or(Value::Null)
                    })
                    .collect(),
            )),
            Value::String(s) => {
                if s.contains('<') || s.contains('>') || s.contains("url(data:") {
                    self.warn(
                        "CONFIG_UNSAFE_VALUE",
                        format!(
                            "Config value of \"{path}\" contains markup or a data URL; ignored."
                        ),
                    );
                    return None;
                }
                if CSS_KEYS.iter().any(|css| key.contains(css)) {
                    return Some(Value::String(balanced_css(s)));
                }
                Some(value.clone())
            }
            _ => Some(value.clone()),
        }
    }
}

/// v12 `sanitizeDirective`: theme variables from diagram text must match
/// `^[\d "#%(),.;A-Za-z]+$`.
fn theme_variable_value(s: &str) -> bool {
    !s.is_empty()
        && s.bytes().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(
                    c,
                    b' ' | b'"' | b'#' | b'%' | b'(' | b')' | b',' | b'.' | b';'
                )
        })
}

/// Whether `value` is a CSS colour function (or a comma-separated palette holding one) with
/// balanced parentheses, no `;` or `:` declaration syntax and no trailing tokens.
fn is_color_function(value: &str) -> bool {
    if value.contains([';', ':']) || !has_color_function(value) {
        return false;
    }
    let mut d: i64 = 0;
    let mut closed = false;
    for ch in value.chars() {
        d = match ch {
            '(' if closed => -1,
            '(' => d + 1,
            ')' => d - 1,
            _ if d == 0 && closed && ch != ',' && ch > ' ' => -1,
            _ => d,
        };
        if d < 0 {
            return false;
        }
        closed = d == 0 && (ch == ')' || (closed && ch != ','));
    }
    d == 0
}

/// `/(?:^|,)\s*(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color(?:-mix)?|light-dark)\(/i`.
fn has_color_function(value: &str) -> bool {
    const NAMES: [&str; 12] = [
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
    ];
    let starts = std::iter::once(0).chain(value.match_indices(',').map(|(i, _)| i + 1));
    starts.into_iter().any(|at| {
        let rest = value[at..].trim_start_matches(crate::preprocess::is_space);
        NAMES.iter().any(|n| {
            rest.len() > n.len()
                && rest.is_char_boundary(n.len())
                && rest[..n.len()].eq_ignore_ascii_case(n)
                && rest[n.len()..].starts_with('(')
        })
    })
}

/// v12 `sanitizeCss`.
fn balanced_css(value: &str) -> String {
    const ERROR: &str = "{ /* ERROR: Unbalanced CSS */ }";
    let (mut open, mut close) = (0usize, 0usize);
    for c in value.chars() {
        if open < close {
            return ERROR.into();
        }
        match c {
            '{' => open += 1,
            '}' => close += 1,
            _ => {}
        }
    }
    if open == close {
        value.to_owned()
    } else {
        ERROR.into()
    }
}

/// Deep-merges `src` into `dst` as v12's `assignWithDepth` did: objects merge, arrays union
/// (items not already there are appended), `null` is skipped, anything else replaces.
pub fn merge(dst: &mut Object, src: &Object) {
    for (key, value) in src {
        if value.is_null() || POLLUTION_KEYS.contains(&key.as_str()) {
            continue;
        }
        match (value, dst.get_mut(key)) {
            (Value::Object(v), Some(Value::Object(current))) => merge(current, v),
            (Value::Object(v), _) => {
                let mut fresh = Object::new();
                merge(&mut fresh, v);
                js_insert(dst, key.clone(), Value::Object(fresh));
            }
            (Value::Array(items), Some(Value::Array(into))) => {
                for item in items {
                    if !into.iter().any(|x| same_value_zero(x, item)) {
                        into.push(item.clone());
                    }
                }
            }
            (v, _) => js_insert(dst, key.clone(), v.clone()),
        }
    }
}

/// `Array.prototype.includes`' comparison: objects and arrays are never equal to a copy.
fn same_value_zero(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Object(_) | Value::Array(_), _) | (_, Value::Object(_) | Value::Array(_)) => false,
        _ => a == b,
    }
}

/// v12 `resolveAppearance`: `theme` and `layout` land on the top level, from the first of
/// `layers` (highest first: diagram text, the render options, the diagram's defaults, the
/// global defaults) that sets them as a string. Within a layer the value in `section` beats
/// the global one, and the section of `config` follows the chosen value.
pub fn resolve_appearance(config: &mut Object, section: Option<&str>, layers: &[&Object]) {
    resolve_appearance_in(config, section.as_slice(), layers);
}

/// Whether upstream's config schema has `key` in the section `section` (`flowchart`,
/// `markdownAlwaysOn`).
pub fn section_has_key(section: &str, key: &str) -> bool {
    keys::KEY_TREE
        .child(section)
        .is_some_and(|tree| tree.child(key).is_some())
}

/// The keys [`resolve_appearance_in`] resolves for `sections`: `theme` and `layout`, or for a
/// chain of sections every key all their schemas have (`theme`, `layout`, `useMaxWidth`, …).
pub fn appearance_keys(sections: &[&str]) -> Vec<&'static str> {
    if sections.len() < 2 {
        return APPEARANCE_KEYS.to_vec();
    }
    let Some(Node::Tree(first)) = keys::KEY_TREE.child(sections[0]) else {
        return Vec::new();
    };
    // Not `curve`: `swimlane.curve` is a diagram-specific key, so the diagram reads each
    // section's own value and orders them itself.
    first
        .iter()
        .map(|(k, _)| *k)
        .filter(|k| {
            *k != "curve"
                && sections.iter().all(|s| {
                    keys::KEY_TREE
                        .child(s)
                        .is_some_and(|t| t.child(k).is_some())
                })
        })
        .collect()
}

/// The keys a diagram section may set over the top-level one (v12's `theme` and `layout`, and
/// `markdownAlwaysOn`), each resolved onto the top level from the first value of its type.
const APPEARANCE_KEYS: [&str; 3] = ["theme", "layout", "markdownAlwaysOn"];

/// Whether `v` has the type an appearance key must have to count (`APPEARANCE`).
fn appearance_type(key: &str, v: &Value) -> bool {
    if key == "markdownAlwaysOn" {
        v.is_boolean()
    } else {
        v.is_string()
    }
}

/// [`resolve_appearance`] for a chain of `sections`, highest first (D534): every key of
/// [`appearance_keys`] is read from the sections of each layer in turn (and, for `theme` and
/// `layout`, the top level, as a string), and written into every section.
pub fn resolve_appearance_in(config: &mut Object, sections: &[&str], layers: &[&Object]) {
    fn scoped<'a>(layer: &'a Object, section: &str) -> Option<&'a Object> {
        match layer.get(section) {
            Some(Value::Object(s)) => Some(s),
            _ => None,
        }
    }
    for key in appearance_keys(sections) {
        let top = APPEARANCE_KEYS.contains(&key);
        let value = layers
            .iter()
            .flat_map(|layer| {
                sections
                    .iter()
                    .map(|s| scoped(layer, s).and_then(|s| s.get(key).cloned()))
                    .chain([if top { layer.get(key).cloned() } else { None }])
                    .collect::<Vec<_>>()
            })
            .flatten()
            .find(|v| {
                if top {
                    appearance_type(key, v)
                } else {
                    !v.is_null()
                }
            });
        let Some(value) = value else { continue };
        if top {
            js_insert(config, key.into(), value.clone());
        }
        for s in sections {
            let current = scoped(config, s).and_then(|o| o.get(key));
            if (sections.len() > 1 || current.is_some()) && current != Some(&value) {
                let mut section = scoped(config, s).cloned().unwrap_or_default();
                section.insert(key.into(), value.clone());
                js_insert(config, (*s).to_owned(), Value::Object(section));
            }
        }
    }
}

#[cfg(test)]
mod conformance;
