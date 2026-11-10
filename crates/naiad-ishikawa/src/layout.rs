// Ported from mermaid 12.3.0, `src/diagrams/ishikawa/ishikawaRenderer.ts` (its geometry: the
// spine, the head, the cause branches and their sub-branches, the text wrapping, and the
// padded viewBox), with the text boxes its styles (`ishikawaStyles.ts`) give the labels.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Lays out an ishikawa diagram as v12 draws it.
//!
//! v12 places the labels and sizes the head, the cause boxes and the viewBox with the
//! browser's `getBBox`. naiad measures as the fixture generator does
//! (`conformance/experimental/tools/geometry/ishikawa.mjs`): each line with the measurer, in
//! the font v12's styles give it (the theme's font size; 14px and weight 600 for the head),
//! anchored as the styles say, and centred on its y (`middle`), hanging from it (`hanging`)
//! or sitting on it (the baseline). A path's box is its tight box, and markers are not part of
//! any box.

use naiad_core::jsmath;
use naiad_core::preprocess::is_space;
use naiad_core::text::{Font, Measurer, Style};

use crate::config::IshikawaConfig;
use crate::model::IshikawaModel;

/// v12's default spine half-length.
const SPINE_BASE_LENGTH: f64 = 250.0;
/// A sub-branch without children.
const BONE_STUB: f64 = 30.0;
/// A sub-branch with children, before [`BONE_PER_CHILD`] per child.
const BONE_BASE: f64 = 60.0;
const BONE_PER_CHILD: f64 = 5.0;
/// The head label's size and weight (`.ishikawa-head-label`).
pub const HEAD_FONT_SIZE: f64 = 14.0;
const HEAD_FONT_WEIGHT: u16 = 600;

/// A box: left, top, right, bottom.
pub type Bounds = [f64; 4];

fn union(a: Option<Bounds>, b: Bounds) -> Option<Bounds> {
    Some(match a {
        None => b,
        Some(a) => [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ],
    })
}

fn shift(b: Bounds, dx: f64, dy: f64) -> Bounds {
    [b[0] + dx, b[1] + dy, b[2] + dx, b[3] + dy]
}

/// How a label's lines sit on their y.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Baseline {
    /// Centred on it (`dominant-baseline: middle`).
    Middle,
    /// Hanging from it (`hanging`).
    Hanging,
    /// Sitting on it (the alphabetic baseline).
    Alphabetic,
}

/// A `<text>` of `<tspan>` lines.
#[derive(Debug, Clone, PartialEq)]
pub struct TextDraw {
    /// v12's class.
    pub class: &'static str,
    /// `start`, `middle` or `end`, as v12's styles anchor it.
    pub anchor: &'static str,
    /// How the lines sit on their y.
    pub baseline: Baseline,
    /// The x of every line.
    pub x: f64,
    /// The first line's y.
    pub y: f64,
    /// The distance between lines.
    pub line_height: f64,
    /// The lines, entity-encoded as v12 measures them.
    pub lines: Vec<String>,
    /// The font size.
    pub size: f64,
    /// The font weight.
    pub weight: u16,
    /// A `translate`, for the head label.
    pub translate: Option<(f64, f64)>,
}

/// A `<line>`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineDraw {
    /// v12's class: `ishikawa-spine`, `ishikawa-branch` or `ishikawa-sub-branch`.
    pub class: &'static str,
    /// Start.
    pub x1: f64,
    /// Start.
    pub y1: f64,
    /// End.
    pub x2: f64,
    /// End.
    pub y2: f64,
}

/// What a pair of causes draws, in v12's order.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A cause's branch from the spine.
    Branch(LineDraw),
    /// A cause's label in its box (`x`, `y`, `width`, `height`).
    Cause {
        /// The box.
        rect: [f64; 4],
        /// The label.
        text: TextDraw,
    },
    /// A sub-cause's branch and label.
    Sub {
        /// The branch.
        line: LineDraw,
        /// The label.
        text: TextDraw,
    },
}

/// The fish's head, around the problem.
#[derive(Debug, Clone, PartialEq)]
pub struct Head {
    /// The group's y (on the spine).
    pub y: f64,
    /// The outline's path.
    pub d: String,
    /// The problem.
    pub label: TextDraw,
}

/// A laid-out ishikawa diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct IshikawaLayout {
    /// The spine; `None` for a diagram without a root.
    pub spine: Option<LineDraw>,
    /// The head.
    pub head: Option<Head>,
    /// The pairs of causes (an upper one, then a lower one).
    pub pairs: Vec<Vec<Item>>,
    /// The padded viewBox; `None` (no viewBox, as in v12) without a root.
    pub view_box: Option<[f64; 4]>,
}

/// The fonts and measurer the layout measures with.
pub struct Fonts<'a> {
    /// The measurer.
    pub measurer: &'a dyn Measurer,
    /// The theme's font family.
    pub family: &'a str,
    /// The theme's font size, which v12's styles give every label but the head.
    pub size: f64,
}

/// The UTF-16 length.
fn len16(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `text.split(/\s+/)`.
fn split_space(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find(is_space) {
        out.push(&rest[..i]);
        let after = &rest[i..];
        rest = &after[after.find(|c| !is_space(c)).unwrap_or(after.len())..];
    }
    out.push(rest);
    out
}

/// v12's `wrapText`: words joined into lines of at most `max` UTF-16 units (a longer word on
/// its own line), when the text is longer than that.
pub fn wrap_text(text: &str, max: usize) -> String {
    if len16(text) <= max {
        return text.to_owned();
    }
    let mut lines: Vec<String> = Vec::new();
    for word in split_space(text) {
        match lines.last_mut() {
            Some(last) if len16(last) + 1 + len16(word) <= max => {
                last.push(' ');
                last.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines.join("\n")
}

/// v12's `splitLines`: `text.split(/<br\s*\/?>|\n/)`.
pub fn split_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut from = 0;
    let mut i = 0;
    let b = text.as_bytes();
    while i < b.len() {
        if b[i] == b'\n' {
            out.push(text[from..i].to_owned());
            i += 1;
            from = i;
            continue;
        }
        if b[i..].starts_with(b"<br") {
            let rest = &text[i + 3..];
            let ws = rest.find(|c| !is_space(c)).unwrap_or(rest.len());
            let after = &rest[ws..];
            let end = if after.starts_with("/>") {
                Some(2)
            } else if after.starts_with('>') {
                Some(1)
            } else {
                None
            };
            if let Some(e) = end {
                out.push(text[from..i].to_owned());
                i += 3 + ws + e;
                from = i;
                continue;
            }
        }
        i += 1;
    }
    out.push(text[from..].to_owned());
    out
}

impl Fonts<'_> {
    fn font(&self, size: f64, weight: u16) -> Font {
        Font {
            family: self.family.to_owned(),
            size,
            weight,
        }
    }

    /// The box of `t` in its own user space (without its `translate`).
    fn text_box(&self, t: &TextDraw) -> Bounds {
        let font = self.font(t.size, t.weight);
        let m = self.measurer.metrics(&font);
        let mut left = f64::INFINITY;
        let mut right = f64::NEG_INFINITY;
        let mut y = t.y;
        let mut first = None;
        for (i, line) in t.lines.iter().enumerate() {
            y += if i == 0 { 0.0 } else { t.line_height };
            first.get_or_insert(y);
            let w = self.measurer.width(line, &font, Style::NONE);
            let start = match t.anchor {
                "middle" => t.x - w / 2.0,
                "end" => t.x - w,
                _ => t.x,
            };
            left = left.min(start);
            right = right.max(start + w);
        }
        let first = first.unwrap_or(t.y);
        let (up, down) = match t.baseline {
            Baseline::Middle => ((m.ascent + m.descent) / 2.0, (m.ascent + m.descent) / 2.0),
            Baseline::Hanging => (0.0, m.ascent + m.descent),
            Baseline::Alphabetic => (m.ascent, m.descent),
        };
        [left, first - up, right, y + down]
    }
}

/// v12's `drawMultilineText`: the lines centred on `y`, `line_height` apart.
#[allow(clippy::too_many_arguments)]
fn multiline(
    text: &str,
    x: f64,
    y: f64,
    class: &'static str,
    anchor: &'static str,
    baseline: Baseline,
    font_size: f64,
    fonts: &Fonts<'_>,
) -> TextDraw {
    let lines = split_lines(text);
    let lh = font_size * 1.05;
    TextDraw {
        class,
        anchor,
        baseline,
        x,
        y: y - (lines.len() - 1) as f64 * lh / 2.0,
        line_height: lh,
        lines,
        size: fonts.size,
        weight: 400,
        translate: None,
    }
}

fn line(class: &'static str, x1: f64, y1: f64, x2: f64, y2: f64) -> LineDraw {
    LineDraw {
        class,
        x1,
        y1,
        x2,
        y2,
    }
}

fn line_box(l: &LineDraw) -> Bounds {
    [
        l.x1.min(l.x2),
        l.y1.min(l.y2),
        l.x1.max(l.x2),
        l.y1.max(l.y2),
    ]
}

/// The number of descendants of every node (children come after their parent).
fn descendants(model: &IshikawaModel) -> Vec<usize> {
    let mut out = vec![0; model.nodes.len()];
    for i in (0..model.nodes.len()).rev() {
        out[i] = model.nodes[i].children.iter().map(|&c| 1 + out[c]).sum();
    }
    out
}

/// `sideStats`: the causes' descendants in all, and the most of one cause.
fn side_stats(causes: &[usize], desc: &[usize]) -> (usize, usize) {
    causes.iter().fold((0, 0), |(total, max), &c| {
        (total + desc[c], max.max(desc[c]))
    })
}

/// An entry of `flattenTree`.
struct Entry {
    depth: usize,
    text: String,
    /// `None` for the cause itself.
    parent: Option<usize>,
    child_count: usize,
}

/// `flattenTree`: the cause's descendants in drawing order, and the order of their ys.
fn flatten(model: &IshikawaModel, children: &[usize], direction: f64) -> (Vec<Entry>, Vec<usize>) {
    fn walk(
        model: &IshikawaModel,
        nodes: &[usize],
        parent: Option<usize>,
        depth: usize,
        direction: f64,
        entries: &mut Vec<Entry>,
        order: &mut Vec<usize>,
    ) {
        let ordered: Vec<usize> = if direction == -1.0 {
            nodes.iter().rev().copied().collect()
        } else {
            nodes.to_vec()
        };
        for child in ordered {
            let idx = entries.len();
            let gc = &model.nodes[child].children;
            entries.push(Entry {
                depth,
                text: wrap_text(&model.nodes[child].text, 15),
                parent,
                child_count: gc.len(),
            });
            if depth.is_multiple_of(2) {
                order.push(idx);
                walk(model, gc, Some(idx), depth + 1, direction, entries, order);
            } else {
                walk(model, gc, Some(idx), depth + 1, direction, entries, order);
                order.push(idx);
            }
        }
    }
    let mut entries = Vec::new();
    let mut order = Vec::new();
    walk(
        model,
        children,
        None,
        2,
        direction,
        &mut entries,
        &mut order,
    );
    (entries, order)
}

/// A bone sub-branches start on.
#[derive(Clone, Copy)]
struct Bone {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    child_count: usize,
    drawn: usize,
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Geometry shared by the branches.
struct Branches<'a> {
    model: &'a IshikawaModel,
    fonts: &'a Fonts<'a>,
    font_size: f64,
    cos_a: f64,
    sin_a: f64,
}

impl Branches<'_> {
    /// `drawBranch`: a cause's branch, label and sub-branches, into `out`.
    #[allow(clippy::too_many_arguments)]
    fn branch(
        &self,
        node: usize,
        start_x: f64,
        start_y: f64,
        direction: f64,
        length: f64,
        out: &mut Vec<Item>,
    ) {
        let children = &self.model.nodes[node].children;
        let line_len = length * if children.is_empty() { 0.2 } else { 1.0 };
        let dx = -self.cos_a * line_len;
        let dy = self.sin_a * line_len * direction;
        let end_x = start_x + dx;
        let end_y = start_y + dy;
        out.push(Item::Branch(line(
            "ishikawa-branch",
            start_x,
            start_y,
            end_x,
            end_y,
        )));
        // `drawCauseLabel`.
        let text = multiline(
            &self.model.nodes[node].text,
            end_x,
            end_y + 11.0 * direction,
            "ishikawa-label cause",
            "middle",
            Baseline::Middle,
            self.font_size,
            self.fonts,
        );
        let tb = self.fonts.text_box(&text);
        out.push(Item::Cause {
            rect: [
                tb[0] - 20.0,
                tb[1] - 2.0,
                tb[2] - tb[0] + 40.0,
                tb[3] - tb[1] + 4.0,
            ],
            text,
        });
        if children.is_empty() {
            return;
        }
        let (entries, order) = flatten(self.model, children, direction);
        let count = entries.len();
        let mut ys = vec![0.0; count];
        for (slot, &idx) in order.iter().enumerate() {
            ys[idx] = start_y + dy * ((slot + 1) as f64 / (count + 1) as f64);
        }
        let mut cause = Bone {
            x0: start_x,
            y0: start_y,
            x1: end_x,
            y1: end_y,
            child_count: children.len(),
            drawn: 0,
        };
        let mut bones: Vec<Option<Bone>> = vec![None; count];
        let diagonal_x = -self.cos_a;
        let diagonal_y = self.sin_a * direction;
        let odd_class = if direction < 0.0 {
            "ishikawa-label up"
        } else {
            "ishikawa-label down"
        };
        for (i, e) in entries.iter().enumerate() {
            let y = ys[i];
            let par = match e.parent {
                None => &mut cause,
                Some(p) => bones[p]
                    .as_mut()
                    .expect("a parent with children has a bone"),
            };
            let (bx0, by0, bx1, l, text) = if e.depth.is_multiple_of(2) {
                let dy_p = par.y1 - par.y0;
                let t = if dy_p != 0.0 {
                    (y - par.y0) / dy_p
                } else {
                    0.5
                };
                let bx0 = lerp(par.x0, par.x1, t);
                let bx1 = bx0
                    - if e.child_count > 0 {
                        BONE_BASE + e.child_count as f64 * BONE_PER_CHILD
                    } else {
                        BONE_STUB
                    };
                (
                    bx0,
                    y,
                    bx1,
                    line("ishikawa-sub-branch", bx0, y, bx1, y),
                    multiline(
                        &e.text,
                        bx1,
                        y,
                        "ishikawa-label align",
                        "end",
                        Baseline::Middle,
                        self.font_size,
                        self.fonts,
                    ),
                )
            } else {
                let k = par.drawn;
                par.drawn += 1;
                let bx0 = lerp(
                    par.x0,
                    par.x1,
                    (par.child_count - k) as f64 / (par.child_count + 1) as f64,
                );
                let by0 = par.y0;
                let bx1 = bx0 + diagonal_x * ((y - by0) / diagonal_y);
                (
                    bx0,
                    by0,
                    bx1,
                    line("ishikawa-sub-branch", bx0, by0, bx1, y),
                    multiline(
                        &e.text,
                        bx1,
                        y,
                        odd_class,
                        "end",
                        if direction < 0.0 {
                            Baseline::Alphabetic
                        } else {
                            Baseline::Hanging
                        },
                        self.font_size,
                        self.fonts,
                    ),
                )
            };
            out.push(Item::Sub { line: l, text });
            if e.child_count > 0 {
                bones[i] = Some(Bone {
                    x0: bx0,
                    y0: by0,
                    x1: bx1,
                    y1: y,
                    child_count: e.child_count,
                    drawn: 0,
                });
            }
        }
    }
}

/// Lays out `model` as v12 draws it.
pub fn layout_ishikawa(
    model: &IshikawaModel,
    config: &IshikawaConfig,
    fonts: &Fonts<'_>,
) -> IshikawaLayout {
    let Some(root) = model.root() else {
        return IshikawaLayout {
            spine: None,
            head: None,
            pairs: Vec::new(),
            view_box: None,
        };
    };
    let font_size = config.layout_font_size();
    let angle = 82.0 * std::f64::consts::PI / 180.0;
    let (cos_a, sin_a) = (jsmath::cos(angle), jsmath::sin(angle));

    // `drawHead`.
    let max_chars = 6f64.max((110.0 / (font_size * 0.6)).floor()) as usize;
    let mut label = multiline(
        &wrap_text(&root.text, max_chars),
        0.0,
        0.0,
        "ishikawa-head-label",
        "middle",
        Baseline::Middle,
        font_size,
        fonts,
    );
    label.size = HEAD_FONT_SIZE;
    label.weight = HEAD_FONT_WEIGHT;
    let tb = fonts.text_box(&label);
    let (tw, th) = (tb[2] - tb[0], tb[3] - tb[1]);
    let w = 60f64.max(tw + 6.0);
    let h = 40f64.max(th * 2.0 + 40.0);
    let c = w * 2.4;
    let d = format!(
        "M 0 {} L 0 {} Q {} 0 0 {} Z",
        js(-h / 2.0),
        js(h / 2.0),
        js(c),
        js(-h / 2.0)
    );
    let translate = ((w - tw) / 2.0 - tb[0] + 3.0, -tb[1] - th / 2.0);
    label.translate = Some(translate);
    // The outline's tight box (its curve reaches half its control point's x) and the label.
    let head_box = union(
        Some([0.0, -h / 2.0, 0.5 * c, h / 2.0]),
        shift(tb, translate.0, translate.1),
    )
    .expect("a box");

    let causes = &root.children;
    let mut spine_x = 0.0;
    let mut spine_y = SPINE_BASE_LENGTH;
    let mut pairs = Vec::new();
    let mut bounds = None;
    if !causes.is_empty() {
        spine_x -= 20.0;
        let upper: Vec<usize> = causes.iter().copied().step_by(2).collect();
        let lower: Vec<usize> = causes.iter().copied().skip(1).step_by(2).collect();
        let desc = descendants(model);
        let (upper_total, upper_max) = side_stats(&upper, &desc);
        let (lower_total, lower_max) = side_stats(&lower, &desc);
        let total = upper_total + lower_total;
        let mut upper_len = SPINE_BASE_LENGTH;
        let mut lower_len = SPINE_BASE_LENGTH;
        if total > 0 {
            let pool = SPINE_BASE_LENGTH * 2.0;
            let min_len = SPINE_BASE_LENGTH * 0.3;
            upper_len = min_len.max(pool * (upper_total as f64 / total as f64));
            lower_len = min_len.max(pool * (lower_total as f64 / total as f64));
        }
        let min_spacing = font_size * 2.0;
        upper_len = upper_len.max(upper_max as f64 * min_spacing);
        lower_len = lower_len.max(lower_max as f64 * min_spacing);
        spine_y = upper_len.max(SPINE_BASE_LENGTH);
        let branches = Branches {
            model,
            fonts,
            font_size,
            cos_a,
            sin_a,
        };
        for pair in causes.chunks(2) {
            let mut items = Vec::new();
            branches.branch(pair[0], spine_x, spine_y, -1.0, upper_len, &mut items);
            if let Some(&lower) = pair.get(1) {
                branches.branch(lower, spine_x, spine_y, 1.0, lower_len, &mut items);
            }
            let mut left = f64::INFINITY;
            for item in &items {
                let b = match item {
                    Item::Branch(l) => line_box(l),
                    Item::Cause { rect, text } => {
                        let t = fonts.text_box(text);
                        left = left.min(t[0]);
                        union(
                            Some(t),
                            [rect[0], rect[1], rect[0] + rect[2], rect[1] + rect[3]],
                        )
                        .expect("a box")
                    }
                    Item::Sub { line: l, text } => {
                        let t = fonts.text_box(text);
                        left = left.min(t[0]);
                        union(Some(t), line_box(l)).expect("a box")
                    }
                };
                bounds = union(bounds, b);
            }
            spine_x = left;
            pairs.push(items);
        }
    }
    let spine = line("ishikawa-spine", spine_x, spine_y, 0.0, spine_y);
    bounds = union(bounds, line_box(&spine));
    let b = union(bounds, shift(head_box, 0.0, spine_y)).expect("a box");
    let pad = config.diagram_padding;
    let view_box = [
        b[0] - pad,
        b[1] - pad,
        b[2] - b[0] + pad * 2.0,
        b[3] - b[1] + pad * 2.0,
    ];
    IshikawaLayout {
        spine: Some(spine),
        head: Some(Head {
            y: spine_y,
            d,
            label,
        }),
        pairs,
        view_box: Some(view_box),
    }
}

fn js(v: f64) -> String {
    naiad_core::jsnum::to_string(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_and_splits_as_v12() {
        assert_eq!(wrap_text("short", 15), "short");
        assert_eq!(
            wrap_text("Slow database queries under load", 15),
            "Slow database\nqueries under\nload"
        );
        assert_eq!(
            wrap_text("aaaaaaaaaaaaaaaaaaaa b", 15),
            "aaaaaaaaaaaaaaaaaaaa\nb"
        );
        assert_eq!(
            wrap_text(" leading space here!", 6),
            "\nleading\nspace\nhere!"
        );
        assert_eq!(
            split_lines("a<br>b<br/>c<br \t/>d\ne<br x>"),
            ["a", "b", "c", "d", "e<br x>"]
        );
        assert_eq!(split_lines("<BR>"), ["<BR>"]);
    }
}
