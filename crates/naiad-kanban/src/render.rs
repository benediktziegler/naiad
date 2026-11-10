// Draws what mermaid 12.3.0's `src/diagrams/kanban/kanbanRenderer.ts` draws (sections with
// `kanbanSection`, items with `shapes/kanbanItem.ts`), with the look of
// `src/diagrams/kanban/styles.ts`, in Mermaid 13's SVG style (`@mermaid-js/core`
// 13.0.0-alpha.2 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out kanban diagram. Mermaid 13 has no kanban
//! diagram yet, so this output is naiad's own: the geometry is Mermaid 12's, the look is
//! Mermaid 13's. Labels are SVG text rather than v12's HTML.

use naiad_core::Diagnostic;
use naiad_core::svg::{Root, SecurityLevel, SvgWriter, Value, check_url, open_root};
use naiad_core::theme::Theme;
use naiad_core::theme::color::{format_color, hsl_to_rgb, rgb_to_hsl, shift_hsl};

use crate::layout::{KanbanLayout, LabelDraw};

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// Writes a label: its lines centred in its box (relative to the enclosing group).
fn label(w: &mut SvgWriter, l: &LabelDraw, fill: &str) {
    if l.lines.lines.is_empty() {
        return;
    }
    w.label(
        &l.lines,
        l.x + l.width / 2.0,
        l.y + l.height / 2.0,
        &[("fill", s(fill))],
    );
}

/// Writes the kanban diagram as an SVG document. A ticket link that is not an `http`,
/// `https`, `mailto`, … or relative URL is left out, with a `URL_REFUSED` warning in
/// `warnings`.
pub fn render_kanban(
    layout: &KanbanLayout,
    theme: &Theme,
    id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let font = theme.font();
    let font_size = theme.length("fontSize");
    // `.section-{i-1}` takes `cScale{i}`, 10 points lighter (darker in dark themes); section
    // `k` (from 1) is `.section-k`, so `cScale{k+1}`.
    let scale = theme.palette("cScale");
    let rgba = theme.palette_rgba("cScale");
    let section_fill = |k: usize| -> String {
        let i = (k + 1) % scale.len().max(1);
        match rgba.get(i).copied().flatten() {
            Some(c) => {
                let dl = if theme.dark() { -10.0 } else { 10.0 };
                format_color(hsl_to_rgb(shift_hsl(rgb_to_hsl(c), 0.0, dl), c[3]))
            }
            None => scale
                .get(i)
                .cloned()
                .unwrap_or_else(|| "currentColor".to_owned()),
        }
    };
    let labels = theme.palette("cScaleLabel");
    let section_text = |k: usize| -> String {
        labels
            .get((k + 1) % labels.len().max(1))
            .cloned()
            .unwrap_or_else(|| theme.color("textColor"))
    };
    let item_fill = theme.color("background");
    let item_stroke = theme.color("nodeBorder");
    let text = theme.color("textColor");

    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-kanban",
            roledescription: "kanban",
            view_box: layout.view_box,
            // v12 reads `mindmap.useMaxWidth` (true by default), not the kanban key.
            use_max_width: true,
            id,
            title: "",
            desc: "",
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    w.open(
        "g",
        &[("class", s("sections")), ("font-size", s(&font_size))],
    );
    for sec in &layout.sections {
        let fill = section_fill(sec.number);
        w.open(
            "g",
            &[("class", s(format!("section section-{}", sec.number)))],
        );
        let [x, y, width, height] = sec.rect;
        w.leaf(
            "rect",
            &[
                ("x", n(x)),
                ("y", n(y)),
                ("width", n(width)),
                ("height", n(height)),
                ("rx", n(5.0)),
                ("ry", n(5.0)),
                ("fill", s(&fill)),
                ("stroke", s(&fill)),
            ],
        );
        label(&mut w, &sec.label, &section_text(sec.number));
        w.close();
    }
    w.close();
    w.open("g", &[("class", s("items")), ("font-size", s(&font_size))]);
    for it in &layout.items {
        w.open(
            "g",
            &[
                ("class", s("item")),
                (
                    "transform",
                    s(format!(
                        "translate({},{})",
                        naiad_core::svg::num(it.x),
                        naiad_core::svg::num(it.y)
                    )),
                ),
            ],
        );
        let [x, y, width, height] = it.rect;
        w.leaf(
            "rect",
            &[
                ("x", n(x)),
                ("y", n(y)),
                ("width", n(width)),
                ("height", n(height)),
                ("rx", n(5.0)),
                ("ry", n(5.0)),
                ("fill", s(&item_fill)),
                ("stroke", s(&item_stroke)),
                ("stroke-width", n(1.0)),
            ],
        );
        label(&mut w, &it.title, &text);
        let href = it
            .link
            .as_deref()
            .and_then(|l| check_url(l, SecurityLevel::Default, None, warnings));
        match &href {
            Some(href) => {
                w.open(
                    "a",
                    &[
                        ("class", s("kanban-ticket-link")),
                        ("href", s(href)),
                        ("target", s("_blank")),
                        ("text-decoration", s("underline")),
                    ],
                );
                label(&mut w, &it.ticket, &text);
                w.close();
            }
            None => label(&mut w, &it.ticket, &text),
        }
        label(&mut w, &it.assigned, &text);
        if let Some(([x1, y1, x2, y2], color)) = it.priority
            && let Some(color) = color
        {
            w.leaf(
                "line",
                &[
                    ("x1", n(x1)),
                    ("y1", n(y1)),
                    ("x2", n(x2)),
                    ("y2", n(y2)),
                    ("stroke", s(color)),
                    ("stroke-width", n(4.0)),
                ],
            );
        }
        w.close();
    }
    w.close();
    // The root.
    w.close();
    w.finish()
}
