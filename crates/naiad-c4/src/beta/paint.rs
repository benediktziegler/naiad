// Ported from @mermaid-js/diagram-c4 13.0.0-alpha.4, `src/beta/paint.ts` and `src/beta/colour.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! c4-beta's paints: the theme's colours, then the `style` statements of an item's kind and
//! tags, each colour through the colour check. Values the check refuses are drawn in the theme's
//! colour instead, with one `C4_COLOR_INVALID` naming them all.

use std::collections::HashMap;

use naiad_core::svg::check_color;
use naiad_core::theme::color::{composite, contrast_ratio, parse_color};
use naiad_core::{Diagnostic, Range};

use super::build::COLOUR_FORMS;
use super::layout::{LegendOut, LegendTag, legacy_kind};
use super::model::{BetaElement, BetaRelation, BetaStyle, C4BetaModel};
use crate::layout::C4Layout;
use crate::render::{
    BoundaryPaint, C4_COLOR_INVALID, Colours, ElementPaint, LegendPaint, Paints, RelationPaint,
};

/// The least contrast of text on its fill: WCAG 2.1 success criterion 1.4.3, level AA.
const TEXT_CONTRAST: f64 = 4.5;

/// `value` as paint, or `None` when it is not a colour a style may give: a word must be a CSS
/// colour name or `currentColor`; then every value goes through the colour check.
pub(crate) fn style_colour(value: &str) -> Option<String> {
    let word = !value.is_empty()
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-');
    let named = !word || value.eq_ignore_ascii_case("currentColor");
    if named || parse_color(value).is_some() {
        check_color(value)
    } else {
        None
    }
}

const PAINT_KEYS: [&str; 4] = ["fill", "stroke", "color", "line"];

/// A paint key as a style statement said it.
#[derive(Clone)]
struct Said {
    key: &'static str,
    value: String,
    target: String,
    line: usize,
    ast: String,
}

#[derive(Default)]
struct Keys {
    fill: Option<Said>,
    stroke: Option<Said>,
    color: Option<Said>,
    line: Option<Said>,
}

/// Checks style colours, collecting each value it drops once.
#[derive(Default)]
struct StyleColours {
    dropped: Vec<Said>,
}

impl StyleColours {
    fn check(&mut self, said: Option<&Said>) -> Option<String> {
        let said = said?;
        let paint = style_colour(&said.value);
        if paint.is_none()
            && !self
                .dropped
                .iter()
                .any(|d| d.ast == said.ast && d.key == said.key && d.value == said.value)
        {
            self.dropped.push(said.clone());
        }
        paint
    }
}

struct State<'a, 't> {
    model: &'a C4BetaModel,
    styles: HashMap<&'a str, Vec<&'a BetaStyle>>,
    colours: Colours<'t>,
    checker: StyleColours,
}

impl<'a> State<'a, '_> {
    /// The keys the statements for `targets`, in that order, give.
    fn keys_of<'s>(&self, targets: impl IntoIterator<Item = &'s str>) -> Keys {
        let mut keys = Keys::default();
        for target in targets {
            for style in self.styles.get(target).into_iter().flatten() {
                for (key, value) in &style.entries {
                    let Some(&k) = PAINT_KEYS.iter().find(|k| **k == key) else {
                        continue;
                    };
                    let said = Some(Said {
                        key: k,
                        value: value.clone(),
                        target: target.to_owned(),
                        line: style.line,
                        ast: style.ast.clone(),
                    });
                    match k {
                        "fill" => keys.fill = said,
                        "stroke" => keys.stroke = said,
                        "color" => keys.color = said,
                        _ => keys.line = said,
                    }
                }
            }
        }
        keys
    }

    /// A style's colours through the colour check: `stroke` is `fill` when only a `fill` is
    /// given.
    fn colours_of(&mut self, keys: &Keys) -> (Option<String>, Option<String>, Option<String>) {
        let fill = self.checker.check(keys.fill.as_ref());
        let stroke = self
            .checker
            .check(keys.stroke.as_ref())
            .or_else(|| fill.clone());
        let color = self.checker.check(keys.color.as_ref());
        (fill, stroke, color)
    }

    fn theme_rgba(&self, name: &str) -> Option<[f64; 4]> {
        parse_color(&self.colours.theme.value(name))
    }

    /// The text colour on a fill a style gave: the theme's `name` when it reaches
    /// `TEXT_CONTRAST` on that fill, else whichever of the theme's `background` and `textColor`
    /// reads better on it.
    fn text_on(&mut self, fill: Option<&str>, name: &'static str) -> String {
        let given = fill.and_then(parse_color);
        // A translucent fill shows the page through it: the text sits on the two together.
        let page = given
            .filter(|g| g[3] < 1.0)
            .and_then(|_| self.theme_rgba("background"));
        let on = match (given, page) {
            (Some(g), Some(p)) => Some(composite(g, p)),
            (g, _) => g,
        };
        let Some(on) = on else {
            return self.colours.theme(name);
        };
        let ink = |n: &str| {
            self.theme_rgba(n)
                .map_or(f64::INFINITY, |c| contrast_ratio(c, on))
        };
        if ink(name) >= TEXT_CONTRAST {
            return self.colours.theme(name);
        }
        let pick = if ink("background") >= ink("textColor") {
            "background"
        } else {
            "textColor"
        };
        self.colours.theme(pick)
    }

    fn element_at(&self, ast: &str) -> Option<&'a BetaElement> {
        self.model.elements.iter().find(|e| e.ast == ast)
    }

    fn relation_at(&self, ast: &str) -> Option<&'a BetaRelation> {
        self.model.relations.iter().find(|r| r.ast == ast)
    }

    /// The styles an element or boundary takes: its kind's, then each tag's.
    fn element_style(&mut self, ast: &str) -> (Option<String>, Option<String>, Option<String>) {
        let keys = match self.element_at(ast) {
            Some(e) => {
                self.keys_of(std::iter::once(e.kind).chain(e.tags.iter().map(String::as_str)))
            }
            None => Keys::default(),
        };
        self.colours_of(&keys)
    }
}

/// An element kind's text variable and outline variable; an external element's win.
fn themed_vars(kind: &str, external: bool) -> (&'static str, &'static str) {
    if external {
        return ("c4ExternalColor", "c4ExternalBorder");
    }
    match kind {
        "person" => ("c4PersonColor", "c4PersonBorder"),
        "softwareSystem" => ("c4SoftwareSystemColor", "c4SoftwareSystemBorder"),
        "component" => ("c4ComponentColor", "c4ComponentBorder"),
        "infrastructureNode" => ("c4InfrastructureNodeColor", "c4InfrastructureNodeBorder"),
        _ => ("c4ContainerColor", "c4ContainerBorder"),
    }
}

/// The paints `layout`'s items need, and the warning for the style colours it dropped.
pub(crate) fn beta_paints(
    model: &C4BetaModel,
    layout: &C4Layout,
    colours: Colours<'_>,
) -> (Paints, Option<Diagnostic>) {
    let mut styles: HashMap<&str, Vec<&BetaStyle>> = HashMap::new();
    for style in &model.styles {
        styles.entry(style.target.as_str()).or_default().push(style);
    }
    let mut st = State {
        model,
        styles,
        colours,
        checker: StyleColours::default(),
    };
    let mut boundaries = HashMap::new();
    for b in &layout.boundaries {
        let (fill, stroke, color) = st.element_style(&b.ast);
        let frame = st.colours.theme("c4BoundaryColor");
        let header = b.label.is_some() || b.type_.is_some() || b.descr.is_some();
        let text = if header {
            Some(match color {
                Some(c) => c,
                None => st.text_on(fill.as_deref(), "c4BoundaryColor"),
            })
        } else {
            None
        };
        boundaries.insert(
            b.index,
            BoundaryPaint {
                fill: fill.unwrap_or_else(|| "none".to_owned()),
                stroke: stroke.unwrap_or(frame),
                text,
            },
        );
    }
    let mut elements = HashMap::new();
    for e in &layout.elements {
        let element = st
            .element_at(&e.ast)
            .expect("a drawn element is in the model");
        let external = legacy_kind(element).starts_with("external_");
        let (color_var, border_var) = themed_vars(element.kind, external);
        let _ = st.colours.theme(color_var);
        let base_stroke = st.colours.theme(border_var);
        let (fill, stroke, color) = st.element_style(&e.ast);
        let fill_paint = match &fill {
            Some(f) => f.clone(),
            None => st.colours.theme("background"),
        };
        let stroke = stroke.unwrap_or(base_stroke);
        let text = match color {
            Some(c) => c,
            None => st.text_on(fill.as_deref(), color_var),
        };
        elements.insert(
            e.index,
            ElementPaint {
                fill: fill_paint,
                stroke,
                text,
            },
        );
    }
    let mut relations = HashMap::new();
    for r in &layout.relations {
        let line = st.colours.theme("c4RelationColor");
        let tags: Vec<&str> = st
            .relation_at(&r.ast)
            .map(|rel| rel.tags.iter().map(String::as_str).collect())
            .unwrap_or_default();
        let keys = st.keys_of(tags);
        let (_, stroke, color) = st.colours_of(&keys);
        let head = match &stroke {
            Some(s) => s.clone(),
            None => st.colours.theme("textColor"),
        };
        let text = if r.label.is_some() || r.techn.is_some() {
            let bkg = st.colours.theme("background");
            Some((color.unwrap_or_else(|| line.clone()), bkg))
        } else {
            None
        };
        let dash = match keys.line.as_ref().map(|s| s.value.as_str()) {
            Some("dashed") => Some("3"),
            Some("dotted") => Some("2"),
            _ => None,
        };
        relations.insert(
            r.index,
            RelationPaint {
                stroke: stroke.unwrap_or(line),
                head,
                text,
                dash,
            },
        );
    }
    let title = layout
        .title
        .as_ref()
        .map(|_| st.colours.theme("c4TitleColor"));
    let legend = layout.legend.as_ref().map(|l| legend_paints(l, &mut st));
    let warning = (!st.checker.dropped.is_empty()).then(|| {
        let named: Vec<String> = st
            .checker
            .dropped
            .iter()
            .map(|d| {
                format!(
                    "`{}:{}` in `style {}` at line {}",
                    d.key, d.value, d.target, d.line
                )
            })
            .collect();
        Diagnostic::warning(
            C4_COLOR_INVALID,
            format!(
                "Not a colour, so the theme colour is drawn instead ({COLOUR_FORMS}): {}.",
                named.join(", ")
            ),
            Range::default(),
        )
    });
    (
        Paints {
            elements,
            boundaries,
            relations,
            title,
            legend,
        },
        warning,
    )
}

/// A tag row's `key` as a style said it.
fn tag_said(st: &State<'_, '_>, tag: &LegendTag, key: &'static str) -> Option<Said> {
    let value = match key {
        "fill" => tag.fill.clone(),
        _ => tag.stroke.clone(),
    }?;
    let keys = st.keys_of([tag.name.as_str()]);
    let from = match key {
        "fill" => keys.fill,
        _ => keys.stroke,
    };
    let ast = from
        .as_ref()
        .map_or_else(|| tag.ast.clone(), |f| f.ast.clone());
    let line = from.as_ref().map(|f| f.line).unwrap_or_else(|| {
        st.model
            .styles
            .iter()
            .find(|s| s.ast == ast)
            .map_or(0, |s| s.line)
    });
    Some(Said {
        key,
        value,
        target: tag.name.clone(),
        line,
        ast,
    })
}

/// The legend's paints: a kind row takes its kind's colours, or its kind style, as the elements
/// do; a tag row the style's own colours (`stroke` falls back to `fill`, then the text colour).
fn legend_paints(legend: &LegendOut, st: &mut State<'_, '_>) -> LegendPaint {
    let text = st.colours.theme("textColor");
    let mut rows = Vec::new();
    for row in &legend.rows {
        if let (Some(kind), Some(of)) = (&row.kind, row.of) {
            let (_, border_var) = themed_vars(of, kind.starts_with("external_"));
            let (color_var, _) = themed_vars(of, kind.starts_with("external_"));
            let _ = st.colours.theme(color_var);
            let base_stroke = st.colours.theme(border_var);
            let keys = st.keys_of([of]);
            let (fill, stroke, _) = st.colours_of(&keys);
            let fill = match fill {
                Some(f) => f,
                None => st.colours.theme("background"),
            };
            rows.push((fill, stroke.unwrap_or(base_stroke)));
        } else if let Some(tag) = &row.tag {
            let fill_said = tag_said(st, tag, "fill");
            let fill = st.checker.check(fill_said.as_ref());
            let stroke_said = tag_said(st, tag, "stroke");
            let stroke = st.checker.check(stroke_said.as_ref());
            rows.push((
                fill.clone().unwrap_or_else(|| "none".to_owned()),
                stroke.or(fill).unwrap_or_else(|| text.clone()),
            ));
        }
    }
    LegendPaint { text, rows }
}
