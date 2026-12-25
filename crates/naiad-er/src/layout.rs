// Ported from @mermaid-js/diagram-er 13.0.0, `src/layout/prepare.ts`,
// `src/layout/layout.ts` and `src/layout/ends.ts`, in px and in text cells.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Measures the model into tables, builds the graph the layout engine gets, and lays it out
//! with core's layered engine.

use std::collections::HashMap;
use std::rc::Rc;

use naiad_core::Diagnostic;
use naiad_core::config::ConfigLengths;
use naiad_core::layout::grid::set_placement_keys;
use naiad_core::layout::units::{EngineMetrics, UnitProfile, from_px};
use naiad_core::layout::{
    Dir, EdgeHeads, EdgeRouting, LayoutEdge, LayoutError, LayoutGraph, LayoutGroup, LayoutModel,
    LayoutNode, Size,
};
use naiad_core::preprocess::js_trim;
use naiad_core::shared::generic_types::{LITERAL, REFERENCES, parse_generic_types};
use naiad_core::shared::graph::{graph_spacing, group_padding, text_style};
use naiad_core::svg::{CheckedStyle, check_style};
use naiad_core::text::{
    Font, Inline, LabelBox, LabelOptions, Measurer, Style, layout_label_with, read_label,
};
use naiad_core::theme::Theme;

use crate::config::{ErConfig, defaults};
use crate::model::{Attribute, Entity, ErModel, Relationship, Subgraph};

/// The px geometry of the relationship ends, as drawn (upstream `PX_END`).
pub mod end {
    /// Half the span of a bar and of a crow's foot at the outline.
    pub const HALF: f64 = 9.0;
    /// The first bar, from the outline.
    pub const BAR: f64 = 9.0;
    /// The second bar of `onlyOne`.
    pub const BAR_2: f64 = 15.0;
    /// The bar behind a crow's foot.
    pub const BAR_MANY: f64 = 24.0;
    /// Where the crow's foot meets the line.
    pub const TOE: f64 = 18.0;
    /// The zero circle's radius.
    pub const CIRCLE_R: f64 = 6.0;
    /// The zero circle's centre behind a bar.
    pub const CIRCLE_ONE: f64 = 21.0;
    /// The furthest built-in `erZeroOrMoreCircleOffset`, which sizes the layout room.
    pub const CIRCLE_MANY_MAX: f64 = 30.0;
}

fn dir_of(s: &str) -> Dir {
    match s {
        "BT" => Dir::BT,
        "LR" => Dir::LR,
        "RL" => Dir::RL,
        _ => Dir::TB,
    }
}

/// Cells one end draws in text output: a bar or crow's foot, then a bar or ring.
pub const END_CELLS: f64 = 2.0;

/// The smallest rank gap in cells that holds both ends of a line with line cells between.
const ENDS_GAP: f64 = 2.0 * END_CELLS + 2.0;

/// The engine metrics for an ER graph: in px, self-loops and port pitch sized for the marks;
/// the cell profile is unchanged (its ends fit its own metrics).
fn er_metrics(units: &UnitProfile) -> EngineMetrics {
    let m = units.engine;
    if units.grid.is_some() {
        return m;
    }
    let reach = end::BAR_MANY
        .max(end::CIRCLE_ONE + end::CIRCLE_R)
        .max(end::CIRCLE_MANY_MAX + end::CIRCLE_R);
    let span = 2.0 * end::HALF;
    EngineMetrics {
        loop_: m.loop_.max(reach + m.loop_gap),
        port_pitch: m.port_pitch.max(span + m.min_pitch),
        ..m
    }
}

/// A run of a table along one axis: where it starts and how long it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    /// Start, from the table's top or left edge.
    pub at: f64,
    /// Length.
    pub size: f64,
}

/// One attribute row of a table.
#[derive(Debug, Clone)]
pub struct Row<'a> {
    /// The attribute.
    pub attribute: &'a Attribute,
    /// Its band down the table.
    pub band: Band,
    /// Type, name, keys and comment.
    pub cells: [LabelBox; 4],
}

/// A measured entity.
#[derive(Debug, Clone)]
pub struct EntityView<'a> {
    /// The entity's AST id, also its layout id.
    pub id: String,
    /// The entity.
    pub entity: &'a Entity,
    /// Its name (or alias).
    pub label: LabelBox,
    /// Its checked style.
    pub style: Rc<CheckedStyle>,
    /// `default` and its own classes.
    pub classes: Vec<String>,
    /// The subgraph it sits in.
    pub parent: Option<String>,
    /// Its declaration order.
    pub order: usize,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// The name band.
    pub header: Band,
    /// The four columns (an unused one has size 0); empty without attributes.
    pub columns: Vec<Band>,
    /// The attribute rows.
    pub rows: Vec<Row<'a>>,
}

/// A measured subgraph.
#[derive(Debug, Clone)]
pub struct GroupView<'a> {
    /// Its AST id, also its layout id.
    pub id: String,
    /// The subgraph.
    pub subgraph: &'a Subgraph,
    /// Its title.
    pub label: LabelBox,
    /// Its checked style.
    pub style: Rc<CheckedStyle>,
    /// The subgraph it sits in.
    pub parent: Option<String>,
    /// How deep it is nested.
    pub depth: usize,
}

/// A drawn relationship.
#[derive(Debug, Clone)]
pub struct EdgeView<'a> {
    /// Its AST id, also its layout id.
    pub id: String,
    /// The relationship.
    pub relationship: &'a Relationship,
    /// Its index among all relationships.
    pub index: usize,
    /// Source layout id.
    pub source: String,
    /// Target layout id.
    pub target: String,
    /// Its label.
    pub label: LabelBox,
}

/// The measured model and the graph the layout engine gets.
pub struct Prepared<'a> {
    /// The graph handed to the engine.
    pub graph: LayoutGraph,
    /// Entities in model order.
    pub entities: Vec<EntityView<'a>>,
    /// Subgraphs, outermost first.
    pub groups: Vec<GroupView<'a>>,
    /// Relationships whose ends exist.
    pub edges: Vec<EdgeView<'a>>,
    /// Room around a cell's text, across and down.
    pub pad: (f64, f64),
}

/// A laid-out ER diagram.
pub struct ErLayout<'a> {
    /// The engine's output.
    pub model: LayoutModel,
    /// The measured views.
    pub er: Prepared<'a>,
}

/// Measures the model and lays it out in `units` (px for SVG, the cell profile for text).
///
/// # Errors
///
/// When the layout engine refuses the graph.
pub fn layout_er<'a>(
    model: &'a ErModel,
    config: &ErConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    units: &UnitProfile,
    warnings: &mut Vec<Diagnostic>,
) -> Result<ErLayout<'a>, LayoutError> {
    let mut er = prepare(model, config, theme, measurer, units, warnings);
    // `grid.placements` names entities and subgraphs as written.
    set_placement_keys(&mut er.graph, theme.engine(), |id| {
        match id.strip_prefix("n:") {
            Some(name) => Some(name.to_owned()),
            None => {
                let own = model.subgraphs.iter().find(|s| s.id == id);
                own.map(|s| s.name.clone())
            }
        }
    });
    warnings.extend(theme.inline().take());
    let mut model = naiad_core::layout::layout_with(theme.engine(), &er.graph)?;
    model.report(warnings);
    Ok(ErLayout { model, er })
}

/// v12 `parseGenericTypes` over an attribute type: `List~T~` → `List<T>`.
pub fn generic_type(input: &str) -> String {
    parse_generic_types(input, LITERAL)
}

/// An attribute type as the label layout reads it: [`generic_type`]'s text with each generic's
/// brackets as `&lt;` and `&gt;`, as v12's `erBox` wrote them, so `List~Data~` draws
/// `List<Data>` whatever the generic's name.
pub fn type_label(input: &str) -> String {
    parse_generic_types(input, REFERENCES)
}

/// How a label is read: as a markdown string (#1368), and whether a long word stays whole.
#[derive(Clone, Copy, Default)]
struct How {
    markdown: bool,
    keep_words: bool,
}

struct Measure<'m> {
    font: Font,
    /// Where the name of an entity with no attributes wraps (#1226, D751).
    name_wrap: f64,
    markdown_always_on: bool,
    pad: (f64, f64),
    rule: f64,
    measurer: &'m dyn Measurer,
    inline: &'m Inline,
    class_defs: HashMap<&'m str, Vec<&'m str>>,
    styles: HashMap<String, Rc<CheckedStyle>>,
}

impl Measure<'_> {
    fn label(&self, text: &str, font: &Font, max: f64, bits: Style) -> LabelBox {
        self.label_how(text, font, max, bits, How::default())
    }

    fn label_how(&self, text: &str, font: &Font, max: f64, bits: Style, how: How) -> LabelBox {
        // A marked label holds its markdown string as v12 kept it, in its backticks.
        let label = if how.markdown {
            text.get(1..text.len().saturating_sub(1)).unwrap_or("")
        } else {
            text
        };
        let source = read_label(label, how.markdown, self.markdown_always_on, self.inline);
        layout_label_with(
            &source.text,
            font,
            max,
            self.measurer,
            LabelOptions {
                inline: Some(self.inline),
                markup: source.markup,
                style: bits,
                keep_words: how.keep_words,
                ..Default::default()
            },
        )
    }

    /// The checked style of class names plus own declarations, one per distinct list.
    fn style_of(
        &mut self,
        classes: &[String],
        own: &[String],
        warnings: &mut Vec<Diagnostic>,
    ) -> Rc<CheckedStyle> {
        let mut decls: Vec<String> = Vec::new();
        for name in classes {
            if let Some(defs) = self.class_defs.get(name.as_str()) {
                for s in defs {
                    decls.push(js_trim(s).to_owned());
                }
            }
        }
        for s in own {
            decls.push(js_trim(s).to_owned());
        }
        let key = decls.join(";");
        if let Some(s) = self.styles.get(&key) {
            return s.clone();
        }
        // The labels measured so far warn first.
        warnings.extend(self.inline.take());
        let style = Rc::new(check_style(&decls, warnings));
        self.styles.insert(key, style.clone());
        style
    }
}

/// Group membership as v12's `getData` sets `parentId`.
struct Nesting {
    entity_id: HashMap<String, String>,
    subgraph_ids: HashMap<String, Vec<String>>,
    parent_of: HashMap<String, String>,
}

impl Nesting {
    /// Every member named in a subgraph sits in it, and a reopened subgraph id names each
    /// subgraph with it. A link that would make a group its own ancestor is dropped.
    fn new(model: &ErModel) -> Self {
        let mut entity_id = HashMap::new();
        for e in &model.entities {
            entity_id.insert(e.name.clone(), e.id.clone());
        }
        let mut subgraph_ids: HashMap<String, Vec<String>> = HashMap::new();
        for sg in &model.subgraphs {
            subgraph_ids
                .entry(sg.name.clone())
                .or_default()
                .push(sg.id.clone());
        }
        let mut parent_of: HashMap<String, String> = HashMap::new();
        let above = |parent_of: &HashMap<String, String>, id: &str, of: &str| {
            let mut seen = std::collections::HashSet::new();
            let mut p = Some(of.to_owned());
            while let Some(q) = p {
                if seen.contains(&q) {
                    break;
                }
                if q == id {
                    return true;
                }
                p = parent_of.get(&q).cloned();
                seen.insert(q);
            }
            false
        };
        for sg in &model.subgraphs {
            for member in &sg.members {
                if let Some(e) = entity_id.get(member) {
                    parent_of.entry(e.clone()).or_insert_with(|| sg.id.clone());
                    continue;
                }
                for id in subgraph_ids.get(member).into_iter().flatten() {
                    if !parent_of.contains_key(id) && !above(&parent_of, id, &sg.id) {
                        parent_of.insert(id.clone(), sg.id.clone());
                    }
                }
            }
        }
        Self {
            entity_id,
            subgraph_ids,
            parent_of,
        }
    }

    /// How deep `id` is nested, each depth computed once (upstream's `depths` cache).
    fn depth_of(&self, id: &str, depths: &mut HashMap<String, usize>) -> usize {
        // Walk up to the first ancestor whose depth is known (or past the root).
        let mut chain: Vec<&str> = Vec::new();
        let mut known = None;
        let mut at = Some(id);
        while let Some(a) = at {
            if let Some(&d) = depths.get(a) {
                known = Some(d);
                break;
            }
            chain.push(a);
            at = self.parent_of.get(a).map(String::as_str);
        }
        for (d, g) in (known.map_or(0, |k| k + 1)..).zip(chain.iter().rev()) {
            depths.insert((*g).to_owned(), d);
        }
        depths[id]
    }

    fn end_of(&self, name: &str) -> Option<String> {
        self.entity_id
            .get(name)
            .or_else(|| self.subgraph_ids.get(name).and_then(|v| v.last()))
            .cloned()
    }
}

/// Lays a run of sizes out after one rule each, from `start`.
fn bands(sizes: &[f64], start: f64, rule: f64) -> Vec<Band> {
    let mut at = start;
    sizes
        .iter()
        .map(|&size| {
            if size > 0.0 {
                at += rule;
            }
            let b = Band { at, size };
            at += size;
            b
        })
        .collect()
}

/// A px size key as the builder reads it. In px every value counts, the default included. In
/// cells only a value the author set converts: one equal to the section default counts as not
/// set, and the cell profile's own length applies.
fn size_key(units: &UnitProfile, value: Option<f64>, default: f64) -> Option<f64> {
    // The resolved config carries the section defaults, so a value equal to the default
    // counts as not set.
    if units.grid.is_some() && value == Some(default) {
        return None;
    }
    value
}

/// `sizeKey` for `er.nodeSpacing` (`layout/size-keys.ts`, D921): in px an unset value, or one
/// equal to the section default, is v12's gap; in cells it is [`size_key`].
fn node_spacing_key(units: &UnitProfile, value: Option<f64>) -> Option<f64> {
    if units.grid.is_none() {
        return Some(match value {
            Some(px) if px != defaults::NODE_SPACING => px,
            _ => defaults::V12_NODE_GAP,
        });
    }
    size_key(units, value, defaults::NODE_SPACING)
}

/// The width the name of an entity with no attributes wraps at (`name-wrap.ts`, #1226, D751):
/// `er.wrappingWidth` in px. In cells only a value the author set converts; the default
/// (120 px) gives the cell profile's own wrap width, and a value equal to the default counts
/// as not set (D124).
fn name_wrap(units: &UnitProfile, px: Option<f64>) -> f64 {
    let px = px.unwrap_or(defaults::WRAPPING_WIDTH);
    if units.grid.is_none() {
        return px;
    }
    if px == defaults::WRAPPING_WIDTH {
        units.builder.wrap_width
    } else {
        from_px(units, px, true, 0.0)
    }
}

/// Measures the model and builds the graph the layout engine gets. Every length comes from
/// the unit profile: px config values through `from_px`, the builder's own lengths from
/// `units.builder`.
pub fn prepare<'a>(
    model: &'a ErModel,
    config: &ErConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    units: &UnitProfile,
    warnings: &mut Vec<Diagnostic>,
) -> Prepared<'a> {
    let b = &units.builder;
    let mut class_defs: HashMap<&str, Vec<&str>> = HashMap::new();
    for c in &model.classes {
        class_defs.insert(
            c.name.as_str(),
            c.styles.iter().map(String::as_str).collect(),
        );
    }
    let mut length = ConfigLengths::new("er", "ER_CONFIG_IGNORED");
    // `er.entityPadding` pads every table cell in px; text keeps the profile's padding.
    let entity_padding = if units.grid.is_none() {
        length.get(
            "entityPadding",
            &config.entity_padding,
            Some(defaults::ENTITY_PADDING),
            warnings,
        )
    } else {
        None
    };
    let pad = match entity_padding {
        Some(px) => (
            from_px(units, px, true, 0.0),
            from_px(units, px, false, 0.0),
        ),
        _ => b.node_pad,
    };
    let name_wrap = name_wrap(
        units,
        length.get(
            "wrappingWidth",
            &config.wrapping_width,
            Some(defaults::WRAPPING_WIDTH),
            warnings,
        ),
    );
    let mut m = Measure {
        name_wrap,
        markdown_always_on: theme.markdown_always_on(),
        font: Font {
            family: theme.value("fontFamily"),
            size: theme.number("fontSize"),
            weight: 400,
        },
        pad,
        // Rules take a cell in text and no room in px.
        rule: if units.grid.is_some() { 1.0 } else { 0.0 },
        measurer,
        inline: theme.inline(),
        class_defs,
        styles: HashMap::new(),
    };
    let min_entity_width = length.get(
        "minEntityWidth",
        &config.min_entity_width,
        Some(defaults::MIN_ENTITY_WIDTH),
        warnings,
    );
    let min_width = size_key(units, min_entity_width, defaults::MIN_ENTITY_WIDTH)
        .map_or(0.0, |px| from_px(units, px, true, 0.0));
    let nest = Nesting::new(model);
    let entities: Vec<EntityView<'a>> = model
        .entities
        .iter()
        .enumerate()
        .map(|(order, e)| {
            let parent = nest.parent_of.get(&e.id).cloned();
            entity_view(e, order, parent, &mut m, min_width, warnings)
        })
        .collect();
    let mut depths: HashMap<String, usize> = HashMap::new();
    let mut groups: Vec<GroupView<'a>> = model
        .subgraphs
        .iter()
        .map(|sg| {
            let style = m.style_of(&sg.classes, &sg.styles, warnings);
            let (f, bits) = text_style(&style, &m.font);
            GroupView {
                id: sg.id.clone(),
                subgraph: sg,
                label: m.label_how(
                    &sg.title,
                    &f,
                    f64::INFINITY,
                    bits,
                    How {
                        markdown: sg.title_markdown,
                        keep_words: false,
                    },
                ),
                style,
                parent: nest.parent_of.get(&sg.id).cloned(),
                depth: nest.depth_of(&sg.id, &mut depths),
            }
        })
        .collect();
    // Stable: siblings keep source (close) order.
    groups.sort_by_key(|g| g.depth);
    let mut edges = Vec::new();
    for (index, r) in model.relationships.iter().enumerate() {
        let (Some(source), Some(target)) = (nest.end_of(&r.from.name), nest.end_of(&r.to.name))
        else {
            continue;
        };
        edges.push(EdgeView {
            id: r.id.clone(),
            relationship: r,
            index,
            source,
            target,
            label: m.label_how(
                &r.label,
                &m.font,
                b.edge_wrap,
                Style(0),
                How {
                    markdown: r.label_markdown,
                    keep_words: false,
                },
            ),
        });
    }
    // The labels' warnings come before the spacings' (upstream warns as it reads them).
    warnings.extend(theme.inline().take());
    let lengths = GraphLengths {
        // In px an invalid `nodeSpacing` draws v12's gap, and the warning says so (D921).
        node_spacing: length.get(
            "nodeSpacing",
            &config.node_spacing,
            Some(if units.grid.is_none() {
                defaults::V12_NODE_GAP
            } else {
                defaults::NODE_SPACING
            }),
            warnings,
        ),
        rank_spacing: length.get(
            "rankSpacing",
            &config.rank_spacing,
            Some(defaults::RANK_SPACING),
            warnings,
        ),
        diagram_padding: if units.grid.is_none() {
            length.get(
                "diagramPadding",
                &config.diagram_padding,
                Some(defaults::DIAGRAM_PADDING),
                warnings,
            )
        } else {
            None
        },
    };
    let graph = layout_graph(model, &entities, &groups, &edges, units, &lengths);
    Prepared {
        graph,
        entities,
        groups,
        edges,
        pad,
    }
}

/// v12 `erBox`: each column as wide as its widest cell plus padding, shared by every row; a name
/// wider than the columns spreads the difference over the columns in use. With no attributes,
/// the name in a padded box, at least `min_width` wide.
fn entity_view<'a>(
    entity: &'a Entity,
    order: usize,
    parent: Option<String>,
    m: &mut Measure<'_>,
    min_width: f64,
    warnings: &mut Vec<Diagnostic>,
) -> EntityView<'a> {
    let mut classes = vec!["default".to_owned()];
    classes.extend(entity.classes.iter().cloned());
    let style = m.style_of(&classes, &entity.styles, warnings);
    let (f, bits) = text_style(&style, &m.font);
    let wrap = if entity.attributes.is_empty() {
        m.name_wrap
    } else {
        f64::INFINITY
    };
    // v12's HTML label breaks between words and after a hyphen, never inside a word.
    let (text, markdown) = if entity.alias.is_empty() {
        (&entity.name, entity.name_markdown)
    } else {
        (&entity.alias, entity.alias_markdown)
    };
    let how = How {
        markdown,
        keep_words: true,
    };
    let label = m.label_how(text, &f, wrap, bits, how);
    let pad = m.pad;
    let rule = m.rule;
    let header_height = label.height + 2.0 * pad.1;
    let header = Band {
        at: rule,
        size: header_height,
    };
    if entity.attributes.is_empty() {
        return EntityView {
            id: entity.id.clone(),
            entity,
            width: (label.width + 2.0 * (pad.0 + rule)).max(min_width),
            height: header_height + 2.0 * rule,
            label,
            style,
            classes,
            parent,
            order,
            header,
            columns: Vec::new(),
            rows: Vec::new(),
        };
    }
    let cells: Vec<[LabelBox; 4]> = entity
        .attributes
        .iter()
        .map(|a| {
            [
                m.label(&type_label(&a.ty), &f, f64::INFINITY, bits),
                m.label(&a.name, &f, f64::INFINITY, bits),
                m.label(&a.keys.join(","), &f, f64::INFINITY, bits),
                m.label_how(
                    &a.comment,
                    &f,
                    f64::INFINITY,
                    bits,
                    How {
                        markdown: a.comment_markdown,
                        keep_words: false,
                    },
                ),
            ]
        })
        .collect();
    // A column is in use when some cell in it has text; type and name always are.
    let mut widths: Vec<f64> = (0..4)
        .map(|c| {
            let w = cells.iter().fold(0.0f64, |w, row| w.max(row[c].width));
            if c < 2 || w > 0.0 {
                w + 2.0 * pad.0
            } else {
                0.0
            }
        })
        .collect();
    let used = widths.iter().filter(|&&w| w > 0.0).count() as f64;
    let inner = widths.iter().sum::<f64>() + (used - 1.0) * rule;
    let spare = label.width + 2.0 * pad.0 - inner;
    if spare > 0.0 {
        // Whole units in cells: the remainder goes to the last column in use.
        let share = if rule > 0.0 {
            (spare / used).floor()
        } else {
            spare / used
        };
        let mut left = spare;
        let mut last = 0;
        for (c, w) in widths.iter_mut().enumerate() {
            if *w == 0.0 {
                continue;
            }
            *w += share;
            left -= share;
            last = c;
        }
        widths[last] += left;
    }
    let width = widths.iter().sum::<f64>() + (used + 1.0) * rule;
    // The first column needs no rule of its own: the box side is its rule.
    let columns = bands(&widths, 0.0, rule);
    let mut y = header.at + header.size + rule;
    let rows = entity
        .attributes
        .iter()
        .zip(cells)
        .map(|(attribute, cells)| {
            let h = cells.iter().fold(0.0f64, |h, c| h.max(c.height));
            let band = Band {
                at: y,
                size: h + 2.0 * pad.1,
            };
            y += band.size;
            Row {
                attribute,
                band,
                cells,
            }
        })
        .collect();
    EntityView {
        id: entity.id.clone(),
        entity,
        label,
        style,
        classes,
        parent,
        order,
        width,
        height: y + rule,
        header,
        columns,
        rows,
    }
}

/// The `er` lengths the graph takes, in px, read in upstream's order.
struct GraphLengths {
    node_spacing: Option<f64>,
    rank_spacing: Option<f64>,
    diagram_padding: Option<f64>,
}

fn layout_graph(
    model: &ErModel,
    entities: &[EntityView<'_>],
    groups: &[GroupView<'_>],
    edges: &[EdgeView<'_>],
    units: &UnitProfile,
    lengths: &GraphLengths,
) -> LayoutGraph {
    let b = &units.builder;
    let from_config = |value: Option<f64>, fallback: f64, horizontal: bool, min: f64| match value {
        Some(px) => from_px(units, px, horizontal, min),
        None => fallback,
    };
    let root = dir_of(&model.direction);
    // In cells a relationship's two ends take END_CELLS cells each, with a line cell between
    // them, so the rank gap is at least that.
    let end_room = if units.grid.is_some() { ENDS_GAP } else { 0.0 };
    let node_spacing = node_spacing_key(units, lengths.node_spacing);
    let rank_spacing = size_key(units, lengths.rank_spacing, defaults::RANK_SPACING);
    let (spacing, turned) = graph_spacing(units, root, node_spacing, rank_spacing, end_room);
    LayoutGraph {
        align: Vec::new(),
        direction: root,
        nodes: entities
            .iter()
            .map(|e| LayoutNode {
                id: e.id.clone(),
                width: e.width,
                height: e.height,
                parent: e.parent.clone(),
                ..LayoutNode::default()
            })
            .collect(),
        groups: groups
            .iter()
            .map(|g| {
                let titled = g.label.height > 0.0;
                LayoutGroup {
                    id: g.id.clone(),
                    parent: g.parent.clone(),
                    direction: g.subgraph.direction.as_deref().map(dir_of),
                    padding: group_padding(units, titled, 0.0),
                    title: titled.then_some(Size {
                        width: g.label.width,
                        height: g.label.height,
                    }),
                    ..LayoutGroup::default()
                }
            })
            .collect(),
        edges: edges
            .iter()
            .map(|e| LayoutEdge {
                sides: Default::default(),
                border: Default::default(),
                id: e.id.clone(),
                source: e.source.clone(),
                target: e.target.clone(),
                min_len: 1.0,
                label: (e.label.width > 0.0).then_some(Size {
                    width: e.label.width + b.label_patch.0,
                    height: e.label.height + b.label_patch.1,
                }),
                // A relationship has a cardinality marker at both ends, so its label stays
                // midway (D682).
                heads: Some(EdgeHeads {
                    source: true,
                    target: true,
                }),
                ..LayoutEdge::default()
            })
            .collect(),
        spacing,
        turned_spacing: turned,
        // Text output trims the empty margin, so in cells the profile's own applies.
        diagram_padding: Some(if units.grid.is_some() {
            b.diagram_padding
        } else {
            from_config(lengths.diagram_padding, b.diagram_padding, true, 0.0)
        }),
        routing: Some(EdgeRouting::Stepped),
        head_room: Some(b.head_room),
        available_width: None,
        metrics: Some(er_metrics(units)),
        grid: units.grid,
    }
}
