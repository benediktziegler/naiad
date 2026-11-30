// Ported from @mermaid-js/core 13.0.0-alpha.3, `src/text/inline.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Inline spans (`$$…$$` math and `fa:fa-…` icons) of one render.
//!
//! Upstream boxes a span when an extension (`@mermaid-js/plugin-math`, `plugin-icons`)
//! provides it. naiad has the icons extension ([`crate::icons`]), on when the render has icon
//! packs: its label icons become inline boxes. Math is always shown as written. Each feature's
//! spans that no box covers warn once per render: `MATH_NOT_RENDERED` and `ICON_NOT_RENDERED`
//! in SVG output, `ASCII_DROPPED` in text output (which boxes nothing). A diagram's own warning
//! about the same feature (given through [`Inline::warn`]) counts as that feature's warning.

use std::cell::RefCell;
use std::rc::Rc;

use super::measurer::{Font, Measurer};
use crate::error::{Diagnostic, Range};
use crate::icons::{IconNotes, IconPackList};
use crate::svg::Fragment;

/// A feature core knows: its warning in SVG output and in text output.
struct Feature {
    /// The feature's name in `ASCII_DROPPED`.
    name: &'static str,
    /// The SVG warning's code.
    code: &'static str,
    /// The SVG warning's message.
    message: &'static str,
    /// The text output warning's message (code `ASCII_DROPPED`).
    ascii: &'static str,
    /// The feature's next span in `raw` from byte `at`: (start, end).
    find: fn(&str, usize) -> Option<(usize, usize)>,
}

const FEATURES: [Feature; 2] = [
    Feature {
        name: "math",
        code: "MATH_NOT_RENDERED",
        message: "Math ($$…$$) is not rendered without a math extension: the TeX is shown as written.",
        ascii: "Text output has no math ($$…$$): the TeX is shown as written.",
        find: find_math,
    },
    Feature {
        name: "icon",
        code: "ICON_NOT_RENDERED",
        message: "Icons (fa:fa-…) are not rendered without an icons extension: the text is shown as written.",
        ascii: "Text output has no icons (fa:fa-…): the text is shown as written.",
        find: |raw, at| find_icon(raw, at).map(|m| (m.start, m.end)),
    },
];

/// `ASCII_DROPPED`, the text output warning's code.
const ASCII_DROPPED: &str = "ASCII_DROPPED";

/// The first placeholder character: Unicode non-characters, which never occur in interchange
/// text, stand for a label's boxes while it is laid out.
pub const PLACEHOLDER: u32 = 0xfdd0;
/// The most boxes a label has; past it, spans are shown as written.
const MAX_BOXES: usize = 32;
const LIMIT_CODE: &str = "INLINE_LIMIT";
const LIMIT_MESSAGE: &str = "A label has more than 32 inline spans, or a character in U+FDD0–U+FDEF: those spans are shown as written.";

/// An inline box: a span drawn as a node in a label line.
#[derive(Debug, Clone, PartialEq)]
pub struct InlineBox {
    /// The span as written.
    pub text: String,
    /// Its width in px.
    pub width: f64,
    /// Its height in px.
    pub height: f64,
    /// Its baseline below its top, in px.
    pub baseline: f64,
    /// What it draws, its top-left corner at 0, 0.
    pub node: Fragment,
}

/// A label's source with its boxed spans replaced by placeholders, and the boxes.
#[derive(Debug, Clone)]
pub struct Extracted {
    /// The source, each boxed span a placeholder character (U+FDD0 + its index).
    pub source: String,
    /// The boxes, in order.
    pub boxes: Vec<Rc<InlineBox>>,
}

/// The inline spans of one render (upstream's `inlineSpans`): finds the spans of each label,
/// boxes those the icons extension draws, and gives each feature's warning once. Warnings
/// collect here in the order given; the diagram takes them with [`Inline::take`] into its own
/// list.
#[derive(Debug, Default)]
pub struct Inline {
    ascii: bool,
    icons: Option<IconPackList>,
    state: RefCell<State>,
}

#[derive(Debug, Default)]
struct State {
    /// Keys of the warnings given: a feature's name, or the code and message.
    given: Vec<String>,
    /// Features whose spans are shown as written (their warning was given).
    not_drawn: Vec<&'static str>,
    /// Warnings not yet taken.
    warnings: Vec<Diagnostic>,
    /// What the icons extension noted (upstream's scratch).
    notes: IconNotes,
    /// The HTML tags labels dropped (not bold or italic), in the order first seen (D566).
    dropped: Vec<String>,
}

impl PartialEq for Inline {
    /// One render's spans are equal only to themselves.
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Inline {
    /// The spans of an SVG render (`ascii` false) or a text render (`ascii` true).
    pub fn new(ascii: bool) -> Self {
        Self {
            ascii,
            icons: None,
            state: RefCell::default(),
        }
    }

    /// The spans of an SVG render with the icons extension on, drawing from `packs`.
    pub fn with_icons(packs: IconPackList) -> Self {
        Self {
            ascii: false,
            icons: Some(packs),
            state: RefCell::default(),
        }
    }

    /// The render's icon packs, when the icons extension is on.
    pub fn icons(&self) -> Option<&IconPackList> {
        self.icons.as_ref()
    }

    /// Gives `warning` once per render: a feature's warning (its SVG code, or its
    /// `ASCII_DROPPED` message) once per feature, any other once per code and message.
    pub fn warn(&self, warning: Diagnostic) {
        let mut s = self.state.borrow_mut();
        let mut key = format!("{}\n{}", warning.code, warning.message);
        for f in &FEATURES {
            let dropped = warning.code == ASCII_DROPPED && warning.message == f.ascii;
            if dropped || warning.code == f.code {
                if !s.not_drawn.contains(&f.name) {
                    s.not_drawn.push(f.name);
                }
                f.name.clone_into(&mut key);
            }
        }
        if s.given.contains(&key) {
            return;
        }
        s.given.push(key);
        s.warnings.push(warning);
    }

    /// Whether a feature (`"math"` or `"icon"`) is shown as written: its warning was given.
    pub fn not_rendered(&self, feature: &str) -> bool {
        self.state.borrow().not_drawn.contains(&feature)
    }

    /// Runs `f` on the icons extension's notes.
    pub(crate) fn with_notes<T>(&self, f: impl FnOnce(&mut IconNotes) -> T) -> T {
        f(&mut self.state.borrow_mut().notes)
    }

    /// Reads one label's source (upstream's `extract`): boxes each label icon the icons
    /// extension draws, and warns for each feature it has a span of that no box covers.
    /// `None` when the label has no box.
    pub fn extract(&self, raw: &str, font: &Font, _measurer: &dyn Measurer) -> Option<Extracted> {
        let packs = self.icons.as_ref().filter(|_| !self.ascii);
        // Every span the provider found, boxed or not: (start, end).
        let mut spans: Vec<(usize, usize)> = Vec::new();
        let mut boxes: Vec<Rc<InlineBox>> = Vec::new();
        let mut source = String::new();
        if let Some(packs) = packs {
            // The spans that may be boxed: a label holding a placeholder character boxes none.
            let blocked = raw
                .chars()
                .any(|c| (PLACEHOLDER..PLACEHOLDER + MAX_BOXES as u32).contains(&(c as u32)));
            let mut at = 0;
            while let Some(m) = find_icon(raw, at) {
                spans.push((m.start, m.end));
                let boxed = if blocked || boxes.len() == MAX_BOXES {
                    self.warn(Diagnostic::warning(
                        LIMIT_CODE,
                        LIMIT_MESSAGE,
                        Range::default(),
                    ));
                    None
                } else {
                    crate::icons::label_box(self, packs, &raw[m.start..m.end], m, font.size)
                };
                match boxed {
                    Some(mut b) => {
                        source.push_str(&raw[at..m.start]);
                        let ch = char::from_u32(PLACEHOLDER + boxes.len() as u32)
                            .expect("a placeholder is a character");
                        source.push(ch);
                        raw[m.start..m.end].clone_into(&mut b.text);
                        boxes.push(Rc::new(b));
                    }
                    None => source.push_str(&raw[at..m.end]),
                }
                at = m.end;
            }
            source.push_str(&raw[at..]);
        }
        // A feature's span that no provider's span covers is not drawn.
        for f in &FEATURES {
            let mut from = 0;
            while !self.not_rendered(f.name)
                && let Some((start, end)) = (f.find)(raw, from)
            {
                if !spans.iter().any(|&(a, b)| a <= start && end <= b) {
                    let w = if self.ascii {
                        Diagnostic::warning(ASCII_DROPPED, f.ascii, Range::default())
                    } else {
                        Diagnostic::warning(f.code, f.message, Range::default())
                    };
                    self.warn(w);
                }
                from = end;
            }
        }
        (!boxes.is_empty()).then_some(Extracted { source, boxes })
    }

    /// The warnings given since the last call, in order.
    pub fn take(&self) -> Vec<Diagnostic> {
        std::mem::take(&mut self.state.borrow_mut().warnings)
    }

    /// Notes an HTML tag a label dropped (any but `b`, `strong`, `i` and `em`).
    pub fn drop_tag(&self, tag: &str) {
        let mut s = self.state.borrow_mut();
        if !s.dropped.iter().any(|t| t == tag) {
            s.dropped.push(tag.to_owned());
        }
    }

    /// The render's `HTML_DROPPED` warning (upstream's `warnHtmlDropped`, D566), when labels
    /// dropped tags.
    pub fn html_dropped(&self) -> Option<Diagnostic> {
        let s = self.state.borrow();
        if s.dropped.is_empty() {
            return None;
        }
        let link = if s.dropped.iter().any(|t| t == "a") {
            " For a link, use click id \"url\"."
        } else {
            ""
        };
        Some(Diagnostic::warning(
            "HTML_DROPPED",
            format!("Labels do not draw <{}>.{link}", s.dropped.join(">, <")),
            Range::default(),
        ))
    }
}

/// `/\$\$([^]*?)\$\$/g` from byte `at`: two `$$` pairs.
fn find_math(raw: &str, at: usize) -> Option<(usize, usize)> {
    let start = raw[at..].find("$$")? + at;
    let close = raw[start + 2..].find("$$")? + start + 2;
    Some((start, close + 2))
}

/// One match of `/(fa[bdklrs]?):fa-([\w-]+)/`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct IconMatch {
    /// The match's start.
    pub start: usize,
    /// The end of the pack (`fa`, `fab`, …).
    pub prefix_end: usize,
    /// The start of the icon's name (after `:fa-`).
    pub name_start: usize,
    /// The match's end.
    pub end: usize,
}

/// `/(fa[bdklrs]?):fa-([\w-]+)/g` from byte `at`: D296's prefixes, with no left boundary
/// (`sofa:fa-x` matches).
pub(crate) fn find_icon(raw: &str, at: usize) -> Option<IconMatch> {
    let b = raw.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'-';
    let mut p = at;
    while let Some(i) = raw.get(p..).and_then(|r| r.find("fa")).map(|i| i + p) {
        p = i + 1;
        let mut prefix_end = i + 2;
        if b.get(prefix_end).is_some_and(|c| b"bdklrs".contains(c))
            && raw[prefix_end + 1..].starts_with(":fa-")
        {
            prefix_end += 1;
        }
        if !raw[prefix_end..].starts_with(":fa-") {
            continue;
        }
        let name_start = prefix_end + 4;
        let mut end = name_start;
        while b.get(end).is_some_and(|&c| word(c)) {
            end += 1;
        }
        if end > name_start {
            return Some(IconMatch {
                start: i,
                prefix_end,
                name_start,
                end,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::TableMeasurer;

    fn has_icon(s: &str) -> bool {
        find_icon(s, 0).is_some()
    }

    #[test]
    fn finds_spans() {
        assert_eq!(find_math("a $$x$$ b", 0), Some((2, 7)));
        assert!(find_math("$$$$", 0).is_some());
        assert!(find_math("$$$", 0).is_none());
        assert!(find_math("$x$", 0).is_none());
        assert!(has_icon("fa:fa-car"));
        assert!(has_icon("sofa:fa-x"));
        assert!(has_icon("fab:fa-github"));
        assert!(has_icon("fad:fa--"));
        assert!(!has_icon("fax:fa-car"));
        assert!(!has_icon("fa:fa-"));
        assert!(!has_icon("fa:fa-é"));
        assert!(!has_icon(":fa-x"));
        let m = find_icon("x fab:fa-git-hub!", 0).unwrap();
        assert_eq!((m.start, m.prefix_end, m.name_start, m.end), (2, 5, 9, 16));
    }

    #[test]
    fn warns_once_per_feature() {
        let font = Font {
            family: "arial".into(),
            size: 16.0,
            weight: 400,
        };
        let i = Inline::new(false);
        i.extract("$$a$$ fa:fa-x", &font, &TableMeasurer);
        i.extract("$$b$$", &font, &TableMeasurer);
        let w = i.take();
        assert_eq!(
            w.iter().map(|w| w.code.as_str()).collect::<Vec<_>>(),
            ["MATH_NOT_RENDERED", "ICON_NOT_RENDERED"]
        );
        assert!(i.not_rendered("math"));
        let a = Inline::new(true);
        a.warn(Diagnostic::warning(
            "ICON_NOT_RENDERED",
            "own",
            Range::default(),
        ));
        a.extract("fa:fa-x $$m$$", &font, &TableMeasurer);
        let w = a.take();
        assert_eq!(w.len(), 2);
        assert_eq!(w[1].message, FEATURES[0].ascii);
    }
}
