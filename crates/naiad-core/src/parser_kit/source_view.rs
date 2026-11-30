// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/parser-kit/source-view.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The v12 source view: what v12 did to a diagram's text before its lexer saw it, reproduced
//! without rewriting the source. v12 ran, for every type: CRLF → LF and `="x"` → `='x'` inside
//! every `<tag …>`; directives and line comments removed; on a line holding `style…:…#…;`
//! (then `classDef…`) the last `;` dropped; `#name;` entities encoded; a `\n` appended.
//!
//! Here we compute where those rewrites would have acted: removed spans (holes), converted
//! quotes and dropped semicolons (a per-offset mask). A lexer and [`cook`] read a copy with the
//! holes cut out and map its offsets back to the source. Offsets are UTF-16.

use super::{cu, cu_before, index_of, index_of_unit, is_space, is_word};

/// Mask bit: a `"` that v12 turned into `'` (an HTML attribute quote).
pub const QUOTE: u8 = 1;
/// Mask bit: a `;` that v12's `encodeEntities` dropped.
pub const DROP: u8 = 2;

const CR: u32 = 13;
const LF: u32 = 10;

/// What a removed span was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoleKind {
    /// A `%%` line comment.
    Comment,
    /// A `%%{…}%%` directive.
    Directive,
    /// A dropped `;`.
    Drop,
}

/// A removed span of the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hole {
    /// Start.
    pub start: usize,
    /// End.
    pub end: usize,
    /// What it was.
    pub kind: HoleKind,
}

/// Options of [`source_view`].
#[derive(Debug, Clone, Copy)]
pub struct SourceViewOptions {
    /// Mark `="…"` quotes inside tags (default true).
    pub tag_quotes: bool,
    /// Mark the semicolons `encodeEntities` dropped (default true).
    pub style_semicolons: bool,
    /// flowchart's `}\s*\n` → `}\n`.
    pub brace_newline: bool,
}

impl Default for SourceViewOptions {
    fn default() -> Self {
        Self {
            tag_quotes: true,
            style_semicolons: true,
            brace_newline: false,
        }
    }
}

/// The source view of one text.
#[derive(Debug, Clone)]
pub struct SourceView {
    /// Per-offset [`QUOTE`] and [`DROP`] bits, when any is set.
    pub mask: Option<Vec<u8>>,
    /// The removed spans, sorted by start.
    pub holes: Vec<Hole>,
    /// The text without the holes (v12's text).
    pub text: Vec<u16>,
    /// Pairs (text offset, source offset) of each kept run, when anything was cut.
    pub runs: Option<Vec<u32>>,
    /// Whether `}\s*\n` collapses.
    pub brace_newline: bool,
}

/// The source view of `src[from…]`; `directives` are the `%%{…}%%` ranges, sorted.
pub fn source_view(
    src: &[u16],
    from: usize,
    directives: &[(usize, usize)],
    options: SourceViewOptions,
) -> SourceView {
    let mut mask: Option<Vec<u8>> = None;
    let mark = |mask: &mut Option<Vec<u8>>, i: usize, bit: u8| {
        let m = mask.get_or_insert_with(|| vec![0; src.len()]);
        m[i] |= bit;
    };
    if options.tag_quotes {
        mark_tag_quotes(src, from, |i, bit| mark(&mut mask, i, bit));
    }
    let mut removed = holes(src, from, directives);
    if options.style_semicolons && may_drop_semicolons(src, from, !removed.is_empty()) {
        let (text, runs) = cut(src, &removed);
        mark_dropped_semicolons(&text, from, runs.as_deref(), &mut mask, src.len());
    }
    if let Some(m) = &mask {
        let spans = removed.len();
        let mut k = 0;
        let mut extra = Vec::new();
        for (i, &bits) in m.iter().enumerate().skip(from) {
            if bits & DROP == 0 {
                continue;
            }
            while k < spans && removed[k].end <= i {
                k += 1;
            }
            if k >= spans || removed[k].start > i {
                extra.push(Hole {
                    start: i,
                    end: i + 1,
                    kind: HoleKind::Drop,
                });
            }
        }
        removed.extend(extra);
        removed.sort_by_key(|h| h.start);
    }
    let (text, runs) = cut(src, &removed);
    SourceView {
        mask,
        holes: removed,
        text,
        runs,
        brace_newline: options.brace_newline,
    }
}

/// `src` without the removed spans (which may overlap), and where each kept run was.
fn cut(src: &[u16], removed: &[Hole]) -> (Vec<u16>, Option<Vec<u32>>) {
    if removed.is_empty() {
        return (src.to_vec(), None);
    }
    let mut text = Vec::with_capacity(src.len());
    let mut runs = Vec::with_capacity(2 * removed.len() + 2);
    let mut at = 0;
    let keep = |to: usize, at: &mut usize, text: &mut Vec<u16>, runs: &mut Vec<u32>| {
        if to <= *at {
            return;
        }
        runs.push(text.len() as u32);
        runs.push(*at as u32);
        text.extend_from_slice(&src[*at..to]);
    };
    for h in removed {
        keep(h.start, &mut at, &mut text, &mut runs);
        if h.end > at {
            at = h.end;
        }
    }
    keep(src.len(), &mut at, &mut text, &mut runs);
    if runs.is_empty() {
        runs = vec![0, 0];
    }
    (text, Some(runs))
}

/// Source offsets of positions in a view's text. Lookups near the previous one are O(1).
#[derive(Debug, Clone)]
pub struct SourceOffsets<'a> {
    runs: &'a [u32],
    k: usize,
    last: usize,
}

impl<'a> SourceOffsets<'a> {
    /// A lookup over `runs`, starting at the run holding text offset `near`.
    pub fn new(runs: &'a [u32], near: usize) -> Self {
        let last = (runs.len() >> 1) - 1;
        let mut k = 0;
        let mut hi = last;
        while k < hi {
            let mid = (k + hi + 1) >> 1;
            if runs[2 * mid] as usize <= near {
                k = mid;
            } else {
                hi = mid - 1;
            }
        }
        Self { runs, k, last }
    }

    /// The source offset of `text[i]`.
    pub fn source(&mut self, i: usize) -> usize {
        let r = self.runs;
        let mut k = self.k;
        while k < self.last && r[2 * k + 2] as usize <= i {
            k += 1;
        }
        while k > 0 && r[2 * k] as usize > i {
            k -= 1;
        }
        self.k = k;
        (r[2 * k + 1] as usize + i).wrapping_sub(r[2 * k] as usize)
    }
}

/// `<(\w+)([^>]*)>` then `="([^"]*)"` inside the attributes: both quotes become `'`.
fn mark_tag_quotes(src: &[u16], from: usize, mut mark: impl FnMut(usize, u8)) {
    let lt = u16::from(b'<');
    let gt_c = u16::from(b'>');
    let mut gt: Option<usize> = None;
    let mut i = index_of_unit(src, lt, from);
    while let Some(at) = i {
        if at + 1 >= src.len() {
            break;
        }
        if !is_word(cu(src, at + 1)) {
            i = index_of_unit(src, lt, at + 1);
            continue;
        }
        if gt.is_none_or(|g| g < at) {
            gt = index_of_unit(src, gt_c, at);
        }
        let Some(g) = gt else { return };
        let mut j = at + 1;
        while j < g {
            if cu(src, j) == u32::from(b'=') && cu(src, j + 1) == u32::from(b'"') {
                let mut close = j + 2;
                while close < g && cu(src, close) != u32::from(b'"') {
                    close += 1;
                }
                if close >= g {
                    break;
                }
                mark(j + 1, QUOTE);
                mark(close, QUOTE);
                j = close + 1;
            } else {
                j += 1;
            }
        }
        i = index_of_unit(src, lt, g + 1);
    }
}

const BREAKS: &[u16] = &[10, 13];
const LINE_ENDS: &[u16] = &[10, 13, 0x2028, 0x2029];

/// The first of `chars` at or after `q`, or the end; calls must have non-decreasing `q`.
struct LineEnds<'a> {
    src: &'a [u16],
    chars: &'static [u16],
    next: Vec<Option<usize>>,
    started: Vec<bool>,
}

impl<'a> LineEnds<'a> {
    fn new(src: &'a [u16], chars: &'static [u16]) -> Self {
        Self {
            src,
            chars,
            next: vec![None; chars.len()],
            started: vec![false; chars.len()],
        }
    }

    fn find(&mut self, q: usize) -> usize {
        let mut min = self.src.len();
        for k in 0..self.chars.len() {
            // `-2` upstream: not looked up yet; `-1`: none left.
            let stale = !self.started[k] || self.next[k].is_some_and(|at| at < q);
            if stale {
                self.started[k] = true;
                self.next[k] = index_of_unit(self.src, self.chars[k], q);
            }
            if let Some(at) = self.next[k]
                && at < min
            {
                min = at;
            }
        }
        min
    }
}

fn may_drop_semicolons(src: &[u16], from: usize, holed: bool) -> bool {
    index_of_unit(src, u16::from(b';'), from).is_some()
        && (holed
            || index_of(src, "style", from).is_some()
            || index_of(src, "classDef", from).is_some())
}

/// `style.*:\S*#.*;` then `classDef.*:\S*#.*;`: the match ends at the line's last `;`, which
/// `encodeEntities` cut off. `t` is the text with holes cut out; marks go to source offsets.
fn mark_dropped_semicolons(
    t: &[u16],
    from: usize,
    runs: Option<&[u32]>,
    mask: &mut Option<Vec<u8>>,
    src_len: usize,
) {
    if index_of(t, "style", from).is_none() && index_of(t, "classDef", from).is_none() {
        return;
    }
    let mut offsets = runs.map(|r| SourceOffsets::new(r, 0));
    let mut source = |x: usize| offsets.as_mut().map_or(x, |o| o.source(x));
    let words = ["style", "classDef"];
    let mut next: [Option<usize>; 2] = [None, None];
    let mut started = [false; 2];
    let mut line_end = LineEnds::new(t, LINE_ENDS);
    let mut ls = from;
    while ls <= t.len() {
        let le = line_end.find(ls);
        for w in 0..2 {
            let word = words[w];
            if !started[w] || next[w].is_some_and(|n| n < ls) {
                started[w] = true;
                next[w] = index_of(t, word, ls);
            }
            let Some(k) = next[w] else { continue };
            if k >= le {
                continue;
            }
            let gone =
                |x: usize, source: &mut dyn FnMut(usize) -> usize, mask: &Option<Vec<u8>>| {
                    mask.as_ref().is_some_and(|m| m[source(x)] & DROP != 0)
                };
            let mut colon = false;
            let mut hash: Option<usize> = None;
            for j in k + word.len()..le {
                let c = cu(t, j);
                if gone(j, &mut source, mask) {
                    continue;
                }
                if c == u32::from(b':') {
                    colon = true;
                } else if c == u32::from(b'#') && colon {
                    hash = Some(j);
                    break;
                } else if is_space(c) {
                    colon = false;
                }
            }
            let Some(hash) = hash else { continue };
            let mut j = le;
            while j > hash + 1 {
                j -= 1;
                if cu(t, j) == u32::from(b';') && !gone(j, &mut source, mask) {
                    let at = source(j);
                    mask.get_or_insert_with(|| vec![0; src_len])[at] |= DROP;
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
}

/// `find` skipping the line ends inside directives; calls must have non-decreasing `q`.
fn outside_directives(
    find: &mut LineEnds<'_>,
    directives: &[(usize, usize)],
    d: &mut usize,
    mut q: usize,
) -> usize {
    if directives.is_empty() {
        return find.find(q);
    }
    loop {
        let e = find.find(q);
        while *d < directives.len() && directives[*d].1 <= e {
            *d += 1;
        }
        match directives.get(*d) {
            Some(&(start, end)) if start <= e => q = end,
            _ => return e,
        }
    }
}

fn with_directives(comments: Vec<Hole>, directives: &[(usize, usize)], from: usize) -> Vec<Hole> {
    let mut all = Vec::with_capacity(comments.len() + directives.len());
    let mut k = 0;
    for &(start, end) in directives {
        if start < from {
            continue;
        }
        while k < comments.len() && comments[k].end <= start {
            all.push(comments[k]);
            k += 1;
        }
        if let Some(h) = comments.get(k) {
            if h.start <= start && end <= h.end {
                continue;
            }
            if h.start <= start {
                all.push(*h);
                k += 1;
            }
        }
        all.push(Hole {
            start,
            end,
            kind: HoleKind::Directive,
        });
    }
    all.extend_from_slice(&comments[k.min(comments.len())..]);
    all
}

/// Directive spans plus the line comments v12 removed after them.
fn holes(src: &[u16], from: usize, directives: &[(usize, usize)]) -> Vec<Hole> {
    if directives.is_empty() && index_of(src, "%%", from).is_none() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut d = 0usize;
    let dir_at = |i: usize, d: &mut usize| -> Option<(usize, usize)> {
        while *d < directives.len() && directives[*d].1 <= i {
            *d += 1;
        }
        directives.get(*d).copied().filter(|r| r.0 == i)
    };
    let mut line_end = LineEnds::new(src, BREAKS);
    let mut next_line = LineEnds::new(src, LINE_ENDS);
    let (mut d1, mut d2) = (0usize, 0usize);
    let past = |mut i: usize, d: &mut usize| {
        while let Some(r) = dir_at(i, d) {
            i = r.1;
        }
        i
    };
    let pct = u32::from(b'%');
    let mut ls = from;
    while ls < src.len() {
        let mut q = ls;
        if directives.is_empty() {
            while q < src.len() && is_space(cu(src, q)) {
                q += 1;
            }
        } else {
            while q < src.len() {
                if let Some(r) = dir_at(q, &mut d) {
                    q = r.1;
                } else if is_space(cu(src, q)) {
                    q += 1;
                } else {
                    break;
                }
            }
        }
        let second = if cu(src, q) == pct {
            past(q + 1, &mut d)
        } else {
            q + 1
        };
        let third = if cu(src, second) == pct {
            past(second + 1, &mut d)
        } else {
            second + 1
        };
        if cu(src, q) == pct
            && cu(src, second) == pct
            && cu(src, third) != u32::from(b'{')
            && third < src.len()
            && cu(src, third) != LF
            && cu(src, third) != CR
        {
            let mut e = outside_directives(&mut line_end, directives, &mut d1, third);
            if cu(src, e) == CR {
                e += 1;
            }
            if cu(src, e) == LF {
                e += 1;
            }
            out.push(Hole {
                start: ls,
                end: e,
                kind: HoleKind::Comment,
            });
            ls = e;
            continue;
        }
        let e = outside_directives(&mut next_line, directives, &mut d2, q);
        if e >= src.len() {
            break;
        }
        ls = e + if cu(src, e) == CR && cu(src, e + 1) == LF {
            2
        } else {
            1
        };
    }
    if directives.is_empty() {
        out
    } else {
        with_directives(out, directives, from)
    }
}

fn masked(mask: Option<&[u8]>, start: usize, end: usize) -> bool {
    mask.is_some_and(|m| m[start..end.min(m.len())].iter().any(|&b| b != 0))
}

/// The text v12's parser saw for the source range `[start, end)`, with entity placeholders
/// decoded back to `&name;` / `&#123;` as v12's renderer did.
pub fn cook(src: &[u16], start: usize, end: usize, view: &SourceView) -> Vec<u16> {
    let text = &view.text;
    let removed = &view.holes;
    let k = first_hole(view, start);
    let split =
        removed.get(k).map_or(end, |h| h.start) < end || (k > 0 && removed[k - 1].end == start);
    let range = &src[start.min(src.len())..end.min(src.len())];
    let special = range
        .iter()
        .any(|&c| c == 13 || c == u16::from(b'#') || (view.brace_newline && c == u16::from(b'}')));
    if !split
        && !special
        && (!view.brace_newline || cu_before(src, start) != u32::from(b'}'))
        && !masked(view.mask.as_deref(), start, end)
    {
        return range.to_vec();
    }
    let from = local_offset(view, start);
    let to = local_offset(view, end);
    let mut offsets = view.runs.as_deref().map(|r| SourceOffsets::new(r, from));
    let mut out = Vec::with_capacity(to.saturating_sub(from));
    let mut i = from;
    while i < to {
        let c = cu(text, i);
        let at = offsets.as_mut().map_or(i, |o| o.source(i));
        if view
            .mask
            .as_ref()
            .is_some_and(|m| m.get(at).is_some_and(|b| b & QUOTE != 0))
        {
            out.push(u16::from(b'\''));
            i += 1;
            continue;
        }
        if c == CR {
            out.push(10);
            if cu(text, i + 1) == LF {
                let adjacent = match offsets.as_mut() {
                    None => true,
                    Some(o) => {
                        let a = o.source(i);
                        o.source(i + 1) == a + 1
                    }
                };
                if adjacent {
                    i += 1;
                }
            }
            i += 1;
            continue;
        }
        if c == u32::from(b'#') {
            let mut j = i + 1;
            while j < to && is_word(cu(text, j)) {
                j += 1;
            }
            if j > i + 1 && j < to && cu(text, j) == u32::from(b';') {
                let name = &text[i + 1..j];
                let numeric = name.iter().all(|&u| (48..=57).contains(&u));
                // A name core cannot decode stays `#name;`, as the author wrote it (D561).
                let known = numeric
                    || crate::text::entity_at(&format!("&{};", String::from_utf16_lossy(name)), 0)
                        .is_some();
                out.push(u16::from(if known { b'&' } else { b'#' }));
                if numeric {
                    out.push(u16::from(b'#'));
                }
                out.extend_from_slice(name);
                out.push(u16::from(b';'));
                i = j + 1;
                continue;
            }
        }
        if view.brace_newline
            && (c == u32::from(b'}')
                || (i == from && i > 0 && cu(text, i - 1) == u32::from(b'}') && is_space(c)))
        {
            let brace = c == u32::from(b'}');
            let at = if brace { i + 1 } else { i };
            if brace {
                out.push(u16::from(b'}'));
            }
            let mut j = at;
            let mut nl: Option<usize> = None;
            while j < to && is_space(cu(text, j)) {
                let cj = cu(text, j);
                if cj == LF || cj == CR {
                    nl = Some(j);
                }
                j += 1;
            }
            if j >= text.len() {
                i = j;
                continue;
            }
            if let Some(nl) = nl {
                out.push(10);
                i = if cu(text, nl) == CR && cu(text, nl + 1) == LF {
                    nl + 2
                } else {
                    nl + 1
                };
                continue;
            }
            if brace {
                i += 1;
                continue;
            }
        }
        out.push(text[i]);
        i += 1;
    }
    out
}

/// The first offset into `view.text` whose source offset is at or after `at`.
pub fn local_offset(view: &SourceView, at: usize) -> usize {
    let Some(r) = view.runs.as_deref() else {
        return at;
    };
    let mut lo = 0;
    let mut hi = (r.len() >> 1) - 1;
    while lo < hi {
        let mid = (lo + hi + 1) >> 1;
        if r[2 * mid + 1] as usize <= at {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let t = r[2 * lo] as usize;
    let s = r[2 * lo + 1] as usize;
    if at < s {
        return t;
    }
    let end = if 2 * lo + 2 < r.len() {
        r[2 * lo + 2] as usize
    } else {
        view.text.len()
    };
    (t + at - s).min(end)
}

/// Index of the first hole that ends after `at`.
pub fn first_hole(view: &SourceView, at: usize) -> usize {
    view.holes.partition_point(|h| h.end <= at)
}

#[cfg(test)]
mod tests {
    use super::super::Utf16;
    use super::*;

    fn view(s: &str) -> (Vec<u16>, SourceView) {
        let u = Utf16::new(s).units;
        let v = source_view(
            &u,
            0,
            &[],
            SourceViewOptions {
                brace_newline: true,
                ..Default::default()
            },
        );
        (u, v)
    }

    #[test]
    fn comments_are_cut() {
        let (_, v) = view("graph TD\n%% note\nA-->B\n");
        assert_eq!(v.holes.len(), 1);
        assert_eq!(String::from_utf16_lossy(&v.text), "graph TD\nA-->B\n");
    }

    #[test]
    fn cook_decodes_entities_and_quotes() {
        let s = "A[\"a #quot; <b class=\"x\">\"]";
        let (u, v) = view(s);
        let cooked = String::from_utf16_lossy(&cook(&u, 3, s.len() - 2, &v));
        assert_eq!(cooked, "a &quot; <b class='x'>");
    }

    #[test]
    fn style_semicolon_dropped() {
        let (_, v) = view("style A fill:#f9f;\n");
        assert!(
            v.holes
                .iter()
                .any(|h| h.kind == HoleKind::Drop && h.start == 17)
        );
    }
}
