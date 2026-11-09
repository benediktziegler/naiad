// Ported from mermaid 12.3.0, `src/diagrams/kanban/kanbanRenderer.ts` (its geometry), and
// from what it calls: `src/rendering-util/rendering-elements/shapes/kanbanItem.ts`,
// `clusters.js` (`kanbanSection`), `shapes/util.ts` (`labelHelper`, `insertLabel`),
// `src/rendering-util/createText.ts` (`addHtmlSpan`) and `setupGraphViewbox`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The layout: sections side by side, items stacked in them, as v12 places them.
//!
//! v12 draws labels as HTML and sizes them with the browser. The fixtures' generator stands in
//! for the browser with @mermaid-js/core's `layoutLabel` (see
//! `conformance/experimental/tools/geometry/kanban.mjs`), which naiad ports as
//! [`layout_label_with`]: a label is laid out unwrapped, and when that is at least as wide as
//! its maximum width (where v12 switches the label to wrapping), wrapped at that width, which
//! is then its width.

use naiad_core::text::{Font, LabelBox, LabelOptions, Measurer, layout_label_with};
use naiad_core::{Diagnostic, Range};

use crate::config::KanbanConfig;
use crate::markdown;
use crate::model::KanbanModel;
use crate::parser::{DRAW_LIMIT, NODE_LIMIT, draw_limit};
use naiad_marked::Marked;
use std::collections::HashMap;

/// The padding v12's renderer uses between sections and items.
const PADDING: f64 = 10.0;

/// The viewBox padding: v12 reads `mindmap.padding` (10 by default) for kanban diagrams.
const VIEW_PADDING: f64 = 10.0;

/// A label as drawn: its box's top left corner, relative to its parent, and its lines.
#[derive(Debug, Clone, PartialEq)]
pub struct LabelDraw {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// The box's width (the wrapping width when the label wraps).
    pub width: f64,
    /// The box's height.
    pub height: f64,
    /// The label in naiad's label syntax (`<b>`, `<i>`, `<br>`), as laid out.
    pub text: String,
    /// The laid-out lines.
    pub lines: LabelBox,
}

/// A section (a column) as drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionDraw {
    /// The node, an index into [`KanbanModel::nodes`].
    pub node: usize,
    /// The section's number, from 1.
    pub number: usize,
    /// The rectangle: left, top, width, height.
    pub rect: [f64; 4],
    /// The label, relative to the diagram.
    pub label: LabelDraw,
}

/// An item (a card) as drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemDraw {
    /// The node, an index into [`KanbanModel::nodes`].
    pub node: usize,
    /// The section's index in [`KanbanLayout::sections`].
    pub section: usize,
    /// The item's centre (its group's `translate`).
    pub x: f64,
    /// The item's centre.
    pub y: f64,
    /// The rectangle relative to the centre: left, top, width, height.
    pub rect: [f64; 4],
    /// The title, relative to the centre.
    pub title: LabelDraw,
    /// The ticket, relative to the centre.
    pub ticket: LabelDraw,
    /// The assignee, relative to the centre.
    pub assigned: LabelDraw,
    /// The ticket link (`ticketBaseUrl` with `#TICKET#` replaced), when there is one.
    pub link: Option<String>,
    /// The priority bar, relative to the centre: `x1`, `y1`, `x2`, `y2`, and its colour
    /// (`None` for none, as for `Medium`).
    pub priority: Option<([f64; 4], Option<&'static str>)>,
}

/// A laid-out kanban diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct KanbanLayout {
    /// The sections, in order.
    pub sections: Vec<SectionDraw>,
    /// The items, section by section.
    pub items: Vec<ItemDraw>,
    /// `x`, `y`, width, height.
    pub view_box: [f64; 4],
}

/// `colorFromPriority`.
fn priority_color(p: &str) -> Option<&'static str> {
    match p {
        "Very High" => Some("red"),
        "High" => Some("orange"),
        "Low" => Some("blue"),
        "Very Low" => Some("lightblue"),
        _ => None,
    }
}

/// A box: left, top, right, bottom.
type Bounds = [f64; 4];

fn union(a: Option<Bounds>, b: Bounds) -> Option<Bounds> {
    Some(match a {
        None => b,
        Some(a) => [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ],
    })
}

fn label_bounds(l: &LabelDraw, dx: f64, dy: f64) -> Bounds {
    [l.x + dx, l.y + dy, l.x + dx + l.width, l.y + dy + l.height]
}

/// Measures one label the way the fixtures' browser does. `label` is v12's label text (before
/// its `decodeEntities`), `section` whether it is a section's title, `max` the label's maximum
/// width.
fn measure(
    label: &str,
    section: bool,
    max: f64,
    font: &Font,
    measurer: &dyn Measurer,
    marked: &mut Marked,
) -> LabelDraw {
    let text = markdown::to_label(label, section, marked);
    let lay = |w: f64| layout_label_with(&text, font, w, measurer, LabelOptions::default());
    let (width, lines) = if text.is_empty() {
        (0.0, lay(f64::INFINITY))
    } else {
        let natural = lay(f64::INFINITY);
        if natural.width >= max {
            (max, lay(max))
        } else {
            (natural.width, natural)
        }
    };
    let height = if text.is_empty() { 0.0 } else { lines.height };
    LabelDraw {
        x: 0.0,
        y: 0.0,
        width,
        height,
        text,
        lines,
    }
}

/// `base.replace("#TICKET#", ticket)` in JavaScript: the first `#TICKET#` is replaced, and
/// `$$`, `$&`, `` $` `` and `$'` in the ticket are expanded (the pattern has no groups, so
/// other `$`s stay).
fn ticket_url(base: &str, ticket: &str) -> String {
    const PATTERN: &str = "#TICKET#";
    let Some(at) = base.find(PATTERN) else {
        return base.to_owned();
    };
    let (before, after) = (&base[..at], &base[at + PATTERN.len()..]);
    let mut out = String::with_capacity(base.len() + ticket.len());
    out.push_str(before);
    let mut rest = ticket;
    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        match tail.chars().next() {
            Some('$') => out.push('$'),
            Some('&') => out.push_str(PATTERN),
            Some('`') => out.push_str(before),
            Some('\'') => out.push_str(after),
            _ => {
                out.push('$');
                rest = tail;
                continue;
            }
        }
        rest = &tail[1..];
    }
    out.push_str(rest);
    out.push_str(after);
    out
}

/// Lays out `model` as v12 does, with labels in `font`.
///
/// # Errors
///
/// `NODE_LIMIT` when sections that share an id list more than [`NODE_LIMIT`] items in all
/// (each such section lists the items of all of them, as in Mermaid 12).
pub fn layout_kanban(
    model: &KanbanModel,
    config: &KanbanConfig,
    font: &Font,
    measurer: &dyn Measurer,
) -> Result<KanbanLayout, Diagnostic> {
    let mut marked = Marked::default();
    // Each item's measured title, ticket and assignee, by their text: sections that share an
    // id list the same items, and the model lists them once per such section already.
    let mut measured: HashMap<[&str; 3], [LabelDraw; 3]> = HashMap::new();
    let mut bytes = 0;
    let mut heights = vec![0.0_f64; model.nodes.len()];
    let w = config.section_width;
    let mut sections = Vec::new();
    let mut max_label_height: f64 = 25.0;
    for (i, n) in model.nodes.iter().enumerate().filter(|(_, n)| n.section) {
        let number = sections.len() + 1;
        let x = w * number as f64 + (number as f64 - 1.0) * PADDING / 2.0;
        let mut label = measure(&n.label, true, w, font, measurer, &mut marked);
        label.x = x - label.width / 2.0;
        label.y = -w * 3.0 / 2.0;
        max_label_height = max_label_height.max(label.height);
        sections.push(SectionDraw {
            node: i,
            number,
            rect: [x - w / 2.0, -w * 3.0 / 2.0, w, w * 3.0],
            label,
        });
    }
    let mut items = Vec::new();
    for (s, section) in sections.iter_mut().enumerate() {
        let id = &model.nodes[section.node].id;
        let center = section.rect[0] + w / 2.0;
        let top = -w * 3.0 / 2.0 + max_label_height;
        let mut y = top;
        for (i, n) in model.nodes.iter().enumerate() {
            if n.section || n.parent.as_deref() != Some(id.as_str()) {
                continue;
            }
            if items.len() >= NODE_LIMIT {
                return Err(Diagnostic::error(
                    "NODE_LIMIT",
                    format!("A kanban diagram draws at most {NODE_LIMIT} items."),
                    Range::default(),
                ));
            }
            let total_width = w - 1.5 * PADDING;
            let inner = total_width - 10.0;
            let key = [
                n.label.as_str(),
                n.ticket.as_deref().unwrap_or(""),
                n.assigned.as_deref().unwrap_or(""),
            ];
            bytes += key.iter().map(|t| t.len()).sum::<usize>();
            if bytes > DRAW_LIMIT {
                return Err(draw_limit(Range::default()));
            }
            let [mut title, mut ticket, mut assigned] = measured
                .entry(key)
                .or_insert_with(|| {
                    key.map(|l| measure(l, false, inner, font, measurer, &mut marked))
                })
                .clone();
            let height_adj = ticket.height.max(assigned.height) / 2.0;
            // v12 keeps the height on the node and takes the larger one when it draws the
            // node again (an item listed by several sections that share an id).
            let total_height = (title.height + PADDING * 2.0).max(heights[i]) + height_adj;
            heights[i] = total_height;
            let (rx, ry) = (-total_width / 2.0, -total_height / 2.0);
            title.x = PADDING - total_width / 2.0;
            title.y = -height_adj - title.height / 2.0;
            ticket.x = PADDING - total_width / 2.0;
            ticket.y = -height_adj + title.height / 2.0;
            assigned.x = PADDING + total_width / 2.0 - assigned.width - 2.0 * PADDING;
            assigned.y = -height_adj + title.height / 2.0;
            let link = match (&n.ticket, config.ticket_base_url.as_str()) {
                (Some(t), base) if !base.is_empty() && !t.is_empty() => Some(ticket_url(base, t)),
                _ => None,
            };
            let priority = n.priority.as_deref().map(|p| {
                let x = rx + 2.0;
                // `Math.floor(rx / 2)` with the corner radius 5.
                ([x, ry + 2.0, x, ry + total_height - 2.0], priority_color(p))
            });
            let mut b = union(None, [rx, ry, rx + total_width, ry + total_height]);
            for l in [&title, &ticket, &assigned] {
                b = union(b, label_bounds(l, 0.0, 0.0));
            }
            if let Some((l, _)) = priority {
                b = union(b, [l[0], l[1], l[2], l[3]]);
            }
            let b = b.expect("a rect");
            let height = b[3] - b[1];
            let cy = y + height / 2.0;
            y = cy + height / 2.0 + PADDING / 2.0;
            items.push(ItemDraw {
                node: i,
                section: s,
                x: center,
                y: cy,
                rect: [rx, ry, total_width, total_height],
                title,
                ticket,
                assigned,
                link,
                priority,
            });
        }
        section.rect[3] = (y - top + 3.0 * PADDING).max(50.0) + (max_label_height - 25.0);
    }
    let mut b: Option<Bounds> = None;
    for s in &sections {
        let r = s.rect;
        b = union(b, [r[0], r[1], r[0] + r[2], r[1] + r[3]]);
        b = union(b, label_bounds(&s.label, 0.0, 0.0));
    }
    for it in &items {
        let r = it.rect;
        b = union(
            b,
            [
                it.x + r[0],
                it.y + r[1],
                it.x + r[0] + r[2],
                it.y + r[1] + r[3],
            ],
        );
        for l in [&it.title, &it.ticket, &it.assigned] {
            b = union(b, label_bounds(l, it.x, it.y));
        }
        if let Some((l, _)) = it.priority {
            b = union(b, [it.x + l[0], it.y + l[1], it.x + l[2], it.y + l[3]]);
        }
    }
    let [l, t, r, btm] = b.unwrap_or([0.0; 4]);
    let view_box = [
        l - VIEW_PADDING,
        t - VIEW_PADDING,
        r - l + 2.0 * VIEW_PADDING,
        btm - t + 2.0 * VIEW_PADDING,
    ];
    Ok(KanbanLayout {
        sections,
        items,
        view_box,
    })
}

#[cfg(test)]
mod tests {
    use super::ticket_url;

    #[test]
    fn ticket_urls_replace_as_javascript_does() {
        let base = "https://t/#TICKET#?x";
        assert_eq!(ticket_url(base, "NA-1"), "https://t/NA-1?x");
        assert_eq!(ticket_url(base, "a$&b"), "https://t/a#TICKET#b?x");
        assert_eq!(ticket_url(base, "$$"), "https://t/$?x");
        assert_eq!(ticket_url(base, "$`|$'"), "https://t/https://t/|?x?x");
        assert_eq!(ticket_url(base, "$1$"), "https://t/$1$?x");
        assert_eq!(ticket_url("https://t/", "1"), "https://t/");
        assert_eq!(
            ticket_url("#TICKET##TICKET#", "1"),
            "1#TICKET#",
            "only the first is replaced"
        );
    }
}
