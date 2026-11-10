// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/ascii/glyphs.ts` and `src/ascii/directions.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// The glyph tables and the junction idea come from mermaid-ascii
// (https://github.com/AlexanderGrooff/mermaid-ascii, commit 5a9df15, pkg/graph/draw.go and
// pkg/graph/arrow.go), Copyright (c) 2023 Alexander Grooff. MIT License (see THIRD_PARTY_NOTICES).

//! Glyph sets, directions and junction merging for the text grid. A line glyph is four arms
//! (up, right, down, left), each 0 none, 1 light, 2 heavy or 3 double, packed two bits each:
//! `up·64 + right·16 + down·4 + left`.

/// A direction on the grid.
pub type Dir = usize;
/// Up.
pub const UP: Dir = 0;
/// Right.
pub const RIGHT: Dir = 1;
/// Down.
pub const DOWN: Dir = 2;
/// Left.
pub const LEFT: Dir = 3;
/// Column step per direction.
pub const DX: [i64; 4] = [0, 1, 0, -1];
/// Row step per direction.
pub const DY: [i64; 4] = [-1, 0, 1, 0];

/// The direction back the way `d` goes.
pub const fn opposite(d: Dir) -> Dir {
    (d + 2) % 4
}

/// The direction from an edge's end cell into the box behind it: an end off the top points
/// down.
pub fn into(side: crate::layout::Side) -> Dir {
    use crate::layout::Side;
    match side {
        Side::Top => DOWN,
        Side::Right => LEFT,
        Side::Bottom => UP,
        Side::Left => RIGHT,
    }
}

/// The glyphs of one line style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct Stroke {
    pub h: &'static str,
    pub v: &'static str,
    pub tl: &'static str,
    pub tr: &'static str,
    pub bl: &'static str,
    pub br: &'static str,
}

/// One glyph per direction (up, down, left, right).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct Sides {
    pub up: &'static str,
    pub down: &'static str,
    pub left: &'static str,
    pub right: &'static str,
}

/// The crow's-foot marks of ER relationships.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cardinality {
    /// The bar across a horizontal line (`h`) and across a vertical one (`v`).
    pub bar: (&'static str, &'static str),
    /// The ring (zero).
    pub ring: &'static str,
    /// The feet (many), pointing each way.
    pub many: Sides,
    /// The parent mark.
    pub parent: &'static str,
}

/// Which glyph set: Unicode box drawing or plain ASCII.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charset {
    /// Box-drawing characters (the default).
    Unicode,
    /// Pure ASCII.
    Ascii,
}

/// A glyph set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct Glyphs {
    pub name: Charset,
    pub solid: Stroke,
    pub dotted: Stroke,
    pub thick: Stroke,
    pub rounded: Stroke,
    pub double: Stroke,
    pub tee: Sides,
    pub head: Sides,
    pub circle: &'static str,
    pub cross: &'static str,
    pub cardinality: Cardinality,
}

const fn stroke(g: [&'static str; 6]) -> Stroke {
    Stroke {
        h: g[0],
        v: g[1],
        tl: g[2],
        tr: g[3],
        bl: g[4],
        br: g[5],
    }
}

const fn sides(g: [&'static str; 4]) -> Sides {
    Sides {
        up: g[0],
        down: g[1],
        left: g[2],
        right: g[3],
    }
}

/// Unicode box drawing.
pub const UNICODE: Glyphs = Glyphs {
    name: Charset::Unicode,
    solid: stroke(["─", "│", "┌", "┐", "└", "┘"]),
    dotted: stroke(["┄", "┆", "┌", "┐", "└", "┘"]),
    thick: stroke(["━", "┃", "┏", "┓", "┗", "┛"]),
    rounded: stroke(["─", "│", "╭", "╮", "╰", "╯"]),
    double: stroke(["═", "║", "╔", "╗", "╚", "╝"]),
    tee: sides(["┴", "┬", "┤", "├"]),
    head: sides(["▲", "▼", "◄", "►"]),
    circle: "●",
    cross: "✕",
    cardinality: Cardinality {
        bar: ("|", "╪"),
        ring: "o",
        many: sides(["V", "Λ", "}", "{"]),
        parent: "◇",
    },
};

/// Plain ASCII.
pub const ASCII: Glyphs = Glyphs {
    name: Charset::Ascii,
    solid: stroke(["-", "|", "+", "+", "+", "+"]),
    dotted: stroke([".", ":", "+", "+", "+", "+"]),
    thick: stroke(["=", "I", "+", "+", "+", "+"]),
    rounded: stroke(["-", "|", "+", "+", "+", "+"]),
    double: stroke(["=", "I", "+", "+", "+", "+"]),
    tee: sides(["+", "+", "+", "+"]),
    head: sides(["^", "v", "<", ">"]),
    circle: "o",
    cross: "x",
    cardinality: Cardinality {
        bar: ("|", "="),
        ring: "o",
        many: sides(["v", "^", "}", "{"]),
        parent: "*",
    },
};

// BOX[code] is the box-drawing glyph with exactly those arms, or a space where Unicode has none.
const BOX: [char; 256] = [
    ' ', '╴', '╸', ' ', '╷', '┐', '┑', '╕', '╻', '┒', '┓', ' ', ' ', '╖', ' ', '╗', '╶', '─', '╾',
    ' ', '┌', '┬', '┭', ' ', '┎', '┰', '┱', ' ', '╓', '╥', ' ', ' ', '╺', '╼', '━', ' ', '┍', '┮',
    '┯', ' ', '┏', '┲', '┳', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', '═', '╒', ' ', ' ', '╤', ' ',
    ' ', ' ', ' ', '╔', ' ', ' ', '╦', '╵', '┘', '┙', '╛', '│', '┤', '┥', '╡', '╽', '┧', '┪', ' ',
    ' ', ' ', ' ', ' ', '└', '┴', '┵', ' ', '├', '┼', '┽', ' ', '┟', '╁', '╅', ' ', ' ', ' ', ' ',
    ' ', '┕', '┶', '┷', ' ', '┝', '┾', '┿', ' ', '┢', '╆', '╈', ' ', ' ', ' ', ' ', ' ', '╘', ' ',
    ' ', '╧', '╞', ' ', ' ', '╪', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', '╹', '┚', '┛', ' ', '╿',
    '┦', '┩', ' ', '┃', '┨', '┫', ' ', ' ', ' ', ' ', ' ', '┖', '┸', '┹', ' ', '┞', '╀', '╃', ' ',
    '┠', '╂', '╉', ' ', ' ', ' ', ' ', ' ', '┗', '┺', '┻', ' ', '┡', '╄', '╇', ' ', '┣', '╊', '╋',
    ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ',
    ' ', ' ', ' ', '╜', ' ', '╝', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', '║', '╢', ' ', '╣', '╙',
    '╨', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', '╟', '╫', ' ', ' ', ' ', ' ', ' ', ' ',
    ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', '╚', ' ', ' ', '╩', ' ', ' ', ' ',
    ' ', ' ', ' ', ' ', ' ', '╠', ' ', ' ', '╬',
];

const H1: u8 = 0x11; // light left and right
const V1: u8 = 0x44; // light up and down

/// The packed arms of a Unicode line glyph, if it is one.
fn unicode_arms(g: &str) -> Option<u8> {
    let mut chars = g.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    // Rounded corners and dashed runs merge as their solid shapes.
    let code = match c {
        '╭' => 0x14,
        '╮' => 0x05,
        '╰' => 0x50,
        '╯' => 0x41,
        '┄' | '┈' | '╌' => H1,
        '┅' | '┉' | '╍' => H1 * 2,
        '┆' | '┊' | '╎' => V1,
        '┇' | '┋' | '╏' => V1 * 2,
        ' ' => return None,
        _ => {
            return BOX
                .iter()
                .skip(1)
                .position(|&b| b == c)
                .map(|i| (i + 1) as u8);
        }
    };
    Some(code)
}

/// The packed arms of an ASCII line glyph; `+` stands for any corner, tee or crossing.
fn ascii_arms(g: &str) -> Option<u8> {
    Some(match g {
        "-" | "." => H1,
        "=" => H1 * 2,
        "|" | ":" => V1,
        "I" => V1 * 2,
        "+" => 0x55,
        _ => return None,
    })
}

/// One arm pointing `d`, of `weight` 1 light, 2 heavy or 3 double.
pub const fn arm_of(d: Dir, weight: u8) -> u8 {
    weight << (6 - 2 * d)
}

/// The glyph of `glyphs` for direction `d`.
pub fn side_of(s: &Sides, d: Dir) -> &'static str {
    match d {
        UP => s.up,
        RIGHT => s.right,
        DOWN => s.down,
        _ => s.left,
    }
}

/// The glyph with the given packed arms, or `None` when there is none.
pub fn glyph_for(arms: u8, set: &Glyphs) -> Option<&'static str> {
    if set.name == Charset::Unicode {
        return unicode_glyph(arms);
    }
    let vertical = arms & 0xcc != 0;
    let horizontal = arms & 0x33 != 0;
    if vertical && horizontal {
        return Some("+");
    }
    // A heavy or double arm sets the high bit of its two.
    let heavy = arms & 0xaa != 0;
    if horizontal {
        return Some(if heavy { "=" } else { "-" });
    }
    if vertical {
        return Some(if heavy { "I" } else { "|" });
    }
    None
}

fn unicode_glyph(arms: u8) -> Option<&'static str> {
    let c = BOX[arms as usize];
    if c == ' ' {
        return None;
    }
    // Every BOX glyph is a static string slice of itself.
    Some(char_str(c))
}

/// `c` as a static string (box-drawing characters only).
fn char_str(c: char) -> &'static str {
    // The BOX characters live in U+2500..U+257F; index a static table of them.
    const ALL: &str = "─━│┃┄┅┆┇┈┉┊┋┌┍┎┏┐┑┒┓└┕┖┗┘┙┚┛├┝┞┟┠┡┢┣┤┥┦┧┨┩┪┫┬┭┮┯┰┱┲┳┴┵┶┷┸┹┺┻┼┽┾┿╀╁╂╃╄╅╆╇╈╉╊╋╌╍╎╏═║╒╓╔╕╖╗╘╙╚╛╜╝╞╟╠╡╢╣╤╥╦╧╨╩╪╫╬╭╮╯╰╱╲╳╴╵╶╷╸╹╺╻╼╽╾╿";
    let i = (c as u32).wrapping_sub(0x2500) as usize;
    ALL.get(i * 3..i * 3 + 3).unwrap_or(" ")
}

/// Merges glyph `b`, drawn over glyph `a`, into one glyph. Two line glyphs merge arm by arm,
/// each arm keeping the heavier weight (`─` + `│` → `┼`, `-` + `|` → `+`). Anything else, or a
/// mix Unicode has no glyph for, gives `b`: the later writer wins.
pub fn junction(a: &str, b: &str) -> String {
    if a == b {
        return a.to_owned();
    }
    let ascii = ascii_arms(a).is_some() || ascii_arms(b).is_some();
    let (set, x, y) = if ascii {
        (&ASCII, ascii_arms(a), ascii_arms(b))
    } else {
        (&UNICODE, unicode_arms(a), unicode_arms(b))
    };
    let (Some(x), Some(y)) = (x, y) else {
        return b.to_owned();
    };
    let mut merged = 0u8;
    for shift in (0..8).step_by(2) {
        merged |= ((x >> shift) & 3).max((y >> shift) & 3) << shift;
    }
    glyph_for(merged, set).map_or_else(|| b.to_owned(), str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_glyphs_are_static() {
        for (code, &c) in BOX.iter().enumerate() {
            if c != ' ' {
                assert_eq!(unicode_glyph(code as u8), Some(c.to_string()).as_deref());
            }
        }
    }
}
