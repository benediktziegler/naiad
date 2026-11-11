// Ported from mermaid 12.3.0, `src/diagrams/eventmodeling/db.ts` (`getState`, the deciders
// and evolvers, `calculateTextProps`, `calculateSwimlaneProps`, `calculateX`) and the geometry
// of `src/diagrams/eventmodeling/renderer.ts` (box and relation positions, `setupGraphViewbox`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Where Mermaid 12 puts an event model's swimlanes, boxes and relations. Its DB places the
//! frames one by one: each box goes into its swimlane (one per entity group, and a new one for
//! every namespaced frame, since v12 never records a swimlane's namespace), right of the
//! previous box, overlapping it unless they share a swimlane; then the swimlanes are stacked.
//! A box's size comes from measuring its label's HTML as text, tags and all.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use naiad_core::text::Measurer;
use naiad_marked::html::purify;

use crate::config::EventModelingConfig;
use crate::model::{EventModel, Frame};
use crate::text::{Texts, index_of, last_index_of, substring};

/// The smallest swimlane height.
pub const SWIMLANE_MIN_HEIGHT: f64 = 70.0;
/// The space above and below the boxes in a swimlane.
pub const SWIMLANE_PADDING: f64 = 15.0;
/// The space between swimlanes.
pub const SWIMLANE_GAP: f64 = 10.0;
/// The space around a box's text, and between boxes.
pub const BOX_PADDING: f64 = 10.0;
/// How far a box reaches back under the previous one in another swimlane.
pub const BOX_OVERLAP: f64 = 90.0;
/// Where the first box starts.
pub const CONTENT_START_X: f64 = 250.0;
/// The widest a label's lines are wrapped to.
pub const TEXT_MAX_WIDTH: f64 = 430.0;

/// A swimlane.
#[derive(Debug, Clone, PartialEq)]
pub struct Swimlane {
    /// Its index: 0 for the UI and automation lane, 100 for commands and read models, 200 for
    /// events, the numbers after them for namespaced frames.
    pub index: i64,
    /// Its label.
    pub label: String,
    /// The right edge of its last box.
    pub r: f64,
    /// Its top.
    pub y: f64,
    /// Its height.
    pub height: f64,
    /// The height of its tallest box.
    pub max_height: f64,
}

/// A frame's box.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameBox {
    /// The frame's index in the model.
    pub frame: usize,
    /// Its left edge.
    pub x: f64,
    /// Its top when it was placed (the swimlanes move later; the renderer reads the final
    /// swimlane instead).
    pub y: f64,
    /// Its right edge plus the box padding.
    pub r: f64,
    /// Its width.
    pub width: f64,
    /// Its height.
    pub height: f64,
    /// Its swimlane's index.
    pub swimlane: i64,
    /// The name, wrapped (lines joined by `<br/>`).
    pub name: String,
    /// The data, wrapped, with no-break spaces as `&nbsp;` (shared by the frames that name
    /// the same data block).
    pub data: Option<Rc<str>>,
}

/// What v12 writes before the data in a box's label.
const CODE_OPEN: &str =
    "<br/><br/><code style=\"text-align: left; display: block;max-width:430px\">";

impl FrameBox {
    /// The label's HTML, as v12's `calculateTextProps` writes it.
    pub fn html(&self) -> String {
        let mut out = format!("<b>{}</b>", self.name);
        if let Some(d) = &self.data {
            out.push_str(CODE_OPEN);
            out.push_str(d);
            out.push_str("</code>");
        }
        out
    }
}

/// An arrow between two boxes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Relation {
    /// The source box.
    pub source: usize,
    /// The target box.
    pub target: usize,
    /// Start point.
    pub from: (f64, f64),
    /// End point.
    pub to: (f64, f64),
}

/// An event model laid out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EventModelLayout {
    /// The swimlanes, by index.
    pub swimlanes: Vec<Swimlane>,
    /// The boxes, one per frame, in order.
    pub boxes: Vec<FrameBox>,
    /// The relations.
    pub relations: Vec<Relation>,
    /// The right edge the swimlanes reach (minus their padding).
    pub max_r: f64,
    /// The viewBox: `x`, `y`, width and height.
    pub view_box: [f64; 4],
}

impl EventModelLayout {
    /// The final top of a box: its swimlane's top plus the padding.
    pub fn box_y(&self, b: &FrameBox) -> f64 {
        self.swimlanes
            .iter()
            .find(|s| s.index == b.swimlane)
            .map_or(0.0, |s| s.y)
            + SWIMLANE_PADDING
    }
}

/// `extractNamespace`: the first part of a name of exactly two parts.
fn namespace(entity: &str) -> Option<&str> {
    let mut parts = entity.split('.');
    let (a, _b) = (parts.next()?, parts.next()?);
    parts.next().is_none().then_some(a)
}

/// `extractName`: the second part of a name of exactly two parts, else the name.
fn name(entity: &str) -> &str {
    let mut parts = entity.split('.');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(_), Some(b), None) => b,
        _ => entity,
    }
}

/// `findNextAvailableIndex`: one more than the largest index strictly between the bounds, or
/// than the lower bound.
fn next_index(lanes: &BTreeMap<i64, Swimlane>, min: i64, max: i64) -> i64 {
    lanes
        .keys()
        .copied()
        .filter(|&k| k > min && k < max)
        .fold(min, i64::max)
        + 1
}

/// `calculateSwimlaneProps`. v12 looks a namespace's swimlane up by a `namespace` field its
/// swimlanes never get, so a namespaced frame always opens a new swimlane.
fn swimlane_props(frame: &Frame, lanes: &BTreeMap<i64, Swimlane>) -> (i64, String) {
    let ns = namespace(&frame.entity);
    let (base, label, prefix) = match frame.entity_type.as_str() {
        "ui" | "pcr" | "processor" => (0, "UI/Automation", "UI/A: "),
        "rmo" | "readmodel" | "cmd" | "command" => (100, "Command/Read Model", "C/RM: "),
        _ => (200, "Events", "Stream: "),
    };
    match ns {
        Some(ns) => (next_index(lanes, base, base + 100), format!("{prefix}{ns}")),
        None => (base, label.to_owned()),
    }
}

/// The data text of `calculateTextProps`: cut as v12 cuts it (in UTF-16 units, the character
/// before the last `}` dropped too), sanitized, wrapped, spaces made `&nbsp;`.
fn data_html(t: &Texts, value: &str, open: &str, block: bool) -> String {
    let u: Vec<u16> = value.encode_utf16().collect();
    let u = substring(
        &u,
        index_of(&u, open) + open.encode_utf16().count() as i64,
        None,
    );
    let u = substring(&u, 0, Some(last_index_of(&u, u16::from(b'}')) - 1));
    let text = purify(&String::from_utf16_lossy(&u));
    let mut html = t.wrap_label(&text, TEXT_MAX_WIDTH).replace(' ', "&nbsp;");
    if block {
        html.push_str("<br/>");
    }
    html
}

/// Lays out an event model as Mermaid 12 does.
pub fn layout_event_model(
    model: &EventModel,
    config: &EventModelingConfig,
    measurer: &dyn Measurer,
) -> EventModelLayout {
    let t = Texts { measurer };
    // The first data entity of each name, and its HTML once computed (v12 memoizes wrapping).
    let mut data_by_name: HashMap<&str, usize> = HashMap::new();
    for (i, d) in model.data.iter().enumerate() {
        data_by_name.entry(d.name.as_str()).or_insert(i);
    }
    // Each data block's HTML and the size of the label's lines from `<code …>` on, once
    // computed (v12 memoizes wrapping and measuring).
    let mut data_cache: HashMap<usize, (Rc<str>, (f64, f64))> = HashMap::new();
    let mut box_by_name: HashMap<&str, usize> = HashMap::new();

    let mut lanes: BTreeMap<i64, Swimlane> = BTreeMap::new();
    let mut boxes: Vec<FrameBox> = Vec::new();
    let mut relations: Vec<(usize, usize)> = Vec::new();
    let mut previous: Option<i64> = None;
    let mut max_r = 0.0;

    for (index, frame) in model.frames.iter().enumerate() {
        // calculateTextProps.
        let name = t.wrap_label(&purify(name(&frame.entity)), TEXT_MAX_WIDTH);
        // The label is `<b>name</b>`, then `<br/><br/>` and the data in a `<code>`; measured
        // in parts, as each line's width is rounded and the widest kept.
        let code_dims = |t: &Texts, d: &str| t.dims(&format!("{}{d}</code>", &CODE_OPEN[10..]));
        let mut data: Option<(Rc<str>, (f64, f64))> = frame.data_inline.as_deref().map(|v| {
            let d = data_html(&t, v, "{", false);
            let dims = code_dims(&t, &d);
            (Rc::from(d), dims)
        });
        if let Some(&d) = frame
            .data_reference
            .as_deref()
            .and_then(|r| data_by_name.get(r))
        {
            let entry = data_cache.entry(d).or_insert_with(|| {
                let html = data_html(&t, &model.data[d].block, "{\n", true);
                let dims = code_dims(&t, &html);
                (Rc::from(html), dims)
            });
            data = Some(entry.clone());
        }
        let (mut w, mut h) = t.dims(&format!("<b>{name}</b>"));
        if let Some((_, (cw, ch))) = &data {
            // The empty line between the name and the data.
            w = w
                .max(naiad_core::jsnum::round(t.width("\u{200b}")))
                .max(*cw);
            h += crate::text::FONT_SIZE + ch;
        }
        let data = data.map(|(d, _)| d);
        let text_width = if data.is_some() { w / 3.0 } else { w };
        let dimension = (text_width + 2.0 * BOX_PADDING, h + 2.0 * BOX_PADDING);

        // evolveFramePositioned.
        let (lane_index, label) = swimlane_props(frame, &lanes);
        let width = dimension.0.clamp(80.0, 450.0) + 2.0 * BOX_PADDING;
        let height = dimension.1.clamp(80.0, 750.0) + 2.0 * BOX_PADDING;
        let (lane_r, lane_y) = lanes.get(&lane_index).map_or(
            (0.0, lane_index as f64 * SWIMLANE_MIN_HEIGHT + SWIMLANE_GAP),
            |l| (l.r, l.y),
        );
        // calculateX (a swimlane's `r` counts when it is not 0).
        let x = match (previous, boxes.last()) {
            (None, _) => CONTENT_START_X,
            (Some(p), _) if p == lane_index && lane_r != 0.0 => lane_r + BOX_PADDING,
            (_, None) => CONTENT_START_X,
            (_, Some(b)) => b.r - BOX_OVERLAP + BOX_PADDING,
        };
        let r = x + width + BOX_PADDING;
        // calculateMaxRight: the right edges of the swimlanes so far (this one's before this
        // box) and this box's.
        max_r = lanes.values().map(|l| l.r).fold(r, f64::max);
        let lane = lanes.entry(lane_index).or_insert_with(|| Swimlane {
            index: lane_index,
            label,
            r: 0.0,
            y: lane_y,
            height: SWIMLANE_MIN_HEIGHT,
            max_height: SWIMLANE_MIN_HEIGHT,
        });
        let y = SWIMLANE_PADDING + lane.y;
        lane.r = x + width;
        lane.max_height = lane.max_height.max(height);
        lane.height = SWIMLANE_MIN_HEIGHT.max(lane.max_height) + 2.0 * SWIMLANE_PADDING;
        boxes.push(FrameBox {
            frame: index,
            x,
            y,
            r,
            width,
            height,
            swimlane: lane_index,
            name,
            data,
        });
        previous = Some(lane_index);
        let mut y = 0.0;
        for (k, l) in lanes.values_mut().enumerate() {
            l.y = if k == 0 { 0.0 } else { y };
            y = l.y + l.height + SWIMLANE_GAP;
        }
        box_by_name.entry(frame.name.as_str()).or_insert(index);

        // The relations.
        if !frame.sources.is_empty() {
            let wanted: HashSet<&str> = frame.sources.iter().map(String::as_str).collect();
            for source in model
                .frames
                .iter()
                .filter(|f| wanted.contains(f.name.as_str()))
            {
                if let Some(&s) = box_by_name.get(source.name.as_str()) {
                    relations.push((s, index));
                }
            }
        } else if index > 0 && !frame.reset {
            let lane = boxes[index].swimlane;
            if let Some(s) = (0..index).rev().find(|&i| boxes[i].swimlane != lane) {
                relations.push((s, index));
            }
        }
    }
    let mut layout = EventModelLayout {
        swimlanes: lanes.into_values().collect(),
        boxes,
        relations: Vec::new(),
        max_r,
        view_box: [0.0; 4],
    };
    layout.relations = relations
        .into_iter()
        .map(|(s, t)| relation(&layout, s, t))
        .collect();
    layout.view_box = view_box(&layout, config, measurer);
    layout
}

/// `renderD3Relation`: from two thirds across the source to one third across the target, from
/// the source's bottom to the target's top, or top to bottom when the target is higher.
fn relation(layout: &EventModelLayout, source: usize, target: usize) -> Relation {
    let (s, t) = (&layout.boxes[source], &layout.boxes[target]);
    let (sy, ty) = (layout.box_y(s), layout.box_y(t));
    let sx = s.x + s.width * 2.0 / 3.0;
    let tx = t.x + t.width / 3.0;
    let (from_y, to_y) = if sy > ty {
        (sy, ty + t.height)
    } else {
        (sy + s.height, ty)
    };
    Relation {
        source,
        target,
        from: (sx, from_y),
        to: (tx, to_y),
    }
}

/// `setupGraphViewbox` over the drawing's bounding box (as `tools/geometry/eventmodeling.mjs`
/// measures it: the rectangles, the label boxes, the relations, and each swimlane label as
/// its measured width over the 16 px above its baseline).
fn view_box(
    layout: &EventModelLayout,
    config: &EventModelingConfig,
    measurer: &dyn Measurer,
) -> [f64; 4] {
    let t = Texts { measurer };
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let mut add = |x: f64, y: f64, w: f64, h: f64| {
        b[0] = b[0].min(x);
        b[1] = b[1].min(y);
        b[2] = b[2].max(x + w);
        b[3] = b[3].max(y + h);
    };
    for s in &layout.swimlanes {
        add(0.0, s.y, layout.max_r + SWIMLANE_PADDING, s.height);
        add(30.0, s.y + 30.0 - 16.0, t.width(&s.label), 16.0);
    }
    for bx in &layout.boxes {
        let y = layout.box_y(bx);
        add(bx.x, y, bx.width, bx.height);
        add(
            bx.x + BOX_PADDING,
            y + 10.0,
            bx.width - 2.0 * BOX_PADDING,
            bx.height - 2.0 * BOX_PADDING,
        );
    }
    for r in &layout.relations {
        add(r.from.0, r.from.1, 0.0, 0.0);
        add(r.to.0, r.to.1, 0.0, 0.0);
    }
    let [x, y, w, h] = if b[0].is_finite() {
        [b[0], b[1], b[2] - b[0], b[3] - b[1]]
    } else {
        [0.0; 4]
    };
    let p = config.padding;
    [x - p, y - p, w + 2.0 * p, h + 2.0 * p]
}
