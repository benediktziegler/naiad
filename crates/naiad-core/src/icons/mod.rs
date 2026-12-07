// Ported from @mermaid-js/plugin-icons 13.0.0-alpha.3, `src/index.ts` and `src/icon.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The icons extension (`@mermaid-js/plugin-icons`): Iconify icon packs drawn as allow-listed
//! SVG nodes. naiad has it built in, on when a render has icon packs (the facade's `iconPacks`
//! option, upstream's `registerIconPacks`).
//!
//! - In labels, `fa:fa-car` and the other D296 prefixes become an inline box 1em tall at the
//!   label's font size, as wide as the icon's aspect makes it, its bottom 0.125em below the
//!   baseline. Its `currentColor` fills inherit the label's fill, and an icon that still paints
//!   `currentColor` (a stroke) gets `color` set to that fill once the SVG is written
//!   ([`post_render`]).
//! - Outside labels (flowchart icon shapes, architecture icons, mindmap `::icon()`),
//!   [`glyph`] fits the icon into the square the diagram asks for.
//!
//! An icon that does not resolve is shown as written, with one `ICON_NOT_RENDERED` per render
//! naming the icons, and an icon the converter changed gives one `ICON_SIMPLIFIED`.
//!
//! Not ported: pack loaders and the placeholders of packs still loading (naiad's packs are
//! given whole), and `ICON_PACKS_UNSUPPORTED` (naiad always has the extension).

mod attrs;
mod body;
mod name;
mod resolve;

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::error::{Diagnostic, Range};
use crate::preprocess::is_space;
use crate::svg::{Attrs, Child, Fragment, Value as Attr, esc_attr};
use crate::text::Inline;
use crate::text::inline::IconMatch;

pub use name::icon_name;

/// How much of a name as written a warning quotes, in UTF-16 code units.
const QUOTE: usize = 60;
/// How many icons a warning names.
const LISTED: usize = 8;
/// Why a glyph name is not drawn when it splits into no pack and icon.
const NOT_A_NAME: &str = "not a pack:name icon name";
/// The class a label icon that still paints `currentColor` carries until [`post_render`]
/// gives it the label's colour and takes the class off.
const RECOLOUR: &str = "mermaid-label-icon";

/// One icon pack: its name (the prefix diagrams write, `fa` in `fa:fa-car`) and its Iconify
/// JSON (`{"prefix": …, "icons": {"car": {"body": "<path …/>"}}, "width": 24, …}`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IconPack {
    /// The pack's name.
    pub name: String,
    /// Its Iconify JSON, unchecked: a pack that is not Iconify JSON draws no icons.
    pub icons: Value,
}

/// A render's icon packs, in registration order (upstream's `registerIconPacks` list). A name
/// given again replaces the earlier pack.
#[derive(Debug, Clone, Default)]
pub struct IconPackList(Arc<Vec<IconPack>>);

impl IconPackList {
    /// The packs, later ones replacing earlier ones of the same name.
    pub fn new(packs: Vec<IconPack>) -> Self {
        let mut out: Vec<IconPack> = Vec::with_capacity(packs.len());
        for p in packs {
            match out.iter_mut().find(|q| q.name == p.name) {
                Some(q) => *q = p,
                None => out.push(p),
            }
        }
        IconPackList(Arc::new(out))
    }

    /// The packs.
    pub fn packs(&self) -> &[IconPack] {
        &self.0
    }

    /// Pack `name`'s Iconify JSON.
    fn get(&self, name: &str) -> Option<&Value> {
        self.0.iter().find(|p| p.name == name).map(|p| &p.icons)
    }
}

impl PartialEq for IconPackList {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl Serialize for IconPackList {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de> Deserialize<'de> for IconPackList {
    /// `[{ name, icons }]`: a non-empty name and the pack's Iconify JSON. Pack loaders
    /// (`loader`) are not supported.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        const SHAPE: &str =
            "iconPacks takes [{ name, icons }]: a non-empty name and the pack's Iconify JSON";
        let bad = || serde::de::Error::custom(SHAPE);
        let Value::Array(items) = Value::deserialize(d)? else {
            return Err(bad());
        };
        let mut packs = Vec::with_capacity(items.len());
        for item in items {
            let Value::Object(mut m) = item else {
                return Err(bad());
            };
            let name = match m.get("name") {
                Some(Value::String(n)) if !n.is_empty() => n.clone(),
                _ => return Err(bad()),
            };
            if m.contains_key("loader") {
                return Err(bad());
            }
            let icons = m.remove("icons").ok_or_else(bad)?;
            packs.push(IconPack { name, icons });
        }
        Ok(IconPackList::new(packs))
    }
}

/// An icon built from a pack: its view box and allow-listed nodes.
#[derive(Debug)]
struct Built {
    view_box: [f64; 4],
    nodes: Vec<Child>,
    simplified: bool,
    /// The nodes as a label draws them, and whether any still paints `currentColor`.
    label: Option<(Vec<Child>, bool)>,
}

/// What the extension notes during one render (upstream's scratch), for [`post_render`].
#[derive(Debug, Default)]
pub struct IconNotes {
    /// Each icon not drawn, keyed by where and as written, with why.
    unresolved: Vec<(String, String)>,
    /// Icons drawn simplified, as written.
    simplified: Vec<String>,
    /// An unresolved icon is in a label.
    labels: bool,
    /// An unresolved icon is outside labels.
    glyphs: bool,
    /// Built icons per pack and name.
    built: HashMap<(String, String), Option<Rc<std::cell::RefCell<Built>>>>,
}

/// `s`, cut to [`QUOTE`] UTF-16 code units.
fn quote(s: &str) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    if units.len() > QUOTE {
        format!("{}…", String::from_utf16_lossy(&units[..QUOTE]))
    } else {
        s.to_owned()
    }
}

/// Pack `prefix`'s icon `name`, or why it is not drawn.
fn find(
    inline: &Inline,
    packs: &IconPackList,
    prefix: &str,
    name: &str,
) -> Result<Rc<std::cell::RefCell<Built>>, String> {
    let pack = format!("pack \"{}\"", quote(prefix));
    let Some(data) = packs.get(prefix) else {
        return Err(format!("no {pack} is registered"));
    };
    // The registry spreads the pack into an object: only an object keeps its `icons`.
    let iconify =
        matches!(data, Value::Object(m) if m.get("icons").is_some_and(resolve::is_object));
    if !iconify {
        return Err(format!("{pack} is not Iconify JSON"));
    }
    let key = (prefix.to_owned(), name.to_owned());
    let built = inline.with_notes(|n| n.built.get(&key).cloned());
    let built = match built {
        Some(b) => b,
        None => {
            let b = resolve::get_icon(data, name).map(|icon| {
                let (view_box, transform) = resolve::icon_box(&icon);
                let (nodes, simplified) = body::convert_body(icon.body);
                let nodes = match transform {
                    Some(t) if !nodes.is_empty() => vec![Child::Node(Fragment {
                        tag: "g",
                        attrs: Attrs::new().with("transform", Attr::Str(t)),
                        children: nodes,
                    })],
                    _ => nodes,
                };
                Rc::new(std::cell::RefCell::new(Built {
                    view_box,
                    nodes,
                    simplified,
                    label: None,
                }))
            });
            inline.with_notes(|n| n.built.insert(key, b.clone()));
            b
        }
    };
    built.ok_or_else(|| format!("{pack} has no icon \"{}\"", quote(name)))
}

/// Notes that the icon `written` is not drawn, and why.
fn unresolved(inline: &Inline, written: &str, label: bool, why: &str) {
    inline.with_notes(|n| {
        let key = format!("{}{written}", if label { 'l' } else { 'g' });
        if n.unresolved.iter().any(|(k, _)| *k == key) {
            return;
        }
        n.unresolved
            .push((key, format!("{} ({why})", quote(written))));
        if label {
            n.labels = true;
        } else {
            n.glyphs = true;
        }
    });
}

fn simplified(inline: &Inline, written: &str) {
    let q = quote(written);
    inline.with_notes(|n| {
        if !n.simplified.contains(&q) {
            n.simplified.push(q);
        }
    });
}

/// A length for a transform: to a millionth of a px.
fn len(n: f64) -> String {
    let v = crate::jsnum::round(n * 1e6) / 1e6;
    crate::jsnum::to_string(if v == 0.0 || v.is_nan() { 0.0 } else { v })
}

/// `nodes` scaled by `s` and moved by (`dx`, `dy`).
fn placed(nodes: Vec<Child>, dx: f64, dy: f64, s: f64) -> Fragment {
    let at = if dx == 0.0 && dy == 0.0 {
        String::new()
    } else {
        format!("translate({},{}) ", len(dx), len(dy))
    };
    Fragment {
        tag: "g",
        attrs: Attrs::new().with("transform", Attr::Str(format!("{at}scale({})", len(s)))),
        children: nodes,
    }
}

fn is_current(v: Option<&Option<Attr>>) -> bool {
    matches!(v, Some(Some(Attr::Str(s))) if s.eq_ignore_ascii_case("currentColor"))
}

fn attr<'a>(attrs: &'a Attrs, name: &str) -> Option<&'a Option<Attr>> {
    attrs.0.iter().find(|(n, _)| *n == name).map(|(_, v)| v)
}

/// `nodes` with each `currentColor` fill and stroke painted with `paint`.
fn painted(nodes: &[Child], paint: &str) -> Vec<Child> {
    nodes
        .iter()
        .map(|c| match c {
            Child::Text(t) => Child::Text(t.clone()),
            Child::Node(n) => {
                let mut attrs = n.attrs.clone();
                for key in ["fill", "stroke"] {
                    if is_current(attr(&attrs, key)) {
                        attrs.set(key, Attr::Str(paint.to_owned()));
                    }
                }
                Child::Node(Fragment {
                    tag: n.tag,
                    attrs,
                    children: painted(&n.children, paint),
                })
            }
        })
        .collect()
}

/// `nodes` with each `currentColor` fill left off where nothing in the icon above it sets a
/// fill, so it inherits the label's fill.
fn in_label(nodes: &[Child], clean: bool) -> Vec<Child> {
    nodes
        .iter()
        .map(|c| match c {
            Child::Text(t) => Child::Text(t.clone()),
            Child::Node(n) => {
                let mut attrs = n.attrs.clone();
                let mut inherit = clean;
                if let Some(fill) = attr(&attrs, "fill").filter(|v| v.is_some()) {
                    if clean && is_current(Some(fill)) {
                        attrs.0.retain(|(k, _)| *k != "fill");
                    } else {
                        inherit = false;
                    }
                }
                Child::Node(Fragment {
                    tag: n.tag,
                    attrs,
                    children: in_label(&n.children, inherit),
                })
            }
        })
        .collect()
}

/// Whether any attribute in `nodes` paints `currentColor`.
fn paints_current(nodes: &[Child]) -> bool {
    nodes.iter().any(|c| match c {
        Child::Text(_) => false,
        Child::Node(n) => {
            n.attrs.0.iter().any(|(_, v)| is_current(Some(v))) || paints_current(&n.children)
        }
    })
}

/// The label provider's box for the icon span `source` (a whole match of `m`), at the
/// label's font `size`; `None` when it is shown as written.
pub(crate) fn label_box(
    inline: &Inline,
    packs: &IconPackList,
    source: &str,
    m: IconMatch,
    size: f64,
) -> Option<crate::text::inline::InlineBox> {
    let prefix = &source[..m.prefix_end - m.start];
    let name = &source[m.name_start - m.start..];
    let baseline = 0.875 * size;
    match find(inline, packs, prefix, name) {
        Ok(built) => {
            let mut b = built.borrow_mut();
            if b.simplified {
                simplified(inline, source);
            }
            let [left, top, w, h] = b.view_box;
            let s = size / h;
            if b.label.is_none() {
                let nodes = in_label(&b.nodes, true);
                let current = paints_current(&nodes);
                b.label = Some((nodes, current));
            }
            let (nodes, current) = b.label.clone().expect("built above");
            let mut node = placed(nodes, -left * s, -top * s, s);
            if current {
                let mut attrs = Attrs::new().with("class", Attr::Str(RECOLOUR.into()));
                attrs.extend(&node.attrs);
                node.attrs = attrs;
            }
            Some(crate::text::inline::InlineBox {
                text: String::new(),
                width: w * s,
                height: size,
                baseline,
                node,
            })
        }
        Err(why) => {
            unresolved(inline, source, true, &why);
            None
        }
    }
}

/// A glyph for an icon outside labels (upstream's `RenderContext.icon`).
#[derive(Debug, Clone, PartialEq)]
pub enum Glyph {
    /// No icons extension (or a size that is not a positive number): the diagram draws its
    /// fallback.
    None,
    /// The extension has no such icon: noted for the render's `ICON_NOT_RENDERED`, and the
    /// diagram may give its own warning.
    Unresolved,
    /// The icon, fitted into the square.
    Drawn(Fragment),
}

/// The icon `written` (`fa:car`, or `car` with a `fallback` pack) fitted into a `size` square
/// (xMidYMid meet). A `paint` colour becomes the glyph's `color`; a gradient (`url(…)`) paints
/// its `currentColor` fills and strokes.
pub fn glyph(
    inline: &Inline,
    written: &str,
    size: f64,
    fallback: Option<&str>,
    paint: Option<&str>,
) -> Glyph {
    let Some(packs) = inline.icons() else {
        return Glyph::None;
    };
    if !(size > 0.0 && size.is_finite()) {
        return Glyph::None;
    }
    let found = match icon_name(written, fallback) {
        Some((prefix, name)) => find(inline, packs, prefix, name),
        None => Err(NOT_A_NAME.to_owned()),
    };
    match found {
        Ok(built) => {
            let b = built.borrow();
            if b.simplified {
                simplified(inline, written);
            }
            let [left, top, w, h] = b.view_box;
            let s = size / f64::max(w, h);
            let gradient = paint.is_some_and(|p| p.starts_with("url("));
            let nodes = match paint {
                Some(p) if gradient => painted(&b.nodes, p),
                _ => b.nodes.clone(),
            };
            let mut g = placed(
                nodes,
                (size - w * s) / 2.0 - left * s,
                (size - h * s) / 2.0 - top * s,
                s,
            );
            if let Some(p) = paint.filter(|p| !p.is_empty() && !gradient) {
                g.attrs.set("color", Attr::Str(p.to_owned()));
            }
            Glyph::Drawn(g)
        }
        Err(why) => {
            unresolved(inline, written, false, &why);
            Glyph::Unresolved
        }
    }
}

fn listed(items: &[String]) -> String {
    let mut out = items[..items.len().min(LISTED)].join(", ");
    if items.len() > LISTED {
        out.push_str(&format!(" and {} more", items.len() - LISTED));
    }
    out
}

/// The render's `ICON_NOT_RENDERED` and `ICON_SIMPLIFIED`, each naming the icons in the order
/// drawn, through the render's once-per-render warnings.
fn warn_for(inline: &Inline) {
    let (unresolved, simplified, labels, glyphs) = inline.with_notes(|n| {
        (
            n.unresolved
                .iter()
                .map(|(_, v)| v.clone())
                .collect::<Vec<_>>(),
            n.simplified.clone(),
            n.labels,
            n.glyphs,
        )
    });
    if !unresolved.is_empty() {
        let mut said = [
            if labels {
                "labels show them as written"
            } else {
                ""
            },
            if glyphs {
                "icons outside labels get the diagram's fallback"
            } else {
                ""
            },
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("; ");
        said[..1].make_ascii_uppercase();
        inline.warn(Diagnostic::warning(
            "ICON_NOT_RENDERED",
            format!("Icons not rendered: {}. {said}.", listed(&unresolved)),
            Range::default(),
        ));
    }
    if !simplified.is_empty() {
        inline.warn(Diagnostic::warning(
            "ICON_SIMPLIFIED",
            format!(
                "Icons drawn simplified (gradients, masks, references and other parts an icon may not hold are dropped, url() paints become currentColor): {}.",
                listed(&simplified)
            ),
            Range::default(),
        ));
    }
}

/// The extension's `postRender`: each label icon that still paints `currentColor` gets the
/// fill its label inherits as its `color`, and the render's icon warnings are given.
///
/// Upstream checks what a `postRender` wrote against the SVG allow-list again, so with the
/// extension on a render whose numbers the allow-list refuses (`Infinity`, more than 15 digits)
/// fails: the problem is returned, for an `INTERNAL` error.
pub fn post_render(inline: &Inline, svg: &mut String) -> Option<String> {
    inline.icons()?;
    if svg.contains("\"mermaid-label-icon\"") {
        *svg = recolour(svg);
    }
    if let Some(problem) = number_problem(svg) {
        return Some(problem);
    }
    warn_for(inline);
    None
}

/// The attributes the allow-list reads as one number.
const NUMERIC_ATTRS: [&str; 14] = [
    "x",
    "y",
    "x1",
    "y1",
    "x2",
    "y2",
    "cx",
    "cy",
    "r",
    "rx",
    "ry",
    "dx",
    "dy",
    "stroke-miterlimit",
];

/// `/^-?\d{1,15}(?:\.\d{1,15})?(?:e[-+]?\d{1,3})?$/`, without the sign when `signed` is false.
fn is_number(v: &str, signed: bool) -> bool {
    let digits = |s: &str, most: usize| {
        let n = s.bytes().take_while(u8::is_ascii_digit).count();
        (n >= 1 && n <= most).then_some(n)
    };
    let mut rest = if signed {
        v.strip_prefix('-').unwrap_or(v)
    } else {
        v
    };
    let Some(n) = digits(rest, 15) else {
        return false;
    };
    rest = &rest[n..];
    if let Some(r) = rest.strip_prefix('.') {
        let Some(n) = digits(r, 15) else {
            return false;
        };
        rest = &r[n..];
    }
    if let Some(r) = rest.strip_prefix('e') {
        let r = r.strip_prefix(['-', '+']).unwrap_or(r);
        let Some(n) = digits(r, 3) else {
            return false;
        };
        rest = &r[n..];
    }
    rest.is_empty()
}

/// The first number, size or number list in `svg` the allow-list refuses, in its words: the
/// part of upstream's `inertProblem` the writer's own output can fail.
fn number_problem(svg: &str) -> Option<String> {
    let mut rest = svg;
    while let Some(lt) = rest.find('<') {
        rest = &rest[lt + 1..];
        let gt = rest.find('>').unwrap_or(rest.len());
        let body = rest[..gt].trim_end_matches('/');
        rest = &rest[gt..];
        if body.starts_with(['/', '!', '?']) {
            continue;
        }
        let (_, attrs) = parse_tag(body);
        for (name, value) in attrs {
            let problem = match name {
                n if NUMERIC_ATTRS.contains(&n) => {
                    (!is_number(&value, true)).then(|| format!("{n}=\"{value}\" is not a number"))
                }
                "width" | "height" => (!is_number(&value, true)
                    && !value
                        .strip_suffix('%')
                        .is_some_and(|v| is_number(v, false) && !v.contains('e')))
                .then(|| format!("{name}=\"{value}\" is not a size")),
                "points" | "viewBox" => (!value.chars().all(|c| {
                    c.is_ascii_digit() || " \t\n\r\x0b\x0c,.eE+-".contains(c) || is_space(c)
                }))
                .then(|| format!("{name}=\"{value}\"")),
                _ => None,
            };
            if problem.is_some() {
                return problem;
            }
        }
    }
    None
}

/// Unescapes an attribute value as the writer escaped it.
fn unescape(v: &str) -> String {
    if !v.contains('&') {
        return v.to_owned();
    }
    v.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#9;", "\t")
        .replace("&#10;", "\n")
        .replace("&#13;", "\r")
        .replace("&amp;", "&")
}

/// A `fill:` declaration in a `style` attribute:
/// `/(?:^|;)\s*fill\s*:\s*([^;!]+?)\s*(?:!important\s*)?(?:;|$)/i`.
fn style_fill(style: &str) -> Option<String> {
    for decl in style.split(';') {
        let d = decl.trim_start_matches(is_space);
        if d.len() < 4 || !d.as_bytes()[..4].eq_ignore_ascii_case(b"fill") {
            continue;
        }
        let Some(v) = d[4..].trim_start_matches(is_space).strip_prefix(':') else {
            continue;
        };
        let v = v.trim_end_matches(is_space);
        let lower = v.to_ascii_lowercase();
        let v = match lower.strip_suffix("!important") {
            Some(_) => &v[..v.len() - 10],
            None => v,
        };
        let value = v.trim_start_matches(is_space).trim_end_matches(is_space);
        if value.is_empty() {
            // `\s*` gives a space back to the capture.
            if v.is_empty() {
                continue;
            }
            return Some(" ".into());
        }
        if value.contains('!') {
            continue;
        }
        return Some(value.to_owned());
    }
    None
}

/// The SVG with each element whose class is exactly [`RECOLOUR`] given the fill it inherits
/// as its `color`, the class taken off.
fn recolour(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len() + 64);
    // Each open element's own paint: its `style` fill, else its `fill`.
    let mut paints: Vec<Option<String>> = Vec::new();
    let mut rest = svg;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        rest = &rest[lt..];
        let gt = rest.find('>').map_or(rest.len(), |g| g + 1);
        let tag = &rest[..gt];
        rest = &rest[gt..];
        if tag.starts_with("</") {
            paints.pop();
            out.push_str(tag);
            continue;
        }
        let self_closing = tag.ends_with("/>");
        let body = &tag[1..tag.len() - if self_closing { 2 } else { 1 }];
        let (name, attrs) = parse_tag(body);
        let get = |k: &str| attrs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.as_str());
        let own = get("style")
            .and_then(style_fill)
            .or_else(|| get("fill").map(str::to_owned));
        if get("class") == Some(RECOLOUR) {
            let inherited = paints
                .iter()
                .rev()
                .find_map(Option::as_ref)
                .filter(|p| *p != "none" && !p.to_ascii_lowercase().contains("url("));
            out.push('<');
            out.push_str(name);
            for (k, v) in attrs.iter().filter(|(k, _)| *k != "class") {
                out.push_str(&format!(" {k}=\"{}\"", esc_attr(v)));
            }
            if let Some(p) = inherited {
                out.push_str(&format!(" color=\"{}\"", esc_attr(p)));
            }
            out.push_str(if self_closing { "/>" } else { ">" });
        } else {
            out.push_str(tag);
        }
        if !self_closing {
            paints.push(own);
        }
    }
    out.push_str(rest);
    out
}

/// A start tag's name and attributes (values unescaped), as the writer writes them.
fn parse_tag(body: &str) -> (&str, Vec<(&str, String)>) {
    let name_end = body.find(' ').unwrap_or(body.len());
    let name = &body[..name_end];
    let mut attrs = Vec::new();
    let mut rest = &body[name_end..];
    while let Some(eq) = rest.find("=\"") {
        let key = rest[..eq].trim_start();
        let after = &rest[eq + 2..];
        let end = after.find('"').unwrap_or(after.len());
        attrs.push((key, unescape(&after[..end])));
        rest = after.get(end + 1..).unwrap_or("");
    }
    (name, attrs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_numbers_as_the_allow_list() {
        assert_eq!(
            number_problem(r#"<svg viewBox="0 -1.5 2e+21 4" width="100%"><g x="-3"/></svg>"#),
            None
        );
        assert_eq!(
            number_problem(r#"<svg viewBox="0 0 Infinity 400"/>"#).as_deref(),
            Some("viewBox=\"0 0 Infinity 400\"")
        );
        assert_eq!(
            number_problem(r#"<rect x="1234567890123456"/>"#).as_deref(),
            Some("x=\"1234567890123456\" is not a number")
        );
        assert!(number_problem(r#"<svg width="-5%"/>"#).is_some());
        assert!(number_problem(r#"<svg height="1e+4000"/>"#).is_some());
    }

    #[test]
    fn reads_style_fills() {
        assert_eq!(style_fill("fill:red").as_deref(), Some("red"));
        assert_eq!(
            style_fill("stroke:x; FILL : var(--a) !important ;").as_deref(),
            Some("var(--a)")
        );
        assert_eq!(style_fill("fill-opacity:1"), None);
        assert_eq!(style_fill("fill:a!b;fill:c").as_deref(), Some("c"));
    }

    #[test]
    fn recolours_label_icons() {
        let svg = r#"<g fill="var(--_nt)"><g class="x"><g class="mermaid-label-icon" transform="scale(1)"><path/></g></g></g>"#;
        assert_eq!(
            recolour(svg),
            r#"<g fill="var(--_nt)"><g class="x"><g transform="scale(1)" color="var(--_nt)"><path/></g></g></g>"#
        );
    }
}
