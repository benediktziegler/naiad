// Ported from mermaid 12.3.0, `src/diagrams/cynefin/cynefinBoundaries.ts` and the geometry of
// `src/diagrams/cynefin/cynefinRenderer.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Where v12 draws a cynefin diagram: the domains, the wavy boundaries (seeded mulberry32
//! noise), the labels, the item badges and the transition arrows.

use naiad_core::jsnum::to_string as js;
use naiad_core::text::{Font, Measurer, Style};

use crate::config::CynefinConfig;
use crate::model::{CynefinModel, DomainName};

/// The items the confusion ellipse shows before a `+N more` badge (`MAX_CONFUSION_ITEMS`).
pub const MAX_CONFUSION_ITEMS: usize = 3;

/// An item badge's height.
pub const ITEM_HEIGHT: f64 = 26.0;

/// The space left and right of a badge's text.
pub const ITEM_PADDING_X: f64 = 10.0;

/// The items' font size (the theme's `cynefin.itemFontSize`).
pub const ITEM_FONT_SIZE: f64 = 12.0;

/// The domain names' font size (`cynefin.domainFontSize`); the title is 2 larger. Subtitles
/// and arrow labels are 1 smaller than the items ([`ITEM_FONT_SIZE`]).
pub const DOMAIN_FONT_SIZE: f64 = 16.0;

/// A domain's decision model and practice (`DOMAIN_META`).
pub fn domain_meta(d: DomainName) -> (&'static str, &'static str) {
    match d {
        DomainName::Complex => (
            "Probe \u{2192} Sense \u{2192} Respond",
            "Emergent Practices",
        ),
        DomainName::Complicated => ("Sense \u{2192} Analyse \u{2192} Respond", "Good Practices"),
        DomainName::Clear => (
            "Sense \u{2192} Categorise \u{2192} Respond",
            "Best Practices",
        ),
        DomainName::Chaotic => ("Act \u{2192} Sense \u{2192} Respond", "Novel Practices"),
        DomainName::Confusion => ("", "Disorder"),
    }
}

/// A domain's region: its centre and its box (`getDomainLayouts`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Region {
    /// The centre.
    pub cx: f64,
    /// The centre.
    pub cy: f64,
    /// The box's left.
    pub x: f64,
    /// The box's top.
    pub y: f64,
    /// The box's width.
    pub w: f64,
    /// The box's height.
    pub h: f64,
}

/// Where v12 places `d` in a `width` × `height` diagram.
pub fn region(d: DomainName, width: f64, height: f64) -> Region {
    let hw = width / 2.0;
    let hh = height / 2.0;
    let r = |cx, cy, x, y, w, h| Region { cx, cy, x, y, w, h };
    match d {
        DomainName::Complex => r(hw / 2.0, hh / 2.0, 0.0, 0.0, hw, hh),
        DomainName::Complicated => r(hw + hw / 2.0, hh / 2.0, hw, 0.0, hw, hh),
        DomainName::Chaotic => r(hw / 2.0, hh + hh / 2.0, 0.0, hh, hw, hh),
        DomainName::Clear => r(hw + hw / 2.0, hh + hh / 2.0, hw, hh, hw, hh),
        DomainName::Confusion => r(hw, hh, hw * 0.7, hh * 0.7, hw * 0.6, hh * 0.6),
    }
}

/// JavaScript's `ToInt32`.
fn to_int32(v: f64) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    let m = v.trunc().rem_euclid(4_294_967_296.0);
    // `m` is in [0, 2^32): exact as an `i64`, then wrapped to 32 bits.
    m as i64 as u32 as i32
}

/// `seededRandom`: mulberry32 of `seed`, in [0, 1).
pub fn seeded_random(seed: f64) -> f64 {
    let mut t = to_int32(seed + f64::from(0x6d2b_79f5_u32));
    t = (t ^ ((t as u32 >> 15) as i32)).wrapping_mul(t | 1);
    t ^= t.wrapping_add((t ^ ((t as u32 >> 7) as i32)).wrapping_mul(t | 61));
    f64::from((t ^ ((t as u32 >> 14) as i32)) as u32) / 4_294_967_296.0
}

/// `hashString`: Java's string hash over UTF-16 units, in 32 bits.
pub fn hash_string(s: &str) -> i32 {
    let mut hash: i32 = 0;
    for ch in s.encode_utf16() {
        hash = hash
            .wrapping_shl(5)
            .wrapping_sub(hash)
            .wrapping_add(i32::from(ch));
    }
    hash
}

/// `resolveSeed`: a non-zero configured seed, or the hash of the SVG's id.
pub fn resolve_seed(configured: f64, id: &str) -> f64 {
    if configured.is_finite() && configured != 0.0 {
        configured
    } else {
        f64::from(hash_string(id))
    }
}

/// Seven cubic segments through jittered points: `generateFoldPath` (vertical, through the
/// middle) or `generateHorizontalBoundary`.
fn wave(width: f64, height: f64, seed: f64, amplitude: f64, vertical: bool) -> String {
    const SEGMENTS: usize = 7;
    let (jitter_step, offset_step, offset_add) = if vertical {
        (17.0, 31.0, 7.0)
    } else {
        (23.0, 37.0, 11.0)
    };
    let points: Vec<(f64, f64)> = (0..=SEGMENTS)
        .map(|i| {
            let i = i as f64;
            let jitter = seeded_random(seed + i * jitter_step) * amplitude * 2.0 - amplitude;
            if vertical {
                (width / 2.0 + jitter, i * (height / SEGMENTS as f64))
            } else {
                (i * (width / SEGMENTS as f64), height / 2.0 + jitter)
            }
        })
        .collect();
    let mut d = format!("M{},{}", js(points[0].0), js(points[0].1));
    for (i, pair) in points.windows(2).enumerate() {
        let (p0, p1) = (pair[0], pair[1]);
        let dir = if i % 2 == 0 { 1.0 } else { -1.0 };
        let offset =
            amplitude * 1.5 * dir * seeded_random(seed + i as f64 * offset_step + offset_add);
        let (c1, c2) = if vertical {
            let mid = (p0.1 + p1.1) / 2.0;
            ((p0.0 + offset, mid), (p1.0 - offset, mid))
        } else {
            let mid = (p0.0 + p1.0) / 2.0;
            ((mid, p0.1 + offset), (mid, p1.1 - offset))
        };
        d.push_str(&format!(
            " C{},{} {},{} {},{}",
            js(c1.0),
            js(c1.1),
            js(c2.0),
            js(c2.1),
            js(p1.0),
            js(p1.1)
        ));
    }
    d
}

/// `generateCliffPath`: the steep S-curve between Chaotic and Clear.
fn cliff(width: f64, height: f64) -> String {
    let cx = width / 2.0;
    let top = height * 0.5;
    let bottom = height;
    let a = width * 0.03;
    let at = |f: f64| top + (bottom - top) * f;
    format!(
        "M{},{} C{},{} {},{} {},{} C{},{} {},{} {},{}",
        js(cx),
        js(top),
        js(cx + a),
        js(at(0.2)),
        js(cx - a * 1.5),
        js(at(0.55)),
        js(cx + a * 0.5),
        js(at(0.75)),
        js(cx - a),
        js(at(0.85)),
        js(cx + a * 0.3),
        js(at(0.95)),
        js(cx),
        js(bottom)
    )
}

/// `generateConfusionPath`: an ellipse as two arcs.
fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> String {
    format!(
        "M{},{} A{},{} 0 1,1 {},{} A{},{} 0 1,1 {},{} Z",
        js(cx - rx),
        js(cy),
        js(rx),
        js(ry),
        js(cx + rx),
        js(cy),
        js(rx),
        js(ry),
        js(cx - rx),
        js(cy)
    )
}

/// A text v12 writes: where, and what.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    /// Its anchor point.
    pub x: f64,
    /// Its anchor point.
    pub y: f64,
    /// The text.
    pub text: String,
}

/// An item badge.
#[derive(Debug, Clone, PartialEq)]
pub struct Badge {
    /// The domain it sits in.
    pub domain: DomainName,
    /// Its top left corner (the group's `translate`).
    pub x: f64,
    /// Its top left corner.
    pub y: f64,
    /// Its width: the text's plus padding.
    pub width: f64,
    /// The label, as the DB holds it.
    pub text: String,
    /// Whether it is the confusion domain's `+N more` badge.
    pub overflow: bool,
}

/// A transition arrow: a quadratic curve between domain centres.
#[derive(Debug, Clone, PartialEq)]
pub struct Arrow {
    /// The path's `d`.
    pub d: String,
    /// The label at the curve's control point, if any.
    pub label: Option<Label>,
}

/// Where everything goes, in the coordinates of the padded root group.
#[derive(Debug, Clone, PartialEq)]
pub struct CynefinLayout {
    /// The SVG's width (`width + 2 * padding`).
    pub total_width: f64,
    /// The SVG's height.
    pub total_height: f64,
    /// The root group's offset.
    pub padding: f64,
    /// The four quadrants' backgrounds.
    pub quadrants: Vec<(DomainName, Region)>,
    /// The vertical and horizontal wavy boundaries.
    pub boundaries: [String; 2],
    /// The cliff.
    pub cliff: String,
    /// The confusion ellipse.
    pub confusion: String,
    /// The domains' names (the quadrants', then Confusion).
    pub names: Vec<Label>,
    /// The subtitles (decision model and practice), when shown.
    pub subtitles: Vec<Label>,
    /// The item badges.
    pub badges: Vec<Badge>,
    /// The transition arrows.
    pub arrows: Vec<Arrow>,
    /// The title, when there is one.
    pub title: Option<Label>,
}

/// The domains with a quadrant, in v12's order.
pub const QUADRANTS: [DomainName; 4] = [
    DomainName::Complex,
    DomainName::Complicated,
    DomainName::Chaotic,
    DomainName::Clear,
];

/// Lays out `model`. `id` is the SVG's id (it seeds the boundaries when the config's seed is
/// 0); text is measured in `family`.
pub fn layout_cynefin(
    model: &CynefinModel,
    config: &CynefinConfig,
    measurer: &dyn Measurer,
    family: &str,
    id: &str,
) -> CynefinLayout {
    let (width, height, padding) = (config.width, config.height, config.padding);
    let desc = config.show_domain_descriptions;
    let amplitude = config.boundary_amplitude;
    let seed = resolve_seed(config.seed, id);
    let at = |d| region(d, width, height);
    let font = Font {
        family: family.to_owned(),
        size: ITEM_FONT_SIZE,
        weight: 400,
    };

    let mut names: Vec<Label> = QUADRANTS
        .iter()
        .map(|&d| {
            let r = at(d);
            let name = d.as_str();
            Label {
                x: r.cx,
                y: if desc { r.cy - 30.0 } else { r.cy },
                text: format!("{}{}", name[..1].to_uppercase(), &name[1..]),
            }
        })
        .collect();
    names.push(Label {
        x: width / 2.0,
        y: if desc {
            height / 2.0 - 10.0
        } else {
            height / 2.0
        },
        text: "Confusion".to_owned(),
    });

    let mut subtitles = Vec::new();
    if desc {
        for &d in &QUADRANTS {
            let r = at(d);
            let (model_text, practice) = domain_meta(d);
            subtitles.push(Label {
                x: r.cx,
                y: r.cy - 10.0,
                text: model_text.to_owned(),
            });
            subtitles.push(Label {
                x: r.cx,
                y: r.cy + 5.0,
                text: practice.to_owned(),
            });
        }
        subtitles.push(Label {
            x: width / 2.0,
            y: height / 2.0 + 8.0,
            text: domain_meta(DomainName::Confusion).1.to_owned(),
        });
    }

    let mut badges = Vec::new();
    for name in DomainName::DRAW_ORDER {
        let Some(domain) = model.domain(name).filter(|d| !d.items.is_empty()) else {
            continue;
        };
        let r = at(name);
        let confusion = name == DomainName::Confusion;
        let (shown, overflow) = if confusion && domain.items.len() > MAX_CONFUSION_ITEMS {
            (
                &domain.items[..MAX_CONFUSION_ITEMS],
                domain.items.len() - MAX_CONFUSION_ITEMS,
            )
        } else {
            (&domain.items[..], 0)
        };
        let start = if confusion {
            r.cy + if desc { 22.0 } else { 14.0 }
        } else {
            r.cy + if desc { 25.0 } else { 15.0 }
        };
        let mut badge = |text: String, y: f64, overflow: bool| {
            // `getBBox().width`, or 7 a UTF-16 unit when the text measures nothing.
            let mut w = measurer.width(&text, &font, Style::NONE);
            if w.is_nan() || w <= 0.0 {
                w = text.encode_utf16().count() as f64 * 7.0;
            }
            let bw = w + ITEM_PADDING_X * 2.0;
            badges.push(Badge {
                domain: name,
                x: r.cx - bw / 2.0,
                y,
                width: bw,
                text,
                overflow,
            });
        };
        for (i, item) in shown.iter().enumerate() {
            badge(item.clone(), start + i as f64 * (ITEM_HEIGHT + 4.0), false);
        }
        if overflow > 0 {
            badge(
                format!("+{overflow} more"),
                start + shown.len() as f64 * (ITEM_HEIGHT + 4.0),
                true,
            );
        }
    }

    let arrows = model
        .transitions
        .iter()
        .map(|t| {
            let (a, b) = (at(t.from), at(t.to));
            let (x1, y1, x2, y2) = (a.cx, a.cy, b.cx, b.cy);
            let mx = (x1 + x2) / 2.0;
            let my = (y1 + y2) / 2.0;
            let dx = x2 - x1;
            let dy = y2 - y1;
            let len = (dx * dx + dy * dy).sqrt();
            let offset = len * 0.15;
            let nx = -dy / len;
            let ny = dx / len;
            let cpx = mx + nx * offset;
            let cpy = my + ny * offset;
            Arrow {
                d: format!(
                    "M{},{} Q{},{} {},{}",
                    js(x1),
                    js(y1),
                    js(cpx),
                    js(cpy),
                    js(x2),
                    js(y2)
                ),
                label: t.label.as_ref().map(|l| Label {
                    x: cpx,
                    y: cpy - 6.0,
                    text: l.clone(),
                }),
            }
        })
        .collect();

    CynefinLayout {
        total_width: width + padding * 2.0,
        total_height: height + padding * 2.0,
        padding,
        quadrants: QUADRANTS.iter().map(|&d| (d, at(d))).collect(),
        boundaries: [
            wave(width, height, seed, amplitude, true),
            wave(width, height, seed + 100.0, amplitude, false),
        ],
        cliff: cliff(width, height),
        confusion: ellipse(width / 2.0, height / 2.0, width * 0.15, height * 0.15),
        names,
        subtitles,
        badges,
        arrows,
        title: (!model.title.is_empty()).then(|| Label {
            x: width / 2.0,
            y: -padding / 2.0,
            text: model.title.clone(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_like_javascript() {
        // `hashString("naiad")` in Node.
        assert_eq!(hash_string("naiad"), 104_581_049);
        assert_eq!(to_int32(4_294_967_296.0 + 5.0), 5);
        assert_eq!(to_int32(-1.5), -1);
        assert_eq!(to_int32(2_147_483_648.0), i32::MIN);
        let r = seeded_random(42.0);
        assert!((0.0..1.0).contains(&r));
    }
}
