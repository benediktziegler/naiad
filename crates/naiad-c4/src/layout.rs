// Ported from @mermaid-js/diagram-c4 13.0.0-alpha.4, `src/layout/layout.ts`,
// `src/layout/grid.ts` and `src/layout/cells.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// The label placement is based on Pele's `src/diagrams/c4/render.ts`
// (https://github.com/obsidianmd/pele), Copyright (c) 2026 kepano. MIT License.

//! Lays out a C4 diagram in px: elements measured and sized, placed in rows inside their
//! boundaries (parents before children), relations routed, their labels placed where they
//! cover least, and everything moved onto the canvas under the title. On the cell profile
//! (text output) lengths are px of an 8 × 16 cell.

use std::collections::HashMap;

use naiad_core::jsnum::{self, hypot};
use naiad_core::text::{
    Font, Inline, LabelBox, LabelOptions, Measurer, Style, VerticalMetrics, layout_label_with,
};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use crate::config::{C4Config, C4Font, Fonts, LayoutConfig};
use crate::model::{Bag, C4Model, kind_parts};
use crate::pairs::pair_places;
use crate::route::{Lanes, Route, Work, line_of, route};
use crate::shapes::{
    End, Form, Outline, Pad2, Point, Room, Sides, hit_rect, js_max, js_min, label_blockers, m,
    outline_form, shape_of, shape_size,
};

/// v12's type line: `[Person]`, `[Software System]`, `[Container: techn]`.
pub fn stereotype_text(element: &Bag) -> String {
    let name = match kind_parts(&element.kind).0 {
        "person" => "Person",
        "system" => "Software System",
        "container" => "Container",
        "component" => "Component",
        _ => "undefined",
    };
    match element.field("techn") {
        Some(t) if !t.is_empty() => format!("[{name}: {t}]"),
        _ => format!("[{name}]"),
    }
}

/// A boundary's `[type]` line, when it has a type.
pub fn boundary_type_text(boundary: &Bag) -> Option<String> {
    boundary
        .field("type")
        .filter(|t| !t.is_empty())
        .map(|t| format!("[{t}]"))
}

/// A relation's drawn label: C4Dynamic numbers its relations in model order, from 1.
pub fn relation_label_text(model: &C4Model, rel: &Bag, index: usize) -> String {
    let n = if model.c4_type.as_deref() == Some("C4Dynamic") {
        format!("{}: ", index + 1)
    } else {
        String::new()
    };
    format!("{n}{}", rel.label())
}

/// A relation's `[techn]` line, when it has one.
pub fn relation_techn_text(rel: &Bag) -> Option<String> {
    rel.field("techn")
        .filter(|t| !t.is_empty())
        .map(|t| format!("[{t}]"))
}

/// A measured label.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct Measured {
    pub text: LabelBox,
    pub font: C4Font,
}

/// A label placed with its box's top-left corner at (x, y).
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct Placed {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub text: LabelBox,
    pub font: C4Font,
}

pub(crate) fn placed(m: &Measured, x: f64, y: f64) -> Placed {
    Placed {
        x,
        y,
        width: m.text.width,
        height: m.text.height,
        text: m.text.clone(),
        font: m.font.clone(),
    }
}

/// A box.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// An element as laid out.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct ElementOut {
    pub index: usize,
    /// The element's alias (`data-id`), its AST id and its v12 kind (`external_system`).
    pub alias: String,
    pub ast: String,
    pub kind: String,
    pub shape: Form,
    pub r#box: Rect,
    pub name: Option<Placed>,
    pub type_: Option<Placed>,
    pub descr: Option<Placed>,
}

/// A boundary as laid out.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct BoundaryOut {
    pub index: usize,
    pub alias: String,
    pub ast: String,
    /// A deployment node's frame is solid; every other frame is dashed.
    pub node_kind: bool,
    pub depth: i64,
    pub r#box: Rect,
    pub label: Option<Placed>,
    pub type_: Option<Placed>,
    pub descr: Option<Placed>,
    pub head: f64,
}

/// A relation as laid out.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct RelationOut {
    pub index: usize,
    pub ast: String,
    /// v12's relation kind (`rel`, `birel`, `rel_b`, …).
    pub kind: String,
    pub from: String,
    pub to: String,
    pub route: &'static str,
    pub points: Vec<Point>,
    pub controls: Option<[Point; 2]>,
    pub start: End,
    pub end: End,
    pub start_arrow: bool,
    pub end_arrow: bool,
    pub label: Option<Placed>,
    pub techn: Option<Placed>,
    pub label_box: Option<Rect>,
    pub crowded: bool,
}

/// A laid-out C4 diagram.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct C4Layout {
    pub width: f64,
    pub height: f64,
    pub title: Option<Placed>,
    pub boundaries: Vec<BoundaryOut>,
    pub elements: Vec<ElementOut>,
    pub relations: Vec<RelationOut>,
    pub bounds: Rect,
    pub careful: bool,
    pub labels_wrap: bool,
    /// The cell size in px, on the cell profile.
    pub cell: Option<(f64, f64)>,
    /// c4-beta's legend.
    pub legend: Option<crate::beta::LegendOut>,
    /// c4-beta's text output left its legend out.
    pub legend_dropped: bool,
}

impl C4Layout {
    /// The first coordinate that is not finite, if any.
    pub fn first_non_finite(&self) -> Option<f64> {
        let mut all = vec![self.width, self.height];
        for b in &self.boundaries {
            all.extend([b.r#box.x, b.r#box.y, b.r#box.width, b.r#box.height]);
        }
        for e in &self.elements {
            all.extend([e.r#box.x, e.r#box.y, e.r#box.width, e.r#box.height]);
        }
        for r in &self.relations {
            for p in &r.points {
                all.extend([p.x, p.y]);
            }
            if let Some(b) = r.label_box {
                all.extend([b.x, b.y, b.width, b.height]);
            }
        }
        all.into_iter().find(|v| !v.is_finite())
    }
}

/// The cell profile a text render lays out on.
#[derive(Debug, Clone, Copy)]
pub struct CellUnits {
    /// px per cell across and down.
    pub size: (f64, f64),
    /// The profile's node padding down, in cells.
    pub node_pad_y: f64,
}

/// A measurer in cells read as px at `size` a cell.
pub(crate) struct CellPx<'a> {
    pub cells: &'a dyn Measurer,
    pub size: (f64, f64),
}

impl Measurer for CellPx<'_> {
    fn id(&self) -> &str {
        "c4-cells"
    }

    fn width(&self, text: &str, font: &Font, style: Style) -> f64 {
        self.cells.width(text, font, style) * self.size.0
    }

    fn metrics(&self, _font: &Font) -> VerticalMetrics {
        VerticalMetrics {
            ascent: self.size.1,
            descent: 0.0,
            line_height: self.size.1,
        }
    }
}

/// `config` on the cell grid: the profile's node padding added to `c4ShapePadding`, then each
/// length raised to its least.
pub(crate) fn cell_config(
    config: LayoutConfig,
    units: CellUnits,
    warnings: &mut Vec<Diagnostic>,
) -> LayoutConfig {
    let (sx, sy) = units.size;
    let mut out = config;
    out.c4_shape_padding = config.c4_shape_padding + units.node_pad_y * sy;
    for (key, given, least) in [
        (
            "c4ShapePadding",
            config.c4_shape_padding,
            js_max(2.0 * sx, sy),
        ),
        (
            "c4ShapeMargin",
            config.c4_shape_margin,
            js_max(2.0 * sx, 2.0 * sy),
        ),
    ] {
        let value = if key == "c4ShapePadding" {
            &mut out.c4_shape_padding
        } else {
            &mut out.c4_shape_margin
        };
        if *value >= least {
            continue;
        }
        warnings.push(Diagnostic::warning(
            "C4_CONFIG_IGNORED",
            format!(
                "c4.{key} {} leaves too little room in text output; {} is used.",
                jsnum::to_string(given),
                jsnum::to_string(least)
            ),
            Range::default(),
        ));
        *value = least;
    }
    out
}

/// The shapes' padding.
pub(crate) fn shape_room(config: &LayoutConfig, theme: &Theme) -> Room {
    let total = 2.0 * config.c4_shape_padding;
    let pad = |name: &str, base: f64| theme.padding(name, base);
    Room {
        pad: config.c4_shape_padding,
        least: config.width,
        figure: true,
        cylinder: Pad2 {
            x: pad("cylinderPaddingX", total),
            y: pad("cylinderPaddingY", total),
        },
        queue: Pad2 {
            x: pad("cylinderPaddingX", 2.0 * total) / 2.0,
            y: pad("cylinderPaddingY", 2.0 * total) / 2.0,
        },
        subroutine: Pad2 {
            x: pad("subroutinePaddingX", total),
            y: pad("subroutinePaddingY", total),
        },
    }
}

/// The shapes' padding totals raised so each keeps its border round its text on the grid.
pub(crate) fn cell_room(room: Room, size: (f64, f64)) -> Room {
    let x = 2.0 * 2.0 * size.0;
    let y = 2.0 * 1.0 * size.1;
    let least = |p: Pad2| Pad2 {
        x: js_max(p.x, x),
        y: js_max(p.y, y),
    };
    Room {
        // The text output draws a person as a box: sized with a head row, not as the figure.
        figure: false,
        cylinder: least(room.cylinder),
        queue: least(room.queue),
        subroutine: least(room.subroutine),
        ..room
    }
}

/// One element, measured and sized.
struct Node {
    index: usize,
    form: Form,
    sections: [Option<Measured>; 3],
    text_h: f64,
    dx: f64,
    dy: f64,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// The top level or one boundary.
struct Group {
    /// The boundary (`-1`: the top level).
    index: i64,
    parent: i64,
    depth: i64,
    kids: Vec<usize>,
    nodes: Vec<usize>,
    head: f64,
    head_w: f64,
    header: [Option<Measured>; 3],
    /// Its fill order: `TB`, `BT`, `LR` or `RL`; none for TB.
    direction: Option<String>,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Group {
    fn new(index: i64, parent: i64) -> Self {
        Self {
            index,
            parent,
            depth: -1,
            kids: Vec::new(),
            nodes: Vec::new(),
            head: 0.0,
            head_w: 0.0,
            header: [None, None, None],
            direction: None,
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        }
    }
}

/// The boundaries' parents with every parent cycle broken: on each cycle, the boundary first
/// in the model is moved to the top level.
pub fn broken_cycles(model: &C4Model) -> (Vec<i64>, Vec<usize>) {
    let n = model.boundaries.len() as i64;
    let mut parents: Vec<i64> = model
        .boundaries
        .iter()
        .map(|b| {
            if b.parent >= 0 && b.parent < n {
                b.parent
            } else {
                -1
            }
        })
        .collect();
    let mut state = vec![0u8; parents.len()];
    let mut moved = Vec::new();
    for start in 0..parents.len() {
        if state[start] != 0 {
            continue;
        }
        let mut walk = Vec::new();
        let mut at = start as i64;
        while at >= 0 && state[at as usize] == 0 {
            state[at as usize] = 1;
            walk.push(at as usize);
            at = parents[at as usize];
        }
        if at >= 0 && state[at as usize] == 1 {
            let from = walk.iter().position(|&w| w == at as usize).unwrap_or(0);
            let first = walk[from..].iter().copied().min().unwrap_or(at as usize);
            parents[first] = -1;
            moved.push(first);
        }
        for i in walk {
            state[i] = 2;
        }
    }
    (parents, moved)
}

/// Gives each group its fill order: its own `direction`, else its parent's, the top level's
/// the last one at the top level. `order` has parents before children.
fn set_directions(model: &C4Model, groups: &mut [Group], order: &[usize], top: Option<&str>) {
    for &gi in order {
        let g = &groups[gi];
        let own = (g.index >= 0)
            .then(|| model.boundaries[g.index as usize].direction.clone())
            .flatten();
        let direction = own.or_else(|| {
            if g.index < 0 {
                top.map(str::to_owned)
            } else {
                let p = g.parent;
                order
                    .iter()
                    .map(|&o| &groups[o])
                    .find(|o| o.index == p)
                    .and_then(|o| o.direction.clone())
            }
        });
        if direction.is_some() {
            groups[gi].direction = direction;
        }
    }
}

/// A group's fill order: whether its lines are columns, and whether they run backwards.
#[derive(Clone, Copy)]
struct Flow {
    columns: bool,
    reversed: bool,
}

fn flow_of(g: &Group) -> Flow {
    let (columns, reversed) = match g.direction.as_deref() {
        Some("BT") => (false, true),
        Some("LR") => (true, false),
        Some("RL") => (true, true),
        _ => (false, false),
    };
    Flow { columns, reversed }
}

/// Places boxes in lines from (0, 0): left to right in rows, or top to bottom in columns; a
/// reversed flow then mirrors the lines. Returns the width and height they take.
fn lines_of(
    boxes: &mut [(f64, f64, f64, f64)],
    per_row: f64,
    gap_x: f64,
    gap_y: f64,
    indent: f64,
    flow: Flow,
) -> (f64, f64) {
    let (width, height) = if flow.columns {
        let mut swapped: Vec<(f64, f64, f64, f64)> =
            boxes.iter().map(|b| (b.1, b.0, b.3, b.2)).collect();
        let (h, w) = rows(&mut swapped, per_row, gap_y, gap_x, indent);
        for (b, sw) in boxes.iter_mut().zip(&swapped) {
            b.0 = sw.1;
            b.1 = sw.0;
        }
        (w, h)
    } else {
        rows(boxes, per_row, gap_x, gap_y, indent)
    };
    if flow.reversed {
        for b in boxes.iter_mut() {
            if flow.columns {
                b.0 = width - b.0 - b.2;
            } else {
                b.1 = height - b.1 - b.3;
            }
        }
    }
    (width, height)
}

/// Places boxes left to right in rows from (0, 0); returns the width and height they take.
fn rows(
    boxes: &mut [(f64, f64, f64, f64)],
    per_row: f64,
    gap_x: f64,
    gap_y: f64,
    indent: f64,
) -> (f64, f64) {
    let n = boxes.len();
    let least = if n as f64 > per_row {
        js_min(0.0, indent)
    } else {
        0.0
    };
    let per = per_row as usize;
    let mut width: f64 = 0.0;
    let mut y = 0.0;
    let mut from = 0;
    let mut row = 0;
    while from < n {
        let to = n.min(from + per);
        let mut x = (if row == 0 { 0.0 } else { indent }) - least;
        let mut row_h: f64 = 0.0;
        for b in &boxes[from..to] {
            row_h = js_max(row_h, b.3);
        }
        for b in &mut boxes[from..to] {
            b.0 = x;
            b.1 = y;
            x += b.2 + gap_x;
        }
        width = js_max(width, x - gap_x);
        y += row_h + gap_y;
        from += per;
        row += 1;
    }
    (width, if n > 0 { y - gap_y } else { 0.0 })
}

struct Spacing {
    shape_gap_x: f64,
    shape_gap_y: f64,
    group_gap_x: f64,
    group_gap_y: f64,
    pad: f64,
    next_line_padding_x: f64,
    shape_in_row: f64,
    boundary_in_row: f64,
}

/// What lays the diagram out: the measurer, config, fonts.
struct Ctx<'a> {
    measurer: &'a dyn Measurer,
    inline: &'a Inline,
    config: LayoutConfig,
    fonts: Fonts,
    /// The router's budget: the care budget, capped by the integrator's
    /// `limits.maxLayoutWork`.
    budget: f64,
    /// The room a relation label's box adds round its text, across and down.
    label_room: (f64, f64),
    /// Whether relation labels are drawn as tags (the SVG), not bare text (the text output).
    tags: bool,
}

impl Ctx<'_> {
    fn measure(
        &self,
        text: Option<&str>,
        font: &C4Font,
        max_width: f64,
        style: Style,
    ) -> Option<Measured> {
        measure_text(self.measurer, self.inline, text, font, max_width, style)
    }
}

/// `text` laid out in `font` (upstream's `textMeasure`); none when it is missing or blank.
pub(crate) fn measure_text(
    measurer: &dyn Measurer,
    inline: &Inline,
    text: Option<&str>,
    font: &C4Font,
    max_width: f64,
    style: Style,
) -> Option<Measured> {
    let text = text?;
    if naiad_core::preprocess::js_trim(text).is_empty() {
        return None;
    }
    let f = Font {
        family: font.family.clone(),
        size: font.size,
        weight: font.weight.clamp(0.0, 1000.0) as u16,
    };
    let label = layout_label_with(
        text,
        &f,
        max_width,
        measurer,
        LabelOptions {
            inline: Some(inline),
            markdown: false,
            style,
            keep_words: true,
            ..Default::default()
        },
    );
    Some(Measured {
        text: label,
        font: font.clone(),
    })
}

fn sized(font: &C4Font, scale: f64) -> C4Font {
    C4Font {
        size: font.size * scale,
        ..font.clone()
    }
}

fn element_node(ctx: &Ctx<'_>, element: &Bag, index: usize, room: &Room) -> Node {
    let font = ctx.fonts.element(&element.kind);
    let wrap_w = if ctx.config.wrap {
        js_max(
            ctx.config.width - 2.0 * ctx.config.c4_shape_padding,
            m::MIN_WRAP_WIDTH,
        )
    } else {
        f64::INFINITY
    };
    let sections = [
        ctx.measure(Some(element.label()), font, wrap_w, Style::BOLD),
        ctx.measure(
            Some(&stereotype_text(element)),
            &sized(font, m::TYPE_SCALE),
            wrap_w,
            Style::NONE,
        ),
        ctx.measure(
            element.field("descr"),
            &sized(font, m::DESCR_SCALE),
            wrap_w,
            Style::NONE,
        ),
    ];
    let mut tw: f64 = 0.0;
    let mut text_h = 0.0;
    let mut count = 0;
    for s in sections.iter().flatten() {
        tw = js_max(tw, s.text.width);
        text_h += s.text.height;
        count += 1;
    }
    text_h += js_max(0.0, (count - 1) as f64) * m::SECTION_GAP;
    let form = shape_of(element);
    let size = shape_size(form, tw, text_h, room);
    Node {
        index,
        form,
        sections,
        text_h,
        dx: size.dx,
        dy: size.dy,
        x: 0.0,
        y: 0.0,
        w: size.w,
        h: size.h,
    }
}

/// A boundary's header, wrapped to its contents' width when both wraps are on.
fn header(ctx: &Ctx<'_>, g: &mut Group, b: &Bag, content_w: f64) {
    let f = &ctx.fonts.boundary;
    let wrap_w = if ctx.config.wrap_all {
        js_max(content_w, ctx.config.width)
    } else {
        f64::INFINITY
    };
    let label = ctx.measure(
        Some(b.label()),
        &C4Font {
            size: f.size + m::BOUNDARY_LABEL_GROW,
            ..f.clone()
        },
        wrap_w,
        Style::BOLD,
    );
    let type_text = boundary_type_text(b);
    let type_ = ctx.measure(type_text.as_deref(), f, wrap_w, Style::NONE);
    let descr = ctx.measure(
        b.field("descr"),
        &C4Font {
            size: js_max(m::MIN_FONT_SIZE, f.size - m::BOUNDARY_DESCR_SHRINK),
            ..f.clone()
        },
        wrap_w,
        Style::NONE,
    );
    let mut head = m::BOUNDARY_LABEL_TOP + label.as_ref().map_or(0.0, |l| l.text.height);
    if let Some(t) = &type_ {
        head += m::BOUNDARY_TYPE_GAP + t.text.height;
    }
    if let Some(d) = &descr {
        head += m::BOUNDARY_DESCR_GAP + d.text.height;
    }
    g.head_w = js_max(
        js_max(
            label.as_ref().map_or(0.0, |l| l.text.width),
            type_.as_ref().map_or(0.0, |l| l.text.width),
        ),
        descr.as_ref().map_or(0.0, |l| l.text.width),
    );
    g.header = [label, type_, descr];
    g.head = head;
}

/// Lays out the groups: `order` is parents before children, `order[0]` the top level.
fn place_grid(
    ctx: &Ctx<'_>,
    model: &C4Model,
    groups: &mut [Group],
    nodes: &mut [Node],
    order: &[usize],
    s: &Spacing,
) {
    // Where each group's elements and child boundaries start.
    let mut offsets: HashMap<usize, [f64; 4]> = HashMap::new();
    for &gi in order.iter().rev() {
        let top = groups[gi].index < 0;
        let flow = flow_of(&groups[gi]);
        let mut boxes: Vec<(f64, f64, f64, f64)> = groups[gi]
            .nodes
            .iter()
            .map(|&n| (nodes[n].x, nodes[n].y, nodes[n].w, nodes[n].h))
            .collect();
        let (grid_w, grid_h) = lines_of(
            &mut boxes,
            s.shape_in_row,
            s.shape_gap_x,
            s.shape_gap_y,
            s.next_line_padding_x,
            flow,
        );
        for (k, &n) in groups[gi].nodes.iter().enumerate() {
            nodes[n].x = boxes[k].0;
            nodes[n].y = boxes[k].1;
        }
        let kids = groups[gi].kids.clone();
        let mut kboxes: Vec<(f64, f64, f64, f64)> = kids
            .iter()
            .map(|&k| (groups[k].x, groups[k].y, groups[k].w, groups[k].h))
            .collect();
        let (kids_w, kids_h) = lines_of(
            &mut kboxes,
            s.boundary_in_row,
            s.group_gap_x,
            s.group_gap_y,
            0.0,
            flow,
        );
        for (k, &kid) in kids.iter().enumerate() {
            groups[kid].x = kboxes[k].0;
            groups[kid].y = kboxes[k].1;
        }
        let gap = if flow.columns {
            s.group_gap_x
        } else {
            s.group_gap_y
        };
        let nodes_size = if flow.columns { grid_w } else { grid_h };
        let kids_size = if flow.columns { kids_w } else { kids_h };
        let between = if nodes_size > 0.0 && kids_size > 0.0 {
            gap
        } else {
            0.0
        };
        // The boundaries after the elements in TB and LR, before them in BT and RL.
        let (after_nodes, after_kids) = (nodes_size + between, kids_size + between);
        let (at_nodes, at_kids) = if flow.reversed {
            (after_kids, 0.0)
        } else {
            (0.0, after_nodes)
        };
        offsets.insert(
            gi,
            if flow.columns {
                [at_nodes, 0.0, at_kids, 0.0]
            } else {
                [0.0, at_nodes, 0.0, at_kids]
            },
        );
        let content_w = if flow.columns {
            grid_w + between + kids_w
        } else {
            js_max(grid_w, kids_w)
        };
        let content_h = if flow.columns {
            js_max(grid_h, kids_h)
        } else {
            grid_h + between + kids_h
        };
        if top {
            groups[gi].w = content_w;
            groups[gi].h = content_h;
            continue;
        }
        let b = &model.boundaries[groups[gi].index as usize];
        header(ctx, &mut groups[gi], b, content_w);
        let g = &mut groups[gi];
        g.w = js_max(
            content_w + 2.0 * s.pad,
            g.head_w + 2.0 * m::BOUNDARY_HEAD_PAD_X,
        );
        g.h = g.head + s.pad + content_h + s.pad;
    }
    for &gi in order {
        let top = groups[gi].index < 0;
        let left = groups[gi].x + if top { 0.0 } else { s.pad };
        let first = groups[gi].y + if top { 0.0 } else { groups[gi].head + s.pad };
        let [nodes_x, nodes_y, kids_x, kids_y] = offsets.get(&gi).copied().unwrap_or_default();
        for &n in &groups[gi].nodes {
            nodes[n].x += left + nodes_x;
            nodes[n].y += first + nodes_y;
        }
        let depth = groups[gi].depth;
        let kids = groups[gi].kids.clone();
        for kid in kids {
            groups[kid].x += left + kids_x;
            groups[kid].y += first + kids_y;
            groups[kid].depth = depth + 1;
        }
    }
}

/// What a label should not cover, as x0, y0, x1, y1 runs.
struct Taken {
    boxes: Vec<f64>,
}

impl Taken {
    fn add(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.boxes.extend_from_slice(&[x0, y0, x1, y1]);
    }

    fn around(&mut self, x: f64, y: f64, r: f64) {
        self.add(x - r, y - r, x + r, y + r);
    }

    fn covered(&self, work: &mut Work, x0: f64, y0: f64, x1: f64, y1: f64) -> f64 {
        let t = &self.boxes;
        work.charge(t.len() as f64 / 4.0);
        let mut area = 0.0;
        let mut i = 0;
        while i < t.len() {
            let w = js_min(x1, t[i + 2]) - js_max(x0, t[i]);
            if w > 0.0 {
                let h = js_min(y1, t[i + 3]) - js_max(y0, t[i + 1]);
                if h > 0.0 {
                    area += w * h;
                }
            }
            i += 4;
        }
        area
    }
}

/// Every relation's line, as x0, y0, x1, y1 runs, each with its relation.
struct Lines {
    runs: Vec<f64>,
    owners: Vec<usize>,
}

impl Lines {
    fn add(&mut self, owner: usize, line: &[f64]) {
        let mut i = 2;
        while i < line.len() {
            self.runs
                .extend_from_slice(&[line[i - 2], line[i - 1], line[i], line[i + 1]]);
            self.owners.push(owner);
            i += 2;
        }
    }

    fn through(&self, work: &mut Work, own: usize, x0: f64, y0: f64, x1: f64, y1: f64) -> usize {
        work.charge(self.owners.len() as f64);
        let b = Sides { x0, y0, x1, y1 };
        let mut count = 0;
        for (k, &o) in self.owners.iter().enumerate() {
            if o == own {
                continue;
            }
            let i = 4 * k;
            let p = (self.runs[i], self.runs[i + 1]);
            if hit_rect(&b, p, (self.runs[i + 2] - p.0, self.runs[i + 3] - p.1)) <= 1.0 {
                count += 1;
            }
        }
        count
    }
}

/// A relation's label and `[techn]` as placed, in the grid's frame.
struct LabelPlace {
    label: Option<Measured>,
    techn: Option<Measured>,
    cx: f64,
    top: f64,
    lw: f64,
    lh: f64,
    crowded: bool,
}

struct Routed {
    index: usize,
    route: Route,
    start_arrow: bool,
    end_arrow: bool,
    place: LabelPlace,
}

struct Keep<'a> {
    taken: &'a mut Taken,
    blocked: &'a mut Taken,
    heads: &'a [f64],
    lines: &'a Lines,
    own: usize,
    work: &'a mut Work,
    tags: bool,
}

/// A placed label, for the labels after it: one to cover least of, and with tags one never to
/// cover, since a tag is opaque.
fn keep_off(keep: Option<&mut Keep<'_>>, x0: f64, y0: f64, x1: f64, y1: f64) {
    let Some(keep) = keep else { return };
    keep.taken.add(x0, y0, x1, y1);
    if keep.tags {
        keep.blocked.add(x0, y0, x1, y1);
    }
}

fn offset(v: Option<f64>) -> f64 {
    match v {
        Some(v) if v != 0.0 && !v.is_nan() => js_max(-m::MAX_OFFSET, js_min(m::MAX_OFFSET, v)),
        _ => 0.0,
    }
}

/// How much of a label box it must not cover: `blocked`, and its own heads.
fn forbidden(keep: &mut Keep<'_>, b: Sides) -> f64 {
    let mut area = keep.blocked.covered(keep.work, b.x0, b.y0, b.x1, b.y1);
    let h = keep.heads;
    keep.work.charge(h.len() as f64 / 2.0);
    let mut i = 0;
    while i < h.len() {
        let w = js_min(b.x1, h[i] + m::ARROW) - js_max(b.x0, h[i] - m::ARROW);
        let t = js_min(b.y1, h[i + 1] + m::ARROW) - js_max(b.y0, h[i + 1] - m::ARROW);
        if w > 0.0 && t > 0.0 {
            area += w * t;
        }
        i += 2;
    }
    area
}

/// The state of the search for a label's spot.
struct Search {
    best: (f64, f64, f64),
    least: f64,
    worst: f64,
    crossed: usize,
}

/// Where along the line, and how far off it, a `lw` × `lh` label goes: on the line first, then
/// beside it, in coarse steps and, when no spot is clear, finer ones. A spot that covers
/// `forbidden` is never taken while another does not.
fn clearest(
    r: &Route,
    lw: f64,
    lh: f64,
    given: (f64, f64),
    online: (f64, f64),
    keep: &mut Keep<'_>,
) -> (f64, f64, f64, bool) {
    let mut st = Search {
        best: (m::SLIDE[0], given.0, given.1),
        least: f64::INFINITY,
        worst: f64::INFINITY,
        crossed: 0,
    };
    let per_line = m::LINE_COVER * lw * lh;
    let try_at = |slides: &[f64],
                  px: f64,
                  py: f64,
                  away: f64,
                  keep: &mut Keep<'_>,
                  st: &mut Search|
     -> bool {
        for &t in slides {
            let x = r.x0 + (r.x1 - r.x0) * t + px;
            let y = r.y0 + (r.y1 - r.y0) * t + py;
            let b = Sides {
                x0: x - lw / 2.0,
                y0: y - lh / 2.0,
                x1: x + lw / 2.0,
                y1: y + lh / 2.0,
            };
            let bad = forbidden(keep, b);
            if bad > st.worst || (bad == st.worst && bad > 0.0) {
                continue;
            }
            let (lines, cost) = if bad > 0.0 {
                (0, f64::INFINITY)
            } else {
                let lines = keep
                    .lines
                    .through(keep.work, keep.own, b.x0, b.y0, b.x1, b.y1);
                let cover = keep.taken.covered(keep.work, b.x0, b.y0, b.x1, b.y1);
                (
                    lines,
                    cover + (lines as f64 + away * m::BESIDE_STEP_COST) * per_line,
                )
            };
            if bad < st.worst || cost < st.least {
                st.worst = bad;
                st.least = cost;
                st.crossed = lines;
                st.best = (t, px, py);
            }
            if bad == 0.0 && cost == 0.0 {
                return true;
            }
        }
        false
    };
    let mut ons = vec![given];
    if given != online {
        ons.push(online);
    }
    if keep.tags && !ons.contains(&(0.0, 0.0)) {
        ons.push((0.0, 0.0));
    }
    let len = hypot(r.x1 - r.x0, r.y1 - r.y0);
    let (nx, ny) = if len > 0.0 {
        (-(r.y1 - r.y0) / len, (r.x1 - r.x0) / len)
    } else {
        (0.0, 1.0)
    };
    let half = nx.abs() * (lw / 2.0) + ny.abs() * (lh / 2.0) + m::BESIDE_GAP;
    let depth = nx.abs() * lw + ny.abs() * lh;
    let (ax, ay) = (given.0 - online.0, given.1 - online.1);
    let tags = keep.tags;
    let on_line = |slides: &[f64], keep: &mut Keep<'_>, st: &mut Search| {
        ons.iter()
            .any(|&(px, py)| try_at(slides, px, py, 0.0, keep, st))
    };
    let pass = |slides: &[f64], fine: bool, split: f64, keep: &mut Keep<'_>, st: &mut Search| {
        let finer = tags && !fine;
        if on_line(slides, keep, st) || (finer && on_line(&m::FINE_SLIDE, keep, st)) {
            return true;
        }
        let step = (m::BESIDE_STEP_COST * per_line) / split;
        let mut k = 0.0;
        while k < m::BESIDE_STEPS as f64 * split && (st.worst > 0.0 || k * step < st.least) {
            for side in [1.0, -1.0] {
                let d = side * (half + (k * depth) / split);
                if try_at(slides, ax + nx * d, ay + ny * d, k / split, keep, st) {
                    return true;
                }
            }
            k += 1.0;
        }
        false
    };
    // Read before the first pass (when nothing is placed yet): every tag.
    let far = tags && st.least > 0.0;
    if !pass(&m::SLIDE, false, 1.0, keep, &mut st) && (st.worst > 0.0 || st.crossed > 0 || far) {
        let split = if tags { m::TAG_SPLIT } else { m::FINE_SPLIT };
        pass(&m::FINE_SLIDE, true, split, keep, &mut st);
    }
    let (at, dx, dy) = st.best;
    (at, dx, dy, st.worst > 0.0 || st.crossed > 0)
}

/// A relation's label and `[techn]`, measured and placed along its line.
fn place_label(
    ctx: &Ctx<'_>,
    model: &C4Model,
    rel: &Bag,
    index: usize,
    r: &Route,
    keep: Option<Keep<'_>>,
) -> LabelPlace {
    let room = if ctx.config.wrap_all {
        r.room
    } else {
        f64::INFINITY
    };
    let label_text = relation_label_text(model, rel, index);
    let label = ctx.measure(Some(&label_text), &ctx.fonts.message, room, Style::NONE);
    let techn_text = relation_techn_text(rel);
    let techn = ctx.measure(
        techn_text.as_deref(),
        &ctx.fonts.message,
        room,
        Style::ITALIC,
    );
    if label.is_none() && techn.is_none() {
        return LabelPlace {
            label: None,
            techn: None,
            cx: r.x0,
            top: r.y0,
            lw: 0.0,
            lh: 0.0,
            crowded: false,
        };
    }
    let room = ctx.label_room;
    let lw = js_max(
        label.as_ref().map_or(0.0, |l| l.text.width),
        techn.as_ref().map_or(0.0, |l| l.text.width),
    ) + room.0;
    let lh = label.as_ref().map_or(0.0, |l| l.text.height)
        + techn.as_ref().map_or(0.0, |l| l.text.height)
        + room.1;
    let beside = r.nx.abs() * (lw / 2.0) + r.ny.abs() * (lh / 2.0) + m::BESIDE_GAP;
    let aside = if r.lean != 0.0 {
        js_max(0.0, js_min(r.lean, beside - m::LEAN_SLACK))
    } else {
        beside
    };
    let mut dx = r.nx * aside + offset(rel.offset_x);
    let mut dy = r.ny * aside + offset(rel.offset_y);
    let mut at = m::SLIDE[0];
    let mut crowded = false;
    let mut keep = keep;
    if let Some(k) = keep.as_mut() {
        (at, dx, dy, crowded) = clearest(r, lw, lh, (dx, dy), (r.nx * aside, r.ny * aside), k);
    }
    let cx = r.x0 + (r.x1 - r.x0) * at + dx;
    let top = r.y0 + (r.y1 - r.y0) * at + dy - lh / 2.0;
    keep_off(keep.as_mut(), cx - lw / 2.0, top, cx + lw / 2.0, top + lh);
    LabelPlace {
        label,
        techn,
        cx,
        top,
        lw,
        lh,
        crowded,
    }
}

/// A boundary's header box, centred under the frame's top edge; none at the top level.
fn header_box(g: &Group) -> Option<Rect> {
    if g.index < 0 || g.header.iter().all(Option::is_none) {
        return None;
    }
    let y = g.y + m::BOUNDARY_LABEL_TOP;
    Some(Rect {
        x: g.x + (g.w - g.head_w) / 2.0,
        y,
        width: g.head_w,
        height: g.y + g.head - y,
    })
}

/// Lays out a C4 diagram in px; on the cell profile when `units` is given.
#[allow(clippy::too_many_arguments)]
pub fn layout_c4(
    model: &C4Model,
    section: &C4Config,
    root_wrap: Option<bool>,
    theme: &Theme,
    measurer: &dyn Measurer,
    units: Option<CellUnits>,
    warnings: &mut Vec<Diagnostic>,
) -> C4Layout {
    let config = match units {
        Some(u) => cell_config(section.layout(root_wrap), u, warnings),
        None => section.layout(root_wrap),
    };
    let cells;
    let measurer: &dyn Measurer = match units {
        Some(u) => {
            cells = CellPx {
                cells: measurer,
                size: u.size,
            };
            &cells
        }
        None => measurer,
    };
    let family = theme.value("fontFamily");
    let fonts = section.fonts(&family, warnings);
    let ctx = Ctx {
        measurer,
        inline: theme.inline(),
        config,
        fonts,
        budget: m::CARE_BUDGET.min(theme.limits().max_layout_work),
        label_room: match units {
            Some(_) => (m::TEXT_LABEL_PAD, 0.0),
            None => naiad_core::layout::units::PX_BUILDER.label_patch,
        },
        tags: units.is_none(),
    };
    let room = match units {
        Some(u) => cell_room(shape_room(&config, theme), u.size),
        None => shape_room(&config, theme),
    };
    let mut nodes: Vec<Node> = model
        .elements
        .iter()
        .enumerate()
        .map(|(i, e)| element_node(&ctx, e, i, &room))
        .collect();
    let (parents, moved) = broken_cycles(model);
    for i in moved {
        warnings.push(Diagnostic::warning(
            "C4_BOUNDARY_CYCLE",
            format!(
                "C4 boundary \"{}\" is inside itself; it is drawn at the top level",
                model.boundaries[i].alias
            ),
            Range::default(),
        ));
    }
    // Group 0 is the top level, group i + 1 boundary i.
    let mut groups: Vec<Group> = vec![Group::new(-1, -1)];
    for (i, &p) in parents.iter().enumerate() {
        groups.push(Group::new(i as i64, p));
    }
    let group_of = |i: i64| if i >= 0 { i as usize + 1 } else { 0 };
    for g in 1..groups.len() {
        let p = group_of(groups[g].parent);
        groups[p].kids.push(g);
    }
    let nb = model.boundaries.len() as i64;
    for (n, node) in nodes.iter().enumerate() {
        let parent = model.elements[node.index].parent;
        let gi = group_of(if parent < nb { parent } else { -1 });
        groups[gi].nodes.push(n);
    }
    let mut order = vec![0usize];
    let mut k = 0;
    while k < order.len() {
        let kids = groups[order[k]].kids.clone();
        order.extend(kids);
        k += 1;
    }
    set_directions(model, &mut groups, &order, model.direction.as_deref());
    let spacing = Spacing {
        shape_gap_x: 2.0 * config.c4_shape_margin,
        shape_gap_y: 2.0 * config.c4_shape_margin,
        group_gap_x: config.diagram_margin_x,
        group_gap_y: config.c4_shape_margin + config.diagram_margin_y,
        pad: config.c4_shape_margin,
        next_line_padding_x: config.next_line_padding_x,
        shape_in_row: model.shape_in_row.unwrap_or(config.c4_shape_in_row),
        boundary_in_row: model.boundary_in_row.unwrap_or(config.c4_boundary_in_row),
    };
    place_grid(&ctx, model, &mut groups, &mut nodes, &order, &spacing);
    // The outlines the router sees: the shapes first, then the frames.
    let mut boxes: Vec<Outline> = Vec::new();
    let mut element_boxes: HashMap<&str, usize> = HashMap::new();
    for node in &nodes {
        let id = boxes.len();
        boxes.push(Outline {
            x: node.x,
            y: node.y,
            width: node.w,
            height: node.h,
            form: outline_form(node.form, units.is_some()),
        });
        element_boxes
            .entry(model.elements[node.index].alias.as_str())
            .or_insert(id);
    }
    let shapes: Vec<usize> = (0..boxes.len()).collect();
    let mut frames: HashMap<&str, usize> = HashMap::new();
    let mut frame_list = Vec::new();
    for &gi in &order {
        let g = &groups[gi];
        if g.index < 0 {
            continue;
        }
        let id = boxes.len();
        boxes.push(Outline {
            x: g.x,
            y: g.y,
            width: g.w,
            height: g.h,
            form: Form::Frame,
        });
        frame_list.push(id);
        frames
            .entry(model.boundaries[g.index as usize].alias.as_str())
            .or_insert(id);
    }
    let end_of = |alias: &str| {
        element_boxes
            .get(alias)
            .or_else(|| frames.get(alias))
            .copied()
    };
    let (routed, careful) = route_all(
        &ctx,
        model,
        &end_of,
        &boxes,
        &shapes,
        &frame_list,
        &groups,
        &order,
    );
    let title = ctx.measure(
        model.title.as_deref(),
        &C4Font {
            family: family.clone(),
            size: m::TITLE_FONT_SIZE,
            weight: 400.0,
        },
        f64::INFINITY,
        Style::NONE,
    );
    assemble(
        model,
        &nodes,
        &groups,
        &order,
        &routed,
        careful,
        title.as_ref(),
        &config,
        units.map(|u| u.size),
    )
}

#[allow(clippy::too_many_arguments)]
fn route_all(
    ctx: &Ctx<'_>,
    model: &C4Model,
    end_of: &dyn Fn(&str) -> Option<usize>,
    boxes: &[Outline],
    shapes: &[usize],
    frames: &[usize],
    groups: &[Group],
    order: &[usize],
) -> (Vec<Routed>, bool) {
    let mut drawn: Vec<(usize, usize, usize)> = Vec::new();
    for (index, rel) in model.relations.iter().enumerate() {
        let (Some(a), Some(b)) = (end_of(&rel.from), end_of(&rel.to)) else {
            continue;
        };
        drawn.push((index, a, b));
    }
    // A one-line tag's height and a gap either side: the step between tagged lines side by side.
    let line = ctx.measure(Some("X"), &ctx.fonts.message, f64::INFINITY, Style::NONE);
    let tag_step = match (&line, ctx.tags) {
        (Some(l), true) => l.text.height + ctx.label_room.1 + 2.0 * m::BESIDE_GAP,
        _ => 0.0,
    };
    let ends: Vec<(usize, usize)> = drawn.iter().map(|&(_, a, b)| (a, b)).collect();
    let places = pair_places(&ends, boxes, tag_step);
    let mut careful = true;
    let mut taken = Taken { boxes: Vec::new() };
    let mut blocked = Taken { boxes: Vec::new() };
    // What a label must never cover: every shape (a person's head and body) and every boundary
    // header; with tags, also every label placed before it.
    let parts: Vec<(f64, f64, f64, f64)> = shapes
        .iter()
        .flat_map(|&s| label_blockers(&boxes[s]))
        .collect();
    let clear = if ctx.tags { m::TAG_CLEAR } else { 0.0 };
    for &(x, y, w, h) in &parts {
        blocked.add(x - clear, y - clear, x + w + clear, y + h + clear);
    }
    for &(x, y, w, h) in &parts {
        taken.add(
            x + m::LABEL_EDGE,
            y + m::LABEL_EDGE,
            x + w - m::LABEL_EDGE,
            y + h - m::LABEL_EDGE,
        );
    }
    let mut lanes = Lanes::new(Work::new(ctx.budget));
    for &f in frames {
        lanes.frame(&boxes[f]);
    }
    let mut routes: Vec<(Route, bool, bool, Vec<f64>)> = Vec::new();
    for (k, &(index, a, b)) in drawn.iter().enumerate() {
        let rel = &model.relations[index];
        if lanes.work.done() {
            careful = false;
        }
        let others = if lanes.work.done() {
            None
        } else {
            Some(shapes)
        };
        let place = places.get(k).copied().unwrap_or_default();
        let mut r = route(a, b, boxes, place.shift, place.place, others, &mut lanes);
        // A straight line spaced a tag from the next keeps its label on it.
        if place.spaced && r.kind == "line" {
            r.nx = 0.0;
            r.ny = 0.0;
        }
        let start_arrow = rel.kind == "birel" || rel.kind == "rel_b";
        let end_arrow = rel.kind != "rel_b";
        let p = &r.points;
        let n = p.len();
        let mut heads = Vec::new();
        if start_arrow {
            heads.extend_from_slice(&[p[0], p[1]]);
        }
        if end_arrow {
            heads.extend_from_slice(&[p[n - 2], p[n - 1]]);
        }
        let mut i = 0;
        while i < heads.len() {
            taken.around(heads[i], heads[i + 1], m::ARROW);
            i += 2;
        }
        routes.push((r, start_arrow, end_arrow, heads));
    }
    let mut lines = Lines {
        runs: Vec::new(),
        owners: Vec::new(),
    };
    for (k, (r, ..)) in routes.iter().enumerate() {
        lines.add(k, &line_of(&r.points, r.controls.as_deref()));
    }
    for &gi in order {
        if let Some(b) = header_box(&groups[gi]) {
            taken.add(b.x, b.y, b.x + b.width, b.y + b.height);
            blocked.add(b.x, b.y, b.x + b.width, b.y + b.height);
        }
    }
    let mut list = Vec::new();
    let mut work = lanes.work;
    for (k, (r, start_arrow, end_arrow, heads)) in routes.into_iter().enumerate() {
        let (index, ..) = drawn[k];
        if work.done() {
            careful = false;
        }
        let keep = if work.done() {
            None
        } else {
            Some(Keep {
                taken: &mut taken,
                blocked: &mut blocked,
                heads: &heads,
                lines: &lines,
                own: k,
                work: &mut work,
                tags: ctx.tags,
            })
        };
        let place = place_label(ctx, model, &model.relations[index], index, &r, keep);
        list.push(Routed {
            index,
            route: r,
            start_arrow,
            end_arrow,
            place,
        });
    }
    (list, careful)
}

/// Everything drawn, in the grid's frame: x0, y0, x1, y1 (zeros when nothing is).
fn extent(nodes: &[Node], groups: &[Group], order: &[usize], routed: &[Routed]) -> [f64; 4] {
    let mut x0 = f64::INFINITY;
    let mut y0 = f64::INFINITY;
    let mut x1 = f64::NEG_INFINITY;
    let mut y1 = f64::NEG_INFINITY;
    let mut grow = |x: f64, y: f64, w: f64, h: f64| {
        x0 = js_min(x0, x);
        y0 = js_min(y0, y);
        x1 = js_max(x1, x + w);
        y1 = js_max(y1, y + h);
    };
    for &gi in order {
        let g = &groups[gi];
        if g.index >= 0 {
            grow(g.x, g.y, g.w, g.h);
        }
    }
    for n in nodes {
        grow(n.x, n.y, n.w, n.h);
    }
    for r in routed {
        let mut pts = r.route.points.clone();
        if let Some(c) = &r.route.controls {
            pts.extend_from_slice(c);
        }
        let mut i = 0;
        while i + 1 < pts.len() {
            grow(pts[i], pts[i + 1], 0.0, 0.0);
            i += 2;
        }
        if r.place.label.is_some() || r.place.techn.is_some() {
            grow(
                r.place.cx - r.place.lw / 2.0,
                r.place.top,
                r.place.lw,
                r.place.lh,
            );
        }
    }
    if x0 == f64::INFINITY {
        [0.0, 0.0, 0.0, 0.0]
    } else {
        [x0, y0, x1, y1]
    }
}

#[allow(clippy::too_many_arguments)]
fn assemble(
    model: &C4Model,
    nodes: &[Node],
    groups: &[Group],
    order: &[usize],
    routed: &[Routed],
    careful: bool,
    title: Option<&Measured>,
    config: &LayoutConfig,
    cell: Option<(f64, f64)>,
) -> C4Layout {
    let [x0, y0, x1, y1] = extent(nodes, groups, order, routed);
    let (mx, my) = (config.diagram_margin_x, config.diagram_margin_y);
    let content_w = js_max(x1 - x0, title.map_or(0.0, |t| t.text.width));
    let content_h = y1 - y0;
    let title_row = if title.is_some() { m::TITLE_ROW } else { 0.0 };
    let ox = mx - x0 + (content_w - (x1 - x0)) / 2.0;
    let oy = my + title_row - y0;
    let title = title.map(|t| {
        placed(
            t,
            mx + (content_w - t.text.width) / 2.0,
            my + (title_row - t.text.height) / 2.0,
        )
    });
    let content = Rect {
        x: mx,
        y: my + title_row,
        width: content_w,
        height: content_h,
    };
    let box_at = |x: f64, y: f64, w: f64, h: f64| Rect {
        x: x + ox,
        y: y + oy,
        width: w,
        height: h,
    };
    let boundaries = order
        .iter()
        .map(|&gi| &groups[gi])
        .filter(|g| g.index >= 0)
        .map(|g| {
            let centre_x = g.x + ox + g.w / 2.0;
            let mut y = g.y + oy + m::BOUNDARY_LABEL_TOP;
            let gaps = [0.0, m::BOUNDARY_TYPE_GAP, m::BOUNDARY_DESCR_GAP];
            let mut out: [Option<Placed>; 3] = [None, None, None];
            for (k, mm) in g.header.iter().enumerate() {
                if let Some(mm) = mm {
                    y += gaps[k];
                    out[k] = Some(placed(mm, centre_x - mm.text.width / 2.0, y));
                    y += mm.text.height;
                }
            }
            let [label, type_, descr] = out;
            let bag = &model.boundaries[g.index as usize];
            BoundaryOut {
                index: g.index as usize,
                alias: bag.alias.clone(),
                ast: bag.ast.clone(),
                node_kind: bag.node_kind.is_some(),
                depth: g.depth,
                r#box: box_at(g.x, g.y, g.w, g.h),
                label,
                type_,
                descr,
                head: g.head,
            }
        })
        .collect();
    let elements = nodes
        .iter()
        .map(|n| {
            let centre_x = n.x + ox + n.w / 2.0 + n.dx;
            let mut y = n.y + oy + n.h / 2.0 + n.dy - n.text_h / 2.0;
            let mut out: [Option<Placed>; 3] = [None, None, None];
            for (k, mm) in n.sections.iter().enumerate() {
                if let Some(mm) = mm {
                    out[k] = Some(placed(mm, centre_x - mm.text.width / 2.0, y));
                    y += mm.text.height + m::SECTION_GAP;
                }
            }
            let [name, type_, descr] = out;
            let bag = &model.elements[n.index];
            ElementOut {
                index: n.index,
                alias: bag.alias.clone(),
                ast: bag.ast.clone(),
                kind: bag.kind.clone(),
                shape: n.form,
                r#box: box_at(n.x, n.y, n.w, n.h),
                name,
                type_,
                descr,
            }
        })
        .collect();
    let relations = routed
        .iter()
        .map(|r| {
            let at = |x: f64, y: f64| Point {
                x: x + ox,
                y: y + oy,
            };
            let pts: Vec<Point> = r
                .route
                .points
                .chunks(2)
                .filter(|c| c.len() == 2)
                .map(|c| at(c[0], c[1]))
                .collect();
            let c: Vec<Point> = r
                .route
                .controls
                .as_ref()
                .map(|c| {
                    c.chunks(2)
                        .filter(|c| c.len() == 2)
                        .map(|c| at(c[0], c[1]))
                        .collect()
                })
                .unwrap_or_default();
            let first = pts[0];
            let last = pts[pts.len() - 1];
            let top = r.place.top + oy;
            let cx = r.place.cx + ox;
            let (lw, lh) = (r.place.lw, r.place.lh);
            // The label and `[techn]` stacked in the middle of the box.
            let label_h = r.place.label.as_ref().map_or(0.0, |l| l.text.height);
            let text_top =
                top + (lh - label_h - r.place.techn.as_ref().map_or(0.0, |l| l.text.height)) / 2.0;
            let label = r
                .place
                .label
                .as_ref()
                .map(|l| placed(l, cx - l.text.width / 2.0, text_top));
            let techn = r
                .place
                .techn
                .as_ref()
                .map(|t| placed(t, cx - t.text.width / 2.0, text_top + label_h));
            let has = label.is_some() || techn.is_some();
            let bag = &model.relations[r.index];
            RelationOut {
                index: r.index,
                ast: bag.ast.clone(),
                kind: bag.kind.clone(),
                from: bag.from.clone(),
                to: bag.to.clone(),
                route: r.route.kind,
                points: pts.clone(),
                controls: (c.len() == 2).then(|| [c[0], c[1]]),
                start: End {
                    x: first.x,
                    y: first.y,
                    dx: r.route.sdx,
                    dy: r.route.sdy,
                },
                end: End {
                    x: last.x,
                    y: last.y,
                    dx: r.route.edx,
                    dy: r.route.edy,
                },
                start_arrow: r.start_arrow,
                end_arrow: r.end_arrow,
                label,
                techn,
                label_box: has.then_some(Rect {
                    x: cx - lw / 2.0,
                    y: top,
                    width: lw,
                    height: lh,
                }),
                crowded: r.place.crowded,
            }
        })
        .collect();
    let bounds = match &title {
        Some(t) => {
            let x = js_min(content.x, t.x);
            let y = js_min(content.y, t.y);
            let right = js_max(content.x + content.width, t.x + t.width);
            let bottom = js_max(content.y + content.height, t.y + t.height);
            Rect {
                x,
                y,
                width: right - x,
                height: bottom - y,
            }
        }
        None => content,
    };
    C4Layout {
        width: content_w + 2.0 * mx,
        height: title_row + content_h + 2.0 * my,
        title,
        boundaries,
        elements,
        relations,
        bounds,
        careful,
        labels_wrap: config.wrap_all,
        cell,
        legend: None,
        legend_dropped: false,
    }
}
