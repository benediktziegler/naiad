// Ported from @mermaid-js/diagram-gantt 13.0.0-alpha.2, `src/render/render.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document of a laid-out gantt chart.

use std::collections::{BTreeMap, HashMap, HashSet};

use naiad_core::Diagnostic;
use naiad_core::preprocess::js_trim;
use naiad_core::svg::{
    Attr, Root, SvgWriter, Value, check_style, check_url, open_root, rotate, scale, transforms,
    translate,
};
use naiad_core::text::{LabelBox, Style};
use naiad_core::theme::Theme;

use crate::layout::metrics as m;
use crate::layout::{Anchor, Axis, Bar, BarKind, GanttLayout, SectionTitle, Side};
use crate::model::GanttModel;
use crate::paint::{Paints, paints, state_of};

fn num(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn st(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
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
                Some(Value::Nums(ns)) => {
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

    fn text(&mut self, t: &str) {
        self.w.text(t);
    }

    fn label(&mut self, b: &LabelBox, cx: f64, cy: f64, attrs: &[Attr]) {
        self.scan(attrs);
        for v in [cx, cy, b.width, b.height, b.baseline, b.line_height] {
            self.check(v);
        }
        self.w.label(b, cx, cy, attrs);
    }
}

struct Scene<'a> {
    out: Out,
    model: &'a GanttModel,
    layout: &'a GanttLayout,
    paint: Paints,
    theme: &'a Theme,
}

/// Writes the whole `<svg>` document for a laid-out gantt chart. Fails with the first number
/// that is not finite, as upstream's writer does.
pub fn render_gantt(
    model: &GanttModel,
    layout: &GanttLayout,
    theme: &Theme,
    use_max_width: bool,
    id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> Result<String, naiad_core::Error> {
    let paint = paints(theme, layout);
    let mut s = Scene {
        out: Out {
            w: SvgWriter::new(),
            bad: None,
        },
        model,
        layout,
        theme,
        paint,
    };
    open(&mut s, theme, use_max_width, id);
    draw_excludes(&mut s);
    draw_axis(&mut s, &layout.bottom_axis);
    if let Some(a) = &layout.top_axis {
        draw_axis(&mut s, a);
    }
    draw_bands(&mut s);
    draw_tasks(&mut s, warnings);
    draw_sections(&mut s);
    draw_today(&mut s, warnings);
    draw_title(&mut s);
    s.out.close();
    if let Some(v) = s.out.bad {
        return Err(naiad_core::svg::non_finite_error(v));
    }
    Ok(s.out.w.finish())
}

/// The `<svg>` root with its title and description.
fn open(s: &mut Scene<'_>, theme: &Theme, use_max_width: bool, id: &str) {
    let b = s.layout.bounds;
    // `Math.max(1, Math.ceil(v))`: NaN stays NaN.
    let size = |v: f64| if v.is_nan() { v } else { v.ceil().max(1.0) };
    let width = size(b.width);
    let height = size(b.height);
    for v in [b.x, b.y, width, height] {
        s.out.check(v);
    }
    // Read before the root style is written, so it declares their aliases.
    let font = theme.font();
    let font_size = theme.length("fontSize");
    open_root(
        &mut s.out.w,
        &Root {
            class: "mermaid-gantt",
            roledescription: "gantt",
            view_box: [b.x, b.y, width, height],
            use_max_width,
            id,
            title: js_trim(&s.model.acc_title),
            desc: js_trim(&s.model.acc_descr),
            theme,
            font_family: &font,
            font_size: Some(&font_size),
        },
    );
}

/// A measured label at its anchor and first baseline. A one-line label of one plain run is one
/// `<text>` with v12's `text-anchor`; a label of several lines or runs goes through the
/// writer's label layout, centred on the same box.
fn draw_text(out: &mut Out, x: f64, y: f64, anchor: Anchor, t: &LabelBox, attrs: &[Attr]) {
    if t.lines.is_empty() {
        return;
    }
    let run = (t.lines.len() == 1 && t.lines[0].len() == 1).then(|| &t.lines[0][0]);
    if let Some(run) =
        run.filter(|r| !r.is_box() && !r.style.has(Style::MONO) && !r.style.has(Style::UNDERLINE))
    {
        let mut a = attrs.to_vec();
        a.extend([
            ("x", num(x)),
            ("y", num(y)),
            ("text-anchor", st(anchor.as_str())),
            (
                "font-weight",
                run.style.has(Style::BOLD).then(|| "bold".into()),
            ),
            (
                "font-style",
                run.style.has(Style::ITALIC).then(|| "italic".into()),
            ),
        ]);
        out.open("text", &a);
        out.text(&run.text);
        out.close();
        return;
    }
    let shift = match anchor {
        Anchor::Start => t.width / 2.0,
        Anchor::Middle => 0.0,
        Anchor::End => -t.width / 2.0,
    };
    let cy = y - t.baseline + t.height / 2.0;
    if anchor == Anchor::Middle {
        out.label(t, x + shift, cy, attrs);
    } else {
        let mut left = t.clone();
        left.left = true;
        out.label(&left, x + shift, cy, attrs);
    }
}

/// v12 `drawExcludeDays`: one `exclude-range` rectangle per run of excluded days.
fn draw_excludes(s: &mut Scene<'_>) {
    if s.layout.excludes.is_empty() {
        return;
    }
    s.out.open("g", &[]);
    for r in &s.layout.excludes {
        s.out.leaf(
            "rect",
            &[
                ("class", st("exclude-range")),
                ("x", num(r.x)),
                ("y", num(r.y)),
                ("width", num(r.width)),
                ("height", num(r.height)),
                ("fill", st(&s.paint.exclude)),
            ],
        );
    }
    s.out.close();
}

/// v12 `makeGrid`: a `grid` group of ticks, each a line across the plot and its label.
fn draw_axis(s: &mut Scene<'_>, axis: &Axis) {
    if axis.ticks.is_empty() {
        return;
    }
    s.out.open("g", &[("class", st("grid"))]);
    for t in &axis.ticks {
        s.out.open(
            "g",
            &[("class", st("tick")), ("opacity", num(m::TICK_OPACITY))],
        );
        s.out.leaf(
            "line",
            &[
                ("x1", num(t.x)),
                ("y1", num(axis.y1)),
                ("x2", num(t.x)),
                ("y2", num(axis.y2)),
                ("stroke", st(&s.paint.grid)),
            ],
        );
        s.out.open(
            "text",
            &[
                ("x", num(t.x)),
                ("y", num(axis.label_y)),
                ("fill", st(&s.paint.tick_text)),
                ("font-size", num(m::TICK_FONT_SIZE)),
                ("text-anchor", st("middle")),
            ],
        );
        s.out.text(&t.label);
        s.out.close();
        s.out.close();
    }
    s.out.close();
}

/// One band per row (v12 `section sectionN`).
fn draw_bands(s: &mut Scene<'_>) {
    if s.layout.bands.is_empty() {
        return;
    }
    s.out.open("g", &[]);
    for (i, b) in s.layout.bands.iter().enumerate() {
        s.out.leaf(
            "rect",
            &[
                ("class", Some(format!("section section{}", b.slot).into())),
                ("x", num(b.rect.x)),
                ("y", num(b.rect.y)),
                ("width", num(b.rect.width)),
                ("height", num(b.rect.height)),
                ("fill", st(&s.paint.bands[i])),
                ("stroke", st("none")),
                ("opacity", num(m::BAND_OPACITY)),
            ],
        );
    }
    s.out.close();
}

/// Each linked bar's checked URL, by bar index, in bar order. One check, and at most one
/// warning, per URL however many bars carry it.
fn links_of(
    layout: &GanttLayout,
    theme: &Theme,
    warnings: &mut Vec<Diagnostic>,
) -> BTreeMap<usize, String> {
    let mut urls: HashMap<&str, Option<String>> = HashMap::new();
    let mut out = BTreeMap::new();
    for (i, b) in layout.bars.iter().enumerate() {
        let Some(href) = &b.href else { continue };
        let url = urls.entry(href.as_str()).or_insert_with(|| {
            check_url(href, theme.security_level(), theme.link_schemes(), warnings)
        });
        if let Some(url) = url {
            out.insert(i, url.clone());
        }
    }
    out
}

fn classes(names: &[Option<String>]) -> String {
    names
        .iter()
        .flatten()
        .filter(|n| !n.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" ")
}

/// v12's bar classes: `task`, `vert`/`milestone`, the state and slot, `clickable`.
fn bar_class(b: &Bar) -> String {
    classes(&[
        Some("task".into()),
        (b.kind == BarKind::Vert).then(|| "vert".into()),
        b.milestone.then(|| "milestone".into()),
        Some(format!("{}{}", state_of(b), b.slot)),
        b.clickable.then(|| "clickable".into()),
    ])
}

/// v12's label classes: the side and slot, then the state text classes.
fn label_class(b: &Bar) -> String {
    let n = b.slot;
    let side = match b.label.side {
        Side::Inside => "taskText",
        Side::Right => "taskTextOutsideRight",
        Side::Left => "taskTextOutsideLeft",
    };
    let slotted = if b.label.side == Side::Inside {
        format!("taskText{n}")
    } else {
        format!("taskTextOutside{n}")
    };
    classes(&[
        b.clickable.then(|| "clickable".into()),
        Some(side.into()),
        Some(slotted),
        b.active.then(|| {
            if b.crit {
                format!("activeCritText{n}")
            } else {
                format!("activeText{n}")
            }
        }),
        b.done.then(|| {
            if b.crit {
                format!("doneCritText{n}")
            } else {
                format!("doneText{n}")
            }
        }),
        (!b.done && b.crit).then(|| format!("critText{n}")),
        b.milestone.then(|| "milestoneText".into()),
        (b.kind == BarKind::Vert).then(|| "vertText".into()),
    ])
}

fn draw_bar(s: &mut Scene<'_>, b: &Bar, i: usize) {
    let p = &s.paint.bars[i];
    let transform = b.pivot.map(|(k, o)| {
        transforms(&[
            &rotate(m::MILESTONE_ROTATION, Some(o)),
            &translate(o.0, o.1),
            &scale(k, k),
            &translate(-o.0, -o.1),
        ])
    });
    let attrs = [
        ("class", Some(bar_class(b).into())),
        ("cursor", b.clickable.then(|| Value::from("pointer"))),
        ("data-id", st(&b.id)),
        ("data-ast", st(&b.ast)),
        ("x", num(b.rect.x)),
        ("y", num(b.rect.y)),
        ("width", num(b.rect.width)),
        ("height", num(b.rect.height)),
        ("rx", num(b.radius)),
        ("ry", num(b.radius)),
        ("fill", st(&p.fill)),
        ("stroke", p.stroke.as_deref().and_then(st)),
        (
            "stroke-width",
            p.stroke.as_ref().and(num(m::BAR_STROKE_WIDTH)),
        ),
        ("transform", transform.map(Value::Str)),
    ];
    s.out.scan(&attrs);
    // The transform's numbers are written last.
    if let Some((k, o)) = b.pivot {
        for v in [o.0, o.1, k] {
            s.out.check(v);
        }
    }
    s.out.w.leaf("rect", &attrs);
}

fn draw_label(s: &mut Scene<'_>, b: &Bar, i: usize) {
    let size = if b.kind == BarKind::Vert {
        m::VERT_FONT_SIZE
    } else {
        s.layout.font_size
    };
    let attrs = [
        ("class", Some(label_class(b).into())),
        ("cursor", b.clickable.then(|| Value::from("pointer"))),
        ("data-id", st(&b.id)),
        ("fill", st(&s.paint.labels[i])),
        ("font-size", num(size)),
    ];
    let l = &b.label;
    draw_text(&mut s.out, l.x, l.y, l.anchor, &l.text, &attrs);
}

/// v12 `drawRects`: every bar, then every label; a linked task's bar and label after them in
/// one `<a href>`, with no `target`. An unsafe URL draws the task unlinked (`URL_REFUSED`).
fn draw_tasks(s: &mut Scene<'_>, warnings: &mut Vec<Diagnostic>) {
    let layout = s.layout;
    if layout.bars.is_empty() {
        return;
    }
    let links = links_of(layout, s.theme, warnings);
    s.out.open("g", &[]);
    for (i, b) in layout.bars.iter().enumerate() {
        if !links.contains_key(&i) {
            draw_bar(s, b, i);
        }
    }
    for (i, b) in layout.bars.iter().enumerate() {
        if !links.contains_key(&i) {
            draw_label(s, b, i);
        }
    }
    for (&i, href) in &links {
        let b = &layout.bars[i];
        s.out.open("a", &[("href", st(href))]);
        draw_bar(s, b, i);
        draw_label(s, b, i);
        s.out.close();
    }
    s.out.close();
}

/// v12 `vertLabels`: a section title's lines, 1em apart, each centred on its own line, the
/// block centred on the section's rows.
fn draw_section(s: &mut Scene<'_>, t: &SectionTitle, i: usize) {
    let text = &t.text;
    if text.lines.is_empty() {
        return;
    }
    let pitch = t.line_height;
    let b = LabelBox {
        baselines: None,
        lines: text.lines.clone(),
        indents: text.indents.clone(),
        widths: text.widths.clone(),
        width: text.width,
        height: text.lines.len() as f64 * pitch,
        line_height: pitch,
        baseline: pitch / 2.0 + text.baseline - text.line_height / 2.0,
        left: true,
        nested_link: None,
    };
    let attrs = [
        (
            "class",
            Some(format!("sectionTitle sectionTitle{}", t.slot).into()),
        ),
        ("data-id", st(&t.section)),
        ("data-ast", t.ast.as_deref().and_then(st)),
        ("fill", st(&s.paint.sections[i])),
        ("font-size", num(s.layout.section_font_size)),
    ];
    s.out.label(&b, t.x + text.width / 2.0, t.y, &attrs);
}

/// The section titles, one per name as v12 drew them. A section statement with no title of its
/// own gets an empty `<g class="sectionTitle">` with its `data-ast`, so every section maps to
/// one element.
fn draw_sections(s: &mut Scene<'_>) {
    let layout = s.layout;
    let titled: HashSet<&str> = layout
        .sections
        .iter()
        .filter(|t| !t.text.lines.is_empty())
        .filter_map(|t| t.ast.as_deref().filter(|a| !a.is_empty()))
        .collect();
    let markers: Vec<_> = s
        .model
        .sections
        .iter()
        .filter(|t| !titled.contains(t.ast.as_str()))
        .collect();
    if titled.is_empty() && markers.is_empty() {
        return;
    }
    s.out.open("g", &[]);
    for (i, t) in layout.sections.iter().enumerate() {
        draw_section(s, t, i);
    }
    for t in markers {
        s.out.leaf(
            "g",
            &[
                ("class", st("sectionTitle")),
                ("data-id", st(&t.text)),
                ("data-ast", st(&t.ast)),
            ],
        );
    }
    s.out.close();
}

/// v12 `drawToday`: `todayMarker` split on `,`, checked.
fn draw_today(s: &mut Scene<'_>, warnings: &mut Vec<Diagnostic>) {
    let Some(t) = &s.layout.today else { return };
    let style = t.style.as_ref().map(|st| {
        let parts: Vec<String> = st.split(',').map(str::to_owned).collect();
        check_style(&parts, warnings)
    });
    s.out.open("g", &[("class", st("today"))]);
    let mut attrs = naiad_core::svg::Attrs(vec![
        ("class", st("today")),
        ("x1", num(t.x)),
        ("y1", num(t.y1)),
        ("x2", num(t.x)),
        ("y2", num(t.y2)),
        ("fill", st("none")),
        ("stroke", st(&s.paint.today)),
        ("stroke-width", num(m::TODAY_STROKE_WIDTH)),
    ]);
    if let Some(style) = &style {
        attrs.extend(&style.shape);
    }
    s.out.leaf("line", &attrs);
    s.out.close();
}

/// The title, centred, v12 `.titleText { font-size: 18px }`.
fn draw_title(s: &mut Scene<'_>) {
    let Some(t) = &s.layout.title else { return };
    let attrs = [
        ("class", st("titleText")),
        ("fill", st(&s.paint.title)),
        ("font-size", num(m::TITLE_FONT_SIZE)),
    ];
    draw_text(&mut s.out, t.x, t.y, Anchor::Middle, &t.text, &attrs);
}
