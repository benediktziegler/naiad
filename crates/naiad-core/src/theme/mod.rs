// Ported from @mermaid-js/core 13.0.0-beta.6, `src/theme/theme.ts` (a render's theme),
// `src/theme/registry.ts` (theme names), `src/theme/vocabulary.ts` (palettes) and
// `src/theme/diagram.ts` (theme families); the theme specs themselves are generated from
// `src/theme/spec.ts` and `src/theme/specs/*.ts`, the diagrams' theme tables from each
// plugin's `src/theme/table.ts`.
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
//! A theme is one of the 13 built-in specs (`default` by default), or `auto`: the default
//! theme with `dark` under `prefers-color-scheme: dark`, written as a scoped style sheet.
//!
//! Variables only one diagram reads (`pie1`, `actorBkg`, …) are not core's: each diagram has
//! a theme table ([`tables`]) with its variables, their derivation and their values by theme
//! family (`classic`, `redux`, `neo`, `indigo`), and builds its theme with [`Theme::with_tables`].

pub mod color;
#[cfg(test)]
mod conformance;
mod dsl;
mod specs;
pub mod tables;

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::{Map, Value};

use crate::Diagnostic;
use crate::jsnum::{json_string_prefix, parse_number};
use crate::preprocess::js_trim;
use crate::svg::{
    check_color, check_css_color, check_filter, check_style, num, split_top_level, style_scope,
};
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
    /// A list of colours (a diagram table's palette), read with [`Theme::palette`].
    Palette,
}

/// A theme variable: its v12 name, its private alias and its kind.
#[derive(Debug)]
pub(crate) struct Def {
    name: &'static str,
    alias: &'static str,
    kind: Kind,
}

/// A theme as data: base values, shape tokens, the values a v12 theme hard-codes, rules that
/// replace the shared derivation, and palettes (each entry a rule).
pub(crate) struct Spec {
    name: &'static str,
    /// Its family (`classic`, `redux`, `neo`, `indigo`), which picks a diagram table's family entries.
    family: &'static str,
    dark: bool,
    base: &'static [(&'static str, &'static str)],
    tokens: &'static [(&'static str, &'static str)],
    values: &'static [(&'static str, &'static str)],
    rules: &'static [(&'static str, &'static str)],
    palettes: &'static [(&'static str, &'static [&'static str])],
    dark_mode_palettes: &'static [(&'static str, &'static [&'static str])],
}

type Pairs = &'static [(&'static str, &'static str)];

/// One level of a diagram table's family entry: rules, and values and tokens (which beat every
/// rule, as a spec's own values do).
#[derive(Debug)]
pub(crate) struct Level {
    rules: Pairs,
    values: Pairs,
    tokens: Pairs,
}

/// A diagram table's entry for one theme family: its own level, the level a dark theme of the
/// family adds over it, and the family whose entry it builds on.
#[derive(Debug)]
pub(crate) struct Family {
    name: &'static str,
    fallback: Option<&'static str>,
    own: Level,
    dark: Level,
}

/// A diagram's theme table (upstream's `DiagramThemeTable`, a plugin's `theme`): the variables
/// only it reads, their light and dark derivation, and their entries by theme family. The
/// generated tables are in [`tables`].
#[derive(Debug)]
pub struct DiagramTable {
    /// Its variables, sorted by name.
    vars: &'static [Def],
    /// The `themeVariables` key of its nested section (`packet`), if it has one.
    section: Option<&'static str>,
    /// Each variable the nested section sets, with its key there, in upstream's order.
    nested: Pairs,
    light: Pairs,
    dark: Pairs,
    families: &'static [Family],
}

/// The themes upstream ships, in its order.
pub const THEME_NAMES: &[&str] = &[
    "default",
    "dark",
    "redux-color",
    "redux",
    "redux-dark",
    "redux-dark-color",
    "classic",
    "classic-dark",
    "forest",
    "neutral",
    "base",
    "neo",
    "neo-dark",
];

/// The theme used when none is set (D909).
pub const DEFAULT_THEME: &str = "default";

/// The theme `auto` uses under `prefers-color-scheme: dark` (D909).
const AUTO_DARK_THEME: &str = "dark";

/// Palettes: lists of colours a theme carries as data (`PALETTE_VARIABLES`). The series colours
/// and tints and the chart palette are shared inputs that name no diagram.
const PALETTE_VARIABLES: &[&str] = &[
    "borderColorArray",
    "bkgColorArray",
    "cScale",
    "cScaleInv",
    "cScaleLabel",
    "seriesColorArray",
    "plotColorArray",
    "git",
    "gitInv",
    "gitBranchLabel",
];
/// The series palette, whose entries a theme leaves out read `BASE_SERIES`.
const SERIES: &str = "seriesColorArray";
/// The chart palette, which a theme that leaves it out reads as `BASE_PLOT`.
const PLOT: &str = "plotColorArray";
/// The palettes a theme that leaves them out reads from v12 theme-base's derivation.
const SCALE_PALETTES: &[&str] = &[
    "cScale",
    "cScaleInv",
    "cScaleLabel",
    "git",
    "gitInv",
    "gitBranchLabel",
];
/// How many numbered names (`cScale0`–`cScale11`) each numbered palette has.
const PALETTE_LIMIT: usize = 12;
/// How many numbered names the git palettes have (`git0`–`git7`).
const GIT_PALETTE_LIMIT: usize = 8;
/// The longest palette an author may set.
const MAX_PALETTE: usize = 64;

const BLACK: Rgba = [0.0, 0.0, 0.0, 1.0];
const WHITE: Rgba = [255.0, 255.0, 255.0, 1.0];
const AA: f64 = 4.5;

/// The variables one render knows: core's, then its diagram tables'.
struct Defs {
    tables: Vec<&'static DiagramTable>,
}

impl Defs {
    fn index(&self, name: &str) -> Option<usize> {
        if let Ok(i) = specs::VARIABLES.binary_search_by(|d| d.name.cmp(name)) {
            return Some(i);
        }
        let mut at = specs::VARIABLES.len();
        for t in &self.tables {
            if let Ok(i) = t.vars.binary_search_by(|d| d.name.cmp(name)) {
                return Some(at + i);
            }
            at += t.vars.len();
        }
        None
    }

    /// The variable `name`. Names come from diagram code, never from a diagram source or
    /// options, so an unknown one is a bug in naiad.
    fn of(&self, name: &str) -> usize {
        self.index(name)
            .unwrap_or_else(|| panic!("unknown theme variable {name}"))
    }

    fn get(&self, i: usize) -> &'static Def {
        let mut at = i;
        if at < specs::VARIABLES.len() {
            return &specs::VARIABLES[at];
        }
        at -= specs::VARIABLES.len();
        for t in &self.tables {
            if at < t.vars.len() {
                return &t.vars[at];
            }
            at -= t.vars.len();
        }
        panic!("theme variable {i} out of range")
    }

    fn len(&self) -> usize {
        specs::VARIABLES.len() + self.tables.iter().map(|t| t.vars.len()).sum::<usize>()
    }

    /// Every variable, in index order.
    fn iter(&self) -> impl Iterator<Item = &'static Def> + '_ {
        specs::VARIABLES
            .iter()
            .chain(self.tables.iter().flat_map(|t| t.vars.iter()))
    }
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

/// `(0|[1-9]\d?)$`: a slot number without a leading zero.
fn slot_number(rest: &str) -> Option<usize> {
    let b = rest.as_bytes();
    let ok = match b {
        [b'0'] => true,
        [d] | [d, _] if (b'1'..=b'9').contains(d) => b.iter().all(u8::is_ascii_digit),
        _ => false,
    };
    ok.then(|| rest.parse().unwrap_or(0))
}

/// `name` as one of `palettes` and a slot number: the palette and the entry.
fn slot_of(name: &str, palettes: &[&'static str]) -> Option<(&'static str, usize)> {
    palettes
        .iter()
        .find_map(|p| name.strip_prefix(p).and_then(slot_number).map(|n| (*p, n)))
}

/// `PALETTE_SLOT`, a rule's read of one palette entry (`bkgColorArray2`, `seriesColorArray19`):
/// the palette and the entry.
fn palette_slot(name: &str) -> Option<(&'static str, usize)> {
    slot_of(name, PALETTE_VARIABLES)
}

/// `^(cScale(?:Inv|Label)?|git(?:Inv|BranchLabel)?)(0|[1-9]\d?)$`, v12's numbered palette
/// names: the palette and the entry.
fn re_slot(name: &str) -> Option<(&'static str, usize)> {
    slot_of(name, SCALE_PALETTES)
}

/// How many numbered names `p` has.
fn slot_limit(p: &str) -> usize {
    if p.starts_with('g') {
        GIT_PALETTE_LIMIT
    } else {
        PALETTE_LIMIT
    }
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
        Kind::Color => check_css_color(v),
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
        Kind::Opacity => check_opacity(v),
        // A palette is a list, checked with the palettes (`palette_source`).
        Kind::Palette => None,
    }
}

/// An opacity: a plain number from 0 to 1, or a percentage from 0% to 100%, kept as N/100 to 6
/// decimals so that it still reads 0 to 1 (`checkOpacity`).
fn check_opacity(v: &str) -> Option<String> {
    if let Some(p) = v.strip_suffix('%') {
        let digits = |s: &str, max: usize| {
            (1..=max).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_digit())
        };
        let ok = match p.split_once('.') {
            Some((i, f)) => digits(i, 3) && digits(f, 6),
            None => digits(p, 3),
        };
        if ok {
            let n = parse_number(p);
            return (n <= 100.0).then(|| crate::jsnum::to_string((n * 1e4).round() / 1e6));
        }
    }
    (re_size(v).is_some() && parse_number(v) <= 1.0).then(|| v.to_owned())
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
    /// The luminance partition of a `contrast()` rule, which an outer `contrast()` on the same
    /// background composes with (`contrastCss`).
    contrast: Option<Rc<Plan>>,
}

impl Res {
    fn text(css: String, lit: String) -> Self {
        Res {
            css,
            lit,
            rgba: None,
            hsl: None,
            deps: Vec::new(),
            contrast: None,
        }
    }
}

/// A theme's palette: its entries (each a rule), as the spec writes them or derived.
#[derive(Clone)]
enum List {
    Static(&'static [&'static str]),
    Owned(Vec<String>),
}

impl List {
    fn get(&self, i: usize) -> Option<&str> {
        match self {
            List::Static(l) => l.get(i).copied(),
            List::Owned(l) => l.get(i).map(String::as_str),
        }
    }
    fn len(&self) -> usize {
        match self {
            List::Static(l) => l.len(),
            List::Owned(l) => l.len(),
        }
    }
}

/// The palette overrides of one render, checked, and the theme's own lists.
#[derive(Default)]
struct Palettes {
    spec: Vec<(&'static str, List)>,
    user: Vec<(&'static str, Vec<String>)>,
    slots: Vec<(String, String)>,
}

impl Palettes {
    fn spec(&self, p: &str) -> Option<&List> {
        self.spec.iter().find(|(n, _)| *n == p).map(|(_, l)| l)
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
            .or_else(|| self.spec(p).map(List::len))
            .unwrap_or(0)
    }
}

/// A palette entry: the palette's name and the entry's index.
type PaletteEntry = (&'static str, usize);

/// What the theme writes beyond its spec's base, tokens and values: the diagram tables' family
/// values and tokens, which beat every rule as spec values do, and which variables the spec's
/// rules and the family's rules write (for `inline(v, b)`).
struct Writes {
    /// Family values and tokens, by variable.
    lits: Vec<Option<&'static str>>,
    /// The family rules, by variable.
    rules: Vec<Option<&'static str>>,
}

/// Resolves every variable of one spec under one set of overrides.
struct Resolver {
    spec: &'static Spec,
    defs: Rc<Defs>,
    dark_rules: bool,
    writes: Writes,
    overrides: Rc<Vec<Option<String>>>,
    palettes: Palettes,
    memo: RefCell<Vec<Option<Rc<Res>>>>,
    active: RefCell<Vec<bool>>,
    /// `inline()` reads: each variable as the theme wrote it.
    written: RefCell<Vec<Option<Rc<Res>>>>,
    written_active: RefCell<Vec<bool>>,
    /// Palette entries resolved so far, by palette and entry.
    slots: RefCell<Vec<(PaletteEntry, Option<Rc<Res>>)>>,
}

/// The family entries of `table` that apply under `spec`: the fallback chain from the deepest
/// fallback up to the spec's own family, each level's dark entries over its own when the spec
/// is a dark theme (its trait, not the author's `darkMode`).
fn family_entries(table: &'static DiagramTable, spec: &Spec) -> Vec<&'static Level> {
    let mut chain: Vec<&'static Family> = Vec::new();
    let mut f = Some(spec.family);
    while let Some(name) = f {
        let Some(e) = table.families.iter().find(|e| e.name == name) else {
            break;
        };
        if chain.iter().any(|c| std::ptr::eq(*c, e)) {
            break;
        }
        chain.insert(0, e);
        f = e.fallback;
    }
    let mut out = Vec::new();
    for e in chain {
        out.push(&e.own);
        if spec.dark {
            out.push(&e.dark);
        }
    }
    out
}

/// The most resolvers a thread keeps: a render reads one, or two under `auto`.
const KEPT_RESOLVERS: usize = 16;

/// A kept resolver, under the spec and the diagram tables it resolves.
struct Kept {
    spec: &'static Spec,
    tables: Vec<&'static DiagramTable>,
    resolver: Rc<Resolver>,
}

thread_local! {
    /// The resolvers of recent themes, the last used at the end (see [`Resolver::kept`]).
    static KEPT: RefCell<Vec<Kept>> = const { RefCell::new(Vec::new()) };
}

impl Resolver {
    /// The resolver of `spec` with no overrides, kept between the thread's renders with what it
    /// has resolved, as upstream's `themeParts` keeps its parts: without overrides a theme
    /// derives the same values every time, so a kept one never changes the output. What a
    /// render has read (`Theme::used`) is the render's own.
    fn kept(spec: &'static Spec, tables: &[&'static DiagramTable]) -> Rc<Self> {
        KEPT.with_borrow_mut(|kept| {
            let same = |k: &Kept| {
                std::ptr::eq(k.spec, spec)
                    && k.tables.len() == tables.len()
                    && k.tables
                        .iter()
                        .zip(tables)
                        .all(|(a, b)| std::ptr::eq(*a, *b))
            };
            let entry = if let Some(at) = kept.iter().position(same) {
                kept.remove(at)
            } else {
                if kept.len() >= KEPT_RESOLVERS {
                    kept.remove(0);
                }
                Kept {
                    spec,
                    tables: tables.to_vec(),
                    resolver: Rc::new(Self::plain(spec, tables)),
                }
            };
            let resolver = Rc::clone(&entry.resolver);
            kept.push(entry);
            resolver
        })
    }

    /// A new resolver of `spec` with no overrides.
    fn plain(spec: &'static Spec, tables: &[&'static DiagramTable]) -> Self {
        let defs = Rc::new(Defs {
            tables: tables.to_vec(),
        });
        let palettes = palette_source(spec, None, false, &[], None);
        let overrides = Rc::new(vec![None; defs.len()]);
        Self::new(spec, defs, spec.dark, overrides, palettes)
    }

    fn new(
        spec: &'static Spec,
        defs: Rc<Defs>,
        dark_rules: bool,
        overrides: Rc<Vec<Option<String>>>,
        palettes: Palettes,
    ) -> Self {
        let n = defs.len();
        let mut writes = Writes {
            lits: vec![None; n],
            rules: vec![None; n],
        };
        for &table in &defs.tables {
            for level in family_entries(table, spec) {
                for &(name, rule) in level.rules {
                    if let Some(i) = defs.index(name) {
                        writes.rules[i] = Some(rule);
                    }
                }
                for &(name, v) in level.values.iter().chain(level.tokens) {
                    if let Some(i) = defs.index(name) {
                        writes.lits[i] = Some(v);
                    }
                }
            }
        }
        Resolver {
            spec,
            defs,
            dark_rules,
            writes,
            overrides,
            palettes,
            memo: RefCell::new(vec![None; n]),
            active: RefCell::new(vec![false; n]),
            written: RefCell::new(vec![None; n]),
            written_active: RefCell::new(vec![false; n]),
            slots: RefCell::new(Vec::new()),
        }
    }

    /// Entry `i` of a palette: the author's numbered override, else the author's list, else
    /// the theme's colour or rule, else for the series v12 theme-base's derivation.
    fn slot(&self, p: &'static str, i: usize) -> Option<Rc<Res>> {
        let at = (p, i);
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
                .or_else(|| {
                    (p == SERIES)
                        .then(|| specs::BASE_SERIES.get(i).copied())
                        .flatten()
                })
                .map(|e| self.evaluate(&parse_rule(e))),
        }
        .map(Rc::new);
        self.slots.borrow_mut().push((at, r.clone()));
        r
    }

    /// A rule's read of palette entry `i`, `bkgColorArray2` or `slot()`'s.
    fn entry(&self, p: &'static str, i: usize) -> Res {
        let r = self.slot(p, i);
        // A series entry reads as the theme wrote it, so its CSS follows the base colours as
        // the rule it replaces did.
        if p == SERIES
            && let Some(r) = r
        {
            return (*r).clone();
        }
        // Any other palette entry is a literal colour, so a rule over one is too.
        let lit = r
            .as_ref()
            .map_or("currentColor", |r| r.lit.as_str())
            .to_owned();
        Res {
            css: lit.clone(),
            lit,
            rgba: r.as_ref().and_then(|r| r.rgba),
            hsl: r.as_ref().and_then(|r| r.hsl),
            deps: Vec::new(),
            contrast: None,
        }
    }

    /// The palette a name reads: a shared one itself; a table's `palette` variable its own list,
    /// or, where the author leaves it unset, the shared palette its rule names
    /// (`xyChartPlotColorPalette` reads `plotColorArray`). Else none.
    fn palette_of(&self, p: &'static str) -> Option<&'static str> {
        if let Some(&q) = PALETTE_VARIABLES.iter().find(|n| **n == p) {
            return Some(q);
        }
        let i = self
            .defs
            .index(p)
            .filter(|&i| self.defs.get(i).kind == Kind::Palette)?;
        let reads = if self.palettes.user(p).is_none() {
            self.rule(i)
        } else {
            None
        };
        Some(
            reads
                .and_then(|r| PALETTE_VARIABLES.iter().find(|n| **n == r).copied())
                .unwrap_or(p),
        )
    }

    /// A palette's entries, read as [`palette_of`](Self::palette_of) names.
    fn palette(&self, p: &'static str) -> Vec<Option<Rc<Res>>> {
        let source = self.palette_of(p).unwrap_or(p);
        (0..self.palettes.len(source))
            .map(|i| self.slot(source, i))
            .collect()
    }

    /// A palette's colours, each `currentColor` where it is not a safe colour.
    fn palette_colors(&self, p: &'static str) -> Vec<String> {
        self.palette(p)
            .into_iter()
            .map(|r| {
                r.and_then(|r| check_color(&r.lit))
                    .unwrap_or_else(|| "currentColor".into())
            })
            .collect()
    }

    /// The spec's own value, or a diagram family's, ignoring overrides.
    fn source(&self, i: usize) -> Option<&'static str> {
        let s = self.spec;
        let name = self.defs.get(i).name;
        lookup(s.base, name)
            .or_else(|| lookup(s.tokens, name))
            .or_else(|| lookup(s.values, name))
            .or(self.writes.lits[i])
    }

    /// Whether the theme wrote variable `i`: the spec's base, tokens, values or rules, or a
    /// family entry. A shared or diagram light/dark rule does not count, nor does the author's
    /// override.
    fn is_set(&self, i: usize) -> bool {
        self.source(i).is_some()
            || self.writes.rules[i].is_some()
            || lookup(self.spec.rules, self.defs.get(i).name).is_some()
    }

    /// The rule for variable `i`, by precedence: the diagram family's, the spec's, the diagram
    /// table's dark and light rules, then the shared derivation.
    fn rule(&self, i: usize) -> Option<&'static str> {
        if let Some(r) = self.writes.rules[i] {
            return Some(r);
        }
        let name = self.defs.get(i).name;
        if let Some(r) = lookup(self.spec.rules, name) {
            return Some(r);
        }
        for t in &self.defs.tables {
            if self.dark_rules
                && let Some(r) = lookup(t.dark, name)
            {
                return Some(r);
            }
            if let Some(r) = lookup(t.light, name) {
                return Some(r);
            }
        }
        lookup(
            if self.dark_rules {
                specs::DARK_RULES
            } else {
                specs::LIGHT_RULES
            },
            name,
        )
    }

    fn once(
        &self,
        i: usize,
        memo: &RefCell<Vec<Option<Rc<Res>>>>,
        active: &RefCell<Vec<bool>>,
        f: impl FnOnce() -> Res,
    ) -> Rc<Res> {
        if let Some(hit) = &memo.borrow()[i] {
            return Rc::clone(hit);
        }
        assert!(
            !active.borrow()[i],
            "theme rule cycle through {}",
            self.defs.get(i).name
        );
        active.borrow_mut()[i] = true;
        let r = Rc::new(f());
        active.borrow_mut()[i] = false;
        memo.borrow_mut()[i] = Some(Rc::clone(&r));
        r
    }

    fn get(&self, i: usize) -> Rc<Res> {
        self.once(i, &self.memo, &self.active, || self.compute(i))
    }

    /// Variable `i` as the theme wrote it, for `inline()`: its value or rule, never the
    /// author's override of it. The rule's own references still follow their overrides.
    fn written(&self, i: usize) -> Rc<Res> {
        self.once(i, &self.written, &self.written_active, || {
            self.spec_value(i).unwrap_or_else(|| self.unset(i))
        })
    }

    fn unset(&self, i: usize) -> Res {
        let fallback = if self.defs.get(i).kind == Kind::Filter {
            "none"
        } else {
            "currentColor"
        };
        Res::text(fallback.into(), fallback.into())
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
        let kind = self.defs.get(i).kind;
        if kind == Kind::Palette {
            // A palette has no CSS variable: its value is its colours, comma-separated.
            let lit = self.palette_colors(self.defs.get(i).name).join(",");
            return Res::text(lit.clone(), lit);
        }
        if let Some(user) = &self.overrides[i] {
            let mut r = self.literal(kind, user);
            // A colour naiad cannot compute (oklch, var()) keeps the theme's for derivation.
            if r.rgba.is_none() && kind == Kind::Color {
                r.rgba = self.spec_value(i).and_then(|s| s.rgba);
            }
            return r;
        }
        self.spec_value(i).unwrap_or_else(|| self.unset(i))
    }

    fn spec_value(&self, i: usize) -> Option<Res> {
        if let Some(text) = self.source(i) {
            // A base colour that is not a CSS colour is a rule (`invert(background)`, #797).
            let d = self.defs.get(i);
            if d.kind == Kind::Color
                && lookup(self.spec.base, d.name).is_some()
                && check_color(text).is_none()
            {
                return Some(self.evaluate(&parse_rule(text)));
            }
            return Some(self.literal(d.kind, text));
        }
        self.rule(i).map(|r| self.evaluate(&parse_rule(r)))
    }

    fn evaluate(&self, e: &Expr) -> Res {
        match e {
            Expr::Pct(_) => panic!("a percentage is only an argument"),
            Expr::Num(_) => panic!("a plain number is only an argument of adjust or adjustHue"),
            Expr::Lit(text) => self.literal(Kind::Color, text),
            Expr::Ref(name) => {
                let Some(i) = self.defs.index(name) else {
                    if let Some((p, n)) = palette_slot(name) {
                        return self.entry(p, n);
                    }
                    assert!(parse_color(name).is_some(), "unknown colour {name}");
                    return self.literal(Kind::Color, name);
                };
                let r = self.get(i);
                Res {
                    css: format!("var(--_{})", self.defs.get(i).alias),
                    lit: r.lit.clone(),
                    rgba: r.rgba,
                    hsl: r.hsl,
                    deps: vec![i],
                    contrast: r.contrast.clone(),
                }
            }
            Expr::Call(Fn::Inline, args) => {
                // A shared input as the theme wrote it: its value or rule, CSS included, with no
                // alias of its own. The author's override of the input is not read.
                let Some(i) = (match &args[0] {
                    Expr::Ref(name) => self.defs.index(name),
                    _ => None,
                }) else {
                    panic!("inline needs a variable")
                };
                // `inline(v, b)`: b where the theme did not write v.
                if let Some(b) = args.get(1)
                    && !self.is_set(i)
                {
                    return self.evaluate(b);
                }
                (*self.written(i)).clone()
            }
            Expr::Call(Fn::Slot, args) => {
                // The slot when the palette is non-empty, else the fallback.
                // A table's palette reads its shared one as `palette()` does.
                let p = match &args[0] {
                    Expr::Ref(name) => self
                        .defs
                        .index(name)
                        .map(|i| self.defs.get(i).name)
                        .or_else(|| PALETTE_VARIABLES.iter().copied().find(|p| p == name))
                        .and_then(|n| self.palette_of(n)),
                    _ => None,
                };
                let Some(p) = p else {
                    panic!("slot needs a palette")
                };
                let n = match args[1] {
                    Expr::Num(n) if n >= 0.0 && n.fract() == 0.0 => n as usize,
                    _ => panic!("slot needs a slot number"),
                };
                let filled = self
                    .palettes
                    .user(p)
                    .map(<[String]>::len)
                    .or_else(|| self.palettes.spec(p).map(|l| l.len()))
                    .unwrap_or(0)
                    > 0;
                if filled {
                    self.entry(p, n)
                } else {
                    self.evaluate(&args[2])
                }
            }
            Expr::Call(Fn::Literal, args) => {
                // The computed colour, written as a literal: a hue turn stays byte-identical to
                // the value a theme pinned.
                let a = self.evaluate(&args[0]);
                Res {
                    css: a.lit.clone(),
                    deps: Vec::new(),
                    contrast: None,
                    ..a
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
            Fn::Literal | Fn::Inline | Fn::Slot => unreachable!("evaluated by evaluate"),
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
                    contrast: None,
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
                    contrast: None,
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
                let (css, plan) = contrast_css(
                    &on.css,
                    (1.0, ca, luminance(oa)),
                    (1.0, cb, luminance(ob)),
                    a.contrast.as_deref(),
                    b.contrast.as_deref(),
                );
                let pick = if ra >= AA || ra >= rb { a } else { b };
                Res {
                    css,
                    lit: pick.lit,
                    rgba: pick.rgba,
                    hsl: None,
                    deps: on.deps,
                    contrast: Some(Rc::new(plan)),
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
                contrast: None,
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
            contrast: None,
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
        let i = self.defs.index(name);
        let set = match (i, palette_slot(name)) {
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
        if i.is_none() {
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
            contrast: None,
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
            contrast: None,
        }
    }

    /// A colour composited over `under` (default: the background), so contrast is honest.
    fn opaque(&self, c: Option<Rgba>, under: Option<Rgba>) -> Option<Rgba> {
        let c = c?;
        if c[3] >= 1.0 {
            return Some(c);
        }
        let bg = under
            .or_else(|| self.opaque(self.get(self.defs.of("background")).rgba, Some(WHITE)))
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

/// One piece of a luminance partition: up to background luminance `.0`, the ink `.1`, whose
/// luminance over the background is `.2`.
type Piece = (f64, Rgba, f64);

/// The luminance partition of a `contrast()` rule over the background `bg`.
#[derive(Debug)]
struct Plan {
    bg: String,
    pieces: Vec<Piece>,
}

/// Two partitions of the same background merged into one: where they pick different inks, the
/// first one's ink unless it misses AA and the second reads better (`combine`).
fn combine(xs: &[Piece], ys: &[Piece]) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut push = |lo: f64, hi: f64, p: &Piece| {
        if hi - lo <= 1e-12 {
            return;
        }
        match out.last_mut() {
            Some(prev) if prev.1 == p.1 => prev.0 = hi,
            _ => out.push((hi, p.1, p.2)),
        }
    };
    let (mut i, mut j, mut lo) = (0, 0, 0.0);
    while i < xs.len() && j < ys.len() {
        let x = &xs[i];
        let y = &ys[j];
        let hi = x.0.min(y.0);
        let (la, lb) = (x.2, y.2);
        if la == lb {
            push(lo, hi, x);
        } else {
            let ka = la + 0.05;
            let mid = (ka * (lb + 0.05)).sqrt() - 0.05;
            let b1 = lo.max(hi.min((ka / 4.5 - 0.05).max(if la > lb { mid } else { -1.0 })));
            let b2 = lo.max(hi.min((4.5 * ka - 0.05).min(if la < lb { mid } else { 2.0 })));
            push(lo, b1, x);
            push(b1, b2, y);
            push(b2, hi, x);
        }
        lo = hi;
        if x.0 <= hi {
            i += 1;
        }
        if y.0 <= hi {
            j += 1;
        }
    }
    out
}

/// A partition as CSS: up to three luminance thresholds, one per srgb-linear channel of an
/// inner relative colour, each a 0/1 step; the outer colour sums the inks' differences (`emit`).
fn emit(bg: &str, out: &[Piece]) -> String {
    let n = out.len().saturating_sub(1).min(3);
    if n == 0 {
        return format_color(out[0].1);
    }
    let steps = (0..3)
        .map(|i| {
            if i < n {
                format!(
                    "clamp(0,((0.2126*r + 0.7152*g + 0.0722*b) - {})*1e9,1)",
                    dec(out[i].0)
                )
            } else {
                "0".to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let ch = |k: usize| {
        let div = if k < 3 { 255.0 } else { 1.0 };
        let mut s = dec(out[0].1[k] / div);
        for i in 0..n {
            let d = (out[i + 1].1[k] - out[i].1[k]) / div;
            if d != 0.0 && !d.is_nan() {
                s.push_str(&format!(" + {}*{}", dec(d), ["r", "g", "b"][i]));
            }
        }
        if s.contains(' ') {
            format!("calc({s})")
        } else {
            s
        }
    };
    let alpha = if out.iter().all(|p| p.1[3] >= 1.0) {
        String::new()
    } else {
        format!(" / {}", ch(3))
    };
    format!(
        "color(from color(from {bg} srgb-linear {steps} / 1) srgb {} {} {}{alpha})",
        ch(0),
        ch(1),
        ch(2)
    )
}

/// `contrast(bg, a, b)` as live CSS: the same choice as the computed rule (a unless it misses
/// AA and b reads better), made by the browser on the current value of `bg`. An inner
/// `contrast()` over the same `bg` composes into one partition, so nested rules stay live.
fn contrast_css(
    bg: &str,
    a: Piece,
    b: Piece,
    pa: Option<&Plan>,
    pb: Option<&Plan>,
) -> (String, Plan) {
    let side = |p: Option<&Plan>, own: Piece| match p {
        Some(p) if p.bg == bg => p.pieces.clone(),
        _ => vec![own],
    };
    let pieces = combine(&side(pa, a), &side(pb, b));
    (
        emit(bg, &pieces),
        Plan {
            bg: bg.to_owned(),
            pieces,
        },
    )
}

/// An author's value that sets nothing: absent, `null`, `""` or an empty list.
fn unset(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.is_empty(),
        Some(Value::Array(a)) => a.is_empty(),
        Some(_) => false,
    }
}

/// `themeVariables` with each table's nested section (`themeVariables.packet.startByteColor`)
/// mapped onto its flat names key by key (upstream's `flatten`). A flat name the author set
/// wins; one that is [`unset`] leaves the nested key to apply.
fn flatten<'a>(
    vars: Option<&'a Map<String, Value>>,
    tables: &[&'static DiagramTable],
) -> Option<std::borrow::Cow<'a, Map<String, Value>>> {
    let vars = vars?;
    let mut out = std::borrow::Cow::Borrowed(vars);
    for t in tables {
        let Some(Value::Object(sec)) = t.section.and_then(|s| vars.get(s)) else {
            continue;
        };
        for &(name, key) in t.nested {
            if let Some(v) = sec.get(key)
                && unset(out.get(name))
            {
                out.to_mut().insert(name.to_owned(), v.clone());
            }
        }
    }
    Some(out)
}

/// The checked `themeVariables` overrides, by variable.
fn check_overrides(
    defs: &Defs,
    vars: Option<&Map<String, Value>>,
    warnings: &mut Vec<Diagnostic>,
) -> Vec<Option<String>> {
    let mut out = vec![None; defs.len()];
    let Some(vars) = vars else {
        return out;
    };
    for (name, raw) in vars {
        let Some(i) = defs.index(name) else {
            continue;
        };
        // A palette variable is a list, checked with the palettes (`palette_source`).
        if defs.get(i).kind == Kind::Palette || raw.is_null() || raw.as_str() == Some("") {
            continue;
        }
        match check_value(defs.get(i).kind, raw) {
            Some(v) => out[i] = Some(v),
            None => warnings.push(dropped(name, raw)),
        }
    }
    out
}

/// `lists` with the scale and git palettes it leaves out taken from v12 theme-base's
/// derivation over the base colours. An inverse whose palette the theme writes inverts that
/// palette's slots; the built-in themes write all six, so they read none of these.
fn with_base_scales(lists: &mut Vec<(&'static str, List)>, dark_mode: bool) {
    let has = |lists: &[(&str, List)], p: &str| lists.iter().any(|(n, _)| *n == p);
    if SCALE_PALETTES.iter().all(|p| has(lists, p)) {
        return;
    }
    let mut base: Vec<(&'static str, List)> = specs::BASE_SCALES[usize::from(dark_mode)]
        .iter()
        .map(|&(n, l)| (n, List::Static(l)))
        .collect();
    for (p, inv) in [("cScale", "cScaleInv"), ("git", "gitInv")] {
        if let Some((_, l)) = lists.iter().find(|(n, _)| *n == p) {
            let inverted = List::Owned((0..l.len()).map(|i| format!("invert({p}{i})")).collect());
            set_list(&mut base, inv, inverted);
        }
    }
    for (n, l) in lists.drain(..) {
        set_list(&mut base, n, l);
    }
    *lists = base;
}

fn set_list(lists: &mut Vec<(&'static str, List)>, name: &'static str, list: List) {
    match lists.iter_mut().find(|(m, _)| *m == name) {
        Some(slot) => slot.1 = list,
        None => lists.push((name, list)),
    }
}

/// The palette overrides of one render, checked: a whole list is an array or a
/// comma-separated string; `cScale0`–`cScale11`, `cScaleInv<n>`, `cScaleLabel<n>`,
/// `git0`–`git7`, `gitInv<n>` and `gitBranchLabel<n>` replace one entry. Any unsafe colour
/// drops that override with a warning (when `warnings` is given). `dark_mode` is the author's
/// `themeVariables.darkMode`, not the theme's own trait.
fn palette_source(
    spec: &'static Spec,
    vars: Option<&Map<String, Value>>,
    dark_mode: bool,
    table_palettes: &[&'static str],
    mut warnings: Option<&mut Vec<Diagnostic>>,
) -> Palettes {
    // A theme that leaves the chart palette out reads v12 theme-base's.
    let mut lists: Vec<(&'static str, List)> = vec![(PLOT, List::Static(specs::BASE_PLOT))];
    for &(n, l) in spec.palettes {
        set_list(&mut lists, n, List::Static(l));
    }
    if dark_mode {
        for &(n, l) in spec.dark_mode_palettes {
            set_list(&mut lists, n, List::Static(l));
        }
    }
    with_base_scales(&mut lists, dark_mode);
    let mut out = Palettes {
        spec: lists,
        ..Palettes::default()
    };
    let Some(vars) = vars else {
        return out;
    };
    let mut drop = |name: &str, raw: &Value| {
        if let Some(w) = warnings.as_deref_mut() {
            w.push(dropped(name, raw));
        }
    };
    for &name in PALETTE_VARIABLES.iter().chain(table_palettes) {
        let Some(raw) = vars.get(name).filter(|v| !v.is_null()) else {
            continue;
        };
        let items: Option<Vec<Option<String>>> = match raw {
            Value::Array(a) => Some(
                a.iter()
                    .map(|c| c.as_str().and_then(check_css_color))
                    .collect(),
            ),
            Value::String(s) => {
                split_top_level(s, true).map(|l| l.iter().map(|c| check_css_color(c)).collect())
            }
            _ => None,
        };
        match items {
            Some(l) if l.len() <= MAX_PALETTE && l.iter().all(Option::is_some) => {
                // An empty chart palette is unset, as an empty value is.
                if !l.is_empty() || (name != PLOT && !table_palettes.contains(&name)) {
                    out.user.push((name, l.into_iter().flatten().collect()));
                }
            }
            _ => drop(name, raw),
        }
    }
    let mut numbered = Vec::new();
    for (key, raw) in vars {
        let Some((p, n)) = re_slot(key) else {
            continue;
        };
        if n >= slot_limit(p) || raw.is_null() || raw.as_str() == Some("") {
            continue;
        }
        match raw.as_str().and_then(check_css_color) {
            Some(c) => numbered.push((key.clone(), c)),
            None => drop(key, raw),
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
    /// The render's line-hop style (the root `lineHops` option, D537), which a diagram that
    /// draws edge lines gives its writer with [`Theme::line_hops`].
    pub line_hops: Option<crate::svg::HopStyle>,
    /// The graph layout engine the render's `layout` picks (`compass`, else `layered`), which
    /// graph diagrams lay out with through [`crate::layout::layout_with`]. Text output always
    /// lays out with `layered`.
    pub engine: crate::layout::GraphEngine,
    /// The render's resource limits (the integrator's `limits`, `maxTextSize` and
    /// `maxEdges`): diagram crates hand the edge, node and depth limits to their parsers and
    /// the layout work limit to layouts that count their work ([`Theme::limits`]).
    pub limits: crate::limits::Limits,
    /// The integrator's `securityLevel`, as configured: [`Theme::new`] resolves it after the
    /// theme's own warnings (`SECURITY_LEVEL` for a value v13 does not know), as upstream
    /// resolves it after the theme, and diagrams read [`Theme::security_level`].
    pub security_level: Option<Value>,
    /// The integrator's `linkSchemes`: the URL schemes links may use besides relative ones
    /// (default `http`, `https` and `mailto`), read with [`Theme::link_schemes`].
    pub link_schemes: Option<Vec<String>>,
    /// A text output render (`format: 'ascii'`): inline spans warn `ASCII_DROPPED` rather
    /// than `MATH_NOT_RENDERED` and `ICON_NOT_RENDERED` ([`Theme::inline`]).
    pub text_output: bool,
    /// Upstream's `output.cssVariables: false` (an integrator option): colours, lengths,
    /// fonts, filters and gradient stops are written as their values rather than as
    /// `var(--_alias)`, and the root declares no aliases and `auto` writes no style sheet.
    pub no_css_variables: bool,
    /// The resolved root `markdownAlwaysOn` (D799): every label is read as a markdown string.
    pub markdown_always_on: bool,
    /// The root `curve` (D733): the edge curve of the graph diagrams where neither an edge nor
    /// the diagram's section sets one.
    pub curve: Option<String>,
    /// The render's inline spans, when the caller keeps them (to run the icons extension's
    /// [`post_render`](crate::icons::post_render) after the draw): the theme reads and warns
    /// through these. `None`: the theme makes its own from `text_output`.
    pub inline: Option<std::rc::Rc<crate::text::Inline>>,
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
    main: Rc<Resolver>,
    night: Option<Rc<Resolver>>,
    dark: bool,
    scope: String,
    used: RefCell<Vec<usize>>,
    palettes: RefCell<Vec<(&'static str, Vec<String>)>>,
    literal: bool,
    /// `output.cssVariables` is on: values are read through their aliases.
    vars: bool,
    line_hops: Option<crate::svg::HopStyle>,
    engine: crate::layout::GraphEngine,
    limits: crate::limits::Limits,
    security_level: crate::svg::SecurityLevel,
    link_schemes: Option<Vec<String>>,
    markdown_always_on: bool,
    curve: Option<String>,
    defs: Rc<Defs>,
    inline: std::rc::Rc<crate::text::Inline>,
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
        Self::default_theme()
    }
}

impl Theme {
    /// The default theme, `default`, without overrides.
    pub fn default_theme() -> Self {
        Self::new(&ThemeConfig::default(), "mermaid", &mut Vec::new())
    }

    /// The render's line-hop style, for [`SvgWriter::set_line_hops`](crate::svg::SvgWriter::set_line_hops).
    pub fn line_hops(&self) -> Option<crate::svg::HopStyle> {
        self.line_hops
    }

    /// The graph layout engine the render's `layout` picks.
    pub fn engine(&self) -> &crate::layout::GraphEngine {
        &self.engine
    }

    /// The root `curve` ([`ThemeConfig::curve`]).
    pub fn curve(&self) -> Option<&str> {
        self.curve.as_deref()
    }

    /// The resolved `markdownAlwaysOn` ([`ThemeConfig::markdown_always_on`]).
    pub fn markdown_always_on(&self) -> bool {
        self.markdown_always_on
    }

    /// Upstream's `readLabel` (`text/markdown-warning.ts`): `label` read with
    /// [`label_source`](crate::text::label_source) under the render's `markdownAlwaysOn`,
    /// giving the render one `MARKDOWN_NOT_READ` when it is plain and holds an emphasis pair.
    pub fn read_label(&self, label: &str, markdown: bool) -> crate::text::LabelSource {
        crate::text::read_label(label, markdown, self.markdown_always_on, &self.inline)
    }

    /// The render's resource limits ([`ThemeConfig::limits`]).
    pub fn limits(&self) -> &crate::limits::Limits {
        &self.limits
    }

    /// The render's security level ([`ThemeConfig::security_level`], resolved), for
    /// [`check_url`](crate::svg::check_url) and [`check_image_url`](crate::svg::check_image_url).
    pub fn security_level(&self) -> crate::svg::SecurityLevel {
        self.security_level
    }

    /// The integrator's link schemes ([`ThemeConfig::link_schemes`]), for
    /// [`check_url`](crate::svg::check_url).
    pub fn link_schemes(&self) -> Option<&[String]> {
        self.link_schemes.as_deref()
    }

    /// The theme `config` asks for, for the render `id` (its gradient's id), with core's
    /// variables only. Warnings go to `warnings`: an unknown theme name, and `themeVariables`
    /// values that are not allowed.
    pub fn new(config: &ThemeConfig, id: &str, warnings: &mut Vec<Diagnostic>) -> Self {
        Self::with_tables(config, &[], id, warnings)
    }

    /// [`new`](Self::new) for a diagram: besides core's variables, those of its theme tables
    /// (upstream's `DiagramPlugin.theme`; [`tables`]). Upstream gives a render one table; an
    /// experimental diagram that draws with the variables of several gives them all, and
    /// their variables do not overlap.
    pub fn with_tables(
        config: &ThemeConfig,
        tables: &[&'static DiagramTable],
        id: &str,
        warnings: &mut Vec<Diagnostic>,
    ) -> Self {
        warnings.extend(config.warnings.iter().cloned());
        let (name, night) = match config.theme.as_deref() {
            None | Some("") => (DEFAULT_THEME, None),
            Some("auto") => (DEFAULT_THEME, Some(AUTO_DARK_THEME)),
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
        let night = night.filter(|_| !config.literal).map(spec_of);
        let flat = flatten(config.variables.as_ref(), tables);
        let (main, night) = match flat.as_deref().filter(|vars| !vars.is_empty()) {
            None => (
                Resolver::kept(spec, tables),
                night.map(|n| Resolver::kept(n, tables)),
            ),
            Some(vars) => Self::overridden(spec, night, tables, vars, warnings),
        };
        // Upstream's render context resolves the level right after the theme.
        let security_level =
            crate::svg::resolve_security_level(config.security_level.as_ref(), warnings);
        let inline = config
            .inline
            .clone()
            .unwrap_or_else(|| Rc::new(crate::text::Inline::new(config.text_output)));
        // The labels' inline links are checked with the render's level and schemes.
        inline.set_links(security_level, config.link_schemes.clone());
        Theme {
            defs: Rc::clone(&main.defs),
            dark: main.dark_rules,
            main,
            night,
            scope: style_scope(id),
            used: RefCell::new(Vec::new()),
            palettes: RefCell::new(Vec::new()),
            literal: config.literal,
            vars: !config.no_css_variables,
            line_hops: config.line_hops,
            engine: config.engine.clone(),
            limits: config.limits,
            security_level,
            link_schemes: config.link_schemes.clone(),
            markdown_always_on: config.markdown_always_on,
            curve: config.curve.clone(),
            inline,
        }
    }

    /// The resolvers of `spec`, and of the `night` spec under `auto`, with the author's `vars`.
    fn overridden(
        spec: &'static Spec,
        night: Option<&'static Spec>,
        tables: &[&'static DiagramTable],
        vars: &Map<String, Value>,
        warnings: &mut Vec<Diagnostic>,
    ) -> (Rc<Resolver>, Option<Rc<Resolver>>) {
        let defs = Rc::new(Defs {
            tables: tables.to_vec(),
        });
        let vars = Some(vars);
        let overrides = Rc::new(check_overrides(&defs, vars, warnings));
        let author_dark = vars
            .and_then(|v| v.get("darkMode"))
            .is_some_and(|d| *d == Value::Bool(true) || d.as_str() == Some("true"));
        let dark = spec.dark || author_dark;
        let table_palettes: Vec<&'static str> = defs
            .iter()
            .filter(|d| d.kind == Kind::Palette)
            .map(|d| d.name)
            .collect();
        let palettes = palette_source(spec, vars, author_dark, &table_palettes, Some(warnings));
        // The dark spec's own palettes, so a series slot read follows it there.
        let night = night.map(|s| {
            let p = palette_source(s, vars, author_dark, &table_palettes, None);
            Rc::new(Resolver::new(
                s,
                Rc::clone(&defs),
                true,
                Rc::clone(&overrides),
                p,
            ))
        });
        let main = Rc::new(Resolver::new(spec, defs, dark, overrides, palettes));
        (main, night)
    }

    /// The render's inline spans: labels laid out with them warn
    /// `MATH_NOT_RENDERED` and `ICON_NOT_RENDERED` once each (`ASCII_DROPPED` in text output);
    /// the diagram takes the warnings
    /// with [`Inline::take`](crate::text::Inline::take).
    pub fn inline(&self) -> &crate::text::Inline {
        &self.inline
    }

    /// The icon `name` fitted into a `size` square (upstream's `RenderContext.icon`), through
    /// the icons extension: [`Glyph::None`](crate::icons::Glyph::None) when the render has no
    /// icon packs.
    pub fn icon(
        &self,
        name: &str,
        size: f64,
        fallback: Option<&str>,
        paint: Option<&str>,
    ) -> crate::icons::Glyph {
        crate::icons::glyph(&self.inline, name, size, fallback, paint)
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
        let i = self.defs.of(name);
        let d = self.defs.get(i);
        if let Some(k) = kind {
            assert!(d.kind == k, "{name} is not a {k:?}");
        }
        let mut used = self.used.borrow_mut();
        if !used.contains(&i) {
            used.push(i);
        }
        format!("var(--_{})", d.alias)
    }

    /// A variable's value when `output.cssVariables` is off, else `var(--_alias)`.
    fn value_or_reference(&self, name: &str, kind: Option<Kind>) -> String {
        if self.vars {
            return self.reference(name, kind);
        }
        let i = self.defs.of(name);
        if let Some(k) = kind {
            assert!(self.defs.get(i).kind == k, "{name} is not a {k:?}");
        }
        self.main.get(i).lit.clone()
    }

    /// A colour, as `var(--_alias)` (its value when `output.cssVariables` is off).
    pub fn color(&self, name: &str) -> String {
        self.value_or_reference(name, Some(Kind::Color))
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
        self.main.get(self.defs.of("useGradient")).lit == "true"
    }

    /// The gradient outlines take, when the theme draws one.
    pub fn gradient_def(&self) -> Option<Gradient> {
        if !self.gradient() {
            return None;
        }
        let stop = |name: &str| {
            let lit = &self.main.get(self.defs.of(name)).lit;
            if self.vars {
                format!("var(--mermaid-{name},{lit})")
            } else {
                lit.clone()
            }
        };
        Some(Gradient {
            id: format!("{}-gradient", self.scope),
            start: stop("gradientStart"),
            stop: stop("gradientStop"),
        })
    }

    /// A length, as `var(--_alias)` (its number when `output.cssVariables` is off).
    pub fn length(&self, name: &str) -> String {
        let v = self.value_or_reference(name, Some(Kind::Length));
        if self.vars {
            v
        } else {
            crate::jsnum::to_string(parse_number(&v))
        }
    }

    /// The font family to draw with, as `var(--_ff)` (its value when `output.cssVariables`
    /// is off).
    pub fn font(&self) -> String {
        self.value_or_reference("fontFamily", None)
    }

    /// Font variable `name` (upstream's `font(name)`), as `var(--_alias)` (its value when
    /// `output.cssVariables` is off).
    pub fn font_named(&self, name: &str) -> String {
        self.value_or_reference(name, None)
    }

    /// A filter, as `var(--_alias)` (its value when `output.cssVariables` is off).
    pub fn filter(&self, name: &str) -> String {
        self.value_or_reference(name, Some(Kind::Filter))
    }

    /// A number (a length in px, a padding, an opacity).
    pub fn number(&self, name: &str) -> f64 {
        let i = self.defs.of(name);
        assert!(
            matches!(
                self.defs.get(i).kind,
                Kind::Length | Kind::Padding | Kind::Opacity
            ),
            "{name} is not a length"
        );
        parse_number(&self.main.get(i).lit)
    }

    /// A padding: a multiple of the diagram's `padding` (`2*padding`) or a number.
    pub fn padding(&self, name: &str, padding: f64) -> f64 {
        let i = self.defs.of(name);
        assert!(
            self.defs.get(i).kind == Kind::Padding,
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
        self.main.get(self.defs.of(name)).lit.clone()
    }

    /// A colour's channels.
    pub fn rgba(&self, name: &str) -> Option<Rgba> {
        self.main.get(self.defs.of(name)).rgba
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

    /// A core palette, or a palette variable of the diagram's tables. Names come from
    /// diagram code, so an unknown one is a bug in naiad.
    fn palette_name(&self, name: &str) -> &'static str {
        if let Some(p) = PALETTE_VARIABLES.iter().find(|p| **p == name) {
            return p;
        }
        match self.defs.index(name).map(|i| self.defs.get(i)) {
            Some(d) if d.kind == Kind::Palette => d.name,
            _ => panic!("unknown palette {name}"),
        }
    }

    /// A palette's colours (`borderColorArray`, `cScale`, …); empty when the theme has none.
    pub fn palette(&self, name: &str) -> Vec<String> {
        let p = self.palette_name(name);
        if let Some((_, l)) = self.palettes.borrow().iter().find(|(n, _)| *n == p) {
            return l.clone();
        }
        let list = self.main.palette_colors(p);
        self.palettes.borrow_mut().push((p, list.clone()));
        list
    }

    /// A palette's colours as channels, where they can be computed.
    pub fn palette_rgba(&self, name: &str) -> Vec<Option<Rgba>> {
        let p = self.palette_name(name);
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
        let mut seen = vec![false; r.defs.len()];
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
            let d = r.defs.get(i);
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
        if !self.vars {
            return String::new();
        }
        let used = self.used.borrow();
        let colours = self.night.as_ref().map(|_| false);
        let mut out = String::new();
        if self.literal {
            let mut seen = vec![false; self.defs.len()];
            let mut stack: Vec<usize> = used.iter().rev().copied().collect();
            while let Some(i) = stack.pop() {
                if std::mem::replace(&mut seen[i], true) {
                    continue;
                }
                let res = self.main.get(i);
                let d = self.defs.get(i);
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
        let night = self.night.as_ref().filter(|_| self.vars)?;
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

    /// Every diagram table: their variables do not overlap.
    const ALL: [&DiagramTable; 8] = [
        &tables::PIE,
        &tables::SEQUENCE,
        &tables::CLASS,
        &tables::STATE,
        &tables::ER,
        &tables::JOURNEY,
        &tables::TIMELINE,
        &tables::QUADRANT,
    ];

    /// A render's theme does not depend on the renders before it: with more themes than a
    /// thread keeps, in two orders, each writes what a thread's first render writes.
    #[test]
    fn kept_resolvers_do_not_change_the_output() {
        let write = |name: &str, table: &'static DiagramTable| {
            let config = ThemeConfig {
                theme: Some(name.into()),
                ..ThemeConfig::default()
            };
            let t = Theme::with_tables(&config, &[table], "mermaid", &mut Vec::new());
            for d in t.defs.iter().filter(|d| d.kind == Kind::Color) {
                t.color(d.name);
            }
            let palettes: Vec<_> = PALETTE_VARIABLES.iter().map(|p| t.palette(p)).collect();
            (t.root_style_text(), t.auto_declarations(), palettes)
        };
        let cases: Vec<_> = THEME_NAMES
            .iter()
            .copied()
            .chain(["auto"])
            .flat_map(|n| ALL.map(|t| (n, t)))
            .collect();
        assert!(cases.len() > KEPT_RESOLVERS);
        let fresh: Vec<_> = cases
            .iter()
            .map(|(n, t)| {
                KEPT.take();
                write(n, t)
            })
            .collect();
        for (i, (n, t)) in cases.iter().enumerate() {
            assert_eq!(write(n, t), fresh[i], "{n}");
            assert_eq!(write(n, t), fresh[i], "{n}, kept");
        }
        for (i, (n, t)) in cases.iter().enumerate().rev() {
            assert_eq!(write(n, t), fresh[i], "{n}, reversed");
        }
        KEPT.with_borrow(|k| assert_eq!(k.len(), KEPT_RESOLVERS));
    }

    /// The author's `themeVariables` stay in their own render.
    #[test]
    fn overrides_are_not_kept() {
        let plain = || Theme::default_theme().value("primaryColor");
        let before = plain();
        let config = ThemeConfig {
            variables: Some(Map::from_iter([("primaryColor".into(), "#123456".into())])),
            ..ThemeConfig::default()
        };
        let own = Theme::new(&config, "mermaid", &mut Vec::new());
        assert_eq!(own.value("primaryColor"), "#123456");
        assert_eq!(plain(), before);
    }

    #[test]
    fn declares_chains_once_in_read_order() {
        let t = Theme::with_tables(
            &ThemeConfig::default(),
            &[&tables::PIE],
            "mermaid",
            &mut Vec::new(),
        );
        assert_eq!(t.color("pieTitleTextColor"), "var(--_ptc)");
        t.color("pieLegendTextColor");
        assert_eq!(
            t.root_style_text(),
            "--_ptc:var(--mermaid-pieTitleTextColor,var(--_tx));\
             --_tx:var(--mermaid-textColor,var(--_pt));\
             --_pt:var(--mermaid-primaryTextColor,#1f2240);\
             --_plc:var(--mermaid-pieLegendTextColor,var(--_tx))"
        );
        assert_eq!(
            t.value("fontFamily"),
            "Arimo, Arial, \"Liberation Sans\", Helvetica, sans-serif"
        );
    }

    /// Each diagram loads only its own table, so its rules must resolve without the others.
    #[test]
    fn each_table_resolves_on_its_own() {
        for table in ALL {
            for name in THEME_NAMES.iter().chain(&["auto"]) {
                for literal in [false, true] {
                    let config = ThemeConfig {
                        theme: Some((*name).into()),
                        literal,
                        ..ThemeConfig::default()
                    };
                    let t = Theme::with_tables(&config, &[table], "x", &mut Vec::new());
                    for d in table.vars {
                        if d.kind == Kind::Color {
                            t.color(d.name);
                        } else {
                            t.value(d.name);
                        }
                    }
                    t.root_style_text();
                }
            }
        }
    }

    #[test]
    fn literal_declares_computed_colours() {
        for name in THEME_NAMES.iter().chain(&["auto"]) {
            let config = ThemeConfig {
                theme: Some((*name).into()),
                literal: true,
                ..ThemeConfig::default()
            };
            let t = Theme::with_tables(&config, &ALL, "x", &mut Vec::new());
            for d in t.defs.iter() {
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
        let t = Theme::with_tables(
            &ThemeConfig {
                literal: true,
                ..ThemeConfig::default()
            },
            &[&tables::PIE],
            "x",
            &mut Vec::new(),
        );
        t.color("pieTitleTextColor");
        assert_eq!(t.root_style_text(), "--_ptc:#1f2240");
    }

    #[test]
    fn inks_on_fills() {
        let t = Theme::default_theme();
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
                let t = Theme::with_tables(&config, &ALL, "x", &mut Vec::new());
                for d in t.defs.iter() {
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
