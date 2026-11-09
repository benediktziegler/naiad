// Ported from @mermaid-js/diagram-flowchart 13.0.0-alpha.1, `src/ascii/draw.ts` (`finish`,
// `wrapTitle`), which the ER plugin's `src/ascii/draw.ts` repeats.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The last step of a graph's text drawing: trim the empty margin and put the title on top.

use super::canvas::Canvas;
use super::draw::draw_text;
use super::measurer::cell_width;
use crate::preprocess::is_space;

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

/// Trims the empty margin and puts the title, centred, on the first lines.
pub fn finish(canvas: &Canvas, title: Option<&str>, max_width: Option<u32>) -> String {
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
        // Only a width budget wraps it: then to the budget, or to the drawing when wider.
        let wrapped = match max_width {
            None => vec![text.to_owned()],
            Some(m) => wrap_title(text, width.max(m as usize)),
        };
        let mut out = Canvas::new();
        for (i, line) in wrapped.iter().enumerate() {
            let x = (width as i64 - cell_width(line) as i64)
                .div_euclid(2)
                .max(0);
            draw_text(&mut out, x, i as i64, line);
        }
        let head: Vec<String> = out.to_string().split('\n').map(str::to_owned).collect();
        lines.splice(0..0, head);
    }
    lines.join("\n")
}
