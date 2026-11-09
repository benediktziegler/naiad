// Ported from mermaid 12.3.0, `src/diagrams/xychart/parser/xychart.jison` (its grammar
// actions), `src/diagrams/xychart/xychartDb.ts`, `src/diagrams/xychart/xychartDetector.ts`
// and `src/diagrams/common/commonDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The XY chart parser: v12's jison tables (`tables.rs`) driven by
//! [`naiad_core::v12::jison`], with the grammar's actions calling the DB as v12's do. Like
//! jison it stops at the first error.

use naiad_core::jsnum::{parse_number, to_string as js};
use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, js_trim, preprocess};
use naiad_core::v12::jison::{Stop, Tables, parse as run};
use naiad_core::v12::{Cleaned, clean};
use naiad_core::{Diagnostic, Range};

use crate::config::{Orientation, XyChartConfig};
use crate::lexer::{LexError, Lexer, Token};
use crate::model::{Axis, Plot, PlotKind, XyChartModel};
use crate::tables;

/// The most data points and categories naiad reads (Mermaid 12 has no limit).
pub const NODE_LIMIT: usize = 10_000;

/// The number of colours in the plot palette.
pub const PALETTE_LEN: usize = 10;

const TABLES: Tables = Tables {
    symbols: tables::SYMBOLS,
    productions: tables::PRODUCTIONS,
    table: tables::TABLE,
    defaults: tables::DEFAULTS,
};

/// Whether `src` is an XY chart, as v12's detector sees it (`/^\s*xychart(-beta)?/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("xychart")
}

/// A value on jison's stack.
#[derive(Debug, Clone)]
enum V {
    None,
    /// A token's text.
    Str(String),
    /// A `text`.
    Text(String),
    /// Data points (value text, label), last first.
    Points(Vec<(String, String)>),
    /// Texts, last first.
    Texts(Vec<String>),
}

impl V {
    fn text(self) -> String {
        match self {
            V::Str(s) | V::Text(s) => s,
            _ => String::new(),
        }
    }
}

/// JavaScript's `Math.min` of two numbers.
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() { a } else { b }
    } else {
        a.min(b)
    }
}

/// JavaScript's `Math.max` of two numbers.
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_positive() { a } else { b }
    } else {
        a.max(b)
    }
}

/// commonDb's `setAccDescription`: `\n` followed by white space becomes `\n`.
fn drop_continuation_indents(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' && chars.peek().is_some_and(|&n| is_space(n)) {
            while chars.peek().is_some_and(|&n| is_space(n)) {
                chars.next();
            }
        }
        out.push(c);
    }
    out
}

/// `textSanitizer`: trimmed, then `sanitizeText` (which leaves text without `<` as it is).
fn sanitize(s: &str) -> String {
    js_trim(s).to_owned()
}

/// v12's xychart DB.
struct Db {
    model: XyChartModel,
    has_x: bool,
    has_y: bool,
}

impl Db {
    fn new(config: &XyChartConfig) -> Self {
        Self {
            model: XyChartModel {
                orientation: config.chart_orientation,
                y_axis: Axis::Linear {
                    title: String::new(),
                    min: f64::INFINITY,
                    max: f64::NEG_INFINITY,
                },
                ..XyChartModel::default()
            },
            has_x: false,
            has_y: false,
        }
    }

    fn set_x_title(&mut self, t: &str) {
        let t = sanitize(t);
        match &mut self.model.x_axis {
            Axis::Band { title, .. } | Axis::Linear { title, .. } => *title = t,
        }
    }

    fn set_y_title(&mut self, t: &str) {
        let t = sanitize(t);
        match &mut self.model.y_axis {
            Axis::Band { title, .. } | Axis::Linear { title, .. } => *title = t,
        }
    }

    fn set_x_range(&mut self, min: f64, max: f64) {
        let title = self.model.x_axis.title().to_owned();
        self.model.x_axis = Axis::Linear { title, min, max };
        self.has_x = true;
    }

    fn set_x_band(&mut self, categories: &[String]) {
        let title = self.model.x_axis.title().to_owned();
        self.model.x_axis = Axis::Band {
            title,
            categories: categories.iter().map(|c| sanitize(c)).collect(),
        };
        self.has_x = true;
    }

    fn set_y_range(&mut self, min: f64, max: f64) {
        let title = self.model.y_axis.title().to_owned();
        self.model.y_axis = Axis::Linear { title, min, max };
        self.has_y = true;
    }

    fn set_y_range_from(&mut self, data: &[f64]) {
        let lo = data.iter().fold(f64::INFINITY, |a, &b| js_min(a, b));
        let hi = data.iter().fold(f64::NEG_INFINITY, |a, &b| js_max(a, b));
        let (prev_lo, prev_hi) = match self.model.y_axis {
            Axis::Linear { min, max, .. } => (min, max),
            Axis::Band { .. } => (f64::INFINITY, f64::NEG_INFINITY),
        };
        let title = self.model.y_axis.title().to_owned();
        self.model.y_axis = Axis::Linear {
            title,
            min: js_min(prev_lo, lo),
            max: js_max(prev_hi, hi),
        };
    }

    /// `transformDataWithoutCategory`.
    fn transform(&mut self, data: &[f64]) -> Vec<(String, Option<f64>)> {
        if data.is_empty() {
            return Vec::new();
        }
        if !self.has_x {
            let (lo, hi) = match self.model.x_axis {
                Axis::Linear { min, max, .. } => (min, max),
                Axis::Band { .. } => (f64::INFINITY, f64::NEG_INFINITY),
            };
            self.set_x_range(js_min(lo, 1.0), js_max(hi, data.len() as f64));
        }
        let mut data = data;
        if let Axis::Band { categories, .. } = &self.model.x_axis
            && data.len() > categories.len()
        {
            data = &data[..categories.len()];
        }
        if !self.has_y {
            self.set_y_range_from(data);
        }
        match &self.model.x_axis {
            Axis::Band { categories, .. } => categories
                .iter()
                .enumerate()
                .map(|(i, c)| (c.clone(), data.get(i).copied()))
                .collect(),
            Axis::Linear { min, max, .. } => {
                if data.len() == 1 {
                    vec![(js(*min), Some(data[0]))]
                } else {
                    let step = (max - min) / (data.len() - 1) as f64;
                    data.iter()
                        .enumerate()
                        .map(|(i, &d)| (js(min + i as f64 * step), Some(d)))
                        .collect()
                }
            }
        }
    }

    /// Adds a plot; returns how many points it has.
    fn plot(&mut self, kind: PlotKind, title: &str, points: Vec<(String, String)>) -> usize {
        let values: Vec<f64> = points.iter().map(|(v, _)| parse_number(v)).collect();
        let labels: Vec<String> = points
            .iter()
            .map(|(_, l)| {
                if l.is_empty() {
                    String::new()
                } else {
                    sanitize(l)
                }
            })
            .collect();
        let data = self.transform(&values);
        let len = data.len();
        let index = self.model.plots.len();
        let point_labels =
            (kind == PlotKind::Line && labels.iter().any(|l| !l.is_empty())).then_some(labels);
        self.model.plots.push(Plot {
            kind,
            title: sanitize(title),
            color: if index == 0 { 0 } else { index % PALETTE_LEN },
            data,
            point_labels,
        });
        len
    }
}

/// The reversed list a right-recursive production built, in order.
fn in_order<T>(mut v: Vec<T>) -> Vec<T> {
    v.reverse();
    v
}

fn too_many() -> Diagnostic {
    Diagnostic::error(
        "NODE_LIMIT",
        format!(
            "The chart has more than {NODE_LIMIT} data points (each plot has one per \
             category) or categories."
        ),
        Range::default(),
    )
}

/// Production `p`'s action (jison's `performAction`), on the values of its right-hand side.
fn action(db: &mut Db, count: &mut usize, p: u16, mut rhs: Vec<V>) -> Result<V, Diagnostic> {
    let len = rhs.len();
    let mut take = |i: usize| std::mem::replace(&mut rhs[i], V::None);
    let mut add = |n: usize| {
        *count += n;
        if *count > NODE_LIMIT {
            Err(too_many())
        } else {
            Ok(())
        }
    };
    Ok(match p {
        5 => {
            db.model.orientation = if take(0).text() == "horizontal" {
                Orientation::Horizontal
            } else {
                Orientation::Vertical
            };
            V::None
        }
        9 => {
            db.model.title = js_trim(&take(1).text()).to_owned();
            V::None
        }
        12..=15 => {
            let kind = if p < 14 {
                PlotKind::Line
            } else {
                PlotKind::Bar
            };
            let (title, points) = if p == 12 || p == 14 {
                (String::new(), take(1))
            } else {
                (take(1).text(), take(2))
            };
            let V::Points(points) = points else {
                return Ok(V::None);
            };
            let points = in_order(points);
            let written = points.len();
            add(written)?;
            // A plot gets a point per category, however many it wrote.
            let drawn = db.plot(kind, &title, points);
            add(drawn.saturating_sub(written))?;
            V::None
        }
        16 => {
            let t = js_trim(&take(1).text()).to_owned();
            db.model.acc_title = t.trim_start_matches(is_space).to_owned();
            V::None
        }
        17 | 18 => {
            let t = js_trim(&take(if p == 17 { 1 } else { 0 }).text()).to_owned();
            db.model.acc_descr = drop_continuation_indents(&t);
            V::None
        }
        19 | 29 => take(1),
        20 | 30 => {
            let rest = take(2);
            let first = take(0);
            match (first, rest) {
                (V::Points(mut f), V::Points(mut r)) => {
                    r.append(&mut f);
                    V::Points(r)
                }
                (V::Text(f), V::Texts(mut r)) => {
                    r.push(f);
                    V::Texts(r)
                }
                _ => V::None,
            }
        }
        21 => take(0),
        31 => V::Texts(vec![take(0).text()]),
        22 => V::Points(vec![(take(0).text(), take(1).text())]),
        23 => V::Points(vec![(take(0).text(), String::new())]),
        24 | 25 => {
            db.set_x_title(&take(0).text());
            V::None
        }
        26 => {
            db.set_x_title("");
            V::None
        }
        27 => {
            if let V::Texts(t) = take(0) {
                let t = in_order(t);
                add(t.len())?;
                db.set_x_band(&t);
            }
            V::None
        }
        28 => {
            let (a, b) = (parse_number(&take(0).text()), parse_number(&take(2).text()));
            db.set_x_range(a, b);
            V::None
        }
        32 | 33 => {
            db.set_y_title(&take(0).text());
            V::None
        }
        34 => {
            db.set_y_title("");
            V::None
        }
        35 => {
            let (a, b) = (parse_number(&take(0).text()), parse_number(&take(2).text()));
            db.set_y_range(a, b);
            V::None
        }
        39..=41 => V::Text(take(0).text()),
        42 => take(0),
        43 => {
            let mut a = take(0).text();
            a.push_str(&take(1).text());
            V::Str(a)
        }
        // jison's default: the value of the first symbol.
        _ => {
            if len == 0 {
                V::None
            } else {
                take(0)
            }
        }
    })
}

fn range_of(cleaned: &Cleaned, t: &Token) -> Range {
    Range::new(cleaned.at(t.start), cleaned.at(t.end))
}

/// Parses an XY chart. Problems are error diagnostics; the model is `None` when there is one.
/// Without `pre`, the source is preprocessed here and the preprocessor's diagnostics come
/// first.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    config: &XyChartConfig,
) -> (Option<XyChartModel>, Vec<Diagnostic>) {
    let owned;
    let mut diagnostics = Vec::new();
    let pre = match pre {
        Some(p) => p,
        None => {
            owned = preprocess(src);
            diagnostics.extend(owned.diagnostics.iter().cloned());
            &owned
        }
    };
    let mut db = Db::new(config);
    if !detect(src, pre) {
        let at = diagram_start(src, pre);
        diagnostics.push(Diagnostic::error(
            "UNEXPECTED",
            "An XY chart starts with `xychart`.",
            Range::new(at, at),
        ));
        return (None, diagnostics);
    }
    let cleaned = clean(src, pre);
    // v12 hands the parser the cleaned text with a line break after it.
    let text = format!("{}\n", cleaned.text);
    if let Some(title) = pre.front_matter.as_ref().and_then(|fm| fm.title.as_ref()) {
        db.model.title.clone_from(title);
    }
    let mut lexer = Lexer::new(&text);
    let mut tokens: Vec<Token> = Vec::new();
    let mut count = 0;
    let result: Result<(), Stop<LexError, Diagnostic>> = run(
        &TABLES,
        || {
            let (symbol, token) = lexer.next_token()?;
            tokens.push(token.clone());
            Ok((symbol, token))
        },
        |t: Token| V::Str(t.text),
        |p, rhs| action(&mut db, &mut count, p, rhs),
    );
    match result {
        Ok(()) => (Some(db.model), diagnostics),
        Err(stop) => {
            diagnostics.push(match stop {
                Stop::Lex(e) => {
                    let c = text[e.at..].chars().next().unwrap_or(' ');
                    let at = cleaned.at(e.at.min(cleaned.text.len()));
                    Diagnostic::error(
                        "UNEXPECTED_CHARACTER",
                        format!("Unexpected character {c:?}."),
                        Range::new(at, at + c.len_utf8()),
                    )
                }
                Stop::Unexpected { token, state } => {
                    let t = &tokens[token.min(tokens.len().saturating_sub(1))];
                    let mut r = range_of(&cleaned, t);
                    if t.start >= cleaned.text.len() {
                        r = Range::new(src.len(), src.len());
                    }
                    let expected = TABLES.expected(state);
                    let found = if t.text.is_empty() {
                        "the end of the chart".to_owned()
                    } else {
                        format!("{:?}", t.text)
                    };
                    Diagnostic::error(
                        "UNEXPECTED",
                        format!(
                            "Unexpected {found}; expected one of {}.",
                            expected.join(", ")
                        ),
                        r,
                    )
                }
                Stop::Action(d) => d,
            });
            (None, diagnostics)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_chart() {
        let (m, d) = parse(
            "xychart horizontal\n  title \"T\"\n  x-axis [a, \"b c\"]\n  y-axis \"Y\" 0 --> 10\n  bar [1, 2.5]\n  line \"L\" [3 \"x\", 4]\n",
            None,
            &XyChartConfig::default(),
        );
        assert!(d.is_empty(), "{d:?}");
        let m = m.unwrap();
        assert_eq!(m.orientation, Orientation::Horizontal);
        assert_eq!(m.title, "T");
        assert_eq!(
            m.x_axis,
            Axis::Band {
                title: String::new(),
                categories: vec!["a".into(), "b c".into()]
            }
        );
        assert_eq!(m.plots.len(), 2);
        assert_eq!(m.plots[0].data[1], ("b c".to_owned(), Some(2.5)));
        assert_eq!(m.plots[1].title, "L");
        assert_eq!(
            m.plots[1].point_labels.as_deref(),
            Some(&["x".to_owned(), String::new()][..])
        );
    }

    #[test]
    fn data_without_axes_spreads_over_one_to_n() {
        let (m, _) = parse(
            "xychart\n line [5, 7, 9]\n",
            None,
            &XyChartConfig::default(),
        );
        let m = m.unwrap();
        assert_eq!(
            m.x_axis,
            Axis::Linear {
                title: String::new(),
                min: 1.0,
                max: 3.0
            }
        );
        let xs: Vec<&str> = m.plots[0].data.iter().map(|d| d.0.as_str()).collect();
        assert_eq!(xs, ["1", "2", "3"]);
    }

    #[test]
    fn errors() {
        for src in [
            "xychart\n bar []\n",
            "xychart\n title: x\n",
            "xychart\n bar [`]\n",
        ] {
            let (m, d) = parse(src, None, &XyChartConfig::default());
            assert!(m.is_none() && !d.is_empty(), "{src}");
        }
    }
}
