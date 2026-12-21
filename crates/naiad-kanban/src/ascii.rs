// Ported from @mermaid-js/diagram-kanban 13.0.0, `src/ascii.ts`, `src/ascii/draw.ts`
// and `src/ascii/warnings.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws a kanban layout computed in cells onto the text grid: each column a box with its
//! title on the top border (`┌─ Todo ─┐`), its cards boxes inside, and every label last so no
//! border cuts through text. A card's priority is its left edge: heavy for Very High and High,
//! dashed for Low and Very Low, and in the `ascii` charset a bracketed tag on the card's top
//! border (`+-[!!]---+`).

use naiad_core::ascii::{
    AsciiOptions, BoxOptions, Canvas, CellRect, Charset, DOWN, Glyphs, MAX_CELLS, RIGHT, UP,
    arm_of, draw_box, draw_text, glyph_for,
};
use naiad_core::preprocess::is_space;
use naiad_core::text::Style;
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use crate::config::KanbanConfig;
use crate::layout::{KanbanLayout, Placed, Rect};
use crate::model::KanbanModel;
use crate::render::{priority_warning, ticket_url, user_classes};

/// The drawing would have more cells than naiad draws (a naiad-only limit).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooLarge;

/// The tag a priority puts on a card's top border in the `ascii` charset.
fn priority_tag(p: &str) -> &'static str {
    match p {
        "Very High" => "!!",
        "High" => "!",
        "Low" => "-",
        _ => "--",
    }
}

fn heavy(p: &str) -> bool {
    p == "Very High" || p == "High"
}

/// Layout units to a text cell, counted from the bounds' corner.
fn at(v: f64, origin: f64) -> i64 {
    (v - origin + 1e-9).floor() as i64
}

fn cell_rect(r: &Rect, layout: &KanbanLayout) -> CellRect {
    let (ox, oy) = (layout.bounds.x, layout.bounds.y);
    let x = at(r.x, ox);
    let y = at(r.y, oy);
    CellRect {
        x,
        y,
        width: at(r.x + r.width, ox) - x,
        height: at(r.y + r.height, oy) - y,
    }
}

/// How a label's lines line up.
#[derive(Clone, Copy)]
enum Align {
    Left,
    Right,
    Centre(i64),
}

/// Writes a label's lines from its box's top-left cell. A list (bullets) stays a
/// left-aligned block at its indents whatever `align` is.
fn write_label(canvas: &mut Canvas, label: &Placed, x: i64, y: i64, ascii: bool, align: Align) {
    let text = &label.text;
    for (i, runs) in text.lines.iter().enumerate() {
        let mut line: String = runs.iter().map(|r| r.text.as_str()).collect();
        // Only a list item's own marker: a bullet written in the text stays as written.
        if ascii && text.left {
            let lead = line.len() - line.trim_start_matches(is_space).len();
            if let Some(c) = line[lead..].chars().next()
                && (c == '•' || c == '◦')
            {
                line.replace_range(lead..lead + c.len_utf8(), "-");
            }
        }
        let width = text.widths.get(i).copied().unwrap_or(0.0);
        let mut line_x = x + text.indents.get(i).copied().unwrap_or(0.0) as i64;
        match align {
            Align::Right if !text.left => line_x = x + (text.width - width) as i64,
            Align::Centre(c) if !text.left => {
                line_x = x + ((c as f64 - width) / 2.0).floor() as i64;
            }
            _ => {}
        }
        draw_text(canvas, line_x, y + i as i64, &line);
    }
}

/// A card's left edge in its priority's stroke, corners included, and its `ascii` tag.
fn priority_edge(canvas: &mut Canvas, glyphs: &Glyphs, r: CellRect, priority: &str) {
    let heavy = heavy(priority);
    let bottom = r.y + r.height - 1;
    let side = if heavy {
        glyphs.thick.v
    } else {
        glyphs.dotted.v
    };
    for j in r.y + 1..bottom {
        canvas.set(r.x, j, side, 1);
    }
    if heavy && glyphs.name == Charset::Unicode {
        if let Some(g) = glyph_for(arm_of(DOWN, 2) | arm_of(RIGHT, 1), glyphs) {
            canvas.set(r.x, r.y, g, 1);
        }
        if let Some(g) = glyph_for(arm_of(UP, 2) | arm_of(RIGHT, 1), glyphs) {
            canvas.set(r.x, bottom, g, 1);
        }
    }
    if glyphs.name != Charset::Ascii {
        return;
    }
    let tag = format!("[{}]", priority_tag(priority));
    let len = tag.len() as i64;
    let room = r.width - 2;
    if room >= len + 2 {
        draw_text(canvas, r.x + 2, r.y, &tag);
    } else if room >= len {
        draw_text(canvas, r.x + 1, r.y, &tag);
    }
}

/// Draws a cell layout: `\n` line ends, no trailing spaces, the empty margin trimmed.
fn draw_kanban(layout: &KanbanLayout, glyphs: &Glyphs) -> String {
    let mut canvas = Canvas::new();
    let (ox, oy) = (layout.bounds.x, layout.bounds.y);
    let ascii = glyphs.name == Charset::Ascii;
    for c in &layout.columns {
        draw_box(
            &mut canvas,
            glyphs,
            cell_rect(&c.rect, layout),
            &BoxOptions::default(),
        );
    }
    for card in &layout.cards {
        let r = cell_rect(&card.rect, layout);
        draw_box(&mut canvas, glyphs, r, &BoxOptions::default());
        if let Some(bar) = &card.bar {
            priority_edge(&mut canvas, glyphs, r, &bar.priority);
        }
    }
    for c in &layout.columns {
        let Some(title) = &c.title else {
            continue;
        };
        let r = cell_rect(&c.rect, layout);
        let y = at(title.rect.y, oy);
        let first = title.text.widths.first().copied().unwrap_or(0.0);
        let x = if title.text.left {
            at(title.rect.x, ox)
        } else {
            r.x + ((r.width as f64 - first) / 2.0).floor() as i64
        };
        // A space either side of the first line, where it sits on the border.
        if y == r.y {
            canvas.set(x - 1, y, " ", 1);
            canvas.set(x + first as i64, y, " ", 1);
        }
        if title.text.left {
            write_label(&mut canvas, title, x, y, ascii, Align::Left);
        } else {
            write_label(&mut canvas, title, r.x, y, ascii, Align::Centre(r.width));
        }
    }
    for card in &layout.cards {
        for (label, align) in [
            (&card.title, Align::Left),
            (&card.ticket, Align::Left),
            (&card.assignee, Align::Right),
        ] {
            if let Some(l) = label {
                let (x, y) = (at(l.rect.x, ox), at(l.rect.y, oy));
                write_label(&mut canvas, l, x, y, ascii, align);
            }
        }
    }
    trimmed(&canvas)
}

/// The canvas as text without its empty margin.
fn trimmed(canvas: &Canvas) -> String {
    let text = canvas.to_string();
    let mut lines: Vec<&str> = text.split('\n').collect();
    while lines.first() == Some(&"") {
        lines.remove(0);
    }
    while lines.last() == Some(&"") {
        lines.pop();
    }
    let margin = lines
        .iter()
        .filter(|l| !l.is_empty())
        .filter_map(|l| l.chars().position(|c| !is_space(c)))
        .min();
    match margin {
        Some(m) if m > 0 => lines
            .iter()
            .map(|l| l.chars().skip(m).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => lines.join("\n"),
    }
}

/// Whether `label` has bold or italic text.
fn emphasised(label: Option<&Placed>) -> bool {
    label.is_some_and(|l| {
        l.text.lines.iter().any(|line| {
            line.iter()
                .any(|r| r.style.has(Style::BOLD) || r.style.has(Style::ITALIC))
        })
    })
}

/// The warnings for one drawing: the items the SVG gives a class, those whose text is bold
/// or italic, and the cards whose ticket the SVG links.
fn ascii_warnings(
    model: &KanbanModel,
    layout: &KanbanLayout,
    config: &KanbanConfig,
    theme: &Theme,
) -> Vec<Diagnostic> {
    let (mut style, mut emphasis, mut link, mut icon) = (false, false, false, false);
    let mut columns = vec![None; model.items.len()];
    for c in &layout.columns {
        columns[c.item] = Some(c);
    }
    let mut cards = vec![None; model.items.len()];
    for c in &layout.cards {
        cards[c.item] = Some(c);
    }
    for column in &model.columns {
        for k in std::iter::once(column.item).chain(column.cards.iter().copied()) {
            let Some(item) = model.items.get(k) else {
                continue;
            };
            let (labels, ticket): (Vec<Option<&Placed>>, bool) = match (columns[k], cards[k]) {
                (Some(c), _) => (vec![c.title.as_ref()], false),
                (None, Some(c)) => (
                    vec![c.title.as_ref(), c.ticket.as_ref(), c.assignee.as_ref()],
                    c.ticket.is_some(),
                ),
                (None, None) => continue,
            };
            if !user_classes(&item.classes).is_empty() {
                style = true;
            }
            if labels.into_iter().any(emphasised) {
                emphasis = true;
            }
            // The check's own `URL_REFUSED` is the SVG's to give.
            if ticket
                && ticket_url(item.ticket.as_deref(), config, theme, &mut Vec::new()).is_some()
            {
                link = true;
            }
            if item.icon.as_deref().is_some_and(|i| !i.trim().is_empty()) {
                icon = true;
            }
        }
    }
    [
        (style, "classes (:::)"),
        (emphasis, "support for some inline label styles"),
        (link, "ticket links (kanban.ticketBaseUrl)"),
        (icon, "icons (::icon() and @{ icon })"),
    ]
    .into_iter()
    .filter(|(found, _)| *found)
    .map(|(_, what)| {
        Diagnostic::warning(
            "ASCII_DROPPED",
            format!("Text output has no {what}; dropped."),
            Range::default(),
        )
    })
    .collect()
}

/// Draws a board laid out in cells as text, with the warnings for what it does not draw.
///
/// # Errors
///
/// [`TooLarge`] when the drawing would have more than [`MAX_CELLS`] cells (a naiad-only
/// limit, as for the other text outputs).
pub fn ascii(
    model: &KanbanModel,
    layout: &KanbanLayout,
    config: &KanbanConfig,
    theme: &Theme,
    options: &AsciiOptions,
) -> Result<(String, Vec<Diagnostic>), TooLarge> {
    let cells = layout.bounds.width * layout.bounds.height;
    if cells.is_nan() || cells > MAX_CELLS {
        return Err(TooLarge);
    }
    let mut warnings = Vec::new();
    let cards = layout.cards.iter().map(|c| &model.items[c.item]);
    warnings.extend(priority_warning(cards));
    warnings.extend(ascii_warnings(model, layout, config, theme));
    Ok((draw_kanban(layout, options.glyphs()), warnings))
}
