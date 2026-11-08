// Values from @mermaid-js/core 13.0.0-alpha.1, `src/theme/specs/redux-color.ts` and
// `src/theme/vocabulary.ts`, as the upstream theme engine resolves them.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The theme: values diagrams read, and the CSS custom properties the root `<svg>` declares.
//!
//! Upstream draws colours as short aliases (`var(--_pi1)`) and declares each alias on the root
//! as `--_pi1:var(--mermaid-pie1,#f4a8ff)`, so a page can restyle a diagram through
//! `--mermaid-*` variables. Aliases are declared in the order they are first read, each followed
//! by the aliases its fallback refers to.
//!
//! Not ported yet: the theme engine itself (the other named themes, `themeVariables`,
//! derived colours, light/dark style sheets). This module carries the resolved values of the
//! default theme, `redux-color`, for the variables the ported diagrams use.

use std::cell::RefCell;

/// A theme variable: its alias, its kind and its fallback in the default theme.
struct Var {
    name: &'static str,
    alias: &'static str,
    fallback: Fallback,
}

enum Fallback {
    /// A literal CSS value.
    Lit(&'static str),
    /// Another variable's value.
    Ref(&'static str),
    /// A plain number, never declared as a custom property.
    Num(f64),
}

use Fallback::{Lit, Num, Ref};

const fn var(name: &'static str, alias: &'static str, fallback: Fallback) -> Var {
    Var {
        name,
        alias,
        fallback,
    }
}

/// The default theme (`redux-color`) as upstream resolves it.
static REDUX_COLOR: &[Var] = &[
    var("primaryTextColor", "pt", Lit("#28253d")),
    var("textColor", "tx", Ref("primaryTextColor")),
    var(
        "fontFamily",
        "ff",
        Lit("\"Recursive Variable\", arial, sans-serif"),
    ),
    var("pie1", "pi1", Lit("#f4a8ff")),
    var("pie2", "pi2", Lit("#46ecd5")),
    var("pie3", "pi3", Lit("#ffb86a")),
    var("pie4", "pi4", Lit("#dab2ff")),
    var("pie5", "pi5", Lit("#7bf1a8")),
    var("pie6", "pi6", Lit("#c4b4ff")),
    var("pie7", "pi7", Lit("#ffa2a2")),
    var("pie8", "pi8", Lit("#ffdf20")),
    var("pie9", "pi9", Lit("#a3b3ff")),
    var("pie10", "pi10", Lit("#bbf451")),
    var("pie11", "pi11", Lit("#74d4ff")),
    var("pie12", "pi12", Lit("#ffa1ad")),
    var("pieStrokeColor", "pkc", Lit("black")),
    var("pieOuterStrokeColor", "poc", Lit("black")),
    var("pieTitleTextColor", "ptc", Ref("textColor")),
    var("pieSectionTextColor", "psc", Ref("textColor")),
    var("pieLegendTextColor", "plc", Ref("textColor")),
    var("pieTitleTextSize", "pts", Num(25.0)),
    var("pieSectionTextSize", "pss", Num(17.0)),
    var("pieLegendTextSize", "pls", Num(17.0)),
    var("pieStrokeWidth", "pkw", Num(2.0)),
    var("pieOuterStrokeWidth", "pow", Num(2.0)),
    var("pieOpacity", "pop", Num(0.7)),
];

fn lookup(name: &str) -> &'static Var {
    REDUX_COLOR
        .iter()
        .find(|v| v.name == name)
        .unwrap_or_else(|| panic!("theme variable {name} is not ported yet"))
}

/// The theme of one render. Reading a colour declares its alias for [`root_style_text`].
///
/// [`root_style_text`]: Theme::root_style_text
#[derive(Debug, Default)]
pub struct Theme {
    declared: RefCell<Vec<(&'static str, String)>>,
}

impl Theme {
    /// The default theme, `redux-color`.
    pub fn redux_color() -> Self {
        Self::default()
    }

    fn declare(&self, v: &'static Var) {
        if self.declared.borrow().iter().any(|(a, _)| *a == v.alias) {
            return;
        }
        let value = match v.fallback {
            Lit(lit) => lit.to_owned(),
            Ref(other) => format!("var(--_{})", lookup(other).alias),
            Num(_) => return,
        };
        self.declared
            .borrow_mut()
            .push((v.alias, format!("var(--mermaid-{},{value})", v.name)));
        if let Ref(other) = v.fallback {
            self.declare(lookup(other));
        }
    }

    /// A colour, as `var(--_alias)`.
    pub fn color(&self, name: &str) -> String {
        let v = lookup(name);
        self.declare(v);
        format!("var(--_{})", v.alias)
    }

    /// The font family to draw with, as `var(--_ff)`.
    pub fn font(&self) -> String {
        self.color("fontFamily")
    }

    /// A number (a length in px, an opacity).
    pub fn number(&self, name: &str) -> f64 {
        match lookup(name).fallback {
            Num(n) => n,
            _ => panic!("theme variable {name} is not a number"),
        }
    }

    /// The resolved value of a text variable (the font stack to measure with).
    pub fn value(&self, name: &str) -> String {
        match lookup(name).fallback {
            Lit(lit) => lit.to_owned(),
            Ref(other) => self.value(other),
            Num(n) => crate::jsnum::to_string(n),
        }
    }

    /// The alias declarations read so far, as a `style` attribute tail.
    pub fn root_style_text(&self) -> String {
        self.declared
            .borrow()
            .iter()
            .map(|(alias, value)| format!("--_{alias}:{value}"))
            .collect::<Vec<_>>()
            .join(";")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declares_chains_once_in_read_order() {
        let t = Theme::redux_color();
        assert_eq!(t.color("pieTitleTextColor"), "var(--_ptc)");
        t.color("pieLegendTextColor");
        assert_eq!(
            t.root_style_text(),
            "--_ptc:var(--mermaid-pieTitleTextColor,var(--_tx));\
             --_tx:var(--mermaid-textColor,var(--_pt));\
             --_pt:var(--mermaid-primaryTextColor,#28253d);\
             --_plc:var(--mermaid-pieLegendTextColor,var(--_tx))"
        );
        assert_eq!(
            t.value("fontFamily"),
            "\"Recursive Variable\", arial, sans-serif"
        );
    }
}
