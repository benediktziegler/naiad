// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/text/label.ts` and `src/text/entities.ts`,
// 13.0.0-alpha.3 (inline boxes) and 13.0.0-alpha.4 (markup modes, hyphen breaks, kept
// zero-width spaces, `<script>` and `<style>` contents), 13.0.0-beta.5 (references without
// `;`) and 13.0.0-beta.6 (inline `<a>` and Markdown links, glyph-wise wrapping and marks after
// CJK characters, D901).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License.
// `label.ts` is based on Pele (https://github.com/obsidianmd/pele), Copyright (c) 2026 kepano.
// MIT License. See THIRD_PARTY_NOTICES.

//! Label layout: explicit line breaks, the HTML subset, character references, markdown
//! strings (emphasis, inline code, bullets) and greedy wrapping.
//!
//! Inline spans are found through [`Inline`]: those it boxes (icons, when the render has icon
//! packs) are laid out as unbreakable runs that may grow their line; the rest are shown as
//! written.

use std::rc::Rc;

use super::inline::{Inline, InlineBox, NestedLink, PLACEHOLDER};
use super::link_label::{
    Link, LinkCtx, Marks, anchor_close, anchor_open, is_escapable, open_anchor, read_md_link,
};
use super::measurer::{Font, Measurer, Style, glyph_end};
use crate::preprocess::{is_space, js_trim};

/// One run of text in one style, measured.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// The text as drawn.
    pub text: String,
    /// Its style flags.
    pub style: Style,
    /// Its advance width in px.
    pub width: f64,
    /// An inline box (upstream's `kind: 'box'` run): `text` is the span as written and
    /// `width` the box's.
    pub inline: Option<Rc<InlineBox>>,
    /// The `font-size` and `dy` a sub- or superscript run is drawn with.
    pub attrs: RunAttrs,
    /// The inline link the run is in.
    pub link: Option<Rc<Link>>,
}

/// The size and shift a run is drawn with besides its style (upstream's run `attrs`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RunAttrs {
    /// `font-size`: a sub- or superscript run's smaller size.
    pub font_size: Option<f64>,
    /// `dy`: the shift from the run before, in px.
    pub dy: Option<f64>,
}

impl Run {
    /// A run of text.
    pub fn text(text: impl Into<String>, style: Style, width: f64) -> Self {
        Run {
            text: text.into(),
            style,
            width,
            inline: None,
            attrs: RunAttrs::default(),
            link: None,
        }
    }

    /// Whether the run is an inline box.
    pub fn is_box(&self) -> bool {
        self.inline.is_some()
    }
}

/// A laid-out label: lines of runs and the box they fill.
#[derive(Debug, Clone, PartialEq)]
pub struct LabelBox {
    /// Lines, each a list of runs (an empty line has none).
    pub lines: Vec<Vec<Run>>,
    /// Each line's indent in px.
    pub indents: Vec<f64>,
    /// Each line's width in px, indent included.
    pub widths: Vec<f64>,
    /// The widest line.
    pub width: f64,
    /// All lines.
    pub height: f64,
    /// Distance between baselines.
    pub line_height: f64,
    /// The first baseline below the top.
    pub baseline: f64,
    /// Lines start at the left edge rather than centred.
    pub left: bool,
    /// Each line's baseline below the top when inline boxes grew a line; `height` then is
    /// the sum of the grown lines.
    pub baselines: Option<Vec<f64>>,
    /// The `NESTED_LINK` warning the writer gives when it flattens the label's inline links
    /// inside an enclosing `<a>` (upstream's `onNestedLink`): set when the label has inline
    /// links or provider boxes.
    pub nested_link: Option<NestedLink>,
}

impl LabelBox {
    /// Line `i`'s baseline below the top.
    pub fn baseline_of(&self, i: usize) -> f64 {
        match &self.baselines {
            Some(b) => b[i],
            None => i as f64 * self.line_height + self.baseline,
        }
    }
}

/// What a label's source may hold besides text (upstream's `LabelMarkup`, D562).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Markup {
    /// Character references, `<br>` and the `<b>`/`<i>` HTML subset.
    #[default]
    Plain,
    /// Plain, plus `**`, `*`, `__` and `_` emphasis.
    Emphasis,
    /// Emphasis, plus inline code, bullet items and backslash escapes.
    Markdown,
}

/// How [`layout_label_with`] reads the text.
#[derive(Debug, Clone, Copy, Default)]
pub struct LabelOptions<'a> {
    /// A markdown string: emphasis, inline code, escapes and bullets. Same as
    /// `markup: Markup::Markdown`.
    pub markdown: bool,
    /// The label's mode, when `markdown` is false.
    pub markup: Markup,
    /// Style flags every run starts with.
    pub style: Style,
    /// A word wider than the line keeps a line of its own rather than being split.
    pub keep_words: bool,
    /// The render's inline spans: the label's `$$…$$` and `fa:fa-…` spans warn there.
    pub inline: Option<&'a Inline>,
    /// `inline` finds no span (upstream's `tagsOnly`).
    pub tags_only: bool,
}

/// [`layout_label_with`] with default options.
pub fn layout_label(raw: &str, font: &Font, max_width: f64, measurer: &dyn Measurer) -> LabelBox {
    layout_label_with(raw, font, max_width, measurer, LabelOptions::default())
}

/// Lays out `raw` in `font`: splits it at explicit breaks (`<br>`, newlines), applies the HTML
/// subset (`<b>`, `<i>`, `<sub>`, …), character references and, in markdown strings, emphasis,
/// inline code and bullets, and wraps greedily at `max_width` (infinite: only at explicit
/// breaks). A written `\n` is text here: [`label_source`] makes it a break where it is one.
pub fn layout_label_with(
    raw: &str,
    font: &Font,
    max_width: f64,
    measurer: &dyn Measurer,
    options: LabelOptions<'_>,
) -> LabelBox {
    let spans = options
        .inline
        .filter(|_| !options.tags_only)
        .and_then(|i| i.extract(raw, font, measurer));
    let src = spans.as_ref().map_or(raw, |s| s.source.as_str());
    let boxes: &[Rc<InlineBox>] = spans.as_ref().map_or(&[], |s| &s.boxes);
    let base = options.style;
    let m = measurer.metrics(font);
    let mut left = false;
    let grown = spans.is_some();
    let boxed = |lines: Vec<Vec<Run>>, indents: Vec<f64>, widths: Vec<f64>, left: bool| {
        let width = widths.iter().copied().fold(0.0, f64::max);
        let baselines = if grown {
            grown_baselines(&lines, m.ascent, m.line_height)
        } else {
            None
        };
        LabelBox {
            height: baselines
                .as_ref()
                .map_or(lines.len() as f64 * m.line_height, |b| b.1),
            lines,
            indents,
            widths,
            width,
            line_height: m.line_height,
            baseline: m.ascent,
            left,
            baselines: baselines.map(|b| b.0),
            nested_link: None,
        }
    };
    let text = js_trim(src);
    if text.is_empty() {
        return boxed(vec![], vec![], vec![], false);
    }
    let markup = if options.markdown {
        Markup::Markdown
    } else {
        options.markup
    };
    let markdown = markup == Markup::Markdown;
    // A markdown label with a bullet or a `](` (a link) goes the general way.
    let md_syntax = bullet_at(text).is_some() || text.contains("](");
    if spans.is_none() && !is_slow(text) && !(markdown && md_syntax) {
        let width = measurer.width(text, font, base);
        if width <= max_width {
            let run = Run::text(text, base, width);
            return boxed(vec![vec![run]], vec![0.0], vec![width], false);
        }
    }
    let mut lines = Vec::new();
    let mut indents = Vec::new();
    let mut widths = Vec::new();
    let mut tags = Tags::default();
    // The label's link state: `<a>` links and Markdown links, not with `tags_only`.
    let mut link = options.inline.filter(|_| !options.tags_only).map(|i| {
        let (level, schemes) = i.links();
        LinkCtx::new(i.is_ascii(), level, schemes)
    });
    let sources: Vec<(String, Option<usize>)> = if markdown {
        markdown_lines(src)
    } else {
        source_lines(text).into_iter().map(|l| (l, None)).collect()
    };
    for (source, bullet) in sources {
        let pieces = tidy(inline(
            &source,
            base,
            &mut tags,
            markup,
            boxes,
            link.as_mut(),
            None,
        ));
        let mut indent = 0.0;
        let mut hang = 0.0;
        if let Some(b) = bullet {
            left = true;
            // Nested bullets start where the text of a top-level item starts.
            indent = if b == 0 {
                0.0
            } else {
                measurer.width(BULLETS[0], font, base)
            };
            hang = measurer.width(BULLETS[b], font, base);
        }
        let mut wrapped = wrap(
            pieces,
            font,
            measurer,
            max_width - indent - hang,
            options.keep_words,
        );
        let n = wrapped.len();
        for (i, mut line) in wrapped.drain(..).enumerate() {
            if let (Some(b), 0) = (bullet, i) {
                line.insert(
                    0,
                    Piece {
                        text: BULLETS[b].to_owned(),
                        style: base,
                        boxed: None,
                        link: None,
                    },
                );
            }
            let runs = finish(line, i + 1 < n, font, measurer);
            let x = if i == 0 { indent } else { indent + hang };
            widths.push(x + runs.iter().map(|r| r.width).sum::<f64>());
            indents.push(x);
            lines.push(runs);
        }
    }
    // The links' warnings, given once each as the render gives them.
    let mut nested = None;
    if let (Some(inline), Some(l)) = (options.inline, link) {
        if l.used || spans.is_some() {
            nested = Some(inline.nested_link());
        }
        for w in l.warnings {
            inline.warn(w);
        }
    }
    LabelBox {
        nested_link: nested,
        ..boxed(lines, indents, widths, left)
    }
}

/// Baselines of lines grown around boxes taller than the font, with the label's height, or
/// `None` when every line keeps the font's height.
fn grown_baselines(lines: &[Vec<Run>], ascent: f64, line_height: f64) -> Option<(Vec<f64>, f64)> {
    let descent = line_height - ascent;
    let mut at = Vec::with_capacity(lines.len());
    let mut y = 0.0;
    let mut grown = false;
    for line in lines {
        let mut above = ascent;
        let mut below = descent;
        for b in line.iter().filter_map(|r| r.inline.as_ref()) {
            above = f64::max(above, b.baseline);
            below = f64::max(below, b.height - b.baseline);
        }
        if above > ascent || below > descent {
            grown = true;
        }
        at.push(y + above);
        y += above + below;
    }
    grown.then_some((at, y))
}

const BULLETS: [&str; 2] = ["\u{2022} ", "\u{25e6} "];
const SHY: char = '\u{ad}';
const ZWJ: char = '\u{200d}';

fn is_hint(c: char) -> bool {
    c == '\u{ad}' || c == '\u{200b}'
}

/// Anything that needs more than measuring once (upstream `RE_SLOW`).
fn is_slow(text: &str) -> bool {
    text.contains("  ")
        || text.contains([
            '<', '&', '*', '_', '`', '\\', '\n', '\r', '\t', '\u{ad}', '\u{200b}',
        ])
}

/// `^([ \t]*)[-*] +(?=\S)`: the indent's length and the marker's whole length.
fn bullet_at(line: &str) -> Option<(usize, usize)> {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
        i += 1;
    }
    let indent = i;
    if !matches!(b.get(i), Some(b'-' | b'*')) {
        return None;
    }
    i += 1;
    let spaces = i;
    while i < b.len() && b[i] == b' ' {
        i += 1;
    }
    if i == spaces {
        return None;
    }
    let next = line[i..].chars().next()?;
    (!is_space(next)).then_some((indent, i))
}

/// Markdown lines: `<br>` and newlines break, blank lines are dropped, and a line starting with
/// `- ` or `* ` is a bullet item, nested one level when indented more than the item before.
fn markdown_lines(text: &str) -> Vec<(String, Option<usize>)> {
    // `/<br\s*\/?>|\r\n?/gi` becomes `\n`.
    let b = text.as_bytes();
    let mut joined = String::with_capacity(text.len());
    let mut i = 0;
    let mut from = 0;
    while i < b.len() {
        let len = match b[i] {
            b'<' => br_at(text, i),
            b'\r' if b.get(i + 1) == Some(&b'\n') => 2,
            b'\r' => 1,
            _ => 0,
        };
        if len > 0 {
            joined.push_str(&text[from..i]);
            joined.push('\n');
            i += len;
            from = i;
        } else {
            i += 1;
        }
    }
    joined.push_str(&text[from..]);
    let source: Vec<&str> = joined.split('\n').collect();
    let lead =
        |l: &str| l.encode_utf16().count() - l.trim_start_matches(is_space).encode_utf16().count();
    let common = source
        .iter()
        .filter(|l| !js_trim(l).is_empty())
        .map(|l| lead(l))
        .min()
        .unwrap_or(0);
    let mut out = Vec::new();
    let mut top: Option<usize> = None;
    for raw in source {
        if js_trim(raw).is_empty() {
            continue;
        }
        // `raw.slice(common)`: only white space is cut, all of it in the BMP.
        let line = &raw[skip_units(raw, common)..];
        let Some((indent, len)) = bullet_at(line) else {
            out.push((line.to_owned(), None));
            continue;
        };
        let nested = top.is_some_and(|t| indent > t);
        if !nested {
            top = Some(indent);
        }
        out.push((line[len..].to_owned(), Some(usize::from(nested))));
    }
    out
}

/// The byte offset after the first `units` UTF-16 code units of `s`.
fn skip_units(s: &str, units: usize) -> usize {
    let mut n = 0;
    for (b, c) in s.char_indices() {
        if n >= units {
            return b;
        }
        n += c.len_utf16();
    }
    s.len()
}

/// Source lines of a plain or emphasis label: `<br>` and line ends break. A written `\n` is
/// text here: [`label_source`] has already made it a break where it is one.
fn source_lines(text: &str) -> Vec<String> {
    // `<br>` and CR, CRLF become `\n`; then split at `\n` only.
    let b = text.as_bytes();
    let mut joined = String::with_capacity(text.len());
    let mut i = 0;
    let mut from = 0;
    while i < b.len() {
        let len = match b[i] {
            b'<' => br_at(text, i),
            b'\r' if b.get(i + 1) == Some(&b'\n') => 2,
            b'\r' => 1,
            _ => 0,
        };
        if len > 0 {
            joined.push_str(&text[from..i]);
            joined.push('\n');
            i += len;
            from = i;
        } else {
            i += 1;
        }
    }
    joined.push_str(&text[from..]);
    joined.split('\n').map(str::to_owned).collect()
}

/// Splits at `\n` (two characters, either case), CRLF, CR, LF and `<br>`, `<br/>`, `<br />`
/// (any case): upstream's `/\\n|\r\n?|\n|<br\s*\/?>/i`, the line breaks of a plain label.
pub fn plain_lines(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    let mut i = 0;
    while i < b.len() {
        let len = if b[i] == b'\\' && matches!(b.get(i + 1), Some(b'n' | b'N')) {
            2
        } else if b[i] == b'\r' {
            if b.get(i + 1) == Some(&b'\n') { 2 } else { 1 }
        } else if b[i] == b'\n' {
            1
        } else if b[i] == b'<' {
            br_at(text, i)
        } else {
            0
        };
        if len > 0 {
            out.push(&text[from..i]);
            i += len;
            from = i;
        } else {
            i += 1;
        }
    }
    out.push(&text[from..]);
    out
}

/// The length of `<br\s*/?>` at `i` (a `<`), or 0. `\s` is JavaScript's white space.
pub(super) fn br_at(text: &str, i: usize) -> usize {
    let b = text.as_bytes();
    if b.len() < i + 3 || !b[i + 1..i + 3].eq_ignore_ascii_case(b"br") {
        return 0;
    }
    // `<br` is ASCII, so `i + 3` starts a character; only the blanks after it are read.
    let mut j = i + 3;
    for c in text[j..].chars() {
        if !is_space(c) {
            break;
        }
        j += c.len_utf8();
    }
    if b.get(j) == Some(&b'/') {
        j += 1;
    }
    if b.get(j) == Some(&b'>') {
        j + 1 - i
    } else {
        0
    }
}

/// How many of each style tag are open, by the bit of the style it sets.
#[derive(Clone, Default)]
struct Tags {
    open: [u32; 8],
}

impl Tags {
    fn style(&self) -> Style {
        let mut s = 0u8;
        for (bit, n) in self.open.iter().enumerate() {
            if *n > 0 {
                s |= 1 << bit;
            }
        }
        Style(s)
    }
}

struct Piece {
    text: String,
    style: Style,
    /// An inline box: `text` is its placeholder character.
    boxed: Option<Rc<InlineBox>>,
    /// The link the piece's text is in.
    link: Option<Rc<Link>>,
}

/// Whether two pieces are in the same link (upstream compares the link objects).
fn same_link(a: &Option<Rc<Link>>, b: &Option<Rc<Link>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => Rc::ptr_eq(x, y),
        _ => false,
    }
}

/// The box a placeholder character stands for.
fn box_at(boxes: &[Rc<InlineBox>], ch: char) -> Option<&Rc<InlineBox>> {
    (ch as u32)
        .checked_sub(PLACEHOLDER)
        .and_then(|i| boxes.get(i as usize))
}

/// The tags that are drawn, with the style each sets (`TAG_STYLE`). `br` is a tag too, which
/// sets none. Anything else shaped like a tag, such as the type in `List<T>` or a `<div>`, is
/// text.
const TAG_STYLE: [(&str, Style); 12] = [
    ("br", Style::NONE),
    ("b", Style::BOLD),
    ("strong", Style::BOLD),
    ("i", Style::ITALIC),
    ("em", Style::ITALIC),
    ("sub", Style::SUB),
    ("sup", Style::SUP),
    ("u", Style::UNDERLINE),
    ("ins", Style::UNDERLINE),
    ("s", Style::STRIKE),
    ("strike", Style::STRIKE),
    ("del", Style::STRIKE),
];

/// `<(\/?)(br|b|strong|i|em|sub|sup|u|ins|s|strike|del)(?:\s[^<>]*)?\/?>` (any case) at `i`:
/// (closing, the style the tag sets, length).
fn tag_at(s: &str, i: usize) -> Option<(bool, Style, usize)> {
    let b = s.as_bytes();
    let mut j = i + 1;
    let closing = b.get(j) == Some(&b'/');
    if closing {
        j += 1;
    }
    // Each name is tried in turn; one matches only when what follows it ends the tag.
    TAG_STYLE.iter().find_map(|&(name, style)| {
        let end = j + name.len();
        if b.len() < end || !b[j..end].eq_ignore_ascii_case(name.as_bytes()) {
            return None;
        }
        let rest = &s[end..];
        let len = match rest.chars().next()? {
            '>' => 1,
            '/' if rest[1..].starts_with('>') => 2,
            c if is_space(c) => {
                // Attributes: anything but `<` and `>`; the regex backtracks to let `/?>` match,
                // which the `>` search covers.
                let e = rest.find(['<', '>'])?;
                if rest.as_bytes()[e] != b'>' {
                    return None;
                }
                e + 1
            }
            _ => return None,
        };
        Some((closing, style, end + len - i))
    })
}

const NAMED_ENTITIES: &[(&str, &str)] = &[
    // HTML's legacy names, which it also reads without `;` (D709): the first `LEGACY` of them.
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("nbsp", "\u{a0}"),
    ("shy", "\u{ad}"),
    ("copy", "©"),
    ("reg", "®"),
    ("deg", "°"),
    ("plusmn", "±"),
    ("times", "×"),
    ("divide", "÷"),
    ("middot", "·"),
    ("sect", "§"),
    ("para", "¶"),
    ("pound", "£"),
    ("yen", "¥"),
    ("cent", "¢"),
    ("laquo", "«"),
    ("raquo", "»"),
    ("apos", "'"),
    ("trade", "™"),
    ("bull", "•"),
    ("hellip", "…"),
    ("ndash", "–"),
    ("mdash", "—"),
    ("lsquo", "‘"),
    ("rsquo", "’"),
    ("ldquo", "“"),
    ("rdquo", "”"),
    ("euro", "€"),
    ("larr", "←"),
    ("rarr", "→"),
    ("uarr", "↑"),
    ("darr", "↓"),
    ("harr", "↔"),
    ("rArr", "⇒"),
    ("lArr", "⇐"),
    ("hArr", "⇔"),
    ("ne", "≠"),
    ("le", "≤"),
    ("ge", "≥"),
    ("infin", "∞"),
    ("check", "✓"),
    ("hearts", "♥"),
    // ASCII punctuation, which authors write as `#name;` to keep it away from the syntax (#396).
    ("colon", ":"),
    ("semi", ";"),
    ("vert", "|"),
    ("verbar", "|"),
    ("lpar", "("),
    ("rpar", ")"),
    ("lsqb", "["),
    ("rsqb", "]"),
    ("lcub", "{"),
    ("rcub", "}"),
    ("num", "#"),
    ("excl", "!"),
    ("quest", "?"),
    ("commat", "@"),
    ("equals", "="),
    ("plus", "+"),
    ("comma", ","),
    ("period", "."),
    ("sol", "/"),
    ("bsol", "\\"),
    ("grave", "`"),
    ("lowbar", "_"),
    ("percnt", "%"),
    ("dollar", "$"),
    ("ast", "*"),
];

/// How many of [`NAMED_ENTITIES`] HTML also decodes without `;`, in text even as the start of a
/// longer word (D709).
const LEGACY: usize = 20;

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// `text` with every character reference decoded, for text that is drawn without
/// [`layout_label_with`] (upstream's `decodeEntities`). A reference [`entity_at`] does not know
/// stays as written.
pub fn decode_entities(text: &str) -> String {
    decode(text, false)
}

/// `text` with the character references XML reads decoded: every one ends in `;`, and a name is
/// read whole (upstream's `decodeXmlEntities`, used for URL query parameters in links).
pub fn decode_xml_entities(text: &str) -> String {
    decode(text, true)
}

/// [`decode_entities`] and [`decode_xml_entities`].
fn decode(text: &str, xml: bool) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    // `/&[#\w]+;?/g`
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'&' {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < b.len() && (b[j] == b'#' || is_word(b[j])) {
            j += 1;
        }
        if j == i + 1 {
            i += 1;
            continue;
        }
        if b.get(j) == Some(&b';') {
            j += 1;
        }
        let all = &text[i..j];
        out.push_str(&text[from..i]);
        match entity_at_with(all, 0, xml) {
            Some((decoded, len)) => {
                out.push_str(&decoded);
                out.push_str(&all[len..]);
            }
            None => out.push_str(all),
        }
        i = j;
        from = i;
    }
    out.push_str(&text[from..]);
    out
}

/// Decodes the character reference at `at` as HTML does in text (D709): a numeric reference or
/// a legacy name needs no `;`. Returns (text, length replaced).
pub fn entity_at(s: &str, at: usize) -> Option<(String, usize)> {
    entity_at_with(s, at, false)
}

/// [`entity_at`] as XML reads references: every reference needs its `;` and a name is read
/// whole.
pub fn xml_entity_at(s: &str, at: usize) -> Option<(String, usize)> {
    entity_at_with(s, at, true)
}

/// `/&(?:#(\d+)|#[xX]([\da-fA-F]+)|([A-Za-z][A-Za-z\d]*))(;?)/y` at `at`, then upstream's
/// `entityAt`.
fn entity_at_with(s: &str, at: usize, xml: bool) -> Option<(String, usize)> {
    let b = s.as_bytes();
    if b.get(at) != Some(&b'&') {
        return None;
    }
    let run = |from: usize, ok: fn(&u8) -> bool| {
        from + b[from.min(b.len())..].iter().take_while(|c| ok(c)).count()
    };
    let p = at + 1;
    let (end, numeric) = if b.get(p) == Some(&b'#') {
        let d = run(p + 1, u8::is_ascii_digit);
        if d > p + 1 {
            (d, Some((&s[p + 1..d], 10)))
        } else if matches!(b.get(p + 1), Some(b'x' | b'X')) {
            let h = run(p + 2, u8::is_ascii_hexdigit);
            if h == p + 2 {
                return None;
            }
            (h, Some((&s[p + 2..h], 16)))
        } else {
            return None;
        }
    } else if b.get(p).is_some_and(u8::is_ascii_alphabetic) {
        (run(p + 1, u8::is_ascii_alphanumeric), None)
    } else {
        return None;
    };
    let semi = b.get(end) == Some(&b';');
    if xml && !semi {
        return None;
    }
    let length = end + usize::from(semi) - at;
    let Some((digits, radix)) = numeric else {
        return named_at(&s[p..end], length, semi, xml);
    };
    // NUL, surrogates and out-of-range code points become U+FFFD, as in HTML.
    let code = u32::from_str_radix(digits.trim_start_matches('0'), radix)
        .ok()
        .or(digits.bytes().all(|c| c == b'0').then_some(0));
    let ch = code
        .filter(|&c| c > 0)
        .and_then(char::from_u32)
        .unwrap_or('\u{fffd}');
    Some((ch.to_string(), length))
}

/// A named reference: the whole name with its `;`, or else the longest legacy name it starts with.
fn named_at(name: &str, length: usize, semi: bool, xml: bool) -> Option<(String, usize)> {
    if semi && let Some((_, text)) = NAMED_ENTITIES.iter().find(|(n, _)| *n == name) {
        return Some(((*text).to_owned(), length));
    }
    let top = if xml { 0 } else { name.len() };
    for n in (2..=top).rev() {
        let legacy = &name[..n];
        if let Some((_, text)) = NAMED_ENTITIES[..LEGACY].iter().find(|(l, _)| *l == legacy) {
            return Some(((*text).to_owned(), n + 1));
        }
    }
    None
}

/// One line of a label as [`inline`] reads it: its pieces so far, the style and link they are
/// in, and the label's state that carries from line to line.
struct Scan<'a> {
    source: &'a str,
    base: Style,
    markup: Markup,
    boxes: &'a [Rc<InlineBox>],
    /// The link this line is the text of, when it is a Markdown link's text.
    md_link: Option<Rc<Link>>,
    /// The label's link state (`None` without inline links): an open `<a>` carries on.
    link: Option<&'a mut LinkCtx>,
    tags: &'a mut Tags,
    marks: Marks,
    out: Vec<Piece>,
    text: String,
    style: Style,
    marked: Style,
}

impl Scan<'_> {
    /// The style the text is in now: the base, the emphasis marks and the open tags.
    fn current(&self) -> Style {
        self.base | self.marked | self.tags.style()
    }

    /// The link the text is in now (upstream's `curLink`).
    fn active(&self) -> Option<Rc<Link>> {
        self.md_link
            .clone()
            .or_else(|| self.link.as_ref().and_then(|l| l.link.clone()))
    }

    /// Pushes the text read so far as a piece.
    fn flush(&mut self) {
        if self.text.is_empty() {
            return;
        }
        let piece = Piece {
            text: std::mem::take(&mut self.text),
            style: self.style,
            boxed: None,
            link: self.active(),
        };
        self.out.push(piece);
    }

    /// Ends the text in the current style when the style changes.
    fn restyle(&mut self) {
        let next = self.current();
        if next == self.style {
            return;
        }
        self.flush();
        self.style = next;
    }

    /// Pushes `src` in `style`, its box placeholders as box pieces (upstream's `pushSource`).
    fn push_source(&mut self, src: &str, style: Style) {
        let link = self.active();
        let boxes = self.boxes;
        let mut chunk = String::new();
        for ch in src.chars() {
            let Some(b) = box_at(boxes, ch) else {
                chunk.push(ch);
                continue;
            };
            if !chunk.is_empty() {
                self.out.push(Piece {
                    text: std::mem::take(&mut chunk),
                    style,
                    boxed: None,
                    link: link.clone(),
                });
            }
            self.out.push(Piece {
                text: ch.to_string(),
                style,
                boxed: Some(Rc::clone(b)),
                link: link.clone(),
            });
        }
        if !chunk.is_empty() {
            self.out.push(Piece {
                text: chunk,
                style,
                boxed: None,
                link: link.clone(),
            });
        }
    }

    /// An HTML tag of the subset at `i`: its style sets the tags open; the index after it, or 0.
    fn scan_tag(&mut self, i: usize) -> usize {
        let Some((closing, set, len)) = tag_at(self.source, i) else {
            return 0;
        };
        if set != Style::NONE {
            let n = &mut self.tags.open[set.0.trailing_zeros() as usize];
            *n = if closing { n.saturating_sub(1) } else { *n + 1 };
        }
        self.restyle();
        i + len
    }

    /// An `<a …>` or `</a>` at `i` (upstream's `scanAnchorAt`): the link state changes after the
    /// text before it is pushed. The index after it, or 0.
    fn scan_anchor(&mut self, i: usize) -> usize {
        let Some(open) = self.link.as_ref().map(|l| l.open) else {
            return 0;
        };
        if open {
            let Some(end) = anchor_close(self.source, i) else {
                return 0;
            };
            self.flush();
            if let Some(l) = self.link.as_deref_mut() {
                l.open = false;
                l.link = None;
            }
            return end;
        }
        let Some((end, attrs)) = anchor_open(self.source, i, &mut self.marks) else {
            return 0;
        };
        self.flush();
        if let Some(l) = self.link.as_deref_mut() {
            open_anchor(&attrs, l);
        }
        end
    }

    /// A Markdown `[text](url)` at `i`: its text is read in the link (in a child line, without
    /// link state of its own). The index after it, or 0.
    fn scan_md_link(&mut self, i: usize) -> usize {
        let Some((label, link, next)) =
            read_md_link(self.source, i, &mut self.marks, self.link.as_deref_mut())
        else {
            return 0;
        };
        self.flush();
        // A copy of the open tags: a tag in the link's text does not reach past its end.
        let mut tags = (*self.tags).clone();
        let inner = inline(
            &label,
            self.base | self.marked,
            &mut tags,
            self.markup,
            self.boxes,
            None,
            link,
        );
        self.out.extend(inner);
        next
    }

    /// Markdown brackets at `i` (markdown only). `![` is text, since images are off; `[` starts a
    /// link. The index after what is read, or 0.
    fn scan_bracket(&mut self, i: usize, ch: char) -> usize {
        if self.markup != Markup::Markdown {
            return 0;
        }
        if ch == '!' && self.source[i + 1..].starts_with('[') {
            self.text.push_str("![");
            return i + 2;
        }
        if ch == '[' {
            return self.scan_md_link(i);
        }
        0
    }

    /// A backslash escape or a character reference at `i`, in markdown for the escape. The index
    /// after it, or 0.
    fn scan_plain(&mut self, i: usize, ch: char) -> usize {
        if ch == '&' {
            let Some((decoded, len)) = entity_at(self.source, i) else {
                return 0;
            };
            self.text.push_str(&decoded);
            return i + len;
        }
        if ch == '\\'
            && self.markup == Markup::Markdown
            && let Some(next) = self.source[i + 1..].chars().next()
            && is_escapable(next)
        {
            self.text.push(next);
            return i + 1 + next.len_utf8();
        }
        0
    }

    /// Inline code and emphasis marks at `i`. The index after what is read, or 0.
    fn scan_md(&mut self, i: usize, ch: char) -> usize {
        let markdown = self.markup == Markup::Markdown;
        let emphasis = markdown || self.markup == Markup::Emphasis;
        if ch == '`' {
            if markdown
                && let Some(end) = self.source[i + 1..].find('`').map(|e| e + i + 1)
                && end > i + 1
            {
                self.flush();
                let style = self.style | Style::MONO;
                let source = self.source;
                self.push_source(&source[i + 1..end], style);
                return end + 1;
            }
            return 0;
        }
        if !(emphasis && (ch == '*' || ch == '_')) {
            return 0;
        }
        let source = self.source;
        let double = source[i + 1..].starts_with(ch);
        let bit = if double { Style::BOLD } else { Style::ITALIC };
        let len = if double { 2 } else { 1 };
        let prev = source[..i].chars().next_back().unwrap_or(' ');
        let next = source[i + len..].chars().next().unwrap_or(' ');
        let opening = !self.marked.has(bit);
        let can = if opening {
            // The text after the next character, where a closing mark must come.
            let after = i + len + source[i + len..].chars().next().map_or(0, char::len_utf8);
            let mark = if double {
                format!("{ch}{ch}")
            } else {
                ch.to_string()
            };
            !is_space(next) && source[after..].contains(&mark)
        } else {
            !is_space(prev)
        };
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let intra_word = ch == '_' && word(prev) && word(next);
        if !(can && !intra_word) {
            return 0;
        }
        self.marked = if opening {
            self.marked | bit
        } else {
            Style(self.marked.0 & !bit.0)
        };
        self.restyle();
        i + len
    }

    /// What is read at `i` (a `ch` that is not a box), in upstream's order: tags and anchors for
    /// `<`, then the brackets, escapes and references, then code and emphasis. 0 when nothing.
    fn special(&mut self, i: usize, ch: char) -> usize {
        if ch == '<' {
            let next = self.scan_tag(i);
            if next > 0 {
                return next;
            }
            return self.scan_anchor(i);
        }
        let next = self.scan_bracket(i, ch);
        if next > 0 {
            return next;
        }
        let next = self.scan_plain(i, ch);
        if next > 0 {
            return next;
        }
        self.scan_md(i, ch)
    }
}

/// Splits one line into styled pieces (upstream's `inline`): HTML subset tags, character
/// references and `<a>` links, and in markdown strings emphasis, inline code, Markdown links and
/// backslash escapes. Emphasis stays in its line. `link` is the label's link state, `None`
/// without inline links, and `md_link` the link this line is the text of.
fn inline(
    source: &str,
    base: Style,
    tags: &mut Tags,
    markup: Markup,
    boxes: &[Rc<InlineBox>],
    link: Option<&mut LinkCtx>,
    md_link: Option<Rc<Link>>,
) -> Vec<Piece> {
    let mut scan = Scan {
        source,
        base,
        markup,
        boxes,
        md_link,
        link,
        tags,
        marks: Marks::default(),
        out: Vec::new(),
        text: String::new(),
        style: base,
        marked: Style::NONE,
    };
    scan.style = scan.current();
    let mut i = 0;
    while let Some(ch) = source[i..].chars().next() {
        if let Some(b) = box_at(boxes, ch) {
            scan.flush();
            let piece = Piece {
                text: ch.to_string(),
                style: scan.style,
                boxed: Some(Rc::clone(b)),
                link: scan.active(),
            };
            scan.out.push(piece);
            i += ch.len_utf8();
            continue;
        }
        let next = scan.special(i, ch);
        if next > 0 {
            i = next;
        } else {
            scan.text.push(ch);
            i += ch.len_utf8();
        }
    }
    scan.flush();
    scan.out
}

/// Collapses runs of spaces and tabs within and across pieces and trims the line.
fn tidy(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut space = true;
    for piece in pieces {
        if piece.boxed.is_some() {
            out.push(piece);
            space = false;
            continue;
        }
        let mut text = String::with_capacity(piece.text.len());
        let mut in_blank = false;
        for c in piece.text.chars() {
            if c == ' ' || c == '\t' {
                if !in_blank {
                    text.push(' ');
                }
                in_blank = true;
            } else {
                text.push(c);
                in_blank = false;
            }
        }
        if space && text.starts_with(' ') {
            text.remove(0);
        }
        if text.is_empty() {
            continue;
        }
        space = text.ends_with(' ');
        out.push(Piece {
            text,
            style: piece.style,
            boxed: None,
            link: piece.link,
        });
    }
    if let Some(last) = out.last_mut()
        && last.boxed.is_none()
        && last.text.ends_with(' ')
    {
        last.text.pop();
    }
    out.retain(|p| !p.text.is_empty());
    out
}

const CLOSE: &str = "、。，．：；！？）］｝」』】〕〉》〙〗ー…‥・ゝゞぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮ,.:;!?)]}";
const OPEN: &str = "（［｛「『【〔〈《〘〖([{";

/// The variation selectors and the combining diacritics, which stay with the character before them.
fn is_mark(c: char) -> bool {
    matches!(c, '\u{fe00}'..='\u{fe0f}' | '\u{300}'..='\u{36f}')
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ff60}')
}

/// The pieces upstream's `RE_PIECE` matches: a CJK character with its kinsoku punctuation, a
/// word with its break hints and closing punctuation, a run of hints, or white space, each
/// with the white space around it.
fn word_pieces(text: &str) -> Vec<&str> {
    let c: Vec<(usize, char)> = text.char_indices().collect();
    let at = |k: usize| c.get(k).map(|&(_, ch)| ch);
    let spaces = |mut k: usize| {
        while at(k).is_some_and(is_space) {
            k += 1;
        }
        k
    };
    let mut out = Vec::new();
    let mut k = 0;
    while k < c.len() {
        let from = k;
        let j = spaces(k);
        // `[OPEN]*[CJK][CLOSE]*`, backtracking over the opening punctuation.
        let mut opens = j;
        while at(opens).is_some_and(|ch| OPEN.contains(ch)) {
            opens += 1;
        }
        let mut core_end = None;
        // Variation selectors and combining marks stay with the character before them (D901).
        let skip_marks = |mut e: usize| {
            while at(e).is_some_and(is_mark) {
                e += 1;
            }
            e
        };
        for o in (j..=opens).rev() {
            if at(o).is_some_and(is_cjk) {
                let mut e = skip_marks(o + 1);
                while at(e).is_some_and(|ch| CLOSE.contains(ch)) {
                    e = skip_marks(e + 1);
                }
                core_end = Some(e);
                break;
            }
        }
        if core_end.is_none() {
            let mut e = j;
            while at(e).is_some_and(|ch| !is_space(ch) && !is_cjk(ch) && !is_hint(ch)) {
                e += 1;
            }
            if e > j {
                while at(e).is_some_and(is_hint) {
                    e += 1;
                }
                while at(e).is_some_and(|ch| CLOSE.contains(ch)) {
                    e += 1;
                }
                core_end = Some(e);
            } else if at(j).is_some_and(is_hint) {
                while at(e).is_some_and(is_hint) {
                    e += 1;
                }
                core_end = Some(e);
            }
        }
        let end = match core_end {
            Some(e) => spaces(e),
            // `\s+`
            None => j,
        };
        if end == from {
            // Unreachable: every character is white space, CJK, a hint or a word character.
            k += 1;
            continue;
        }
        let a = c[from].0;
        let b = c.get(end).map_or(text.len(), |&(i, _)| i);
        out.push(&text[a..b]);
        k = end;
    }
    out
}

/// The dashes a line may end with before a letter (`DASH_AFTER`): hyphen, figure dash, en dash.
const DASH_AFTER: &str = "\u{2010}\u{2012}\u{2013}";
/// The currency and unit signs that keep to a number (`CURRENCY`).
const CURRENCY: &str = "€£¥¢°±‰";

/// What may not start a line (`NO_START`): white space, break hints, `"`, `'`, `/`, the dashes
/// U+2010 to U+2013 and closing punctuation.
fn no_start(c: char) -> bool {
    is_space(c)
        || is_hint(c)
        || matches!(c, '"' | '\'' | '/' | '\u{2010}'..='\u{2013}')
        || CLOSE.contains(c)
}

/// What a break may not follow (`OPEN_BEFORE`): white space, `<` and opening punctuation.
fn open_before(c: char) -> bool {
    is_space(c) || c == '<' || OPEN.contains(c)
}

/// Whether a line may break after `c`, the character between `prev` and `next` (upstream's
/// `RE_BREAK`, Chromium's UAX #14 punctuation break opportunities inside a word).
fn breaks_after(prev: Option<char>, c: char, next: Option<char>) -> bool {
    let Some(n) = next else {
        return false;
    };
    match c {
        '-' if prev.is_some_and(|p| !open_before(p) && p != '-')
            && !(n.is_ascii_digit() || n == '$' || no_start(n) || n == '-') =>
        {
            return true;
        }
        '\u{2010}' | '\u{2012}' | '\u{2013}' | '…'
            if (c == '…' || prev.is_some_and(|p| !open_before(p)))
                && !(n == '-' || no_start(n)) =>
        {
            return true;
        }
        '—' if !(n == '-' || n == '—' || no_start(n)) => return true,
        '?' if !no_start(n) => return true,
        _ => {}
    }
    // Before an em dash: any character but a line end, white space, `<`, opening punctuation
    // or another em dash.
    if n == '—'
        && !open_before(c)
        && c != '—'
        && !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
    {
        return true;
    }
    if matches!(
        c,
        '!' | '"' | '#' | '%' | '&' | ')'
            ..=',' | '.' | ':' | ';' | '=' | '>' | '\\' | ']' | '|' | '}' | '~'
    ) && matches!(n, '(' | '[' | '{' | '<')
    {
        return true;
    }
    if c == '$' && (n == '%' || CURRENCY.contains(n)) {
        return true;
    }
    if (c == '%' || CURRENCY.contains(c)) && (n == '$' || n == '%' || CURRENCY.contains(n)) {
        return true;
    }
    matches!(c, '!' | '.' | ',' | ':' | ';' | ')' | ']' | '}' | '/')
        && (CURRENCY.contains(n) || n == '¡' || n == '¿')
}

/// Splits `RE_PIECE` parts at each UAX #14 punctuation break opportunity (`lineBreaks`): after
/// each character a line may end with, except the first character of a part when it is a dash.
fn line_breaks(parts: Vec<&str>) -> Vec<&str> {
    let mut out = Vec::with_capacity(parts.len());
    for part in parts {
        let chars: Vec<(usize, char)> = part.char_indices().collect();
        let mut from = 0;
        for k in 0..chars.len() {
            let (at, c) = chars[k];
            let leading_dash = at == from && (c == '-' || DASH_AFTER.contains(c));
            if !leading_dash
                && breaks_after(
                    k.checked_sub(1).map(|p| chars[p].1),
                    c,
                    chars.get(k + 1).map(|n| n.1),
                )
            {
                let end = chars[k + 1].0;
                out.push(&part[from..end]);
                from = end;
            }
        }
        if from < part.len() {
            out.push(&part[from..]);
        }
    }
    out
}

/// Greedy word wrap: lines of pieces whose trimmed width fits `max` where possible. A word
/// breaks at white space, CJK characters, break hints and UAX #14 punctuation opportunities.
fn wrap(
    pieces: Vec<Piece>,
    font: &Font,
    measurer: &dyn Measurer,
    max: f64,
    keep: bool,
) -> Vec<Vec<Piece>> {
    let mut out: Vec<Vec<Piece>> = Vec::new();
    let mut current: Vec<Piece> = Vec::new();
    let mut width = 0.0;
    let measure = |text: &str, style: Style| {
        if text.is_empty() {
            0.0
        } else {
            measurer.width(text, font, style)
        }
    };
    for piece in pieces {
        if let Some(b) = &piece.boxed {
            // One unbreakable piece: it starts a new line when it does not fit, and is never
            // split.
            if width > 0.0 && width + b.width > max {
                out.push(std::mem::take(&mut current));
                width = 0.0;
            }
            width += b.width;
            current.push(piece);
            continue;
        }
        let style = piece.style;
        let link = piece.link.clone();
        let parts = line_breaks(word_pieces(&piece.text));
        for p in 0..parts.len() {
            let mut part: &str = parts[p];
            let core = js_trim(part);
            let lead_len = if core.is_empty() {
                part.len()
            } else {
                part.len() - part.trim_start_matches(is_space).len()
            };
            let mut lead = measure(&part[..lead_len], style);
            let core_width = if core.is_empty() {
                0.0
            } else {
                measure(core, style)
            };
            let trail = if core.is_empty() {
                0.0
            } else {
                measure(&part[lead_len + core.len()..], style)
            };
            let fits = if part.ends_with(SHY) {
                // A soft hyphen fits if its '-' does, or if the rest of the word does.
                let mut k = p;
                while k + 1 < parts.len() && parts[k].ends_with(SHY) {
                    k += 1;
                }
                let joined = parts[p..=k].concat();
                let rest: String = joined
                    .trim_end_matches(is_space)
                    .chars()
                    .filter(|&c| c != SHY)
                    .collect();
                let hyphened = format!("{}-", &part[..part.len() - SHY.len_utf8()]);
                width + measure(&hyphened, style) <= max || width + measure(&rest, style) <= max
            } else {
                width + lead + core_width <= max
            };
            if !fits && width > 0.0 {
                out.push(std::mem::take(&mut current));
                width = 0.0;
                part = &part[lead_len..];
                lead = 0.0;
            }
            if !keep && width == 0.0 && lead + core_width > max {
                let rest = split(part, style, &measure, max, &mut out, &link);
                width += measure(&rest, style);
                current.push(Piece {
                    text: rest,
                    style,
                    boxed: None,
                    link: link.clone(),
                });
                continue;
            }
            current.push(Piece {
                text: part.to_owned(),
                style,
                boxed: None,
                link: link.clone(),
            });
            width += lead + core_width + trail;
        }
    }
    if !current.is_empty() || out.is_empty() {
        out.push(current);
    }
    out
}

/// Splits a piece wider than the whole line between glyphs (`glyph_end`: an emoji sequence, a
/// flag or a character with its marks is one), pushing every full line to `out` and returning
/// the rest. Zero-width glyphs and the glyph after a ZWJ stay attached (upstream's `split`, D901).
fn split(
    part: &str,
    style: Style,
    measure: &dyn Fn(&str, Style) -> f64,
    max: f64,
    out: &mut Vec<Vec<Piece>>,
    link: &Option<Rc<Link>>,
) -> String {
    let mut chunk = String::new();
    let mut chunk_width = 0.0;
    let mut prev = "";
    let mut i = 0;
    while i < part.len() {
        let end = glyph_end(part, i, part.len());
        let ch = &part[i..end];
        let w = measure(ch, style);
        let joined =
            chunk.is_empty() || prev.ends_with(ZWJ) || w == 0.0 || ch.chars().all(is_space);
        if !joined && chunk_width + w > max {
            out.push(vec![Piece {
                text: std::mem::take(&mut chunk),
                style,
                boxed: None,
                link: link.clone(),
            }]);
            chunk_width = 0.0;
        }
        chunk.push_str(ch);
        chunk_width += w;
        prev = ch;
        i = end;
    }
    chunk
}

/// Merges same-style pieces, trims the line ends, resolves soft hyphens and measures the runs.
/// A zero-width space is kept (D646).
fn finish(pieces: Vec<Piece>, broken: bool, font: &Font, measurer: &dyn Measurer) -> Vec<Run> {
    let mut merged: Vec<Piece> = Vec::new();
    for piece in pieces {
        match merged.last_mut() {
            Some(last)
                if last.boxed.is_none()
                    && piece.boxed.is_none()
                    && last.style == piece.style
                    && same_link(&last.link, &piece.link) =>
            {
                last.text.push_str(&piece.text);
            }
            _ => merged.push(piece),
        }
    }
    if let Some(first) = merged.first_mut()
        && first.boxed.is_none()
    {
        first.text = first.text.trim_start_matches(is_space).to_owned();
    }
    if let Some(last) = merged.last_mut()
        && last.boxed.is_none()
    {
        last.text = last.text.trim_end_matches(is_space).to_owned();
        // A soft hyphen at a line break shows as '-'.
        if broken && last.text.ends_with(SHY) {
            last.text.pop();
            last.text.push('-');
        }
    }
    // The shift of the run before; the writer places the text after a box afresh.
    let mut shift = 0.0;
    let mut runs = Vec::new();
    for p in merged {
        if let Some(b) = p.boxed {
            runs.push(Run {
                text: b.text.clone(),
                style: p.style,
                width: b.width,
                inline: Some(b),
                attrs: RunAttrs::default(),
                link: p.link,
            });
            shift = 0.0;
            continue;
        }
        // A zero-width space is kept (D646).
        let text: String = p.text.chars().filter(|&c| c != SHY).collect();
        if text.is_empty() {
            continue;
        }
        let width = measurer.width(&text, font, p.style);
        runs.push(Run {
            link: p.link,
            ..run(text, p.style, width, font.size, shift)
        });
        shift = shift_of(p.style);
    }
    runs
}

/// How far a run in `style` is shifted down from the baseline, in em.
fn shift_of(style: Style) -> f64 {
    if style.has(Style::SUP) {
        -0.4
    } else if style.has(Style::SUB) {
        0.3
    } else {
        0.0
    }
}

/// A measured run: a sub- or superscript one is drawn smaller, and every run is shifted from
/// the shift `from` of the run before to its own (`run`).
fn run(text: String, style: Style, width: f64, size: f64, from: f64) -> Run {
    let shift = shift_of(style);
    let small = style.has(Style::SUB) || style.has(Style::SUP);
    Run {
        attrs: RunAttrs {
            font_size: small.then_some(size / super::SMALLER),
            dy: (shift != from).then_some((shift - from) * size),
        },
        ..Run::text(text, style, width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::TableMeasurer;

    #[test]
    fn decodes_references_as_html_does() {
        assert_eq!(decode_entities("a&#65 b &#x41x"), "aA b Ax");
        assert_eq!(
            decode_entities("&lt x &ampy; &LT; &bogus;"),
            "< x &y; &LT; &bogus;"
        );
        assert_eq!(
            decode_entities("&apos &apos; &#0; &#99999999999"),
            "&apos ' \u{fffd} \u{fffd}"
        );
        assert_eq!(xml_entity_at("&amp", 0), None);
        assert_eq!(xml_entity_at("&ampy;", 0), None);
        assert_eq!(xml_entity_at("&amp;", 0), Some(("&".to_owned(), 5)));
    }

    fn font() -> Font {
        Font {
            family: "arial".into(),
            size: 17.0,
            weight: 400,
        }
    }

    #[test]
    fn plain_label_is_one_run() {
        let b = layout_label("  Dogs ", &font(), f64::INFINITY, &TableMeasurer);
        assert_eq!(b.lines.len(), 1);
        assert_eq!(b.lines[0][0].text, "Dogs");
    }

    #[test]
    fn breaks_tags_and_entities() {
        let b = layout_label(
            "a<br>b  &amp; <b>c</b>\\nd",
            &font(),
            f64::INFINITY,
            &TableMeasurer,
        );
        let texts: Vec<Vec<&str>> = b
            .lines
            .iter()
            .map(|l| l.iter().map(|r| r.text.as_str()).collect())
            .collect();
        // A written `\n` is text here: `label_source` reads it.
        assert_eq!(texts, vec![vec!["a"], vec!["b & ", "c", "\\nd"]]);
        assert_eq!(b.lines[1][1].style, Style::BOLD);
        assert!((b.height - 2.0 * b.line_height).abs() < 1e-9);
    }

    #[test]
    fn non_html_tags_are_text() {
        let b = layout_label("List<T>", &font(), f64::INFINITY, &TableMeasurer);
        assert_eq!(b.lines[0][0].text, "List<T>");
    }
}
