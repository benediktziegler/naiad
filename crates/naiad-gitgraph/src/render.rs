// Ported from @mermaid-js/diagram-gitgraph 13.0.0-beta.5, `src/render/render.ts`,
// `src/render/paint.ts` and `src/render/variables.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws a laid-out git graph, in v12's order: the branches (`g.branches`), the arrows
//! (`g.commit-arrows`), the bullets (`g.commit-bullets`), the id labels and tags
//! (`g.commit-labels`), then the title.

use std::collections::HashMap;

use naiad_core::preprocess::js_trim;
use naiad_core::svg::{
    Attr, PathBuilder, Root, SvgWriter, Value, open_root, rotate, transforms, translate,
};
use naiad_core::text::{LabelBox, Run, Style};
use naiad_core::theme::Theme;

use crate::layout::{Cmd, GitLayout, PlacedCommit, Text, Transform};
use crate::model::{CommitType, GitGraphModel};

/// v12 `THEME_COLOR_LIMIT` for bullets and arrows.
const GIT_SLOTS: usize = 8;
/// v12 classic: reverse crosses 3 px wide.
const CLASSIC_CROSS_WIDTH: f64 = 3.0;
/// v12 classic: commit label backgrounds at half opacity.
const CLASSIC_LABEL_OPACITY: f64 = 0.5;
/// v12 branch lines: `2` classic.
const CLASSIC_DASH: &str = "2";
/// v12 branch lines: `4 2` with the node colours.
const NODE_DASH: &str = "4 2";
/// What a theme gives a colour variable it has no value or rule for.
const UNSET: &str = "currentColor";
/// v12's cherry-pick ink where a theme sets none.
const CHERRY_INK: &str = "#ffffff";
/// The first branch's ink, the texts' ink, and the stem of the seven label box colours
/// (`render/variables.ts`, `GIT_PAINT`).
const GIT_INK: &str = "gitInk";
const GIT_TEXT_INK: &str = "gitTextInk";
const GIT_BRANCH_LABEL_BKG: &str = "gitBranchLabelBkg";

/// v12 `drawCommitBullet`'s cherry-pick mark: two dots at (∓3, +2) from the centre and two
/// strokes from (±3, +1) up to (0, −5).
const CHERRY_DOT_X: f64 = 3.0;
const CHERRY_DOT_Y: f64 = 2.0;
const CHERRY_STEM_X: f64 = 3.0;
const CHERRY_STEM_Y: f64 = 1.0;
const CHERRY_TIP_Y: f64 = 5.0;

/// v12 `getCommitClassType`.
fn type_class(t: CommitType) -> &'static str {
    match t {
        CommitType::Normal => "commit-normal",
        CommitType::Reverse => "commit-reverse",
        CommitType::Highlight => "commit-highlight",
        CommitType::Merge => "commit-merge",
        CommitType::CherryPick => "commit-cherry-pick",
    }
}

fn num(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn st(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

fn owned(v: Option<&String>) -> Option<Value> {
    v.map(|s| Value::Str(s.clone()))
}

/// A lane's colours.
#[derive(Debug, Clone)]
struct LanePaint {
    ink: String,
    highlight: (String, String),
    /// The label box's fill, and its stroke and stroke width when it has one.
    box_fill: String,
    box_stroke: Option<String>,
    stroke_width: String,
    name: String,
}

/// The colours and paint lengths, read in upstream's order.
struct Paints {
    node_colors: bool,
    bordered: bool,
    palette_colors: bool,
    border: Vec<String>,
    /// The ink of the first branch, its bullets and arrows (`gitInk`).
    main_ink: String,
    /// The ink of the branch names and, under the node colours, the commit labels (`gitTextInk`).
    text_ink: String,
    main_bkg: String,
    stroke_width: String,
    dark: bool,
    box_outline: Option<String>,
    palettes: HashMap<&'static str, Vec<String>>,
    lanes: HashMap<usize, LanePaint>,
    inset: String,
    cross_width: Value,
    cherry_fill: String,
    cherry_ink: String,
    line_stroke: String,
    line_dash: &'static str,
    label_text: String,
    label_fill: String,
    label_opacity: Option<f64>,
    label_size: String,
    tag_fill: String,
    tag_stroke: String,
    tag_filter: Option<String>,
    tag_text: String,
    tag_hole: String,
    tag_size: String,
    box_filter: Option<String>,
    weight: Option<String>,
    title: String,
    highlight_inner: f64,
    merge_radius: f64,
    reverse_cross: f64,
    cherry_pick_dot: f64,
}

/// A colour variable, or `fallback` where the theme gives it no value.
fn color_or(theme: &Theme, name: &str, fallback: String) -> String {
    if theme.value(name) == UNSET {
        fallback
    } else {
        theme.color(name)
    }
}

impl Paints {
    /// Reads the paints in upstream's order (`paints` in `render/paint.ts`): the order is the
    /// order the root style declares the aliases in.
    fn new(theme: &Theme, titled: bool) -> Self {
        let flag = |name: &str| theme.value(name) == "true";
        let node_colors = flag("gitNodeColors");
        let palette_colors = flag("gitPaletteColors");
        let border = theme.palette("borderColorArray");
        let bordered = !border.is_empty();
        let node_border = theme.color("nodeBorder");
        // The ink of the first branch and of the texts: `nodeBorder` where the theme sets neither.
        let main_ink = color_or(theme, GIT_INK, node_border.clone());
        let text_ink = color_or(theme, GIT_TEXT_INK, node_border);
        let main_bkg = theme.color("mainBkg");
        let stroke_width = theme.length("strokeWidth");
        let box_outline = node_colors.then(|| {
            let source = if theme.value(GIT_INK) == UNSET {
                "nodeBorder"
            } else {
                GIT_INK
            };
            theme.outline(source)
        });
        let shadow = (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow"));
        let (label_text, label_fill, label_opacity) = if node_colors {
            (text_ink.clone(), "none".to_owned(), None)
        } else {
            (
                theme.color("commitLabelColor"),
                theme.color("commitLabelBackground"),
                Some(CLASSIC_LABEL_OPACITY),
            )
        };
        let (tag_fill, tag_stroke, tag_filter) = if node_colors {
            (main_bkg.clone(), main_ink.clone(), shadow.clone())
        } else {
            (
                theme.color("tagLabelBackground"),
                theme.color("tagLabelBorder"),
                None,
            )
        };
        let inset = if node_colors {
            main_bkg.clone()
        } else {
            theme.color("primaryColor")
        };
        let cross_width = if node_colors {
            Value::Str(stroke_width.clone())
        } else {
            Value::Num(CLASSIC_CROSS_WIDTH)
        };
        let cherry_fill = if node_colors {
            main_ink.clone()
        } else {
            theme.color("textColor")
        };
        let cherry_ink = color_or(theme, "gitCherryPickInk", CHERRY_INK.to_owned());
        // The fallback is read first, as upstream evaluates the argument.
        let line_color = theme.color("lineColor");
        let line_stroke = color_or(theme, "commitLineColor", line_color);
        let label_size = theme.length("commitLabelFontSize");
        let tag_text = theme.color("tagLabelColor");
        let tag_hole = theme.color("textColor");
        let tag_size = theme.length("tagLabelFontSize");
        let weight = Some(theme.value("fontWeight")).filter(|w| w != "normal" && w != "400");
        let title = if titled {
            theme.color("textColor")
        } else {
            "none".to_owned()
        };
        Self {
            node_colors,
            bordered,
            palette_colors,
            border,
            main_ink,
            text_ink,
            main_bkg,
            stroke_width,
            dark: theme.dark(),
            box_outline,
            palettes: HashMap::new(),
            lanes: HashMap::new(),
            inset,
            cross_width,
            cherry_fill,
            cherry_ink,
            line_stroke,
            line_dash: if node_colors { NODE_DASH } else { CLASSIC_DASH },
            label_text,
            label_fill,
            label_opacity,
            label_size,
            tag_fill,
            tag_stroke,
            tag_filter,
            tag_text,
            tag_hole,
            tag_size,
            box_filter: shadow,
            weight,
            title,
            highlight_inner: theme.number("gitHighlightInnerSize"),
            merge_radius: theme.number("gitMergeRadius"),
            reverse_cross: theme.number("gitReverseCrossSize"),
            cherry_pick_dot: theme.number("gitCherryPickDotRadius"),
        }
    }

    fn slot(&self, index: usize) -> usize {
        if !self.bordered {
            return index % GIT_SLOTS;
        }
        if index == 0 {
            0
        } else {
            (index - 1) % (GIT_SLOTS - 1) + 1
        }
    }

    fn at(&mut self, theme: &Theme, name: &'static str, slot: usize) -> String {
        let list = self
            .palettes
            .entry(name)
            .or_insert_with(|| theme.palette(name));
        if list.is_empty() {
            self.main_ink.clone()
        } else {
            list[slot % list.len()].clone()
        }
    }

    fn lane_of(&mut self, theme: &Theme, slot: usize) -> LanePaint {
        // Slot 0 takes the node colours with the border palette and with the node colours on;
        // without the git palettes every slot does.
        let plain = if self.bordered {
            slot == 0
        } else {
            !self.palette_colors || (self.node_colors && slot == 0)
        };
        let sw = self.stroke_width.clone();
        if plain {
            return LanePaint {
                ink: self.main_ink.clone(),
                highlight: (
                    if self.bordered {
                        self.main_bkg.clone()
                    } else {
                        self.main_ink.clone()
                    },
                    self.main_ink.clone(),
                ),
                box_fill: self.main_bkg.clone(),
                box_stroke: Some(
                    self.box_outline
                        .clone()
                        .unwrap_or_else(|| self.main_ink.clone()),
                ),
                stroke_width: sw,
                name: self.text_ink.clone(),
            };
        }
        if self.bordered {
            let c = self.border[slot % self.border.len()].clone();
            let fill = if self.node_colors {
                // The label box of a branch in border slot 1 to 7: `gitBranchLabelBkg<slot>`.
                let fallback = if self.dark {
                    self.main_bkg.clone()
                } else {
                    c.clone()
                };
                color_or(theme, &format!("{GIT_BRANCH_LABEL_BKG}{slot}"), fallback)
            } else {
                c.clone()
            };
            return LanePaint {
                ink: c.clone(),
                highlight: (c.clone(), c.clone()),
                box_fill: fill,
                box_stroke: Some(c),
                stroke_width: sw,
                name: self.text_ink.clone(),
            };
        }
        let ink = self.at(theme, "git", slot);
        let inv = self.at(theme, "gitInv", slot);
        let (box_fill, box_stroke) = if self.node_colors {
            (self.main_bkg.clone(), self.box_outline.clone())
        } else {
            (ink.clone(), None)
        };
        let name = self.at(theme, "gitBranchLabel", slot);
        LanePaint {
            ink,
            highlight: (inv.clone(), inv),
            box_fill,
            box_stroke,
            stroke_width: sw,
            name,
        }
    }

    fn lane(&mut self, theme: &Theme, slot: usize) -> &LanePaint {
        if !self.lanes.contains_key(&slot) {
            let p = self.lane_of(theme, slot);
            self.lanes.insert(slot, p);
        }
        &self.lanes[&slot]
    }
}

/// SVG `translate(dx, dy) rotate(angle, cx, cy)`, as v12 wrote it.
fn transform_of(t: Option<&Transform>) -> Option<Value> {
    let t = t?;
    let turn = rotate(t.angle, Some((t.cx, t.cy)));
    Some(Value::Str(if t.dx == 0.0 && t.dy == 0.0 {
        turn
    } else {
        transforms(&[&translate(t.dx, t.dy), &turn])
    }))
}

/// Plain text, left-aligned where the layout put it.
fn draw_text(w: &mut SvgWriter, t: &Text, attrs: &[Attr]) {
    let label = LabelBox {
        baselines: None,
        lines: t
            .lines
            .iter()
            .map(|text| {
                vec![Run {
                    inline: None,
                    text: text.clone(),
                    style: Style::NONE,
                    width: 0.0,
                    attrs: Default::default(),
                    link: None,
                }]
            })
            .collect(),
        indents: Vec::new(),
        widths: Vec::new(),
        width: t.width,
        height: t.height,
        line_height: t.line_height,
        baseline: t.baseline,
        left: true,
        nested_link: None,
    };
    w.label(&label, t.x + t.width / 2.0, t.y + t.height / 2.0, attrs);
}

/// `d` for an arrow's commands.
fn arrow_path(path: &[Cmd]) -> String {
    let mut b = PathBuilder::new();
    for c in path {
        b = match *c {
            Cmd::A(r, sweep, x, y) => b.arc_to(r, r, 0.0, false, sweep, x, y),
            Cmd::M(x, y) => b.move_to(x, y),
            Cmd::L(x, y) => b.line_to(x, y),
        };
    }
    b.done()
}

/// A commit id in an arrow's `data-id`: `%` and `>` percent-encoded.
fn arrow_end(id: &str) -> String {
    id.replace('%', "%25").replace('>', "%3E")
}

struct Scene<'a> {
    w: SvgWriter,
    model: &'a GitGraphModel,
    layout: &'a GitLayout,
    paint: Paints,
    slots: Vec<usize>,
    /// Each lane's colours (its slot's).
    lane_paints: Vec<LanePaint>,
}

/// Writes the whole `<svg>` document for a laid-out git graph.
pub fn render_git_graph(
    model: &GitGraphModel,
    layout: &GitLayout,
    theme: &Theme,
    use_max_width: bool,
    id: &str,
) -> String {
    let mut paint = Paints::new(theme, layout.title.is_some());
    let slots: Vec<usize> = layout.lanes.iter().map(|l| paint.slot(l.index)).collect();
    let lane_paints = slots
        .iter()
        .map(|&s| paint.lane(theme, s).clone())
        .collect();
    // Read before the root style is written, so it declares their aliases.
    let font_family = theme.font();
    let font_size = theme.length("fontSize");
    let b = layout.bounds;
    let width = b.width.ceil().max(1.0);
    let height = b.height.ceil().max(1.0);
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-gitGraph",
            roledescription: "gitGraph",
            view_box: [b.x, b.y, width, height],
            use_max_width,
            id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme,
            font_family: &font_family,
            font_size: Some(&font_size),
        },
    );
    let mut s = Scene {
        w,
        model,
        layout,
        paint,
        slots,
        lane_paints,
    };
    s.lanes();
    s.arrows();
    s.bullets();
    s.labels();
    s.title();
    s.w.close();
    s.w.finish()
}

impl Scene<'_> {
    /// v12 `drawBranches`: per lane its dashed line, the name's box and the name.
    fn lanes(&mut self) {
        self.w.open("g", &[("class", st("branches"))]);
        for lane in &self.layout.lanes {
            let slot = self.slots[lane.index];
            let branch = &self.model.branches[lane.index];
            self.w.open(
                "g",
                &[
                    ("class", st("branch-lane")),
                    ("data-id", st(&branch.name)),
                    ("data-ast", owned(branch.ast.as_ref())),
                ],
            );
            let p = &self.lane_paints[lane.index];
            if let Some(l) = &lane.line {
                self.w.leaf(
                    "line",
                    &[
                        ("class", Some(Value::Str(format!("branch branch{slot}")))),
                        ("x1", num(l.x1)),
                        ("y1", num(l.y1)),
                        ("x2", num(l.x2)),
                        ("y2", num(l.y2)),
                        ("stroke", st(&self.paint.line_stroke)),
                        ("stroke-width", num(self.layout.line_width)),
                        ("stroke-dasharray", st(self.paint.line_dash)),
                    ],
                );
            }
            if let Some(label) = &lane.label {
                let r = label.rect;
                // `radius || undefined`: no corner attributes for 0 or NaN.
                let radius = (label.radius != 0.0 && !label.radius.is_nan())
                    .then_some(Value::Num(label.radius));
                self.w.leaf(
                    "rect",
                    &[
                        (
                            "class",
                            Some(Value::Str(format!("branchLabelBkg label{slot}"))),
                        ),
                        ("x", num(r.x)),
                        ("y", num(r.y)),
                        ("width", num(r.width)),
                        ("height", num(r.height)),
                        ("rx", radius.clone()),
                        ("ry", radius),
                        ("fill", st(&p.box_fill)),
                        ("stroke", owned(p.box_stroke.as_ref())),
                        (
                            "stroke-width",
                            p.box_stroke
                                .as_ref()
                                .map(|_| Value::Str(p.stroke_width.clone())),
                        ),
                        ("filter", owned(self.paint.box_filter.as_ref())),
                    ],
                );
                self.w.open("g", &[("class", st("branchLabel"))]);
                draw_text(
                    &mut self.w,
                    &label.text,
                    &[
                        (
                            "class",
                            Some(Value::Str(format!("label branch-label{slot}"))),
                        ),
                        ("fill", st(&p.name)),
                        ("font-weight", owned(self.paint.weight.as_ref())),
                    ],
                );
                self.w.close();
            }
            self.w.close();
        }
        self.w.close();
    }

    /// v12 `drawArrows`: one per parent, in its lane's colour, round caps.
    fn arrows(&mut self) {
        self.w.open("g", &[("class", st("commit-arrows"))]);
        for a in &self.layout.arrows {
            let slot = self.slots[a.lane];
            let ink = &self.lane_paints[a.lane].ink;
            let commits = &self.model.commits;
            let data = format!(
                "{}>{}",
                arrow_end(&commits[a.from].id),
                arrow_end(&commits[a.to].id)
            );
            self.w.leaf(
                "path",
                &[
                    ("class", Some(Value::Str(format!("arrow arrow{slot}")))),
                    ("data-id", Some(Value::Str(data))),
                    ("d", Some(Value::Str(arrow_path(&a.path)))),
                    ("fill", st("none")),
                    ("stroke", st(ink)),
                    ("stroke-width", num(self.layout.arrow_width)),
                    ("stroke-linecap", st("round")),
                ],
            );
        }
        self.w.close();
    }

    /// v12 `drawCommitBullet`, one group per commit.
    fn bullets(&mut self) {
        self.w.open("g", &[("class", st("commit-bullets"))]);
        for c in &self.layout.commits {
            let commit = &self.model.commits[c.commit];
            self.w.open(
                "g",
                &[
                    (
                        "class",
                        Some(Value::Str(format!(
                            "commit-bullet {}",
                            type_class(c.symbol)
                        ))),
                    ),
                    ("data-id", st(&commit.id)),
                    ("data-ast", st(&commit.ast)),
                ],
            );
            self.bullet(c);
            self.w.close();
        }
        self.w.close();
    }

    fn bullet(&mut self, c: &PlacedCommit) {
        let slot = self.slots[c.lane];
        let p = &self.lane_paints[c.lane];
        let paint = &self.paint;
        let w = &mut self.w;
        let class = type_class(c.symbol);
        let (x, y, r) = (c.at.x, c.at.y, c.radius);
        let cls = |s: String| Some(Value::Str(s));
        match c.symbol {
            CommitType::Highlight => {
                w.leaf(
                    "rect",
                    &[
                        (
                            "class",
                            cls(format!("commit commit-highlight{slot} {class}-outer")),
                        ),
                        ("x", num(x - r)),
                        ("y", num(y - r)),
                        ("width", num(2.0 * r)),
                        ("height", num(2.0 * r)),
                        ("fill", st(&p.highlight.0)),
                        ("stroke", st(&p.highlight.1)),
                    ],
                );
                let s = paint.highlight_inner;
                w.leaf(
                    "rect",
                    &[
                        ("class", cls(format!("commit commit{slot} {class}-inner"))),
                        ("x", num(x - s / 2.0)),
                        ("y", num(y - s / 2.0)),
                        ("width", num(s)),
                        ("height", num(s)),
                        ("fill", st(&paint.inset)),
                        ("stroke", st(&paint.inset)),
                    ],
                );
            }
            CommitType::CherryPick => {
                let ink = &paint.cherry_ink;
                w.leaf(
                    "circle",
                    &[
                        ("class", cls(format!("commit {class}"))),
                        ("cx", num(x)),
                        ("cy", num(y)),
                        ("r", num(r)),
                        ("fill", st(&paint.cherry_fill)),
                    ],
                );
                for side in [-1.0, 1.0] {
                    w.leaf(
                        "circle",
                        &[
                            ("class", cls(format!("commit {class}"))),
                            ("cx", num(x + side * CHERRY_DOT_X)),
                            ("cy", num(y + CHERRY_DOT_Y)),
                            ("r", num(paint.cherry_pick_dot)),
                            ("fill", st(ink)),
                        ],
                    );
                }
                for side in [1.0, -1.0] {
                    w.leaf(
                        "line",
                        &[
                            ("class", cls(format!("commit {class}"))),
                            ("x1", num(x + side * CHERRY_STEM_X)),
                            ("y1", num(y + CHERRY_STEM_Y)),
                            ("x2", num(x)),
                            ("y2", num(y - CHERRY_TIP_Y)),
                            ("stroke", st(ink)),
                        ],
                    );
                }
            }
            _ => {
                w.leaf(
                    "circle",
                    &[
                        ("class", cls(format!("commit commit{slot}"))),
                        ("cx", num(x)),
                        ("cy", num(y)),
                        ("r", num(r)),
                        ("fill", st(&p.ink)),
                        ("stroke", st(&p.ink)),
                    ],
                );
                if c.symbol == CommitType::Merge {
                    w.leaf(
                        "circle",
                        &[
                            ("class", cls(format!("commit {class} commit{slot}"))),
                            ("cx", num(x)),
                            ("cy", num(y)),
                            ("r", num(paint.merge_radius)),
                            ("fill", st(&paint.inset)),
                            ("stroke", st(&paint.inset)),
                        ],
                    );
                } else if c.symbol == CommitType::Reverse {
                    let k = paint.reverse_cross;
                    let d = PathBuilder::new()
                        .move_to(x - k, y - k)
                        .line_to(x + k, y + k)
                        .move_to(x - k, y + k)
                        .line_to(x + k, y - k)
                        .done();
                    w.leaf(
                        "path",
                        &[
                            ("class", cls(format!("commit {class} commit{slot}"))),
                            ("d", Some(Value::Str(d))),
                            ("fill", st("none")),
                            ("stroke", st(&paint.inset)),
                            ("stroke-width", Some(paint.cross_width.clone())),
                        ],
                    );
                }
            }
        }
    }

    /// v12 `drawCommitLabel` and `drawCommitTags`: ids in their boxes, tags as flags.
    fn labels(&mut self) {
        let paint = &self.paint;
        let w = &mut self.w;
        w.open("g", &[("class", st("commit-labels"))]);
        for c in &self.layout.commits {
            let id = &self.model.commits[c.commit].id;
            if let Some(l) = &c.label {
                w.open(
                    "g",
                    &[
                        ("data-id", st(id)),
                        ("transform", transform_of(l.transform.as_ref())),
                    ],
                );
                let r = l.rect;
                w.leaf(
                    "rect",
                    &[
                        ("class", st("commit-label-bkg")),
                        ("x", num(r.x)),
                        ("y", num(r.y)),
                        ("width", num(r.width)),
                        ("height", num(r.height)),
                        ("fill", st(&paint.label_fill)),
                        ("opacity", paint.label_opacity.map(Value::Num)),
                    ],
                );
                draw_text(
                    w,
                    &l.text,
                    &[
                        ("class", st("commit-label")),
                        ("fill", st(&paint.label_text)),
                        ("font-size", st(&paint.label_size)),
                        ("font-weight", owned(paint.weight.as_ref())),
                    ],
                );
                w.close();
            }
            for t in &c.tags {
                let transform = transform_of(t.transform.as_ref());
                w.leaf(
                    "polygon",
                    &[
                        ("class", st("tag-label-bkg")),
                        ("data-id", st(id)),
                        (
                            "points",
                            Some(Value::Points(
                                t.points.iter().flat_map(|p| [p.x, p.y]).collect(),
                            )),
                        ),
                        ("fill", st(&paint.tag_fill)),
                        ("stroke", st(&paint.tag_stroke)),
                        ("filter", owned(paint.tag_filter.as_ref())),
                        ("transform", transform.clone()),
                    ],
                );
                w.leaf(
                    "circle",
                    &[
                        ("class", st("tag-hole")),
                        ("data-id", st(id)),
                        ("cx", num(t.hole.x)),
                        ("cy", num(t.hole.y)),
                        ("r", num(t.hole_r)),
                        ("fill", st(&paint.tag_hole)),
                        ("transform", transform),
                    ],
                );
                draw_text(
                    w,
                    &t.text,
                    &[
                        ("class", st("tag-label")),
                        ("data-id", st(id)),
                        ("fill", st(&paint.tag_text)),
                        ("font-size", st(&paint.tag_size)),
                        ("transform", transform_of(t.text_transform.as_ref())),
                    ],
                );
            }
        }
        w.close();
    }

    /// The title: v12 `insertTitle`'s `gitTitleText`, 18 px.
    fn title(&mut self) {
        let Some(t) = &self.layout.title else {
            return;
        };
        draw_text(
            &mut self.w,
            t,
            &[
                ("class", st("gitTitleText")),
                ("fill", st(&self.paint.title)),
                ("font-size", num(t.font.size)),
            ],
        );
    }
}
