// Ported from @mermaid-js/plugin-icons 13.0.0-alpha.3, `src/resolve.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// `resolve.ts` is ported from Iconify's utilities (https://github.com/iconify/iconify,
// `@iconify/utils` 3.1.7: `getIconData`, `getIconsTree`, `mergeIconData`,
// `mergeIconTransformations` and the box and transform part of `iconToSVG`),
// Copyright (c) 2021-PRESENT Vjacheslav Trushkin. MIT License (see THIRD_PARTY_NOTICES).

//! Icon lookup in an Iconify JSON pack: icons, alias chains, pack and icon dimensions, and the
//! rotation and flips folded into one transform. Names are looked up as own properties only,
//! and packs are untrusted data: a value of the wrong type counts as unset.

use serde_json::Value;

use crate::jsnum;

const DEFAULT_SIZE: f64 = 16.0;
/// Longer alias chains than this are treated as broken.
const MAX_CHAIN: usize = 64;

/// An icon with its box and transformations resolved.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved<'a> {
    pub body: &'a str,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub rotate: f64,
    pub h_flip: bool,
    pub v_flip: bool,
}

/// JavaScript's `typeof v === 'object' && v !== null`.
pub(crate) fn is_object(v: &Value) -> bool {
    matches!(v, Value::Object(_) | Value::Array(_))
}

/// `Object.hasOwn(record, name) ? record[name] : undefined` for a JSON object or array.
pub(crate) fn own<'a>(record: &'a Value, name: &str) -> Option<&'a Value> {
    match record {
        Value::Object(m) => m.get(name),
        Value::Array(a) => {
            // Array indices are canonical numbers below 2^32 - 1; `length` is a number.
            if name == "length" {
                return None;
            }
            let canonical = name == "0" || (!name.starts_with('0') && !name.is_empty());
            let i: u32 = name.parse().ok().filter(|_| canonical)?;
            if !name.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            a.get(i as usize)
        }
        _ => None,
    }
}

/// JavaScript's `Boolean(v)`.
fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

fn number(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|n| n.is_finite())
}

fn positive(v: Option<&Value>) -> Option<f64> {
    number(v).filter(|&n| n > 0.0)
}

fn quarter_turns(v: Option<&Value>) -> f64 {
    number(v).filter(|n| n.fract() == 0.0).unwrap_or(0.0)
}

/// An own entry of a pack record that has the string field `key`.
fn entry<'a>(record: Option<&'a Value>, name: &str, key: &str) -> Option<&'a Value> {
    let record = record.filter(|r| is_object(r))?;
    let v = own(record, name)?;
    (is_object(v) && matches!(own(v, key), Some(Value::String(_)))).then_some(v)
}

fn icon_of<'a>(pack: &'a Value, name: &str) -> Option<&'a Value> {
    entry(own(pack, "icons"), name, "body")
}

fn alias_of<'a>(pack: &'a Value, name: &str) -> Option<&'a Value> {
    entry(own(pack, "aliases"), name, "parent")
}

/// The names from `name` up to the icon it resolves to, or `None` for a loop or a gap.
fn chain<'a>(pack: &'a Value, name: &'a str) -> Option<Vec<&'a str>> {
    let mut names = vec![name];
    let mut current = name;
    while icon_of(pack, current).is_none() {
        let parent = alias_of(pack, current).and_then(|a| own(a, "parent")?.as_str())?;
        if parent.is_empty() || names.contains(&parent) || names.len() > MAX_CHAIN {
            return None;
        }
        names.push(parent);
        current = parent;
    }
    Some(names)
}

/// The icon `name` of `pack`, aliases followed, with Iconify's defaults (a 16 × 16 box at 0, 0)
/// where neither the icon, its aliases nor the pack set a value. `None` when the pack has no
/// such icon or its alias chain is broken.
pub fn get_icon<'a>(pack: &'a Value, name: &'a str) -> Option<Resolved<'a>> {
    let names = chain(pack, name)?;
    let icon = icon_of(pack, names[names.len() - 1])?;
    let mut rotate = 0.0;
    let mut h_flip = false;
    let mut v_flip = false;
    let (mut left, mut top, mut width, mut height) = (None, None, None, None);
    for n in &names {
        let props = icon_of(pack, n).or_else(|| alias_of(pack, n))?;
        rotate = (rotate + quarter_turns(own(props, "rotate"))) % 4.0;
        h_flip = h_flip != truthy(own(props, "hFlip"));
        v_flip = v_flip != truthy(own(props, "vFlip"));
        left = left.or_else(|| number(own(props, "left")));
        top = top.or_else(|| number(own(props, "top")));
        width = width.or_else(|| positive(own(props, "width")));
        height = height.or_else(|| positive(own(props, "height")));
    }
    Some(Resolved {
        body: own(icon, "body")?.as_str()?,
        left: left.or_else(|| number(own(pack, "left"))).unwrap_or(0.0),
        top: top.or_else(|| number(own(pack, "top"))).unwrap_or(0.0),
        width: width
            .or_else(|| positive(own(pack, "width")))
            .unwrap_or(DEFAULT_SIZE),
        height: height
            .or_else(|| positive(own(pack, "height")))
            .unwrap_or(DEFAULT_SIZE),
        rotate,
        h_flip,
        v_flip,
    })
}

/// The view box an icon draws in and the transform for its rotation and flips, as Iconify's
/// `iconToSVG` computes them.
pub fn icon_box(icon: &Resolved<'_>) -> ([f64; 4], Option<String>) {
    let s = jsnum::to_string;
    let (mut left, mut top, mut width, mut height) = (icon.left, icon.top, icon.width, icon.height);
    let mut rotation = icon.rotate;
    let mut transforms: Vec<String> = Vec::new();
    if icon.h_flip && icon.v_flip {
        rotation += 2.0;
    } else if icon.h_flip || icon.v_flip {
        if icon.h_flip {
            transforms.push(format!("translate({} {})", s(width + left), s(0.0 - top)));
            transforms.push("scale(-1 1)".into());
        } else {
            transforms.push(format!("translate({} {})", s(0.0 - left), s(height + top)));
            transforms.push("scale(1 -1)".into());
        }
        left = 0.0;
        top = 0.0;
    }
    rotation = ((rotation % 4.0) + 4.0) % 4.0;
    if rotation == 1.0 {
        let c = s(height / 2.0 + top);
        transforms.insert(0, format!("rotate(90 {c} {c})"));
    } else if rotation == 2.0 {
        transforms.insert(
            0,
            format!(
                "rotate(180 {} {})",
                s(width / 2.0 + left),
                s(height / 2.0 + top)
            ),
        );
    } else if rotation == 3.0 {
        let c = s(width / 2.0 + left);
        transforms.insert(0, format!("rotate(-90 {c} {c})"));
    }
    if rotation % 2.0 == 1.0 {
        (left, top, width, height) = (top, left, height, width);
    }
    let transform = (!transforms.is_empty()).then(|| transforms.join(" "));
    ([left, top, width, height], transform)
}
