// Draws what mermaid 12.3.0's `src/diagrams/railroad/railroadRenderer.ts` draws, with the
// colours and fonts `src/diagrams/railroad/styles.ts` gives it, in Mermaid 13's SVG style
// (`@mermaid-js/core` 13.0.0-alpha.2 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a railroad diagram. Mermaid 13 has no railroad diagram yet,
//! so this output is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's.
//! v12's style sheet centres the box texts (`text-anchor` and `dominant-baseline` middle) and
//! sets the rule names bold; naiad writes those as attributes.

use naiad_core::jsnum::to_string as js;
use naiad_core::svg::{Root, SvgWriter, Value, open_root};
use naiad_core::text::{Font, Measurer, Style};
use naiad_core::theme::Theme;
use naiad_core::v12::display_entities;

use crate::config::RailroadConfig;
use crate::model::{Expr, RailroadModel};

/// The size of an empty diagram (no rules), as v12 draws it.
pub const EMPTY_SIZE: (f64, f64) = (200.0, 100.0);

fn s(v: impl Into<String>) -> Value {
    Value::Str(v.into())
}

fn n(v: f64) -> Value {
    Value::Num(v)
}

/// An element, built bottom-up as v12 builds its DOM (children are drawn before their
/// container knows where they go).
struct El {
    tag: &'static str,
    attrs: Vec<(&'static str, Value)>,
    children: Vec<El>,
    text: Option<String>,
}

impl El {
    fn new(tag: &'static str, attrs: Vec<(&'static str, Value)>) -> Self {
        Self {
            tag,
            attrs,
            children: Vec::new(),
            text: None,
        }
    }

    fn write(&self, w: &mut SvgWriter) {
        let attrs: Vec<(&'static str, Option<Value>)> = self
            .attrs
            .iter()
            .map(|(k, v)| (*k, Some(v.clone())))
            .collect();
        if self.children.is_empty() && self.text.is_none() {
            w.leaf(self.tag, &attrs);
            return;
        }
        w.open(self.tag, &attrs);
        if let Some(t) = &self.text {
            w.text(&display_entities(t));
        }
        for c in &self.children {
            c.write(w);
        }
        w.close();
    }

    /// v12's `setAttribute('transform', …)` on a drawn child: after its other attributes.
    fn translated(mut self, x: f64, y: f64) -> Self {
        self.attrs
            .push(("transform", s(format!("translate({}, {})", js(x), js(y)))));
        self
    }
}

/// v12's `PathBuilder`.
#[derive(Default)]
struct Path(String);

impl Path {
    fn m(mut self, x: f64, y: f64) -> Self {
        self.0 += &format!("M {} {} ", js(x), js(y));
        self
    }

    fn l(mut self, x: f64, y: f64) -> Self {
        self.0 += &format!("L {} {} ", js(x), js(y));
        self
    }

    fn a(mut self, r: f64, sweep: bool, x: f64, y: f64) -> Self {
        let (r, x, y) = (js(r), js(x), js(y));
        self.0 += &format!("A {r} {r} 0 0 {} {x} {y} ", u8::from(sweep));
        self
    }
}

/// A drawn expression's box: its size and how far its track runs from the top and bottom.
#[derive(Clone, Copy)]
struct Dims {
    width: f64,
    height: f64,
    up: f64,
    down: f64,
}

/// The paints and lengths a drawing uses.
struct Look {
    font: Font,
    padding: f64,
    vsep: f64,
    hsep: f64,
    arc: f64,
    stroke_width: f64,
    marker_radius: f64,
    terminal_fill: String,
    terminal_stroke: String,
    terminal_text: String,
    non_terminal_fill: String,
    non_terminal_stroke: String,
    non_terminal_text: String,
    line: String,
    marker: String,
    special_fill: String,
    special_stroke: String,
    rule_name: String,
}

impl Look {
    fn new(config: &RailroadConfig, theme: &Theme) -> Self {
        let pick =
            |set: &Option<String>, name: &str| set.clone().unwrap_or_else(|| theme.color(name));
        // `parseThemeFontSize`: the theme's size when positive, else 14.
        let theme_size = theme.number("fontSize");
        let theme_size = if theme_size.is_finite() && theme_size > 0.0 {
            theme_size
        } else {
            14.0
        };
        Self {
            font: Font {
                family: config
                    .font_family
                    .clone()
                    .unwrap_or_else(|| theme.value("fontFamily")),
                size: config.font_size.unwrap_or(theme_size),
                weight: 400,
            },
            padding: config.padding,
            vsep: config.vertical_separation,
            hsep: config.horizontal_separation,
            arc: config.arc_radius,
            stroke_width: config.stroke_width,
            marker_radius: config.marker_radius,
            terminal_fill: pick(&config.terminal_fill, "secondaryColor"),
            terminal_stroke: pick(&config.terminal_stroke, "secondaryBorderColor"),
            terminal_text: pick(&config.terminal_text_color, "secondaryTextColor"),
            non_terminal_fill: pick(&config.non_terminal_fill, "mainBkg"),
            non_terminal_stroke: pick(&config.non_terminal_stroke, "primaryBorderColor"),
            non_terminal_text: pick(&config.non_terminal_text_color, "primaryTextColor"),
            line: pick(&config.line_color, "lineColor"),
            marker: pick(&config.marker_fill, "lineColor"),
            special_fill: pick(&config.special_fill, "tertiaryColor"),
            special_stroke: pick(&config.special_stroke, "tertiaryBorderColor"),
            rule_name: pick(&config.rule_name_color, "titleColor"),
        }
    }
}

struct Drawer<'a> {
    look: Look,
    measurer: &'a dyn Measurer,
}

impl Drawer<'_> {
    /// `measureText`: the width at the font size, and the font size as the height (what
    /// `getBBox` gives in v12's measuring).
    fn measure(&self, text: &str) -> (f64, f64) {
        (
            self.measurer.width(text, &self.look.font, Style::NONE),
            self.look.font.size,
        )
    }

    fn line(&self, d: Path) -> El {
        El::new(
            "path",
            vec![
                ("class", s("railroad-line")),
                ("d", s(d.0.trim_end())),
                ("fill", s("none")),
                ("stroke", s(&self.look.line)),
                ("stroke-width", n(self.look.stroke_width)),
            ],
        )
    }

    /// A terminal, non-terminal or special sequence: a box around its text.
    fn boxed(&self, class: &'static str, text: &str) -> (El, Dims) {
        let l = &self.look;
        let (tw, th) = self.measure(text);
        let width = tw + l.padding * 2.0;
        let height = th + l.padding * 2.0;
        let (fill, stroke, ink) = match class {
            "railroad-terminal" => (&l.terminal_fill, &l.terminal_stroke, &l.terminal_text),
            "railroad-nonterminal" => (
                &l.non_terminal_fill,
                &l.non_terminal_stroke,
                &l.non_terminal_text,
            ),
            _ => (&l.special_fill, &l.special_stroke, &l.non_terminal_text),
        };
        let mut rect = vec![
            ("x", n(0.0)),
            ("y", n(0.0)),
            ("width", n(width)),
            ("height", n(height)),
        ];
        if class == "railroad-terminal" {
            rect.extend([("rx", n(10.0)), ("ry", n(10.0))]);
        }
        rect.extend([
            ("fill", s(fill)),
            ("stroke", s(stroke)),
            ("stroke-width", n(l.stroke_width)),
        ]);
        if class == "railroad-special" {
            rect.push(("stroke-dasharray", s("5,3")));
        }
        let mut g = El::new("g", vec![("class", s(class))]);
        g.children.push(El::new("rect", rect));
        let mut t = El::new(
            "text",
            vec![
                ("x", n(width / 2.0)),
                ("y", n(height / 2.0)),
                ("fill", s(ink)),
                ("text-anchor", s("middle")),
                ("dominant-baseline", s("middle")),
            ],
        );
        t.text = Some(text.to_owned());
        g.children.push(t);
        let half = height / 2.0;
        (
            g,
            Dims {
                width,
                height,
                up: half,
                down: half,
            },
        )
    }

    fn sequence(&self, elements: &[Expr]) -> (El, Dims) {
        let drawn: Vec<(El, Dims)> = elements.iter().map(|e| self.expr(e)).collect();
        let hsep = self.look.hsep;
        let mut width = 0.0;
        let (mut up, mut down) = (0.0_f64, 0.0_f64);
        for (_, d) in &drawn {
            width += d.width;
            up = up.max(d.up);
            down = down.max(d.down);
        }
        width += (drawn.len() as f64 - 1.0) * hsep;
        let mut g = El::new("g", vec![("class", s("railroad-sequence"))]);
        let last = drawn.len().saturating_sub(1);
        let mut x = 0.0;
        for (i, (el, d)) in drawn.into_iter().enumerate() {
            g.children.push(el.translated(x, up - d.up));
            if i < last {
                let x1 = x + d.width;
                g.children
                    .push(self.line(Path::default().m(x1, up).l(x1 + hsep, up)));
            }
            x += d.width + hsep;
        }
        (
            g,
            Dims {
                width,
                height: up + down,
                up,
                down,
            },
        )
    }

    fn choice(&self, alternatives: &[Expr]) -> (El, Dims) {
        let drawn: Vec<(El, Dims)> = alternatives.iter().map(|e| self.expr(e)).collect();
        let (vsep, r) = (self.look.vsep, self.look.arc);
        let mut max_width = 0.0_f64;
        let mut height = 0.0;
        for (_, d) in &drawn {
            max_width = max_width.max(d.width);
            height += d.height;
        }
        height += (drawn.len() as f64 - 1.0) * vsep;
        let width = max_width + r * 4.0;
        let center = height / 2.0;
        let mut g = El::new("g", vec![("class", s("railroad-choice"))]);
        let mut y = 0.0;
        for (el, d) in drawn {
            let ey = y;
            let ec = ey + d.up;
            let ex = r * 2.0 + (max_width - d.width) / 2.0;
            g.children.push(el.translated(ex, ey));
            let below = ec > center;
            let toward = if below { r } else { -r };
            let left = if ec == center {
                Path::default().m(0.0, center).l(ex, ec)
            } else {
                Path::default()
                    .m(0.0, center)
                    .a(r, below, r, center + toward)
                    .l(r, ec - toward)
                    .a(r, !below, r * 2.0, ec)
                    .l(ex, ec)
            };
            g.children.push(self.line(left));
            let start = ex + d.width;
            let lane = width - r * 2.0;
            let right = if ec == center {
                Path::default().m(start, ec).l(width, center)
            } else {
                Path::default()
                    .m(start, ec)
                    .l(lane, ec)
                    .a(r, !below, width - r, ec - toward)
                    .l(width - r, center + toward)
                    .a(r, below, width, center)
            };
            g.children.push(self.line(right));
            y += d.height + vsep;
        }
        (
            g,
            Dims {
                width,
                height,
                up: center,
                down: height - center,
            },
        )
    }

    /// The bypass over an element: from the track down the left, over the top, back down.
    fn bypass(&self, width: f64, center: f64) -> El {
        let r = self.look.arc;
        self.line(
            Path::default()
                .m(0.0, center)
                .a(r, false, r, center - r)
                .l(r, r)
                .a(r, true, r * 2.0, 0.0)
                .l(width - r * 2.0, 0.0)
                .a(r, true, width - r, r)
                .l(width - r, center - r)
                .a(r, false, width, center),
        )
    }

    fn optional(&self, element: &Expr) -> (El, Dims) {
        let (inner, d) = self.expr(element);
        let r = self.look.arc;
        let width = d.width + r * 4.0;
        let height = d.height + r * 2.0;
        let (ex, ey) = (r * 2.0, r * 2.0);
        let center = ey + d.up;
        let mut g = El::new("g", vec![("class", s("railroad-optional"))]);
        g.children.push(inner.translated(ex, ey));
        g.children
            .push(self.line(Path::default().m(0.0, center).l(r * 2.0, center)));
        g.children
            .push(self.line(Path::default().m(ex + d.width, center).l(width, center)));
        g.children.push(self.bypass(width, center));
        (
            g,
            Dims {
                width,
                height,
                up: center,
                down: height - center,
            },
        )
    }

    fn repetition(&self, element: &Expr, min: f64) -> (El, Dims) {
        let (inner, d) = self.expr(element);
        let r = self.look.arc;
        let width = d.width + r * 4.0;
        let skippable = min == 0.0;
        let height = d.height + r * 2.0 + if skippable { r * 2.0 } else { 0.0 };
        let ex = r * 2.0;
        let ey = if skippable { r * 2.0 } else { 0.0 };
        let center = ey + d.up;
        let mut g = El::new("g", vec![("class", s("railroad-repetition"))]);
        g.children.push(inner.translated(ex, ey));
        g.children
            .push(self.line(Path::default().m(0.0, center).l(r * 2.0, center)));
        let end = ex + d.width;
        g.children
            .push(self.line(Path::default().m(end, center).l(width, center)));
        let loop_y = ey + d.height + r;
        g.children.push(
            self.line(
                Path::default()
                    .m(end, center)
                    .a(r, true, end + r, center + r)
                    .l(end + r, loop_y)
                    .a(r, true, end, loop_y + r)
                    .l(r * 2.0, loop_y + r)
                    .a(r, true, r, loop_y)
                    .l(r, center + r)
                    .a(r, true, r * 2.0, center),
            ),
        );
        if skippable {
            g.children.push(self.bypass(width, center));
        }
        (
            g,
            Dims {
                width,
                height,
                up: center,
                down: height - center,
            },
        )
    }

    fn expr(&self, e: &Expr) -> (El, Dims) {
        match e {
            Expr::Terminal { value } => self.boxed("railroad-terminal", value),
            Expr::NonTerminal { name } => self.boxed("railroad-nonterminal", name),
            Expr::Special { text } => self.boxed("railroad-special", &format!("? {text} ?")),
            Expr::Sequence { elements } => self.sequence(elements),
            Expr::Choice { alternatives } => self.choice(alternatives),
            Expr::Optional { element } => self.optional(element),
            Expr::Repetition { element, min, .. } => self.repetition(element, *min),
        }
    }

    /// `renderRule`: the name, the start marker, the definition and the end marker, one
    /// below the other from `y`. Returns the rule's group, height and width.
    fn rule(&self, name: &str, definition: &Expr, y: f64) -> (El, f64, f64) {
        let l = &self.look;
        let label = format!("{name} =");
        let name_width = self.measure(&label).0 + 20.0;
        let def_x = name_width + 20.0;
        let (def, d) = self.expr(definition);
        let baseline = d.up.max(20.0);
        let def_y = baseline - d.up;
        let mut g = El::new("g", vec![("class", s("railroad-rule"))]).translated(0.0, y);
        let mut def_group = El::new("g", Vec::new()).translated(def_x, def_y);
        def_group.children.push(def);
        g.children.push(def_group);
        let mut name_group = El::new("g", vec![("class", s("railroad-rule-name-group"))]);
        let mut text = El::new(
            "text",
            vec![
                ("class", s("railroad-rule-name")),
                ("x", n(0.0)),
                ("y", n(baseline)),
                ("fill", s(&l.rule_name)),
                ("font-weight", s("bold")),
            ],
        );
        text.text = Some(label);
        name_group.children.push(text);
        g.children.push(name_group);
        let end_x = def_x + d.width + 10.0;
        for (class, cx) in [("railroad-start", name_width), ("railroad-end", end_x)] {
            let mut marker = El::new("g", vec![("class", s(class))]);
            marker.children.push(El::new(
                "circle",
                vec![
                    ("cx", n(cx)),
                    ("cy", n(baseline)),
                    ("r", n(l.marker_radius)),
                    ("fill", s(&l.marker)),
                ],
            ));
            g.children.push(marker);
        }
        g.children.push(
            self.line(
                Path::default()
                    .m(name_width + l.marker_radius, baseline)
                    .l(def_x, baseline),
            ),
        );
        g.children.push(
            self.line(
                Path::default()
                    .m(def_x + d.width, baseline)
                    .l(end_x - l.marker_radius, baseline),
            ),
        );
        let height = (def_y + d.height + l.padding * 2.0).max(40.0);
        (g, height, end_x + l.marker_radius)
    }
}

/// Writes the railroad diagram as an SVG document. Text is measured in the configured font,
/// or the theme's.
pub fn render_railroad(
    model: &RailroadModel,
    config: &RailroadConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    id: &str,
) -> String {
    // Every theme variable is referenced before the root writes their declarations.
    let drawer = Drawer {
        look: Look::new(config, theme),
        measurer,
    };
    let font = theme.font();
    let padding = drawer.look.padding;
    let mut rules = Vec::new();
    let (width, height) = if model.rules.is_empty() {
        EMPTY_SIZE
    } else {
        let mut y = padding;
        let mut widest = 0.0_f64;
        for rule in &model.rules {
            let (g, h, w) = drawer.rule(&rule.name, &rule.definition, y);
            rules.push(g);
            y += h + drawer.look.vsep;
            widest = widest.max(w);
        }
        (widest + padding * 2.0, y + padding)
    };
    let family = config.font_family.as_deref().unwrap_or(&font);
    let size = format!("{}px", js(drawer.look.font.size));
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-railroad",
            roledescription: model.dialect.id(),
            view_box: [0.0, 0.0, width, height],
            use_max_width: config.use_max_width,
            id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
            theme,
            font_family: family,
            font_size: Some(&size),
        },
    );
    for g in &rules {
        g.write(&mut w);
    }
    if rules.is_empty() {
        // An empty group, so the root is not written as `<svg …/>`.
        w.leaf("g", &[]);
    }
    w.close();
    w.finish()
}
