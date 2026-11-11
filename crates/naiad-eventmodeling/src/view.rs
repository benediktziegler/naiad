// Ported from @mermaid-js/diagram-eventmodeling 13.0.0-alpha.1, `src/parser/view.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The text v12's event modeling lexer read: core's source view over the body, except that the
//! `%%` comment lines stay. v12's event modeling DB set `preserveCommentsWhenParsing`, so its
//! lexer saw them (as hidden EM_SINGLE_LINE_COMMENT tokens).
//!
//! Core's view always removes them, so this takes the view of a copy of the source in which
//! every `%` of each comment span is replaced (a same-length edit, which no other rewrite
//! reads), and reads its text back from the source through its runs. Rounds repeat until the
//! view has no comment span; each removes at least one `%`.

use naiad_core::parser_kit::{HoleKind, SourceView, SourceViewOptions, source_view};

const PERCENT: u16 = b'%' as u16;
const UNDERSCORE: u16 = b'_' as u16;

/// `src` as v12's event modeling lexer read it, the body starting at `body` (UTF-16 units);
/// `directives` are the preprocessor's directive ranges, in units.
pub fn event_modeling_view(src: &[u16], body: usize, directives: &[(usize, usize)]) -> SourceView {
    let mut directives = directives.to_vec();
    directives.sort_by_key(|d| d.0);
    let mut copy: Option<Vec<u16>> = None;
    let mut view = source_view(src, body, &directives, SourceViewOptions::default());
    while view.holes.iter().any(|h| h.kind == HoleKind::Comment) {
        let current = copy.as_deref().unwrap_or(src);
        let Some(next) = uncomment(current, &view, &directives) else {
            break;
        };
        view = source_view(&next, body, &directives, SourceViewOptions::default());
        copy = Some(next);
    }
    if copy.is_some() {
        view.text = text_of(src, &view);
    }
    view
}

/// `copy` with every `%` of its comment spans replaced, outside the directives; `None` when
/// nothing changes.
fn uncomment(copy: &[u16], view: &SourceView, directives: &[(usize, usize)]) -> Option<Vec<u16>> {
    let mut out = copy.to_vec();
    let mut changed = false;
    let mut d = 0;
    let find = |from: usize| {
        copy.iter()
            .skip(from)
            .position(|&c| c == PERCENT)
            .map(|k| k + from)
    };
    let mut at = 0;
    for h in &view.holes {
        if h.kind != HoleKind::Comment {
            continue;
        }
        let mut k = find(h.start.max(at));
        while let Some(i) = k {
            if i >= h.end {
                break;
            }
            while d < directives.len() && directives[d].1 <= i {
                d += 1;
            }
            if let Some(&(s, e)) = directives.get(d)
                && s <= i
            {
                k = find(e);
                continue;
            }
            out[i] = UNDERSCORE;
            changed = true;
            at = i + 1;
            k = find(at);
        }
    }
    changed.then_some(out)
}

/// `src` without the view's removed spans: its runs read from `src`.
fn text_of(src: &[u16], view: &SourceView) -> Vec<u16> {
    let Some(runs) = view.runs.as_deref() else {
        return src.to_vec();
    };
    let mut out = Vec::with_capacity(view.text.len());
    for k in (0..runs.len()).step_by(2) {
        let from = runs[k + 1] as usize;
        let next = runs.get(k + 2).map_or(view.text.len(), |&t| t as usize);
        let length = next - runs[k] as usize;
        out.extend_from_slice(&src[from..(from + length).min(src.len())]);
    }
    out
}
