// Ported from @mermaid-js/shared 13.0.0-beta.5, `src/text/ellipsis.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! A laid-out line cut short with a trailing ellipsis (`…`).

use std::cmp::Ordering;

use super::{Font, Measurer, Run, Style};

/// The ellipsis.
pub const ELLIPSIS: &str = "…";

fn is_js_space(c: char) -> bool {
    crate::parser_kit::is_space(c as u32)
}

/// The longest head of `run` (whole code points, trimmed at the end) plus `…` that fits in
/// `room` after `rest`.
fn fit_run_with_ellipsis(
    run: Run,
    rest: f64,
    room: f64,
    font: &Font,
    measurer: &dyn Measurer,
) -> Run {
    let chars: Vec<char> = run.text.chars().collect();
    let text_of = |n: usize| {
        let head: String = chars[..n].iter().collect();
        format!("{}{ELLIPSIS}", head.trim_end_matches(is_js_space))
    };
    let width_of = |n: usize| measurer.width(&text_of(n), font, run.style);
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if rest + width_of(mid) <= room {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let text = text_of(lo);
    let width = width_of(lo);
    Run { text, width, ..run }
}

/// Cuts `runs` from the end until the remaining runs and a trailing ellipsis fit within
/// `room`, returning the truncated runs and their total width. When nothing fits, the line is
/// the ellipsis alone, or, with `allow_empty` and not even that fitting, empty.
pub fn truncate_line_with_ellipsis(
    runs: &[Run],
    room: f64,
    font: &Font,
    measurer: &dyn Measurer,
    allow_empty: bool,
) -> (Vec<Run>, f64) {
    let mut out = runs.to_vec();
    let mut width = out.iter().fold(0.0, |s, r| s + r.width);
    while let Some(last) = out.pop() {
        let rest = width - last.width;
        let dots = measurer.width(ELLIPSIS, font, last.style);
        if !last.is_box() && rest + dots <= room {
            let run = fit_run_with_ellipsis(last, rest, room, font, measurer);
            let w = run.width;
            out.push(run);
            return (out, rest + w);
        }
        width = rest;
    }
    let dots = measurer.width(ELLIPSIS, font, Style::NONE);
    // `!(dots <= room)`: a NaN room fits nothing.
    let fits = matches!(
        dots.partial_cmp(&room),
        Some(Ordering::Less | Ordering::Equal)
    );
    if allow_empty && !fits {
        return (Vec::new(), 0.0);
    }
    (vec![Run::text(ELLIPSIS, Style::NONE, dots)], dots)
}
