// Ported from @mermaid-js/diagram-agentflow 13.0.0-alpha.1, `src/parser/source.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Agentflow's v12 source view: what v12 did to an agentflow text before its lexer saw it.
//! Agentflow's DB set `preserveCommentsWhenParsing`, so v12 lexed the text with its line
//! comments kept: CRLF → LF and tag quotes as for every type, directives removed, the last `;`
//! of a `style…:…#…;` line (then `classDef`) dropped, and agentflowParser's `}[^\S\n]*\n` →
//! `}\n`. The holes are the directives, the dropped `;`s and the blanks between a `}` and its
//! line break; comments stay in the text and are lexed as tokens.
//!
//! Past `maxTextSize` (50,000 by default) v12 lexed the comment-free text instead: core's view
//! plus the leading blanks and the `}` blanks. Offsets are UTF-16.

use std::collections::HashSet;

use naiad_core::parser_kit::{
    Hole, HoleKind, SourceOffsets, SourceView, SourceViewOptions, cu, index_of, index_of_unit,
    is_space, source_view,
};

const CR: u32 = 13;
const LF: u32 = 10;

/// v12's default `maxTextSize`.
pub const DEFAULT_MAX_TEXT_SIZE: usize = 50_000;

/// The agentflow source view of `src[from…]`; `directives` are the `%%{…}%%` ranges, sorted.
pub fn agentflow_source_view(
    src: &[u16],
    from: usize,
    directives: &[(usize, usize)],
    max_text_size: usize,
) -> SourceView {
    if with_comments_length(src, from, directives) > max_text_size {
        let core = source_view(src, from, directives, SourceViewOptions::default());
        return with_drops(src, from, core.holes, core.mask, true);
    }
    let mask = source_view(
        src,
        from,
        &[],
        SourceViewOptions {
            style_semicolons: false,
            ..SourceViewOptions::default()
        },
    )
    .mask;
    let mut holes: Vec<Hole> = directives
        .iter()
        .filter(|d| d.0 >= from)
        .map(|&(start, end)| Hole {
            start,
            end,
            kind: HoleKind::Directive,
        })
        .collect();
    let (t1, runs1) = cut(src, &holes);
    let mut at1 = runs1.as_deref().map(|r| SourceOffsets::new(r, 0));
    for i in dropped_semicolons(&t1, from) {
        let s = at1.as_mut().map_or(i, |o| o.source(i));
        holes.push(Hole {
            start: s,
            end: s + 1,
            kind: HoleKind::Drop,
        });
    }
    holes.sort_by_key(|h| h.start);
    with_drops(src, from, holes, mask, false)
}

/// The length of v12's `withComments`: CRLF as one LF, directives removed.
fn with_comments_length(src: &[u16], from: usize, directives: &[(usize, usize)]) -> usize {
    let mut n = src.len().saturating_sub(from);
    for r in directives {
        if r.0 >= from {
            n -= r.1 - r.0;
        }
    }
    let mut d = 0;
    let mut i = index_of(src, "\r\n", from);
    while let Some(at) = i {
        while d < directives.len() && directives[d].1 <= at {
            d += 1;
        }
        if directives.get(d).is_none_or(|r| r.0 > at) {
            n = n.saturating_sub(1);
        }
        i = index_of(src, "\r\n", at + 2);
    }
    n
}

/// The view over `holes` (sorted, disjoint) plus the blanks v12 removed after a `}` (and, with
/// `trim`, the leading blanks).
fn with_drops(
    src: &[u16],
    from: usize,
    holes: Vec<Hole>,
    mask: Option<Vec<u8>>,
    trim: bool,
) -> SourceView {
    let (text, runs) = cut(src, &holes);
    let mut spans = brace_blanks(&text, from);
    if trim {
        let mut e = from;
        while e < text.len() && is_space(cu(&text, e)) {
            e += 1;
        }
        if e > from {
            spans.insert(0, (from, e));
        }
    }
    let mut at = runs.as_deref().map(|r| SourceOffsets::new(r, 0));
    let mut blanks: Vec<Hole> = Vec::new();
    for (a, b) in spans {
        for i in a..b {
            let s = at.as_mut().map_or(i, |o| o.source(i));
            match blanks.last_mut() {
                Some(last) if last.end == s => last.end += 1,
                _ => blanks.push(Hole {
                    start: s,
                    end: s + 1,
                    kind: HoleKind::Drop,
                }),
            }
        }
    }
    if blanks.is_empty() {
        return SourceView {
            mask,
            holes,
            text,
            runs,
            brace_newline: false,
        };
    }
    let mut all = holes;
    all.extend(blanks);
    all.sort_by_key(|h| h.start);
    let (text, runs) = cut(src, &all);
    SourceView {
        mask,
        holes: all,
        text,
        runs,
        brace_newline: false,
    }
}

/// `src` without the (sorted) `removed` spans, and where each kept run was.
fn cut(src: &[u16], removed: &[Hole]) -> (Vec<u16>, Option<Vec<u32>>) {
    if removed.is_empty() {
        return (src.to_vec(), None);
    }
    let mut text = Vec::with_capacity(src.len());
    let mut runs = Vec::with_capacity(2 * removed.len() + 2);
    let mut at = 0;
    let mut keep = |to: usize, at: usize, text: &mut Vec<u16>| {
        if to <= at {
            return;
        }
        runs.push(text.len() as u32);
        runs.push(at as u32);
        text.extend_from_slice(&src[at..to]);
    };
    for h in removed {
        keep(h.start, at, &mut text);
        if h.end > at {
            at = h.end;
        }
    }
    keep(src.len(), at, &mut text);
    if runs.is_empty() {
        runs = vec![0, 0];
    }
    (text, Some(runs))
}

const LINE_ENDS: [u16; 4] = [10, 13, 0x2028, 0x2029];

/// The first line end at or after `q`; calls must have non-decreasing `q`.
struct LineEnds<'a> {
    t: &'a [u16],
    next: [Option<Option<usize>>; 4],
}

impl LineEnds<'_> {
    fn find(&mut self, q: usize) -> usize {
        let mut min = self.t.len();
        #[allow(clippy::needless_range_loop)]
        for k in 0..LINE_ENDS.len() {
            let stale = match self.next[k] {
                None => true,
                Some(Some(at)) => at < q,
                Some(None) => false,
            };
            if stale {
                self.next[k] = Some(index_of_unit(self.t, LINE_ENDS[k], q));
            }
            if let Some(Some(at)) = self.next[k]
                && at < min
            {
                min = at;
            }
        }
        min
    }
}

/// The offsets in `t` of the `;`s `encodeEntities` cut off: `style.*:\S*#.*;` then
/// `classDef.*:\S*#.*;`, each match ending at its line's last `;`.
fn dropped_semicolons(t: &[u16], from: usize) -> Vec<usize> {
    if index_of_unit(t, u16::from(b';'), from).is_none() {
        return Vec::new();
    }
    if index_of(t, "style", from).is_none() && index_of(t, "classDef", from).is_none() {
        return Vec::new();
    }
    let mut gone: HashSet<usize> = HashSet::new();
    let words = ["style", "classDef"];
    let mut next: [Option<Option<usize>>; 2] = [None, None];
    let mut line_end = LineEnds { t, next: [None; 4] };
    let mut ls = from;
    while ls <= t.len() {
        let le = line_end.find(ls);
        for w in 0..2 {
            let word = words[w];
            let stale = match next[w] {
                None => true,
                Some(Some(n)) => n < ls,
                Some(None) => false,
            };
            if stale {
                next[w] = Some(index_of(t, word, ls));
            }
            let Some(Some(k)) = next[w] else { continue };
            if k >= le {
                continue;
            }
            let Some(hash) = hash_after_colon(t, k + word.len(), le, &gone) else {
                continue;
            };
            let mut j = le;
            while j > hash + 1 {
                j -= 1;
                if cu(t, j) == u32::from(b';') && !gone.contains(&j) {
                    gone.insert(j);
                    break;
                }
            }
        }
        if le >= t.len() {
            break;
        }
        ls = le
            + if cu(t, le) == CR && cu(t, le + 1) == LF {
                2
            } else {
                1
            };
    }
    let mut out: Vec<usize> = gone.into_iter().collect();
    out.sort_unstable();
    out
}

/// The first `#` of `t[from, to)` after a `:` with no blank between (`:\S*#`).
fn hash_after_colon(t: &[u16], from: usize, to: usize, gone: &HashSet<usize>) -> Option<usize> {
    let mut colon = false;
    for j in from..to {
        let c = cu(t, j);
        if gone.contains(&j) {
            continue;
        }
        if c == u32::from(b':') {
            colon = true;
        } else if c == u32::from(b'#') && colon {
            return Some(j);
        } else if is_space(c) {
            colon = false;
        }
    }
    None
}

/// `}[^\S\n]*\n` in v12's text: the runs of `t` between a `}` and its line break.
fn brace_blanks(t: &[u16], from: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = index_of_unit(t, u16::from(b'}'), from);
    while let Some(at) = i {
        let mut j = at + 1;
        while j < t.len() && is_space(cu(t, j)) && cu(t, j) != LF && cu(t, j) != CR {
            j += 1;
        }
        let c = cu(t, j);
        if j > at + 1 && (j == t.len() || c == LF || c == CR) {
            out.push((at + 1, j));
        }
        i = index_of_unit(t, u16::from(b'}'), j);
    }
    out
}
