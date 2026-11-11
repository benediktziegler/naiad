// Ported from @mermaid-js/diagram-ishikawa 13.0.0-alpha.1, `src/render/render.ts` and
// `src/labels.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the whole `<svg>` document for a laid-out ishikawa diagram: the spine, the head,
//! then each pair of causes with their sub-causes.

use naiad_core::preprocess::is_space;
use naiad_core::svg::{Attr, Root, SvgWriter, Value, open_root};
use naiad_core::text::{LabelBox, Run};
use naiad_core::theme::Theme;

use crate::config::IshikawaConfig;
use crate::layout::{Bone, CauseLayout, Head, IshikawaLayout, Kind, Placed, Segment, SubCause};
use crate::model::IshikawaModel;

fn num(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn st(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

/// `text` with every run of white space as one space, trimmed.
pub(crate) fn collapse(text: &str) -> String {
    text.split(is_space)
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A laid-out label as one line of plain text: its lines joined by a space, blanks collapsed.
/// `line` rewrites each line first.
pub(crate) fn plain_label(lines: &[Vec<Run>], line: impl Fn(String) -> String) -> String {
    let joined = lines
        .iter()
        .map(|runs| line(runs.iter().map(|r| r.text.as_str()).collect()))
        .collect::<Vec<_>>()
        .join(" ");
    collapse(&joined)
}

/// The front-matter `title` as one line; none when it has no text.
pub(crate) fn plain_title(title: Option<&str>) -> Option<String> {
    title.map(collapse).filter(|t| !t.is_empty())
}

/// v12 `ishikawaStyles.ts`'s colours.
struct Paint {
    line: String,
    fill: String,
    text: String,
}

struct Scene<'a> {
    w: SvgWriter,
    layout: &'a IshikawaLayout,
    model: &'a IshikawaModel,
    paint: Paint,
}

/// Writes the whole `<svg>` document for a laid-out ishikawa diagram.
pub fn render_ishikawa(
    model: &IshikawaModel,
    layout: &IshikawaLayout,
    theme: &Theme,
    config: &IshikawaConfig,
    id: &str,
) -> String {
    // Every theme variable is read before the root, so its style declares them.
    let paint = Paint {
        line: theme.color("lineColor"),
        fill: theme.color("mainBkg"),
        text: theme.color("textColor"),
    };
    let b = layout.bounds;
    let width = b.width.ceil().max(1.0);
    let height = b.height.ceil().max(1.0);
    let title = plain_title(model.title.as_deref()).or_else(|| {
        layout
            .head
            .as_ref()
            .map(|h| plain_label(&h.label.text.lines, |l| l))
    });
    let font = theme.font();
    let mut s = Scene {
        w: SvgWriter::new(),
        layout,
        model,
        paint,
    };
    open_root(
        &mut s.w,
        &Root {
            class: "mermaid-ishikawa",
            roledescription: "ishikawa",
            view_box: [b.x, b.y, width, height],
            use_max_width: config.use_max_width(),
            id,
            title: title.as_deref().unwrap_or(""),
            desc: "",
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    if let Some(head) = &layout.head {
        s.w.open("g", &[("class", st("ishikawa"))]);
        if let Some(spine) = &layout.spine {
            s.line(&spine.seg, spine.stroke, "ishikawa-spine", "effect");
        }
        s.head(head);
        for pair in &layout.pairs {
            s.w.open("g", &[("class", st("ishikawa-pair"))]);
            for cause in &pair.causes {
                s.cause(cause);
            }
            s.w.close();
        }
        s.w.close();
    }
    s.w.close();
    s.w.finish()
}

/// A sub-cause's lines right-aligned in their box, as v12's end-anchored `tspan`s.
fn end_aligned(text: &LabelBox) -> LabelBox {
    LabelBox {
        left: true,
        indents: text
            .widths
            .iter()
            .enumerate()
            .map(|(i, w)| text.indents.get(i).copied().unwrap_or(0.0) + text.width - w)
            .collect(),
        ..text.clone()
    }
}

/// A placed label, centred in its box, its lines laid out as `text`.
fn label(w: &mut SvgWriter, p: &Placed, attrs: &[Attr], text: &LabelBox) {
    w.label(
        text,
        p.rect.x + p.rect.width / 2.0,
        p.rect.y + p.rect.height / 2.0,
        attrs,
    );
}

impl Scene<'_> {
    fn ast(&self, cause: usize) -> &str {
        &self.model.causes[cause].ast
    }

    /// A spine or bone line as an edge outline.
    fn line(&mut self, l: &Segment, stroke: f64, class: &str, id: &str) {
        self.w.outline(
            "edge",
            "line",
            &[
                ("class", st(class)),
                ("data-id", st(id)),
                ("x1", num(l.x1)),
                ("y1", num(l.y1)),
                ("x2", num(l.x2)),
                ("y2", num(l.y2)),
                ("fill", st("none")),
                ("stroke", st(&self.paint.line)),
                ("stroke-width", num(stroke)),
            ],
        );
    }

    /// `g.ishikawa-head-group`: the head's outline, then its label.
    fn head(&mut self, head: &Head) {
        self.w.open(
            "g",
            &[
                ("class", st("ishikawa-head-group")),
                ("data-ast", st("effect")),
            ],
        );
        let (top, bottom, c) = (head.top, head.bottom, head.control);
        let d = naiad_core::svg::PathBuilder::new()
            .move_to(top.x, top.y)
            .line_to(bottom.x, bottom.y)
            .quad_to(c.x, c.y, top.x, top.y)
            .close()
            .done();
        self.w.outline(
            "node",
            "path",
            &[
                ("class", st("ishikawa-head")),
                ("d", Some(Value::Str(d))),
                ("fill", st(&self.paint.fill)),
                ("stroke", st(&self.paint.line)),
                ("stroke-width", num(head.stroke)),
            ],
        );
        label(
            &mut self.w,
            &head.label,
            &[
                ("class", st("ishikawa-head-label")),
                ("data-id", st("effect")),
                ("fill", st(&self.paint.text)),
                ("font-size", num(self.layout.head_font_size)),
                ("font-weight", st("600")),
            ],
            &head.label.text,
        );
        self.w.close();
    }

    /// A cause's bone and arrowhead, its boxed label, then each sub-cause.
    fn cause(&mut self, cause: &CauseLayout) {
        let ast = self.ast(cause.cause).to_owned();
        self.bone(&cause.bone, "ishikawa-branch", &ast);
        self.w.open(
            "g",
            &[
                ("class", st("ishikawa-label-group")),
                ("data-ast", st(&ast)),
            ],
        );
        let b = cause.boxed;
        self.w.outline(
            "node",
            "rect",
            &[
                ("class", st("ishikawa-label-box")),
                ("x", num(b.x)),
                ("y", num(b.y)),
                ("width", num(b.width)),
                ("height", num(b.height)),
                ("fill", st(&self.paint.fill)),
                ("stroke", st(&self.paint.line)),
                ("stroke-width", num(cause.box_stroke)),
            ],
        );
        label(
            &mut self.w,
            &cause.label,
            &[
                ("class", st("ishikawa-label cause")),
                ("data-id", st(&ast)),
                ("fill", st(&self.paint.text)),
                ("font-size", num(self.layout.label_font_size)),
            ],
            &cause.label.text,
        );
        self.w.close();
        for sub in &cause.sub_causes {
            self.sub_cause(sub);
        }
    }

    /// `g.ishikawa-sub-group`: a sub-cause's bone, arrowhead and end-anchored label.
    fn sub_cause(&mut self, sub: &SubCause) {
        let ast = self.ast(sub.cause).to_owned();
        self.w.open(
            "g",
            &[("class", st("ishikawa-sub-group")), ("data-ast", st(&ast))],
        );
        self.bone(&sub.bone, "ishikawa-sub-branch", &ast);
        let class = format!("ishikawa-label {}", sub.kind.class());
        debug_assert!(sub.kind != Kind::Cause);
        label(
            &mut self.w,
            &sub.label,
            &[
                ("class", Some(Value::Str(class))),
                ("data-id", st(&ast)),
                ("fill", st(&self.paint.text)),
                ("font-size", num(self.layout.label_font_size)),
            ],
            &end_aligned(&sub.label.text),
        );
        self.w.close();
    }

    /// A bone as an edge outline, then its arrowhead: a filled triangle.
    fn bone(&mut self, bone: &Bone, class: &str, ast: &str) {
        self.line(&bone.seg, bone.stroke, class, ast);
        let a = bone.arrow;
        // A bone of no length has no direction, so no arrowhead.
        if a.tip.x == a.left.x && a.tip.y == a.left.y {
            return;
        }
        let d = naiad_core::svg::PathBuilder::new()
            .move_to(a.tip.x, a.tip.y)
            .line_to(a.left.x, a.left.y)
            .line_to(a.right.x, a.right.y)
            .close()
            .done();
        self.w.leaf(
            "path",
            &[
                ("class", st("ishikawa-arrow")),
                ("data-id", st(ast)),
                ("d", Some(Value::Str(d))),
                ("fill", st(&self.paint.line)),
            ],
        );
    }
}
