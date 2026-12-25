// Ported from @mermaid-js/diagram-json 13.0.0-beta.5, `src/layout/layout.ts`,
// `src/layout/metrics.ts`, `src/layout/wrap.ts` and `src/layout/align.ts`, and from
// @mermaid-js/shared 13.0.0-beta.2, `src/svg/document.ts` (`styleCache`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Measures the boxes and lays them out on the layered engine: a node per box, an edge from
//! each row with boxes of its own to each of them, leaving the row's middle on the side that
//! faces the child (a port, D794) and entering the child's header. The ranks are then aligned
//! on their incoming side (#1539).
//!
//! Not ported: YAML alias edges and their routing (`alias-route.ts`, `alias-ports.ts`), which
//! come with the YAML diagrams.

use std::collections::HashMap;

use naiad_core::Diagnostic;
use naiad_core::layout::units::EngineMetrics;
use naiad_core::layout::{
    Dir, EdgeHeads, EdgePort, EdgePorts, EdgeRouting, GraphEngine, LayoutEdge, LayoutError,
    LayoutGraph, LayoutModel, LayoutNode, LayoutSpacing, RoutePoint, Side, layout_with,
};
use naiad_core::shared::graph::text_style;
use naiad_core::svg::{CheckedStyle, check_color, check_style_joined, join_style};
use naiad_core::text::{Font, LabelBox, Measurer, Run, Style};
use naiad_core::theme::Theme;

use crate::boxes::{CellKind, JsonBox, Row, json_boxes};
use crate::config::Options;
use crate::model::{JsonModel, Styled};

/// The room a folded row takes for its marker, before the value's text and after it.
#[allow(missing_docs)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fold {
    pub before: f64,
    pub after: f64,
}

/// The lengths of a drawing: the px table, or the text output's cell table.
#[allow(missing_docs)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// Between the box's side and its text.
    pub pad_x: f64,
    /// Above and below a row's text.
    pub row_pad_y: f64,
    /// Above and below the header's text.
    pub header_pad_y: f64,
    /// Between the key column and the value column.
    pub column_gap: f64,
    /// A colour swatch's side, and the gap between it and the value's text.
    pub swatch: f64,
    pub swatch_gap: f64,
    pub swatch_radius: f64,
    /// The header's font weight.
    pub header_weight: u16,
    /// The width of the rule under the header and of the rules between rows.
    pub rule: f64,
    /// The width of an edge (D795).
    pub edge: f64,
    /// A port dot's radius and the width of its ring.
    pub port_radius: f64,
    pub port_ring: f64,
    /// The collapsed marker: three dots `dot` wide, `dot_gap` apart.
    pub dot: f64,
    pub dot_gap: f64,
    pub fold: Fold,
    /// Between boxes in a rank, between ranks, and between edges.
    pub spacing: LayoutSpacing,
    /// Around the drawing.
    pub diagram_padding: f64,
    /// The frame a text box draws around its rows.
    pub frame: f64,
    /// The rule under a text box's header.
    pub header_rule: f64,
    /// The grid pitch, in cells.
    pub grid: Option<f64>,
    /// The engine's lengths, in cells.
    pub engine: Option<EngineMetrics>,
    /// Px per unit across.
    pub px_per_unit: f64,
}

/// The px table.
pub const JSON_METRICS: Metrics = Metrics {
    pad_x: 14.0,
    row_pad_y: 8.0,
    header_pad_y: 10.0,
    column_gap: 16.0,
    swatch: 12.0,
    swatch_gap: 8.0,
    swatch_radius: 3.0,
    header_weight: 700,
    rule: 1.0,
    edge: 1.5,
    port_radius: 4.0,
    port_ring: 2.0,
    dot: 4.0,
    dot_gap: 3.0,
    fold: Fold {
        before: 0.0,
        after: 8.0 + 3.0 * 4.0 + 2.0 * 3.0,
    },
    spacing: LayoutSpacing {
        node: 24.0,
        rank: 80.0,
        edge: 20.0,
    },
    diagram_padding: 8.0,
    frame: 0.0,
    header_rule: 0.0,
    grid: None,
    engine: None,
    px_per_unit: 1.0,
};

// ---- wrap.ts ------------------------------------------------------------------------------

/// Cuts `word` into pieces of at most `max` px, by the sum of its characters' widths.
fn pieces(word: &str, max: f64, font: &Font, m: &dyn Measurer, style: Style) -> Vec<String> {
    let mut out = Vec::new();
    let mut piece = String::new();
    let mut width = 0.0;
    for ch in word.chars() {
        let w = m.width(ch.encode_utf8(&mut [0; 4]), font, style);
        if !piece.is_empty() && width + w > max {
            out.push(std::mem::take(&mut piece));
            width = 0.0;
        }
        piece.push(ch);
        width += w;
    }
    out.push(piece);
    out
}

/// The lines of `text`: each at most `max` px wide unless one character is wider.
fn break_lines(text: &str, max: f64, font: &Font, m: &dyn Measurer, style: Style) -> Vec<String> {
    let fits = |s: &str| m.width(s, font, style) <= max;
    let mut lines = Vec::new();
    let mut line: Option<String> = None;
    for word in text.split(' ') {
        if let Some(l) = &line {
            let joined = format!("{l} {word}");
            if fits(&joined) {
                line = Some(joined);
                continue;
            }
        }
        if let Some(l) = line.take() {
            lines.push(l);
        }
        if fits(word) {
            line = Some(word.to_owned());
            continue;
        }
        let mut cut = pieces(word, max, font, m, style);
        line = cut.pop();
        lines.extend(cut);
    }
    lines.push(line.unwrap_or_default());
    lines
}

/// `text` as a label of lines at most `max` px wide, left-aligned.
pub fn wrapped(text: &str, max: f64, font: &Font, m: &dyn Measurer, style: Style) -> LabelBox {
    wrapped_lines(std::slice::from_ref(&text), max, font, m, style)
}

/// [`wrapped`] for text already split into lines, each wrapped on its own.
pub fn wrapped_lines<S: AsRef<str>>(
    parts: &[S],
    max: f64,
    font: &Font,
    m: &dyn Measurer,
    style: Style,
) -> LabelBox {
    let mut lines = Vec::new();
    for part in parts {
        let part = part.as_ref();
        if m.width(part, font, style) <= max {
            lines.push(part.to_owned());
        } else {
            lines.extend(break_lines(part, max, font, m, style));
        }
    }
    let metrics = m.metrics(font);
    let widths: Vec<f64> = lines.iter().map(|t| m.width(t, font, style)).collect();
    let width = widths
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, naiad_core::jsnum::max);
    LabelBox {
        lines: lines
            .iter()
            .zip(&widths)
            // Upstream's runs carry `style` as a number, which its writer's `spanAttrs` does not
            // read: the text element's own attributes draw the style.
            .map(|(t, &w)| vec![Run::text(t.clone(), Style::NONE, w)])
            .collect(),
        indents: vec![0.0; lines.len()],
        widths,
        width,
        height: metrics.line_height * lines.len() as f64,
        line_height: metrics.line_height,
        baseline: metrics.ascent,
        left: true,
        baselines: None,
        nested_link: None,
    }
}

/// One line of text as a label, drawn exactly as given.
fn line(text: &str, font: &Font, m: &dyn Measurer, style: Style) -> LabelBox {
    wrapped(text, f64::INFINITY, font, m, style)
}

// ---- styles -------------------------------------------------------------------------------

/// The checked style of a thing from its classes' declarations, then its own; one check per
/// distinct list (upstream's `styleCache`). `base` names classes every thing takes first.
struct StyleCache {
    base: Vec<String>,
    styles: HashMap<String, CheckedStyle>,
}

impl StyleCache {
    fn get(
        &mut self,
        defs: &HashMap<&str, &[String]>,
        classes: &[String],
        own: &[String],
        warnings: &mut Vec<Diagnostic>,
    ) -> CheckedStyle {
        let mut decls: Vec<String> = Vec::new();
        let mut add = |list: &[String]| {
            for s in join_style(list) {
                decls.push(naiad_core::preprocess::js_trim(&s).to_owned());
            }
        };
        for name in self.base.iter().chain(classes) {
            add(defs.get(name.as_str()).copied().unwrap_or(&[]));
        }
        add(own);
        let key = decls.join(";");
        if let Some(s) = self.styles.get(&key) {
            return s.clone();
        }
        let s = check_style_joined(&decls, warnings);
        self.styles.insert(key, s.clone());
        s
    }
}

/// The checked style of each value a `class` or `style` names (#1525). `classDef default` is
/// under every box's, as in flowchart (D830), and no row's.
struct StylesOf<'m> {
    defs: HashMap<&'m str, &'m [String]>,
    styled: HashMap<&'m str, &'m Styled>,
    rows: StyleCache,
    boxes: Option<StyleCache>,
}

impl<'m> StylesOf<'m> {
    fn new(model: &'m JsonModel) -> Self {
        let mut defs = HashMap::new();
        for c in &model.class_defs {
            defs.insert(c.name.as_str(), c.styles.as_slice());
        }
        let by_default = defs.contains_key("default");
        StylesOf {
            styled: model.styled.iter().map(|s| (s.ast.as_str(), s)).collect(),
            rows: StyleCache {
                base: Vec::new(),
                styles: HashMap::new(),
            },
            boxes: by_default.then(|| StyleCache {
                base: vec!["default".into()],
                styles: HashMap::new(),
            }),
            defs,
        }
    }

    fn of_box(&mut self, ast: &str, warnings: &mut Vec<Diagnostic>) -> Option<CheckedStyle> {
        let s = self.styled.get(ast).copied();
        if s.is_none() && self.boxes.is_none() {
            return None;
        }
        let (classes, own) = s.map_or((&[][..], &[][..]), |s| (&s.classes[..], &s.styles[..]));
        let cache = self.boxes.as_mut().unwrap_or(&mut self.rows);
        Some(cache.get(&self.defs, classes, own, warnings))
    }

    fn of_row(&mut self, ast: &str, warnings: &mut Vec<Diagnostic>) -> Option<CheckedStyle> {
        let s = self.styled.get(ast).copied()?;
        Some(self.rows.get(&self.defs, &s.classes, &s.styles, warnings))
    }
}

/// The style of a row in a box styled `box_style`: its own text part over the box's.
fn row_style(own: Option<CheckedStyle>, box_style: Option<&CheckedStyle>) -> Option<CheckedStyle> {
    let (own, b) = match (own, box_style) {
        (Some(own), Some(b)) => (own, b),
        (own, _) => return own,
    };
    let mut text = b.text.clone();
    text.extend(&own.text);
    Some(CheckedStyle {
        shape: own.shape,
        text,
    })
}

// ---- measuring ----------------------------------------------------------------------------

/// A row, measured.
#[allow(missing_docs)]
#[derive(Debug, Clone)]
pub struct RowView {
    pub row: Row,
    pub key: Option<LabelBox>,
    pub value: LabelBox,
    /// A hex colour value's swatch colour.
    pub swatch: Option<String>,
    /// Where the value's text starts in the value column.
    pub offset: f64,
    /// Its top, from the box's top.
    pub y: f64,
    pub height: f64,
    pub style: Option<CheckedStyle>,
}

/// A box, measured.
#[allow(missing_docs)]
#[derive(Debug, Clone)]
pub struct BoxView {
    pub id: String,
    pub json: JsonBox,
    pub header: Option<LabelBox>,
    pub header_height: f64,
    pub key_x: f64,
    pub value_x: f64,
    pub rows: Vec<RowView>,
    pub width: f64,
    pub height: f64,
    pub style: Option<CheckedStyle>,
}

/// `/^#(?:[0-9a-f]{3}|[0-9a-f]{6})$/i`.
fn is_hex(s: &str) -> bool {
    s.strip_prefix('#')
        .is_some_and(|h| (h.len() == 3 || h.len() == 6) && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The colour of a hex colour value that passes core's colour check.
fn swatch_of(row: &Row) -> Option<String> {
    let text = row.swatch_text.as_ref().unwrap_or(&row.text);
    (row.kind == CellKind::String && is_hex(text))
        .then(|| check_color(text))
        .flatten()
}

struct Measure<'a> {
    measurer: &'a dyn Measurer,
    max_value_width: f64,
}

fn measure_box(
    b: JsonBox,
    base: &Font,
    m: &Measure<'_>,
    styles: &mut StylesOf<'_>,
    boxed: &std::collections::HashSet<String>,
    metrics: &Metrics,
    warnings: &mut Vec<Diagnostic>,
) -> BoxView {
    let mm = metrics;
    let frame = mm.frame;
    let style = styles.of_box(&b.ast, warnings);
    let (font, bits) = match &style {
        Some(s) => text_style(s, base),
        None => (base.clone(), Style::NONE),
    };
    let header = b.header.as_ref().map(|h| {
        line(
            h,
            &Font {
                weight: mm.header_weight,
                ..font.clone()
            },
            m.measurer,
            Style(bits.0 & Style::ITALIC.0),
        )
    });
    // A stub (D834) is its header and the collapsed marker: no rule, and room for the marker.
    let stub = b.stub && header.is_some();
    let header_height = match &header {
        Some(h) => {
            frame + h.height + 2.0 * mm.header_pad_y + if stub { 0.0 } else { mm.header_rule }
        }
        None => 0.0,
    };
    let mut key_width = 0.0f64;
    let mut value_width = 0.0f64;
    let mut y = if header.is_some() {
        header_height
    } else {
        frame
    };
    let mut rows = Vec::with_capacity(b.rows.len());
    for row in &b.rows {
        // A class on a box does not reach the box's summary row in its parent (D793).
        let own_style = if boxed.contains(&row.ast) {
            None
        } else {
            styles.of_row(&row.ast, warnings)
        };
        let own = row_style(own_style, style.as_ref());
        let (row_font, row_bits) = match &own {
            Some(s) => text_style(s, base),
            None => (font.clone(), bits),
        };
        let key = row
            .key
            .as_ref()
            .map(|k| line(k, &row_font, m.measurer, row_bits));
        let italic = if row.kind == CellKind::Null {
            Style::ITALIC.0
        } else {
            0
        };
        let value = wrapped_lines(
            row.lines
                .as_deref()
                .unwrap_or(std::slice::from_ref(&row.text)),
            m.max_value_width,
            &row_font,
            m.measurer,
            Style(row_bits.0 | italic),
        );
        let swatch = swatch_of(row);
        let fold = if row.folded {
            mm.fold
        } else {
            Fold {
                before: 0.0,
                after: 0.0,
            }
        };
        let offset = (if swatch.is_some() {
            mm.swatch + mm.swatch_gap
        } else {
            0.0
        }) + fold.before;
        let height = naiad_core::jsnum::max(
            naiad_core::jsnum::max(key.as_ref().map_or(0.0, |k| k.height), value.height),
            if swatch.is_some() { mm.swatch } else { 0.0 },
        ) + 2.0 * mm.row_pad_y;
        key_width = naiad_core::jsnum::max(key_width, key.as_ref().map_or(0.0, |k| k.width));
        value_width = naiad_core::jsnum::max(value_width, offset + value.width + fold.after);
        rows.push(RowView {
            row: row.clone(),
            key,
            value,
            swatch,
            offset,
            y,
            height,
            style: own,
        });
        y += height;
    }
    let keyed = rows.iter().any(|r| r.key.is_some());
    let key_x = frame + mm.pad_x;
    let value_x = key_x
        + if keyed {
            key_width + mm.column_gap
        } else {
            0.0
        };
    let header_room = header.as_ref().map_or(0.0, |h| {
        h.width
            + if stub {
                mm.fold.before + mm.fold.after
            } else {
                0.0
            }
    });
    let width =
        naiad_core::jsnum::max(value_x + value_width, key_x + header_room) + mm.pad_x + frame;
    BoxView {
        id: b.ast.clone(),
        json: b,
        header,
        header_height,
        key_x,
        value_x,
        rows,
        width,
        height: y + frame,
        style,
    }
}

// ---- the graph ----------------------------------------------------------------------------

/// The id of the edge into the box `child`: every box but the root has one.
pub fn edge_id(child: &str) -> String {
    format!("edge:{child}")
}

/// The id of an alias edge from row `row_ast` to box `target`.
pub fn alias_edge_id(row_ast: &str, target: &str) -> String {
    format!("alias:{row_ast}:{target}")
}

/// Where an edge enters its child, by the direction (#1524).
pub(crate) fn target_port(child: &BoxView, direction: Dir) -> EdgePort {
    match direction {
        Dir::TB | Dir::BT => EdgePort {
            offset: child.width / 2.0,
            side: Some(if direction == Dir::TB {
                Side::Top
            } else {
                Side::Bottom
            }),
        },
        _ => EdgePort {
            offset: if child.header_height > 0.0 {
                child.header_height / 2.0
            } else {
                child.height / 2.0
            },
            side: Some(if direction == Dir::LR {
                Side::Left
            } else {
                Side::Right
            }),
        },
    }
}

/// An edge from each row with boxes of its own to each of them, and from each alias row to
/// its targets (`include_aliases`).
fn edges_of(boxes: &[BoxView], direction: Dir, include_aliases: bool) -> Vec<LayoutEdge> {
    let mut by_id: HashMap<&str, &BoxView> = HashMap::new();
    for b in boxes {
        by_id.insert(b.id.as_str(), b);
    }
    let mut edges = Vec::new();
    for b in boxes {
        for rv in &b.rows {
            let offset = rv.y + rv.height / 2.0;
            let (targets, alias) = match (&rv.row.children, &rv.row.aliases) {
                (Some(c), _) => (c, false),
                (None, Some(a)) if include_aliases => (a, true),
                _ => continue,
            };
            for id in targets {
                let Some(child) = by_id.get(id.as_str()) else {
                    continue;
                };
                edges.push(LayoutEdge {
                    id: if alias {
                        alias_edge_id(&rv.row.ast, &child.id)
                    } else {
                        edge_id(&child.id)
                    },
                    source: b.id.clone(),
                    target: child.id.clone(),
                    min_len: 1.0,
                    // No arrowhead (D795), so the line is not shortened at either end.
                    heads: Some(EdgeHeads {
                        source: false,
                        target: false,
                    }),
                    ports: EdgePorts {
                        source: Some(EdgePort { offset, side: None }),
                        target: Some(target_port(child, direction)),
                    },
                    ..LayoutEdge::default()
                });
            }
        }
    }
    edges
}

/// The direction a model's `direction` names.
pub fn dir_of(direction: &str) -> Dir {
    match direction {
        "TB" => Dir::TB,
        "BT" => Dir::BT,
        "RL" => Dir::RL,
        _ => Dir::LR,
    }
}

/// The measured boxes and the graph to lay out.
#[allow(missing_docs)]
pub struct Prepared {
    pub boxes: Vec<BoxView>,
    pub graph: LayoutGraph,
}

/// Measures the model's boxes and builds the graph, in `metrics`' units.
pub fn prepare_json(
    model: &JsonModel,
    options: &Options,
    theme: &Theme,
    measurer: &dyn Measurer,
    metrics: &Metrics,
    warnings: &mut Vec<Diagnostic>,
) -> Prepared {
    let font = Font {
        family: theme.value("fontFamily"),
        size: theme.number("fontSize"),
        weight: 400,
    };
    // `json.maxValueWidth` is px: in cells it is that many px over a cell's width.
    let m = Measure {
        measurer,
        max_value_width: options.max_value_width / metrics.px_per_unit,
    };
    let views = json_boxes(model, options.collapse_depth);
    let boxed = views.iter().map(|b| b.ast.clone()).collect();
    let mut styles = StylesOf::new(model);
    let boxes: Vec<BoxView> = views
        .into_iter()
        .map(|b| measure_box(b, &font, &m, &mut styles, &boxed, metrics, warnings))
        .collect();
    let direction = dir_of(&model.direction);
    let graph = LayoutGraph {
        direction,
        nodes: boxes
            .iter()
            .map(|b| LayoutNode {
                id: b.id.clone(),
                width: b.width,
                height: b.height,
                ..LayoutNode::default()
            })
            .collect(),
        edges: edges_of(&boxes, direction, metrics.grid.is_none()),
        spacing: metrics.spacing,
        diagram_padding: Some(metrics.diagram_padding),
        routing: Some(EdgeRouting::Stepped),
        grid: metrics.grid,
        metrics: metrics.engine,
        ..LayoutGraph::default()
    };
    Prepared { boxes, graph }
}

/// A laid-out JSON diagram.
pub struct JsonLayout {
    /// The layout, its ranks aligned.
    pub model: LayoutModel,
    /// The measured boxes and the graph.
    pub json: Prepared,
}

/// The [`LayoutError`] of [`layout_json`] when routing the alias edges would take more than the
/// render's `max_layout_work` (naiad's own `LAYOUT_LIMIT`).
pub const ROUTING_LIMIT: &str = "The diagram is too large to lay out: naiad stops routing its \
                                 alias edges after a bounded amount of work.";

/// Measures the model and lays it out, the boxes of a rank aligned on their incoming side
/// (#1539).
///
/// # Errors
///
/// The layout engine's error, or [`ROUTING_LIMIT`](crate::ROUTING_LIMIT).
#[allow(clippy::too_many_arguments)]
pub fn layout_json(
    model: &JsonModel,
    options: &Options,
    theme: &Theme,
    measurer: &dyn Measurer,
    metrics: &Metrics,
    engine: &GraphEngine,
    available_width: Option<f64>,
    warnings: &mut Vec<Diagnostic>,
) -> Result<JsonLayout, LayoutError> {
    let mut json = prepare_json(model, options, theme, measurer, metrics, warnings);
    json.graph.available_width = available_width;
    let mut laid = layout_with(engine, &json.graph)?;
    laid.report(warnings);
    let aligned = align_ranks(laid, &json.graph.edges);
    let model = if metrics.grid.is_none() {
        let specs = crate::alias_route::alias_specs(&json.boxes, dir_of(&model.direction));
        crate::alias_route::route_aliases(
            aligned,
            &specs,
            metrics.diagram_padding,
            theme.limits().max_layout_work,
        )
        .ok_or_else(|| LayoutError::new(ROUTING_LIMIT))?
    } else {
        aligned
    };
    Ok(JsonLayout { model, json })
}

// ---- align.ts -----------------------------------------------------------------------------

const EPS: f64 = 1e-6;

struct Ops {
    across: bool,
    lead: bool,
}

impl Ops {
    fn at(&self, x: f64, y: f64) -> f64 {
        if self.across { y } else { x }
    }

    fn half(&self, width: f64, height: f64) -> f64 {
        (if self.across { height } else { width }) / 2.0
    }

    fn move_point(&self, p: RoutePoint, d: f64) -> RoutePoint {
        if self.across {
            RoutePoint { y: p.y + d, ..p }
        } else {
            RoutePoint { x: p.x + d, ..p }
        }
    }
}

#[derive(Clone, Copy)]
struct Band {
    lo: f64,
    hi: f64,
}

/// Aligns the ranks of `model` on their incoming side. `edges` are the graph's edges.
pub fn align_ranks(mut model: LayoutModel, edges: &[LayoutEdge]) -> LayoutModel {
    let ops = Ops {
        across: matches!(model.direction, Dir::TB | Dir::BT),
        lead: matches!(model.direction, Dir::LR | Dir::TB),
    };
    let ranks = ranks_of(&model, edges, &ops);
    let mut bands: HashMap<usize, Band> = HashMap::new();
    let mut band_order: Vec<usize> = Vec::new();
    for n in &model.nodes {
        let r = ranks.get(n.id.as_str()).copied().unwrap_or(0);
        let pos = ops.at(n.x, n.y);
        let half = ops.half(n.width, n.height);
        let band = bands.entry(r).or_insert_with(|| {
            band_order.push(r);
            Band {
                lo: f64::INFINITY,
                hi: f64::NEG_INFINITY,
            }
        });
        band.lo = naiad_core::jsnum::min(band.lo, pos - half);
        band.hi = naiad_core::jsnum::max(band.hi, pos + half);
    }
    // An engine that does not keep the ranks apart along the rank axis is left as it placed
    // them.
    let mut sorted: Vec<Band> = band_order.iter().map(|r| bands[r]).collect();
    naiad_core::jsnum::sort_by(&mut sorted, |a, b| naiad_core::jsnum::cmp(a.lo - b.lo));
    if sorted
        .iter()
        .enumerate()
        .any(|(i, b)| i > 0 && b.lo < sorted[i - 1].hi - EPS)
    {
        return model;
    }
    let mut shifts: HashMap<String, f64> = HashMap::new();
    for n in &mut model.nodes {
        let band = bands[&ranks.get(n.id.as_str()).copied().unwrap_or(0)];
        let pos = ops.at(n.x, n.y);
        let half = ops.half(n.width, n.height);
        let d = if ops.lead {
            band.lo - (pos - half)
        } else {
            band.hi - (pos + half)
        };
        shifts.insert(n.id.clone(), d);
        if ops.across {
            n.y += d;
        } else {
            n.x += d;
        }
    }
    let mut route_of: HashMap<String, usize> = HashMap::new();
    for (i, r) in model.edges.iter().enumerate() {
        route_of.entry(r.id.clone()).or_insert(i);
    }
    for e in edges {
        let (Some(&ds), Some(&dt)) = (shifts.get(&e.source), shifts.get(&e.target)) else {
            continue;
        };
        let Some(&at) = route_of.get(&e.id) else {
            continue;
        };
        let route = &mut model.edges[at];
        if e.source == e.target {
            for p in &mut route.points {
                *p = ops.move_point(*p, ds);
            }
            continue;
        }
        let s_rank = ranks.get(e.source.as_str()).copied().unwrap_or(0);
        let t_rank = ranks.get(e.target.as_str()).copied().unwrap_or(0);
        if s_rank == t_rank {
            continue;
        }
        let inside = |p: &RoutePoint, r: usize| {
            let band = bands[&r];
            let pos = ops.at(p.x, p.y);
            pos >= band.lo - EPS && pos <= band.hi + EPS
        };
        let original = route.points.clone();
        let mut i = 0;
        while i < route.points.len() && inside(&route.points[i], s_rank) {
            route.points[i] = ops.move_point(route.points[i], ds);
            i += 1;
        }
        let mut i = original.len();
        while i > 0 && inside(&original[i - 1], t_rank) {
            route.points[i - 1] = ops.move_point(route.points[i - 1], dt);
            i -= 1;
        }
    }
    model
}

/// The rank of each node along forward edges (`target` strictly past `source` in the flow),
/// computed in topological flow order.
fn ranks_of(model: &LayoutModel, edges: &[LayoutEdge], ops: &Ops) -> HashMap<String, usize> {
    let mut by_id: HashMap<&str, &naiad_core::layout::LayoutModelNode> = HashMap::new();
    for n in &model.nodes {
        by_id.entry(n.id.as_str()).or_insert(n);
    }
    let node = |id: &str| by_id.get(id).copied();
    let mut forward: HashMap<&str, Vec<&str>> = HashMap::new();
    for e in edges {
        if e.source == e.target {
            continue;
        }
        let (Some(s), Some(t)) = (node(&e.source), node(&e.target)) else {
            continue;
        };
        let (a, b) = (ops.at(s.x, s.y), ops.at(t.x, t.y));
        let ahead = if ops.lead { b > a + EPS } else { b < a - EPS };
        if ahead {
            forward
                .entry(s.id.as_str())
                .or_default()
                .push(t.id.as_str());
        }
    }
    let mut ids: Vec<(&str, f64)> = model
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), ops.at(n.x, n.y)))
        .collect();
    naiad_core::jsnum::sort_by(&mut ids, |a, b| {
        naiad_core::jsnum::cmp(if ops.lead { a.1 - b.1 } else { b.1 - a.1 })
    });
    let mut ranks: HashMap<&str, usize> = ids.iter().map(|(id, _)| (*id, 0)).collect();
    for (id, _) in &ids {
        let next_rank = ranks[id] + 1;
        for next in forward.get(id).into_iter().flatten() {
            if next_rank > ranks[next] {
                ranks.insert(next, next_rank);
            }
        }
    }
    ranks.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}
