// Ported from @mermaid-js/diagram-wardley 13.0.0-beta.5, `src/render/render.ts` and
// `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document of a laid-out Wardley map.

use naiad_core::preprocess::js_trim;
use naiad_core::svg::{Attr, PathBuilder, Root, SvgWriter, Value, open_root, rotate};
use naiad_core::text::{LabelBox, Markup, Style};
use naiad_core::theme::Theme;

use crate::layout::metrics as m;
use crate::layout::{
    Anchor, ArrowLayout, Baseline, Glyph, NodeLayout, Point, Segment, Text, WardleyLayout,
};
use crate::model::{NodeClass, WardleyModel};

fn num(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn st(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

/// Whether a text was read as plain text and laid out as at most one line of one run in the
/// font's own style: then it is written as v12 wrote it.
fn plain(t: &Text) -> bool {
    let lines = &t.label.lines;
    if t.markup != Markup::Plain || lines.len() > 1 {
        return false;
    }
    match lines.first().map(Vec::as_slice) {
        None | Some([]) => true,
        Some([run]) => {
            run.inline.is_none() && run.style == Style::NONE && run.attrs == Default::default()
        }
        Some(_) => false,
    }
}

/// v12's literals, kept: the strategy overlays, the build overlay's stroke, the market circles
/// and the (de)accelerators' fill.
const OUTSOURCE: &str = "#666";
const BUY: &str = "#ccc";
const BUILD: &str = "#eee";
const BUILD_STROKE: &str = "#000";
const WHITE: &str = "white";
/// A paint nothing drawn uses, so that its alias is not declared.
const UNUSED: &str = "currentColor";

/// Every paint the map uses.
struct Paints {
    background: String,
    axis: String,
    axis_text: String,
    grid: String,
    component_fill: String,
    component_stroke: String,
    component_label: String,
    link: String,
    evolution: String,
    annotation_stroke: String,
    annotation_text: String,
    annotation_fill: String,
}

/// The paints, read before the root is written so that it declares their aliases: only the
/// ones something drawn uses.
fn paints(theme: &Theme, l: &WardleyLayout) -> Paints {
    let read = |name: &str, used: bool| {
        if used {
            theme.color(name)
        } else {
            UNUSED.to_owned()
        }
    };
    let arrows = !l.accelerators.is_empty() || !l.deaccelerators.is_empty();
    let annotated = !l.annotations.is_empty() || l.annotations_box.is_some();
    Paints {
        background: theme.color("wardleyBackgroundColor"),
        axis: theme.color("wardleyAxisColor"),
        axis_text: theme.color("wardleyAxisTextColor"),
        grid: read("wardleyGridColor", !l.grid.is_empty()),
        component_fill: read(
            "wardleyComponentFill",
            l.nodes.iter().any(|n| n.glyph != Glyph::None),
        ),
        component_stroke: read("wardleyComponentStroke", !l.nodes.is_empty() || arrows),
        component_label: read(
            "wardleyComponentLabelColor",
            l.nodes.iter().any(|n| n.class != NodeClass::Anchor),
        ),
        link: read(
            "wardleyLinkStroke",
            !l.links.is_empty() || l.pipelines.iter().any(|p| !p.joins.is_empty()),
        ),
        evolution: read("wardleyEvolutionStroke", !l.trends.is_empty()),
        annotation_stroke: read("wardleyAnnotationStroke", annotated),
        annotation_text: read("wardleyAnnotationTextColor", annotated),
        annotation_fill: read("wardleyAnnotationFill", annotated),
    }
}

/// The writer, and the first number that is not finite in the order the SVG writes them
/// (upstream's writer throws on it).
struct Out {
    w: SvgWriter,
    bad: Option<f64>,
}

impl Out {
    fn check(&mut self, v: f64) {
        if !v.is_finite() && self.bad.is_none() {
            self.bad = Some(v);
        }
    }

    fn scan(&mut self, attrs: &[Attr]) {
        for (_, v) in attrs {
            match v {
                Some(Value::Num(n)) => self.check(*n),
                Some(Value::Nums(ns) | Value::Points(ns)) => {
                    for n in ns {
                        self.check(*n);
                    }
                }
                _ => {}
            }
        }
    }

    fn open(&mut self, tag: &'static str, attrs: &[Attr]) {
        self.scan(attrs);
        self.w.open(tag, attrs);
    }

    fn leaf(&mut self, tag: &'static str, attrs: &[Attr]) {
        self.scan(attrs);
        self.w.leaf(tag, attrs);
    }

    fn close(&mut self) {
        self.w.close();
    }

    /// A closed polygon as path data.
    fn closed(&mut self, points: &[Point]) -> String {
        let mut p = PathBuilder::new();
        for (i, q) in points.iter().enumerate() {
            self.check(q.x);
            self.check(q.y);
            p = if i == 0 {
                p.move_to(q.x, q.y)
            } else {
                p.line_to(q.x, q.y)
            };
        }
        p.close().done()
    }

    /// A placed text. One plain line is written as v12 wrote it: at its anchor, aligned and
    /// turned as v12 did. Any other text, and every text read as markdown (a markdown string,
    /// or every label under `markdownAlwaysOn`), goes through `SvgWriter::label` (#1368),
    /// left-aligned under a start anchor, the first line's box where v12's line was, and turned
    /// about the same anchor, which the `<text>` keeps as its `x` and `y`.
    fn text(&mut self, t: &Text, attrs: &[Attr]) {
        let transform = (t.rotate != 0.0).then(|| {
            for v in [t.rotate, t.at.x, t.at.y] {
                self.check(v);
            }
            Value::Str(rotate(t.rotate, Some((t.at.x, t.at.y))))
        });
        let weight = (t.font.weight == m::BOLD).then(|| "bold".into());
        if !plain(t) {
            let mut a = attrs.to_vec();
            a.extend([
                ("x", num(t.at.x)),
                ("y", num(t.at.y)),
                ("font-size", num(t.font.size)),
                ("font-weight", weight),
                ("transform", transform),
            ]);
            self.scan(&a);
            let (cx, cy) = (t.x + t.width / 2.0, t.y + t.height / 2.0);
            self.check(cx);
            self.check(cy);
            if t.anchor == Anchor::Start {
                let left = LabelBox {
                    left: true,
                    ..t.label.clone()
                };
                self.w.label(&left, cx, cy, &a);
            } else {
                self.w.label(&t.label, cx, cy, &a);
            }
            return;
        }
        let mut a = attrs.to_vec();
        a.extend([
            ("x", num(t.at.x)),
            ("y", num(t.at.y)),
            ("font-size", num(t.font.size)),
            ("font-weight", weight),
            ("text-anchor", st(t.anchor.as_str())),
            (
                "dominant-baseline",
                match t.baseline {
                    Baseline::Auto => None,
                    Baseline::Middle => st("middle"),
                    Baseline::Central => st("central"),
                },
            ),
            ("transform", transform),
        ]);
        self.open("text", &a);
        self.w.text(&t.text);
        self.close();
    }

    /// An arrowhead (v12's marker) as a filled path.
    fn head(&mut self, triangle: &[Point; 3], class: &str, ast: &str, fill: &str) {
        let d = self.closed(triangle);
        self.leaf(
            "path",
            &[
                ("class", st(class)),
                ("data-id", st(ast)),
                ("d", Some(Value::Str(d))),
                ("fill", st(fill)),
                ("stroke", st("none")),
            ],
        );
    }
}

/// A straight line's end points as `<line>` attributes.
fn ends(s: &Segment) -> [Attr; 4] {
    [
        ("x1", num(s.from.x)),
        ("y1", num(s.from.y)),
        ("x2", num(s.to.x)),
        ("y2", num(s.to.y)),
    ]
}

fn attrs<const N: usize>(head: &[Attr], tail: [Attr; N]) -> Vec<Attr> {
    let mut v = head.to_vec();
    v.extend(tail);
    v
}

/// Writes the whole `<svg>` document for a laid-out Wardley map. Fails with the first number
/// that is not finite, as upstream's writer does.
pub fn render_wardley(
    model: &WardleyModel,
    l: &WardleyLayout,
    theme: &Theme,
    use_max_width: bool,
    id: &str,
) -> Result<String, naiad_core::Error> {
    let paint = paints(theme, l);
    let mut out = Out {
        w: SvgWriter::new(),
        bad: None,
    };
    open(&mut out, model, l, theme, use_max_width, id);
    out.open("g", &[("class", st("wardley-map"))]);
    draw_frame(&mut out, model, l, &paint);
    draw_stages(&mut out, model, l, &paint);
    draw_grid(&mut out, l, &paint);
    draw_pipelines(&mut out, l, &paint);
    draw_links(&mut out, l, &paint);
    draw_trends(&mut out, l, &paint);
    if !l.nodes.is_empty() {
        out.open("g", &[("class", st("wardley-nodes"))]);
        for n in &l.nodes {
            draw_node(&mut out, n, &paint);
        }
        out.close();
    }
    draw_annotations(&mut out, l, &paint);
    if !l.notes.is_empty() {
        out.open("g", &[("class", st("wardley-notes"))]);
        for n in &l.notes {
            out.text(
                &n.label,
                &[
                    ("data-id", st(&n.ast)),
                    ("data-ast", st(&n.ast)),
                    ("fill", st(&paint.axis_text)),
                ],
            );
        }
        out.close();
    }
    draw_accelerators(&mut out, "wardley-accelerators", &l.accelerators, &paint);
    draw_accelerators(
        &mut out,
        "wardley-deaccelerators",
        &l.deaccelerators,
        &paint,
    );
    out.close();
    out.close();
    if let Some(v) = out.bad {
        return Err(naiad_core::svg::non_finite_error(v));
    }
    Ok(out.w.finish())
}

/// The `<svg>` root with its title and description.
fn open(
    out: &mut Out,
    model: &WardleyModel,
    l: &WardleyLayout,
    theme: &Theme,
    use_max_width: bool,
    id: &str,
) {
    let b = l.bounds;
    // `Math.max(1, Math.ceil(v))`: NaN stays NaN.
    let size = |v: f64| if v.is_nan() { v } else { v.ceil().max(1.0) };
    let width = size(b.width);
    let height = size(b.height);
    for v in [b.x, b.y, width, height] {
        out.check(v);
    }
    // Read before the root style is written, so it declares its alias.
    let font = theme.font();
    open_root(
        &mut out.w,
        &Root {
            class: "mermaid-wardley",
            roledescription: "wardley",
            view_box: [b.x, b.y, width, height],
            use_max_width,
            id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme,
            font_family: &font,
            font_size: None,
        },
    );
}

/// The background, the title and the axes.
fn draw_frame(out: &mut Out, model: &WardleyModel, l: &WardleyLayout, p: &Paints) {
    // The background fills the picture.
    let b = l.bounds;
    out.leaf(
        "rect",
        &[
            ("class", st("wardley-background")),
            ("x", num(b.x)),
            ("y", num(b.y)),
            ("width", num(b.width)),
            ("height", num(b.height)),
            ("fill", st(&p.background)),
        ],
    );
    if let Some(t) = &l.title {
        let ast = model.title_ast_id.as_deref().map(|a| Value::Str(a.into()));
        out.text(
            t,
            &[
                ("class", st("wardley-title")),
                ("data-id", ast.clone()),
                ("data-ast", ast),
                ("fill", st(&p.axis_text)),
            ],
        );
    }
    let a = &l.axes;
    out.open("g", &[("class", st("wardley-axes"))]);
    let axis = [
        ("stroke", st(&p.axis)),
        ("stroke-width", num(m::AXIS_STROKE)),
    ];
    out.leaf("line", &attrs(&ends(&a.x), axis.clone()));
    out.leaf("line", &attrs(&ends(&a.y), axis));
    out.text(
        &a.x_label,
        &[
            ("class", st("wardley-axis-label wardley-axis-label-x")),
            ("fill", st(&p.axis_text)),
        ],
    );
    out.text(
        &a.y_label,
        &[
            ("class", st("wardley-axis-label wardley-axis-label-y")),
            ("fill", st(&p.axis_text)),
        ],
    );
    out.close();
}

/// The stages: each divider (none before the first), then its label.
fn draw_stages(out: &mut Out, model: &WardleyModel, l: &WardleyLayout, p: &Paints) {
    let ast = model
        .evolution
        .as_ref()
        .map(|e| Value::Str(e.ast_id.clone()));
    out.open(
        "g",
        &[
            ("class", st("wardley-stages")),
            ("data-id", ast.clone()),
            ("data-ast", ast),
        ],
    );
    for s in &l.stages {
        // The dividers take the axis colour, where v12 drew `#000` in every theme.
        if let Some(d) = &s.divider {
            out.leaf(
                "line",
                &attrs(
                    &ends(d),
                    [
                        ("stroke", st(&p.axis)),
                        ("stroke-width", num(m::STAGE_STROKE)),
                        ("stroke-dasharray", st(m::STAGE_DASH)),
                        ("opacity", num(m::STAGE_OPACITY)),
                    ],
                ),
            );
        }
        out.text(
            &s.label,
            &[
                ("class", st("wardley-stage-label")),
                ("fill", st(&p.axis_text)),
            ],
        );
    }
    out.close();
}

/// The grid quarters under `showGrid`.
fn draw_grid(out: &mut Out, l: &WardleyLayout, p: &Paints) {
    if l.grid.is_empty() {
        return;
    }
    out.open("g", &[("class", st("wardley-grid"))]);
    for g in &l.grid {
        out.leaf(
            "line",
            &attrs(
                &ends(g),
                [
                    ("stroke", st(&p.grid)),
                    ("stroke-width", num(m::GRID_STROKE)),
                    ("stroke-dasharray", st(m::GRID_DASH)),
                ],
            ),
        );
    }
    out.close();
}

/// The pipeline boxes, then their dashed joins.
fn draw_pipelines(out: &mut Out, l: &WardleyLayout, p: &Paints) {
    if l.pipelines.is_empty() {
        return;
    }
    out.open("g", &[("class", st("wardley-pipelines"))]);
    for q in &l.pipelines {
        let r = q.rect;
        out.leaf(
            "rect",
            &[
                ("class", st("wardley-pipeline-box")),
                ("data-id", st(&q.ast)),
                ("data-ast", st(&q.ast)),
                ("x", num(r.x)),
                ("y", num(r.y)),
                ("width", num(r.width)),
                ("height", num(r.height)),
                ("fill", st("none")),
                ("stroke", st(&p.axis)),
                ("stroke-width", num(m::PIPELINE_STROKE)),
                ("rx", num(m::PIPELINE_RADIUS)),
                ("ry", num(m::PIPELINE_RADIUS)),
            ],
        );
    }
    out.close();
    if !l.pipelines.iter().any(|q| !q.joins.is_empty()) {
        return;
    }
    out.open("g", &[("class", st("wardley-pipeline-links"))]);
    for q in &l.pipelines {
        for j in &q.joins {
            let mut a = attrs(
                &[
                    ("class", st("wardley-pipeline-evolution-link")),
                    ("data-id", st(&q.ast)),
                ],
                ends(j),
            );
            a.extend([
                ("stroke", st(&p.link)),
                ("stroke-width", num(m::JOIN_STROKE)),
                ("stroke-dasharray", st(m::JOIN_DASH)),
            ]);
            out.leaf("line", &a);
        }
    }
    out.close();
}

/// Each link's line and heads, then the labels.
fn draw_links(out: &mut Out, l: &WardleyLayout, p: &Paints) {
    if l.links.is_empty() {
        return;
    }
    out.open("g", &[("class", st("wardley-links"))]);
    for link in &l.links {
        let class = if link.dashed {
            "wardley-link wardley-link--dashed"
        } else {
            "wardley-link"
        };
        let mut a: Vec<Attr> = vec![
            ("class", st(class)),
            ("data-id", st(&link.ast)),
            ("data-ast", st(&link.ast)),
        ];
        a.extend(ends(&link.line));
        a.extend([
            ("stroke", st(&p.link)),
            ("stroke-width", num(m::LINK_STROKE)),
        ]);
        if link.dashed {
            a.push(("stroke-dasharray", st(m::LINK_DASH)));
        }
        out.leaf("line", &a);
        for h in [&link.start_head, &link.end_head].into_iter().flatten() {
            out.head(h, "wardley-link-head", &link.ast, &p.link);
        }
    }
    for link in &l.links {
        if let Some(t) = &link.label {
            out.text(
                t,
                &[
                    ("class", st("wardley-link-label")),
                    ("data-id", st(&link.ast)),
                    ("fill", st(&p.axis_text)),
                ],
            );
        }
    }
    out.close();
}

/// Each `evolve`'s dashed line and head.
fn draw_trends(out: &mut Out, l: &WardleyLayout, p: &Paints) {
    if l.trends.is_empty() {
        return;
    }
    out.open("g", &[("class", st("wardley-trends"))]);
    for t in &l.trends {
        let mut a: Vec<Attr> = vec![
            ("class", st("wardley-trend")),
            ("data-id", st(&t.ast)),
            ("data-ast", st(&t.ast)),
        ];
        a.extend(ends(&t.line));
        a.extend([
            ("stroke", st(&p.evolution)),
            ("stroke-width", num(m::TREND_STROKE)),
            ("stroke-dasharray", st(m::TREND_DASH)),
        ]);
        out.leaf("line", &a);
        out.head(&t.head, "wardley-trend-head", &t.ast, &p.evolution);
    }
    out.close();
}

/// One node's group, its parts in v12's order: the strategy overlay, the circle, the market
/// marks, the square, the inertia bar and the label.
fn draw_node(out: &mut Out, n: &NodeLayout, p: &Paints) {
    let stroke = [
        ("stroke", st(&p.component_stroke)),
        ("stroke-width", num(m::NODE_STROKE)),
    ];
    let pt = n.point;
    out.open(
        "g",
        &[
            (
                "class",
                st(&format!("wardley-node wardley-node--{}", n.class.as_str())),
            ),
            ("data-id", st(&n.ast)),
            ("data-ast", st(&n.ast)),
        ],
    );
    if let Some((strategy, r)) = &n.overlay {
        // The build overlay is stroked black in every theme, as v12 did.
        let (class, fill, over) = match strategy.as_str() {
            "outsource" => ("wardley-outsource-overlay", OUTSOURCE, None),
            "buy" => ("wardley-buy-overlay", BUY, None),
            "build" => ("wardley-build-overlay", BUILD, Some(BUILD_STROKE)),
            _ => ("wardley-market-overlay", WHITE, None),
        };
        out.leaf(
            "circle",
            &[
                ("class", st(class)),
                ("cx", num(pt.x)),
                ("cy", num(pt.y)),
                ("r", num(*r)),
                ("fill", st(fill)),
                ("stroke", st(over.unwrap_or(&p.component_stroke))),
                ("stroke-width", num(m::NODE_STROKE)),
            ],
        );
    }
    if n.glyph == Glyph::Circle {
        out.leaf(
            "circle",
            &attrs(
                &[
                    ("cx", num(pt.x)),
                    ("cy", num(pt.y)),
                    ("r", num(n.radius)),
                    ("fill", st(&p.component_fill)),
                ],
                stroke.clone(),
            ),
        );
    }
    if let Some((dots, r)) = &n.market {
        let [a, b, c] = *dots;
        for (from, to) in [(a, b), (b, c), (c, a)] {
            out.leaf(
                "line",
                &attrs(
                    &attrs(
                        &[("class", st("wardley-market-line"))],
                        ends(&Segment { from, to }),
                    ),
                    stroke.clone(),
                ),
            );
        }
        for d in dots {
            out.leaf(
                "circle",
                &[
                    ("class", st("wardley-market-dot")),
                    ("cx", num(d.x)),
                    ("cy", num(d.y)),
                    ("r", num(*r)),
                    ("fill", st(WHITE)),
                    ("stroke", st(&p.component_stroke)),
                    ("stroke-width", num(m::DOT_STROKE)),
                ],
            );
        }
    }
    if n.glyph == Glyph::Square {
        out.leaf(
            "rect",
            &attrs(
                &[
                    ("x", num(pt.x - n.radius)),
                    ("y", num(pt.y - n.radius)),
                    ("width", num(n.radius * 2.0)),
                    ("height", num(n.radius * 2.0)),
                    ("fill", st(&p.component_fill)),
                ],
                stroke,
            ),
        );
    }
    if let Some((line, width)) = &n.inertia {
        out.leaf(
            "line",
            &attrs(
                &attrs(&[("class", st("wardley-inertia"))], ends(line)),
                [
                    ("stroke", st(&p.component_stroke)),
                    ("stroke-width", num(*width)),
                ],
            ),
        );
    }
    // An anchor's label takes the axis text colour, where v12 drew `#000` in every theme.
    let fill = if n.class == NodeClass::Anchor {
        &p.axis_text
    } else {
        &p.component_label
    };
    out.text(
        &n.label,
        &[
            ("class", st("wardley-node-label")),
            ("data-id", st(&n.ast)),
            ("fill", st(fill)),
        ],
    );
    out.close();
}

/// The annotation markers, then the annotation box. Both take the three annotation
/// variables, where v12 drew them white with the axis colours.
fn draw_annotations(out: &mut Out, l: &WardleyLayout, p: &Paints) {
    if l.annotations.is_empty() && l.annotations_box.is_none() {
        return;
    }
    out.open("g", &[("class", st("wardley-annotations"))]);
    for a in &l.annotations {
        out.open(
            "g",
            &[
                ("class", st("wardley-annotation")),
                ("data-id", st(&a.ast)),
                ("data-ast", st(&a.ast)),
            ],
        );
        out.leaf(
            "circle",
            &[
                ("cx", num(a.point.x)),
                ("cy", num(a.point.y)),
                ("r", num(a.radius)),
                ("fill", st(&p.annotation_fill)),
                ("stroke", st(&p.annotation_stroke)),
                ("stroke-width", num(m::ANNOTATION_STROKE)),
            ],
        );
        out.text(
            &a.label,
            &[("data-id", st(&a.ast)), ("fill", st(&p.annotation_text))],
        );
        out.close();
    }
    if let Some(b) = &l.annotations_box {
        out.open(
            "g",
            &[
                ("class", st("wardley-annotations-box")),
                ("data-id", st(&b.ast)),
                ("data-ast", st(&b.ast)),
            ],
        );
        let r = b.rect;
        out.leaf(
            "rect",
            &[
                ("x", num(r.x)),
                ("y", num(r.y)),
                ("width", num(r.width)),
                ("height", num(r.height)),
                ("fill", st(&p.annotation_fill)),
                ("stroke", st(&p.annotation_stroke)),
                ("stroke-width", num(m::ANNOTATION_BOX_STROKE)),
                ("rx", num(m::ANNOTATION_BOX_RADIUS)),
                ("ry", num(m::ANNOTATION_BOX_RADIUS)),
            ],
        );
        for t in &b.lines {
            out.text(t, &[("fill", st(&p.annotation_text))]);
        }
        out.close();
    }
    out.close();
}

/// The (de)accelerators: each outline, then its label.
fn draw_accelerators(out: &mut Out, class: &str, arrows: &[ArrowLayout], p: &Paints) {
    if arrows.is_empty() {
        return;
    }
    out.open("g", &[("class", st(class))]);
    for a in arrows {
        let d = out.closed(&a.outline);
        out.leaf(
            "path",
            &[
                ("data-id", st(&a.ast)),
                ("data-ast", st(&a.ast)),
                ("d", Some(Value::Str(d))),
                ("fill", st(WHITE)),
                ("stroke", st(&p.component_stroke)),
                ("stroke-width", num(m::ACCEL_STROKE)),
            ],
        );
        out.text(
            &a.label,
            &[("data-id", st(&a.ast)), ("fill", st(&p.axis_text))],
        );
    }
    out.close();
}
