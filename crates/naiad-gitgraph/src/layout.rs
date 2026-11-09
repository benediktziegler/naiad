// Ported from mermaid 12.3.0, `src/diagrams/git/gitGraphRenderer.ts` (its geometry under the
// `redux-color` theme: `REDUX_GEOMETRY_THEMES` and `COLOR_THEMES`), `src/utils.ts`
// (`insertTitle`) and `src/setupGraphViewbox.js`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Where everything goes. v12 measures with the browser's `getBBox`: label sizes, and the
//! bounds of the whole drawing for the title and the viewBox. naiad measures text with the
//! [`Measurer`] and bounds the drawing as the fixture generator's `getBBox` does: text by its
//! advance, ascent and descent, a group by its children's boxes through their transforms.

use std::collections::HashMap;

use naiad_core::Diagnostic;
use naiad_core::jsnum::to_string as js;
use naiad_core::text::{Font, Measurer, Style};

use crate::config::GitGraphConfig;
use crate::model::{Commit, CommitType, Direction, GitGraphModel};

const LAYOUT_OFFSET: f64 = 10.0;
const COMMIT_STEP: f64 = 40.0;
const PX: f64 = 4.0;
const PY: f64 = 2.0;
/// Commit and arrow colours cycle through 8 (`THEME_COLOR_LIMIT`).
pub const COMMIT_COLORS: usize = 8;
/// Branch colours cycle through 12 (the theme's `THEME_COLOR_LIMIT`).
pub const BRANCH_COLORS: usize = 12;
const BRANCH_LABEL_PADDING_X: f64 = 16.0;
const BRANCH_LABEL_PADDING_Y: f64 = 12.0;
/// Where the first commit goes in a vertical graph (`defaultPos`).
const DEFAULT_POS: f64 = 30.0;
/// Commit labels' and tags' size (the theme's `commitLabelFontSize`, `tagLabelFontSize`).
pub const LABEL_SIZE: f64 = 10.0;
/// The title's size (`.gitTitleText { font-size: 18px }`).
pub const TITLE_SIZE: f64 = 18.0;

/// `calcColorIndex` with `avoidDefaultColor`: index 0 keeps colour 0, the others cycle
/// through 1..limit.
pub fn color_index(raw: usize, limit: usize) -> usize {
    if raw > 0 {
        (raw - 1) % (limit - 1) + 1
    } else {
        0
    }
}

/// An SVG transform: `translate(…)` then `rotate(…)` (applied right to left).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Transform {
    /// `translate(x, y)`.
    pub translate: Option<(f64, f64)>,
    /// `rotate(angle, cx, cy)`.
    pub rotate: Option<(f64, f64, f64)>,
}

impl Transform {
    fn translate(x: f64, y: f64) -> Self {
        Self {
            translate: Some((x, y)),
            rotate: None,
        }
    }

    fn rotate(a: f64, cx: f64, cy: f64) -> Self {
        Self {
            translate: None,
            rotate: Some((a, cx, cy)),
        }
    }

    fn apply(&self, (mut x, mut y): (f64, f64)) -> (f64, f64) {
        if let Some((a, cx, cy)) = self.rotate {
            let r = a * std::f64::consts::PI / 180.0;
            let (dx, dy) = (x - cx, y - cy);
            x = cx + dx * r.cos() - dy * r.sin();
            y = cy + dx * r.sin() + dy * r.cos();
        }
        if let Some((tx, ty)) = self.translate {
            x += tx;
            y += ty;
        }
        (x, y)
    }

    /// The attribute value, as v12 writes it (`translate(a, b) rotate(c, d, e)`).
    pub fn attr(&self) -> String {
        let mut parts = Vec::new();
        if let Some((x, y)) = self.translate {
            parts.push(format!("translate({}, {})", js(x), js(y)));
        }
        if let Some((a, cx, cy)) = self.rotate {
            parts.push(format!("rotate({}, {}, {})", js(a), js(cx), js(cy)));
        }
        parts.join(" ")
    }
}

/// A box: left, top, right, bottom.
type Bounds = [f64; 4];

fn union(a: Option<Bounds>, b: Bounds) -> Bounds {
    match a {
        None => b,
        Some(a) => [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ],
    }
}

fn extent(points: &[(f64, f64)]) -> Option<Bounds> {
    let mut acc: Option<Bounds> = None;
    for &(x, y) in points {
        acc = Some(union(acc, [x, y, x, y]));
    }
    acc
}

fn transformed(b: Bounds, t: Option<&Transform>) -> Bounds {
    let corners = [(b[0], b[1]), (b[2], b[1]), (b[0], b[3]), (b[2], b[3])];
    match t {
        None => b,
        Some(t) => extent(&corners.map(|p| t.apply(p))).expect("four corners"),
    }
}

/// A rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

impl Rect {
    fn bounds(&self) -> Bounds {
        [self.x, self.y, self.x + self.width, self.y + self.height]
    }
}

/// A branch's line and name.
#[derive(Debug, Clone, PartialEq)]
pub struct BranchDraw {
    /// The name.
    pub name: String,
    /// The colour, 0..[`BRANCH_COLORS`].
    pub color: usize,
    /// The line: x1, y1, x2, y2.
    pub line: [f64; 4],
    /// The label's background, and its transform.
    pub bkg: Rect,
    /// The background's transform.
    pub bkg_transform: Transform,
    /// The label's translation.
    pub label_at: (f64, f64),
    /// The label's lines.
    pub rows: Vec<String>,
}

/// An arrow from a parent to a commit.
#[derive(Debug, Clone, PartialEq)]
pub struct Arrow {
    /// The path, as v12 writes it.
    pub d: String,
    /// The colour, 0..[`COMMIT_COLORS`].
    pub color: usize,
}

/// What a commit's mark is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// A plain commit's dot (and the outer circle of a merge).
    Dot,
    /// A merge's inner circle.
    MergeDot,
    /// A reversed commit's cross.
    Cross,
    /// A highlighted commit's outer square.
    HighlightOuter,
    /// A highlighted commit's inner square.
    HighlightInner,
    /// A cherry-pick's circle.
    CherryBody,
    /// The cherry-pick's cherries and stems.
    CherryMark,
}

/// A shape.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// `<rect>`.
    Rect(Rect),
    /// `<circle>`: cx, cy, r.
    Circle(f64, f64, f64),
    /// `<line>`: x1, y1, x2, y2.
    Line([f64; 4]),
    /// `<path>`.
    Path(String),
}

/// One shape of a commit's mark.
#[derive(Debug, Clone, PartialEq)]
pub struct Bullet {
    /// What it is.
    pub part: Part,
    /// Its geometry.
    pub shape: Shape,
}

/// A commit's label.
#[derive(Debug, Clone, PartialEq)]
pub struct CommitLabel {
    /// The group's transform (rotated labels of a horizontal graph).
    pub transform: Option<Transform>,
    /// The background.
    pub bkg: Rect,
    /// The background's transform (rotated labels of a vertical graph).
    pub bkg_transform: Option<Transform>,
    /// The text's start and baseline.
    pub at: (f64, f64),
    /// The text's transform.
    pub text_transform: Option<Transform>,
}

/// One tag.
#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    /// The text.
    pub text: String,
    /// The label's outline.
    pub points: [(f64, f64); 6],
    /// The hole: cx, cy (radius 1.5).
    pub hole: (f64, f64),
    /// The text's start and baseline.
    pub at: (f64, f64),
    /// The outline's and the hole's transform (vertical graphs).
    pub transform: Option<Transform>,
    /// The text's transform (vertical graphs).
    pub text_transform: Option<Transform>,
}

/// A commit as drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct CommitDraw {
    /// The id (also the label).
    pub id: String,
    /// The kind it is drawn as.
    pub symbol: CommitType,
    /// The colour, 0..[`COMMIT_COLORS`].
    pub color: usize,
    /// The centre.
    pub at: (f64, f64),
    /// The mark.
    pub bullets: Vec<Bullet>,
    /// The label.
    pub label: Option<CommitLabel>,
    /// The tags, last first (v12 draws them reversed).
    pub tags: Vec<Tag>,
}

/// The laid-out graph.
#[derive(Debug, Clone, PartialEq)]
pub struct GitGraphLayout {
    /// The branches (when shown), in drawing order.
    pub branches: Vec<BranchDraw>,
    /// The arrows.
    pub arrows: Vec<Arrow>,
    /// The commits, in drawing order.
    pub commits: Vec<CommitDraw>,
    /// The title's middle and baseline.
    pub title: Option<(f64, f64)>,
    /// The viewBox: x, y, width, height.
    pub view_box: [f64; 4],
}

#[derive(Clone, Copy)]
struct Pos {
    x: f64,
    y: f64,
}

struct CommitPosition {
    x: f64,
    y: f64,
    pos_with_offset: f64,
}

/// What the layout measures text with.
pub struct Fonts<'a> {
    /// The measurer.
    pub measurer: &'a dyn Measurer,
    /// The font family.
    pub family: &'a str,
    /// The branch labels' size (the theme's `fontSize`).
    pub size: f64,
}

impl Fonts<'_> {
    fn font(&self, size: f64) -> Font {
        Font {
            family: self.family.to_owned(),
            size,
            weight: 400,
        }
    }

    /// The box of a `<text>` with `rows` (one row without `tspan`s) at `x`, with the first
    /// baseline at `y` and the others 1em apart, anchored at the start or the middle.
    fn text_box(&self, rows: &[String], size: f64, x: f64, y: f64, middle: bool) -> Bounds {
        let font = self.font(size);
        let m = self.measurer.metrics(&font);
        let mut left = f64::INFINITY;
        let mut right = f64::NEG_INFINITY;
        for r in rows {
            let w = self.measurer.width(r, &font, Style::NONE);
            let start = if middle { x - w / 2.0 } else { x };
            left = left.min(start);
            right = right.max(start + w);
        }
        let last = y + size * (rows.len().max(1) - 1) as f64;
        [left, y - m.ascent, right, last + m.descent]
    }

    /// `getBBox()` of a `drawText` label: rows at x 0, baselines 1em apart from 1em.
    fn label_box(&self, rows: &[String]) -> Bounds {
        self.text_box(rows, self.size, 0.0, self.size, false)
    }

    /// `getBBox()` of a one-line text of `size` at the origin.
    fn line_box(&self, text: &str, size: f64) -> (f64, f64) {
        let b = self.text_box(&[text.to_owned()], size, 0.0, 0.0, false);
        (b[2] - b[0], b[3] - b[1])
    }
}

/// `drawText`'s rows: split at `\n`, a literal `\n` or `<br>`, each trimmed.
pub fn label_rows(name: &str) -> Vec<String> {
    let mut rows = Vec::new();
    let mut start = 0;
    let mut i = 0;
    let b = name.as_bytes();
    while i < b.len() {
        let len = if b[i] == b'\n' {
            1
        } else if b[i] == b'\\' && b.get(i + 1) == Some(&b'n') {
            2
        } else if b[i] == b'<' {
            naiad_core::v12::break_at(name, i).unwrap_or(0)
        } else {
            0
        };
        if len > 0 {
            rows.push(naiad_core::preprocess::js_trim(&name[start..i]).to_owned());
            i += len;
            start = i;
        } else {
            i += 1;
        }
    }
    rows.push(naiad_core::preprocess::js_trim(&name[start..]).to_owned());
    rows
}

struct State<'a> {
    model: &'a GitGraphModel,
    config: &'a GitGraphConfig,
    dir: Direction,
    index: HashMap<&'a str, usize>,
    branch_pos: HashMap<&'a str, (f64, usize)>,
    commit_pos: HashMap<String, Pos>,
    lanes: Vec<f64>,
    max_pos: f64,
}

fn layout_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::error(
        "GITGRAPH_LAYOUT",
        message.into(),
        naiad_core::Range::default(),
    )
}

impl<'a> State<'a> {
    fn commit(&self, id: &str) -> &'a Commit {
        &self.model.commits[self.index[id]]
    }

    fn branch(&self, name: &str) -> Result<(f64, usize), Diagnostic> {
        self.branch_pos
            .get(name)
            .copied()
            .ok_or_else(|| layout_error(format!("Branch not found for commit on {name}")))
    }

    /// `findClosestParent`.
    fn closest_parent(&self, parents: &[String]) -> Option<&'a str> {
        let bt = self.dir == Direction::Bt;
        let mut target = if bt { f64::INFINITY } else { 0.0 };
        let mut closest = None;
        for p in parents {
            let Some(pos) = self.commit_pos.get(p) else {
                continue;
            };
            let v = if self.dir.vertical() { pos.y } else { pos.x };
            if (bt && v <= target) || (!bt && v >= target) {
                closest = Some(self.commit(p).id.as_str());
                target = v;
            }
        }
        closest
    }

    /// `calculateCommitPosition` (BT): the closest parent's y plus a step.
    fn calculate_commit_position(&self, c: &Commit) -> Result<f64, Diagnostic> {
        let p = self
            .closest_parent(&c.parents)
            .ok_or_else(|| layout_error(format!("Closest parent not found for commit {}", c.id)))?;
        Ok(self.commit_pos[p].y + COMMIT_STEP)
    }

    /// `setParallelBTPos`.
    fn set_parallel_bt_pos(
        &mut self,
        sorted: &[&'a Commit],
        default_pos: f64,
    ) -> Result<(), Diagnostic> {
        let mut cur = default_pos;
        let mut max = default_pos;
        let mut roots = Vec::new();
        for &c in sorted {
            if c.parents.is_empty() {
                roots.push(c);
            } else {
                cur = self.calculate_commit_position(c)?;
                max = max.max(cur);
            }
            let x = self.branch(&c.branch)?.0;
            self.commit_pos.insert(
                c.id.clone(),
                Pos {
                    x,
                    y: cur + LAYOUT_OFFSET,
                },
            );
        }
        cur = max;
        for c in roots {
            let x = self.branch(&c.branch)?.0;
            self.commit_pos.insert(
                c.id.clone(),
                Pos {
                    x,
                    y: cur + default_pos,
                },
            );
        }
        for &c in sorted {
            if c.parents.is_empty() {
                continue;
            }
            // `findClosestParentBT`: the parent with the smallest y.
            let mut closest = None;
            let mut best = f64::INFINITY;
            for p in &c.parents {
                let y = self
                    .commit_pos
                    .get(p)
                    .ok_or_else(|| layout_error(format!("No position for commit {p}")))?
                    .y;
                if y <= best {
                    closest = Some(p);
                    best = y;
                }
            }
            let closest = closest.ok_or_else(|| layout_error("No closest parent"))?;
            cur = self.commit_pos[closest].y - COMMIT_STEP;
            if cur <= max {
                max = cur;
            }
            let x = self.branch(&c.branch)?.0;
            self.commit_pos.insert(
                c.id.clone(),
                Pos {
                    x,
                    y: cur - LAYOUT_OFFSET,
                },
            );
        }
        Ok(())
    }

    /// `calculatePosition` (parallel commits).
    fn calculate_position(&self, c: &Commit) -> f64 {
        let zero = Pos { x: 0.0, y: 0.0 };
        let current = || self.commit_pos.get(&c.id).copied().unwrap_or(zero);
        if c.parents.is_empty() {
            return match self.dir {
                Direction::Tb => DEFAULT_POS,
                Direction::Bt => current().y - COMMIT_STEP,
                Direction::Lr => 0.0,
            };
        }
        match self.closest_parent(&c.parents) {
            Some(p) => {
                let pp = self.commit_pos.get(p).copied().unwrap_or(zero);
                match self.dir {
                    Direction::Tb => pp.y + COMMIT_STEP,
                    Direction::Bt => current().y - COMMIT_STEP,
                    Direction::Lr => pp.x + COMMIT_STEP,
                }
            }
            None => 0.0,
        }
    }

    /// `getCommitPosition`.
    fn commit_position(
        &self,
        c: &Commit,
        pos: f64,
        parallel: bool,
    ) -> Result<CommitPosition, Diagnostic> {
        let pos_with_offset = if self.dir == Direction::Bt && parallel {
            pos
        } else {
            pos + LAYOUT_OFFSET
        };
        let branch_y = self.branch(&c.branch)?.0;
        Ok(if self.dir.vertical() {
            CommitPosition {
                x: branch_y,
                y: pos_with_offset,
                pos_with_offset,
            }
        } else {
            CommitPosition {
                x: pos_with_offset,
                y: branch_y + BRANCH_LABEL_PADDING_Y / 2.0 + 1.0,
                pos_with_offset,
            }
        })
    }

    /// `drawCommits`: places every commit and, when `fonts` is given, draws it.
    fn draw_commits(&mut self, fonts: Option<&Fonts<'_>>) -> Result<Vec<CommitDraw>, Diagnostic> {
        let parallel = self.config.parallel_commits;
        let mut pos = if self.dir.vertical() {
            DEFAULT_POS
        } else {
            0.0
        };
        let mut sorted = self.model.commits_by_seq();
        if self.dir == Direction::Bt {
            if parallel {
                self.set_parallel_bt_pos(&sorted, pos)?;
            }
            sorted.reverse();
        }
        let mut drawn = Vec::new();
        for c in sorted {
            if parallel {
                pos = self.calculate_position(c);
            }
            let cp = self.commit_position(c, pos, parallel)?;
            if let Some(fonts) = fonts {
                drawn.push(self.draw_commit(c, &cp, pos, fonts)?);
            }
            let p = if self.dir.vertical() {
                Pos {
                    x: cp.x,
                    y: cp.pos_with_offset,
                }
            } else {
                Pos {
                    x: cp.pos_with_offset,
                    y: cp.y,
                }
            };
            self.commit_pos.insert(c.id.clone(), p);
            pos = if self.dir == Direction::Bt && parallel {
                pos + COMMIT_STEP
            } else {
                pos + COMMIT_STEP + LAYOUT_OFFSET
            };
            if pos > self.max_pos {
                self.max_pos = pos;
            }
        }
        Ok(drawn)
    }

    fn draw_commit(
        &self,
        c: &Commit,
        cp: &CommitPosition,
        pos: f64,
        fonts: &Fonts<'_>,
    ) -> Result<CommitDraw, Diagnostic> {
        let symbol = c.symbol();
        let color = color_index(self.branch(&c.branch)?.1, COMMIT_COLORS);
        let (x, y) = (cp.x, cp.y);
        let mut bullets = Vec::new();
        let mut push = |part, shape| bullets.push(Bullet { part, shape });
        match symbol {
            CommitType::Highlight => {
                push(
                    Part::HighlightOuter,
                    Shape::Rect(Rect {
                        x: x - 10.0 + 3.0,
                        y: y - 10.0 + 3.0,
                        width: 14.0,
                        height: 14.0,
                    }),
                );
                push(
                    Part::HighlightInner,
                    Shape::Rect(Rect {
                        x: x - 6.0 + 2.0,
                        y: y - 6.0 + 2.0,
                        width: 8.0,
                        height: 8.0,
                    }),
                );
            }
            CommitType::CherryPick => {
                push(Part::CherryBody, Shape::Circle(x, y, 7.0));
                push(Part::CherryMark, Shape::Circle(x - 3.0, y + 2.0, 2.5));
                push(Part::CherryMark, Shape::Circle(x + 3.0, y + 2.0, 2.5));
                push(
                    Part::CherryMark,
                    Shape::Line([x + 3.0, y + 1.0, x, y - 5.0]),
                );
                push(
                    Part::CherryMark,
                    Shape::Line([x - 3.0, y + 1.0, x, y - 5.0]),
                );
            }
            _ => {
                push(Part::Dot, Shape::Circle(x, y, 7.0));
                if symbol == CommitType::Merge {
                    push(Part::MergeDot, Shape::Circle(x, y, 5.0));
                }
                if symbol == CommitType::Reverse {
                    let k = 4.0;
                    push(
                        Part::Cross,
                        Shape::Path(format!(
                            "M {},{}L{},{}M{},{}L{},{}",
                            js(x - k),
                            js(y - k),
                            js(x + k),
                            js(y + k),
                            js(x - k),
                            js(y + k),
                            js(x + k),
                            js(y - k)
                        )),
                    );
                }
            }
        }
        let vertical = self.dir.vertical();
        let show_label = c.kind != CommitType::CherryPick
            && ((c.custom_id && c.kind == CommitType::Merge) || c.kind != CommitType::Merge)
            && self.config.show_commit_label;
        let label = show_label.then(|| {
            let (w, h) = fonts.line_box(&c.id, LABEL_SIZE);
            let mut label = CommitLabel {
                transform: None,
                bkg: Rect {
                    x: cp.pos_with_offset - w / 2.0 - PY,
                    y: y + 13.5,
                    width: w + 2.0 * PY,
                    height: h + 2.0 * PY,
                },
                bkg_transform: None,
                at: (pos, y + 25.0),
                text_transform: None,
            };
            if vertical {
                label.bkg.x = x - (w + 4.0 * PX + 5.0);
                label.bkg.y = y - 12.0;
                label.at = (x - (w + 4.0 * PX), y + h - 12.0);
            } else {
                label.at.0 = cp.pos_with_offset - w / 2.0;
            }
            if self.config.rotate_commit_label {
                if vertical {
                    let t = Transform::rotate(-45.0, x, y);
                    label.text_transform = Some(t);
                    label.bkg_transform = Some(t);
                } else {
                    let rx = -7.5 - (w + 10.0) / 25.0 * 9.5;
                    let ry = 10.0 + w / 25.0 * 8.5;
                    label.transform = Some(Transform {
                        translate: Some((rx, ry)),
                        rotate: Some((-45.0, pos, y)),
                    });
                }
            }
            label
        });
        let mut tags = Vec::new();
        if !c.tags.is_empty() {
            let mut sizes = Vec::new();
            let mut y_offset = 0.0;
            let (mut max_w, mut max_h) = (0.0f64, 0.0f64);
            for t in c.tags.iter().rev() {
                let (w, h) = fonts.line_box(t, LABEL_SIZE);
                max_w = max_w.max(w);
                max_h = max_h.max(h);
                sizes.push((t, w, y_offset));
                y_offset += 20.0;
            }
            for (text, w, yo) in sizes {
                let h2 = max_h / 2.0;
                let ly = y - 19.2 - yo;
                let pw = cp.pos_with_offset;
                let mut tag = Tag {
                    text: text.clone(),
                    points: [
                        (pos - max_w / 2.0 - PX / 2.0, ly + PY),
                        (pos - max_w / 2.0 - PX / 2.0, ly - PY),
                        (pw - max_w / 2.0 - PX, ly - h2 - PY),
                        (pw + max_w / 2.0 + PX, ly - h2 - PY),
                        (pw + max_w / 2.0 + PX, ly + h2 + PY),
                        (pw - max_w / 2.0 - PX, ly + h2 + PY),
                    ],
                    hole: (pos - max_w / 2.0 + PX / 2.0, ly),
                    at: (pw - w / 2.0, y - 16.0 - yo),
                    transform: None,
                    text_transform: None,
                };
                if vertical {
                    let yo2 = pos + yo;
                    tag.points = [
                        (x, yo2 + 2.0),
                        (x, yo2 - 2.0),
                        (x + LAYOUT_OFFSET, yo2 - h2 - 2.0),
                        (x + LAYOUT_OFFSET + max_w + 4.0, yo2 - h2 - 2.0),
                        (x + LAYOUT_OFFSET + max_w + 4.0, yo2 + h2 + 2.0),
                        (x + LAYOUT_OFFSET, yo2 + h2 + 2.0),
                    ];
                    let t = Transform {
                        translate: Some((12.0, 12.0)),
                        rotate: Some((45.0, x, pos)),
                    };
                    tag.transform = Some(t);
                    tag.hole = (x + PX / 2.0, yo2);
                    tag.at = (x + 5.0, yo2 + 3.0);
                    tag.text_transform = Some(Transform {
                        translate: Some((14.0, 14.0)),
                        rotate: Some((45.0, x, pos)),
                    });
                }
                tags.push(tag);
            }
        }
        Ok(CommitDraw {
            id: c.id.clone(),
            symbol,
            color,
            at: (x, y),
            bullets,
            label,
            tags,
        })
    }

    /// `drawBranches`.
    fn draw_branches(&mut self, fonts: &Fonts<'_>) -> Result<Vec<BranchDraw>, Diagnostic> {
        let rotate = self.config.rotate_commit_label;
        let mut out = Vec::new();
        for (i, b) in self.model.ordered_branches().into_iter().enumerate() {
            let color = color_index(i, BRANCH_COLORS);
            let pos = self.branch(&b.name)?.0;
            let spine = if self.dir.vertical() {
                pos
            } else {
                pos + BRANCH_LABEL_PADDING_Y / 2.0 + 1.0
            };
            let line = match self.dir {
                Direction::Lr => [0.0, spine, self.max_pos, spine],
                Direction::Tb => [pos, DEFAULT_POS, pos, self.max_pos],
                Direction::Bt => [pos, self.max_pos, pos, DEFAULT_POS],
            };
            self.lanes.push(spine);
            let rows = label_rows(&b.name);
            let bb = fonts.label_box(&rows);
            let (w, h) = (bb[2] - bb[0], bb[3] - bb[1]);
            let shift = if rotate { 30.0 } else { 0.0 };
            let mut bkg = Rect {
                x: -w - 4.0 - shift,
                y: -h / 2.0 + 10.0,
                width: w + 18.0 + BRANCH_LABEL_PADDING_X,
                height: h + 4.0 + BRANCH_LABEL_PADDING_Y,
            };
            let mut label_at = (
                -w - 14.0 - shift + BRANCH_LABEL_PADDING_X / 2.0,
                spine - h / 2.0 - 2.0,
            );
            let bkg_transform = match self.dir {
                Direction::Tb => {
                    bkg.x = pos - w / 2.0 - 10.0;
                    bkg.y = 0.0;
                    label_at = (pos - w / 2.0 - 5.0, -BRANCH_LABEL_PADDING_Y * 2.0 + 7.0);
                    Transform::translate(
                        -BRANCH_LABEL_PADDING_X / 2.0 - 3.0,
                        -BRANCH_LABEL_PADDING_Y - 10.0,
                    )
                }
                Direction::Bt => {
                    bkg.x = pos - w / 2.0 - 10.0;
                    bkg.y = self.max_pos;
                    label_at = (
                        pos - w / 2.0 - 5.0,
                        self.max_pos + BRANCH_LABEL_PADDING_Y * 2.0 + 4.0,
                    );
                    Transform::translate(
                        -BRANCH_LABEL_PADDING_X / 2.0 - 3.0,
                        BRANCH_LABEL_PADDING_Y + 10.0,
                    )
                }
                Direction::Lr => {
                    Transform::translate(-19.0, spine - 12.0 - BRANCH_LABEL_PADDING_Y / 2.0)
                }
            };
            out.push(BranchDraw {
                name: b.name.clone(),
                color,
                line,
                bkg,
                bkg_transform,
                label_at,
                rows,
            });
        }
        Ok(out)
    }

    /// `findLane`.
    fn find_lane(&mut self, y1: f64, y2: f64, depth: u32) -> f64 {
        let candidate = y1 + (y1 - y2).abs() / 2.0;
        if depth > 5 {
            return candidate;
        }
        if self.lanes.iter().all(|l| (l - candidate).abs() >= 10.0) {
            self.lanes.push(candidate);
            return candidate;
        }
        let diff = (y1 - y2).abs();
        self.find_lane(y1, y2 - diff / 5.0, depth + 1)
    }

    /// `drawArrows`.
    fn draw_arrows(&mut self, by_seq: &[(usize, &'a str)]) -> Result<Vec<Arrow>, Diagnostic> {
        let mut out = Vec::new();
        for b in &self.model.commits {
            for p in &b.parents {
                let a = self.commit(p);
                out.push(self.draw_arrow(a, b, by_seq)?);
            }
        }
        Ok(out)
    }

    /// `drawArrow`.
    fn draw_arrow(
        &mut self,
        a: &Commit,
        b: &Commit,
        by_seq: &[(usize, &'a str)],
    ) -> Result<Arrow, Diagnostic> {
        let missing = || {
            layout_error(format!(
                "Commit positions not found for commits {} and {}",
                a.id, b.id
            ))
        };
        let p1 = *self.commit_pos.get(&a.id).ok_or_else(missing)?;
        let p2 = *self.commit_pos.get(&b.id).ok_or_else(missing)?;
        let vertical = self.dir.vertical();
        // `shouldRerouteArrow`: a commit between them on the branch the curve goes to.
        let b_furthest = if vertical { p1.x < p2.x } else { p1.y < p2.y };
        let curve_branch = if b_furthest { &b.branch } else { &a.branch };
        let lo = by_seq.partition_point(|&(s, _)| s <= a.seq);
        let reroute = by_seq[lo..]
            .iter()
            .take_while(|&&(s, _)| s < b.seq)
            .any(|&(_, br)| br == curve_branch);
        let index = |name: &str| self.branch_pos.get(name).map_or(0, |p| p.1);
        let (a_index, b_index) = (index(&a.branch), index(&b.branch));
        let merge_cond =
            b.kind == CommitType::Merge && b.parents.first().is_none_or(|p| *p != a.id);
        let mut color = if merge_cond { a_index } else { b_index };
        let n = |v: f64| js(v);
        let d = if reroute {
            let (arc, arc2, r, o) = ("A 10 10, 0, 0, 0,", "A 10 10, 0, 0, 1,", 10.0, 10.0);
            let line_y = if p1.y < p2.y {
                self.find_lane(p1.y, p2.y, 0)
            } else {
                self.find_lane(p2.y, p1.y, 0)
            };
            let line_x = if p1.x < p2.x {
                self.find_lane(p1.x, p2.x, 0)
            } else {
                self.find_lane(p2.x, p1.x, 0)
            };
            match self.dir {
                Direction::Tb => {
                    if p1.x < p2.x {
                        format!(
                            "M {} {} L {} {} {arc2} {} {} L {} {} {arc} {} {} L {} {}",
                            n(p1.x),
                            n(p1.y),
                            n(line_x - r),
                            n(p1.y),
                            n(line_x),
                            n(p1.y + o),
                            n(line_x),
                            n(p2.y - r),
                            n(line_x + o),
                            n(p2.y),
                            n(p2.x),
                            n(p2.y)
                        )
                    } else {
                        color = a_index;
                        format!(
                            "M {} {} L {} {} {arc} {} {} L {} {} {arc2} {} {} L {} {}",
                            n(p1.x),
                            n(p1.y),
                            n(line_x + r),
                            n(p1.y),
                            n(line_x),
                            n(p1.y + o),
                            n(line_x),
                            n(p2.y - r),
                            n(line_x - o),
                            n(p2.y),
                            n(p2.x),
                            n(p2.y)
                        )
                    }
                }
                Direction::Bt => {
                    if p1.x < p2.x {
                        format!(
                            "M {} {} L {} {} {arc} {} {} L {} {} {arc2} {} {} L {} {}",
                            n(p1.x),
                            n(p1.y),
                            n(line_x - r),
                            n(p1.y),
                            n(line_x),
                            n(p1.y - o),
                            n(line_x),
                            n(p2.y + r),
                            n(line_x + o),
                            n(p2.y),
                            n(p2.x),
                            n(p2.y)
                        )
                    } else {
                        color = a_index;
                        format!(
                            "M {} {} L {} {} {arc2} {} {} L {} {} {arc} {} {} L {} {}",
                            n(p1.x),
                            n(p1.y),
                            n(line_x + r),
                            n(p1.y),
                            n(line_x),
                            n(p1.y - o),
                            n(line_x),
                            n(p2.y + r),
                            n(line_x - o),
                            n(p2.y),
                            n(p2.x),
                            n(p2.y)
                        )
                    }
                }
                Direction::Lr => {
                    if p1.y < p2.y {
                        format!(
                            "M {} {} L {} {} {arc} {} {} L {} {} {arc2} {} {} L {} {}",
                            n(p1.x),
                            n(p1.y),
                            n(p1.x),
                            n(line_y - r),
                            n(p1.x + o),
                            n(line_y),
                            n(p2.x - r),
                            n(line_y),
                            n(p2.x),
                            n(line_y + o),
                            n(p2.x),
                            n(p2.y)
                        )
                    } else {
                        color = a_index;
                        format!(
                            "M {} {} L {} {} {arc2} {} {} L {} {} {arc} {} {} L {} {}",
                            n(p1.x),
                            n(p1.y),
                            n(p1.x),
                            n(line_y + r),
                            n(p1.x + o),
                            n(line_y),
                            n(p2.x - r),
                            n(line_y),
                            n(p2.x),
                            n(line_y - o),
                            n(p2.x),
                            n(p2.y)
                        )
                    }
                }
            }
        } else {
            let (arc, arc2, r, o) = ("A 20 20, 0, 0, 0,", "A 20 20, 0, 0, 1,", 20.0, 20.0);
            let straight = format!("M {} {} L {} {}", n(p1.x), n(p1.y), n(p2.x), n(p2.y));
            match self.dir {
                Direction::Tb => {
                    if p1.x < p2.x {
                        if merge_cond {
                            format!(
                                "M {} {} L {} {} {arc} {} {} L {} {}",
                                n(p1.x),
                                n(p1.y),
                                n(p1.x),
                                n(p2.y - r),
                                n(p1.x + o),
                                n(p2.y),
                                n(p2.x),
                                n(p2.y)
                            )
                        } else {
                            format!(
                                "M {} {} L {} {} {arc2} {} {} L {} {}",
                                n(p1.x),
                                n(p1.y),
                                n(p2.x - r),
                                n(p1.y),
                                n(p2.x),
                                n(p1.y + o),
                                n(p2.x),
                                n(p2.y)
                            )
                        }
                    } else if p1.x > p2.x {
                        if merge_cond {
                            format!(
                                "M {} {} L {} {} {arc2} {} {} L {} {}",
                                n(p1.x),
                                n(p1.y),
                                n(p1.x),
                                n(p2.y - r),
                                n(p1.x - o),
                                n(p2.y),
                                n(p2.x),
                                n(p2.y)
                            )
                        } else {
                            format!(
                                "M {} {} L {} {} {arc} {} {} L {} {}",
                                n(p1.x),
                                n(p1.y),
                                n(p2.x + r),
                                n(p1.y),
                                n(p2.x),
                                n(p1.y + o),
                                n(p2.x),
                                n(p2.y)
                            )
                        }
                    } else if p1.x == p2.x {
                        straight
                    } else {
                        return Err(layout_error("Line definition not found"));
                    }
                }
                Direction::Bt => {
                    if p1.x < p2.x {
                        if merge_cond {
                            format!(
                                "M {} {} L {} {} {arc2} {} {} L {} {}",
                                n(p1.x),
                                n(p1.y),
                                n(p1.x),
                                n(p2.y + r),
                                n(p1.x + o),
                                n(p2.y),
                                n(p2.x),
                                n(p2.y)
                            )
                        } else {
                            format!(
                                "M {} {} L {} {} {arc} {} {} L {} {}",
                                n(p1.x),
                                n(p1.y),
                                n(p2.x - r),
                                n(p1.y),
                                n(p2.x),
                                n(p1.y - o),
                                n(p2.x),
                                n(p2.y)
                            )
                        }
                    } else if p1.x > p2.x {
                        if merge_cond {
                            format!(
                                "M {} {} L {} {} {arc} {} {} L {} {}",
                                n(p1.x),
                                n(p1.y),
                                n(p1.x),
                                n(p2.y + r),
                                n(p1.x - o),
                                n(p2.y),
                                n(p2.x),
                                n(p2.y)
                            )
                        } else {
                            format!(
                                "M {} {} L {} {} {arc2} {} {} L {} {}",
                                n(p1.x),
                                n(p1.y),
                                n(p2.x + r),
                                n(p1.y),
                                n(p2.x),
                                n(p1.y - o),
                                n(p2.x),
                                n(p2.y)
                            )
                        }
                    } else if p1.x == p2.x {
                        straight
                    } else {
                        return Err(layout_error("Line definition not found"));
                    }
                }
                Direction::Lr => {
                    if p1.y < p2.y {
                        if merge_cond {
                            format!(
                                "M {} {} L {} {} {arc2} {} {} L {} {}",
                                n(p1.x),
                                n(p1.y),
                                n(p2.x - r),
                                n(p1.y),
                                n(p2.x),
                                n(p1.y + o),
                                n(p2.x),
                                n(p2.y)
                            )
                        } else {
                            format!(
                                "M {} {} L {} {} {arc} {} {} L {} {}",
                                n(p1.x),
                                n(p1.y),
                                n(p1.x),
                                n(p2.y - r),
                                n(p1.x + o),
                                n(p2.y),
                                n(p2.x),
                                n(p2.y)
                            )
                        }
                    } else if p1.y > p2.y {
                        if merge_cond {
                            format!(
                                "M {} {} L {} {} {arc} {} {} L {} {}",
                                n(p1.x),
                                n(p1.y),
                                n(p2.x - r),
                                n(p1.y),
                                n(p2.x),
                                n(p1.y - o),
                                n(p2.x),
                                n(p2.y)
                            )
                        } else {
                            format!(
                                "M {} {} L {} {} {arc2} {} {} L {} {}",
                                n(p1.x),
                                n(p1.y),
                                n(p1.x),
                                n(p2.y + r),
                                n(p1.x + o),
                                n(p2.y),
                                n(p2.x),
                                n(p2.y)
                            )
                        }
                    } else if p1.y == p2.y {
                        straight
                    } else {
                        return Err(layout_error("Line definition not found"));
                    }
                }
            }
        };
        Ok(Arrow {
            d,
            color: color_index(color, COMMIT_COLORS),
        })
    }
}

/// The points a path's commands go through (the end of each segment).
fn path_points(d: &str) -> Vec<(f64, f64)> {
    let mut nums = Vec::new();
    let mut points = Vec::new();
    let mut cmd = 'M';
    let flush = |cmd: char, nums: &mut Vec<f64>, points: &mut Vec<(f64, f64)>| {
        let step = if cmd == 'A' { 7 } else { 2 };
        for chunk in nums.chunks(step) {
            if chunk.len() == step {
                points.push((chunk[step - 2], chunk[step - 1]));
            }
        }
        nums.clear();
    };
    let mut token = String::new();
    let end_number = |token: &mut String, nums: &mut Vec<f64>| {
        if !token.is_empty() {
            nums.push(token.parse().unwrap_or(f64::NAN));
            token.clear();
        }
    };
    for c in d.chars() {
        if c.is_ascii_alphabetic() && c != 'e' {
            end_number(&mut token, &mut nums);
            flush(cmd, &mut nums, &mut points);
            cmd = c.to_ascii_uppercase();
        } else if c == ',' || c.is_whitespace() {
            end_number(&mut token, &mut nums);
        } else if c == '-' && !token.is_empty() && !token.ends_with('e') {
            end_number(&mut token, &mut nums);
            token.push(c);
        } else {
            token.push(c);
        }
    }
    end_number(&mut token, &mut nums);
    flush(cmd, &mut nums, &mut points);
    points
}

fn shape_bounds(s: &Shape) -> Option<Bounds> {
    match s {
        Shape::Rect(r) => Some(r.bounds()),
        Shape::Circle(cx, cy, r) => Some([cx - r, cy - r, cx + r, cy + r]),
        Shape::Line(l) => extent(&[(l[0], l[1]), (l[2], l[3])]),
        Shape::Path(d) => extent(&path_points(d)),
    }
}

/// The bounds of everything drawn, as the generator's `getBBox` computes them.
fn drawing_bounds(l: &GitGraphLayout, fonts: &Fonts<'_>, title: Option<&str>) -> Option<Bounds> {
    let mut acc: Option<Bounds> = None;
    let mut add = |b: Bounds| acc = Some(union(acc, b));
    for b in &l.branches {
        add(extent(&[(b.line[0], b.line[1]), (b.line[2], b.line[3])]).expect("two points"));
        add(transformed(b.bkg.bounds(), Some(&b.bkg_transform)));
        add(transformed(
            fonts.label_box(&b.rows),
            Some(&Transform::translate(b.label_at.0, b.label_at.1)),
        ));
    }
    for a in &l.arrows {
        if let Some(b) = extent(&path_points(&a.d)) {
            add(b);
        }
    }
    for c in &l.commits {
        for s in &c.bullets {
            if let Some(b) = shape_bounds(&s.shape) {
                add(b);
            }
        }
    }
    for c in &l.commits {
        if let Some(lb) = &c.label {
            let text = fonts.text_box(
                std::slice::from_ref(&c.id),
                LABEL_SIZE,
                lb.at.0,
                lb.at.1,
                false,
            );
            let inner = union(
                Some(transformed(lb.bkg.bounds(), lb.bkg_transform.as_ref())),
                transformed(text, lb.text_transform.as_ref()),
            );
            add(transformed(inner, lb.transform.as_ref()));
        }
        for t in &c.tags {
            add(transformed(
                extent(&t.points).expect("six points"),
                t.transform.as_ref(),
            ));
            add(transformed(
                [
                    t.hole.0 - 1.5,
                    t.hole.1 - 1.5,
                    t.hole.0 + 1.5,
                    t.hole.1 + 1.5,
                ],
                t.transform.as_ref(),
            ));
            let text = fonts.text_box(
                std::slice::from_ref(&t.text),
                LABEL_SIZE,
                t.at.0,
                t.at.1,
                false,
            );
            add(transformed(text, t.text_transform.as_ref()));
        }
    }
    if let (Some(title), Some((x, y))) = (title, l.title) {
        add(fonts.text_box(&[title.to_owned()], TITLE_SIZE, x, y, true));
    }
    acc
}

/// Lays out a parsed graph. Errors where v12's renderer throws.
pub fn layout_gitgraph(
    model: &GitGraphModel,
    config: &GitGraphConfig,
    fonts: &Fonts<'_>,
) -> Result<GitGraphLayout, Diagnostic> {
    let mut st = State {
        model,
        config,
        dir: model.direction,
        index: model
            .commits
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id.as_str(), i))
            .collect(),
        branch_pos: HashMap::new(),
        commit_pos: HashMap::new(),
        lanes: Vec::new(),
        max_pos: 0.0,
    };
    // `setBranchPosition`.
    let mut pos = 0.0;
    for (i, b) in model.ordered_branches().into_iter().enumerate() {
        let bb = fonts.label_box(&label_rows(&b.name));
        st.branch_pos.insert(b.name.as_str(), (pos, i));
        pos +=
            50.0 + if config.rotate_commit_label {
                40.0
            } else {
                0.0
            } + if st.dir.vertical() {
                (bb[2] - bb[0]) / 2.0
            } else {
                0.0
            };
    }
    st.draw_commits(None)?;
    let branches = if config.show_branches {
        st.draw_branches(fonts)?
    } else {
        Vec::new()
    };
    let mut by_seq: Vec<(usize, &str)> = model
        .commits
        .iter()
        .map(|c| (c.seq, c.branch.as_str()))
        .collect();
    by_seq.sort_by_key(|&(s, _)| s);
    let arrows = st.draw_arrows(&by_seq)?;
    let commits = st.draw_commits(Some(fonts))?;
    let mut layout = GitGraphLayout {
        branches,
        arrows,
        commits,
        title: None,
        view_box: [0.0; 4],
    };
    let title = (!model.title.is_empty()).then_some(model.title.as_str());
    if title.is_some() {
        let b = drawing_bounds(&layout, fonts, None).unwrap_or([0.0; 4]);
        layout.title = Some((b[0] + (b[2] - b[0]) / 2.0, -config.title_top_margin));
    }
    let b = drawing_bounds(&layout, fonts, title).unwrap_or([0.0; 4]);
    let pad = config.diagram_padding;
    layout.view_box = [
        b[0] - pad,
        b[1] - pad,
        b[2] - b[0] + 2.0 * pad,
        b[3] - b[1] + 2.0 * pad,
    ];
    Ok(layout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_split_like_draw_text() {
        assert_eq!(label_rows("a<br>b\\nc\n d "), ["a", "b", "c", "d"]);
        assert_eq!(label_rows("x"), ["x"]);
    }

    #[test]
    fn paths_give_their_points() {
        assert_eq!(
            path_points("M 1 2 L 3 4 A 10 10, 0, 0, 0, 5 6 L 7,8M-1,-2"),
            [(1.0, 2.0), (3.0, 4.0), (5.0, 6.0), (7.0, 8.0), (-1.0, -2.0)]
        );
    }
}
