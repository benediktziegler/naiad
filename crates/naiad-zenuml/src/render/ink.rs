// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/render/group-ink.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
//
// Adapted from ZenUML Core `src/utils/groupContrast.ts`.

//! The ink a mark needs to stay readable over a coloured group.

use naiad_core::jsnum;
use naiad_core::svg::{Value, check_color, check_filter};
use naiad_core::theme::Theme;
use naiad_core::theme::color::{Rgba, composite, contrast_ratio, parse_color};

use crate::layout::{GROUP_BORDER_HALF, Group};

/// The opacity of a number badge.
pub(crate) const NUMBER_BADGE_OPACITY: f64 = 0.06;

const BLACK: Rgba = [0.0, 0.0, 0.0, 1.0];
const WHITE: Rgba = [255.0, 255.0, 255.0, 1.0];

fn readable_ink(background: Rgba) -> &'static str {
    if contrast_ratio(BLACK, background) >= contrast_ratio(WHITE, background) {
        "black"
    } else {
        "white"
    }
}

/// `groupTitleInk`: black or white, whichever reads better over the paint on the frame.
pub(crate) fn group_title_ink(paint: Rgba, frame: Rgba, fallback: &str) -> String {
    check_color(readable_ink(composite(paint, frame))).unwrap_or_else(|| fallback.to_owned())
}

/// What a mark is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    Label,
    Number,
    Arrow,
    Lifeline,
}

/// Where a number is: on a badge or without one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NumberKind {
    WithBadge,
    WithoutBadge,
}

struct Span {
    left: f64,
    right: f64,
    background: Rgba,
}

/// The ink changes of a diagram with coloured groups.
pub(crate) struct GroupInk {
    spans: Vec<Span>,
    label: Option<Rgba>,
    number: Option<Rgba>,
    arrow: Option<Rgba>,
    lifeline: Option<Rgba>,
    badge: Option<Rgba>,
}

/// A change of ink.
#[derive(Debug, Clone)]
pub(crate) struct Change {
    pub color: String,
    pub edge: bool,
}

impl GroupInk {
    /// `groupInk`: `None` unless the frame is opaque and a group has a colour.
    pub fn new(theme: &Theme, groups: &[Group]) -> Option<GroupInk> {
        let frame = theme.rgba("zenumlFrameBkg")?;
        if frame[3] != 1.0 {
            return None;
        }
        let spans: Vec<Span> = groups
            .iter()
            .filter_map(|g| {
                let fill = parse_color(g.color.as_deref()?)?;
                if fill[3] == 0.0 {
                    return None;
                }
                Some(Span {
                    left: g.rect.x - GROUP_BORDER_HALF,
                    right: g.rect.x + g.rect.width + GROUP_BORDER_HALF,
                    background: composite(fill, frame),
                })
            })
            .collect();
        if spans.is_empty() {
            return None;
        }
        let number = theme.rgba("zenumlSequenceColor");
        Some(GroupInk {
            spans,
            label: theme.rgba("zenumlMessageTextColor"),
            number,
            arrow: theme.rgba("zenumlMessageColor"),
            lifeline: theme.rgba("zenumlLifelineColor"),
            badge: number.map(|n| [n[0], n[1], n[2], n[3] * NUMBER_BADGE_OPACITY]),
        })
    }

    /// The ink change of `mark` between `start` and `end`, when it needs one.
    pub fn change(&self, mark: Mark, start: f64, end: f64, has_badge: bool) -> Option<Change> {
        let ink = match mark {
            Mark::Label => self.label,
            Mark::Number => self.number,
            Mark::Arrow => self.arrow,
            Mark::Lifeline => self.lifeline,
        }?;
        let low = jsnum::min(start, end);
        let high = jsnum::max(start, end);
        for span in self.spans.iter().rev() {
            if low >= span.right || high <= span.left {
                continue;
            }
            let minimum = if mark == Mark::Arrow { 3.0 } else { 4.5 };
            let badge = if has_badge { self.badge } else { None };
            let inside = badge.map_or(span.background, |b| composite(b, span.background));
            let current = contrast_ratio(composite(ink, inside), inside);
            if current < minimum {
                return Some(Change {
                    color: readable_ink(inside).to_owned(),
                    edge: low < span.left || high > span.right,
                });
            }
            if low >= span.left && high <= span.right {
                return None;
            }
        }
        None
    }
}

/// A colour and the filter that gives it an edge.
pub(crate) struct Ink {
    pub color: String,
    pub filter: Option<String>,
}

/// `inkPaint`.
pub(crate) fn ink_paint(change: Option<Change>, fallback: &str) -> Ink {
    let Some(change) = change else {
        return Ink {
            color: fallback.to_owned(),
            filter: None,
        };
    };
    if change.edge {
        // The writer does not accept paint-order. A checked two-sided shadow gives the mark a
        // contrasting edge without painting over its original fill.
        Ink {
            color: fallback.to_owned(),
            filter: check_filter(&format!(
                "drop-shadow(0 1px 0 {0}) drop-shadow(0 -1px 0 {0})",
                change.color
            )),
        }
    } else {
        Ink {
            color: check_color(&change.color).unwrap_or_else(|| fallback.to_owned()),
            filter: None,
        }
    }
}

/// Where a label's text is anchored.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Anchor {
    Start,
    Middle,
    End,
}

/// `labelInk`: the fill and filter of a label.
pub(crate) fn label_ink(
    ink: Option<&GroupInk>,
    x: f64,
    width: f64,
    fallback: &str,
    anchor: Anchor,
    number: Option<NumberKind>,
) -> (Value, Option<Value>) {
    let offset = match anchor {
        Anchor::Start => 0.0,
        Anchor::Middle => 0.5,
        Anchor::End => 1.0,
    };
    let left = x - offset * width;
    let mark = if number.is_some() {
        Mark::Number
    } else {
        Mark::Label
    };
    let change = ink.and_then(|i| {
        i.change(
            mark,
            left,
            left + width,
            number == Some(NumberKind::WithBadge),
        )
    });
    let result = ink_paint(change, fallback);
    (Value::Str(result.color), result.filter.map(Value::Str))
}
