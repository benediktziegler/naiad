// Ported from @mermaid-js/diagram-cynefin 13.0.0-alpha.2, `src/render/render.ts`,
// `src/render/paint.ts` and `src/render/path.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out cynefin diagram.

use naiad_core::jsnum;
use naiad_core::preprocess::js_trim;
use naiad_core::svg::{Attr, PathBuilder, Root, SvgWriter, Value, open_root, translate};
use naiad_core::theme::Theme;

use crate::layout::{Arrow, BOLD, Badge, Curve, CynefinLayout, Ellipse, Placed, TextFont};
use crate::model::{CynefinModel, DomainName};

/// Quadrant backgrounds' opacity.
const QUADRANT_OPACITY: f64 = 0.4;
/// The confusion ellipse's opacity.
const ELLIPSE_OPACITY: f64 = 0.5;
/// Item badges' opacity.
const ITEM_OPACITY: f64 = 0.95;
/// The `+N more` badge's opacity.
const OVERFLOW_OPACITY: f64 = 0.6;
/// The fold's and the horizon's dashes.
const BOUNDARY_DASH: &str = "6 3";
/// The ellipse's dashes.
const ELLIPSE_DASH: &str = "4 2";
/// The `+N more` badge's dashes.
const OVERFLOW_DASH: &str = "3 2";

/// Every paint the diagram uses, read before the root is written so that it declares them.
struct Paints {
    complex: String,
    complicated: String,
    chaotic: String,
    clear: String,
    confusion: String,
    boundary: String,
    cliff: String,
    arrow: String,
    text: String,
    label: String,
}

impl Paints {
    fn read(theme: &Theme) -> Self {
        Self {
            complex: theme.color("cynefinComplexBg"),
            complicated: theme.color("cynefinComplicatedBg"),
            chaotic: theme.color("cynefinChaoticBg"),
            clear: theme.color("cynefinClearBg"),
            confusion: theme.color("cynefinConfusionBg"),
            boundary: theme.color("cynefinBoundaryColor"),
            cliff: theme.color("cynefinCliffColor"),
            arrow: theme.color("cynefinArrowColor"),
            text: theme.color("cynefinTextColor"),
            label: theme.color("cynefinLabelColor"),
        }
    }

    fn background(&self, d: DomainName) -> &str {
        match d {
            DomainName::Complex => &self.complex,
            DomainName::Complicated => &self.complicated,
            DomainName::Chaotic => &self.chaotic,
            DomainName::Clear => &self.clear,
            DomainName::Confusion => &self.confusion,
        }
    }
}

fn s(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// Writes the cynefin diagram as an SVG document.
pub fn render_cynefin(
    model: &CynefinModel,
    layout: &CynefinLayout,
    theme: &Theme,
    use_max_width: bool,
    id: &str,
) -> String {
    let paint = Paints::read(theme);
    let vb = layout.view_box;
    let width = jsnum::max(1.0, vb.width.ceil());
    let height = jsnum::max(1.0, vb.height.ceil());
    // Read before the root style is written, so it declares its alias.
    let font = theme.font();
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-cynefin",
            roledescription: "cynefin",
            view_box: [vb.x, vb.y, width, height],
            use_max_width,
            id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    w.open(
        "g",
        &[("transform", s(&translate(layout.padding, layout.padding)))],
    );
    draw_canvas(&mut w, layout, &paint);
    draw_texts(&mut w, layout, &paint);
    draw_items(&mut w, layout, &paint);
    draw_transitions(&mut w, layout, &paint);
    if let Some(t) = &layout.title {
        label(
            &mut w,
            t,
            &layout.fonts.title,
            &[
                ("class", s("cynefinTitle")),
                ("data-id", s("title")),
                ("fill", s(&paint.label)),
            ],
        );
    }
    w.close();
    w.close();
    w.finish()
}

/// `M from C c1 c2 to …`.
fn curve_data(c: &Curve) -> String {
    let mut b = PathBuilder::new().move_to(c.from.x, c.from.y);
    for s in &c.segments {
        b = b.curve_to(s.c1.x, s.c1.y, s.c2.x, s.c2.y, s.to.x, s.to.y);
    }
    b.done()
}

/// v12's ellipse: two `A rx,ry 0 1,1` half arcs from the left end, then `Z`.
fn ellipse_data(e: &Ellipse) -> String {
    let (x, y) = (e.center.x, e.center.y);
    PathBuilder::new()
        .move_to(x - e.rx, y)
        .arc_to(e.rx, e.ry, 0.0, true, true, x + e.rx, y)
        .arc_to(e.rx, e.ry, 0.0, true, true, x - e.rx, y)
        .close()
        .done()
}

/// A transition's line: `M start Q control end`.
fn transition_data(t: &Arrow) -> String {
    PathBuilder::new()
        .move_to(t.start.x, t.start.y)
        .quad_to(t.control.x, t.control.y, t.end.x, t.end.y)
        .done()
}

/// A transition's arrowhead: the closed triangle.
fn arrowhead_data(t: &Arrow) -> String {
    let [a, tip, b] = t.head;
    PathBuilder::new()
        .move_to(a.x, a.y)
        .line_to(tip.x, tip.y)
        .line_to(b.x, b.y)
        .close()
        .done()
}

/// The quadrants, the three boundaries and the ellipse.
fn draw_canvas(w: &mut SvgWriter, layout: &CynefinLayout, paint: &Paints) {
    w.open("g", &[("class", s("cynefin-backgrounds"))]);
    for q in &layout.quadrants {
        w.leaf(
            "rect",
            &[
                ("class", s("cynefinDomain")),
                ("data-id", s(q.name.as_str())),
                ("data-ast", q.ast.as_deref().and_then(s)),
                ("x", n(q.rect.x)),
                ("y", n(q.rect.y)),
                ("width", n(q.rect.width)),
                ("height", n(q.rect.height)),
                ("fill", s(paint.background(q.name))),
                ("fill-opacity", n(QUADRANT_OPACITY)),
                ("stroke", s("none")),
            ],
        );
    }
    w.close();
    let boundary = |d: String| -> [Attr; 6] {
        [
            ("class", s("cynefinBoundary")),
            ("fill", s("none")),
            ("stroke", s(&paint.boundary)),
            ("stroke-width", n(layout.strokes.boundary)),
            ("stroke-dasharray", s(BOUNDARY_DASH)),
            ("d", Some(Value::Str(d))),
        ]
    };
    w.open("g", &[("class", s("cynefin-boundaries"))]);
    w.leaf("path", &boundary(curve_data(&layout.fold)));
    w.leaf("path", &boundary(curve_data(&layout.horizon)));
    w.leaf(
        "path",
        &[
            ("class", s("cynefinCliff")),
            ("d", Some(Value::Str(curve_data(&layout.cliff)))),
            ("fill", s("none")),
            ("stroke", s(&paint.cliff)),
            ("stroke-width", n(layout.strokes.cliff)),
        ],
    );
    w.close();
    let e = &layout.confusion;
    w.leaf(
        "path",
        &[
            ("class", s("cynefinConfusion")),
            ("data-id", s("confusion")),
            ("data-ast", e.ast.as_deref().and_then(s)),
            ("d", Some(Value::Str(ellipse_data(e)))),
            ("fill", s(paint.background(DomainName::Confusion))),
            ("fill-opacity", n(ELLIPSE_OPACITY)),
            ("stroke", s(&paint.boundary)),
            ("stroke-width", n(e.stroke_width)),
            ("stroke-dasharray", s(ELLIPSE_DASH)),
        ],
    );
}

/// Domain labels, then the subtitles when descriptions are on.
fn draw_texts(w: &mut SvgWriter, layout: &CynefinLayout, paint: &Paints) {
    w.open("g", &[("class", s("cynefin-labels"))]);
    for t in &layout.labels {
        label(
            w,
            &t.placed,
            &layout.fonts.label,
            &[
                ("class", s("cynefinDomainLabel")),
                ("data-id", s(t.domain.as_str())),
                ("fill", s(&paint.label)),
            ],
        );
    }
    w.close();
    if !layout.show_domain_descriptions {
        return;
    }
    w.open("g", &[("class", s("cynefin-subtitles"))]);
    for t in &layout.subtitles {
        label(
            w,
            &t.placed,
            &layout.fonts.subtitle,
            &[
                ("class", s("cynefinSubtitle")),
                ("data-id", s(t.domain.as_str())),
                ("fill", s(&paint.text)),
            ],
        );
    }
    w.close();
}

/// Item badges and confusion's `+N more`, each a translated `g`. The `+N more` badge carries
/// neither `data-id` nor `data-ast`.
fn draw_items(w: &mut SvgWriter, layout: &CynefinLayout, paint: &Paints) {
    w.open("g", &[("class", s("cynefin-items"))]);
    for item in &layout.items {
        let (data_id, data_ast) = item
            .item
            .as_ref()
            .map_or((None, None), |(ast, label)| (s(label), s(ast)));
        w.open(
            "g",
            &[
                ("data-id", data_id),
                ("data-ast", data_ast),
                ("transform", s(&translate(item.rect.x, item.rect.y))),
            ],
        );
        badge(
            w,
            item,
            layout,
            paint,
            &[
                ("class", s("cynefinItem")),
                ("fill-opacity", n(ITEM_OPACITY)),
            ],
        );
        badge_label(w, item, &layout.fonts.item, paint);
        w.close();
    }
    if let Some(more) = &layout.overflow {
        w.open(
            "g",
            &[("transform", s(&translate(more.rect.x, more.rect.y)))],
        );
        badge(
            w,
            more,
            layout,
            paint,
            &[
                ("class", s("cynefinItemOverflow")),
                ("fill-opacity", n(OVERFLOW_OPACITY)),
                ("stroke-dasharray", s(OVERFLOW_DASH)),
            ],
        );
        badge_label(w, more, &layout.fonts.item, paint);
        w.close();
    }
    w.close();
}

/// A badge's rect at its group's origin, outlined 1 px.
fn badge(w: &mut SvgWriter, b: &Badge, layout: &CynefinLayout, paint: &Paints, attrs: &[Attr]) {
    let radius = crate::layout::BADGE_RADIUS;
    let mut all = attrs.to_vec();
    all.extend([
        ("x", n(0.0)),
        ("y", n(0.0)),
        ("width", n(b.rect.width)),
        ("height", n(b.rect.height)),
        ("rx", n(radius)),
        ("ry", n(radius)),
        ("fill", s(paint.background(b.domain))),
        ("stroke", s(&paint.boundary)),
        ("stroke-width", n(layout.strokes.item)),
    ]);
    w.leaf("rect", &all);
}

/// A badge's text, centred in it, in its group's coordinates.
fn badge_label(w: &mut SvgWriter, b: &Badge, font: &TextFont, paint: &Paints) {
    let l = &b.label;
    let mut attrs = vec![("class", s("cynefinItemText"))];
    attrs.extend(font_attrs(font));
    attrs.push(("fill", s(&paint.text)));
    w.label(
        &l.text,
        l.rect.x + l.rect.width / 2.0 - b.rect.x,
        l.rect.y + l.rect.height / 2.0 - b.rect.y,
        &attrs,
    );
}

/// Transitions: line, arrowhead, then the label.
fn draw_transitions(w: &mut SvgWriter, layout: &CynefinLayout, paint: &Paints) {
    if layout.transitions.is_empty() {
        return;
    }
    w.open("g", &[("class", s("cynefin-arrows"))]);
    for t in &layout.transitions {
        let id = format!("{}-{}", t.from.as_str(), t.to.as_str());
        w.leaf(
            "path",
            &[
                ("class", s("cynefinArrowLine")),
                ("data-id", s(&id)),
                ("data-ast", s(&t.ast)),
                ("d", Some(Value::Str(transition_data(t)))),
                ("fill", s("none")),
                ("stroke", s(&paint.arrow)),
                ("stroke-width", n(layout.strokes.arrow)),
            ],
        );
        w.leaf(
            "path",
            &[
                ("class", s("cynefinArrowHead")),
                ("data-id", s(&id)),
                ("d", Some(Value::Str(arrowhead_data(t)))),
                ("fill", s(&paint.arrow)),
                ("stroke", s("none")),
            ],
        );
        if let Some(l) = &t.label {
            label(
                w,
                l,
                &layout.fonts.transition,
                &[
                    ("class", s("cynefinArrowLabel")),
                    ("data-id", s(&id)),
                    ("fill", s(&paint.text)),
                ],
            );
        }
    }
    w.close();
}

/// A placed label, centred in its box, in its font.
fn label(w: &mut SvgWriter, p: &Placed, font: &TextFont, attrs: &[Attr]) {
    let (cx, cy) = p.centre();
    let mut all = attrs.to_vec();
    all.extend(font_attrs(font));
    w.label(&p.text, cx, cy, &all);
}

/// The font a text was measured in, as attributes; the family is the root's.
fn font_attrs(f: &TextFont) -> [Attr; 3] {
    [
        ("font-size", n(f.font.size)),
        (
            "font-weight",
            (f.font.weight >= BOLD).then(|| Value::Str("bold".into())),
        ),
        ("font-style", f.italic.then(|| Value::Str("italic".into()))),
    ]
}
