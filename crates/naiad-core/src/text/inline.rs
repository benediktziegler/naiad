// Ported from @mermaid-js/core 13.0.0-alpha.3, `src/text/inline.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Inline spans (`$$…$$` math and `fa:fa-…` icons) of one render.
//!
//! Upstream boxes a span when an extension (`@mermaid-js/plugin-math`, `plugin-icons`)
//! provides it. naiad has no extensions, so every span is shown as written, and the render
//! warns once per feature: `MATH_NOT_RENDERED` and `ICON_NOT_RENDERED` in SVG output,
//! `ASCII_DROPPED` in text output. A diagram's own warning about the same feature (given
//! through [`Inline::warn`]) counts as that feature's warning.
//!
//! Not ported: providers and boxes (no extensions), so neither is `INLINE_LIMIT`.

use std::cell::RefCell;

use crate::error::{Diagnostic, Range};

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
}

const MATH: Feature = Feature {
    name: "math",
    code: "MATH_NOT_RENDERED",
    message: "Math ($$…$$) is not rendered without a math extension: the TeX is shown as written.",
    ascii: "Text output has no math ($$…$$): the TeX is shown as written.",
};

const ICON: Feature = Feature {
    name: "icon",
    code: "ICON_NOT_RENDERED",
    message: "Icons (fa:fa-…) are not rendered without an icons extension: the text is shown as written.",
    ascii: "Text output has no icons (fa:fa-…): the text is shown as written.",
};

const FEATURES: [Feature; 2] = [MATH, ICON];

/// `ASCII_DROPPED`, the text output warning's code.
const ASCII_DROPPED: &str = "ASCII_DROPPED";

/// The inline spans of one render (upstream's `inlineSpans` without providers): finds the
/// spans of each label and gives each feature's warning once. Warnings collect here in the
/// order given; the diagram takes them with [`Inline::take`] into its own list.
#[derive(Debug, Default)]
pub struct Inline {
    ascii: bool,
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
}

impl Inline {
    /// The spans of an SVG render (`ascii` false) or a text render (`ascii` true).
    pub fn new(ascii: bool) -> Self {
        Self {
            ascii,
            state: RefCell::default(),
        }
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

    /// Reads one label's source (upstream's `extract`): warns for each feature it has a span
    /// of. No span is boxed, so the label is laid out as written.
    pub fn extract(&self, raw: &str) {
        for f in &FEATURES {
            if self.not_rendered(f.name) {
                continue;
            }
            let found = match f.name {
                "math" => has_math(raw),
                _ => has_icon(raw),
            };
            if found {
                let w = if self.ascii {
                    Diagnostic::warning(ASCII_DROPPED, f.ascii, Range::default())
                } else {
                    Diagnostic::warning(f.code, f.message, Range::default())
                };
                self.warn(w);
            }
        }
    }

    /// The warnings given since the last call, in order.
    pub fn take(&self) -> Vec<Diagnostic> {
        std::mem::take(&mut self.state.borrow_mut().warnings)
    }
}

/// `/\$\$([^]*?)\$\$/`: two `$$` pairs.
fn has_math(raw: &str) -> bool {
    raw.find("$$")
        .is_some_and(|at| raw[at + 2..].contains("$$"))
}

/// `/(fa[bdklrs]?):fa-([\w-]+)/`.
fn has_icon(raw: &str) -> bool {
    let b = raw.as_bytes();
    let mut from = 0;
    while let Some(at) = raw[from..].find(":fa-").map(|i| i + from) {
        from = at + 1;
        let word = b
            .get(at + 4)
            .is_some_and(|&c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-');
        if !word || at < 2 {
            continue;
        }
        let prefix = &b[..at];
        let fa = prefix.ends_with(b"fa")
            || (prefix.len() >= 3
                && prefix[..prefix.len() - 1].ends_with(b"fa")
                && b"bdklrs".contains(&prefix[prefix.len() - 1]));
        if fa {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_spans() {
        assert!(has_math("a $$x$$ b"));
        assert!(has_math("$$$$"));
        assert!(!has_math("$$$"));
        assert!(!has_math("$x$"));
        assert!(has_icon("fa:fa-car"));
        assert!(has_icon("sofa:fa-x"));
        assert!(has_icon("fab:fa-github"));
        assert!(has_icon("fad:fa--"));
        assert!(!has_icon("fax:fa-car"));
        assert!(!has_icon("fa:fa-"));
        assert!(!has_icon("fa:fa-é"));
        assert!(!has_icon(":fa-x"));
    }

    #[test]
    fn warns_once_per_feature() {
        let i = Inline::new(false);
        i.extract("$$a$$ fa:fa-x");
        i.extract("$$b$$");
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
        a.extract("fa:fa-x $$m$$");
        let w = a.take();
        assert_eq!(w.len(), 2);
        assert_eq!(w[1].message, MATH.ascii);
    }
}
