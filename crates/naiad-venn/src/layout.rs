// Ported from @mermaid-js/diagram-venn 13.0.0-beta.5, `src/layout/layout.ts`,
// `src/layout/geometry.ts`, `src/layout/metrics.ts`, `src/layout/styles.ts` and
// `src/theme/slots.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The venn layout in px: v12 `vennRenderer.ts`'s lengths at the reference width, scaled by
//! `width / 1600`. The circles are solved once (with the configured padding), each area's label
//! is wrapped to at most three lines and moved down off the labels before it, and each area's
//! text nodes are laid out in a grid about its label point.

use std::collections::HashMap;

use std::cell::RefCell;

use naiad_core::text::{Font, LabelBox, LabelOptions, LabelSource, Measurer, layout_label_with};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use crate::config::Options;
use crate::model::{PairwiseRule, Properties, VennModel, set_id_of};
use crate::parser::laid_out_size;
use crate::solver::{
    Area, Circle, LayoutError, Outline, Point, Solved, Work, intersection_area_path, solve_venn,
};
use crate::text::{id_text, list_of};

/// Warning (the layout's): sets written with size 0, which are not drawn, nor their overlaps.
pub const VENN_ZERO_SET: &str = "VENN_ZERO_SET";

/// The width v12's lengths are given at.
pub const REFERENCE_WIDTH: f64 = 1600.0;
const TITLE_HEIGHT: f64 = 48.0;
const TITLE_BASELINE: f64 = 32.0;
const TITLE_FONT_SIZE: f64 = 32.0;
const LABEL_FONT_SIZE: f64 = 48.0;
const TEXT_FONT_SIZE: f64 = 40.0;
const CIRCLE_STROKE: f64 = 5.0;
const MAX_LABEL_LINES: usize = 3;
const LABEL_WIDTH_STEPS: usize = 24;
const TEXT_BOX_MIN_WIDTH: f64 = 80.0;
const TEXT_BOX_MIN_HEIGHT: f64 = 60.0;
const TEXT_BOX_FACTOR: f64 = 1.9;
const INNER_RADIUS_FALLBACK: f64 = 0.6;
const LABEL_OFFSET_MAX: f64 = 32.0;
const LABEL_OFFSET_FACTOR: f64 = 0.25;
const FEW_NODES_OFFSET: f64 = 30.0;
const FEW_NODES: usize = 2;
const CELL_FACTOR: f64 = 0.9;
/// The room between a grid and the labels above it.
const LABEL_TEXT_GAP: f64 = 10.0;
/// How many times [`fitted`] narrows a grid.
const GRID_PASSES: usize = 8;
const DEBUG_CIRCLE_STROKE: f64 = 1.5;
const DEBUG_CELL_STROKE: f64 = 1.0;
/// The CSS weight venn text is measured and drawn at.
const NORMAL_WEIGHT: u16 = 400;
/// v12's slot count: classes `venn-set-0`…`venn-set-7`, colours `venn1`…`venn8`.
pub const VENN_SLOTS: usize = 8;

/// A box.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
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

/// A label and its box.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The box.
    pub rect: Rect,
    /// The laid-out text.
    pub text: LabelBox,
}

/// A set's circle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetCircle {
    /// Centre.
    pub x: f64,
    /// Centre.
    pub y: f64,
    /// Radius.
    pub radius: f64,
    /// Stroke width.
    pub stroke_width: f64,
}

/// What an area is.
#[derive(Debug, Clone, PartialEq)]
pub enum AreaKind {
    /// A set: its circle, its index among the drawn sets and its slot.
    Set {
        /// The circle.
        circle: SetCircle,
        /// Its index among the drawn sets.
        index: usize,
        /// Its colour slot (`index mod 8`).
        slot: usize,
    },
    /// An overlap.
    Overlap,
}

/// A drawn set or overlap.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaLayout {
    /// Set or overlap.
    pub kind: AreaKind,
    /// Its set ids.
    pub sets: Vec<String>,
    /// Its statement's AST id (none for a pair v12 added).
    pub ast: Option<String>,
    /// The size it was laid out at.
    pub size: f64,
    /// Its outline, when its circles share an area.
    pub path: Option<Outline>,
    /// Its label point, when on the chart.
    pub centre: Option<Point>,
    /// Its label.
    pub label: Option<Placed>,
    /// Its merged style.
    pub style: Option<Properties>,
}

/// A text node placed in its area's grid.
#[derive(Debug, Clone, PartialEq)]
pub struct TextNodeLayout {
    /// Its statement's AST id.
    pub ast: String,
    /// Its id.
    pub id: String,
    /// Its grid cell.
    pub cell: Rect,
    /// The box its label wraps in.
    pub r#box: Rect,
    /// Its label.
    pub label: Placed,
    /// Its own style.
    pub style: Option<Properties>,
}

/// The text nodes of one area.
#[derive(Debug, Clone, PartialEq)]
pub struct TextArea {
    /// The area's sets.
    pub sets: Vec<String>,
    /// The circle inside the area about its label point.
    pub inner: Circle,
    /// The grid.
    pub grid: Rect,
    /// The nodes.
    pub nodes: Vec<TextNodeLayout>,
}

/// `useDebugLayout`'s shapes.
#[derive(Debug, Clone, PartialEq)]
pub struct Debug {
    /// The inner circles.
    pub circles: Vec<Circle>,
    /// The cells.
    pub cells: Vec<Rect>,
    /// The circles' stroke width.
    pub circle_stroke: f64,
    /// The cells' stroke width.
    pub cell_stroke: f64,
}

/// The fonts.
#[derive(Debug, Clone, PartialEq)]
pub struct Fonts {
    /// The areas' labels.
    pub label: Font,
    /// The text nodes.
    pub text: Font,
    /// The title.
    pub title: Font,
}

/// A laid-out venn diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct VennLayout {
    /// The canvas width.
    pub width: f64,
    /// The canvas height.
    pub height: f64,
    /// Where the chart starts (below the title row).
    pub offset: Point,
    /// The drawn areas, in v12's order.
    pub areas: Vec<AreaLayout>,
    /// The text nodes by area.
    pub text_areas: Vec<TextArea>,
    /// The title.
    pub title: Option<Placed>,
    /// The debug shapes.
    pub debug: Option<Debug>,
    /// `width / 1600`.
    pub scale: f64,
    /// The fonts.
    pub fonts: Fonts,
    /// The box around everything drawn.
    pub bounds: Rect,
}

/// The merged properties of each style target: every `style` naming the same targets adds
/// its properties in source order.
fn venn_styles(model: &VennModel) -> HashMap<Vec<String>, Properties> {
    let mut map: HashMap<Vec<String>, Properties> = HashMap::new();
    for s in &model.styles {
        let e = map.entry(s.targets.clone()).or_default();
        for (k, v) in &s.properties.0 {
            e.set(k, v);
        }
    }
    map
}

/// An area venn.js lays out, with what the layout keeps of its subset.
#[derive(Debug, Clone)]
struct Drawn {
    sets: Vec<String>,
    size: f64,
    ast: Option<String>,
    label: Option<String>,
    /// Its label (or, without one, its id) is a markdown string.
    markdown: bool,
}

/// Lays out a venn diagram in px. Fails only when the solve takes too long
/// ([`LayoutError::TooMuchWork`]) or venn.js would throw.
pub fn layout_venn(
    model: &VennModel,
    options: &Options,
    family: &str,
    measurer: &dyn Measurer,
    theme: &Theme,
    warnings: &mut Vec<Diagnostic>,
) -> Result<VennLayout, LayoutError> {
    let Options { width, height, .. } = *options;
    let scale = width / REFERENCE_WIDTH;
    let font = |size: f64| Font {
        family: family.to_owned(),
        size,
        weight: NORMAL_WEIGHT,
    };
    let fonts = Fonts {
        label: font(LABEL_FONT_SIZE * scale),
        text: font(TEXT_FONT_SIZE * scale),
        title: font(TITLE_FONT_SIZE),
    };
    // Every text through core's label handler, which also warns about markdown drawn as
    // written. A text the parser marked as a markdown string holds its backticks, without its
    // quotes; the text between them is the markdown. Each text is read, and warned about, once.
    let sources: RefCell<HashMap<String, LabelSource>> = RefCell::new(HashMap::new());
    type LaidKey = (String, u64, u64);
    let laid_out: RefCell<HashMap<LaidKey, LabelBox>> = RefCell::new(HashMap::new());
    let measure = |text: &str, f: &Font, max_width: f64, markdown: bool| {
        let written = if markdown && text.len() >= 2 {
            &text[1..text.len() - 1]
        } else {
            text
        };
        let key = format!("{}{written}", if markdown { 'm' } else { 'p' });
        // The grids measure the same texts at the same widths many times over; a laid-out
        // label depends only on these.
        let laid_key = (key.clone(), f.size.to_bits(), max_width.to_bits());
        if let Some(laid) = laid_out.borrow().get(&laid_key) {
            return laid.clone();
        }
        let source = sources
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| theme.read_label(written, markdown))
            .clone();
        let laid = layout_label_with(
            &source.text,
            f,
            max_width,
            measurer,
            LabelOptions {
                inline: Some(theme.inline()),
                markup: source.markup,
                keep_words: true,
                ..LabelOptions::default()
            },
        );
        laid_out.borrow_mut().insert(laid_key, laid.clone());
        laid
    };
    let title_text = model
        .title
        .as_ref()
        .map(|t| measure(t, &fonts.title, f64::INFINITY, model.title_markdown));
    let title_height = if title_text.is_some() {
        TITLE_HEIGHT * scale
    } else {
        0.0
    };
    let chart_height = js_max(0.0, height - title_height);
    // The padding of the one solve; one that leaves no room counts as 0.
    let padding = if 2.0 * options.padding < js_min(width, chart_height) {
        options.padding
    } else {
        0.0
    };
    let work = Work::default();
    let drawn = drawn_areas(model, &work, warnings)?;
    let areas: Vec<Area> = drawn
        .iter()
        .map(|d| Area {
            sets: d.sets.clone(),
            size: d.size,
        })
        .collect();
    let solved = solve_venn(&areas, width, chart_height, padding, &work)?;
    let labels = place_labels(&drawn, &solved, &work, |text, max_width, markdown| {
        capped(
            text,
            &fonts.label,
            max_width,
            &|t: &str, f: &Font, w: f64| measure(t, f, w, markdown),
        )
    });
    let styles = venn_styles(model);
    let area_layouts = areas_of(
        &drawn,
        &solved,
        &labels,
        &styles,
        CIRCLE_STROKE * scale,
        &work,
    );
    if work.exhausted() {
        return Err(LayoutError::TooMuchWork);
    }
    // Keyed as v12 (the last copy of each).
    let mut by_key: HashMap<&Vec<String>, &Drawn> = HashMap::new();
    for d in &drawn {
        by_key.insert(&d.sets, d);
    }
    let text_areas = text_areas_of(
        model,
        &by_key,
        &solved,
        &labels,
        scale,
        &fonts.text,
        &measure,
        &styles,
    );
    let debug = options.use_debug_layout.then(|| Debug {
        circles: text_areas.iter().map(|t| t.inner).collect(),
        cells: text_areas
            .iter()
            .flat_map(|t| t.nodes.iter().map(|n| n.cell))
            .collect(),
        circle_stroke: DEBUG_CIRCLE_STROKE * scale,
        cell_stroke: DEBUG_CELL_STROKE * scale,
    });
    let title = title_text.map(|t| place_centred(t, width / 2.0, TITLE_BASELINE * scale));
    let mut layout = VennLayout {
        width,
        height,
        offset: Point {
            x: 0.0,
            y: title_height,
        },
        areas: area_layouts,
        text_areas,
        title,
        debug,
        scale,
        fonts,
        bounds: Rect::default(),
    };
    layout.bounds = box_union(&drawn_boxes(&layout));
    Ok(layout)
}

/// `subsets` and, after them, the pairs v12 adds, each at `min(a, b) / 4` (the last `set`
/// size of each).
fn with_pairs(subsets: Vec<Drawn>, work: &Work) -> Result<Vec<Drawn>, LayoutError> {
    let mut sizes: HashMap<&str, f64> = HashMap::new();
    for s in &subsets {
        if let Some(id) = set_id_of(&s.sets) {
            sizes.insert(id, s.size);
        }
    }
    let rule = PairwiseRule::new(subsets.iter().map(|s| &s.sets[..]).collect());
    let added: Vec<Drawn> = rule
        .added(work)
        .ok_or(LayoutError::TooMuchWork)?
        .into_iter()
        .map(|[a, b]| {
            let size = js_min(
                sizes.get(a.as_str()).copied().unwrap_or(0.0),
                sizes.get(b.as_str()).copied().unwrap_or(0.0),
            ) / 4.0;
            Drawn {
                sets: vec![a, b],
                size,
                ast: None,
                label: None,
                markdown: false,
            }
        })
        .collect();
    let mut out = subsets;
    out.extend(added);
    Ok(out)
}

/// The areas venn.js drew: the model's, v12's added pairs, then every set laid out at 0
/// dropped with the overlaps it is in. Sets written with size 0 get one [`VENN_ZERO_SET`].
fn drawn_areas(
    model: &VennModel,
    work: &Work,
    warnings: &mut Vec<Diagnostic>,
) -> Result<Vec<Drawn>, LayoutError> {
    let data = with_pairs(
        model
            .subsets
            .iter()
            .map(|s| Drawn {
                sets: s.sets.clone(),
                size: laid_out_size(s.size),
                ast: Some(s.ast.clone()),
                label: s.label.clone(),
                markdown: s.markdown,
            })
            .collect(),
        work,
    )?;
    let mut dropped = std::collections::HashSet::new();
    let mut declared = std::collections::HashSet::new();
    for d in &data {
        let Some(id) = set_id_of(&d.sets) else {
            continue;
        };
        declared.insert(id.to_owned());
        if d.size == 0.0 {
            dropped.insert(id.to_owned());
        }
    }
    let mut zero: Vec<&str> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for s in &model.subsets {
        if let Some(id) = set_id_of(&s.sets)
            && s.size == 0.0
            && seen.insert(id)
        {
            zero.push(id);
        }
    }
    if !zero.is_empty() {
        let ids: Vec<String> = zero.iter().map(|id| format!("`{}`", id_text(id))).collect();
        let one = zero.len() == 1;
        warnings.push(Diagnostic::warning(
            VENN_ZERO_SET,
            format!(
                "Not drawn: {} {} of size 0, and every overlap with {}. Give each set a size above 0.",
                if one { "set" } else { "sets" },
                list_of(&ids),
                if one { "it" } else { "them" }
            ),
            Range::default(),
        ));
    }
    Ok(data
        .into_iter()
        .filter(|d| {
            d.sets
                .iter()
                .all(|id| declared.contains(id) && !dropped.contains(id))
        })
        .collect())
}

/// Each area's label once: the last non-empty label of its sets, else a set's own id, wrapped
/// against its first set's radius, centred on the floored label point. One that would lie on
/// an earlier one moves down below it.
fn place_labels(
    drawn: &[Drawn],
    solved: &Solved,
    work: &Work,
    wrap: impl Fn(&str, f64, bool) -> LabelBox,
) -> HashMap<Vec<String>, Option<Placed>> {
    let mut texts: HashMap<&Vec<String>, &Drawn> = HashMap::new();
    for d in drawn {
        if d.label.as_deref().is_some_and(|l| !l.is_empty()) {
            texts.insert(&d.sets, d);
        }
    }
    let mut placed: HashMap<Vec<String>, Option<Placed>> = HashMap::new();
    let mut taken: Vec<Rect> = Vec::new();
    for d in drawn {
        if placed.contains_key(&d.sets) {
            continue;
        }
        let at = visible(&solved.centres, &d.sets);
        // The label, else a set's id; the parser marked either one that is a markdown string.
        let labelled = texts.get(&d.sets).copied();
        let text = labelled
            .and_then(|l| l.label.as_deref())
            .or_else(|| set_id_of(&d.sets));
        let markdown = labelled.unwrap_or(d).markdown;
        let (Some(at), Some(text)) = (at, text.filter(|t| !t.is_empty())) else {
            placed.insert(d.sets.clone(), None);
            continue;
        };
        let radius = solved
            .circles
            .get(&d.sets[0])
            .map_or(f64::NAN, |c| c.radius);
        let wrapped = wrap(text, radius, markdown);
        let label = clear(
            place_centred(wrapped, at.x.floor(), at.y.floor()),
            &taken,
            work,
        );
        taken.push(label.rect);
        placed.insert(d.sets.clone(), Some(label));
    }
    placed
}

/// The drawn areas in v12's order, a set's with its circle and slot.
fn areas_of(
    drawn: &[Drawn],
    solved: &Solved,
    labels: &HashMap<Vec<String>, Option<Placed>>,
    styles: &HashMap<Vec<String>, Properties>,
    circle_stroke: f64,
    work: &Work,
) -> Vec<AreaLayout> {
    let mut set_index = 0;
    drawn
        .iter()
        .map(|d| {
            let members: Vec<Circle> = d
                .sets
                .iter()
                .filter_map(|id| solved.circles.get(id).copied())
                .collect();
            let path = intersection_area_path(&members, work);
            let style = styles.get(&d.sets).cloned();
            let kind = if set_id_of(&d.sets).is_some()
                && let Some(c) = members.first()
            {
                let index = set_index;
                set_index += 1;
                let stroke = style
                    .as_ref()
                    .and_then(|s| s.get("stroke-width"))
                    .map(naiad_core::jsnum::parse_float)
                    .filter(|n| n.is_finite() && *n >= 0.0)
                    .unwrap_or(circle_stroke);
                AreaKind::Set {
                    circle: SetCircle {
                        x: c.x,
                        y: c.y,
                        radius: c.radius,
                        stroke_width: stroke,
                    },
                    index,
                    slot: index % VENN_SLOTS,
                }
            } else {
                AreaKind::Overlap
            };
            AreaLayout {
                kind,
                sets: d.sets.clone(),
                ast: d.ast.clone(),
                size: d.size,
                path,
                centre: visible(&solved.centres, &d.sets),
                label: labels.get(&d.sets).cloned().flatten(),
                style,
            }
        })
        .collect()
}

/// A label point that is on the chart.
fn visible(centres: &crate::solver::Centres, sets: &Vec<String>) -> Option<Point> {
    centres.get(sets).copied().flatten()
}

/// `text` in at most three lines: lines written past the second are joined into the third with
/// a blank; then the label wraps at `max_width`, and when that needs more than three lines, at
/// the narrowest wider width that keeps it to three, found by halving.
fn capped(
    text: &str,
    font: &Font,
    max_width: f64,
    measure: &impl Fn(&str, &Font, f64) -> LabelBox,
) -> LabelBox {
    let parts = naiad_core::text::plain_lines(text);
    let source = if parts.len() > MAX_LABEL_LINES {
        let mut head: Vec<String> = parts[..MAX_LABEL_LINES - 1]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        head.push(parts[MAX_LABEL_LINES - 1..].join(" "));
        head.join("<br>")
    } else {
        text.to_owned()
    };
    let first = measure(&source, font, max_width);
    if first.lines.len() <= MAX_LABEL_LINES {
        return first;
    }
    let natural = measure(&source, font, f64::INFINITY);
    if natural.lines.len() >= MAX_LABEL_LINES {
        return natural;
    }
    let mut lo = max_width;
    let mut hi = natural.width;
    let mut best = natural;
    for _ in 0..LABEL_WIDTH_STEPS {
        let mid = (lo + hi) / 2.0;
        let at = measure(&source, font, mid);
        if at.lines.len() <= MAX_LABEL_LINES {
            hi = mid;
            best = at;
        } else {
            lo = mid;
        }
    }
    best
}

/// Whether `a` and `b` overlap (touching is not overlapping).
fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

/// `label`, moved down below every label of `taken` it lies on, until it lies on none.
/// Each pass spends from `work` and stops once it runs out (the layout then fails).
fn clear(mut label: Placed, taken: &[Rect], work: &Work) -> Placed {
    loop {
        work.spend(taken.len() as u64 + 1);
        if work.exhausted() {
            return label;
        }
        let on: Vec<&Rect> = taken.iter().filter(|t| overlaps(&label.rect, t)).collect();
        if on.is_empty() {
            return label;
        }
        let mut y = label.rect.y;
        for t in on {
            y = js_max(y, t.y + t.height);
        }
        // A NaN or a label that cannot move would loop for ever; upstream would too, but
        // only on input it cannot lay out anyway.
        if y.partial_cmp(&label.rect.y) != Some(std::cmp::Ordering::Greater) {
            return label;
        }
        label.rect.y = y;
    }
}

/// A label's box centred on `(x, y)`.
fn place_centred(text: LabelBox, x: f64, y: f64) -> Placed {
    Placed {
        rect: Rect {
            x: x - text.width / 2.0,
            y: y - text.height / 2.0,
            width: text.width,
            height: text.height,
        },
        text,
    }
}

/// v12 `renderTextNodes`: each area's text nodes in a grid about its text centre. In an area
/// with a placed label the grid starts below that label and every other one it would meet, and
/// stays inside the inner circle where its nodes fit ([`clear_grid`]).
#[allow(clippy::too_many_arguments)]
fn text_areas_of(
    model: &VennModel,
    by_key: &HashMap<&Vec<String>, &Drawn>,
    solved: &Solved,
    labels: &HashMap<Vec<String>, Option<Placed>>,
    scale: f64,
    font: &Font,
    measure: &dyn Fn(&str, &Font, f64, bool) -> LabelBox,
    styles: &HashMap<Vec<String>, Properties>,
) -> Vec<TextArea> {
    let parts = Parts {
        scale,
        labels: labels.values().flatten().collect(),
        font,
        measure,
        styles,
    };
    let mut order: Vec<&Vec<String>> = Vec::new();
    let mut groups: HashMap<&Vec<String>, Vec<&crate::model::TextNode>> = HashMap::new();
    for node in &model.text_nodes {
        groups
            .entry(&node.sets)
            .or_insert_with(|| {
                order.push(&node.sets);
                Vec::new()
            })
            .push(node);
    }
    let mut out = Vec::new();
    for key in order {
        let nodes = &groups[key];
        let (Some(area), Some(centre)) = (by_key.get(key), visible(&solved.centres, key)) else {
            continue;
        };
        let members: Vec<Circle> = area
            .sets
            .iter()
            .filter_map(|id| solved.circles.get(id).copied())
            .collect();
        let min_circle_radius = members
            .iter()
            .fold(f64::INFINITY, |acc, c| js_min(acc, c.radius));
        let inner_raw = members.iter().fold(f64::INFINITY, |acc, c| {
            js_min(
                acc,
                c.radius - naiad_core::jsnum::hypot(centre.x - c.x, centre.y - c.y),
            )
        });
        let mut inner_radius = if inner_raw.is_finite() {
            js_max(0.0, inner_raw)
        } else {
            0.0
        };
        if inner_radius == 0.0 && min_circle_radius.is_finite() {
            inner_radius = min_circle_radius * INNER_RADIUS_FALLBACK;
        }
        let inner_width = js_max(TEXT_BOX_MIN_WIDTH * scale, inner_radius * TEXT_BOX_FACTOR);
        let inner_height = js_max(TEXT_BOX_MIN_HEIGHT * scale, inner_radius * TEXT_BOX_FACTOR);
        let has_label = area.label.as_deref().is_some_and(|l| !l.is_empty());
        let label_offset = if has_label {
            js_min(LABEL_OFFSET_MAX * scale, inner_radius * LABEL_OFFSET_FACTOR)
        } else {
            0.0
        };
        let few = if nodes.len() <= FEW_NODES {
            FEW_NODES_OFFSET * scale
        } else {
            0.0
        };
        let inner = Circle {
            x: centre.x,
            y: centre.y,
            radius: inner_radius,
        };
        let v12 = Rect {
            x: centre.x - inner_width / 2.0,
            y: centre.y - inner_height / 2.0 + label_offset + few,
            width: inner_width,
            height: inner_height,
        };
        let cols = ((nodes.len() as f64).sqrt().ceil() as usize).max(1);
        let rows = nodes.len().div_ceil(cols).max(1);
        let cells = Cells {
            inner,
            v12,
            nodes,
            cols,
            rows,
            own: labels.get(key).and_then(Option::as_ref),
        };
        let v12_nodes = place_nodes(&cells, &v12, &parts);
        let (grid, placed) = match clear_grid(&cells, &v12_nodes, &parts) {
            Some((cleared, grid)) => (grid, place_nodes(&cleared, &grid, &parts)),
            None => (v12, v12_nodes),
        };
        out.push(TextArea {
            sets: area.sets.clone(),
            inner,
            grid,
            nodes: placed,
        });
    }
    out
}

/// What laying out the text nodes reads.
struct Parts<'a> {
    scale: f64,
    /// Every placed label.
    labels: Vec<&'a Placed>,
    font: &'a Font,
    measure: &'a dyn Fn(&str, &Font, f64, bool) -> LabelBox,
    styles: &'a HashMap<Vec<String>, Properties>,
}

/// An area's text nodes and the grid they go in.
#[derive(Clone)]
struct Cells<'a> {
    inner: Circle,
    v12: Rect,
    nodes: &'a [&'a crate::model::TextNode],
    cols: usize,
    rows: usize,
    /// The area's own placed label.
    own: Option<&'a Placed>,
}

/// A text node's text: its label, else its id.
fn node_text(node: &crate::model::TextNode) -> &str {
    node.label.as_deref().unwrap_or(&node.id)
}

/// `cells`' nodes in `grid`, row by row, each wrapped to its box (90 % of its cell).
fn place_nodes(cells: &Cells, grid: &Rect, parts: &Parts) -> Vec<TextNodeLayout> {
    let cell_width = grid.width / cells.cols as f64;
    let cell_height = grid.height / cells.rows as f64;
    cells
        .nodes
        .iter()
        .enumerate()
        .map(|(i, node)| {
            let col = i % cells.cols;
            let row = i / cells.cols;
            let x = grid.x + cell_width * (col as f64 + 0.5);
            let y = grid.y + cell_height * (row as f64 + 0.5);
            let box_width = cell_width * CELL_FACTOR;
            let box_height = cell_height * CELL_FACTOR;
            let text = (parts.measure)(node_text(node), parts.font, box_width, node.markdown);
            TextNodeLayout {
                ast: node.ast.clone(),
                id: node.id.clone(),
                cell: Rect {
                    x: grid.x + cell_width * col as f64,
                    y: grid.y + cell_height * row as f64,
                    width: cell_width,
                    height: cell_height,
                },
                r#box: Rect {
                    x: x - box_width / 2.0,
                    y: y - box_height / 2.0,
                    width: box_width,
                    height: box_height,
                },
                label: place_centred(text, x, y),
                style: parts.styles.get(&vec![node.id.clone()]).cloned(),
            }
        })
        .collect()
}

/// The grid of an area with a placed label, or of one whose nodes in v12's grid meet a label,
/// with its [`fewer_columns`]; `None` for any other area, which keeps v12's grid. It starts
/// `labelTextGap` below the area's own label (or the labels its nodes met), and below every
/// label its node boxes would then meet, and is [`fitted`] under that line. Only the boxes
/// count.
fn clear_grid<'a>(
    v12_cells: &Cells<'a>,
    v12_nodes: &[TextNodeLayout],
    parts: &Parts,
) -> Option<(Cells<'a>, Rect)> {
    let gap = LABEL_TEXT_GAP * parts.scale;
    let first: Vec<&Placed> = match v12_cells.own {
        Some(own) => vec![own],
        None => parts
            .labels
            .iter()
            .copied()
            .filter(|l| v12_nodes.iter().any(|n| overlaps(&n.label.rect, &l.rect)))
            .collect(),
    };
    if first.is_empty() {
        return None;
    }
    let cells = fewer_columns(v12_cells, parts);
    let below = |met: &[&Placed]| {
        met.iter().fold(f64::NEG_INFINITY, |acc, l| {
            js_max(acc, l.rect.y + l.rect.height + gap)
        })
    };
    let mut grid = fitted(&cells, js_max(cells.v12.y, below(&first)), parts);
    // Each pass starts the grid below a label a node box met, so it meets that one no more.
    loop {
        let boxes: Vec<Rect> = place_nodes(&cells, &grid, parts)
            .into_iter()
            .map(|n| n.r#box)
            .collect();
        let met: Vec<&Placed> = parts
            .labels
            .iter()
            .copied()
            .filter(|l| boxes.iter().any(|b| overlaps(b, &l.rect)))
            .collect();
        if met.is_empty() {
            return Some((cells, grid));
        }
        let top = below(&met);
        // A NaN would loop for ever; a finite grid always moves down.
        if top.partial_cmp(&grid.y) != Some(std::cmp::Ordering::Greater) {
            return Some((cells, grid));
        }
        grid = fitted(&cells, top, parts);
    }
}

/// The grid whose top is `top`, centred on the inner circle, each row as high as its tallest
/// node over `cellFactor`. It starts at v12's width and narrows to the inner circle's chord at
/// its edge farther from the centre, pass by pass, while every node still fits its box and the
/// grid stays above the circle's bottom.
fn fitted(cells: &Cells, top: f64, parts: &Parts) -> Rect {
    let least_width = TEXT_BOX_MIN_WIDTH * parts.scale;
    let least_height = TEXT_BOX_MIN_HEIGHT * parts.scale;
    let fit = |width: f64| {
        let (texts, fits) = boxed(cells, cells.cols, width, parts);
        let tallest = texts
            .iter()
            .fold(f64::NEG_INFINITY, |acc, t| js_max(acc, t.height));
        (
            js_max(least_height, cells.rows as f64 * tallest / CELL_FACTOR),
            fits,
        )
    };
    let mut width = cells.v12.width;
    let (mut height, _) = fit(width);
    for _ in 0..GRID_PASSES {
        let next = js_max(least_width, js_min(width, chord(&cells.inner, top, height)));
        if next >= width {
            break;
        }
        let (at_height, fits) = fit(next);
        // Narrower boxes that push the grid past the circle's bottom gain nothing.
        if !fits || top + at_height > cells.inner.y + cells.inner.radius {
            break;
        }
        width = next;
        height = at_height;
    }
    Rect {
        x: cells.inner.x - width / 2.0,
        y: top,
        width,
        height,
    }
}

/// `cells` in as many columns as v12's, or fewer, as the widest word of any node (its width
/// wrapped at 0) then fits its box at v12's width. One column when none fits.
fn fewer_columns<'a>(cells: &Cells<'a>, parts: &Parts) -> Cells<'a> {
    let word = cells.nodes.iter().fold(f64::NEG_INFINITY, |acc, n| {
        js_max(
            acc,
            (parts.measure)(node_text(n), parts.font, 0.0, n.markdown).width,
        )
    });
    let room = (cells.v12.width * CELL_FACTOR / word).floor();
    let cols = js_max(1.0, js_min(cells.cols as f64, room));
    if cols == cells.cols as f64 {
        return cells.clone();
    }
    let cols = cols as usize;
    Cells {
        cols,
        rows: cells.nodes.len().div_ceil(cols),
        ..cells.clone()
    }
}

/// `cells`' nodes wrapped to their boxes in a grid `width` wide of `cols` columns, and whether
/// every one fits its box.
fn boxed(cells: &Cells, cols: usize, width: f64, parts: &Parts) -> (Vec<LabelBox>, bool) {
    let r#box = width / cols as f64 * CELL_FACTOR;
    let texts: Vec<LabelBox> = cells
        .nodes
        .iter()
        .map(|n| (parts.measure)(node_text(n), parts.font, r#box, n.markdown))
        .collect();
    let fits = texts.iter().all(|t| t.width <= r#box);
    (texts, fits)
}

/// The width of `inner` at the edge of a band from `top`, `height` high, farther from its
/// centre; at the top edge when the band reaches past the circle.
fn chord(inner: &Circle, top: f64, height: f64) -> f64 {
    let r = inner.radius;
    let d0 = top - inner.y;
    let d1 = d0 + height;
    let far = if d1 <= r {
        js_max(d0.abs(), d1)
    } else {
        d0.abs()
    };
    2.0 * js_max(0.0, r * r - far * far).sqrt()
}

/// The square about `c`, its radius grown by `grow`.
fn circle_box(x: f64, y: f64, radius: f64, grow: f64) -> Rect {
    let r = radius + grow;
    Rect {
        x: x - r,
        y: y - r,
        width: 2.0 * r,
        height: 2.0 * r,
    }
}

/// Every box the layout draws, in the diagram frame.
fn drawn_boxes(layout: &VennLayout) -> Vec<Rect> {
    let o = layout.offset;
    let moved = |r: Rect| Rect {
        x: r.x + o.x,
        y: r.y + o.y,
        ..r
    };
    let mut out = vec![Rect {
        x: 0.0,
        y: 0.0,
        width: layout.width,
        height: layout.height,
    }];
    if let Some(t) = &layout.title {
        out.push(t.rect);
    }
    for area in &layout.areas {
        if let AreaKind::Set { circle: c, .. } = &area.kind {
            out.push(moved(circle_box(c.x, c.y, c.radius, c.stroke_width / 2.0)));
        }
        if let Some(l) = &area.label {
            out.push(moved(l.rect));
        }
    }
    for t in &layout.text_areas {
        for n in &t.nodes {
            out.push(moved(n.label.rect));
        }
    }
    if let Some(d) = &layout.debug {
        for c in &d.circles {
            out.push(moved(circle_box(c.x, c.y, c.radius, d.circle_stroke / 2.0)));
        }
        for c in &d.cells {
            let h = d.cell_stroke / 2.0;
            out.push(moved(Rect {
                x: c.x - h,
                y: c.y - h,
                width: c.width + 2.0 * h,
                height: c.height + 2.0 * h,
            }));
        }
    }
    out
}

/// The smallest box holding every one of `boxes`.
fn box_union(boxes: &[Rect]) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for r in boxes {
        x0 = js_min(x0, r.x);
        y0 = js_min(y0, r.y);
        x1 = js_max(x1, r.x + r.width);
        y1 = js_max(y1, r.y + r.height);
    }
    Rect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    }
}

/// `Math.max` of two numbers (`NaN` wins).
fn js_max(a: f64, b: f64) -> f64 {
    naiad_core::jsnum::max(a, b)
}

/// `Math.min` of two numbers (`NaN` wins).
fn js_min(a: f64, b: f64) -> f64 {
    naiad_core::jsnum::min(a, b)
}
