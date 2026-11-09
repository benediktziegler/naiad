// Ported from @mermaid-js/parser 2.0.1, `src/language/radar/radar.langium` and the common
// value converter, and from mermaid 12.3.0, `src/diagrams/radar/parser.ts` (`populate`),
// `src/diagrams/radar/db.ts` (`setAxes`, `setCurves`, `computeCurveEntries`, `setOptions`),
// `src/diagrams/radar/detector.ts` and `src/diagrams/common/populateCommonDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The radar parser. Mermaid 12 parses with Langium, then fills its DB; any lexer or parser
//! error, or an error the DB throws, fails the diagram.

use std::collections::HashMap;

use naiad_core::jsnum::parse_number;
use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, preprocess};
use naiad_core::v12::langium::{Common, common_value, convert_string};
use naiad_core::v12::{Cleaned, clean, drop_continuation_indents};
use naiad_core::{Diagnostic, Range};

use crate::lexer::{Kind, Token, lex};
use crate::model::{Axis, Curve, Graticule, Options, RadarModel};

/// v12's `MAX_TICKS`: more rings are cut to this many, with a warning.
pub const MAX_TICKS: f64 = 32.0;

/// naiad's own limit (v12 has none): the most axes, curve values and polygon graticule corners
/// a chart may have together (a curve of values by axis name counts one per axis).
pub const NODE_LIMIT: usize = 50_000;

/// Whether `src` is a radar chart, as v12's detector sees it (`/^\s*radar-beta/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("radar-beta")
}

fn describe(kind: Kind) -> &'static str {
    match kind {
        Kind::Header => "`radar-beta`",
        Kind::HeaderColon => "`radar-beta:`",
        Kind::Axis => "`axis`",
        Kind::Curve => "`curve`",
        Kind::ShowLegend => "`showLegend`",
        Kind::Ticks => "`ticks`",
        Kind::Max => "`max`",
        Kind::Min => "`min`",
        Kind::Graticule => "`graticule`",
        Kind::Colon => "`:`",
        Kind::Comma => "`,`",
        Kind::LBracket => "`[`",
        Kind::RBracket => "`]`",
        Kind::LBrace => "`{`",
        Kind::RBrace => "`}`",
        Kind::GraticuleValue => "`circle` or `polygon`",
        Kind::Boolean => "`true` or `false`",
        Kind::AccDescr => "`accDescr`",
        Kind::AccTitle => "`accTitle`",
        Kind::Title => "`title`",
        Kind::Number => "a number",
        Kind::Str => "a string",
        Kind::Id => "a name",
        Kind::Newline => "a line break",
        Kind::Eof => "the end of the text",
    }
}

/// A curve's values as written: plain numbers, or numbers by axis name.
enum Entries {
    Numbers(Vec<f64>),
    Named(Vec<(String, f64)>),
}

struct WrittenCurve {
    name: String,
    label: Option<String>,
    entries: Entries,
    range: Range,
}

#[derive(Default)]
struct Written {
    axes: Vec<(String, Option<String>)>,
    curves: Vec<WrittenCurve>,
    /// `(name, value)` in order; the last of a name wins.
    options: Vec<(Kind, f64, Range)>,
    count: usize,
}

struct Parser<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    at: usize,
    cleaned: &'a Cleaned,
}

impl Parser<'_> {
    fn range_of(&self, start: usize, end: usize) -> Range {
        self.cleaned.range(start, end)
    }

    fn range(&self, t: &Token) -> Range {
        self.range_of(t.span.0, t.span.1)
    }

    fn peek(&self) -> Token {
        self.tokens[self.at.min(self.tokens.len() - 1)]
    }

    fn bump(&mut self) -> Token {
        let t = self.peek();
        if t.kind != Kind::Eof {
            self.at += 1;
        }
        t
    }

    fn image(&self, t: &Token) -> &str {
        &self.text[t.span.0..t.span.1]
    }

    fn unexpected(&self, t: &Token, expected: &str) -> Diagnostic {
        Diagnostic::error(
            "UNEXPECTED",
            format!("Expected {expected}, found {}.", describe(t.kind)),
            self.range(t),
        )
    }

    fn expect(&mut self, kind: Kind, what: &str) -> Result<Token, Diagnostic> {
        let t = self.peek();
        if t.kind == kind {
            Ok(self.bump())
        } else {
            Err(self.unexpected(&t, what))
        }
    }

    fn skip_newlines(&mut self) {
        while self.peek().kind == Kind::Newline {
            self.bump();
        }
    }

    /// A `NUMBER`'s value (Langium's `Number(image)`).
    fn number(&mut self) -> Result<f64, Diagnostic> {
        let t = self.expect(Kind::Number, "a number")?;
        Ok(parse_number(self.image(&t)))
    }

    fn id(&mut self) -> Result<String, Diagnostic> {
        let t = self.expect(Kind::Id, "a name")?;
        Ok(self.image(&t).to_owned())
    }

    /// `EOL: NEWLINE+ | EOF`.
    fn eol(&mut self) -> Result<(), Diagnostic> {
        let t = self.peek();
        match t.kind {
            Kind::Newline => {
                self.skip_newlines();
                Ok(())
            }
            Kind::Eof => Ok(()),
            _ => Err(self.unexpected(&t, "the end of the line")),
        }
    }

    fn count(&self, w: &mut Written, n: usize, t: &Token) -> Result<(), Diagnostic> {
        w.count += n;
        if w.count > NODE_LIMIT {
            return Err(too_many(self.range(t)));
        }
        Ok(())
    }

    /// `Label: "[" STRING "]"`, optional.
    fn label(&mut self) -> Result<Option<String>, Diagnostic> {
        if self.peek().kind != Kind::LBracket {
            return Ok(None);
        }
        self.bump();
        let s = self.expect(Kind::Str, "a quoted string")?;
        let label = convert_string(self.image(&s));
        self.expect(Kind::RBracket, "`]`")?;
        Ok(Some(label))
    }

    /// `Axis: ID Label?`.
    fn axis(&mut self, w: &mut Written) -> Result<(), Diagnostic> {
        let t = self.peek();
        let name = self.id()?;
        let label = self.label()?;
        self.count(w, 1, &t)?;
        w.axes.push((name, label));
        Ok(())
    }

    /// `Curve: ID Label? "{" Entries "}"`.
    fn curve(&mut self, w: &mut Written) -> Result<(), Diagnostic> {
        let first = self.peek();
        let name = self.id()?;
        let label = self.label()?;
        self.expect(Kind::LBrace, "`{`")?;
        // Entries: plain numbers or named ones, told apart by the first token after the line
        // breaks (Langium's LL(*) lookahead).
        self.skip_newlines();
        let t = self.peek();
        let entries = match t.kind {
            Kind::Number => {
                let mut values = vec![self.number()?];
                while self.peek().kind == Kind::Comma {
                    self.bump();
                    self.skip_newlines();
                    self.count(w, 1, &first)?;
                    values.push(self.number()?);
                }
                Entries::Numbers(values)
            }
            Kind::Id => {
                let mut values = vec![self.named()?];
                while self.peek().kind == Kind::Comma {
                    self.bump();
                    self.skip_newlines();
                    self.count(w, 1, &first)?;
                    values.push(self.named()?);
                }
                Entries::Named(values)
            }
            _ => return Err(self.unexpected(&t, "a number or an axis name")),
        };
        self.skip_newlines();
        let close = self.expect(Kind::RBrace, "`}`")?;
        // The first value (the others were counted as they came).
        self.count(w, 1, &first)?;
        w.curves.push(WrittenCurve {
            name,
            label,
            entries,
            range: self.range_of(first.span.0, close.span.1),
        });
        Ok(())
    }

    /// `DetailedEntry: axis=[Axis:ID] ":"? value=NUMBER`.
    fn named(&mut self) -> Result<(String, f64), Diagnostic> {
        let axis = self.id()?;
        if self.peek().kind == Kind::Colon {
            self.bump();
        }
        Ok((axis, self.number()?))
    }

    /// `Option`: a keyword and its value.
    fn option(&mut self, w: &mut Written) -> Result<(), Diagnostic> {
        let t = self.bump();
        let value = match t.kind {
            Kind::ShowLegend => {
                let v = self.expect(Kind::Boolean, "`true` or `false`")?;
                f64::from(u8::from(self.image(&v) == "true"))
            }
            Kind::Graticule => {
                let v = self.expect(Kind::GraticuleValue, "`circle` or `polygon`")?;
                f64::from(u8::from(self.image(&v) == "polygon"))
            }
            _ => self.number()?,
        };
        let range = self.range_of(t.span.0, self.tokens[self.at - 1].span.1);
        w.options.push((t.kind, value, range));
        Ok(())
    }

    /// `Radar`: the header, then titles, axes, curves, options and blank lines.
    fn radar(&mut self, model: &mut RadarModel) -> Result<Written, Diagnostic> {
        self.skip_newlines();
        let t = self.peek();
        match t.kind {
            Kind::HeaderColon => {
                self.bump();
            }
            Kind::Header => {
                self.bump();
                if self.peek().kind == Kind::Colon {
                    self.bump();
                }
            }
            _ => return Err(self.unexpected(&t, "`radar-beta`")),
        }
        let (mut title, mut acc_title, mut acc_descr) = (None, None, None);
        let mut w = Written::default();
        loop {
            let t = self.peek();
            match t.kind {
                Kind::Eof => break,
                Kind::Newline => {
                    self.bump();
                }
                Kind::Title | Kind::AccTitle | Kind::AccDescr => {
                    self.bump();
                    let common = match t.kind {
                        Kind::Title => Common::Title,
                        Kind::AccTitle => Common::AccTitle,
                        _ => Common::AccDescr,
                    };
                    let v = common_value(common, self.image(&t));
                    match t.kind {
                        Kind::Title => title = Some(v),
                        Kind::AccTitle => acc_title = Some(v),
                        _ => acc_descr = Some(v),
                    }
                    self.eol()?;
                }
                Kind::Axis | Kind::Curve => {
                    self.bump();
                    let item = if t.kind == Kind::Axis {
                        Self::axis
                    } else {
                        Self::curve
                    };
                    item(self, &mut w)?;
                    while self.peek().kind == Kind::Comma {
                        self.bump();
                        item(self, &mut w)?;
                    }
                }
                Kind::ShowLegend | Kind::Ticks | Kind::Max | Kind::Min | Kind::Graticule => {
                    self.option(&mut w)?;
                    while self.peek().kind == Kind::Comma {
                        self.bump();
                        let t = self.peek();
                        if !matches!(
                            t.kind,
                            Kind::ShowLegend
                                | Kind::Ticks
                                | Kind::Max
                                | Kind::Min
                                | Kind::Graticule
                        ) {
                            return Err(self.unexpected(&t, "an option"));
                        }
                        self.option(&mut w)?;
                    }
                }
                _ => {
                    return Err(self.unexpected(
                        &t,
                        "`axis`, `curve`, an option, `title`, `accTitle` or `accDescr`",
                    ));
                }
            }
        }
        // populateCommonDb sets what is not empty.
        if let Some(d) = acc_descr.filter(|s| !s.is_empty()) {
            model.acc_descr = drop_continuation_indents(&d);
        }
        if let Some(t) = acc_title.filter(|s| !s.is_empty()) {
            model.acc_title = t.trim_start_matches(is_space).to_owned();
        }
        if let Some(t) = title.filter(|s| !s.is_empty()) {
            model.title = t;
        }
        Ok(w)
    }
}

fn too_many(range: Range) -> Diagnostic {
    Diagnostic::error(
        "NODE_LIMIT",
        format!("The chart has more than {NODE_LIMIT} axes, values and graticule corners."),
        range,
    )
}

/// `setAxes`, `setCurves` and `setOptions`.
fn populate(
    w: Written,
    model: &mut RadarModel,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(), Diagnostic> {
    model.axes = w
        .axes
        .into_iter()
        .map(|(name, label)| Axis {
            label: label.unwrap_or_else(|| name.clone()),
            name,
        })
        .collect();
    // The values as v12 keeps them: a curve of named values gets one per axis.
    let mut count = model.axes.len();
    for c in w.curves {
        let entries = match c.entries {
            Entries::Numbers(v) => {
                count += v.len();
                v
            }
            Entries::Named(named) => {
                count += model.axes.len();
                if count > NODE_LIMIT {
                    return Err(too_many(c.range));
                }
                if model.axes.is_empty() {
                    return Err(Diagnostic::error(
                        "RADAR_ENTRIES",
                        "Axes must be populated before curves for reference entries.",
                        c.range,
                    ));
                }
                // The first entry for each axis name.
                let mut first: HashMap<&str, f64> = HashMap::new();
                for (name, v) in &named {
                    first.entry(name.as_str()).or_insert(*v);
                }
                let mut values = Vec::with_capacity(model.axes.len());
                for axis in &model.axes {
                    match first.get(axis.name.as_str()) {
                        Some(v) => values.push(*v),
                        None => {
                            return Err(Diagnostic::error(
                                "RADAR_ENTRIES",
                                format!("Missing entry for axis {}.", axis.label),
                                c.range,
                            ));
                        }
                    }
                }
                values
            }
        };
        model.curves.push(Curve {
            label: c.label.unwrap_or_else(|| c.name.clone()),
            name: c.name,
            entries,
        });
    }
    let mut o = Options::default();
    let mut ticks_range = None;
    for (kind, v, range) in w.options {
        match kind {
            Kind::ShowLegend => o.show_legend = v == 1.0,
            Kind::Ticks => {
                o.ticks = v;
                ticks_range = Some(range);
            }
            Kind::Max => o.max = Some(v),
            Kind::Min => o.min = v,
            _ => {
                o.graticule = if v == 1.0 {
                    Graticule::Polygon
                } else {
                    Graticule::Circle
                };
            }
        }
    }
    if o.ticks > MAX_TICKS {
        diagnostics.push(Diagnostic::warning(
            "RADAR_TICKS",
            format!(
                "The chart asks for {} ticks; at most {MAX_TICKS} are drawn.",
                naiad_core::jsnum::to_string(o.ticks)
            ),
            ticks_range.unwrap_or_default(),
        ));
        o.ticks = MAX_TICKS;
    }
    // A polygon graticule has a corner per axis on each ring.
    if o.graticule == Graticule::Polygon && o.ticks > 0.0 {
        count += o.ticks.ceil() as usize * model.axes.len();
    }
    if count > NODE_LIMIT {
        return Err(too_many(ticks_range.unwrap_or_default()));
    }
    model.options = o;
    Ok(())
}

/// Parses a radar chart. Problems are error diagnostics; the model is `None` when there is
/// one. Without `pre`, the source is preprocessed here and the preprocessor's diagnostics come
/// first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<RadarModel>, Vec<Diagnostic>) {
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
    let cleaned = clean(src, pre);
    // v12 hands the parser the cleaned text with a line break after it.
    let text = format!("{}\n", cleaned.text);
    let mut model = RadarModel::default();
    if let Some(title) = pre.front_matter.as_ref().and_then(|fm| fm.title.as_ref()) {
        model.title.clone_from(title);
    }
    let tokens = match lex(&text) {
        Ok(t) => t,
        Err(e) => {
            let c = text[e.at..].chars().next().unwrap_or(' ');
            diagnostics.push(Diagnostic::error(
                "UNEXPECTED_CHARACTER",
                format!("Unexpected character {c:?}."),
                cleaned.range(e.at, e.at + c.len_utf8()),
            ));
            return (None, diagnostics);
        }
    };
    let mut p = Parser {
        text: &text,
        tokens,
        at: 0,
        cleaned: &cleaned,
    };
    let result = p
        .radar(&mut model)
        .and_then(|w| populate(w, &mut model, &mut diagnostics));
    match result {
        Ok(()) => (Some(model), diagnostics),
        Err(d) => {
            diagnostics.push(d);
            (None, diagnostics)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_at_the_end_stays_inside_the_source() {
        // Found by fuzzing: the line break v12 appends ended the range past the source.
        for src in ["radar-beta\n  axis", "radar-beta\n  curve"] {
            let (_, diagnostics) = parse(src, None);
            assert!(!diagnostics.is_empty(), "{src:?}");
            for d in diagnostics {
                assert!(
                    d.range.start <= d.range.end && d.range.end <= src.len(),
                    "{d:?}"
                );
            }
        }
    }

    fn model(src: &str) -> RadarModel {
        let (m, d) = parse(src, None);
        assert!(
            d.iter().all(|d| d.severity != naiad_core::Severity::Error),
            "{d:?}"
        );
        m.unwrap()
    }

    fn error(src: &str) -> String {
        let (m, d) = parse(src, None);
        assert!(m.is_none());
        d.last().unwrap().code.clone()
    }

    #[test]
    fn reads_axes_curves_and_options() {
        let m = model(
            "radar-beta\n axis a[\"A\"], b\n curve c{ b: 2, a 1 }\n curve d[\"D\"]{3, 4}\n \
             max 5, graticule polygon\n",
        );
        assert_eq!(m.axes[0].label, "A");
        assert_eq!(m.axes[1].label, "b");
        assert_eq!(m.curves[0].entries, [1.0, 2.0]);
        assert_eq!(m.curves[1].label, "D");
        assert_eq!(m.options.max, Some(5.0));
        assert_eq!(m.options.graticule, Graticule::Polygon);
    }

    #[test]
    fn caps_ticks_with_a_warning() {
        let (m, d) = parse("radar-beta\nticks 40\n", None);
        assert_eq!(m.unwrap().options.ticks, MAX_TICKS);
        assert_eq!(d[0].code, "RADAR_TICKS");
    }

    #[test]
    fn errors() {
        for (src, code) in [
            ("radar-beta\ncurve c{a: 1}", "RADAR_ENTRIES"),
            ("radar-beta\naxis a, b\ncurve c{a: 1}", "RADAR_ENTRIES"),
            ("radar-beta\naxis a, b\ncurve c{}", "UNEXPECTED"),
            ("radar-beta\naxis max", "UNEXPECTED"),
            ("radar-beta\naxis a.b", "UNEXPECTED_CHARACTER"),
            ("radar-betax", "UNEXPECTED"),
        ] {
            assert_eq!(error(src), code, "{src}");
        }
    }
}
