// Ported from @mermaid-js/shared 13.0.0-beta.5, `src/svg/graph.ts` and `src/layout/graph.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Drawing glue the graph diagrams share: the edge label as a tag, the text style a label is
//! measured with, and the spacing and padding of the layout graph.

use crate::layout::units::{UnitProfile, from_px};
use crate::layout::{Dir, LayoutSpacing, Padding};
use crate::svg::{Attrs, CheckedStyle, SvgWriter, Value};
use crate::text::{Font, LabelBox, Style, font_size_px};

/// An edge label's corner radius (D626).
const TAG_RADIUS: f64 = 6.0;

/// Whether a measured label shows nothing: no inline box and only whitespace.
pub fn blank(label: &LabelBox) -> bool {
    label
        .lines
        .iter()
        .all(|line| line.iter().all(|r| !r.is_box() && r.text.trim().is_empty()))
}

/// How far the text's ink centre sits below its line boxes' centre, as a share of the ascent
/// (#1319): measured in Chromium, 0.088 of the ascent for trebuchet ms, 0.103 for arial.
const INK_DROP: f64 = 0.1;

/// How far above the box's centre the label's line boxes go so that its ink is centred (#1319,
/// D716): `INK_DROP` of the ascent, the same for every line. A label with an inline box keeps
/// its line boxes centred.
fn ink_lift(label: &LabelBox) -> f64 {
    if label
        .lines
        .iter()
        .any(|line| line.iter().any(|r| r.is_box()))
    {
        0.0
    } else {
        label.baseline * INK_DROP
    }
}

/// The paint of an edge label's tag.
#[derive(Debug, Clone)]
pub struct TagPaint<'a> {
    /// The tag's fill.
    pub fill: Option<Value>,
    /// Its 1 px border.
    pub stroke: Option<Value>,
    /// The text's attributes.
    pub text: &'a Attrs,
    /// The tag's size over the label's (the unit profile's `labelPatch`).
    pub patch: (f64, f64),
}

/// An edge label as a tag centred on `at` (D626): a `g.edgeLabel` (`data-id`) holding a box with
/// rounded corners, the label's size plus `paint.patch`, filled with `paint.fill` and bordered
/// 1 px solid in `paint.stroke`, then the text with its ink centred in the box (`ink_lift`). The
/// box is an outline of role `label` (D630). A blank label draws nothing.
pub fn edge_label(
    w: &mut SvgWriter,
    label: &LabelBox,
    at: (f64, f64),
    id: &str,
    paint: &TagPaint<'_>,
) {
    if blank(label) {
        return;
    }
    let width = label.width + paint.patch.0;
    let height = label.height + paint.patch.1;
    w.open(
        "g",
        &Attrs::new()
            .with("class", Value::from("edgeLabel"))
            .with("data-id", Value::Str(id.to_owned())),
    );
    w.outline(
        "label",
        "rect",
        &Attrs::new()
            .with("x", Value::Num(at.0 - width / 2.0))
            .with("y", Value::Num(at.1 - height / 2.0))
            .with("width", Value::Num(width))
            .with("height", Value::Num(height))
            .with("rx", Value::Num(TAG_RADIUS))
            .with("fill", paint.fill.clone())
            .with("stroke", paint.stroke.clone())
            .with("stroke-width", Value::Num(1.0)),
    );
    w.label(label, at.0, at.1 - ink_lift(label), paint.text);
    w.close();
}

/// The bold and italic `Style` bits a checked style's text declarations ask for.
pub fn emphasis_bits(style: &CheckedStyle) -> Style {
    let t = &style.text;
    let weight = t.str("font-weight");
    let bold = matches!(weight, Some("bold" | "bolder"))
        || weight.is_some_and(|w| crate::jsnum::parse_number(w) >= 600.0);
    let mut bits = 0u8;
    if bold {
        bits |= Style::BOLD.0;
    }
    if t.str("font-style") == Some("italic") {
        bits |= Style::ITALIC.0;
    }
    Style(bits)
}

/// The font and `Style` bits a label is measured with under a checked style: its `font-size`
/// (above 0 and below 1000 px) over `font`'s, and its bold and italic bits.
pub fn text_style(style: &CheckedStyle, font: &Font) -> (Font, Style) {
    let size = style
        .text
        .str("font-size")
        .and_then(|s| font_size_px(s, font.size));
    let f = match size {
        Some(s) if s > 0.0 && s < 1000.0 => Font {
            size: s,
            ..font.clone()
        },
        _ => font.clone(),
    };
    (f, emphasis_bits(style))
}

/// Whether a direction runs sideways (`LR` or `RL`).
pub fn sideways(d: Dir) -> bool {
    matches!(d, Dir::LR | Dir::RL)
}

/// The graph's spacing, and the spacing of a sideways drawing turned down for `availableWidth`
/// (#47) where that differs. `px` reads a configured `nodeSpacing` or `rankSpacing` in px. The
/// rank spacing is at least `min_rank` (D601).
pub fn graph_spacing(
    units: &UnitProfile,
    direction: Dir,
    node_px: Option<f64>,
    rank_px: Option<f64>,
    min_rank: f64,
) -> (LayoutSpacing, Option<LayoutSpacing>) {
    let b = &units.builder;
    let on = |rank_x: bool, node_x: bool| {
        let n = node_px.map_or(b.spacing.node, |v| {
            from_px(units, v, node_x, b.min_spacing.node)
        });
        let r = rank_px.map_or(b.spacing.rank, |v| {
            from_px(units, v, rank_x, b.min_spacing.rank)
        });
        LayoutSpacing {
            node: n,
            rank: if min_rank > 0.0 { r.max(min_rank) } else { r },
            edge: b.spacing.edge,
        }
    };
    let along_x = sideways(direction);
    let spacing = on(along_x, !along_x);
    let down = on(false, true);
    let turned = down.node != spacing.node || down.rank != spacing.rank;
    (spacing, turned.then_some(down))
}

/// A group's padding: the profile's `groupPad`, and `titlePad` (plus `title_room`) over a title.
pub fn group_padding(units: &UnitProfile, titled: bool, title_room: f64) -> Padding {
    let b = &units.builder;
    Padding {
        top: if titled {
            b.title_pad + title_room
        } else {
            b.group_pad
        },
        right: b.group_pad,
        bottom: b.group_pad,
        left: b.group_pad,
    }
}
