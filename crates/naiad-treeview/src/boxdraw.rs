// Ported from @mermaid-js/diagram-treeview 13.0.0, `src/parser/box.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! v12's box-drawing pass (`boxDrawingPreprocessor.ts`), which v12's treeView parser ran on its
//! text before Langium lexed it: pasted `tree(1)` output (`├──`, `└──`, `│`, and the heavy
//! `┣━━`, `┗━━`, `┃`) becomes indented lines. The lexer lexes what it writes and maps every
//! character back to the source.
//!
//! - The pass runs only when a line's `trim()` is exactly `treeView` or `treeView-beta` and a later content
//!   line (not blank, a comment, a `title`/`accTitle`/`accDescr` line or `│`/`┃`-only) holds a
//!   box glyph.
//! - Tabs count four columns. The segment width is the column of the first branch glyph
//!   (`├└┣┗`) past column 0 in a content line, else 4.
//! - Lines up to the header, blank, comment and metadata lines pass. `│`-only lines are dropped.
//!   A line with a branch glyph becomes `'    '.repeat(round(col / width) + 1)` and what follows
//!   the glyph, its dashes and the spaces after them (tabs as four spaces, trailing blanks cut);
//!   with nothing there it is an error. A line of box glyphs and blanks is dropped; one with
//!   another box glyph passes (a root item); one starting with a blank is an error.
//!
//! Columns are v12's: an entity (`#name;`, `#123;`) before the glyph counts as long as v12's
//! placeholder for it. Text is UTF-16; every scan is linear.

use naiad_core::parser_kit::{cu, is_space, starts_with};

use crate::text::{entity_at, numeric_entity};
use crate::tokens::{HEADER, HEADER_BETA};

/// Columns a tab counts, and the spaces v12 wrote for it.
const TAB_WIDTH: usize = 4;
/// Spaces of indent v12 wrote per depth.
const INDENT_UNIT: usize = 4;
/// The segment width when no branch glyph sits past column 0.
const DEFAULT_WIDTH: usize = 4;
/// How much longer v12's placeholder was than the entity (`ﬂ°…¶ß`; `ﬂ°°…¶ß` for a number).
const PLACEHOLDER_EXTRA: usize = 2;
const NUMERIC_PLACEHOLDER_EXTRA: usize = 3;

const LF: u32 = 10;
const CR: u32 = 13;
const SPACE: u32 = 32;
const TAB: u32 = 9;

fn is_dash(c: u32) -> bool {
    c == 0x2500 || c == 0x2501
}

fn is_vertical(c: u32) -> bool {
    c == 0x2502 || c == 0x2503
}

fn is_branch(c: u32) -> bool {
    matches!(c, 0x2514 | 0x2517 | 0x251c | 0x2523)
}

/// `[─━│┃└┗├┣]`.
fn is_glyph(c: u32) -> bool {
    is_dash(c) || is_vertical(c) || is_branch(c)
}

/// The kind of a box-drawing error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxErrorKind {
    /// A branch glyph with no name after it.
    EmptyNode,
    /// A line starting with blanks and no box glyph.
    Indent,
}

/// One line v12's box pass rejected. Offsets are into the lexed text.
#[derive(Debug, Clone)]
pub struct BoxError {
    /// What is wrong.
    pub kind: BoxErrorKind,
    /// The line's start and end.
    pub start: usize,
    /// The line's end.
    pub end: usize,
    /// Where the error points.
    pub at: usize,
}

/// The rewritten text; `first[k]` and `last[k]` are the first and last input offsets that
/// `text[k]` stands for.
#[derive(Debug, Clone, Default)]
pub struct Rewrite {
    /// The text, ending with a line break.
    pub text: Vec<u16>,
    /// The first input offset each character stands for.
    pub first: Vec<usize>,
    /// The last input offset each character stands for.
    pub last: Vec<usize>,
}

/// What the box pass did.
#[derive(Debug, Clone)]
pub enum BoxDrawing {
    /// No box drawing: the text is lexed as it is.
    None,
    /// The text was rewritten.
    Rewrite(Rewrite),
    /// v12 would have thrown: the errors, and the rewrite without the rejected lines.
    Error(Vec<BoxError>, Rewrite),
}

#[derive(Clone, Copy)]
struct Line {
    start: usize,
    end: usize,
    next: usize,
}

/// v12's box-drawing pass over `text[from…]`.
pub fn box_drawing(text: &[u16], from: usize) -> BoxDrawing {
    if !text[from.min(text.len())..]
        .iter()
        .any(|&c| is_glyph(u32::from(c)))
    {
        return BoxDrawing::None;
    }
    let lines = split_lines(text, from);
    let at = |l: &Line| &text[l.start..l.end];
    let Some(header) = lines
        .iter()
        .position(|l| trimmed_is(at(l), HEADER) || trimmed_is(at(l), HEADER_BETA))
    else {
        return BoxDrawing::None;
    };
    let width = segment_width(lines[header + 1..].iter().map(at));
    if width == 0 {
        return BoxDrawing::None;
    }
    let mut out = Output {
        input: text,
        r: Rewrite::default(),
    };
    let mut previous: Option<Line> = None;
    let mut errors = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let line = at(l);
        let keep = |out: &mut Output, previous: &mut Option<Line>| {
            if let Some(p) = previous {
                out.line_break(p.end, p.next);
            }
            *previous = Some(*l);
        };
        if i <= header || passes(line) {
            keep(&mut out, &mut previous);
            out.copy(l.start, l.end);
            continue;
        }
        if decoration(line) {
            continue;
        }
        if let Some((index, col)) = branch_column(line) {
            let Some((content, map)) = branch_content(line, index, l.start) else {
                errors.push(BoxError {
                    kind: BoxErrorKind::EmptyNode,
                    start: l.start,
                    end: l.end,
                    at: l.start + index,
                });
                continue;
            };
            keep(&mut out, &mut previous);
            let depth = js_round(col as f64 / width as f64) + 1;
            let first = map.first().copied().unwrap_or(l.start + 1) - 1;
            out.indent(INDENT_UNIT * depth, l.start, first);
            out.mapped(&content, &map);
            continue;
        }
        match glyphs(line) {
            Glyphs::Only => continue,
            Glyphs::None if line.first().is_some_and(|&c| is_space(u32::from(c))) => {
                errors.push(BoxError {
                    kind: BoxErrorKind::Indent,
                    start: l.start,
                    end: l.end,
                    at: l.start,
                });
                continue;
            }
            _ => {}
        }
        keep(&mut out, &mut previous);
        out.copy(l.start, l.end);
    }
    if errors.is_empty() {
        BoxDrawing::Rewrite(out.r)
    } else {
        BoxDrawing::Error(errors, out.r)
    }
}

/// `Math.round` of a non-negative number.
fn js_round(x: f64) -> usize {
    (x + 0.5).floor() as usize
}

/// Whether `line.trim()` is `word`.
fn trimmed_is(line: &[u16], word: &str) -> bool {
    let mut s = 0;
    let mut e = line.len();
    while s < e && is_space(u32::from(line[s])) {
        s += 1;
    }
    while e > s && is_space(u32::from(line[e - 1])) {
        e -= 1;
    }
    e - s == word.len() && starts_with(&line[s..e], 0, word)
}

/// The segment width of a box-drawing text whose content lines are `lines`: the column of the
/// first branch glyph past column 0, else 4; 0 when no content line holds a box glyph.
fn segment_width<'a>(lines: impl Iterator<Item = &'a [u16]>) -> usize {
    let mut boxed = false;
    let mut width = 0;
    for line in lines {
        if passes(line) || decoration(line) {
            continue;
        }
        if !boxed {
            boxed = glyphs(line) != Glyphs::None;
        }
        if width == 0 {
            let col = branch_column(line).map_or(0, |(_, c)| c);
            if col > 0 {
                width = col;
            }
        }
        if boxed && width > 0 {
            break;
        }
    }
    if !boxed {
        return 0;
    }
    if width == 0 { DEFAULT_WIDTH } else { width }
}

/// The lines of `text[from…]` plus v12's appended `\n`, so the last line is always empty.
fn split_lines(text: &[u16], from: usize) -> Vec<Line> {
    let n = text.len();
    let mut lines = Vec::new();
    let mut s = from.min(n);
    loop {
        let mut e = s;
        while e < n && !matches!(u32::from(text[e]), LF | CR) {
            e += 1;
        }
        if e >= n {
            lines.push(Line {
                start: s,
                end: n,
                next: n,
            });
            lines.push(Line {
                start: n,
                end: n,
                next: n,
            });
            return lines;
        }
        let next = e + if cu(text, e) == CR && cu(text, e + 1) == LF {
            2
        } else {
            1
        };
        lines.push(Line {
            start: s,
            end: e,
            next,
        });
        s = next;
    }
}

/// The index after the `\s` run at the line's start.
fn lead(line: &[u16]) -> usize {
    line.iter()
        .position(|&c| !is_space(u32::from(c)))
        .unwrap_or(line.len())
}

/// Blank, comment and metadata lines, which pass unchanged and are not content.
fn passes(line: &[u16]) -> bool {
    let k = lead(line);
    if k == line.len() || starts_with(line, k, "%%") {
        return true;
    }
    let blanks = |mut j: usize| {
        while j < line.len() && matches!(u32::from(line[j]), SPACE | TAB) {
            j += 1;
        }
        j
    };
    if starts_with(line, k, "title") && matches!(cu(line, k + 5), SPACE | TAB) {
        return true;
    }
    if starts_with(line, k, "accTitle") && cu(line, blanks(k + 8)) == u32::from(b':') {
        return true;
    }
    starts_with(line, k, "accDescr") && matches!(cu(line, blanks(k + 8)), 0x3a | 0x7b) // `:` or `{`
}

/// `^[\s│┃]+$`: a line of continuation glyphs and blanks.
fn decoration(line: &[u16]) -> bool {
    !line.is_empty()
        && line.iter().all(|&c| {
            let c = u32::from(c);
            is_space(c) || is_vertical(c)
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Glyphs {
    None,
    Some,
    Only,
}

/// Whether the line holds no box glyph, some, or only glyphs and blanks.
fn glyphs(line: &[u16]) -> Glyphs {
    let mut only = true;
    let mut some = false;
    for &c in line {
        let c = u32::from(c);
        if is_glyph(c) {
            some = true;
        } else if !is_space(c) {
            only = false;
        }
    }
    match (some, only) {
        (false, _) => Glyphs::None,
        (true, true) => Glyphs::Only,
        (true, false) => Glyphs::Some,
    }
}

/// The line's first branch glyph: its index in the line, and its column as v12 counted it.
fn branch_column(line: &[u16]) -> Option<(usize, usize)> {
    let mut col = 0;
    let mut j = 0;
    while j < line.len() {
        let c = u32::from(line[j]);
        if is_branch(c) {
            return Some((j, col));
        }
        if c == TAB {
            col += TAB_WIDTH;
            j += 1;
            continue;
        }
        if let Some(end) = entity_at(line, j) {
            let extra = if numeric_entity(line, j, end) {
                NUMERIC_PLACEHOLDER_EXTRA
            } else {
                PLACEHOLDER_EXTRA
            };
            col += end - j + extra;
            j = end;
            continue;
        }
        col += 1;
        j += 1;
    }
    None
}

/// What follows the branch glyph at `index`, its dashes and the spaces after them, with tabs
/// as four spaces and trailing blanks cut, and the input offset of each character.
fn branch_content(line: &[u16], index: usize, line_start: usize) -> Option<(Vec<u16>, Vec<usize>)> {
    let mut j = index + 1;
    while j < line.len() && is_dash(u32::from(line[j])) {
        j += 1;
    }
    while j < line.len() && matches!(u32::from(line[j]), SPACE | TAB) {
        j += 1;
    }
    let mut e = line.len();
    while e > j && is_space(u32::from(line[e - 1])) {
        e -= 1;
    }
    if e <= j {
        return None;
    }
    let mut text = Vec::with_capacity(e - j);
    let mut map = Vec::with_capacity(e - j);
    for (k, &c) in line.iter().enumerate().take(e).skip(j) {
        if u32::from(c) == TAB {
            for _ in 0..TAB_WIDTH {
                text.push(SPACE as u16);
                map.push(line_start + k);
            }
        } else {
            text.push(c);
            map.push(line_start + k);
        }
    }
    Some((text, map))
}

/// The rewritten text being written.
struct Output<'a> {
    input: &'a [u16],
    r: Rewrite,
}

impl Output<'_> {
    fn put(&mut self, first: usize, last: usize) {
        self.r.first.push(first);
        self.r.last.push(last);
    }

    /// `[start, end)` of the input, as it is.
    fn copy(&mut self, start: usize, end: usize) {
        for i in start..end {
            self.put(i, i);
        }
        self.r.text.extend_from_slice(&self.input[start..end]);
    }

    /// `count` spaces standing for the input `[first, last]` (a box prefix).
    fn indent(&mut self, count: usize, first: usize, last: usize) {
        for _ in 0..count {
            self.put(first, last);
            self.r.text.push(SPACE as u16);
        }
    }

    /// `text`, character `k` standing for the input offset `map[k]`.
    fn mapped(&mut self, text: &[u16], map: &[usize]) {
        for &m in map {
            self.put(m, m);
        }
        self.r.text.extend_from_slice(text);
    }

    /// `\n` standing for the input line break `[end, next)`.
    fn line_break(&mut self, end: usize, next: usize) {
        self.put(end, end.max(next.saturating_sub(1)));
        self.r.text.push(LF as u16);
    }
}
