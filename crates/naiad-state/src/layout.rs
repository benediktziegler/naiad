// Ported from @mermaid-js/diagram-state 13.0.0-beta.6, `src/layout/prepare.ts`,
// `src/layout/layout.ts` and `src/layout/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Measures the model, builds the graph the layout engine gets, lays it out with core's
//! layered engine, and stretches concurrency regions across their composite.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use naiad_core::Diagnostic;
use naiad_core::config::ConfigLengths;
use naiad_core::layout::units::{BuilderMetrics, PX_PROFILE, UnitProfile, from_px};
use naiad_core::layout::{
    Dir, EdgeRouting, LayoutEdge, LayoutError, LayoutGraph, LayoutGroup, LayoutModel,
    LayoutModelGroup, LayoutNode, LayoutSpacing, Padding, Size, TitlePosition,
};
use naiad_core::preprocess::js_trim;
use naiad_core::shared::route::{Curve, CurveResolver, curve_routing};
use naiad_core::svg::{CheckedStyle, check_style};
use naiad_core::text::{
    Font, Inline, LabelBox, LabelOptions, Measurer, Style, font_size_px, layout_label_with,
    read_label,
};
use naiad_core::theme::Theme;

use crate::config::StateConfig;
use crate::model::{Note, State, StateModel, Transition};
use crate::symbol_ends::{Ends, Pseudo, ends_on_pseudo_states};
use naiad_core::shared::config::group_title_position::{GroupTitles, Rule};

/// The curve a state transition is drawn with when neither `state.curve` nor `curve` is set
/// (`rounded` since 13.0.0-beta.6).
pub const STATE_CURVE: Curve = Curve::Rounded;

/// Where a composite's title sits, read as `groupTitlePosition` of the state section.
const STATE_TITLES: Rule = Rule {
    ty: "state",
    bottom: false,
    own: false,
};
/// Room around a state's label, across and down.
pub const STATE_PAD: (f64, f64) = (8.0, 8.0);
/// Between a described state's title and its description lines.
pub const DESC_GAP: f64 = 8.0;
const PSEUDO: f64 = 14.0;
const CHOICE: f64 = 28.0;
const BAR_LONG: f64 = 70.0;
const BAR_SHORT: f64 = 10.0;
const NOTE_PAD: (f64, f64) = (15.0, 15.0);
const WRAP: f64 = 120.0;
const MIN_WIDTH: f64 = 120.0;
// Floating-point noise, not a length.
const EPS: f64 = 1e-6;

fn sideways(d: Dir) -> bool {
    matches!(d, Dir::LR | Dir::RL)
}

fn dir_of(s: &str) -> Dir {
    match s {
        "BT" => Dir::BT,
        "LR" => Dir::LR,
        "RL" => Dir::RL,
        _ => Dir::TB,
    }
}

/// What a node view draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// The start pseudo-state.
    Start,
    /// The end pseudo-state.
    End,
    /// A choice.
    Choice,
    /// A fork bar.
    Fork,
    /// A join bar.
    Join,
    /// A note.
    Note,
    /// A state with its id as a title above description lines.
    Described,
    /// A state with one label.
    State,
}

/// A measured state or note.
#[derive(Debug, Clone)]
pub struct NodeView<'a> {
    /// Its layout id.
    pub id: String,
    /// Its AST id.
    pub ast: String,
    /// What it draws.
    pub shape: Shape,
    /// Its label (a described state's title).
    pub label: LabelBox,
    /// A described state's description lines.
    pub rows: Option<LabelBox>,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
    /// The group it is in.
    pub parent: Option<String>,
    /// Its checked style.
    pub style: Rc<CheckedStyle>,
    /// The state.
    pub state: Option<&'a State>,
}

/// A composite or a region.
#[derive(Debug, Clone)]
pub struct GroupView<'a> {
    /// Its id.
    pub id: String,
    /// Its AST id.
    pub ast: String,
    /// A region rather than a composite.
    pub region: bool,
    /// Its title.
    pub label: LabelBox,
    /// The group it is in.
    pub parent: Option<String>,
    /// How deep it is nested.
    pub depth: usize,
    /// The direction its content runs.
    pub flow: Dir,
    /// Its checked style (a region's is its composite's).
    pub style: Rc<CheckedStyle>,
    /// The composite.
    pub state: Option<&'a State>,
}

/// An edge: a transition, or a note's connector.
#[derive(Debug, Clone)]
pub struct EdgeView<'a> {
    /// Its layout id.
    pub id: String,
    /// Its AST id.
    pub ast: String,
    /// Source layout id.
    pub source: String,
    /// Target layout id.
    pub target: String,
    /// Its label.
    pub label: LabelBox,
    /// A note's connector.
    pub note: bool,
    /// The transition.
    pub transition: Option<&'a Transition>,
}

/// A divider between two regions.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct Divider {
    pub composite: String,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

/// The measured model and the graph the layout engine gets.
pub struct Prepared<'a> {
    /// The graph handed to the engine.
    pub graph: LayoutGraph,
    /// The curve transitions are drawn with (`state.curve`, `curve`, else [`STATE_CURVE`]).
    pub curve: Curve,
    /// States and notes, in model order.
    pub nodes: Vec<NodeView<'a>>,
    /// Composites and regions, outermost first.
    pub groups: Vec<GroupView<'a>>,
    /// Transitions, then note connectors.
    pub edges: Vec<EdgeView<'a>>,
    /// Each composite's regions, in model order.
    pub regions: Vec<(String, Vec<String>)>,
    /// A scope's direction depends on itself through a parent cycle (a composite inside one of
    /// the same name that an edge crosses), where upstream's recursion overflows the stack.
    pub too_deep: bool,
}

/// Why a state diagram could not be laid out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateLayoutError {
    /// Upstream overflows its stack here and reports a `maxDepth` limit error.
    TooDeep,
    /// The layout engine failed.
    Layout(LayoutError),
}

/// A laid-out state diagram.
pub struct StateLayout<'a> {
    /// The engine's output, with the region frames stretched.
    pub model: LayoutModel,
    /// The dividers between regions.
    pub dividers: Vec<Divider>,
    /// The measured views.
    pub state: Prepared<'a>,
}

/// Measures the model and lays it out.
///
/// # Errors
///
/// When the layout engine refuses the graph.
pub fn layout_state<'a>(
    model: &'a StateModel,
    config: &StateConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    warnings: &mut Vec<Diagnostic>,
) -> Result<StateLayout<'a>, StateLayoutError> {
    let prepared = prepare(model, config, theme, measurer, warnings);
    warnings.extend(theme.inline().take());
    if prepared.too_deep {
        return Err(StateLayoutError::TooDeep);
    }
    let mut laid = naiad_core::layout::layout_with(theme.engine(), &prepared.graph)
        .map_err(StateLayoutError::Layout)?;
    laid.report(warnings);
    let views: Vec<Pseudo<'_>> = prepared
        .nodes
        .iter()
        .map(|n| Pseudo {
            id: &n.id,
            shape: n.shape,
            w: n.w,
            h: n.h,
        })
        .collect();
    let ends: Vec<Ends<'_>> = prepared
        .edges
        .iter()
        .map(|e| Ends {
            id: &e.id,
            source: &e.source,
            target: &e.target,
        })
        .collect();
    ends_on_pseudo_states(&mut laid, &views, &ends, theme.number("stateChoiceRadius"));
    if prepared.graph.grid.is_none() {
        seat_titles(&prepared, &mut laid.groups, &PX_PROFILE.builder);
    }
    let dividers = stretch_regions(&prepared, &mut laid.groups);
    Ok(StateLayout {
        model: laid,
        dividers,
        state: prepared,
    })
}

/// Seats each composite's title `titlePad / 2` below its frame's top, and at least `groupPad` in
/// from its left and right borders. The engine centres the title in the room above the content,
/// which also holds the gap below the title strip (D732, the group padding), so it would sit low
/// in its strip; and a composite split into regions has zero side padding, so its regions tile
/// border to border, which would otherwise leave a side title flush on the frame. On the grid
/// the title stays on the border row.
fn seat_titles(prepared: &Prepared<'_>, groups: &mut [LayoutModelGroup], b: &BuilderMetrics) {
    for g in &prepared.graph.groups {
        let Some(title) = g.title else { continue };
        let Some(laid) = groups.iter_mut().find(|l| l.id == g.id) else {
            continue;
        };
        laid.title.y = laid.y - laid.height / 2.0 + b.title_pad / 2.0 + title.height / 2.0;
        let reach = (laid.width / 2.0 - b.group_pad - title.width / 2.0).max(0.0);
        laid.title.x = (laid.x - reach).max((laid.x + reach).min(laid.title.x));
    }
}

fn text_style(style: &CheckedStyle, font: &Font) -> (Font, Style) {
    let t = &style.text;
    let weight = t.str("font-weight");
    let bold = matches!(weight, Some("bold" | "bolder"))
        || weight.is_some_and(|w| naiad_core::jsnum::parse_number(w) >= 600.0);
    let mut bits = 0u8;
    if bold {
        bits |= Style::BOLD.0;
    }
    if t.str("font-style") == Some("italic") {
        bits |= Style::ITALIC.0;
    }
    let size = t.str("font-size").and_then(|s| font_size_px(s, font.size));
    let f = match size {
        Some(s) if s > 0.0 && s < 1000.0 => Font {
            size: s,
            ..font.clone()
        },
        _ => font.clone(),
    };
    (f, Style(bits))
}

/// Description `i` of `s`, and whether it was written as `state "`…`" as X` (#1368).
fn description(s: &State, i: usize) -> (&str, bool) {
    (
        s.descriptions.get(i).map_or("", String::as_str),
        s.markdown.as_ref().is_some_and(|m| m.contains(&i)),
    )
}

/// The rows of a state with several descriptions, every one after the first, as one label: a
/// markdown string when it is one line written as one.
fn rows_text(s: &State) -> (std::borrow::Cow<'_, str>, bool) {
    if s.descriptions.len() == 2 {
        let (text, md) = description(s, 1);
        (std::borrow::Cow::Borrowed(text), md)
    } else {
        (
            std::borrow::Cow::Owned(s.descriptions[1..].join("\n")),
            false,
        )
    }
}

/// The text a state is labelled with: its one description, else its id.
fn label_text(s: &State) -> (&str, bool) {
    if s.descriptions.len() == 1 {
        description(s, 0)
    } else {
        (&s.id, false)
    }
}

struct Measure<'m> {
    font: Font,
    wrap: f64,
    min_width: f64,
    measurer: &'m dyn Measurer,
    inline: &'m Inline,
    markdown_always_on: bool,
    cells: bool,
    class_defs: HashMap<&'m str, &'m [String]>,
    styles: HashMap<String, Rc<CheckedStyle>>,
}

impl Measure<'_> {
    /// A label read by core's label handler (#1368): markdown only in a markdown string (a
    /// marked one still holds its backticks, which the handler takes without) or with
    /// `markdownAlwaysOn`; a plain label with an emphasis pair warns `MARKDOWN_NOT_READ`.
    fn label_md(&self, text: &str, markdown: bool, style: &CheckedStyle, max: f64) -> LabelBox {
        let trimmed;
        let label = if markdown {
            trimmed = js_trim(text);
            let mut chars = trimmed.chars();
            chars.next();
            chars.next_back();
            chars.as_str()
        } else {
            text
        };
        let source = read_label(label, markdown, self.markdown_always_on, self.inline);
        let (f, bits) = text_style(style, &self.font);
        layout_label_with(
            &source.text,
            &f,
            max,
            self.measurer,
            LabelOptions {
                inline: Some(self.inline),
                markup: source.markup,
                style: bits,
                // v12's HTML labels kept a long word whole (#649); in cells it is split to fit
                // its box.
                keep_words: !self.cells,
                ..LabelOptions::default()
            },
        )
    }

    /// A plain label (no markdown string).
    fn label(&self, text: &str, style: &CheckedStyle, max: f64) -> LabelBox {
        self.label_md(text, false, style, max)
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
            for s in self
                .class_defs
                .get(name.as_str())
                .copied()
                .unwrap_or_default()
            {
                decls.push(js_trim(s).to_owned());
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

/// Group membership, the drawn edges' ends, and the direction each scope is laid out in.
struct Scopes<'a> {
    regions_of: Vec<(String, Vec<String>)>,
    group_parent: HashMap<String, Option<String>>,
    group_dir: HashMap<String, Option<Dir>>,
    group_ast: HashMap<String, String>,
    node_parent: HashMap<String, Option<String>>,
    /// (note, layout id, from, to).
    notes: Vec<(&'a Note, String, String, String)>,
    transitions: Vec<&'a Transition>,
    crossed: HashSet<String>,
    flow_memo: HashMap<Option<String>, Dir>,
    root: Dir,
    /// `flow_of` met a scope again on its way up, where upstream recurses forever.
    cycle: bool,
}

impl<'a> Scopes<'a> {
    fn new(model: &'a StateModel) -> Self {
        let mut s = Scopes {
            regions_of: Vec::new(),
            group_parent: HashMap::new(),
            group_dir: HashMap::new(),
            group_ast: HashMap::new(),
            node_parent: HashMap::new(),
            notes: Vec::new(),
            transitions: Vec::new(),
            crossed: HashSet::new(),
            flow_memo: HashMap::new(),
            cycle: false,
            root: dir_of(&model.direction),
        };
        for st in &model.states {
            if st.kind != "composite" {
                continue;
            }
            s.group_parent.insert(st.id.clone(), st.parent.clone());
            // v12's `getDir` gives a composite with no `direction` of its own TB.
            s.group_dir.insert(
                st.id.clone(),
                Some(dir_of(st.dir.as_deref().unwrap_or("TB"))),
            );
            s.group_ast.insert(st.id.clone(), st.ast.clone());
        }
        for r in &model.regions {
            if !s.group_parent.contains_key(&r.parent) {
                continue;
            }
            s.group_parent.insert(r.id.clone(), Some(r.parent.clone()));
            s.group_dir
                .insert(r.id.clone(), r.dir.as_deref().map(dir_of));
            s.group_ast.insert(r.id.clone(), r.ast.clone());
            match s.regions_of.iter_mut().find(|(p, _)| *p == r.parent) {
                Some((_, list)) => list.push(r.id.clone()),
                None => s.regions_of.push((r.parent.clone(), vec![r.id.clone()])),
            }
        }
        for st in &model.states {
            if st.kind != "composite" {
                let p = s.in_group(st.parent.as_deref());
                s.node_parent.insert(st.id.clone(), p);
            }
        }
        // Notes: a node in its state's scope, joined by an edge from the state or to it.
        for n in &model.notes {
            if !s.known(&n.target) {
                continue;
            }
            let p = s.parent_of(&n.target);
            s.node_parent.insert(n.ast.clone(), p);
            let (from, to) = if n.side == "left" {
                (n.ast.clone(), n.target.clone())
            } else {
                (n.target.clone(), n.ast.clone())
            };
            s.notes.push((n, format!("{from}-{to}"), from, to));
        }
        s.transitions = model
            .transitions
            .iter()
            .filter(|t| s.known(&t.from) && s.known(&t.to))
            .collect();
        // A group an edge crosses inherits its parent's direction.
        let mut crossed = HashSet::new();
        let ends: Vec<(String, String)> = s
            .transitions
            .iter()
            .map(|t| (t.from.clone(), t.to.clone()))
            .chain(s.notes.iter().map(|n| (n.2.clone(), n.3.clone())))
            .collect();
        for (a, b) in ends {
            if a == b {
                continue;
            }
            let x = s.ancestors(&a);
            let y = s.ancestors(&b);
            for g in x.iter().filter(|g| !y.contains(*g)) {
                crossed.insert(g.clone());
            }
            for g in y.iter().filter(|g| !x.contains(*g)) {
                crossed.insert(g.clone());
            }
        }
        s.crossed = crossed;
        s
    }

    fn in_group(&self, p: Option<&str>) -> Option<String> {
        p.filter(|p| self.group_parent.contains_key(*p))
            .map(str::to_owned)
    }

    fn parent_of(&self, id: &str) -> Option<String> {
        match self.group_parent.get(id) {
            Some(p) => self.in_group(p.as_deref()),
            None => self.node_parent.get(id).cloned().flatten(),
        }
    }

    fn known(&self, id: &str) -> bool {
        self.group_parent.contains_key(id) || self.node_parent.contains_key(id)
    }

    fn ancestors(&self, id: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        let mut p = self.parent_of(id);
        while let Some(g) = p {
            if !seen.insert(g.clone()) {
                break;
            }
            p = self.parent_of(&g);
            out.push(g);
        }
        out
    }

    fn depth_of(&self, id: &str) -> usize {
        self.ancestors(id).len()
    }

    /// The direction `scope`'s content runs in.
    fn flow_of(&mut self, scope: Option<&str>) -> Dir {
        // Iterative, and guarded against parent cycles (upstream recurses).
        let mut chain: Vec<Option<String>> = Vec::new();
        let mut at: Option<String> = scope.map(str::to_owned);
        let found = loop {
            if let Some(&d) = self.flow_memo.get(&at) {
                break d;
            }
            let Some(s) = at.clone() else {
                break self.root;
            };
            if chain.contains(&at) {
                self.cycle = true;
                break self.root;
            }
            let own = self.group_dir.get(&s).copied().flatten();
            if let Some(own) = own
                && !self.crossed.contains(&s)
            {
                break own;
            }
            chain.push(at.clone());
            at = self.parent_of(&s);
        };
        // Every scope on the way takes the direction found, as the recursion would set it.
        if !self.flow_memo.contains_key(&at) && !chain.contains(&at) {
            self.flow_memo.insert(at, found);
        }
        for c in chain {
            self.flow_memo.insert(c, found);
        }
        found
    }
}

/// Measures the model and builds the layout graph.
pub fn prepare<'a>(
    model: &'a StateModel,
    config: &StateConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    warnings: &mut Vec<Diagnostic>,
) -> Prepared<'a> {
    let units = PX_PROFILE;
    let b = &units.builder;
    let mut length = ConfigLengths::new("state", "STATE_CONFIG_IGNORED");
    let wrap = length
        .get(
            "wrappingWidth",
            &config.wrapping_width,
            Some(WRAP),
            warnings,
        )
        .unwrap_or(WRAP);
    let min_width = length
        .get(
            "minNodeWidth",
            &config.min_node_width,
            Some(MIN_WIDTH),
            warnings,
        )
        .unwrap_or(MIN_WIDTH);
    let mut class_defs: HashMap<&str, &[String]> = HashMap::new();
    for c in &model.classes {
        class_defs.insert(c.id.as_str(), c.styles.as_slice());
    }
    // Each composite's title position: `groupTitlePosition`, read once (top positions only).
    // Text output keeps the title on the top border, so it reads no position and warns of none.
    let titles = units
        .grid
        .is_none()
        .then(|| GroupTitles::new(config.group_title_position.as_ref(), STATE_TITLES, warnings));
    let mut m = Measure {
        font: Font {
            family: theme.value("fontFamily"),
            size: theme.number("fontSize"),
            weight: 400,
        },
        wrap: from_px(&units, wrap, true, 0.0),
        min_width: from_px(&units, min_width, true, 0.0),
        measurer,
        inline: theme.inline(),
        markdown_always_on: theme.markdown_always_on(),
        cells: units.grid.is_some(),
        class_defs,
        styles: HashMap::new(),
    };
    let mut sc = Scopes::new(model);
    let mut nodes: Vec<NodeView<'a>> = Vec::new();
    let mut groups: Vec<GroupView<'a>> = Vec::new();
    let blank = m.style_of(&[], &[], warnings);
    let empty = m.label("", &blank, 0.0);
    for s in &model.states {
        let style = m.style_of(&s.classes, &s.styles, warnings);
        if s.kind == "composite" {
            let (text, md) = label_text(s);
            let label = m.label_md(text, md, &style, f64::INFINITY);
            let parent = sc.parent_of(&s.id);
            let depth = sc.depth_of(&s.id);
            let flow = sc.flow_of(Some(&s.id));
            groups.push(GroupView {
                id: s.id.clone(),
                ast: s.ast.clone(),
                region: false,
                label,
                parent,
                depth,
                flow,
                style: style.clone(),
                state: Some(s),
            });
            let regions = sc
                .regions_of
                .iter()
                .find(|(p, _)| *p == s.id)
                .map(|(_, l)| l.clone())
                .unwrap_or_default();
            for r in regions {
                let depth = sc.depth_of(&r);
                let flow = sc.flow_of(Some(&r));
                groups.push(GroupView {
                    ast: sc.group_ast.get(&r).cloned().unwrap_or_default(),
                    id: r,
                    region: true,
                    label: empty.clone(),
                    parent: Some(s.id.clone()),
                    depth,
                    flow,
                    style: style.clone(),
                    state: None,
                });
            }
            continue;
        }
        let parent = sc.parent_of(&s.id);
        let flow = sc.flow_of(parent.as_deref());
        nodes.push(measure_state(s, style, parent, flow, &m));
    }
    for (note, _, _, _) in &sc.notes {
        let parent = sc.parent_of(&note.ast);
        let style = m.style_of(&[], &[], warnings);
        let label = m.label(&note.text, &style, b.wrap_width);
        nodes.push(NodeView {
            id: note.ast.clone(),
            ast: note.ast.clone(),
            shape: Shape::Note,
            w: label.width.max(0.0) + 2.0 * NOTE_PAD.0,
            h: label.height + 2.0 * NOTE_PAD.1,
            label,
            rows: None,
            parent,
            style,
            state: None,
        });
    }
    // Stable, as JavaScript's sort.
    groups.sort_by_key(|g| g.depth);
    let mut edges: Vec<EdgeView<'a>> = Vec::new();
    for t in &sc.transitions {
        let style = m.style_of(&[], &[], warnings);
        edges.push(EdgeView {
            id: t.id.clone(),
            ast: t.ast.clone(),
            source: t.from.clone(),
            target: t.to.clone(),
            label: m.label(&t.label, &style, b.edge_wrap),
            note: false,
            transition: Some(t),
        });
    }
    for (note, id, from, to) in &sc.notes {
        edges.push(EdgeView {
            id: id.clone(),
            ast: note.ast.clone(),
            source: from.clone(),
            target: to.clone(),
            label: empty.clone(),
            note: true,
            transition: None,
        });
    }
    warnings.extend(theme.inline().take());
    let mut curves = CurveResolver::new(theme.curve(), STATE_CURVE);
    let curve = curves.curve(&[config.curve.as_deref()]);
    warnings.append(&mut curves.reporter.warnings);
    let node_spacing = length.get("nodeSpacing", &config.node_spacing, None, warnings);
    let rank_spacing = length.get("rankSpacing", &config.rank_spacing, None, warnings);
    let title_at: Vec<Option<&'static str>> = groups
        .iter()
        .map(|g| {
            (g.label.height > 0.0)
                .then(|| titles.as_ref().and_then(|t| t.of(None, &g.id, warnings)))
                .flatten()
        })
        .collect();
    let graph = layout_graph(
        model,
        &nodes,
        &groups,
        &title_at,
        &edges,
        &sc,
        &units,
        (node_spacing, rank_spacing, curve),
    );
    Prepared {
        graph,
        curve,
        nodes,
        groups,
        edges,
        regions: sc.regions_of,
        too_deep: sc.cycle,
    }
}

fn measure_state<'a>(
    s: &'a State,
    style: Rc<CheckedStyle>,
    parent: Option<String>,
    flow: Dir,
    m: &Measure<'_>,
) -> NodeView<'a> {
    let empty = m.label("", &style, 0.0);
    let mut view = NodeView {
        id: s.id.clone(),
        ast: s.ast.clone(),
        shape: Shape::State,
        label: empty,
        rows: None,
        w: 0.0,
        h: 0.0,
        parent,
        style,
        state: Some(s),
    };
    let pseudo = |v: &mut NodeView<'a>, shape: Shape, w: f64, h: f64| {
        v.shape = shape;
        v.w = w;
        v.h = h;
    };
    match s.kind.as_str() {
        "start" => pseudo(&mut view, Shape::Start, PSEUDO, PSEUDO),
        "end" => pseudo(&mut view, Shape::End, PSEUDO, PSEUDO),
        "choice" => pseudo(&mut view, Shape::Choice, CHOICE, CHOICE),
        "fork" | "join" => {
            let (w, h) = if sideways(flow) {
                (BAR_SHORT, BAR_LONG)
            } else {
                (BAR_LONG, BAR_SHORT)
            };
            let shape = if s.kind == "fork" {
                Shape::Fork
            } else {
                Shape::Join
            };
            pseudo(&mut view, shape, w, h);
        }
        _ if s.descriptions.len() > 1 => {
            // v12 `rectWithTitle`: the first description as the title, a divider, then the
            // other description lines (v12 stateDb `label[0]` and `label.slice(1)`). The id is
            // not drawn.
            // Both break only at a written `\n`, as v12's `createLabel` (infinite width) did
            // (D731).
            let (title, md) = description(s, 0);
            let label = m.label_md(title, md, &view.style, f64::INFINITY);
            let (more, md) = rows_text(s);
            let rows = m.label_md(&more, md, &view.style, f64::INFINITY);
            let wide = if label.width > rows.width {
                label.width
            } else {
                rows.width
            };
            view.w = wide.max(m.min_width) + 2.0 * STATE_PAD.0;
            view.h = label.height + rows.height + DESC_GAP + 2.0 * STATE_PAD.1;
            view.shape = Shape::Described;
            view.label = label;
            view.rows = Some(rows);
        }
        _ => {
            let (text, md) = label_text(s);
            let label = m.label_md(text, md, &view.style, m.wrap);
            view.w = label.width.max(m.min_width) + 2.0 * STATE_PAD.0;
            view.h = label.height + 2.0 * STATE_PAD.1;
            view.label = label;
        }
    }
    view
}

#[allow(clippy::too_many_arguments)]
fn layout_graph(
    model: &StateModel,
    nodes: &[NodeView<'_>],
    groups: &[GroupView<'_>],
    title_at: &[Option<&'static str>],
    edges: &[EdgeView<'_>],
    sc: &Scopes<'_>,
    units: &UnitProfile,
    (node_spacing, rank_spacing, curve): (Option<f64>, Option<f64>, Curve),
) -> LayoutGraph {
    let b = &units.builder;
    let from_config = |value: Option<f64>, fallback: f64, horizontal: bool, min: f64| match value {
        Some(px) => from_px(units, px, horizontal, min),
        None => fallback,
    };
    let root = dir_of(&model.direction);
    let along_x = sideways(root);
    let spacing_on = |rank_x: bool, node_x: bool| LayoutSpacing {
        node: from_config(node_spacing, b.spacing.node, node_x, b.min_spacing.node),
        rank: from_config(rank_spacing, b.spacing.rank, rank_x, b.min_spacing.rank),
        edge: b.spacing.edge,
    };
    let spacing = spacing_on(along_x, !along_x);
    let down = spacing_on(false, true);
    let turned = down.node != spacing.node || down.rank != spacing.rank;
    let has_regions = |id: &str| sc.regions_of.iter().any(|(p, _)| p == id);
    // Composites a reopening left holding plain children beside its regions.
    let mut mixed: HashSet<&str> = HashSet::new();
    for p in nodes
        .iter()
        .map(|n| n.parent.as_deref())
        .chain(
            groups
                .iter()
                .filter(|g| !g.region)
                .map(|g| g.parent.as_deref()),
        )
        .flatten()
    {
        if has_regions(p) {
            mixed.insert(p);
        }
    }
    // Document order, for `grid` (D879): a composite sits among its sibling states, and its
    // regions follow it. Notes carry none, and come after.
    let regions: HashMap<&str, &Vec<String>> = sc
        .regions_of
        .iter()
        .map(|(parent, regions)| (parent.as_str(), regions))
        .collect();
    let mut order: HashMap<&str, usize> = HashMap::new();
    for state in &model.states {
        let own = regions
            .get(state.id.as_str())
            .into_iter()
            .copied()
            .flatten();
        for id in std::iter::once(&state.id).chain(own) {
            order.insert(id, order.len());
        }
    }
    LayoutGraph {
        align: Vec::new(),
        direction: root,
        nodes: nodes
            .iter()
            .map(|n| LayoutNode {
                id: n.id.clone(),
                width: n.w,
                height: n.h,
                parent: n.parent.clone(),
                // Round shapes take every edge at the middle of a side.
                span: matches!(n.shape, Shape::Start | Shape::End | Shape::Choice).then_some(0.0),
                order: order.get(n.id.as_str()).copied(),
                ..LayoutNode::default()
            })
            .collect(),
        groups: groups
            .iter()
            .zip(title_at)
            .map(|(g, &at)| {
                let titled = g.label.height > 0.0;
                let split = !g.region && has_regions(&g.id) && !mixed.contains(g.id.as_str());
                // The title strip (D732): half of `titlePad` above the title, a quarter of it
                // between the title and the strip line, then `groupPad` to the first child.
                // Regions start at the strip line and bring their own `groupPad`. On the grid
                // the title is on the border row and no strip is drawn.
                let half = b.title_pad / 2.0;
                let strip = if units.grid.is_some() {
                    b.title_pad
                } else {
                    half + half / 2.0 + if split { 0.0 } else { b.group_pad }
                };
                let top = if titled { strip } else { b.group_pad };
                let padding = if split {
                    Padding {
                        top,
                        right: 0.0,
                        bottom: 0.0,
                        left: 0.0,
                    }
                } else {
                    Padding {
                        top,
                        right: b.group_pad,
                        bottom: b.group_pad,
                        left: b.group_pad,
                    }
                };
                LayoutGroup {
                    title_position: at.and_then(TitlePosition::parse),
                    id: g.id.clone(),
                    parent: g.parent.clone(),
                    direction: sc.group_dir.get(&g.id).copied().flatten(),
                    padding,
                    title: titled.then_some(Size {
                        width: g.label.width,
                        height: g.label.height,
                    }),
                    placement: None,
                    order: order.get(g.id.as_str()).copied(),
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
                ..LayoutEdge::default()
            })
            .collect(),
        spacing,
        turned_spacing: turned.then_some(down),
        diagram_padding: Some(b.diagram_padding),
        routing: Some(if units.grid.is_none() {
            curve_routing(curve)
        } else {
            EdgeRouting::Stepped
        }),
        head_room: Some(b.head_room),
        available_width: None,
        metrics: Some(units.engine),
        grid: units.grid,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Axis {
    X,
    Y,
}

fn span_of(g: &LayoutModelGroup, axis: Axis) -> (f64, f64) {
    match axis {
        Axis::X => (g.x - g.width / 2.0, g.x + g.width / 2.0),
        Axis::Y => (g.y - g.height / 2.0, g.y + g.height / 2.0),
    }
}

fn sorted_spans(boxes: &[LayoutModelGroup], axis: Axis) -> Vec<(f64, f64)> {
    let mut spans: Vec<(f64, f64)> = boxes.iter().map(|g| span_of(g, axis)).collect();
    spans.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    spans
}

/// True when the regions' spans on `axis` are pairwise disjoint.
fn apart(boxes: &[LayoutModelGroup], axis: Axis) -> bool {
    let spans = sorted_spans(boxes, axis);
    (1..spans.len()).all(|i| spans[i].0 >= spans[i - 1].1 - EPS)
}

/// Stretches each composite's region frames to its inner extent along the axis they share, and
/// returns the dividers.
fn stretch_regions(p: &Prepared<'_>, groups: &mut [LayoutModelGroup]) -> Vec<Divider> {
    let mut dividers = Vec::new();
    // The engine puts a group's title inside its top padding.
    let padding: HashMap<&str, Padding> = p
        .graph
        .groups
        .iter()
        .map(|g| {
            let mut pad = g.padding;
            pad.top += g.title.map_or(0.0, |t| t.height);
            (g.id.as_str(), pad)
        })
        .collect();
    let index: HashMap<String, usize> = groups
        .iter()
        .enumerate()
        .map(|(i, g)| (g.id.clone(), i))
        .collect();
    for (comp, ids) in &p.regions {
        let Some(&oi) = index.get(comp) else { continue };
        let Some(at) = ids
            .iter()
            .map(|id| index.get(id).copied())
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let outer = groups[oi].clone();
        let Some(pad) = padding.get(comp.as_str()) else {
            continue;
        };
        let inner_x = (
            outer.x - outer.width / 2.0 + pad.left,
            outer.x + outer.width / 2.0 - pad.right,
        );
        let inner_y = (
            outer.y - outer.height / 2.0 + pad.top,
            outer.y + outer.height / 2.0 - pad.bottom,
        );
        let regions: Vec<LayoutModelGroup> = at.iter().map(|&i| groups[i].clone()).collect();
        let flow = p.groups.iter().find(|g| g.id == *comp).map(|g| g.flow);
        let prefer = if flow.is_some_and(sideways) {
            [Axis::Y, Axis::X]
        } else {
            [Axis::X, Axis::Y]
        };
        let across = if regions.len() == 1 {
            None
        } else {
            prefer.into_iter().find(|&a| apart(&regions, a))
        };
        if regions.len() > 1 && across.is_none() {
            continue;
        }
        let stretch: Vec<Axis> = match across {
            Some(Axis::X) => vec![Axis::Y],
            Some(Axis::Y) => vec![Axis::X],
            None => vec![Axis::X, Axis::Y],
        };
        for &i in &at {
            let r = &mut groups[i];
            for &axis in &stretch {
                if axis == Axis::X {
                    r.x = (inner_x.0 + inner_x.1) / 2.0;
                    r.width = inner_x.1 - inner_x.0;
                } else {
                    r.y = (inner_y.0 + inner_y.1) / 2.0;
                    r.height = inner_y.1 - inner_y.0;
                }
            }
        }
        let Some(across) = across else { continue };
        let now: Vec<LayoutModelGroup> = at.iter().map(|&i| groups[i].clone()).collect();
        let sorted = sorted_spans(&now, across);
        for i in 1..sorted.len() {
            let mid = (sorted[i - 1].1 + sorted[i].0) / 2.0;
            dividers.push(if across == Axis::X {
                Divider {
                    composite: comp.clone(),
                    x1: mid,
                    y1: inner_y.0,
                    x2: mid,
                    y2: inner_y.1,
                }
            } else {
                Divider {
                    composite: comp.clone(),
                    x1: inner_x.0,
                    y1: mid,
                    x2: inner_x.1,
                    y2: mid,
                }
            });
        }
    }
    dividers
}
