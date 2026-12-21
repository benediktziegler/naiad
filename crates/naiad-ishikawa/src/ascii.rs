// Ported from @mermaid-js/diagram-ishikawa 13.0.0, `src/ascii.ts` and
// `src/ascii/outline.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The ishikawa outline as text: the effect in a box at the top, the causes below as a
//! `tree(1)`-style tree in source order, hanging from a tee on the box's bottom border under
//! the effect's first column. The front-matter title, when given, is centred on the first line.

use naiad_core::ascii::{
    AsciiOptions, BoxOptions, Canvas, CellMeasurer, CellRect, Charset, DOWN, Glyphs, LEFT, RIGHT,
    arm_of, cell_width, draw_box, draw_text, glyph_for,
};
use naiad_core::preprocess::is_space;
use naiad_core::text::{Font, LabelOptions, Style, layout_label_with};
use naiad_core::theme::Theme;

use crate::label_source::ishikawa_label_source;
use naiad_core::{Diagnostic, Range};

use crate::model::IshikawaModel;
use crate::render::{plain_label, plain_title};

/// The column the tree's trunk hangs from: the effect's first, after the border and a space.
const TRUNK: usize = 2;

/// `tree(1)`'s connectors: a branch to a cause, to the last one, and the trunk past a cause.
fn tree(glyphs: &Glyphs) -> [&'static str; 3] {
    match glyphs.name {
        Charset::Unicode => ["├── ", "└── ", "│   "],
        Charset::Ascii => ["|-- ", "`-- ", "|   "],
    }
}

/// A label as one line of plain text, and whether it had bold or italic text.
fn plain(text: &str, ascii: bool, theme: &Theme) -> (String, bool) {
    // The cell measurer ignores the font.
    let font = Font {
        family: String::new(),
        size: 1.0,
        weight: 400,
    };
    let source = ishikawa_label_source(text, theme);
    let label = layout_label_with(
        &source.text,
        &font,
        f64::INFINITY,
        &CellMeasurer,
        LabelOptions {
            inline: Some(theme.inline()),
            markup: source.markup,
            ..LabelOptions::default()
        },
    );
    let emphasised = label.lines.iter().any(|l| {
        l.iter()
            .any(|r| r.style.has(Style::BOLD) || r.style.has(Style::ITALIC))
    });
    // A list item's own marker: a bullet written in the text stays as written.
    let line = if ascii && label.left {
        plain_label(&label.lines, |l: String| {
            let lead = l.len() - l.trim_start_matches(is_space).len();
            match l[lead..].chars().next() {
                Some(c @ ('•' | '◦')) => {
                    let mut l = l;
                    l.replace_range(lead..lead + c.len_utf8(), "-");
                    l
                }
                _ => l,
            }
        })
    } else {
        plain_label(&label.lines, |l| l)
    };
    (line, emphasised)
}

/// `s` without trailing white space (JavaScript `trimEnd`).
fn trim_end(s: &str) -> &str {
    s.trim_end_matches(is_space)
}

/// Draws the outline as text, with the warnings: an empty body is its title alone.
pub fn ascii(
    model: &IshikawaModel,
    options: &AsciiOptions,
    theme: &Theme,
) -> (String, Vec<Diagnostic>) {
    let title = plain_title(model.title.as_deref());
    let Some(effect) = &model.effect else {
        return (title.unwrap_or_default(), Vec::new());
    };
    let glyphs = options.glyphs();
    let ascii = glyphs.name == Charset::Ascii;
    let mut dropped = false;
    let (head, e) = plain(&effect.text, ascii, theme);
    dropped |= e;
    let mut canvas = Canvas::new();
    let width = cell_width(&head) + 2 * TRUNK;
    draw_box(
        &mut canvas,
        glyphs,
        CellRect {
            x: 0,
            y: 0,
            width: width as i64,
            height: 3,
        },
        &BoxOptions::default(),
    );
    draw_text(&mut canvas, TRUNK as i64, 1, &head);
    if !model.roots.is_empty()
        && let Some(g) = glyph_for(arm_of(LEFT, 1) | arm_of(RIGHT, 1) | arm_of(DOWN, 1), glyphs)
    {
        canvas.set(TRUNK as i64, 2, g, 1);
    }
    let mut lines: Vec<String> = canvas.to_string().split('\n').map(str::to_owned).collect();
    let [tee, last_tee, bar] = tree(glyphs);
    // `prefixes[d]`: what comes before a depth-`d` cause's connector.
    let mut prefixes: Vec<String> = vec![String::new(), " ".repeat(TRUNK)];
    model.each_cause(&model.roots, |cause, depth, last| {
        let (text, e) = plain(&cause.text, ascii, theme);
        dropped |= e;
        let prefix = prefixes[depth].clone();
        let line = format!("{prefix}{}{text}", if last { last_tee } else { tee });
        lines.push(trim_end(&line).to_owned());
        let next = prefix + if last { "    " } else { bar };
        if prefixes.len() <= depth + 1 {
            prefixes.push(next);
        } else {
            prefixes[depth + 1] = next;
        }
    });
    if let Some(title) = &title {
        let across = lines.iter().map(|l| cell_width(l)).max().unwrap_or(0);
        let pad = across.saturating_sub(cell_width(title)) / 2;
        lines.insert(0, format!("{}{title}", " ".repeat(pad)));
    }
    let warnings = if dropped {
        vec![Diagnostic::warning(
            "ASCII_DROPPED",
            "Text output has no support for some inline label styles; dropped.",
            Range::default(),
        )]
    } else {
        Vec::new()
    };
    (lines.join("\n"), warnings)
}
