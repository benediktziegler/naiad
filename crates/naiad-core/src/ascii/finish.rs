// Ported from @mermaid-js/shared 13.0.0-beta.5, `src/ascii/diagram.ts` (`finish`, `wrapTitle`,
// `titleLines`, `centredTitleLines`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The last step of a graph's text drawing: trim the empty margin and put the title on top.

use super::canvas::Canvas;
use super::draw::draw_text;
use super::measurer::CellMeasurer;
use super::measurer::cell_width;
use crate::preprocess::is_space;
use crate::text::{Font, LabelOptions, label_source, layout_label_with};
use crate::theme::Theme;

/// Greedy word wrap to `width` cells; a word longer than that keeps a line of its own.
fn wrap_title(text: &str, width: usize) -> Vec<String> {
    if cell_width(text) <= width {
        return vec![text.to_owned()];
    }
    let mut lines = Vec::new();
    let mut line = String::new();
    // `text.split(/\s+/)` on trimmed text: runs of white space separate words.
    for word in text.split(is_space).filter(|w| !w.is_empty()) {
        let next = if line.is_empty() {
            word.to_owned()
        } else {
            format!("{line} {word}")
        };
        if !line.is_empty() && cell_width(&next) > width {
            lines.push(std::mem::replace(&mut line, word.to_owned()));
        } else {
            line = next;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// The front-matter title's lines as the drawing shows them: read by the label rule (#1368,
/// #1406) with the render's config, so a markdown string's markers (every title's, under
/// `markdownAlwaysOn`) and the tags are gone and a written `\n` breaks the line. Without a
/// theme the title is read in the default mode and warns nowhere.
fn title_lines(title: &str, theme: Option<&Theme>) -> Vec<String> {
    let source = match theme {
        Some(theme) => theme.read_label(title, false),
        None => label_source(title, false, false),
    };
    let font = Font {
        family: "monospace".to_owned(),
        size: 1.0,
        weight: 400,
    };
    let label = layout_label_with(
        &source.text,
        &font,
        f64::INFINITY,
        &CellMeasurer,
        LabelOptions {
            markup: source.markup,
            ..LabelOptions::default()
        },
    );
    label
        .lines
        .iter()
        .map(|line| line.iter().map(|r| r.text.as_str()).collect::<String>())
        .filter(|l| !l.is_empty())
        .collect()
}

/// Title lines wrapped to `max(width, max_width)` when `max_width` is given, each centred over
/// `width` cells on its own line.
fn centred_title_lines(raw: &[String], width: usize, max_width: Option<u32>) -> Vec<String> {
    let wrapped: Vec<String> = raw
        .iter()
        .flat_map(|line| match max_width {
            None => vec![line.clone()],
            Some(m) => wrap_title(line, width.max(m as usize)),
        })
        .collect();
    let mut out = Canvas::new();
    for (i, line) in wrapped.iter().enumerate() {
        let x = (width as i64 - cell_width(line) as i64)
            .div_euclid(2)
            .max(0);
        draw_text(&mut out, x, i as i64, line);
    }
    out.to_string().split('\n').map(str::to_owned).collect()
}

/// Trims the empty margin and puts the title, centred, on the first lines. `theme` gives the
/// label rule its config and the title's `MARKDOWN_NOT_READ` warning its way out (through its
/// inline spans, which the caller takes); without it the title is read in the default mode.
pub fn finish(
    canvas: &Canvas,
    title: Option<&str>,
    max_width: Option<u32>,
    theme: Option<&Theme>,
) -> String {
    let text = canvas.to_string();
    let mut lines: Vec<&str> = text.split('\n').collect();
    while lines.first().is_some_and(|l| l.is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    // The leading white space is all in the Basic Multilingual Plane: chars are UTF-16 units.
    // A line of white space alone has no `\S` (-1), which keeps the margin.
    let margin = lines
        .iter()
        .filter(|l| !l.is_empty())
        .map(|l| l.chars().position(|c| !is_space(c)))
        .try_fold(usize::MAX, |m, p| p.map(|p| m.min(p)));
    let mut lines: Vec<String> = match margin {
        Some(m) if m > 0 && m != usize::MAX => {
            lines.iter().map(|l| l.chars().skip(m).collect()).collect()
        }
        _ => lines.iter().map(|l| (*l).to_owned()).collect(),
    };
    let text = title.map(crate::preprocess::js_trim).unwrap_or("");
    if !text.is_empty() {
        let width = lines.iter().map(|l| cell_width(l)).max().unwrap_or(0);
        let head = centred_title_lines(&title_lines(text, theme), width, max_width);
        lines.splice(0..0, head);
    }
    lines.join("\n")
}
