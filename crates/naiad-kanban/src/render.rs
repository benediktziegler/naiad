// Ported from @mermaid-js/diagram-kanban 13.0.0-beta.5, `src/render/render.ts`,
// `src/render/paint.ts`, `src/render/priority.ts`, `src/render/links.ts`,
// `src/render/classes.ts` and `src/theme/columns.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws a laid-out kanban board, in v12's order: the columns (`g.sections`), then the cards
//! (`g.items`). Each column and card is one group with `data-id` and `data-ast`.

use naiad_core::icons::Glyph;
use naiad_core::svg::{Attr, Root, SvgWriter, Value, check_color, check_url, open_root, translate};
use naiad_core::text::{LabelBox, Style};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use crate::config::KanbanConfig;
use crate::layout::{IconLayout, KanbanLayout, Placed};
use crate::model::{Item, KanbanModel, PriorityKind, is_known_priority};

/// A card priority none of the five v12 knows: one warning per render.
pub const KANBAN_PRIORITY: &str = "KANBAN_PRIORITY";

/// The `cScale` slots a column colour cycles through.
const PALETTE_LIMIT: usize = 12;

/// The `cScale` slot of column `k` (from 1): `(k + 1) mod 12`.
fn column_slot(k: usize) -> usize {
    (k + 1) % PALETTE_LIMIT
}

/// v12 `colorFromPriority`: renderer constants.
fn priority_color(p: &str) -> String {
    let c = match p {
        "Very High" => "red",
        "High" => "orange",
        "Low" => "blue",
        _ => "lightblue",
    };
    check_color(c).unwrap_or_else(|| c.to_owned())
}

/// An author's `:::` classes as class names, each after a space: characters outside `[\w-]`
/// dropped, and a word left empty skipped.
pub fn user_classes(names: &[String]) -> String {
    let mut out = String::new();
    for n in names {
        let c: String = n
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if !c.is_empty() {
            out.push(' ');
            out.push_str(&c);
        }
    }
    out
}

/// The link of a card's ticket: `ticketBaseUrl` with its first `#TICKET#` replaced by the
/// ticket, passed through the URL check (which warns when it refuses it).
pub fn ticket_url(
    ticket: Option<&str>,
    config: &KanbanConfig,
    theme: &Theme,
    warnings: &mut Vec<Diagnostic>,
) -> Option<String> {
    // The ticket's drawn tags are left out, so `<b>T-1</b>` links to `…T-1`.
    let text = ticket.map(strip_drawn_tags);
    let text = text.as_deref().filter(|t| !t.is_empty())?;
    let base = config.ticket_base_url()?;
    let url = base.replacen("#TICKET#", text, 1);
    check_url(&url, theme.security_level(), theme.link_schemes(), warnings)
}

/// The tags a plain label draws as formatting, and `<br>`, written as core's label layout reads
/// a tag: any case, attributes allowed.
const DRAWN_TAGS: [&str; 11] = [
    "b", "strong", "i", "em", "u", "ins", "s", "strike", "del", "sub", "sup",
];

/// `text` without the tags a label draws as formatting (and `<br>`), as written.
fn strip_drawn_tags(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(end) = drawn_tag_end(text, i)
        {
            i = end;
            continue;
        }
        let c = text[i..].chars().next().unwrap_or('<');
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// Where a drawn tag starting at `from` ends (`</?name(\s[^<>]*)?/?>`), if one does.
fn drawn_tag_end(text: &str, from: usize) -> Option<usize> {
    let rest = &text[from + 1..];
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let name_end = rest
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(rest.len());
    let name = rest[..name_end].to_ascii_lowercase();
    if name != "br" && !DRAWN_TAGS.contains(&name.as_str()) {
        return None;
    }
    let after = &rest[name_end..];
    // `(?:\s[^<>]*)?\/?>`
    let close = if after.starts_with('>') {
        Some(0)
    } else if after.starts_with("/>") {
        Some(1)
    } else if after.starts_with(|c: char| c.is_whitespace()) {
        after
            .find(['<', '>'])
            .filter(|&at| after.as_bytes()[at] == b'>')
    } else {
        None
    }?;
    Some(text.len() - after.len() + close + 1)
}

/// One `KANBAN_PRIORITY` naming each card priority that is none of the five, once, in board
/// order.
pub fn priority_warning<'a>(cards: impl Iterator<Item = &'a Item>) -> Option<Diagnostic> {
    let mut values: Vec<&str> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for card in cards {
        let Some(p) = card.priority.as_deref() else {
            continue;
        };
        if card.priority_kind != Some(PriorityKind::Other) && is_known_priority(p) {
            continue;
        }
        // The set only answers membership; the order is the board's, kept in `values`.
        if seen.insert(p) {
            values.push(p);
        }
    }
    if values.is_empty() {
        return None;
    }
    let names = values
        .iter()
        .map(|v| {
            let units: Vec<u16> = v.encode_utf16().take(60).collect();
            naiad_core::jsnum::json_string(&String::from_utf16_lossy(&units))
        })
        .collect::<Vec<_>>()
        .join(", ");
    Some(Diagnostic::warning(
        KANBAN_PRIORITY,
        format!(
            "Kanban priority {names} is not drawn: use Very High, High, Medium, Low or Very Low (case-sensitive)."
        ),
        Range::default(),
    ))
}

fn num(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn st(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

/// The colours, read in upstream's order (columns as drawn, the text, the card).
struct Paints {
    columns: Vec<(usize, String)>,
    strokes: Vec<(usize, String)>,
    labels: Vec<(usize, String)>,
    low: Option<String>,
    text: String,
    card: Option<(String, String)>,
}

impl Paints {
    fn new(theme: &Theme, layout: &KanbanLayout) -> Self {
        let outlined = theme.value("kanbanColumnOutlined") == "true";
        let mut columns: Vec<(usize, String)> = Vec::new();
        let mut strokes: Vec<(usize, String)> = Vec::new();
        let mut labels: Vec<(usize, String)> = Vec::new();
        for c in &layout.columns {
            let n = column_slot(c.ordinal);
            if !columns.iter().any(|(m, _)| *m == n) {
                let fill = theme.color(&format!("kanbanColumn{n}"));
                let stroke = if outlined {
                    theme.color(&format!("kanbanColumnStroke{n}"))
                } else {
                    fill.clone()
                };
                columns.push((n, fill));
                strokes.push((n, stroke));
            }
            if (c.title.is_some() || c.icon.is_some()) && !labels.iter().any(|(m, _)| *m == n) {
                labels.push((n, theme.color(&format!("kanbanColumnLabel{n}"))));
            }
        }
        let low = (layout
            .cards
            .iter()
            .any(|c| c.bar.as_ref().is_some_and(|b| b.priority == "Low"))
            && theme.value("kanbanLowPriorityColor") != "currentColor")
            .then(|| theme.color("kanbanLowPriorityColor"));
        let text = theme.color("textColor");
        let card = (!layout.cards.is_empty())
            .then(|| (theme.color("background"), theme.color("nodeBorder")));
        Self {
            columns,
            strokes,
            labels,
            low,
            text,
            card,
        }
    }

    fn column(&self, ordinal: usize) -> &str {
        lookup(&self.columns, column_slot(ordinal))
    }

    fn column_stroke(&self, ordinal: usize) -> &str {
        lookup(&self.strokes, column_slot(ordinal))
    }

    fn column_label(&self, ordinal: usize) -> &str {
        lookup(&self.labels, column_slot(ordinal))
    }

    /// A bar's colour: the theme's `kanbanLowPriorityColor` for `Low` where the theme sets one.
    fn priority(&self, priority: &str) -> String {
        match &self.low {
            Some(low) if priority == "Low" => low.clone(),
            _ => priority_color(priority),
        }
    }
}

/// The colour kept for slot `n`, or nothing.
fn lookup(colors: &[(usize, String)], n: usize) -> &str {
    colors
        .iter()
        .find(|(m, _)| *m == n)
        .map_or("", |(_, c)| c.as_str())
}

fn centre(p: &Placed) -> (f64, f64) {
    (
        p.rect.x + p.rect.width / 2.0,
        p.rect.y + p.rect.height / 2.0,
    )
}

/// A label in its group; card labels are left-aligned in their box.
fn draw_label(w: &mut SvgWriter, label: &Placed, class: &str, fill: &str, left: bool) {
    w.open("g", &[("class", st(class)), ("fill", st(fill))]);
    let (cx, cy) = centre(label);
    if left && !label.text.left {
        let text = LabelBox {
            left: true,
            ..label.text.clone()
        };
        w.label(&text, cx, cy, &[]);
    } else {
        w.label(&label.text, cx, cy, &[]);
    }
    w.close();
}

/// A run drawn as bare text: no bold, italic, underline or code.
fn plain(style: Style) -> bool {
    !(style.has(Style::BOLD)
        || style.has(Style::ITALIC)
        || style.has(Style::UNDERLINE)
        || style.has(Style::MONO))
}

/// A card's assignee: right-aligned at the card's right inset. Plain text is one
/// `<text text-anchor="end">`; any other label is left-aligned in its box.
fn draw_assignee(w: &mut SvgWriter, label: &Placed, fill: &str) {
    let t = &label.text;
    if t.left || !t.lines.iter().all(|l| l.iter().all(|r| plain(r.style))) {
        draw_label(w, label, "label", fill, true);
        return;
    }
    let x = label.rect.x + label.rect.width;
    let y = |i: usize| label.rect.y + i as f64 * t.line_height + t.baseline;
    let line = |i: usize| {
        let s: String = t.lines[i].iter().map(|r| r.text.as_str()).collect();
        if s.is_empty() { " ".to_owned() } else { s }
    };
    w.open("g", &[("class", st("label")), ("fill", st(fill))]);
    if t.lines.len() == 1 {
        w.open(
            "text",
            &[("x", num(x)), ("y", num(y(0))), ("text-anchor", st("end"))],
        );
        w.text(&line(0));
    } else {
        w.open(
            "text",
            &[("text-anchor", st("end")), ("xml:space", st("preserve"))],
        );
        for i in 0..t.lines.len() {
            w.open("tspan", &[("x", num(x)), ("y", num(y(i)))]);
            w.text(&line(i));
            w.close();
        }
    }
    w.close();
    w.close();
}

/// Writes the whole `<svg>` document for a laid-out board; adds the render's warnings.
pub fn render_kanban(
    model: &KanbanModel,
    layout: &KanbanLayout,
    theme: &Theme,
    config: &KanbanConfig,
    id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    // Every theme variable is read before the root, so its style declares them.
    let paint = Paints::new(theme, layout);
    // The icons no extension warned about: the render's one `ICON_NOT_RENDERED`.
    let mut unwarned_icons: Vec<String> = Vec::new();
    let font_family = theme.font();
    let font_size = theme.length("fontSize");
    let b = layout.bounds;
    let width = b.width.ceil().max(1.0);
    let height = b.height.ceil().max(1.0);
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-kanban",
            roledescription: "kanban",
            view_box: [b.x, b.y, width, height],
            use_max_width: config.use_max_width(),
            id,
            title: "",
            desc: "",
            theme,
            font_family: &font_family,
            font_size: Some(&font_size),
        },
    );
    if !layout.columns.is_empty() {
        w.open("g", &[("class", st("sections"))]);
        for c in &layout.columns {
            let item = &model.items[c.item];
            let class = format!(
                "cluster section-{}{}",
                c.ordinal,
                user_classes(&item.classes)
            );
            w.open(
                "g",
                &[
                    ("class", Some(Value::Str(class))),
                    ("data-id", st(&item.ast)),
                    ("data-ast", st(&item.ast)),
                ],
            );
            let fill = paint.column(c.ordinal);
            w.outline(
                "group",
                "rect",
                &[
                    ("x", num(c.rect.x)),
                    ("y", num(c.rect.y)),
                    ("width", num(c.rect.width)),
                    ("height", num(c.rect.height)),
                    ("rx", num(layout.radius)),
                    ("ry", num(layout.radius)),
                    ("fill", st(fill)),
                    ("stroke", st(paint.column_stroke(c.ordinal))),
                    ("stroke-width", num(layout.column_stroke)),
                ],
            );
            let ink = paint.column_label(c.ordinal);
            if let Some(icon) = &c.icon
                && draw_icon(&mut w, theme, icon, ink)
            {
                unwarned_icons.push(icon.reference.clone());
            }
            if let Some(t) = &c.title {
                draw_label(&mut w, t, "cluster-label", ink, false);
            }
            w.close();
        }
        w.close();
    }
    if let Some((fill, stroke)) = &paint.card {
        w.open("g", &[("class", st("items"))]);
        for card in &layout.cards {
            let item = &model.items[card.item];
            let class = format!("node{}", user_classes(&item.classes));
            w.open(
                "g",
                &[
                    ("class", Some(Value::Str(class))),
                    ("data-id", st(&item.ast)),
                    ("data-ast", st(&item.ast)),
                ],
            );
            let r = card.rect;
            let attrs: Vec<Attr> = vec![
                ("class", st("basic label-container")),
                ("x", num(r.x)),
                ("y", num(r.y)),
                ("width", num(r.width)),
                ("height", num(r.height)),
                ("rx", num(layout.radius)),
                ("ry", num(layout.radius)),
                ("fill", st(fill)),
                ("stroke", st(stroke)),
                ("stroke-width", num(layout.stroke)),
            ];
            w.outline("node", "rect", &attrs);
            if let Some(bar) = &card.bar {
                w.leaf(
                    "line",
                    &[
                        ("class", st("kanban-priority")),
                        ("x1", num(bar.x)),
                        ("y1", num(bar.y1)),
                        ("x2", num(bar.x)),
                        ("y2", num(bar.y2)),
                        ("stroke", Some(Value::Str(paint.priority(&bar.priority)))),
                        ("stroke-width", num(bar.width)),
                    ],
                );
            }
            if let Some(icon) = &card.icon
                && draw_icon(&mut w, theme, icon, &paint.text)
            {
                unwarned_icons.push(icon.reference.clone());
            }
            if let Some(t) = &card.title {
                draw_label(&mut w, t, "label", &paint.text, true);
            }
            if let Some(t) = &card.ticket {
                match ticket_url(item.ticket.as_deref(), config, theme, warnings) {
                    Some(href) => {
                        w.open(
                            "a",
                            &[
                                ("class", st("kanban-ticket-link")),
                                ("href", Some(Value::Str(href))),
                                ("target", st("_blank")),
                                ("text-decoration", st("underline")),
                            ],
                        );
                        draw_label(&mut w, t, "label", &paint.text, true);
                        w.close();
                    }
                    None => draw_label(&mut w, t, "label", &paint.text, true),
                }
            }
            if let Some(a) = &card.assignee {
                draw_assignee(&mut w, a, &paint.text);
            }
            w.close();
        }
        w.close();
    }
    w.close();
    let cards = layout.cards.iter().map(|c| &model.items[c.item]);
    if let Some(warning) = priority_warning(cards) {
        warnings.push(warning);
    }
    if !unwarned_icons.is_empty() {
        warnings.push(icons_not_rendered(
            &unwarned_icons,
            theme.inline().icons().is_some(),
        ));
    }
    w.finish()
}

/// How many references the missing-icon warning lists, and how long each may be.
const LISTED: usize = 8;
const LONGEST: usize = 60;

/// Draws `icon` at its layout slot: the resolved glyph, nothing (while a pack loads), or v12's
/// unknown-icon `?` square. True when the square was drawn and no extension warned about it.
fn draw_icon(w: &mut SvgWriter, theme: &Theme, icon: &IconLayout, paint: &str) -> bool {
    let glyph = crate::icons::kanban_icon_name(&icon.reference).map_or(Glyph::None, |name| {
        theme.icon(&name, icon.rect.width, None, Some(paint))
    });
    w.open(
        "g",
        &[
            ("class", st("kanban-icon")),
            (
                "transform",
                Some(Value::Str(translate(icon.rect.x, icon.rect.y))),
            ),
        ],
    );
    match &glyph {
        Glyph::Drawn(g) => w.fragment(g),
        _ => unknown_icon(w, icon.rect.width),
    }
    w.close();
    matches!(glyph, Glyph::None)
}

/// The side of the square v12's unknown icon is drawn in.
const UNKNOWN_ICON_SIZE: f64 = 80.0;

/// v12's unknown-icon glyph: a `#087ebf` square with a white `?`, the same in every theme,
/// scaled from its 80 px square to `size`.
fn unknown_icon(w: &mut SvgWriter, size: f64) {
    let k = size / UNKNOWN_ICON_SIZE;
    w.open(
        "g",
        &[("transform", Some(Value::Str(naiad_core::svg::scale(k, k))))],
    );
    w.leaf(
        "rect",
        &[
            ("width", num(UNKNOWN_ICON_SIZE)),
            ("height", num(UNKNOWN_ICON_SIZE)),
            ("fill", st("#087ebf")),
            ("stroke-width", num(0.0)),
        ],
    );
    w.open(
        "text",
        &[
            ("x", num(21.16)),
            ("y", num(64.67)),
            ("fill", st("#fff")),
            ("font-family", st("ArialMT, Arial")),
            ("font-size", st("67.75px")),
        ],
    );
    w.text("?");
    w.close();
    w.close();
}

/// The render's one `ICON_NOT_RENDERED`, for the references no extension warned about
/// (`extension`: whether the render has one).
fn icons_not_rendered(references: &[String], extension: bool) -> Diagnostic {
    let mut names: Vec<String> = Vec::new();
    for r in references {
        if !names.contains(r) {
            names.push(r.clone());
        }
    }
    let quoted: Vec<String> = names
        .iter()
        .take(LISTED)
        .map(|n| naiad_core::jsnum::json_string_prefix(n, LONGEST))
        .collect();
    let more = if names.len() > LISTED {
        format!(" and {} more", names.len() - LISTED)
    } else {
        String::new()
    };
    Diagnostic::warning(
        "ICON_NOT_RENDERED",
        if extension {
            format!(
                "Icons not rendered: {}{more}. Kanban icons no icons extension draws, or not written as pack:name or \"<pack> <pack>-<name>\", are drawn as a \"?\" square.",
                quoted.join(", ")
            )
        } else {
            format!(
                "Icons are not rendered without an icons extension: {}{more}. Kanban icons are drawn as a \"?\" square.",
                quoted.join(", ")
            )
        },
        Range::default(),
    )
}
