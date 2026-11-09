// Ported from @mermaid-js/core 13.0.0-alpha.1, `src/theme/theme.ts` (a render's theme),
// `src/theme/registry.ts` (theme names) and `src/theme/vocabulary.ts` (palettes); the theme
// specs themselves are generated from `src/theme/spec.ts` and `src/theme/specs/*.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The theme: values diagrams read, and the CSS custom properties the root `<svg>` declares.
//!
//! Upstream draws colours and lengths as short aliases (`var(--_pi1)`) and declares each alias
//! on the root as `--_pi1:var(--mermaid-pie1,#f4a8ff)`, so a page can restyle a diagram through
//! `--mermaid-*` variables. Aliases are declared in the order they are first read, each followed
//! by the aliases its fallback refers to. The fallback is the theme's value, the author's
//! `themeVariables` value, or the theme's derivation rule written as CSS over other aliases
//! (`color-mix(in srgb,var(--_p) 85%,black)`), so derived colours follow a page's overrides.
//!
//! A theme is one of the 11 built-in specs (`redux-color` by default), or `auto`: the default
//! theme with `dark` under `prefers-color-scheme: dark`, written as a scoped style sheet.

pub mod color;
#[cfg(test)]
mod conformance;
mod dsl;
mod specs;

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::{Map, Value};

use crate::Diagnostic;
use crate::jsnum::{json_string_prefix, parse_number};
use crate::preprocess::js_trim;
use crate::svg::{check_color, check_filter, check_style, num, split_top_level, style_scope};
use color::{
    Hsl, Rgba, adjust_channels, composite, contrast_ratio, format_color, hsl_to_rgb, invert_color,
    khroma_rgb, luminance, mix_colors, parse_color, rgb_to_hsl, shift_hsl,
};
use dsl::{Expr, Fn, parse_rule};

/// What a theme variable holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Color,
    Length,
    Padding,
    Font,
    Filter,
    Weight,
    Flag,
    Opacity,
}

/// A theme variable: its v12 name, its private alias and its kind.
pub(crate) struct Def {
    name: &'static str,
    alias: &'static str,
    kind: Kind,
}

/// A theme as data: base values, shape tokens, the values a v12 theme hard-codes, rules that
/// replace the shared derivation, and palettes (each entry a rule).
pub(crate) struct Spec {
    name: &'static str,
    dark: bool,
    base: &'static [(&'static str, &'static str)],
    tokens: &'static [(&'static str, &'static str)],
    values: &'static [(&'static str, &'static str)],
    rules: &'static [(&'static str, &'static str)],
    palettes: &'static [(&'static str, &'static [&'static str])],
    dark_mode_palettes: &'static [(&'static str, &'static [&'static str])],
}

/// The themes upstream ships, in its order.
pub const THEME_NAMES: &[&str] = &[
    "redux-color",
    "redux",
    "redux-dark",
    "redux-dark-color",
    "default",
    "dark",
    "forest",
    "neutral",
    "base",
    "neo",
    "neo-dark",
];

/// The theme used when none is set.
pub const DEFAULT_THEME: &str = "redux-color";

/// Palettes: lists of colours a theme carries as data (`PALETTE_VARIABLES`).
const PALETTE_VARIABLES: &[&str] = &[
    "borderColorArray",
    "bkgColorArray",
    "cScale",
    "cScaleInv",
    "cScaleLabel",
];
/// How many numbered names (`cScale0`–`cScale11`) each numbered palette has.
const PALETTE_LIMIT: usize = 12;
/// The longest palette an author may set.
const MAX_PALETTE: usize = 64;

const BLACK: Rgba = [0.0, 0.0, 0.0, 1.0];
const WHITE: Rgba = [255.0, 255.0, 255.0, 1.0];
const AA: f64 = 4.5;

fn def_index(name: &str) -> Option<usize> {
    specs::VARIABLES.binary_search_by(|d| d.name.cmp(name)).ok()
}

/// The variable `name`. Names come from diagram code, never from a diagram source or options,
/// so an unknown one is a bug in naiad.
fn def_of(name: &str) -> usize {
    def_index(name).unwrap_or_else(|| panic!("unknown theme variable {name}"))
}

fn spec_of(name: &str) -> &'static Spec {
    specs::SPECS
        .iter()
        .find(|s| s.name == name)
        .unwrap_or(&specs::SPECS[0])
}

fn lookup<'a>(list: &'a [(&'static str, &'static str)], name: &str) -> Option<&'a str> {
    list.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

/// `^(\d{1,6}(?:\.\d{1,6})?)(?:px)?$`: the number.
fn re_size(v: &str) -> Option<&str> {
    let n = v.strip_suffix("px").unwrap_or(v);
    let digits = |s: &str| (1..=6).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_digit());
    let ok = match n.split_once('.') {
        Some((i, f)) => digits(i) && digits(f),
        None => digits(n),
    };
    ok.then_some(n)
}

/// `^(?:(\d{1,6}(?:\.\d{1,6})?)\s*\*\s*)?padding$`: `Some(None)` for a bare `padding`.
fn re_padding(v: &str) -> Option<Option<f64>> {
    let head = v.strip_suffix("padding")?;
    if head.is_empty() {
        return Some(None);
    }
    let n = head
        .trim_end_matches(crate::preprocess::is_space)
        .strip_suffix('*')?
        .trim_end_matches(crate::preprocess::is_space);
    re_size(n)
        .filter(|s| s.len() == n.len())
        .map(|s| Some(parse_number(s)))
}

/// `^(cScale(?:Inv|Label)?)(0|[1-9]\d?)$`: the palette and the entry.
fn re_slot(name: &str) -> Option<(&'static str, usize)> {
    let (p, rest) = ["cScaleLabel", "cScaleInv", "cScale"]
        .iter()
        .find_map(|p| name.strip_prefix(p).map(|r| (*p, r)))?;
    let b = rest.as_bytes();
    let ok = match b {
        [b'0'] => true,
        [d] | [d, _] if (b'1'..=b'9').contains(d) => b.iter().all(u8::is_ascii_digit),
        _ => false,
    };
    ok.then(|| (p, rest.parse().unwrap_or(0)))
}

const WEIGHTS: &[&str] = &[
    "normal", "bold", "100", "200", "300", "400", "500", "600", "700", "800", "900",
];

/// JavaScript `String(value)` of a JSON value.
fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => crate::jsnum::to_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|x| match x {
                Value::Null => String::new(),
                x => js_string(x),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// An author's value for a variable of `kind`, checked, or `None` when it is not allowed.
fn check_value(kind: Kind, raw: &Value) -> Option<String> {
    let text = match raw {
        Value::Bool(b) => return (kind == Kind::Flag).then(|| b.to_string()),
        Value::Number(_) => {
            if !matches!(
                kind,
                Kind::Length | Kind::Padding | Kind::Weight | Kind::Opacity
            ) {
                return None;
            }
            js_string(raw)
        }
        Value::String(s) => s.clone(),
        _ => return None,
    };
    let v = js_trim(&text);
    match kind {
        Kind::Color => check_color(v),
        Kind::Length => re_size(v).map(|_| v.to_owned()),
        Kind::Padding => (re_size(v).is_some() || re_padding(v).is_some()).then(|| v.to_owned()),
        Kind::Weight => {
            let l = v.to_lowercase();
            WEIGHTS.contains(&l.as_str()).then_some(l)
        }
        Kind::Font => {
            let checked = check_style(&[format!("font-family:{v}")], &mut Vec::new());
            checked.text.str("font-family").map(str::to_owned)
        }
        Kind::Filter => check_filter(v),
        Kind::Flag => {
            let f = v.to_lowercase();
            (f == "true" || f == "false").then_some(f)
        }
        Kind::Opacity => (re_size(v).is_some() && parse_number(v) <= 1.0).then(|| v.to_owned()),
    }
}

fn dropped(name: &str, raw: &Value) -> Diagnostic {
    Diagnostic::warning(
        "THEME_VARIABLE_DROPPED",
        format!(
            "themeVariables.{name} value {} is not allowed and was dropped.",
            json_string_prefix(&js_string(raw), 60)
        ),
        crate::Range::default(),
    )
}

/// What one variable resolves to.
#[derive(Debug, Clone)]
struct Res {
    /// The fallback its alias is declared with.
    css: String,
    /// The literal value.
    lit: String,
    /// A colour's channels, when they can be computed.
    rgba: Option<Rgba>,
    /// The HSL channels an HSL step left, as khroma reads its own `hsl()` strings.
    hsl: Option<Hsl>,
    /// The variables `css` refers to, in order.
    deps: Vec<usize>,
}

impl Res {
    fn text(css: String, lit: String) -> Self {
        Res {
            css,
            lit,
            rgba: None,
            hsl: None,
            deps: Vec::new(),
        }
    }
}

/// The palette overrides of one render, checked, and the theme's own lists.
#[derive(Default)]
struct Palettes {
    spec: Vec<(&'static str, &'static [&'static str])>,
    user: Vec<(&'static str, Vec<String>)>,
    slots: Vec<(String, String)>,
}

impl Palettes {
    fn spec(&self, p: &str) -> Option<&'static [&'static str]> {
        self.spec.iter().find(|(n, _)| *n == p).map(|(_, l)| *l)
    }
    fn user(&self, p: &str) -> Option<&[String]> {
        self.user
            .iter()
            .find(|(n, _)| *n == p)
            .map(|(_, l)| l.as_slice())
    }
    fn slot(&self, key: &str) -> Option<&str> {
        self.slots
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, c)| c.as_str())
    }
    fn len(&self, p: &str) -> usize {
        self.user(p)
            .map(<[String]>::len)
            .or_else(|| self.spec(p).map(<[&str]>::len))
            .unwrap_or(0)
    }
}

/// A palette entry: the palette's index in [`PALETTE_VARIABLES`] and the entry's.
type PaletteEntry = (usize, usize);

/// Resolves every variable of one spec under one set of overrides.
struct Resolver {
    spec: &'static Spec,
    dark_rules: bool,
    overrides: Vec<Option<String>>,
    palettes: Palettes,
    memo: RefCell<Vec<Option<Rc<Res>>>>,
    active: RefCell<Vec<bool>>,
    /// Palette entries resolved so far, by palette (its index in [`PALETTE_VARIABLES`]) and entry.
    slots: RefCell<Vec<(PaletteEntry, Option<Rc<Res>>)>>,
}

impl Resolver {
    fn new(
        spec: &'static Spec,
        dark_rules: bool,
        overrides: Vec<Option<String>>,
        palettes: Palettes,
    ) -> Self {
        let n = specs::VARIABLES.len();
        Resolver {
            spec,
            dark_rules,
            overrides,
            palettes,
            memo: RefCell::new(vec![None; n]),
            active: RefCell::new(vec![false; n]),
            slots: RefCell::new(Vec::new()),
        }
    }

    /// Entry `i` of a palette: the author's numbered override, else the author's list, else
    /// the theme's colour or rule.
    fn slot(&self, p: &'static str, i: usize) -> Option<Rc<Res>> {
        let at = (
            PALETTE_VARIABLES.iter().position(|n| *n == p).unwrap_or(0),
            i,
        );
        if let Some((_, r)) = self.slots.borrow().iter().find(|(k, _)| *k == at) {
            return r.clone();
        }
        let numbered = if self.palettes.slots.is_empty() {
            None
        } else {
            self.palettes.slot(&format!("{p}{i}"))
        };
        let user = numbered.or_else(|| {
            self.palettes
                .user(p)
                .and_then(|l| l.get(i))
                .map(String::as_str)
        });
        let r = match user {
            Some(u) => Some(self.literal(Kind::Color, u)),
            None => self
                .palettes
                .spec(p)
                .and_then(|l| l.get(i))
                .map(|e| self.evaluate(&parse_rule(e))),
        }
        .map(Rc::new);
        self.slots.borrow_mut().push((at, r.clone()));
        r
    }

    fn palette(&self, p: &'static str) -> Vec<Option<Rc<Res>>> {
        (0..self.palettes.len(p)).map(|i| self.slot(p, i)).collect()
    }

    /// The spec's own value, ignoring overrides.
    fn source(&self, name: &str) -> Option<&'static str> {
        let s = self.spec;
        lookup(s.base, name)
            .or_else(|| lookup(s.tokens, name))
            .or_else(|| lookup(s.values, name))
    }

    fn rule(&self, name: &str) -> Option<&'static str> {
        lookup(self.spec.rules, name).or_else(|| {
            lookup(
                if self.dark_rules {
                    specs::DARK_RULES
                } else {
                    specs::LIGHT_RULES
                },
                name,
            )
        })
    }

    fn get(&self, i: usize) -> Rc<Res> {
        if let Some(hit) = &self.memo.borrow()[i] {
            return Rc::clone(hit);
        }
        assert!(
            !self.active.borrow()[i],
            "theme rule cycle through {}",
            specs::VARIABLES[i].name
        );
        self.active.borrow_mut()[i] = true;
        let r = Rc::new(self.compute(i));
        self.active.borrow_mut()[i] = false;
        self.memo.borrow_mut()[i] = Some(Rc::clone(&r));
        r
    }

    fn literal(&self, kind: Kind, text: &str) -> Res {
        if kind == Kind::Padding
            && let Some(m) = re_padding(text)
        {
            let lit = format!("{}*padding", num(m.unwrap_or(1.0)));
            return Res::text(lit.clone(), lit);
        }
        if matches!(kind, Kind::Length | Kind::Padding) {
            let n = re_size(text).map_or(0.0, parse_number);
            return Res::text(num(n) + "px", num(n));
        }
        let mut r = Res::text(text.to_owned(), text.to_owned());
        if kind == Kind::Color {
            r.rgba = parse_color(text);
        }
        r
    }

    fn compute(&self, i: usize) -> Res {
        let kind = specs::VARIABLES[i].kind;
        if let Some(user) = &self.overrides[i] {
            let mut r = self.literal(kind, user);
            // A colour naiad cannot compute (oklch, var()) keeps the theme's for derivation.
            if r.rgba.is_none() && kind == Kind::Color {
                r.rgba = self.spec_value(i).and_then(|s| s.rgba);
            }
            return r;
        }
        let fallback = if kind == Kind::Filter {
            "none"
        } else {
            "currentColor"
        };
        self.spec_value(i)
            .unwrap_or_else(|| Res::text(fallback.into(), fallback.into()))
    }

    fn spec_value(&self, i: usize) -> Option<Res> {
        let d = &specs::VARIABLES[i];
        if let Some(text) = self.source(d.name) {
            return Some(self.literal(d.kind, text));
        }
        self.rule(d.name).map(|r| self.evaluate(&parse_rule(r)))
    }

    fn evaluate(&self, e: &Expr) -> Res {
        match e {
            Expr::Pct(_) => panic!("a percentage is only an argument"),
            Expr::Num(_) => panic!("a plain number is only an argument of adjust or adjustHue"),
            Expr::Lit(text) => self.literal(Kind::Color, text),
            Expr::Ref(name) => {
                let Some(i) = def_index(name) else {
                    if let Some((p, n)) = re_slot(name) {
                        // A palette entry is a literal colour, so a rule over one is too.
                        let r = self.slot(p, n);
                        let lit = r
                            .as_ref()
                            .map_or("currentColor", |r| r.lit.as_str())
                            .to_owned();
                        return Res {
                            css: lit.clone(),
                            lit,
                            rgba: r.as_ref().and_then(|r| r.rgba),
                            hsl: r.as_ref().and_then(|r| r.hsl),
                            deps: Vec::new(),
                        };
                    }
                    assert!(parse_color(name).is_some(), "unknown colour {name}");
                    return self.literal(Kind::Color, name);
                };
                let r = self.get(i);
                Res {
                    css: format!("var(--_{})", specs::VARIABLES[i].alias),
                    lit: r.lit.clone(),
                    rgba: r.rgba,
                    hsl: r.hsl,
                    deps: vec![i],
                }
            }
            Expr::Call(f, args) => self.call(*f, args),
        }
    }

    fn call(&self, f: Fn, args: &[Expr]) -> Res {
        let pct = |x: &Expr| match x {
            Expr::Pct(v) if *v <= 100.0 => *v,
            _ => panic!("{f:?} needs a percentage"),
        };
        match f {
            Fn::Mix => self.mix(
                self.evaluate(&args[0]),
                self.evaluate(&args[1]),
                pct(&args[2]),
            ),
            Fn::Lighten => self.mix(
                self.evaluate(&args[0]),
                self.literal(Kind::Color, "white"),
                pct(&args[1]),
            ),
            Fn::Darken => self.mix(
                self.evaluate(&args[0]),
                self.literal(Kind::Color, "black"),
                pct(&args[1]),
            ),
            Fn::LightenHsl | Fn::DarkenHsl => {
                let a = self.evaluate(&args[0]);
                let d = if f == Fn::LightenHsl {
                    pct(&args[1])
                } else {
                    -pct(&args[1])
                };
                let l = format!("l {} {}", if d < 0.0 { '-' } else { '+' }, num(d.abs()));
                let css = format!("hsl(from {} h s clamp(0, {l}, 100) / alpha)", a.css);
                Self::hsl_step(a, 0.0, d, css)
            }
            Fn::AdjustHue => self.adjust_hue(self.evaluate(&args[0]), &args[1]),
            Fn::IfSet => self.if_set(&args[0], &args[1]),
            Fn::Alpha => {
                let a = self.evaluate(&args[0]);
                let p = pct(&args[1]);
                let rgba = a.rgba.map(|c| mix_colors(c, [0.0; 4], p / 100.0));
                Res {
                    css: format!("color-mix(in srgb,{} {}%,transparent)", a.css, num(p)),
                    lit: rgba.map_or(a.lit, format_color),
                    rgba,
                    hsl: None,
                    deps: a.deps,
                }
            }
            Fn::Invert => Self::invert(self.evaluate(&args[0])),
            Fn::Adjust => {
                let a = self.evaluate(&args[0]);
                let d: Vec<f64> = args[1..]
                    .iter()
                    .map(|x| match x {
                        Expr::Num(v) if v.abs() <= 255.0 => *v,
                        _ => panic!("adjust needs a number from -255 to 255"),
                    })
                    .collect();
                let from = match (a.hsl, a.rgba) {
                    (Some(_), Some(c)) => Some(khroma_rgb(c)),
                    _ => a.rgba,
                };
                let rgba = from.map(|c| adjust_channels(c, d[0], d[1], d[2]));
                let ch = |c: &str, d: f64| {
                    format!(
                        "clamp(0, {c} {} {}, 255)",
                        if d < 0.0 { '-' } else { '+' },
                        num(d.abs())
                    )
                };
                let css = format!(
                    "rgb(from {} {} {} {} / alpha)",
                    a.css,
                    ch("r", d[0]),
                    ch("g", d[1]),
                    ch("b", d[2])
                );
                Res {
                    css,
                    lit: rgba.map_or(a.lit, format_color),
                    rgba,
                    hsl: None,
                    deps: a.deps,
                }
            }
            Fn::Contrast => {
                let on = self.evaluate(&args[0]);
                let bg = self.opaque(on.rgba, None);
                let a = self.evaluate(&args[1]);
                let b = self.evaluate(&args[2]);
                let (Some(bg), Some(ca), Some(cb)) = (bg, a.rgba, b.rgba) else {
                    return a;
                };
                let oa = composite_over(ca, bg);
                let ob = composite_over(cb, bg);
                let ra = contrast_ratio(oa, bg);
                let rb = contrast_ratio(ob, bg);
                let pick = if ra >= AA || ra >= rb { a } else { b };
                Res {
                    css: contrast_css(&on.css, ca, cb, luminance(oa), luminance(ob)),
                    lit: pick.lit,
                    rgba: pick.rgba,
                    hsl: None,
                    deps: on.deps,
                }
            }
        }
    }

    /// An HSL step (khroma's `adjust`, `lighten`, `darken`), from the HSL channels of an
    /// earlier HSL step when there was one.
    fn hsl_step(a: Res, dh: f64, dl: f64, css: String) -> Res {
        let Some(c) = a.rgba else {
            return Res {
                css,
                lit: a.lit,
                rgba: None,
                hsl: None,
                deps: a.deps,
            };
        };
        let hsl = shift_hsl(a.hsl.unwrap_or_else(|| rgb_to_hsl(c)), dh, dl);
        let rgba = hsl_to_rgb(hsl, c[3]);
        Res {
            css,
            lit: format_color(rgba),
            rgba: Some(rgba),
            hsl: Some(hsl),
            deps: a.deps,
        }
    }

    /// khroma's `adjust(c, { h })`.
    fn adjust_hue(&self, a: Res, deg: &Expr) -> Res {
        let h = match deg {
            Expr::Num(v) => *v,
            _ => f64::NAN,
        };
        assert!(h.abs() <= 360.0, "adjustHue needs degrees, ±360");
        if h == 0.0 {
            return a;
        }
        let turn = format!(
            "calc(h {} {})",
            if h < 0.0 { '-' } else { '+' },
            num(h.abs())
        );
        let css = format!("hsl(from {} {turn} s l / alpha)", a.css);
        Self::hsl_step(a, h, 0.0, css)
    }

    /// v12's `this.v || derived`: the author's value, else the theme's derivation.
    fn if_set(&self, v: &Expr, fallback: &Expr) -> Res {
        let Expr::Ref(name) = v else {
            panic!("ifSet needs a variable")
        };
        let set = match (def_index(name), re_slot(name)) {
            (Some(i), _) => self.overrides[i].is_some(),
            (None, Some((p, n))) => {
                self.palettes.slot(name).is_some()
                    || self.palettes.user(p).is_some_and(|l| n < l.len())
            }
            (None, None) => panic!("ifSet needs a variable"),
        };
        if set {
            return self.evaluate(v);
        }
        let b = self.evaluate(fallback);
        if def_index(name).is_none() {
            // A palette entry is literal only, so it has no CSS variable to prefer.
            return b;
        }
        Res {
            css: format!("var(--mermaid-{name},{})", b.css),
            ..b
        }
    }

    fn invert(a: Res) -> Res {
        let from = match (a.hsl, a.rgba) {
            (Some(_), Some(c)) => Some(khroma_rgb(c)),
            _ => a.rgba,
        };
        let rgba = from.map(invert_color);
        Res {
            css: format!(
                "color(from {} srgb calc(1 - r) calc(1 - g) calc(1 - b) / alpha)",
                a.css
            ),
            lit: rgba.map_or(a.lit, format_color),
            rgba,
            hsl: None,
            deps: a.deps,
        }
    }

    fn mix(&self, a: Res, b: Res, p: f64) -> Res {
        let rgba = match (a.rgba, b.rgba) {
            (Some(x), Some(y)) => Some(mix_colors(x, y, 1.0 - p / 100.0)),
            _ => None,
        };
        let mut deps = a.deps;
        deps.extend(b.deps);
        Res {
            css: format!("color-mix(in srgb,{} {}%,{})", a.css, num(100.0 - p), b.css),
            lit: rgba.map_or(a.lit, format_color),
            rgba,
            hsl: None,
            deps,
        }
    }

    /// A colour composited over `under` (default: the background), so contrast is honest.
    fn opaque(&self, c: Option<Rgba>, under: Option<Rgba>) -> Option<Rgba> {
        let c = c?;
        if c[3] >= 1.0 {
            return Some(c);
        }
        let bg = under
            .or_else(|| self.opaque(self.get(def_of("background")).rgba, Some(WHITE)))
            .unwrap_or(WHITE);
        Some(composite(c, bg))
    }
}

fn composite_over(c: Rgba, bg: Rgba) -> Rgba {
    if c[3] >= 1.0 { c } else { composite(c, bg) }
}

/// `Number(n.toFixed(6))` as text: a number for CSS `calc()`.
fn dec(n: f64) -> String {
    crate::jsnum::to_string(parse_number(&to_fixed6(n)))
}

/// JavaScript `n.toFixed(6)`: ties round away from zero, where Rust rounds them to even.
fn to_fixed6(n: f64) -> String {
    // A tie is a decimal ending in 5 at the seventh place, a multiple of 1 / (2^8 * 5^7): as a
    // binary fraction that is a multiple of 2^-8 (scaling by 256 is exact). Anything else
    // rounds the same both ways, without writing out the exact expansion.
    if (n.abs() * 256.0).fract() != 0.0 {
        return format!("{n:.6}");
    }
    let exact = format!("{:.60}", n.abs());
    let (_, frac) = exact.split_once('.').unwrap_or((&exact, ""));
    let tie = frac.len() > 6 && frac[6..].starts_with('5') && frac[7..].bytes().all(|c| c == b'0');
    let m = if tie { n.abs() + 0.5e-6 * 0.5 } else { n.abs() };
    let s = format!("{m:.6}");
    if n < 0.0 { format!("-{s}") } else { s }
}

/// `[r, g, b]` as 0–1 sRGB, and alpha.
fn unit(c: Rgba) -> Rgba {
    [c[0] / 255.0, c[1] / 255.0, c[2] / 255.0, c[3]]
}

/// `contrast(bg, a, b)` as live CSS: the same choice as the computed rule (a unless it misses
/// AA and b reads better), made by the browser on the current value of `bg`.
fn contrast_css(bg: &str, a: Rgba, b: Rgba, la: f64, lb: f64) -> String {
    let ka = la + 0.05;
    let kb = lb + 0.05;
    if la == lb {
        return format_color(a);
    }
    let mid = (ka * kb).sqrt() - 0.05;
    let hi = 4.5 * ka - 0.05;
    let lo = ka / 4.5 - 0.05;
    let above = hi.min(if la < lb { mid } else { f64::INFINITY });
    let below = lo.max(if la > lb { mid } else { f64::NEG_INFINITY });
    const L: &str = "(0.2126*r + 0.7152*g + 0.0722*b)";
    let step = |expr: String| format!("clamp(0,({expr})*1e9,1)");
    let mut checks = Vec::new();
    if above <= 1.0 {
        checks.push(step(format!("{L} - {}", dec(above))));
    }
    if below >= 0.0 {
        checks.push(step(format!("{} - {L}", dec(below))));
    }
    if checks.is_empty() {
        return format_color(b);
    }
    let [ar, ag, ab, aa] = unit(a);
    let [br, bgr, bb, ba] = unit(b);
    let t = format!(
        "color(from {bg} srgb-linear calc(1 - max({})) 0 0)",
        checks.join(",")
    );
    let ch = |x: f64, y: f64| {
        if x == y {
            dec(x)
        } else {
            format!("calc({} + {}*r)", dec(x), dec(y - x))
        }
    };
    let opaque = aa == ba && aa >= 1.0;
    let alpha = if opaque {
        String::new()
    } else {
        format!(" / {}", ch(aa, ba))
    };
    format!(
        "color(from {t} srgb {} {} {}{alpha})",
        ch(ar, br),
        ch(ag, bgr),
        ch(ab, bb)
    )
}

/// The checked `themeVariables` overrides, by variable.
fn check_overrides(
    vars: Option<&Map<String, Value>>,
    warnings: &mut Vec<Diagnostic>,
) -> Vec<Option<String>> {
    let mut out = vec![None; specs::VARIABLES.len()];
    let Some(vars) = vars else {
        return out;
    };
    for (name, raw) in vars {
        let Some(i) = def_index(name) else {
            continue;
        };
        if raw.is_null() || raw.as_str() == Some("") {
            continue;
        }
        match check_value(specs::VARIABLES[i].kind, raw) {
            Some(v) => out[i] = Some(v),
            None => warnings.push(dropped(name, raw)),
        }
    }
    out
}

/// The palette overrides of one render, checked: a whole list is an array or a
/// comma-separated string; `cScale0`–`cScale11`, `cScaleInv<n>` and `cScaleLabel<n>` replace
/// one entry. Any unsafe colour drops that override with a warning.
fn palette_source(
    spec: &'static Spec,
    vars: Option<&Map<String, Value>>,
    dark_mode: bool,
    warnings: &mut Vec<Diagnostic>,
) -> Palettes {
    let mut lists: Vec<(&'static str, &'static [&'static str])> = spec.palettes.to_vec();
    if dark_mode {
        for &(n, l) in spec.dark_mode_palettes {
            match lists.iter_mut().find(|(m, _)| *m == n) {
                Some(slot) => slot.1 = l,
                None => lists.push((n, l)),
            }
        }
    }
    let mut out = Palettes {
        spec: lists,
        ..Palettes::default()
    };
    let Some(vars) = vars else {
        return out;
    };
    for &name in PALETTE_VARIABLES {
        let Some(raw) = vars.get(name).filter(|v| !v.is_null()) else {
            continue;
        };
        let items: Option<Vec<Option<String>>> = match raw {
            Value::Array(a) => Some(a.iter().map(|c| c.as_str().and_then(check_color)).collect()),
            Value::String(s) => {
                split_top_level(s, true).map(|l| l.iter().map(|c| check_color(c)).collect())
            }
            _ => None,
        };
        match items {
            Some(l) if l.len() <= MAX_PALETTE && l.iter().all(Option::is_some) => {
                out.user.push((name, l.into_iter().flatten().collect()));
            }
            _ => warnings.push(dropped(name, raw)),
        }
    }
    let mut numbered = Vec::new();
    for (key, raw) in vars {
        let Some((_, n)) = re_slot(key) else {
            continue;
        };
        if n >= PALETTE_LIMIT || raw.is_null() || raw.as_str() == Some("") {
            continue;
        }
        match raw.as_str().and_then(check_color) {
            Some(c) => numbered.push((key.clone(), c)),
            None => warnings.push(dropped(key, raw)),
        }
    }
    for (key, c) in numbered {
        // An entry the palette has no slot for is accepted and ignored.
        let Some((p, n)) = re_slot(&key) else {
            continue;
        };
        if n < out.len(p) {
            match out.slots.iter_mut().find(|(k, _)| *k == key) {
                Some(slot) => slot.1 = c,
                None => out.slots.push((key, c)),
            }
        }
    }
    out
}

/// A render's theme options: `theme` and `themeVariables` as the config gives them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThemeConfig {
    /// `theme`: a theme name, `auto`, or `None` for the default. An unknown name falls back
    /// to the default with a `THEME_UNAVAILABLE` warning.
    pub theme: Option<String>,
    /// `themeVariables`, in the author's key order. Values a variable does not allow are
    /// dropped with a `THEME_VARIABLE_DROPPED` warning; unknown names are ignored.
    pub variables: Option<Map<String, Value>>,
    /// Warnings of the draw that upstream reports just before the theme's own, such as the
    /// layout's `LAYOUT_UNKNOWN` and `ELK_NOT_INSTALLED`: [`Theme::new`] adds them first.
    pub warnings: Vec<Diagnostic>,
    /// Declare each colour alias with its computed value (`--_pb:#28253d`) rather than as an
    /// overridable CSS expression, and draw `auto` in its light colours only, without a style
    /// sheet: for renderers that know neither `--mermaid-*` overrides, relative colours nor
    /// `prefers-color-scheme`, such as naiad's rasterizer. Not upstream's output.
    pub literal: bool,
}

/// The neo gradient that outlines take: its id and stops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gradient {
    /// The `<linearGradient>` id: the render's style scope and `-gradient`.
    pub id: String,
    /// The first stop's colour.
    pub start: String,
    /// The last stop's colour.
    pub stop: String,
}

/// The theme of one render. Reading a colour or length declares its alias for
/// [`root_style_text`](Theme::root_style_text).
pub struct Theme {
    main: Resolver,
    night: Option<Resolver>,
    dark: bool,
    scope: String,
    used: RefCell<Vec<usize>>,
    palettes: RefCell<Vec<(&'static str, Vec<String>)>>,
    literal: bool,
}

impl std::fmt::Debug for Theme {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Theme")
            .field("name", &self.main.spec.name)
            .field("dark", &self.dark)
            .finish_non_exhaustive()
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::redux_color()
    }
}

impl Theme {
    /// The default theme, `redux-color`, without overrides.
    pub fn redux_color() -> Self {
        Self::new(&ThemeConfig::default(), "mermaid", &mut Vec::new())
    }

    /// The theme `config` asks for, for the render `id` (its gradient's id). Warnings go to
    /// `warnings`: an unknown theme name, and `themeVariables` values that are not allowed.
    pub fn new(config: &ThemeConfig, id: &str, warnings: &mut Vec<Diagnostic>) -> Self {
        warnings.extend(config.warnings.iter().cloned());
        let (name, night) = match config.theme.as_deref() {
            None | Some("") => (DEFAULT_THEME, None),
            Some("auto") => (DEFAULT_THEME, Some("dark")),
            Some(n) if THEME_NAMES.contains(&n) => (n, None),
            Some(n) => {
                let name = if n == "null" { "base" } else { DEFAULT_THEME };
                warnings.push(Diagnostic::warning(
                    "THEME_UNAVAILABLE",
                    format!(
                        "Theme {} is not available; using {name}.",
                        json_string_prefix(n, 40)
                    ),
                    crate::Range::default(),
                ));
                (name, None)
            }
        };
        let spec = spec_of(name);
        let vars = config.variables.as_ref();
        let overrides = check_overrides(vars, warnings);
        let author_dark = vars
            .and_then(|v| v.get("darkMode"))
            .is_some_and(|d| *d == Value::Bool(true) || d.as_str() == Some("true"));
        let dark = spec.dark || author_dark;
        let palettes = palette_source(spec, vars, author_dark, warnings);
        let night = night
            .filter(|_| !config.literal)
            .map(|n| Resolver::new(spec_of(n), true, overrides.clone(), Palettes::default()));
        Theme {
            main: Resolver::new(spec, dark, overrides, palettes),
            night,
            dark,
            scope: style_scope(id),
            used: RefCell::new(Vec::new()),
            palettes: RefCell::new(Vec::new()),
            literal: config.literal,
        }
    }

    /// The theme's name.
    pub fn name(&self) -> &'static str {
        self.main.spec.name
    }

    /// Whether the theme is dark (the spec's, or the author's `darkMode`).
    pub fn dark(&self) -> bool {
        self.dark
    }

    fn reference(&self, name: &str, kind: Option<Kind>) -> String {
        let i = def_of(name);
        let d = &specs::VARIABLES[i];
        if let Some(k) = kind {
            assert!(d.kind == k, "{name} is not a {k:?}");
        }
        let mut used = self.used.borrow_mut();
        if !used.contains(&i) {
            used.push(i);
        }
        format!("var(--_{})", d.alias)
    }

    /// A colour, as `var(--_alias)`.
    pub fn color(&self, name: &str) -> String {
        self.reference(name, Some(Kind::Color))
    }

    /// An outline colour: the gradient when the theme draws one, else [`color`](Self::color).
    pub fn outline(&self, name: &str) -> String {
        match self.gradient_def() {
            Some(g) => format!("url(#{})", g.id),
            None => self.color(name),
        }
    }

    /// Whether the theme draws outlines with a gradient (`useGradient`).
    pub fn gradient(&self) -> bool {
        self.main.get(def_of("useGradient")).lit == "true"
    }

    /// The gradient outlines take, when the theme draws one.
    pub fn gradient_def(&self) -> Option<Gradient> {
        if !self.gradient() {
            return None;
        }
        let stop =
            |name: &str| format!("var(--mermaid-{name},{})", self.main.get(def_of(name)).lit);
        Some(Gradient {
            id: format!("{}-gradient", self.scope),
            start: stop("gradientStart"),
            stop: stop("gradientStop"),
        })
    }

    /// A length, as `var(--_alias)`.
    pub fn length(&self, name: &str) -> String {
        self.reference(name, Some(Kind::Length))
    }

    /// The font family to draw with, as `var(--_ff)`.
    pub fn font(&self) -> String {
        self.reference("fontFamily", None)
    }

    /// A filter, as `var(--_alias)`.
    pub fn filter(&self, name: &str) -> String {
        self.reference(name, Some(Kind::Filter))
    }

    /// A number (a length in px, a padding, an opacity).
    pub fn number(&self, name: &str) -> f64 {
        let i = def_of(name);
        assert!(
            matches!(
                specs::VARIABLES[i].kind,
                Kind::Length | Kind::Padding | Kind::Opacity
            ),
            "{name} is not a length"
        );
        parse_number(&self.main.get(i).lit)
    }

    /// A padding: a multiple of the diagram's `padding` (`2*padding`) or a number.
    pub fn padding(&self, name: &str, padding: f64) -> f64 {
        let i = def_of(name);
        assert!(
            specs::VARIABLES[i].kind == Kind::Padding,
            "{name} is not a padding"
        );
        let lit = &self.main.get(i).lit;
        match re_padding(lit) {
            Some(scale) => scale.unwrap_or(1.0) * padding,
            None => parse_number(lit),
        }
    }

    /// The literal value of a variable (the font stack to measure with).
    pub fn value(&self, name: &str) -> String {
        self.main.get(def_of(name)).lit.clone()
    }

    /// A colour's channels.
    pub fn rgba(&self, name: &str) -> Option<Rgba> {
        self.main.get(def_of(name)).rgba
    }

    /// The text colour to draw on an author's `fill`: `None` when the node text colour reads
    /// well on it, else black or white, whichever contrasts more.
    pub fn ink(&self, fill: &str) -> Option<&'static str> {
        let c = parse_color(fill)?;
        if c[3] < 0.5 {
            return None;
        }
        let bg = self.main.opaque(Some(c), None)?;
        if let Some(text) = self.rgba("nodeTextColor")
            && self
                .main
                .opaque(Some(text), Some(bg))
                .is_some_and(|t| contrast_ratio(t, bg) >= AA)
        {
            return None;
        }
        Some(if contrast_ratio(BLACK, bg) >= contrast_ratio(WHITE, bg) {
            "#000000"
        } else {
            "#ffffff"
        })
    }

    fn palette_name(name: &str) -> &'static str {
        PALETTE_VARIABLES
            .iter()
            .find(|p| **p == name)
            .unwrap_or_else(|| panic!("unknown palette {name}"))
    }

    /// A palette's colours (`borderColorArray`, `cScale`, …); empty when the theme has none.
    pub fn palette(&self, name: &str) -> Vec<String> {
        let p = Self::palette_name(name);
        if let Some((_, l)) = self.palettes.borrow().iter().find(|(n, _)| *n == p) {
            return l.clone();
        }
        let list: Vec<String> = self
            .main
            .palette(p)
            .into_iter()
            .map(|r| {
                r.and_then(|r| check_color(&r.lit))
                    .unwrap_or_else(|| "currentColor".into())
            })
            .collect();
        self.palettes.borrow_mut().push((p, list.clone()));
        list
    }

    /// A palette's colours as channels, where they can be computed.
    pub fn palette_rgba(&self, name: &str) -> Vec<Option<Rgba>> {
        let p = Self::palette_name(name);
        self.main
            .palette(p)
            .into_iter()
            .map(|r| r.and_then(|r| r.rgba))
            .collect()
    }

    /// The alias declarations of the variables in `used`, from `r`, handed to `emit` as the
    /// alias and the variable's name and fallback; with `colours`, only the colours
    /// (`Some(true)`) or only the others (`Some(false)`).
    fn decls(
        r: &Resolver,
        used: &[usize],
        colours: Option<bool>,
        emit: &mut dyn FnMut(&Def, &str),
    ) {
        let mut seen = vec![false; specs::VARIABLES.len()];
        fn visit(
            r: &Resolver,
            i: usize,
            colours: Option<bool>,
            seen: &mut [bool],
            emit: &mut dyn FnMut(&Def, &str),
        ) {
            if seen[i] {
                return;
            }
            seen[i] = true;
            let res = r.get(i);
            let d = &specs::VARIABLES[i];
            if colours.is_none_or(|c| (d.kind == Kind::Color) == c) {
                emit(d, &res.css);
            }
            for &dep in &res.deps {
                visit(r, dep, colours, seen, emit);
            }
        }
        for &i in used {
            visit(r, i, colours, &mut seen, emit);
        }
    }

    /// [`decls`](Self::decls) as `(property, value)` pairs.
    fn decl_pairs(r: &Resolver, used: &[usize], colours: Option<bool>) -> Vec<(String, String)> {
        let mut out = Vec::new();
        Self::decls(r, used, colours, &mut |d, css| {
            out.push((
                format!("--_{}", d.alias),
                format!("var(--mermaid-{},{css})", d.name),
            ));
        });
        out
    }

    /// The alias declarations read so far, as a `style` attribute tail. Under `auto`, the
    /// colours go to the [style sheet](Self::auto_declarations) instead.
    pub fn root_style_text(&self) -> String {
        let used = self.used.borrow();
        let colours = self.night.as_ref().map(|_| false);
        let mut out = String::new();
        if self.literal {
            let mut seen = vec![false; specs::VARIABLES.len()];
            let mut stack: Vec<usize> = used.iter().rev().copied().collect();
            while let Some(i) = stack.pop() {
                if std::mem::replace(&mut seen[i], true) {
                    continue;
                }
                let res = self.main.get(i);
                let d = &specs::VARIABLES[i];
                // A colour's value is computed; anything else may still name other aliases.
                let colour = d.kind == Kind::Color;
                let value = if colour { &res.lit } else { &res.css };
                if !out.is_empty() {
                    out.push(';');
                }
                for part in ["--_", d.alias, ":", value] {
                    out.push_str(part);
                }
                if !colour {
                    stack.extend(res.deps.iter().rev());
                }
            }
            return out;
        }
        Self::decls(&self.main, &used, colours, &mut |d, css| {
            if !out.is_empty() {
                out.push(';');
            }
            for part in ["--_", d.alias, ":var(--mermaid-", d.name, ",", css, ")"] {
                out.push_str(part);
            }
        });
        out
    }

    /// Under `auto`, the colour declarations read so far for light and for dark.
    #[allow(clippy::type_complexity)]
    pub fn auto_declarations(&self) -> Option<(Vec<(String, String)>, Vec<(String, String)>)> {
        let night = self.night.as_ref()?;
        let used = self.used.borrow();
        Some((
            Self::decl_pairs(&self.main, &used, Some(true)),
            Self::decl_pairs(night, &used, Some(true)),
        ))
    }

    /// The render's style scope (`data-p`), the render id made a CSS identifier.
    pub fn scope(&self) -> &str {
        &self.scope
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

    #[test]
    fn literal_declares_computed_colours() {
        for name in THEME_NAMES.iter().chain(&["auto"]) {
            let config = ThemeConfig {
                theme: Some((*name).into()),
                literal: true,
                ..ThemeConfig::default()
            };
            let t = Theme::new(&config, "x", &mut Vec::new());
            for d in specs::VARIABLES {
                if d.kind == Kind::Color {
                    t.color(d.name);
                }
            }
            assert!(t.auto_declarations().is_none(), "{name}");
            let style = t.root_style_text();
            assert!(!style.contains("var("), "{name}: {style}");
            assert!(!style.contains("color("), "{name}: {style}");
            assert!(!style.contains("color-mix("), "{name}: {style}");
        }
        let t = Theme::new(
            &ThemeConfig {
                literal: true,
                ..ThemeConfig::default()
            },
            "x",
            &mut Vec::new(),
        );
        t.color("pieTitleTextColor");
        assert_eq!(t.root_style_text(), "--_ptc:#28253d");
    }

    #[test]
    fn inks_on_fills() {
        let t = Theme::redux_color();
        assert_eq!(t.ink("#f9f"), None);
        assert_eq!(t.ink("#000"), Some("#ffffff"));
        assert_eq!(t.ink("navy"), Some("#ffffff"));
        assert_eq!(t.ink("rgba(0,0,0,0.2)"), None);
    }

    #[test]
    fn resolves_every_variable_of_every_theme() {
        for name in THEME_NAMES.iter().chain(&["auto"]) {
            for dark in [false, true] {
                let mut vars = Map::new();
                vars.insert("darkMode".into(), Value::Bool(dark));
                let config = ThemeConfig {
                    theme: Some((*name).into()),
                    variables: Some(vars),
                    ..ThemeConfig::default()
                };
                let t = Theme::new(&config, "x", &mut Vec::new());
                for d in specs::VARIABLES {
                    t.value(d.name);
                    if d.kind == Kind::Color {
                        t.color(d.name);
                    }
                }
                for p in PALETTE_VARIABLES {
                    t.palette(p);
                }
                t.font();
                assert!(!t.root_style_text().is_empty());
            }
        }
    }

    #[test]
    fn fixes_like_javascript() {
        assert_eq!(to_fixed6(1.0 / 128.0), "0.007813");
        assert_eq!(to_fixed6(-0.000_000_1), "-0.000000");
        assert_eq!(dec(-0.000_000_1), "0");
        assert_eq!(dec(0.5), "0.5");
        assert_eq!(to_fixed6(0.000_000_5), "0.000000");
        assert_eq!(to_fixed6(-0.000_000_5), "-0.000000");
        assert_eq!(to_fixed6(-1.0 / 128.0), "-0.007813");
        assert_eq!(to_fixed6(3.0 / 256.0), "0.011719");
        assert_eq!(to_fixed6(0.123_456_789), "0.123457");
        assert_eq!(to_fixed6(-2.5), "-2.500000");
        assert_eq!(to_fixed6(0.1), "0.100000");
    }
}
