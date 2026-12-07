// Ported from @mermaid-js/diagram-cynefin 13.0.0-beta.5, `src/layout/layout.ts`,
// `src/layout/metrics.ts`, `src/layout/geometry.ts`, `src/layout/boundaries.ts`,
// `src/layout/random.ts`, `src/theme/lengths.ts` and `src/labels.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Lays out a cynefin diagram in px on v12's fixed canvas: four quadrants of half the size,
//! the confusion ellipse in the middle, the seeded fold and horizon, the cliff, the domain
//! labels, item badges, transitions and the title. Each number is computed with v12's
//! operations in v12's order, so the paths equal v12's after rounding.

use naiad_core::jsnum;
use naiad_core::text::{
    Font, Inline, LabelBox, LabelOptions, Measurer, Style, layout_label_with, read_label,
};
use naiad_core::theme::Theme;

use crate::config::CynefinOptions;
use crate::model::{CynefinModel, Domain, DomainName, Item};

/// A canvas extent times this must be finite: the largest numbers the layout computes are
/// sums of coordinates times Bézier coefficients (at most 8) and sums of two of those.
pub const HEADROOM: f64 = 16.0;
/// The ellipse's radii, of the width and the height.
const ELLIPSE_RADIUS: f64 = 0.15;
/// The confusion ellipse's outline.
const ELLIPSE_STROKE_WIDTH: f64 = 1.5;

/// A quadrant label sits 30 above its centre with descriptions, on it without.
const QUADRANT_LABEL_DY: f64 = -30.0;
/// `Confusion` sits 10 above the centre with descriptions.
const CONFUSION_LABEL_DY: f64 = -10.0;
/// The decision model and the practice, under the quadrant label.
const MODEL_DY: f64 = -10.0;
const PRACTICE_DY: f64 = 5.0;
/// `Disorder`, under `Confusion`.
const DISORDER_DY: f64 = 8.0;

/// A badge's height: a minimum that grows with the label's lines.
const BADGE_HEIGHT: f64 = 26.0;
/// Space each side of a badge's label.
const BADGE_PADDING_X: f64 = 10.0;
/// Space between two badges.
const BADGE_GAP: f64 = 4.0;
/// A badge's corner radius.
pub const BADGE_RADIUS: f64 = 4.0;
/// Confusion draws this many items, then a `+N more` badge.
pub const MAX_CONFUSION: usize = 3;
/// The badge outline.
const BADGE_STROKE_WIDTH: f64 = 1.0;

/// A transition's control point leaves the midpoint along the left normal by this share.
const BEND: f64 = 0.15;
/// A transition label's baseline is 6 above the control point.
const ARROW_LABEL_DY: f64 = -6.0;
/// v12's `<marker>`: viewBox `0 0 10 10`, `refX 9`, `refY 5`, `markerWidth 6` stroke widths.
const MARKER_BOX: f64 = 10.0;
const MARKER_REF_X: f64 = 9.0;
const MARKER_REF_Y: f64 = 5.0;
const MARKER_WIDTH: f64 = 6.0;

/// The title's last line is centred half the padding above the canvas.
const TITLE_PADDING_SHARE: f64 = -0.5;
/// The title is `domainFontSize + 2`.
const TITLE_SIZE_DELTA: f64 = 2.0;
/// Subtitles and transition labels are `itemFontSize - 1`.
const SMALLER_DELTA: f64 = -1.0;
/// CSS weights.
pub const BOLD: u16 = 700;
const NORMAL: u16 = 400;

/// The fold and the horizon: seven segments each.
const SEGMENTS: usize = 7;

/// v12's drawing order of the quadrants, and of every domain's items.
pub const QUADRANTS: [DomainName; 4] = [
    DomainName::Complex,
    DomainName::Complicated,
    DomainName::Chaotic,
    DomainName::Clear,
];
const DOMAINS: [DomainName; 5] = [
    DomainName::Complex,
    DomainName::Complicated,
    DomainName::Chaotic,
    DomainName::Clear,
    DomainName::Confusion,
];

// ---- random --------------------------------------------------------------------------------

/// JavaScript's `ToInt32`.
fn to_int32(v: f64) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    let m = v.trunc().rem_euclid(4_294_967_296.0);
    // `m` is in [0, 2^32): exact as an `i64`, then wrapped to 32 bits.
    m as i64 as u32 as i32
}

/// One mulberry32 step used as a hash: a value in [0, 1) for `seed`.
pub fn seeded_random(seed: f64) -> f64 {
    let mut t = to_int32(seed + f64::from(0x6d2b_79f5_u32));
    t = (t ^ ((t as u32 >> 15) as i32)).wrapping_mul(t | 1);
    t ^= t.wrapping_add((t ^ ((t as u32 >> 7) as i32)).wrapping_mul(t | 61));
    f64::from((t ^ ((t as u32 >> 14) as i32)) as u32) / 4_294_967_296.0
}

/// Java's `String.hashCode` over UTF-16 units (`h * 31 + c`, int32).
pub fn hash_string(s: &str) -> i32 {
    let mut hash: i32 = 0;
    for ch in s.encode_utf16() {
        hash = hash
            .wrapping_shl(5)
            .wrapping_sub(hash)
            .wrapping_add(i32::from(ch));
    }
    hash
}

/// The seed the boundaries are drawn with: a finite non-zero `seed` as it is, else the hash
/// of the render id.
pub fn resolve_seed(seed: f64, id: &str) -> f64 {
    if seed.is_finite() && seed != 0.0 {
        seed
    } else {
        f64::from(hash_string(id))
    }
}

// ---- geometry ------------------------------------------------------------------------------

/// A point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// x.
    pub x: f64,
    /// y.
    pub y: f64,
}

const fn pt(x: f64, y: f64) -> Point {
    Point { x, y }
}

/// A rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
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

impl Rect {
    fn grow(self, by: f64) -> Rect {
        Rect {
            x: self.x - by,
            y: self.y - by,
            width: self.width + 2.0 * by,
            height: self.height + 2.0 * by,
        }
    }
}

/// One cubic segment of a curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    /// The first control point.
    pub c1: Point,
    /// The second control point.
    pub c2: Point,
    /// Where it ends.
    pub to: Point,
}

/// A curve of cubic segments.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    /// Where it starts.
    pub from: Point,
    /// Its segments.
    pub segments: Vec<Segment>,
}

/// The union of rectangles.
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Bounds {
    fn new() -> Self {
        Self {
            x0: f64::INFINITY,
            y0: f64::INFINITY,
            x1: f64::NEG_INFINITY,
            y1: f64::NEG_INFINITY,
        }
    }

    fn add(&mut self, r: Rect) {
        self.x0 = jsnum::min(self.x0, r.x);
        self.y0 = jsnum::min(self.y0, r.y);
        self.x1 = jsnum::max(self.x1, r.x + r.width);
        self.y1 = jsnum::max(self.y1, r.y + r.height);
    }

    fn rect(&self) -> Rect {
        Rect {
            x: self.x0,
            y: self.y0,
            width: self.x1 - self.x0,
            height: self.y1 - self.y0,
        }
    }
}

/// The [min, max] of one coordinate of a cubic Bézier with these four values.
fn cubic_range(p0: f64, p1: f64, p2: f64, p3: f64) -> (f64, f64) {
    let mut lo = jsnum::min(p0, p3);
    let mut hi = jsnum::max(p0, p3);
    // B'(t) / 3 = a t² + b t + c, scaled to its largest coefficient so the squares cannot
    // overflow at a huge canvas.
    let a0 = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
    let b0 = 2.0 * (p0 - 2.0 * p1 + p2);
    let c0 = p1 - p0;
    let scale = jsnum::max(jsnum::max(a0.abs(), b0.abs()), c0.abs());
    let mut roots = Vec::new();
    if scale > 0.0 {
        let (a, b, c) = (a0 / scale, b0 / scale, c0 / scale);
        if a == 0.0 {
            roots.push(-c / b);
        } else {
            let disc = b * b - 4.0 * a * c;
            if disc >= 0.0 {
                let s = disc.sqrt();
                roots.push((-b + s) / (2.0 * a));
                roots.push((-b - s) / (2.0 * a));
            }
        }
    }
    for t in roots {
        if !(t > 0.0 && t < 1.0) {
            continue;
        }
        let u = 1.0 - t;
        let v = u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3;
        lo = jsnum::min(lo, v);
        hi = jsnum::max(hi, v);
    }
    (lo, hi)
}

/// The [min, max] of one coordinate of a quadratic Bézier.
fn quad_range(p0: f64, p1: f64, p2: f64) -> (f64, f64) {
    let mut lo = jsnum::min(p0, p2);
    let mut hi = jsnum::max(p0, p2);
    let d = p0 - 2.0 * p1 + p2;
    if d != 0.0 {
        let t = (p0 - p1) / d;
        if t > 0.0 && t < 1.0 {
            let u = 1.0 - t;
            let v = u * u * p0 + 2.0 * u * t * p1 + t * t * p2;
            lo = jsnum::min(lo, v);
            hi = jsnum::max(hi, v);
        }
    }
    (lo, hi)
}

fn rect_of((x0, x1): (f64, f64), (y0, y1): (f64, f64)) -> Rect {
    Rect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    }
}

fn point_rect(p: Point) -> Rect {
    Rect {
        x: p.x,
        y: p.y,
        width: 0.0,
        height: 0.0,
    }
}

/// The box of a cubic curve.
fn cubic_box(curve: &Curve) -> Rect {
    let mut b = Bounds::new();
    let mut p = curve.from;
    for s in &curve.segments {
        b.add(rect_of(
            cubic_range(p.x, s.c1.x, s.c2.x, s.to.x),
            cubic_range(p.y, s.c1.y, s.c2.y, s.to.y),
        ));
        p = s.to;
    }
    if curve.segments.is_empty() {
        b.add(point_rect(p));
    }
    b.rect()
}

/// The box of a quadratic curve.
fn quad_box(start: Point, control: Point, end: Point) -> Rect {
    rect_of(
        quad_range(start.x, control.x, end.x),
        quad_range(start.y, control.y, end.y),
    )
}

// ---- boundaries ----------------------------------------------------------------------------

/// Alternating control directions: up (or right) on even segments.
fn direction(i: usize) -> f64 {
    if i.is_multiple_of(2) { 1.0 } else { -1.0 }
}

/// The fold: the vertical boundary at `width / 2`, top to bottom, in 7 cubic segments.
pub fn fold_curve(width: f64, height: f64, seed: f64, amplitude: f64) -> Curve {
    let cx = width / 2.0;
    let step = height / SEGMENTS as f64;
    let points: Vec<Point> = (0..=SEGMENTS)
        .map(|i| {
            let i = i as f64;
            let jitter = seeded_random(seed + i * 17.0) * amplitude * 2.0 - amplitude;
            pt(cx + jitter, i * step)
        })
        .collect();
    let segments = (0..SEGMENTS)
        .map(|i| {
            let (p0, p1) = (points[i], points[i + 1]);
            let mid_y = (p0.y + p1.y) / 2.0;
            let offset =
                amplitude * 1.5 * direction(i) * seeded_random(seed + i as f64 * 31.0 + 7.0);
            Segment {
                c1: pt(p0.x + offset, mid_y),
                c2: pt(p1.x - offset, mid_y),
                to: p1,
            }
        })
        .collect();
    Curve {
        from: points[0],
        segments,
    }
}

/// The horizon: the horizontal boundary at `height / 2`, left to right, seeded `seed + 100`.
pub fn horizon_curve(width: f64, height: f64, seed: f64, amplitude: f64) -> Curve {
    let s = seed + 100.0;
    let cy = height / 2.0;
    let step = width / SEGMENTS as f64;
    let points: Vec<Point> = (0..=SEGMENTS)
        .map(|i| {
            let i = i as f64;
            let jitter = seeded_random(s + i * 23.0) * amplitude * 2.0 - amplitude;
            pt(i * step, cy + jitter)
        })
        .collect();
    let segments = (0..SEGMENTS)
        .map(|i| {
            let (p0, p1) = (points[i], points[i + 1]);
            let mid_x = (p0.x + p1.x) / 2.0;
            let offset = amplitude * 1.5 * direction(i) * seeded_random(s + i as f64 * 37.0 + 11.0);
            Segment {
                c1: pt(mid_x, p0.y + offset),
                c2: pt(mid_x, p1.y - offset),
                to: p1,
            }
        })
        .collect();
    Curve {
        from: points[0],
        segments,
    }
}

/// The cliff: not seeded. An S from the centre to the bottom edge with amplitude
/// `0.03·width`, in two cubic segments.
pub fn cliff_curve(width: f64, height: f64) -> Curve {
    let cx = width / 2.0;
    let top = height * 0.5;
    let amplitude = width * 0.03;
    let at = |fx: f64, fy: f64| pt(cx + amplitude * fx, top + (height - top) * fy);
    Curve {
        from: pt(cx, top),
        segments: vec![
            Segment {
                c1: at(1.0, 0.2),
                c2: at(-1.5, 0.55),
                to: at(0.5, 0.75),
            },
            Segment {
                c1: at(-1.0, 0.85),
                c2: at(0.3, 0.95),
                to: at(0.0, 1.0),
            },
        ],
    }
}

// ---- layout --------------------------------------------------------------------------------

/// A font and whether it is italic.
#[derive(Debug, Clone, PartialEq)]
pub struct TextFont {
    /// The font measured.
    pub font: Font,
    /// Italic (subtitles).
    pub italic: bool,
}

/// The fonts of the diagram's texts.
#[derive(Debug, Clone, PartialEq)]
pub struct Fonts {
    /// Domain names, bold.
    pub label: TextFont,
    /// Decision models and practices, italic.
    pub subtitle: TextFont,
    /// Item badges.
    pub item: TextFont,
    /// Transition labels.
    pub transition: TextFont,
    /// The title, bold.
    pub title: TextFont,
}

/// A label placed by its box.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The box.
    pub rect: Rect,
    /// The laid-out text.
    pub text: LabelBox,
}

impl Placed {
    /// The box's centre, where the label is written.
    pub fn centre(&self) -> (f64, f64) {
        (
            self.rect.x + self.rect.width / 2.0,
            self.rect.y + self.rect.height / 2.0,
        )
    }
}

/// A domain label or subtitle.
#[derive(Debug, Clone, PartialEq)]
pub struct Fixed {
    /// Its domain.
    pub domain: DomainName,
    /// The placed text.
    pub placed: Placed,
}

/// A quadrant of the canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct Quadrant {
    /// Its domain.
    pub name: DomainName,
    /// Its rectangle.
    pub rect: Rect,
    /// Its centre.
    pub center: Point,
    /// The AST id of its domain's block, when declared.
    pub ast: Option<String>,
}

/// The confusion ellipse.
#[derive(Debug, Clone, PartialEq)]
pub struct Ellipse {
    /// Its centre.
    pub center: Point,
    /// Its radii.
    pub rx: f64,
    /// Its radii.
    pub ry: f64,
    /// Its outline.
    pub stroke_width: f64,
    /// The AST id of confusion's block, when declared.
    pub ast: Option<String>,
}

/// An item badge, or confusion's `+N more`.
#[derive(Debug, Clone, PartialEq)]
pub struct Badge {
    /// Its domain.
    pub domain: DomainName,
    /// Its box.
    pub rect: Rect,
    /// Its label, centred in it.
    pub label: Placed,
    /// The item's AST id and label (none for `+N more`).
    pub item: Option<(String, String)>,
}

/// A transition: a quadratic curve centre to centre, its arrowhead and label.
#[derive(Debug, Clone, PartialEq)]
pub struct Arrow {
    /// Where it starts.
    pub from: DomainName,
    /// Where it ends.
    pub to: DomainName,
    /// Its AST id.
    pub ast: String,
    /// The curve's start, control point and end.
    pub start: Point,
    /// The control point.
    pub control: Point,
    /// The end.
    pub end: Point,
    /// The arrowhead's three points.
    pub head: [Point; 3],
    /// Its label.
    pub label: Option<Placed>,
}

/// The stroke widths.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strokes {
    /// The fold and the horizon.
    pub boundary: f64,
    /// The cliff.
    pub cliff: f64,
    /// Transitions.
    pub arrow: f64,
    /// Item badges.
    pub item: f64,
}

/// A laid-out cynefin diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct CynefinLayout {
    /// The canvas width.
    pub width: f64,
    /// The canvas height.
    pub height: f64,
    /// The padding, by which the drawing is translated.
    pub padding: f64,
    /// Whether the descriptions are drawn.
    pub show_domain_descriptions: bool,
    /// The seed the boundaries were drawn with.
    pub seed: f64,
    /// The four quadrants, in drawing order.
    pub quadrants: Vec<Quadrant>,
    /// The confusion ellipse.
    pub confusion: Ellipse,
    /// The fold.
    pub fold: Curve,
    /// The horizon.
    pub horizon: Curve,
    /// The cliff.
    pub cliff: Curve,
    /// The stroke widths.
    pub strokes: Strokes,
    /// Domain names.
    pub labels: Vec<Fixed>,
    /// Decision models and practices.
    pub subtitles: Vec<Fixed>,
    /// Item badges.
    pub items: Vec<Badge>,
    /// Confusion's `+N more`.
    pub overflow: Option<Badge>,
    /// Transitions.
    pub transitions: Vec<Arrow>,
    /// The title.
    pub title: Option<Placed>,
    /// The fonts.
    pub fonts: Fonts,
    /// Everything drawn, strokes included, in content space.
    pub bounds: Rect,
    /// The `viewBox`: the bounds moved by the padding.
    pub view_box: Rect,
}

impl CynefinLayout {
    /// The first number the SVG would write that is not finite (upstream throws on it).
    pub fn first_non_finite(&self) -> Option<f64> {
        let b = self.view_box;
        let f = &self.fonts;
        [
            b.x,
            b.y,
            b.width,
            b.height,
            self.strokes.boundary,
            self.strokes.cliff,
            self.strokes.arrow,
            f.label.font.size,
            f.subtitle.font.size,
            f.item.font.size,
            f.transition.font.size,
            f.title.font.size,
        ]
        .into_iter()
        .find(|v| !v.is_finite())
    }
}

/// The items a domain draws a badge for: all of them, but only confusion's first three; a
/// `+N more` badge stands for the rest.
pub fn drawn_items(name: DomainName, items: &[Item]) -> &[Item] {
    if name == DomainName::Confusion {
        &items[..items.len().min(MAX_CONFUSION)]
    } else {
        items
    }
}

/// How much taller than one line a label is: 0 for one line, or none.
fn extra_lines(text: &LabelBox) -> f64 {
    jsnum::max(0.0, text.height - text.line_height)
}

/// A label centred on (`cx`, `cy`).
fn centered(text: LabelBox, cx: f64, cy: f64) -> Placed {
    Placed {
        rect: Rect {
            x: cx - text.width / 2.0,
            y: cy - text.height / 2.0,
            width: text.width,
            height: text.height,
        },
        text,
    }
}

struct Env<'a> {
    o: &'a CynefinOptions,
    fonts: Fonts,
    measurer: &'a dyn Measurer,
    inline: &'a Inline,
    /// The resolved `markdownAlwaysOn`, for the label rule.
    markdown_always_on: bool,
}

impl Env<'_> {
    fn options(&self, f: &TextFont, markdown: bool, inline: bool) -> LabelOptions<'_> {
        LabelOptions {
            inline: inline.then_some(self.inline),
            markdown,
            style: if f.italic { Style::ITALIC } else { Style::NONE },
            keep_words: false,
            ..Default::default()
        }
    }

    fn plain(&self, text: &str, f: &TextFont) -> LabelBox {
        layout_label_with(
            text,
            &f.font,
            f64::INFINITY,
            self.measurer,
            self.options(f, false, false),
        )
    }

    /// Read by core's label handler (#1368, #1394), which also warns about markdown drawn as
    /// written: `text` as the model holds it, `markdown` when the parser marked it as a
    /// markdown string (its backticks are still on it).
    fn rich(&self, text: &str, f: &TextFont, markdown: bool) -> LabelBox {
        let written = if markdown {
            let mut chars = text.chars();
            chars.next();
            chars.next_back();
            chars.as_str()
        } else {
            text
        };
        let source = read_label(written, markdown, self.markdown_always_on, self.inline);
        layout_label_with(
            &source.text,
            &f.font,
            f64::INFINITY,
            self.measurer,
            LabelOptions {
                markup: source.markup,
                ..self.options(f, false, true)
            },
        )
    }
}

/// Lays out a cynefin diagram in px.
pub fn layout_cynefin(
    model: &CynefinModel,
    o: &CynefinOptions,
    theme: &Theme,
    id: &str,
    measurer: &dyn Measurer,
) -> CynefinLayout {
    let family = theme.value("fontFamily");
    let domain_size = theme.number("cynefinDomainFontSize");
    let item_size = theme.number("cynefinItemFontSize");
    let strokes = Strokes {
        boundary: theme.number("cynefinBoundaryWidth"),
        cliff: theme.number("cynefinCliffWidth"),
        arrow: theme.number("cynefinArrowWidth"),
        item: BADGE_STROKE_WIDTH,
    };
    let font = |size: f64, weight: u16, italic: bool| TextFont {
        font: Font {
            family: family.clone(),
            size,
            weight,
        },
        italic,
    };
    let smaller = item_size + SMALLER_DELTA;
    let env = Env {
        o,
        fonts: Fonts {
            label: font(domain_size, BOLD, false),
            subtitle: font(smaller, NORMAL, true),
            item: font(item_size, NORMAL, false),
            transition: font(smaller, NORMAL, false),
            title: font(domain_size + TITLE_SIZE_DELTA, BOLD, false),
        },
        measurer,
        inline: theme.inline(),
        markdown_always_on: theme.markdown_always_on(),
    };
    let declared = |name: DomainName| model.domains.iter().find(|d| d.name == name);
    let ast_of = |name: DomainName| declared(name).map(|d| d.ast.clone());
    let (hw, hh) = (o.width / 2.0, o.height / 2.0);
    // Every drawn item's label, laid out first (upstream's `itemLabels`).
    let lists: Vec<(DomainName, Vec<LabelBox>)> = DOMAINS
        .iter()
        .filter_map(|&name| {
            let items = declared(name).map_or(&[][..], |d| &d.items[..]);
            (!items.is_empty()).then(|| {
                let labels = drawn_items(name, items)
                    .iter()
                    .map(|item| env.rich(&item.label, &env.fonts.item, item.markdown))
                    .collect();
                (name, labels)
            })
        })
        .collect();
    let list = |name: DomainName| lists.iter().find(|(n, _)| *n == name).map(|(_, l)| l);
    // Each row is half the canvas, or taller when a quadrant's list runs past it (D617).
    let row = |names: [DomainName; 2]| {
        let mut height = hh;
        for name in names {
            let Some(labels) = list(name) else {
                continue;
            };
            let mut end = hh / 2.0 + first_badge_top(name, o.show_domain_descriptions);
            for text in labels {
                end += BADGE_HEIGHT + extra_lines(text) + BADGE_GAP;
            }
            if end > height {
                height = end;
            }
        }
        height
    };
    let top = row([DomainName::Complex, DomainName::Complicated]);
    let bottom = row([DomainName::Chaotic, DomainName::Clear]);
    let quadrants: Vec<Quadrant> = QUADRANTS
        .iter()
        .map(|&name| {
            let (x, y, height) = match name {
                DomainName::Complex => (0.0, 0.0, top),
                DomainName::Complicated => (hw, 0.0, top),
                DomainName::Chaotic => (0.0, top, bottom),
                _ => (hw, top, bottom),
            };
            Quadrant {
                name,
                rect: Rect {
                    x,
                    y,
                    width: hw,
                    height,
                },
                center: pt(x + hw / 2.0, y + hh / 2.0),
                ast: ast_of(name),
            }
        })
        .collect();
    let confusion = Ellipse {
        center: pt(o.width / 2.0, top),
        rx: o.width * ELLIPSE_RADIUS,
        ry: o.height * ELLIPSE_RADIUS,
        stroke_width: ELLIPSE_STROKE_WIDTH,
        ast: ast_of(DomainName::Confusion),
    };
    let center = |name: DomainName| match name {
        DomainName::Confusion => confusion.center,
        _ => quadrants
            .iter()
            .find(|q| q.name == name)
            .map_or(confusion.center, |q| q.center),
    };
    let seed = resolve_seed(o.seed, id);
    let (labels, subtitles) = fixed_texts(&env, &quadrants, &confusion);
    let (items, overflow) = badges(&env, &declared, &center, &list);
    let transitions = model
        .transitions
        .iter()
        .filter(|t| t.from != t.to)
        .map(|t| {
            let start = center(t.from);
            let end = center(t.to);
            let (dx, dy) = (end.x - start.x, end.y - start.y);
            // v12's `sqrt(dx² + dy²)`, without the overflow of the squares at a huge canvas.
            let len = jsnum::hypot(dx, dy);
            let bend = len * BEND;
            let nx = if len == 0.0 { 0.0 } else { -dy / len };
            let ny = if len == 0.0 { 0.0 } else { dx / len };
            let control = pt(
                (start.x + end.x) / 2.0 + nx * bend,
                (start.y + end.y) / 2.0 + ny * bend,
            );
            let head = arrowhead(control, end, strokes.arrow);
            let label = t.label.as_deref().filter(|l| !l.is_empty()).map(|l| {
                let text = env.rich(l, &env.fonts.transition, t.markdown);
                // The last line's baseline 6 above the control point; more lines grow up.
                let y = control.y + ARROW_LABEL_DY - text.baseline - extra_lines(&text);
                Placed {
                    rect: Rect {
                        x: control.x - text.width / 2.0,
                        y,
                        width: text.width,
                        height: text.height,
                    },
                    text,
                }
            });
            Arrow {
                from: t.from,
                to: t.to,
                ast: t.ast.clone(),
                start,
                control,
                end,
                head,
                label,
            }
        })
        .collect();
    let title = model.title.as_deref().filter(|t| !t.is_empty()).map(|t| {
        let text = env.rich(t, &env.fonts.title, false);
        let last_line = o.padding * TITLE_PADDING_SHARE;
        let y = last_line + text.line_height / 2.0 - text.height;
        let x = o.width / 2.0 - text.width / 2.0;
        Placed {
            rect: Rect {
                x,
                y,
                width: text.width,
                height: text.height,
            },
            text,
        }
    });
    // The horizon follows the upper row's bottom edge and the cliff spans the lower row.
    let mut horizon = horizon_curve(o.width, o.height, seed, o.boundary_amplitude);
    let mut cliff = cliff_curve(o.width, o.height);
    if top != hh || bottom != hh {
        horizon = map_y(&horizon, |y| y - hh + top);
        cliff = map_y(&cliff, |y| top + (y - hh) * (bottom / hh));
    }
    let mut l = CynefinLayout {
        width: o.width,
        height: top + bottom,
        padding: o.padding,
        show_domain_descriptions: o.show_domain_descriptions,
        seed,
        quadrants,
        fold: fold_curve(o.width, top + bottom, seed, o.boundary_amplitude),
        horizon,
        cliff,
        confusion,
        strokes,
        labels,
        subtitles,
        items,
        overflow,
        transitions,
        title,
        fonts: env.fonts,
        bounds: Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
        view_box: Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
    };
    let bounds = bounds_of(&l);
    l.bounds = bounds;
    l.view_box = Rect {
        x: bounds.x + o.padding,
        y: bounds.y + o.padding,
        ..bounds
    };
    l
}

/// Domain names and subtitles, centred on their anchors.
fn fixed_texts(env: &Env<'_>, quadrants: &[Quadrant], e: &Ellipse) -> (Vec<Fixed>, Vec<Fixed>) {
    let desc = env.o.show_domain_descriptions;
    let fixed = |domain: DomainName, text: LabelBox, x: f64, y: f64| Fixed {
        domain,
        placed: centered(text, x, y),
    };
    let name = |d: DomainName| env.plain(d.title(), &env.fonts.label);
    let sub = |text: &str| env.plain(text, &env.fonts.subtitle);
    let Point { x: ex, y: ey } = e.center;
    let mut labels: Vec<Fixed> = quadrants
        .iter()
        .map(|q| {
            let dy = if desc { QUADRANT_LABEL_DY } else { 0.0 };
            fixed(q.name, name(q.name), q.center.x, q.center.y + dy)
        })
        .collect();
    let dy = if desc { CONFUSION_LABEL_DY } else { 0.0 };
    labels.push(fixed(
        DomainName::Confusion,
        name(DomainName::Confusion),
        ex,
        ey + dy,
    ));
    if !desc {
        return (labels, Vec::new());
    }
    let mut subtitles: Vec<Fixed> = quadrants
        .iter()
        .flat_map(|q| {
            let (model, practice) = q.name.meta();
            let Point { x, y } = q.center;
            [
                fixed(q.name, sub(model), x, y + MODEL_DY),
                fixed(q.name, sub(practice), x, y + PRACTICE_DY),
            ]
        })
        .collect();
    subtitles.push(fixed(
        DomainName::Confusion,
        sub(DomainName::Confusion.meta().1),
        ex,
        ey + DISORDER_DY,
    ));
    (labels, subtitles)
}

/// `curve` with `f` applied to every y.
fn map_y(curve: &Curve, f: impl Fn(f64) -> f64) -> Curve {
    let at = |p: Point| pt(p.x, f(p.y));
    Curve {
        from: at(curve.from),
        segments: curve
            .segments
            .iter()
            .map(|s| Segment {
                c1: at(s.c1),
                c2: at(s.c2),
                to: at(s.to),
            })
            .collect(),
    }
}

/// Where a domain's first badge starts, under its centre.
fn first_badge_top(name: DomainName, desc: bool) -> f64 {
    match (name == DomainName::Confusion, desc) {
        (true, true) => 22.0,
        (true, false) => 14.0,
        (false, true) => 25.0,
        (false, false) => 15.0,
    }
}

/// Item badges: centred on the domain, stepping down; confusion shows three.
fn badges<'m, 'l>(
    env: &Env<'_>,
    declared: &dyn Fn(DomainName) -> Option<&'m Domain>,
    center: &dyn Fn(DomainName) -> Point,
    lists: &dyn Fn(DomainName) -> Option<&'l Vec<LabelBox>>,
) -> (Vec<Badge>, Option<Badge>) {
    let desc = env.o.show_domain_descriptions;
    let mut items = Vec::new();
    let mut overflow = None;
    for name in DOMAINS {
        let (Some(domain), Some(labels)) = (declared(name), lists(name)) else {
            continue;
        };
        let c = center(name);
        let shown = drawn_items(name, &domain.items);
        let mut top = c.y + first_badge_top(name, desc);
        let mut badge = |text: LabelBox, item: Option<(String, String)>| {
            let width = text.width + BADGE_PADDING_X * 2.0;
            // 26 px is a minimum that grows with the label's extra lines.
            let height = BADGE_HEIGHT + extra_lines(&text);
            let rect = Rect {
                x: c.x - width / 2.0,
                y: top,
                width,
                height,
            };
            top += height + BADGE_GAP;
            Badge {
                domain: name,
                rect,
                label: centered(text, c.x, rect.y + height / 2.0),
                item,
            }
        };
        for (item, text) in shown.iter().zip(labels) {
            items.push(badge(
                text.clone(),
                Some((item.ast.clone(), item.label.clone())),
            ));
        }
        let count = domain.items.len() - shown.len();
        if count > 0 {
            let text = env.plain(&format!("+{count} more"), &env.fonts.item);
            overflow = Some(badge(text, None));
        }
    }
    (items, overflow)
}

/// v12's marker as a triangle: the `M 0 0 L 10 5 L 0 10 z` head in a 10 × 10 box,
/// `markerWidth 6` stroke widths wide, its `refX 9, refY 5` point on the curve's end, oriented
/// along the end tangent. The line is not shortened.
fn arrowhead(control: Point, end: Point, stroke_width: f64) -> [Point; 3] {
    let (dx, dy) = (end.x - control.x, end.y - control.y);
    let len = jsnum::hypot(dx, dy);
    let ux = if len == 0.0 { 1.0 } else { dx / len };
    let uy = if len == 0.0 { 0.0 } else { dy / len };
    let unit = (MARKER_WIDTH * stroke_width) / MARKER_BOX;
    let at = |mx: f64, my: f64| {
        let along = (mx - MARKER_REF_X) * unit;
        let across = (my - MARKER_REF_Y) * unit;
        pt(
            end.x + along * ux - across * uy,
            end.y + along * uy + across * ux,
        )
    };
    [
        at(0.0, 0.0),
        at(MARKER_BOX, MARKER_REF_Y),
        at(0.0, MARKER_BOX),
    ]
}

/// v12's viewBox in content space, grown over everything drawn, strokes included.
fn bounds_of(l: &CynefinLayout) -> Rect {
    let p = l.padding;
    let e = &l.confusion;
    let mut b = Bounds::new();
    b.add(Rect {
        x: -p,
        y: -p,
        width: l.width + 2.0 * p,
        height: l.height + 2.0 * p,
    });
    for q in &l.quadrants {
        b.add(q.rect);
    }
    let ellipse = Rect {
        x: e.center.x - e.rx,
        y: e.center.y - e.ry,
        width: 2.0 * e.rx,
        height: 2.0 * e.ry,
    };
    b.add(ellipse.grow(e.stroke_width / 2.0));
    b.add(cubic_box(&l.fold).grow(l.strokes.boundary / 2.0));
    b.add(cubic_box(&l.horizon).grow(l.strokes.boundary / 2.0));
    b.add(cubic_box(&l.cliff).grow(l.strokes.cliff / 2.0));
    for t in l.labels.iter().chain(&l.subtitles) {
        b.add(t.placed.rect);
    }
    for badge in l.items.iter().chain(&l.overflow) {
        b.add(badge.rect.grow(l.strokes.item / 2.0));
        b.add(badge.label.rect);
    }
    for t in &l.transitions {
        b.add(quad_box(t.start, t.control, t.end).grow(l.strokes.arrow / 2.0));
        let mut head = Bounds::new();
        for p in t.head {
            head.add(point_rect(p));
        }
        b.add(head.rect());
        if let Some(label) = &t.label {
            b.add(label.rect);
        }
    }
    if let Some(title) = &l.title {
        b.add(title.rect);
    }
    b.rect()
}
