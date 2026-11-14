// Ported from @mermaid-js/diagram-kanban 13.0.0-alpha.1, `src/render/render.ts`,
// `src/render/paint.ts`, `src/render/priority.ts`, `src/render/links.ts`,
// `src/render/classes.ts` and `src/theme/columns.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws a laid-out kanban board, in v12's order: the columns (`g.sections`), then the cards
//! (`g.items`). Each column and card is one group with `data-id` and `data-ast`.

use naiad_core::svg::{Attr, Root, SvgWriter, Value, check_color, check_url, open_root};
use naiad_core::text::{LabelBox, Style};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use crate::config::KanbanConfig;
use crate::layout::{KanbanLayout, Placed};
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
    let ticket = ticket.filter(|t| !t.is_empty())?;
    let base = config.ticket_base_url()?;
    let url = base.replacen("#TICKET#", ticket, 1);
    check_url(&url, theme.security_level(), theme.link_schemes(), warnings)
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
    text: String,
    card: Option<(String, String)>,
}

impl Paints {
    fn new(theme: &Theme, layout: &KanbanLayout) -> Self {
        let mut columns: Vec<(usize, String)> = Vec::new();
        for c in &layout.columns {
            let n = column_slot(c.ordinal);
            if !columns.iter().any(|(m, _)| *m == n) {
                columns.push((n, theme.color(&format!("kanbanColumn{n}"))));
            }
        }
        let text = theme.color("textColor");
        let card = (!layout.cards.is_empty())
            .then(|| (theme.color("background"), theme.color("nodeBorder")));
        Self {
            columns,
            text,
            card,
        }
    }

    fn column(&self, ordinal: usize) -> &str {
        let n = column_slot(ordinal);
        self.columns
            .iter()
            .find(|(m, _)| *m == n)
            .map_or("", |(_, c)| c.as_str())
    }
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
                    ("stroke", st(fill)),
                    ("stroke-width", num(layout.stroke)),
                ],
            );
            if let Some(t) = &c.title {
                draw_label(&mut w, t, "cluster-label", &paint.text, false);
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
                        ("stroke", Some(Value::Str(priority_color(&bar.priority)))),
                        ("stroke-width", num(bar.width)),
                    ],
                );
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
    w.finish()
}
