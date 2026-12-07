// Ported from @mermaid-js/diagram-radar 13.0.0-beta.5, `src/parser/normalise.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! From the parser's nodes to the [`RadarModel`], as v12's DB resolved them, with upstream's
//! warnings about what is not drawn. Upstream's `related` locations are not kept (naiad's
//! diagnostics have none).

use std::collections::HashMap;

use naiad_core::Severity;
use naiad_core::parser_kit::string;

use crate::model::{Axis, Curve, Entry, Graticule, MAX_TICKS, Options, RadarModel, largest_entry};
use crate::parser::Found;

/// A detailed entry names no axis: it is ignored.
pub const RADAR_UNKNOWN_AXIS: &str = "RADAR_UNKNOWN_AXIS";
/// `ticks` above [`MAX_TICKS`]: clamped.
pub const RADAR_TICKS_CLAMPED: &str = "RADAR_TICKS_CLAMPED";
/// A detailed curve leaves an axis out.
pub const RADAR_MISSING_ENTRY: &str = "RADAR_MISSING_ENTRY";
/// Detailed entries and no axis at all.
pub const RADAR_NO_AXES: &str = "RADAR_NO_AXES";
/// A curve whose entry count is not the axis count: not drawn.
pub const RADAR_CURVE_SKIPPED: &str = "RADAR_CURVE_SKIPPED";
/// `max = min`: every curve is drawn at the centre.
pub const RADAR_EMPTY_RANGE: &str = "RADAR_EMPTY_RANGE";

type Span = (usize, usize);

/// An `axis` item.
pub(crate) struct AxisNode {
    pub name: String,
    pub label: Option<(String, bool)>,
    pub ast: String,
}

/// A curve's entry.
pub(crate) struct EntryNode {
    pub ast: String,
    pub range: Span,
    /// The axis a detailed entry names, with its range.
    pub axis: Option<(String, Span)>,
    pub value: f64,
}

/// A `curve` item.
pub(crate) struct CurveNode {
    pub name: String,
    pub label: Option<(String, bool)>,
    pub ast: String,
    pub range: Span,
    pub entries: Vec<EntryNode>,
}

impl CurveNode {
    /// Whether its entries are positional (upstream: the first names no axis).
    fn positional(&self) -> bool {
        self.entries.first().is_none_or(|e| e.axis.is_none())
    }
}

/// An option's value.
#[derive(Clone, Copy)]
pub(crate) enum OptionValue {
    Number(f64),
    Bool(bool),
    /// `true` for `polygon`.
    Graticule(bool),
}

/// An option statement.
pub(crate) struct OptionNode {
    pub name: &'static str,
    pub value: OptionValue,
    pub range: Span,
    pub value_range: Span,
}

/// What the parser read.
pub(crate) struct Parts<'a> {
    pub src: &'a [u16],
    pub axes: Vec<AxisNode>,
    pub curves: Vec<CurveNode>,
    pub options: Vec<OptionNode>,
    pub title: String,
    pub title_ast: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
    pub front_matter_title: Option<String>,
}

impl Parts<'_> {
    /// The last option of this name (upstream's `Map.set` per statement).
    fn option(&self, name: &str) -> Option<&OptionNode> {
        self.options.iter().rev().find(|o| o.name == name)
    }

    fn written(&self, o: &OptionNode) -> String {
        string(&self.src[o.value_range.0..o.value_range.1])
    }
}

/// The model. Errors and warnings go to `found`.
pub(crate) fn normalise(parts: Parts<'_>, found: &mut Vec<Found>) -> RadarModel {
    let axes: Vec<Axis> = parts
        .axes
        .iter()
        .map(|a| Axis {
            name: a.name.clone(),
            label: a
                .label
                .as_ref()
                .map_or_else(|| a.name.clone(), |l| l.0.clone()),
            markdown: a.label.as_ref().is_some_and(|l| l.1),
            ast: a.ast.clone(),
        })
        .collect();
    let mut unknown: Vec<(&EntryNode, &CurveNode)> = Vec::new();
    let positions = AxisPositions::new(&axes);
    let curves: Vec<Curve> = parts
        .curves
        .iter()
        .map(|c| resolve_curve(c, &axes, &positions, &mut unknown, found))
        .collect();
    if !axes.is_empty() {
        unknown_axes(&unknown, found);
    }
    let options = resolve_options(&parts, found);
    drawing_warnings(&parts, &curves, &options, found);
    let title = if parts.title.is_empty() {
        parts.front_matter_title.clone().filter(|t| !t.is_empty())
    } else {
        Some(parts.title.clone())
    };
    let title_ast = if parts.title.is_empty() {
        None
    } else {
        parts.title_ast.clone().filter(|a| !a.is_empty())
    };
    RadarModel {
        axes,
        curves,
        options,
        title,
        title_ast,
        acc_title: parts.acc_title,
        acc_descr: parts.acc_descr,
    }
}

/// Where each axis name stands among the axes, built once so that a curve's work is its own
/// entries rather than every axis (upstream walks the axes for each curve).
struct AxisPositions<'a>(HashMap<&'a str, Vec<usize>>);

impl<'a> AxisPositions<'a> {
    fn new(axes: &'a [Axis]) -> Self {
        let mut map: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, a) in axes.iter().enumerate() {
            map.entry(a.name.as_str()).or_default().push(i);
        }
        Self(map)
    }
}

/// v12 `computeCurveEntries`: positional entries as written; detailed ones, for each axis in
/// order, the first entry naming it.
fn resolve_curve<'a>(
    c: &'a CurveNode,
    axes: &[Axis],
    positions: &AxisPositions<'_>,
    unknown: &mut Vec<(&'a EntryNode, &'a CurveNode)>,
    found: &mut Vec<Found>,
) -> Curve {
    let entry = |e: &EntryNode| Entry {
        value: e.value,
        ast: e.ast.clone(),
    };
    let curve = |entries: Vec<Entry>| Curve {
        name: c.name.clone(),
        label: c
            .label
            .as_ref()
            .map_or_else(|| c.name.clone(), |l| l.0.clone()),
        markdown: c.label.as_ref().is_some_and(|l| l.1),
        entries,
        ast: c.ast.clone(),
    };
    if c.positional() {
        return curve(c.entries.iter().map(entry).collect());
    }
    if axes.is_empty() {
        found.push((
            RADAR_NO_AXES,
            Severity::Error,
            "Axes must be populated before curves for reference entries".into(),
            c.range,
        ));
        return curve(Vec::new());
    }
    let mut first: HashMap<&str, &EntryNode> = HashMap::new();
    for e in &c.entries {
        let name = e.axis.as_ref().map_or("", |(a, _)| a.as_str());
        if !positions.0.contains_key(name) {
            unknown.push((e, c));
        }
        if let Some((a, _)) = &e.axis {
            first.entry(a.as_str()).or_insert(e);
        }
    }
    // For each axis in order, the first entry naming it; the first axis without one is missing.
    let mut placed: Vec<(usize, &EntryNode)> = first
        .iter()
        .filter_map(|(name, e)| positions.0.get(name).map(|ps| (ps, *e)))
        .flat_map(|(ps, e)| ps.iter().map(move |&p| (p, e)))
        .collect();
    placed.sort_unstable_by_key(|&(p, _)| p);
    let missing = (placed.len() < axes.len()).then(|| {
        let gap = placed
            .iter()
            .enumerate()
            .find(|&(i, &(p, _))| p != i)
            .map_or(placed.len(), |(i, _)| i);
        &axes[gap]
    });
    let entries: Vec<Entry> = placed.into_iter().map(|(_, e)| entry(e)).collect();
    if let Some(m) = missing {
        found.push((
            RADAR_MISSING_ENTRY,
            Severity::Error,
            format!("Missing entry for axis {}", m.label),
            c.range,
        ));
    }
    curve(entries)
}

/// One warning for the entries that name no axis, at the first.
fn unknown_axes(unknown: &[(&EntryNode, &CurveNode)], found: &mut Vec<Found>) {
    let Some(&(entry, curve)) = unknown.first() else {
        return;
    };
    let axis = entry.axis.as_ref().map_or("", |(a, _)| a.as_str());
    let at = entry.axis.as_ref().map_or(entry.range, |(_, r)| *r);
    let n = unknown.len() - 1;
    let more = match n {
        0 => String::new(),
        1 => " (and 1 more entry)".into(),
        _ => format!(" (and {n} more entries)"),
    };
    found.push((
        RADAR_UNKNOWN_AXIS,
        Severity::Warning,
        format!(
            "`{axis}` in curve `{}` names no axis{more}: the value is ignored. Declare the axis \
             with `axis`, or use the name of one.",
            curve.name
        ),
        at,
    ));
}

fn values(n: usize) -> String {
    format!("{n} {}", if n == 1 { "value" } else { "values" })
}

/// Upstream's two findings about what is drawn: skipped positional curves, and an empty range.
fn drawing_warnings(
    parts: &Parts<'_>,
    curves: &[Curve],
    options: &Options,
    found: &mut Vec<Found>,
) {
    let n = parts.axes.len();
    let mut drawn: Vec<&CurveNode> = Vec::new();
    let mut skipped: Vec<&CurveNode> = Vec::new();
    for (c, resolved) in parts.curves.iter().zip(curves) {
        if n > 0 && resolved.entries.len() == n {
            drawn.push(c);
        } else if c.positional() {
            skipped.push(c);
        }
    }
    if let Some(first) = skipped.first() {
        let k = skipped.len() - 1;
        let more = match k {
            0 => String::new(),
            1 => " (and 1 more curve)".into(),
            _ => format!(" (and {k} more curves)"),
        };
        let has = values(first.entries.len());
        let message = if n > 0 {
            format!(
                "The curve `{}` has {has} for {n} {}{more}: it is not drawn. Give it one value \
                 per axis.",
                first.name,
                if n == 1 { "axis" } else { "axes" }
            )
        } else {
            format!(
                "The curve `{}` has {has} and there is no axis{more}: it is not drawn. Declare \
                 the axes with `axis`.",
                first.name
            )
        };
        found.push((RADAR_CURVE_SKIPPED, Severity::Warning, message, first.range));
    }
    let max = options.max.unwrap_or_else(|| largest_entry(curves));
    if drawn.is_empty() || max != options.min {
        return;
    }
    let max_option = parts.option("max");
    let min_option = parts.option("min");
    let written = |o: &OptionNode| format!("`{} {}`", o.name, parts.written(o));
    let tail = "every curve is drawn at the centre.";
    let message = match (max_option, min_option) {
        (Some(a), Some(b)) => format!(
            "{} and {} are the same value: {tail}",
            written(a),
            written(b)
        ),
        (Some(a), None) => format!(
            "{} gives the chart no range, as values start at 0: {tail}",
            written(a)
        ),
        (None, Some(b)) => format!(
            "{} is the largest value too, so the chart has no range: {tail}",
            written(b)
        ),
        (None, None) => format!("Every value is 0, so the chart has no range: {tail}"),
    };
    let at = max_option
        .or(min_option)
        .map_or(drawn[0].range, |o| o.range);
    found.push((RADAR_EMPTY_RANGE, Severity::Warning, message, at));
}

/// v12 `setOptions`: the last of each name, else the default; `ticks` at most 32.
fn resolve_options(parts: &Parts<'_>, found: &mut Vec<Found>) -> Options {
    let number = |name: &str| match parts.option(name).map(|o| o.value) {
        Some(OptionValue::Number(v)) => Some(v),
        _ => None,
    };
    let mut ticks = number("ticks").unwrap_or(5.0);
    if let Some(t) = parts.option("ticks")
        && ticks > MAX_TICKS
    {
        found.push((
            RADAR_TICKS_CLAMPED,
            Severity::Warning,
            format!(
                "`ticks {}` is more than 32: the chart draws 32 rings.",
                parts.written(t)
            ),
            t.value_range,
        ));
        ticks = MAX_TICKS;
    }
    let show_legend = match parts.option("showLegend").map(|o| o.value) {
        Some(OptionValue::Bool(b)) => b,
        _ => true,
    };
    let graticule = match parts.option("graticule").map(|o| o.value) {
        Some(OptionValue::Graticule(true)) => Graticule::Polygon,
        _ => Graticule::Circle,
    };
    Options {
        show_legend,
        ticks,
        max: number("max"),
        min: number("min").unwrap_or(0.0),
        graticule,
    }
}
