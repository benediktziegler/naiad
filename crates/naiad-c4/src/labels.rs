// Ported from @mermaid-js/diagram-c4 13.0.0-beta.5, `src/layout/labels.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// The label placement is based on Pele's `src/diagrams/c4/render.ts`
// (https://github.com/obsidianmd/pele), Copyright (c) 2026 kepano. MIT License.

//! Where each C4 relation's label goes: measured after routing, then placed along its line
//! where it covers least of what it should keep off.

use naiad_core::jsnum::hypot;
use naiad_core::text::Style;

use crate::label_text::{FieldText, Part, Text, field_text, fixed_text, join_texts};
use crate::layout::{Ctx, Measured};
use crate::model::{Bag, C4Model};
use crate::pairs::{Place, Stagger};
use crate::route::{Route, Work, line_of};
use crate::shapes::{Sides, hit_rect, js_max, js_min, m};

/// A relation's drawn label: C4Dynamic numbers its relations in model order, from 1.
pub fn relation_label_text(model: &C4Model, rel: &Bag, index: usize) -> Text {
    let label = field_text(rel, "label", rel.field("label")).unwrap_or(FieldText {
        text: String::new(),
        markdown: false,
    });
    if model.c4_type.as_deref() == Some("C4Dynamic") {
        join_texts(vec![
            Part::Fixed(format!("{}: ", index + 1)),
            Part::Field(label),
        ])
    } else {
        Text::One(label)
    }
}

/// A relation's `[techn]` line, when it has one.
pub fn relation_techn_text(rel: &Bag) -> Option<Text> {
    let techn = field_text(rel, "techn", rel.field("techn"))?;
    (!techn.text.is_empty()).then(|| {
        join_texts(vec![
            Part::Fixed("[".into()),
            Part::Field(techn),
            Part::Fixed("]".into()),
        ])
    })
}

/// What a label should not cover, as x0, y0, x1, y1 runs.
#[derive(Default)]
pub(crate) struct Taken {
    boxes: Vec<f64>,
}

impl Taken {
    pub(crate) fn add(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.boxes.extend_from_slice(&[x0, y0, x1, y1]);
    }

    /// A square of half side `r` about (x, y).
    pub(crate) fn around(&mut self, x: f64, y: f64, r: f64) {
        self.add(x - r, y - r, x + r, y + r);
    }

    /// A boundary frame's border (D746): its four sides, each a strip `half` either side of the
    /// dashed line, so that a label keeps off the border but may sit inside the frame or outside.
    pub(crate) fn border(&mut self, x: f64, y: f64, width: f64, height: f64, half: f64) {
        let (x1, y1) = (x + width, y + height);
        self.add(x - half, y - half, x1 + half, y + half);
        self.add(x - half, y1 - half, x1 + half, y1 + half);
        self.add(x - half, y + half, x + half, y1 - half);
        self.add(x1 - half, y + half, x1 + half, y1 - half);
    }

    /// The area of the box x0, y0, x1, y1 that is taken.
    pub(crate) fn covered(&self, work: &mut Work, b: Sides) -> f64 {
        let t = &self.boxes;
        work.charge(t.len() as f64 / 4.0);
        let mut area = 0.0;
        for c in t.as_chunks::<4>().0 {
            let w = js_min(b.x1, c[2]) - js_max(b.x0, c[0]);
            if w > 0.0 {
                let h = js_min(b.y1, c[3]) - js_max(b.y0, c[1]);
                if h > 0.0 {
                    area += w * h;
                }
            }
        }
        area
    }
}

/// Every relation's line, as x0, y0, x1, y1 runs, each with its relation.
#[derive(Default)]
pub(crate) struct Lines {
    runs: Vec<f64>,
    owners: Vec<usize>,
}

impl Lines {
    /// The polyline (x, y pairs) of relation `owner`.
    pub(crate) fn add(&mut self, owner: usize, line: &[f64]) {
        let mut i = 2;
        while i < line.len() {
            self.runs
                .extend_from_slice(&[line[i - 2], line[i - 1], line[i], line[i + 1]]);
            self.owners.push(owner);
            i += 2;
        }
    }

    /// How many stretches of relations other than `own` clip the box.
    fn through(&self, work: &mut Work, own: usize, b: Sides) -> usize {
        work.charge(self.owners.len() as f64);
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

/// What a label keeps off while it is placed.
pub(crate) struct Keep<'a> {
    pub(crate) taken: &'a mut Taken,
    pub(crate) blocked: &'a mut Taken,
    pub(crate) borders: &'a Taken,
    pub(crate) heads: &'a [f64],
    pub(crate) lines: &'a Lines,
    pub(crate) own: usize,
    pub(crate) work: &'a mut Work,
    pub(crate) tags: bool,
}

fn offset(v: Option<f64>) -> f64 {
    match v {
        Some(v) if v != 0.0 && !v.is_nan() => js_max(-m::MAX_OFFSET, js_min(m::MAX_OFFSET, v)),
        _ => 0.0,
    }
}

/// A placed label, for the labels after it: one to cover least of, and with tags one never to
/// cover, since a tag is opaque.
fn keep_off(keep: Option<&mut Keep<'_>>, b: Sides) {
    let Some(keep) = keep else { return };
    keep.taken.add(b.x0, b.y0, b.x1, b.y1);
    if keep.tags {
        keep.blocked.add(b.x0, b.y0, b.x1, b.y1);
    }
}

/// How much of a label box it must not cover: `blocked`, the frames' borders, its own heads.
fn forbidden(keep: &mut Keep<'_>, b: Sides) -> f64 {
    let (rest, border) = forbidden_parts(keep, b);
    rest + border
}

/// [`forbidden`] in two: what is not the frames' borders, and what is.
fn forbidden_parts(keep: &mut Keep<'_>, b: Sides) -> (f64, f64) {
    let border = keep.borders.covered(keep.work, b);
    let mut area = keep.blocked.covered(keep.work, b);
    let h = keep.heads;
    keep.work.charge(h.len() as f64 / 2.0);
    for c in h.as_chunks::<2>().0 {
        let w = js_min(b.x1, c[0] + m::ARROW) - js_max(b.x0, c[0] - m::ARROW);
        let t = js_min(b.y1, c[1] + m::ARROW) - js_max(b.y0, c[1] - m::ARROW);
        if w > 0.0 && t > 0.0 {
            area += w * t;
        }
    }
    (area, border)
}

/// A relation's label and `[techn]`, measured as they are drawn.
pub(crate) struct MeasuredLabel {
    pub(crate) label: Option<Measured>,
    pub(crate) techn: Option<Measured>,
    pub(crate) lw: f64,
    pub(crate) lh: f64,
}

/// A relation's label and `[techn]`, measured as they are drawn: wrapped at `room` (the room
/// its line leaves) when every text wraps; none when it has neither.
pub(crate) fn measure_label(
    ctx: &Ctx<'_>,
    model: &C4Model,
    rel: &Bag,
    index: usize,
    room: f64,
) -> Option<MeasuredLabel> {
    let wrap = if ctx.config.wrap_all {
        room
    } else {
        f64::INFINITY
    };
    let label = ctx.measure(
        Some(&relation_label_text(model, rel, index)),
        &ctx.fonts.message,
        wrap,
        Style::NONE,
    );
    let techn = ctx.measure(
        relation_techn_text(rel).as_ref(),
        &ctx.fonts.message,
        wrap,
        Style::ITALIC,
    );
    if label.is_none() && techn.is_none() {
        return None;
    }
    let width = |m: &Option<Measured>| m.as_ref().map_or(0.0, |m| m.text.width);
    let height = |m: &Option<Measured>| m.as_ref().map_or(0.0, |m| m.text.height);
    let lw = js_max(width(&label), width(&techn)) + ctx.label_room.0;
    let lh = height(&label) + height(&techn) + ctx.label_room.1;
    Some(MeasuredLabel {
        label,
        techn,
        lw,
        lh,
    })
}

/// A relation's label and `[techn]` as placed, in the grid's frame.
pub(crate) struct LabelPlace {
    pub(crate) label: Option<Measured>,
    pub(crate) techn: Option<Measured>,
    pub(crate) cx: f64,
    pub(crate) top: f64,
    pub(crate) lw: f64,
    pub(crate) lh: f64,
    pub(crate) crowded: bool,
}

/// A spot along a line: how far along, and how far off.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Spot {
    at: f64,
    dx: f64,
    dy: f64,
    crowded: bool,
}

/// A relation's label and `[techn]`, measured and placed along its line: on the line, or beside
/// it when another relation runs the opposite way, moved by the author's offsets; with `keep`,
/// slid to the spot that covers least of it (and added to it).
pub(crate) fn place_label(
    ctx: &Ctx<'_>,
    model: &C4Model,
    (rel, index): (&Bag, usize),
    r: &Route,
    mut keep: Option<Keep<'_>>,
    place: Option<&Place>,
) -> LabelPlace {
    let Some(measured) = measure_label(ctx, model, rel, index, r.room) else {
        return LabelPlace {
            label: None,
            techn: None,
            cx: r.x0,
            top: r.y0,
            lw: 0.0,
            lh: 0.0,
            crowded: false,
        };
    };
    let MeasuredLabel {
        label,
        techn,
        lw,
        lh,
    } = measured;
    let spot = spot_of(rel, r, (lw, lh), keep.as_mut(), place, ctx.tags);
    let cx = r.x0 + (r.x1 - r.x0) * spot.at + spot.dx;
    let top = r.y0 + (r.y1 - r.y0) * spot.at + spot.dy - lh / 2.0;
    keep_off(
        keep.as_mut(),
        Sides {
            x0: cx - lw / 2.0,
            y0: top,
            x1: cx + lw / 2.0,
            y1: top + lh,
        },
    );
    LabelPlace {
        label,
        techn,
        cx,
        top,
        lw,
        lh,
        crowded: spot.crowded,
    }
}

/// The input of a label's search.
struct Input<'r> {
    r: &'r Route,
    lw: f64,
    lh: f64,
    given: (f64, f64),
    online: (f64, f64),
}

/// Where a label goes: beside its line when another runs the opposite way, moved by the
/// author's offsets; with `keep`, a staggered tag at its end of the line when that is clear
/// (D679), else the spot that covers least. A tag on one of several lines between two shapes
/// that ends up off its line is crowded (D679): there was no room for it.
fn spot_of(
    rel: &Bag,
    r: &Route,
    (lw, lh): (f64, f64),
    keep: Option<&mut Keep<'_>>,
    place: Option<&Place>,
    tags: bool,
) -> Spot {
    let beside = r.nx.abs() * (lw / 2.0) + r.ny.abs() * (lh / 2.0) + m::BESIDE_GAP;
    let aside = if r.lean != 0.0 && !r.lean.is_nan() {
        js_max(0.0, js_min(r.lean, beside - m::LEAN_SLACK))
    } else {
        beside
    };
    let online = (r.nx * aside, r.ny * aside);
    let given = (
        online.0 + offset(rel.offset_x),
        online.1 + offset(rel.offset_y),
    );
    let Some(keep) = keep else {
        return Spot {
            at: m::SLIDE[0],
            dx: given.0,
            dy: given.1,
            crowded: false,
        };
    };
    let input = Input {
        r,
        lw,
        lh,
        given,
        online,
    };
    let spot = match staggered_spot(r, lw, lh, keep, stagger_end(rel, place)) {
        Some(s) => s,
        None => across_borders(&input, keep),
    };
    if crowded_at(rel, place, r, box_of(r, spot, lw, lh), tags) {
        Spot {
            crowded: true,
            ..spot
        }
    } else {
        spot
    }
}

/// The clearest spot, off the frames' borders (D746). A label does not float far off to clear
/// a border: when the spot off the borders is crowded, or lies farther from the line, by more
/// than half the label's smaller side, than the spot found with the borders left out, that spot
/// is taken instead, when it clears the rest, and is crowded, for it lies across a border.
fn across_borders(input: &Input<'_>, keep: &mut Keep<'_>) -> Spot {
    let (spot, across) = clearest(input, keep);
    let reach = js_min(input.lw, input.lh) / 2.0;
    let off = away_from_line(input, spot);
    // A clear spot this near its line is kept: no spot can lie nearer by more than `reach`.
    let Some(across) = across else { return spot };
    if !spot.crowded && off <= reach {
        return spot;
    }
    if across.crowded || same_spot(spot, across) {
        return spot;
    }
    let farther = off > away_from_line(input, across) + reach;
    if spot.crowded || farther {
        Spot {
            crowded: true,
            ..across
        }
    } else {
        spot
    }
}

fn same_spot(p: Spot, q: Spot) -> bool {
    p.at == q.at && p.dx == q.dx && p.dy == q.dy
}

/// How far the middle of the label at `spot` lies from its own line.
fn away_from_line(input: &Input<'_>, spot: Spot) -> f64 {
    let b = box_of(input.r, spot, input.lw, input.lh);
    distance_to_line(input.r, (b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0)
}

/// The end a staggered tag keeps to; none when not staggered or moved by the author's offsets.
fn stagger_end(rel: &Bag, place: Option<&Place>) -> Option<Stagger> {
    if moved_by_author(rel) {
        None
    } else {
        place.and_then(|p| p.stagger)
    }
}

/// Whether the author moved a relation's label with `UpdateRelStyle` offsets.
fn moved_by_author(rel: &Bag) -> bool {
    let truthy = |v: Option<f64>| v.is_some_and(|v| v != 0.0 && !v.is_nan());
    truthy(rel.offset_x) || truthy(rel.offset_y)
}

/// Whether a placed tag is crowded: off the line it belongs on, or left straddling its line by
/// the placement. A tag the author moved is where the author put it, never crowded.
fn crowded_at(rel: &Bag, place: Option<&Place>, r: &Route, b: Sides, tags: bool) -> bool {
    if !tags || moved_by_author(rel) {
        return false;
    }
    let off_its_line = place.is_some_and(|p| p.tagged) && !on_own_line(r, b);
    off_its_line || straddles(r, b)
}

/// Whether a tag straddles its own line (D679): the line runs through the tag but not through
/// its middle.
fn straddles(r: &Route, b: Sides) -> bool {
    on_own_line(r, b)
        && distance_to_line(r, (b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0) > m::ON_LINE_TOLERANCE
}

/// How far (x, y) lies from the nearest stretch of a relation's own line.
fn distance_to_line(r: &Route, x: f64, y: f64) -> f64 {
    let line = line_of(&r.points, r.controls.as_deref());
    let mut least = f64::INFINITY;
    let mut i = 2;
    while i + 1 < line.len() {
        least = js_min(
            least,
            to_segment(x, y, [line[i - 2], line[i - 1], line[i], line[i + 1]]),
        );
        i += 2;
    }
    least
}

/// How far (x, y) lies from the segment `[px, py, qx, qy]`.
fn to_segment(x: f64, y: f64, [px, py, qx, qy]: [f64; 4]) -> f64 {
    let (dx, dy) = (qx - px, qy - py);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        js_max(0.0, js_min(1.0, ((x - px) * dx + (y - py) * dy) / len2))
    } else {
        0.0
    };
    hypot(x - (px + t * dx), y - (py + t * dy))
}

/// How far a tag keeps from each end of its line, from the line's end (D679).
pub(crate) fn tag_end_clear() -> f64 {
    m::ARROW + m::TAG_CLEAR + m::TAG_SLACK
}

/// The step between two tagged lines side by side: a one-line tag's height and a `besideGap`
/// either side.
pub(crate) fn tag_step_of(ctx: &Ctx<'_>) -> f64 {
    match ctx.measure(
        Some(&fixed_text("X")),
        &ctx.fonts.message,
        f64::INFINITY,
        Style::NONE,
    ) {
        Some(line) => line.text.height + ctx.label_room.1 + 2.0 * m::BESIDE_GAP,
        None => 0.0,
    }
}

/// The step a relation's tag needs between its line and the next (D679): its height and a
/// `besideGap` either side, at least `base`.
pub(crate) fn step_for(base: f64, measured: Option<&MeasuredLabel>) -> f64 {
    js_max(base, measured.map_or(0.0, |m| m.lh) + 2.0 * m::BESIDE_GAP)
}

/// A staggered tag's spot (D679): on its line, `tag_end_clear` from the end it keeps to; none
/// for a tag not staggered, one too long for its line, or one whose spot is not clear.
fn staggered_spot(
    r: &Route,
    lw: f64,
    lh: f64,
    keep: &mut Keep<'_>,
    end: Option<Stagger>,
) -> Option<Spot> {
    let end = end?;
    let (dx, dy) = (r.x1 - r.x0, r.y1 - r.y0);
    let len = hypot(dx, dy);
    let t = (tag_end_clear() + (dx.abs() * lw + dy.abs() * lh) / len / 2.0) / len;
    if !matches!(
        t.partial_cmp(&0.5),
        Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)
    ) {
        return None;
    }
    let spot = Spot {
        at: if end == Stagger::Start { t } else { 1.0 - t },
        dx: 0.0,
        dy: 0.0,
        crowded: false,
    };
    is_clear(keep, box_of(r, spot, lw, lh)).then_some(spot)
}

/// The label box at a spot on `r`.
fn box_of(r: &Route, spot: Spot, lw: f64, lh: f64) -> Sides {
    let x = r.x0 + (r.x1 - r.x0) * spot.at + spot.dx;
    let y = r.y0 + (r.y1 - r.y0) * spot.at + spot.dy;
    Sides {
        x0: x - lw / 2.0,
        y0: y - lh / 2.0,
        x1: x + lw / 2.0,
        y1: y + lh / 2.0,
    }
}

/// Whether a label box covers nothing it should keep off, nor another relation's line.
fn is_clear(keep: &mut Keep<'_>, b: Sides) -> bool {
    forbidden(keep, b) == 0.0
        && keep.taken.covered(keep.work, b) == 0.0
        && keep.lines.through(keep.work, keep.own, b) == 0
}

/// Whether a relation's own line runs through its label box.
fn on_own_line(r: &Route, b: Sides) -> bool {
    let points = line_of(&r.points, r.controls.as_deref());
    let mut i = 2;
    while i + 1 < points.len() {
        let (px, py) = (points[i - 2], points[i - 1]);
        if hit_rect(&b, (px, py), (points[i] - px, points[i + 1] - py)) <= 1.0 {
            return true;
        }
        i += 2;
    }
    false
}

/// One measure the search judges the spots by (with the frames' borders or without), and the
/// best spot it has found by it so far.
struct Judge {
    borders: bool,
    best: (f64, f64, f64),
    least: f64,
    worst: f64,
    crossed: usize,
    clear: bool,
    open: bool,
}

impl Judge {
    fn new(borders: bool, start: (f64, f64, f64)) -> Self {
        Self {
            borders,
            best: start,
            least: f64::INFINITY,
            worst: f64::INFINITY,
            crossed: 0,
            clear: false,
            open: true,
        }
    }

    fn taking(&self) -> bool {
        self.open && !self.clear
    }

    /// Whether a spot covering `bad` of what it must not cover is no better than the best.
    fn worse(&self, bad: f64) -> bool {
        bad > self.worst || (bad == self.worst && bad > 0.0)
    }

    /// A spot tried: kept when it covers less than the best; the judge is done when it is clear.
    fn offer(&mut self, spot: (f64, f64, f64), bad: f64, lines: usize, cost: f64) {
        if bad < self.worst || cost < self.least {
            self.worst = bad;
            self.least = cost;
            self.crossed = lines;
            self.best = spot;
        }
        if bad == 0.0 && cost == 0.0 {
            self.clear = true;
        }
    }

    /// Whether step `k` out is still worth a try: in reach, and cheaper than the best so far.
    fn worth_stepping(&self, k: f64, split: f64, step: f64) -> bool {
        k < m::BESIDE_STEPS as f64 * split && (self.worst > 0.0 || k * step < self.least)
    }

    fn result(&self) -> Spot {
        Spot {
            at: self.best.0,
            dx: self.best.1,
            dy: self.best.2,
            crowded: self.worst > 0.0 || self.crossed > 0,
        }
    }
}

/// Beside the line: its normal, the first step's distance, a label's depth, and the author's
/// offsets beyond the line's own.
struct Frame {
    nx: f64,
    ny: f64,
    half: f64,
    depth: f64,
    ax: f64,
    ay: f64,
}

/// The search [`clearest`] runs, and the best spots its judges have found so far.
struct SpotSearch<'i, 'r> {
    input: &'i Input<'r>,
    /// With the borders, then without them.
    judges: Vec<Judge>,
    /// What another relation's line through the label costs.
    per_line: f64,
    ons: Vec<(f64, f64)>,
    frame: Frame,
    tags: bool,
}

/// Where along the line, and how far off it, a `lw` × `lh` label goes, with the frames'
/// borders kept off, and the spot found with them left out.
fn clearest(input: &Input<'_>, keep: &mut Keep<'_>) -> (Spot, Option<Spot>) {
    let mut search = SpotSearch::new(input, keep.tags);
    search.run(keep);
    (
        search.judges[0].result(),
        search.judges.get(1).map(Judge::result),
    )
}

impl<'i, 'r> SpotSearch<'i, 'r> {
    fn new(input: &'i Input<'r>, tags: bool) -> Self {
        let Input {
            r,
            lw,
            lh,
            given,
            online,
        } = *input;
        let start = (m::SLIDE[0], given.0, given.1);
        // The borders are always kept (an empty list when there are no frames).
        let judges = vec![Judge::new(true, start), Judge::new(false, start)];
        let mut ons = vec![given];
        if given != online {
            ons.push(online);
        }
        if tags && !ons.contains(&(0.0, 0.0)) {
            ons.push((0.0, 0.0));
        }
        let len = hypot(r.x1 - r.x0, r.y1 - r.y0);
        let (nx, ny) = if len > 0.0 {
            (-(r.y1 - r.y0) / len, (r.x1 - r.x0) / len)
        } else {
            (0.0, 1.0)
        };
        Self {
            input,
            judges,
            per_line: m::LINE_COVER * lw * lh,
            ons,
            frame: Frame {
                nx,
                ny,
                half: nx.abs() * (lw / 2.0) + ny.abs() * (lh / 2.0) + m::BESIDE_GAP,
                depth: nx.abs() * lw + ny.abs() * lh,
                ax: given.0 - online.0,
                ay: given.1 - online.1,
            },
            tags,
        }
    }

    /// The coarse pass, then, for each judge that found no clear spot and whose best one is
    /// crowded or whose label is a tag, the finer one.
    fn run(&mut self, keep: &mut Keep<'_>) {
        self.pass(&m::SLIDE, false, 1.0, keep);
        let tags = self.tags;
        for j in &mut self.judges {
            j.open = j.worst > 0.0 || j.crossed > 0 || tags;
        }
        if self.judges.iter().any(Judge::taking) {
            let split = if tags { m::TAG_SPLIT } else { m::FINE_SPLIT };
            self.pass(&m::FINE_SLIDE, true, split, keep);
        }
    }

    /// Whether every judge has its spot: a clear one, or none more to take in this pass.
    fn settled(&self) -> bool {
        !self.judges.iter().any(Judge::taking)
    }

    /// One pass: `slides` along the line, then `split` steps beside it per label depth. A tag
    /// tries the finer places on its line before any beside it.
    fn pass(&mut self, slides: &[f64], fine: bool, split: f64, keep: &mut Keep<'_>) {
        let finer = self.tags && !fine;
        if self.on_line(slides, keep) || (finer && self.on_line(&m::FINE_SLIDE, keep)) {
            return;
        }
        self.beside(slides, split, keep);
    }

    fn on_line(&mut self, slides: &[f64], keep: &mut Keep<'_>) -> bool {
        let ons = self.ons.clone();
        ons.iter()
            .any(|&(px, py)| self.try_at(slides, px, py, 0.0, keep))
    }

    /// Beside the line on either side, a step further out each time.
    fn beside(&mut self, slides: &[f64], split: f64, keep: &mut Keep<'_>) {
        let Frame {
            nx,
            ny,
            half,
            depth,
            ax,
            ay,
        } = self.frame;
        let step = (m::BESIDE_STEP_COST * self.per_line) / split;
        let mut k = 0.0;
        while self.step_out(k, split, step) {
            for side in [1.0, -1.0] {
                let d = side * (half + (k * depth) / split);
                if self.try_at(slides, ax + nx * d, ay + ny * d, k / split, keep) {
                    return;
                }
            }
            k += 1.0;
        }
    }

    /// Closes the judges for which step `k` out is not worth it; whether any still takes spots.
    fn step_out(&mut self, k: f64, split: f64, step: f64) -> bool {
        for j in &mut self.judges {
            if j.taking() && !j.worth_stepping(k, split, step) {
                j.open = false;
            }
        }
        !self.settled()
    }

    /// Each place of `slides` along the line, (px, py) off it; true once every judge is settled.
    fn try_at(&mut self, slides: &[f64], px: f64, py: f64, away: f64, keep: &mut Keep<'_>) -> bool {
        slides.iter().any(|&t| self.try_one(t, px, py, away, keep))
    }

    /// One spot, offered to every judge still taking spots; true once every judge is settled.
    fn try_one(&mut self, t: f64, px: f64, py: f64, away: f64, keep: &mut Keep<'_>) -> bool {
        let b = self.box_at(t, px, py);
        let (rest, border) = forbidden_parts(keep, b);
        let bads: Vec<f64> = self
            .judges
            .iter()
            .map(|j| {
                let bad = rest + if j.borders { border } else { 0.0 };
                if j.taking() && !j.worse(bad) {
                    bad
                } else {
                    -1.0
                }
            })
            .collect();
        if bads.iter().all(|&bad| bad < 0.0) {
            return false;
        }
        let (lines, cost) = if bads.contains(&0.0) {
            self.cost_of(b, away, keep)
        } else {
            (0, f64::INFINITY)
        };
        let spot = (t, px, py);
        for (i, &bad) in bads.iter().enumerate() {
            if bad > 0.0 {
                self.judges[i].offer(spot, bad, 0, f64::INFINITY);
            } else if bad == 0.0 {
                self.judges[i].offer(spot, 0.0, lines, cost);
            }
        }
        self.settled()
    }

    fn box_at(&self, t: f64, px: f64, py: f64) -> Sides {
        let Input { r, lw, lh, .. } = *self.input;
        let (x, y) = (r.x0 + (r.x1 - r.x0) * t + px, r.y0 + (r.y1 - r.y0) * t + py);
        Sides {
            x0: x - lw / 2.0,
            y0: y - lh / 2.0,
            x1: x + lw / 2.0,
            y1: y + lh / 2.0,
        }
    }

    /// A clear spot's cost: what it covers of `taken`, the lines through it, how far out it is.
    fn cost_of(&self, b: Sides, away: f64, keep: &mut Keep<'_>) -> (usize, f64) {
        let lines = keep.lines.through(keep.work, keep.own, b);
        let cover = keep.taken.covered(keep.work, b);
        (
            lines,
            cover + (lines as f64 + away * m::BESIDE_STEP_COST) * self.per_line,
        )
    }
}
