// Ported from @mermaid-js/diagram-packet 13.0.0-beta.5, `src/render/render.ts` and
// `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out packet diagram.

use naiad_core::jsnum;
use naiad_core::preprocess::js_trim;
use naiad_core::svg::{Root, SvgWriter, Value, open_root_with};
use naiad_core::theme::Theme;

use crate::layout::{PacketLayout, PieceLayout};
use crate::model::PacketModel;

/// The palette slots a field cycles through (`PALETTE_LIMIT` in `@mermaid-js/core/theme`).
const PALETTE_LIMIT: usize = 12;

/// A block paint: the same for every field, or one per palette slot that fields cycle through
/// (D909, `packetSlotColors`).
enum BlockPaint {
    One(String),
    Slots(Vec<String>),
}

impl BlockPaint {
    /// The paint of field `field`.
    fn at(&self, field: usize) -> &str {
        match self {
            BlockPaint::One(c) => c,
            BlockPaint::Slots(list) => &list[field % PALETTE_LIMIT],
        }
    }
}

/// The paints a render draws with, each read where upstream reads it.
struct Paints {
    block_fill: BlockPaint,
    block_stroke: BlockPaint,
    label: String,
    start_byte: String,
    end_byte: String,
    title: Option<String>,
}

/// Reads a block paint of `fields` fields. Where the theme sets `packetSlotColors`, each palette
/// slot the fields use reads its own variable (`slot(n)`), else the one variable `one` is read.
fn block_paint(
    theme: &Theme,
    fields: usize,
    one: &str,
    slot: impl Fn(usize) -> String,
) -> BlockPaint {
    let slots = if theme.value("packetSlotColors") == "true" {
        fields.min(PALETTE_LIMIT)
    } else {
        0
    };
    if slots == 0 {
        return BlockPaint::One(theme.color(one));
    }
    BlockPaint::Slots((0..slots).map(|n| theme.color(&slot(n))).collect())
}

/// Reads the paints a render of `fields` fields draws with, before the root is written.
fn paints(theme: &Theme, fields: usize, titled: bool) -> Paints {
    Paints {
        block_fill: block_paint(theme, fields, "packetBlockFillColor", |n| {
            format!("packetBlockFill{n}")
        }),
        block_stroke: block_paint(theme, fields, "packetBlockStrokeColor", |n| {
            format!("packetBlockStroke{n}")
        }),
        label: theme.color("packetLabelColor"),
        start_byte: theme.color("packetStartByteColor"),
        end_byte: theme.color("packetEndByteColor"),
        title: titled.then(|| theme.color("packetTitleColor")),
    }
}

fn s(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// Writes the packet diagram as an SVG document.
pub fn render_packet(
    model: &PacketModel,
    layout: &PacketLayout,
    theme: &Theme,
    use_max_width: bool,
    id: &str,
) -> String {
    let paint = paints(theme, model.fields.len(), layout.title.is_some());
    // Read before the root style is written, so it declares its alias.
    let font = theme.font();
    let b = layout.bounds;
    let width = jsnum::max(1.0, b.width.ceil());
    let height = jsnum::max(1.0, b.height.ceil());
    let mut w = SvgWriter::new();
    open_root_with(
        &mut w,
        &Root {
            class: "mermaid-packet",
            roledescription: "packet",
            view_box: [b.x, b.y, width, height],
            use_max_width,
            id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme,
            font_family: &font,
            font_size: None,
        },
        // Inherited by every piece.
        &[
            ("fill", s(&paint.label)),
            ("font-size", n(layout.fonts.byte.size)),
            ("stroke-width", n(layout.stroke_width)),
        ],
    );
    for row in &layout.rows {
        w.open("g", &[]);
        for p in &row.pieces {
            draw_piece(&mut w, model, &paint, p);
        }
        w.close();
    }
    // The title box is the layout's: its first line on v12's point, further lines below.
    if let (Some(t), Some(fill)) = (&layout.title, &paint.title) {
        let (cx, cy) = t.centre();
        w.label(
            &t.text,
            cx,
            cy,
            &[
                ("class", s("packetTitle")),
                ("fill", s(fill)),
                ("font-size", n(t.font.size)),
            ],
        );
    }
    w.close();
    w.finish()
}

fn draw_piece(w: &mut SvgWriter, model: &PacketModel, paint: &Paints, p: &PieceLayout) {
    let field = &model.fields[p.field];
    let r = p.rect;
    let rect = [
        ("class", s("packetBlock")),
        (
            "data-id",
            Some(Value::Str(format!(
                "{}-{}",
                jsnum::to_string(field.start),
                jsnum::to_string(field.end)
            ))),
        ),
        (
            "data-ast",
            p.first.then(|| Value::Str(field.ast_id.clone())),
        ),
        ("x", n(r.x)),
        ("y", n(r.y)),
        ("width", n(r.width)),
        ("height", n(r.height)),
        ("fill", s(paint.block_fill.at(p.field))),
        ("stroke", s(paint.block_stroke.at(p.field))),
    ];
    let full_text = p.label.full_text.as_deref();
    if let Some(full) = full_text {
        // A truncated label's full text lives in the block's `<title>` (D810); fitting blocks
        // stay leaves.
        w.open("rect", &rect);
        w.open("title", &[]);
        w.text(full);
        w.close();
        w.close();
    } else {
        w.leaf("rect", &rect);
    }
    // The label's colour is the root's; its size is its own (a shrunk label's, D343).
    // Truncated labels pass pointer events through to the block rect so hovering the text
    // reveals `<title>`.
    let (cx, cy) = p.label.centre();
    w.label(
        &p.label.text,
        cx,
        cy,
        &[
            ("class", s("packetLabel")),
            ("font-size", n(p.label.font.size)),
            (
                "pointer-events",
                full_text.map(|_| Value::Str("none".into())),
            ),
        ],
    );
    // The bit numbers' size is the root's.
    for b in &p.bit_numbers {
        let role = if b.start { "start" } else { "end" };
        w.open(
            "text",
            &[
                ("class", Some(Value::Str(format!("packetByte {role}")))),
                ("x", n(b.x)),
                ("y", n(b.y)),
                ("text-anchor", s(b.anchor.name())),
                (
                    "fill",
                    s(if b.start {
                        &paint.start_byte
                    } else {
                        &paint.end_byte
                    }),
                ),
            ],
        );
        w.text(&b.text);
        w.close();
    }
}
